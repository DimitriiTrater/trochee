//! One-to-one Matrix VoIP. The UI and sync handlers only route commands and
//! events; a cancellable task owns the negotiation and audio for each call.

use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

use anyhow::{Context, Result, ensure};
use matrix_sdk::RoomMemberships;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::event_handler::Ctx;
use matrix_sdk::ruma::events::call::answer::CallAnswerEventContent;
use matrix_sdk::ruma::events::call::candidates::{CallCandidatesEventContent, Candidate};
use matrix_sdk::ruma::events::call::hangup::{CallHangupEventContent, Reason};
use matrix_sdk::ruma::events::call::invite::CallInviteEventContent;
use matrix_sdk::ruma::events::call::reject::CallRejectEventContent;
use matrix_sdk::ruma::events::call::select_answer::CallSelectAnswerEventContent;
use matrix_sdk::ruma::events::call::{SessionDescription, StreamMetadata, StreamPurpose};
use matrix_sdk::ruma::events::{
    AnyMessageLikeEventContent as Content,
    OriginalSyncMessageLikeEvent,
};
use matrix_sdk::ruma::{OwnedVoipId, VoipId, VoipVersionId};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::prelude::*;

mod media;

const LIFETIME_MS: u32 = 60_000;
const LIFETIME: Duration = Duration::from_millis(LIFETIME_MS as u64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CallAction {
    Start,
    Answer,
    Reject,
    Hangup,
    Mute(bool),
}

enum Phase {
    Ringing,
    Calling,
    Connecting,
    Connected(Instant),
    Ending,
    Finished(String),
}

enum Stop {
    Reject,
    Hangup,
    Timeout,
    Remote(&'static str),
}

struct Session {
    room: MatrixRoom,
    peer: OwnedUserId,
    id: OwnedVoipId,
    party: OwnedVoipId,
    version: VoipVersionId,
    muted: Arc<AtomicBool>,
}

pub struct Call {
    session: Arc<Session>,
    remote_party: Option<OwnedVoipId>,
    // Only the first answer is selected. An incoming call must be accepted
    // locally before its offer is ever handed to WebRTC.
    offer: Option<String>,
    proceed: Option<oneshot::Sender<(String, Option<OwnedVoipId>)>>,
    candidates: mpsc::Sender<Candidate>,
    early_candidates: Vec<(OwnedVoipId, Candidate)>,
    stop: Option<oneshot::Sender<Stop>>,
    phase: watch::Receiver<Phase>,
    task: JoinHandle<()>,
}

fn dm_peer(room: &MatrixRoom) -> Option<OwnedUserId> {
    if room.state() != MatrixRoomState::Joined ||
        room.is_space() ||
        room.joined_members_count() != 2 ||
        room.direct_targets_length() != 1
    {
        return None;
    }
    room.direct_targets()
        .into_iter()
        .next()?
        .into_user_id()
        .filter(|u| u != room.own_user_id())
}

pub fn command(
    slot: &mut Option<Call>,
    action: CallAction,
    room: Option<MatrixRoom>,
) -> IambResult<()> {
    if action == CallAction::Start {
        if slot.is_some() {
            return Err(UIError::Failure("Already in a call".into()));
        }
        let room = room.ok_or(IambError::NoSelectedRoom)?;
        let peer = dm_peer(&room).ok_or_else(|| {
            UIError::Failure("Open a direct chat with two joined members to call".into())
        })?;
        *slot = Some(Call::new(room, peer, None, LIFETIME));
        return Ok(());
    }
    let call = slot
        .as_mut()
        .filter(|c| c.stop.is_some())
        .ok_or_else(|| UIError::Failure("No active call".into()))?;
    match action {
        CallAction::Answer => {
            let offer = call
                .offer
                .take()
                .ok_or_else(|| UIError::Failure("No incoming call".into()))?;
            call.proceed(offer, call.remote_party.clone());
        },
        CallAction::Reject | CallAction::Hangup if call.offer.is_some() => call.stop(Stop::Reject),
        CallAction::Reject => {
            return Err(UIError::Failure("No incoming call".into()));
        },
        CallAction::Hangup => call.stop(Stop::Hangup),
        CallAction::Mute(value) => call.session.muted.store(value, AtomicOrdering::Relaxed),
        CallAction::Start => unreachable!(),
    }
    Ok(())
}

pub fn banner(slot: &mut Option<Call>, finished: impl FnOnce(String)) -> Option<String> {
    let call = slot.as_ref()?;
    let peer = &call.session.peer;
    let muted = if call.session.muted.load(AtomicOrdering::Relaxed) {
        " [muted]"
    } else {
        ""
    };
    let phase = call.phase.borrow();
    let text = match &*phase {
        Phase::Ringing => {
            return Some(format!("Incoming call: {peer}  :call answer / :call reject"));
        },
        Phase::Calling => format!("Calling {peer}"),
        Phase::Connecting => format!("Connecting to {peer}"),
        Phase::Ending => return Some(format!("Ending call with {peer}")),
        Phase::Connected(start) => {
            let secs = start.elapsed().as_secs();
            format!("Call with {peer}  {:02}:{:02}", secs / 60, secs % 60)
        },
        Phase::Finished(msg) => {
            finished(msg.clone());
            drop(phase);
            *slot = None;
            return None;
        },
    };
    Some(format!("{text}{muted}  :call hangup"))
}

pub async fn shutdown(call: Option<Call>) {
    if let Some(mut call) = call {
        if call.offer.is_some() {
            call.stop(Stop::Remote("Call dismissed"));
        } else {
            call.stop(Stop::Hangup);
        }
        if timeout(Duration::from_secs(2), &mut call.task).await.is_err() {
            call.task.abort();
        }
    }
}

impl Call {
    pub fn check_membership(&mut self, room: &MatrixRoom) {
        if room.room_id() == self.session.room.room_id() &&
            dm_peer(room).as_ref() != Some(&self.session.peer)
        {
            self.stop(Stop::Remote("Call ended: direct chat membership changed"));
        }
    }

    fn new(
        room: MatrixRoom,
        peer: OwnedUserId,
        invite: Option<CallInviteEventContent>,
        lifetime: Duration,
    ) -> Self {
        let (id, version, remote_party, offer, phase) = match invite {
            Some(i) => (i.call_id, i.version, i.party_id, Some(i.offer.sdp), Phase::Ringing),
            None => (VoipId::new(), VoipVersionId::V1, None, None, Phase::Calling),
        };
        let session = Arc::new(Session {
            room,
            peer,
            id,
            version,
            party: VoipId::new(),
            muted: Arc::default(),
        });
        let (status, phase) = watch::channel(phase);
        let (proceed, description) = oneshot::channel();
        let (stop, cancel) = oneshot::channel();
        let (candidates, ice) = mpsc::channel(64);
        let incoming = offer.is_some();
        let worker = session.clone();
        let task = tokio::spawn(async move {
            let mut signalled = false;
            let result = tokio::select! {
                biased;
                end = cancel => Ok(end.unwrap_or(Stop::Hangup)),
                result = worker.run(incoming, lifetime, description, ice, &status, &mut signalled) => result,
            };
            let (message, reason) = match result {
                Ok(Stop::Remote(msg)) => (msg.into(), None),
                Ok(Stop::Reject) => ("Call declined".into(), Some(Reason::UserHangup)),
                Ok(Stop::Hangup) => ("Call ended".into(), Some(Reason::UserHangup)),
                Ok(Stop::Timeout) => ("No answer".into(), Some(Reason::InviteTimeout)),
                Err(err) => (format!("Call failed: {err:#}"), Some(Reason::UnknownError)),
            };
            if let Some(reason) = reason &&
                (incoming || signalled)
            {
                status.send_replace(Phase::Ending);
                worker.end(reason, !signalled).await;
            }
            status.send_replace(Phase::Finished(message));
        });
        Self {
            session,
            remote_party,
            offer,
            proceed: Some(proceed),
            candidates,
            early_candidates: Vec::new(),
            stop: Some(stop),
            phase,
            task,
        }
    }

    fn stop(&mut self, reason: Stop) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(reason);
        }
    }

    fn proceed(&mut self, sdp: String, party: Option<OwnedVoipId>) {
        if let Some(tx) = self.proceed.take() {
            // Other devices may have sent candidates before the selected
            // answer arrived. Never pass their candidates to this connection.
            for (id, candidate) in self.early_candidates.drain(..) {
                if Some(&id) == party.as_ref() {
                    let _ = self.candidates.try_send(candidate);
                }
            }
            self.remote_party = party.clone();
            let _ = tx.send((sdp, party));
        }
    }

    fn receive(&mut self, sender: &UserId, event: Content) {
        let s = &self.session;
        let own = sender == s.room.own_user_id();
        if sender != s.peer && !own {
            return;
        }
        match event {
            Content::CallAnswer(a) if a.call_id == s.id => {
                if own && a.party_id.as_ref() != Some(&s.party) && self.offer.is_some() {
                    self.stop(Stop::Remote("Call answered on another device"));
                } else if !own &&
                    self.offer.is_none() &&
                    self.remote_party.is_none() &&
                    a.answer.session_type == "answer" &&
                    a.party_id.is_some() &&
                    a.version == s.version
                {
                    self.proceed(a.answer.sdp, a.party_id);
                }
            },
            Content::CallCandidates(c) if !own && c.call_id == s.id && c.version == s.version => {
                if self.remote_party.is_none() && s.version == VoipVersionId::V1 {
                    if let Some(party) = c.party_id {
                        let space = self.candidates.max_capacity() - self.early_candidates.len();
                        self.early_candidates.extend(
                            c.candidates.into_iter().take(space).map(|ice| (party.clone(), ice)),
                        );
                    }
                } else if c.party_id == self.remote_party {
                    for candidate in c.candidates {
                        let _ = self.candidates.try_send(candidate);
                    }
                }
            },
            Content::CallSelectAnswer(a)
                if !own &&
                    a.call_id == s.id &&
                    Some(&a.party_id) == self.remote_party.as_ref() &&
                    a.selected_party_id != s.party =>
            {
                self.stop(Stop::Remote("Call answered on another device"));
            },
            Content::CallReject(r)
                if r.call_id == s.id && self.proceed.is_some() && r.party_id != s.party =>
            {
                self.stop(Stop::Remote("Call declined"));
            },
            Content::CallHangup(h)
                if h.call_id == s.id &&
                    h.version == s.version &&
                    ((!own &&
                        (self.remote_party.is_none() ||
                            h.party_id == self.remote_party)) ||
                        (own && self.offer.is_some())) =>
            {
                self.stop(Stop::Remote("Call ended"));
            },
            _ => {},
        }
    }
}

