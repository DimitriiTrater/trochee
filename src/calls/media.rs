//! Opus over WebRTC. Only open the system audio devices once ICE and DTLS are connected.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::voip::get_turn_server_info::v3::Request;
use matrix_sdk::ruma::events::call::candidates::Candidate;
use miniaudio::{Backend, Device, DeviceConfig, DeviceType, Format};
use opus::{Application, Channels, Decoder, Encoder};
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;
use webrtc::api::APIBuilder;
use webrtc::api::interceptor_registry::configure_rtcp_reports;
use webrtc::api::media_engine::{MIME_TYPE_OPUS, MediaEngine};
use webrtc::api::setting_engine::SettingEngine;
use webrtc::ice_transport::ice_candidate::RTCIceCandidateInit;
use webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::interceptor::registry::Registry;
use webrtc::media::Sample;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState as State;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::rtp_transceiver::rtp_codec::{
    RTCRtpCodecCapability,
    RTCRtpCodecParameters,
    RTPCodecType,
};
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;

const RATE: u32 = 48_000;
const FRAME: usize = 960; // 20 ms of mono PCM
const DURATION: Duration = Duration::from_millis(20);
pub(super) const STREAM: &str = "trochee";

pub(super) async fn ice_servers(client: &Client) -> Vec<RTCIceServer> {
    let request = client.send(Request::new());
    let Ok(Ok(info)) = timeout(Duration::from_secs(4), request).await else {
        tracing::warn!("No TURN credentials from homeserver, trying direct audio connection");
        return vec![];
    };
    vec![RTCIceServer {
        urls: info.uris,
        username: info.username,
        credential: info.password,
    }]
}

pub(super) struct Peer {
    pc: Arc<RTCPeerConnection>,
    state: watch::Receiver<State>,
    track: Arc<TrackLocalStaticSample>,
    playback: Option<mpsc::Receiver<Vec<i16>>>,
}

impl Drop for Peer {
    fn drop(&mut self) {
        // Also release ICE sockets and stop the RTP readers when setup is cancelled.
        let pc = self.pc.clone();
        tokio::spawn(async move {
            let _ = pc.close().await;
        });
    }
}

impl Peer {
    pub async fn new(ice_servers: Vec<RTCIceServer>) -> Result<Self> {
        // WebRTC enables ring alongside the Matrix client's aws-lc-rs. Rustls
        // cannot choose automatically when both providers are compiled in.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let mut engine = MediaEngine::default();
        let codec = RTCRtpCodecCapability {
            mime_type: MIME_TYPE_OPUS.into(),
            clock_rate: RATE,
            channels: 2, // RFC 7587 requires opus/48000/2 even for mono.
            sdp_fmtp_line: "minptime=10;useinbandfec=1".into(),
            ..Default::default()
        };
        engine.register_codec(
            RTCRtpCodecParameters {
                capability: codec.clone(),
                payload_type: 111,
                ..Default::default()
            },
            RTPCodecType::Audio,
        )?;
        let mut settings = SettingEngine::default();
        settings.set_include_loopback_candidate(cfg!(test));
        let api = APIBuilder::new()
            .with_media_engine(engine)
            .with_interceptor_registry(configure_rtcp_reports(Registry::new()))
            .with_setting_engine(settings)
            .build();
        let config = RTCConfiguration { ice_servers, ..Default::default() };
        let pc = Arc::new(api.new_peer_connection(config).await?);
        let (tx, state) = watch::channel(State::New);
        pc.on_peer_connection_state_change(Box::new(move |state| {
            tx.send_replace(state);
            Box::pin(async {})
        }));

        let (audio, playback) = mpsc::channel(6);
        pc.on_track(Box::new(move |track, _, _| {
            let audio = audio.clone();
            Box::pin(async move {
                let Ok(mut decoder) = Decoder::new(RATE, Channels::Mono) else {
                    return;
                };
                let mut pcm = [0; FRAME * 6]; // Up to 120 ms per Opus packet.
                while let Ok((packet, _)) = track.read_rtp().await {
                    if let Ok(n) = decoder.decode(&packet.payload, &mut pcm, false) {
                        let _ = audio.try_send(pcm[..n].to_vec());
                    }
                }
            })
        }));
        let track = Arc::new(TrackLocalStaticSample::new(codec, "audio".into(), STREAM.into()));
        let peer = Self { pc, track, state, playback: Some(playback) };
        let sender = peer.pc.add_track(peer.track.clone()).await?;
        tokio::spawn(async move { while sender.read_rtcp().await.is_ok() {} });
        Ok(peer)
    }