impl Session {
    async fn end(&self, reason: Reason, reject: bool) {
        let send = if self.version == VoipVersionId::V0 {
            self.room.send(CallHangupEventContent::version_0(self.id.clone()))
        } else if reject {
            self.room
                .send(CallRejectEventContent::version_1(self.id.clone(), self.party.clone()))
        } else {
            self.room.send(CallHangupEventContent::version_1(
                self.id.clone(),
                self.party.clone(),
                reason,
            ))
        };
        if !matches!(timeout(Duration::from_secs(3), send).await, Ok(Ok(_))) {
            tracing::warn!("Failed to signal end of call");
        }
    }

    async fn run(
        &self,
        incoming: bool,
        lifetime: Duration,
        description: oneshot::Receiver<(String, Option<OwnedVoipId>)>,
        ice: mpsc::Receiver<Candidate>,
        status: &watch::Sender<Phase>,
        signalled: &mut bool,
    ) -> Result<Stop> {
        let mut description = description;
        let offer = if incoming {
            let Ok(reply) = timeout(lifetime, &mut description).await else {
                return Ok(Stop::Remote("Missed audio call"));
            };
            status.send_replace(Phase::Connecting);
            Some(reply?.0)
        } else {
            None
        };
        let members =
            timeout(Duration::from_secs(10), self.room.members(RoomMemberships::JOIN)).await??;
        ensure!(
            dm_peer(&self.room).as_ref() == Some(&self.peer) &&
                members.len() == 2 &&
                members.iter().any(|u| u.user_id() == self.peer),
            "Direct chat membership changed"
        );
        let servers = media::ice_servers(&self.room.client()).await;
        let mut peer = media::Peer::new(servers).await?;
        let sdp = peer.describe(offer).await?;
        let metadata = StreamMetadata::new(StreamPurpose::UserMedia);
        let config = RequestConfig::short_retry().timeout(Duration::from_secs(10));
        *signalled = true;
        if incoming {
            let answer = SessionDescription::new("answer".into(), sdp);
            let mut content =
                CallAnswerEventContent::new(answer, self.id.clone(), self.version.clone());
            if self.version == VoipVersionId::V1 {
                content.party_id = Some(self.party.clone());
                content.sdp_stream_metadata.insert(media::STREAM.into(), metadata);
            }
            self.room.send(content).with_request_config(config).await?;
        } else {
            let offer = SessionDescription::new("offer".into(), sdp);
            let mut invite = CallInviteEventContent::version_1(
                self.id.clone(),
                self.party.clone(),
                LIFETIME_MS.into(),
                offer,
            );
            invite.invitee = Some(self.peer.clone());
            invite.sdp_stream_metadata.insert(media::STREAM.into(), metadata);
            self.room.send(invite).with_request_config(config).await?;
            let Ok(reply) = timeout(lifetime, description).await else {
                return Ok(Stop::Timeout);
            };
            status.send_replace(Phase::Connecting);
            let (answer, party) = reply?;
            peer.answer(answer).await?;
            let select = CallSelectAnswerEventContent::version_1(
                self.id.clone(),
                self.party.clone(),
                party.context("Missing party ID")?,
            );
            self.room.send(select).with_request_config(config).await?;
        }
        peer.stream(
            self.muted.clone(),
            || {
                status.send_replace(Phase::Connected(Instant::now()));
            },
            ice,
        )
        .await?;
        Ok(Stop::Hangup)
    }
}

fn remaining(invite: &CallInviteEventContent, user: &UserId, age: u64) -> Option<Duration> {
    if invite.invitee.as_deref().is_some_and(|id| id != user) ||
        invite.offer.session_type != "offer" ||
        !invite.offer.sdp.lines().any(|line| line.starts_with("m=audio ")) ||
        !matches!(
            (&invite.version, &invite.party_id),
            (VoipVersionId::V1, Some(_)) | (VoipVersionId::V0, None)
        )
    {
        return None;
    }
    let ms = u64::from(invite.lifetime).saturating_sub(age);
    (ms > 0).then(|| Duration::from_millis(ms).min(LIFETIME))
}

pub fn register(client: &Client) {
    client.add_event_handler(
        |ev: OriginalSyncMessageLikeEvent<CallInviteEventContent>,
         room: MatrixRoom,
         store: Ctx<AsyncProgramStore>| {
            async move {
                let age =
                    ev.unsigned.age.map(|n| i64::from(n).max(0) as u64).unwrap_or_else(|| {
                        u64::from(MilliSecondsSinceUnixEpoch::now().get())
                            .saturating_sub(ev.origin_server_ts.get().into())
                    });
                let Some(lifetime) = remaining(&ev.content, room.own_user_id(), age) else {
                    return;
                };
                if dm_peer(&room).as_ref() != Some(&ev.sender) ||
                    room.client().is_user_ignored(&ev.sender).await
                {
                    return;
                }
                let mut store = store.lock().await;
                if store.application.call.is_none() {
                    store.application.call =
                        Some(Call::new(room, ev.sender, Some(ev.content), lifetime));
                }
            }
        },
    );

    macro_rules! route {
        ($content:ty) => {
            client.add_event_handler(
                |ev: OriginalSyncMessageLikeEvent<$content>,
                 room: MatrixRoom,
                 store: Ctx<AsyncProgramStore>| {
                    async move {
                        let mut store = store.lock().await;
                        if let Some(call) = &mut store.application.call &&
                            call.session.room.room_id() == room.room_id()
                        {
                            call.receive(&ev.sender, ev.content.into());
                        }
                    }
                },
            );
        };
    }
    route!(CallAnswerEventContent);
    route!(CallCandidatesEventContent);
    route!(CallSelectAnswerEventContent);
    route!(CallRejectEventContent);
    route!(CallHangupEventContent);
}