    pub async fn describe(&self, offer: Option<String>) -> Result<String> {
        let description = if let Some(sdp) = offer {
            self.pc.set_remote_description(RTCSessionDescription::offer(sdp)?).await?;
            self.pc.create_answer(None).await?
        } else {
            self.pc.create_offer(None).await?
        };
        // Include local candidates directly in the invite or answer. Remote clients
        // may still send theirs incrementally via m.call.candidates.
        let mut done = self.pc.gathering_complete_promise().await;
        self.pc.set_local_description(description).await?;
        timeout(Duration::from_secs(10), done.recv())
            .await
            .context("ICE gathering timed out")?;
        let local = self.pc.local_description().await.context("No local SDP")?;
        ensure!(local.sdp.contains("a=candidate:"), "No network candidates for audio");
        Ok(local.sdp)
    }

    pub async fn answer(&self, sdp: String) -> Result<()> {
        self.pc.set_remote_description(RTCSessionDescription::answer(sdp)?).await?;
        Ok(())
    }

    async fn add_candidate(&self, candidate: Candidate) {
        let init = RTCIceCandidateInit {
            candidate: candidate.candidate,
            sdp_mid: candidate.sdp_mid,
            sdp_mline_index: candidate.sdp_m_line_index.and_then(|i| u16::try_from(i).ok()),
            ..Default::default()
        };
        if self.pc.add_ice_candidate(init).await.is_err() {
            tracing::debug!("Ignoring unusable remote ICE candidate");
        }
    }

    async fn connected(&self, mut ice: mpsc::Receiver<Candidate>) -> Result<()> {
        let mut state = self.state.clone();
        loop {
            match *state.borrow_and_update() {
                State::Connected => return Ok(()),
                State::Failed | State::Closed => bail!("Audio connection failed"),
                _ => {},
            }
            tokio::select! {
                Some(candidate) = ice.recv() => self.add_candidate(candidate).await,
                changed = state.changed() => changed?,
            }
        }
    }

    pub async fn stream(
        &mut self,
        muted: Arc<AtomicBool>,
        ready: impl FnOnce(),
        ice: mpsc::Receiver<Candidate>,
    ) -> Result<()> {
        timeout(Duration::from_secs(30), self.connected(ice))
            .await
            .context("Audio connection timed out")??;
        let playback = self.playback.take().context("Audio already started")?;
        let (tx, mut capture) = mpsc::channel(4);
        let mic = muted.clone();
        let _device = tokio::task::spawn_blocking(move || {
            let context = miniaudio::Context::new(&[], None)?;
            ensure!(context.backend() != Backend::Null, "No system audio backend");
            open_audio(context, tx, playback, mic)
        })
        .await?
        .context("Cannot open microphone or speakers")?;
        let mut encoder = Encoder::new(RATE, Channels::Mono, Application::Voip)?;
        ready();
        loop {
            tokio::select! {
                frame = timeout(Duration::from_secs(3), capture.recv()) => {
                    let mut frame = frame.context("Audio device timed out")?.context("Audio device stopped")?;
                    if muted.load(Ordering::Relaxed) {
                        frame.fill(0);
                    }
                    send_frame(&self.track, &mut encoder, &frame).await?;
                },
                changed = self.state.changed() => {
                    changed?;
                    if *self.state.borrow() != State::Connected {
                        bail!("Audio connection lost");
                    }
                },
            }
        }
    }
}

async fn send_frame(
    track: &TrackLocalStaticSample,
    encoder: &mut Encoder,
    pcm: &[i16],
) -> Result<()> {
    let data = encoder.encode_vec(pcm, 1275)?.into();
    track
        .write_sample(&Sample { data, duration: DURATION, ..Default::default() })
        .await?;
    Ok(())
}