#[cfg(test)]
mod tests {
    use matrix_sdk::cross_process_lock::CrossProcessLockConfig;
    use matrix_sdk::ruma::{room_id, user_id};
    use matrix_sdk_base::store::StoreConfig;
    use matrix_sdk_base::{BaseClient, SessionMeta, ThreadingSupport};

    use super::*;

    fn invite() -> CallInviteEventContent {
        CallInviteEventContent::version_1(
            VoipId::new(),
            VoipId::new(),
            30_000u32.into(),
            SessionDescription::new(
                "offer".into(),
                "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\n".into(),
            ),
        )
    }

    #[test]
    fn invite_expiry_and_target() {
        let me = user_id!("@alice:example.org");
        let mut i = invite();
        assert_eq!(remaining(&i, me, 29_999), Some(Duration::from_millis(1)));
        assert_eq!(remaining(&i, me, 30_000), None);
        i.invitee = Some(user_id!("@other:example.org").to_owned());
        assert_eq!(remaining(&i, me, 0), None);
        i.invitee = Some(me.to_owned());
        i.party_id = None;
        assert_eq!(remaining(&i, me, 0), None);
        i.version = VoipVersionId::V0;
        assert!(remaining(&i, me, 0).is_some());
        i.offer.sdp = "m=video 9 UDP/TLS/RTP/SAVPF 96\r\n".into();
        assert_eq!(remaining(&i, me, 0), None);
    }