fn open_audio(
    context: miniaudio::Context,
    capture: mpsc::Sender<[i16; FRAME]>,
    mut playback: mpsc::Receiver<Vec<i16>>,
    muted: Arc<AtomicBool>,
) -> Result<Device> {
    let mut config = DeviceConfig::new(DeviceType::Duplex);
    config.set_sample_rate(RATE);
    config.set_period_size_in_frames(FRAME as u32);
    config.capture_mut().set_channels(1);
    config.capture_mut().set_format(Format::S16);
    config.playback_mut().set_channels(1);
    config.playback_mut().set_format(Format::S16);
    let mut device = Device::new(Some(context), &config)?;
    let mut frame = [0; FRAME];
    let mut pos = 0;
    let mut playing = Vec::new();
    let mut offset = 0;
    let mut buffering = true;
    device.set_data_callback(move |_, output, input| {
        // Backend callback sizes may differ from an Opus frame. Never wait for
        // the network here, and bound both queues to avoid accumulating latency.
        let silent = muted.load(Ordering::Relaxed);
        for &sample in input.as_samples::<i16>() {
            frame[pos] = if silent { 0 } else { sample };
            pos += 1;
            if pos == FRAME {
                let _ = capture.try_send(frame);
                pos = 0;
            }
        }
        // Keep one extra packet in reserve for small variations in arrival time.
        let mut output = output.as_samples_mut::<i16>();
        if buffering && playback.len() < 2 {
            output.fill(0);
            return;
        }
        buffering = false;
        while !output.is_empty() {
            if offset == playing.len() {
                let Ok(next) = playback.try_recv() else {
                    output.fill(0);
                    buffering = true;
                    break;
                };
                playing = next;
                offset = 0;
            }
            let n = output.len().min(playing.len() - offset);
            output[..n].copy_from_slice(&playing[offset..offset + n]);
            output = &mut output[n..];
            offset += n;
        }
    });
    device.start()?;
    Ok(device)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn virtual_audio_device() -> Result<()> {
        let context = miniaudio::Context::new(&[Backend::Null], None)?;
        assert_eq!(context.backend(), Backend::Null);
        let (capture, mut frames) = mpsc::channel(4);
        let (audio, playback) = mpsc::channel(4);
        audio.try_send(vec![42; FRAME / 2])?;
        audio.try_send(vec![42; FRAME * 2])?;
        let device = open_audio(context, capture, playback, Arc::new(AtomicBool::new(true)))?;
        timeout(Duration::from_secs(2), async {
            while audio.capacity() != 4 {
                assert_eq!(frames.recv().await.unwrap(), [0; FRAME]);
            }
        })
        .await?;
        drop(device);
        assert!(audio.is_closed());
        Ok(())
    }

    // Exercise ICE, DTLS, SRTP and Opus in both directions without using a
    // microphone, a homeserver or an external TURN service.
    #[tokio::test]
    async fn loopback_audio() -> Result<()> {
        timeout(Duration::from_secs(10), async {
            let mut caller = Peer::new(vec![]).await?;
            let mut callee = Peer::new(vec![]).await?;
            let offer = caller.describe(None).await?;
            assert!(!offer.contains("m=video"));
            let answer = callee.describe(Some(offer)).await?;
            caller.answer(answer).await?;
            tokio::try_join!(
                caller.connected(mpsc::channel(1).1),
                callee.connected(mpsc::channel(1).1),
            )?;
            let mut pcm = [0; FRAME];
            pcm[300..360].fill(12000);
            for (sender, receiver) in [
                (&caller.track, &mut callee.playback),
                (&callee.track, &mut caller.playback),
            ] {
                let mut encoder = Encoder::new(RATE, Channels::Mono, Application::Voip)?;
                for _ in 0..3 {
                    send_frame(sender, &mut encoder, &pcm).await?;
                }
                let decoded = receiver.as_mut().unwrap().recv().await.context("stream closed")?;
                assert_eq!(decoded.len(), FRAME);
                assert!(decoded.iter().any(|s| s.unsigned_abs() > 100));
            }
            anyhow::Ok(())
        })
        .await?
    }
}