    async fn room() -> MatrixRoom {
        let base = BaseClient::new(
            StoreConfig::new(CrossProcessLockConfig::SingleProcess),
            ThreadingSupport::Disabled,
            Default::default(),
        );
        let session = SessionMeta {
            user_id: user_id!("@alice:example.org").to_owned(),
            device_id: "ALICE".into(),
        };
        base.activate(session, Default::default(), None).await.unwrap();
        let id = room_id!("!dm:example.org");
        base.get_or_create_room(id, MatrixRoomState::Joined);
        Client::builder()
            .homeserver_url("https://localhost")
            .disable_ssl_verification()
            .base_client(base)
            .build()
            .await
            .unwrap()
            .get_room(id)
            .unwrap()
    }

    #[tokio::test]
    async fn only_peer_can_cancel_incoming_call() {
        let peer = user_id!("@bob:example.org");
        let i = invite();
        let mut slot = Some(Call::new(room().await, peer.to_owned(), Some(i.clone()), LIFETIME));
        let call = slot.as_mut().unwrap();
        let hangup =
            CallHangupEventContent::version_1(i.call_id, i.party_id.unwrap(), Reason::UserHangup);
        call.receive(user_id!("@other:example.org"), hangup.clone().into());
        let mut unrelated = hangup.clone();
        unrelated.call_id = VoipId::new();
        call.receive(peer, unrelated.into());
        unrelated = hangup.clone();
        unrelated.party_id = Some(VoipId::new());
        call.receive(peer, unrelated.into());
        assert!(call.stop.is_some());
        assert!(call.offer.is_some());
        call.receive(peer, hangup.into());
        timeout(Duration::from_secs(1), &mut call.task).await.unwrap().unwrap();
        assert!(banner(&mut slot, |msg| assert_eq!(msg, "Call ended")).is_none());
        assert!(slot.is_none());
    }

    #[tokio::test]
    async fn outbound_call_selects_one_device() {
        let peer = user_id!("@bob:example.org");
        let mut slot = Some(Call::new(room().await, peer.to_owned(), None, LIFETIME));
        assert!(command(&mut slot, CallAction::Answer, None).is_err());
        command(&mut slot, CallAction::Mute(true), None).unwrap();
        assert!(banner(&mut slot, |_| {}).unwrap().contains("[muted]"));
        let call = slot.as_mut().unwrap();
        let id = call.session.id.clone();
        let first = VoipId::new();
        let second = VoipId::new();
        for party in [&first, &second] {
            let candidates =
                CallCandidatesEventContent::version_1(id.clone(), party.clone(), vec![
                    Candidate::new("candidate".into()),
                ]);
            call.receive(peer, candidates.into());
        }
        for party in [&first, &second] {
            let answer = CallAnswerEventContent::version_1(
                SessionDescription::new("answer".into(), String::new()),
                id.clone(),
                party.clone(),
            );
            call.receive(peer, answer.into());
        }
        assert_eq!(call.remote_party.as_ref(), Some(&first));
        assert_eq!(call.candidates.capacity(), call.candidates.max_capacity() - 1);
        let hangup = CallHangupEventContent::version_1(id, second, Reason::UserHangup);
        call.receive(peer, hangup.into());
        assert!(call.stop.is_some());
        shutdown(slot).await;
    }

    #[tokio::test]
    async fn another_device_answering_stops_ringing() {
        let peer = user_id!("@bob:example.org");
        let i = invite();
        let mut call = Call::new(room().await, peer.to_owned(), Some(i.clone()), LIFETIME);
        let answer = CallAnswerEventContent::version_1(
            SessionDescription::new("answer".into(), String::new()),
            i.call_id,
            VoipId::new(),
        );
        call.receive(user_id!("@alice:example.org"), answer.into());
        timeout(Duration::from_secs(1), &mut call.task).await.unwrap().unwrap();
        assert!(
            matches!(&*call.phase.borrow(), Phase::Finished(s) if s.contains("another device"))
        );
    }
}
