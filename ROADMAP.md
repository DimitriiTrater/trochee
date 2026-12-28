# Trochee roadmap

The goal for `0.1.0` is a client you can use every day without losing drafts,
messages or access to encrypted conversations. This roadmap tracks remaining
work. See the [release notes](https://github.com/DimitriiTrater/trochee/releases)
for shipped features.

## Path to the first release candidate

| Target | What needs to be ready |
| --- | --- |
| `0.1.0-alpha.2` | Buffer picker and Helix-style key hints |
| `0.1.0-alpha.3` | Dockable chat tree and Matrix user profiles |
| `0.1.0-alpha.4` | Slash command completion, highlighting and incoming effects |
| `0.1.0-alpha.5` | Voice message playback, live audio device switching and audible ringing |
| `0.1.0-beta.1` | Feature freeze and daily-use testing |
| `0.1.0-beta.2` | Fixes from testing, compatibility and upgrade checks |
| `0.1.0-rc.1` | A release build ready for final verification |

These are targets, not deadlines. If a milestone misses its exit criteria,
publish another alpha or beta with a new version and tag.

## Alpha: finish the 0.1.0 feature set

### `0.1.0-alpha.2` — Buffers and key hints

- [ ] List, search, switch and close open buffers independently of the panes
      displaying them. Closing a pane should leave its conversation available.
- [ ] Restore the reply target, cursor, selection and reading position when
      reopening a hidden buffer with an unfinished draft.
- [ ] Offer a window-first keymap with `w` followed by `h`, `j`, `k` or `l`
      for left, down, up or right. Keep `w` as a word motion in the default
      keymap so `wd` and `v2wd` still work without a timeout.
- [ ] After a prefix such as `Space`, `g` or `Ctrl-W`, show a small popup
      listing valid next keys and a short description of each action.
- [ ] Use the active mode's keymap, including user-defined bindings and macros.
      When a user remaps a key, show only the action it actually runs.
- [ ] Narrow the hints after each key in a longer sequence. Close the popup
      when the action runs or `Esc` cancels the sequence.
- [ ] Let users adjust the popup delay or turn hints off. Accept the next key
      immediately, even before the popup appears.

**Ready when:** switching between three chats in two panes preserves an
unfinished reply and its reading position. A custom `Space w a` binding for
`:chats` appears alongside the built-in actions after pressing `Space w`.

### `0.1.0-alpha.3` — Chat tree and Matrix user profiles

- [ ] Show nested Spaces, rooms, direct messages and chats outside any Space.
      Include unread counts, mentions, filtering and collapsible branches.
- [ ] Open the tree in the current pane as a buffer, in its own tab, or in a
      panel above, below, left or right of the active chat.
- [ ] Use the same directional keys to move between the tree and chat panes.
      Open a chat in the last focused chat pane without replacing a pinned tree.
- [ ] Restore the tree's placement, size and expanded branches with the layout.
- [ ] Open a single view of your own Matrix profile with your full Matrix ID,
      display name and avatar. Provide a text fallback for terminals without graphics.
- [ ] View another user's profile from a message, the room member list or a
      Matrix ID. Distinguish room-specific names and avatars from account defaults.

**Ready when:** moving the tree from the left to the bottom keeps both chat
panes reachable by keyboard. Restarting restores the new layout and expanded branches.
You can open your own profile, tell two members with the same name apart by
Matrix ID and return to the chat without losing your draft or reading position.

### `0.1.0-alpha.4` — Slash commands and incoming effects

- [ ] Highlight recognised `/commands` in the composer and show completions,
      arguments and examples. Keep these separate from `:` client commands.
- [ ] Render hearts, confetti and fireworks first, followed by rain, snow and
      space invaders. Keep the message readable while the effect plays.
- [ ] Provide a static fallback and a setting to disable animations. Do not
      replay effects when loading history, scrolling or redrawing the screen.

**Ready when:** typing `/con` suggests `/confetti`. A new `/confetti Hello`
message from Element plays once, and `Hello` remains readable with animations off.

### `0.1.0-alpha.5` — Voice messages and audio devices

- [ ] Play voice messages directly from the timeline in both encrypted and
      unencrypted rooms, using the selected audio output.
- [ ] Add keyboard controls to pause, resume, seek and stop playback. Show
      elapsed time and total duration when available.
- [ ] Pause playback when answering or starting a call. Report download,
      decryption and decoding failures without interrupting chat.
- [ ] List microphones and playback devices separately. Let users choose the
      system default or save preferred devices per profile.
- [ ] Switch between headphones and speakers or change the microphone during
      a call without hanging up or resetting mute.
- [ ] Handle unplugged devices and unavailable preferences. Show which device
      is active and let the user choose a replacement.
- [ ] Add an optional audible ringtone that stops when the call is answered
      on any device, rejected, cancelled or timed out.

**Ready when:** you can play a voice message from Element in an encrypted room,
pause it, seek and resume without opening an external player. Answering a call
pauses playback. Switching microphones and speakers while muted keeps the call
connected and sends no microphone audio until you unmute.

### Leaving alpha

- [ ] Pass the scenarios above and document the new controls in `:welcome`,
      the manuals and the example configuration.
- [ ] Check sign-in, device verification, encrypted messaging and a direct
      audio call on a fresh profile. Resolve any blockers before inviting beta testers.
- [ ] Freeze the `0.1.0` feature set, default shortcuts and configuration format.
      Publish `0.1.0-beta.1` with known limitations and instructions for reporting bugs.

## Beta: make daily use reliable

### `0.1.0-beta.1` — Test real conversations

- [ ] Test a fresh install and an upgrade from the last alpha with multiple
      profiles, custom macros and a saved layout. Check that profiles stay isolated.
- [ ] Verify a second device, restart, recover keys and read older encrypted
      messages. Test sending, replying and editing across a network interruption.
      Check for missing or duplicate messages and drafts sent to the wrong room.
- [ ] Exercise incoming and outgoing direct calls with a compatible peer over
      both direct and TURN-relayed connections. Record client versions, devices
      and results, including what happens when a headset disconnects.
- [ ] Collect reports from Linux, macOS and Windows users. Record reproduction
      steps, OS, terminal and Trochee version for each release blocker.

**Ready for the next beta when:** each scenario has a recorded result and
every failure has been reproduced or documented with enough detail to investigate.

### `0.1.0-beta.2` — Fix regressions and verify upgrades

- [ ] Fix release blockers, add regression tests and ask affected testers to
      retry their original steps on the new build.
- [ ] Check keyboard input, resizing and redraws in small terminals and busy
      rooms. Investigate stalls or sustained memory growth during a long session.
- [ ] Test clean installs and upgrades using the published archives, Linux
      packages and version-pinned Cargo install. Verify that the binaries report
      the expected version and load the same profiles and settings.
- [ ] Update installation, migration and troubleshooting instructions based on
      tester feedback. List remaining non-blocking issues in the release notes.

### Leaving beta

Cut `0.1.0-rc.1` only when **all** of the following are true:

- [ ] No known issue causes data loss, sends a message to the wrong room,
      exposes muted audio or prevents access to encrypted history after a supported upgrade.
- [ ] No open blocker prevents sign-in, verification, messaging, keyboard
      navigation or supported direct calls. Affected scenarios pass on the latest beta.
- [ ] Fresh installs and upgrades pass on Linux, macOS and Windows. Record
      the tested OS, architecture and terminal for each result.
- [ ] Formatting, import checks, Clippy, tests with and without audio, and
      platform builds pass. Repeat any cancelled checks before signing off.

## `0.1.0-rc.1` — First release candidate

- [ ] Freeze the candidate. Update Cargo and package versions, refresh the
      lockfile and check that the tag matches the version reported by the binary.
- [ ] Build from `v0.1.0-rc.1`, verify the archives, `.deb` and `.rpm` files
      against `SHA256SUMS`, and smoke-test the packaged binaries.
- [ ] Publish the GitHub prerelease and matching crate from the same commit.
      Include upgrade notes, known limitations and a short final test plan.

Only release-blocking fixes belong in this phase. If one is needed, repeat
the affected checks and publish `0.1.0-rc.2` without moving the first tag.

## After 0.1.0

These features can ship independently and do not block the first release candidate.

### MatrixRTC and group audio

- [ ] Discover MatrixRTC sessions and calling services. Connect to an Element
      Call deployment using LiveKit and verify encrypted audio in both directions.
- [ ] Start, answer, decline and end modern one-to-one calls. Show which call
      type is available when clients or servers support different protocols.
- [ ] Start and join room calls. Show participants, active speakers and mute
      state. Let users leave without ending the call for everyone else.
- [ ] Test reconnection, TURN and shared device controls during MatrixRTC
      direct and group calls. Record client versions and server setups.

**Try it:** join a three-person call with Element users, switch chats, recover
from a network interruption and leave while the others keep talking.

### Jitsi audio

Jitsi conferences use a different signalling and media stack from MatrixRTC.

- [ ] Recognise Jitsi widgets in Matrix rooms and show the conference host.
- [ ] Prototype native audio against a self-hosted Jitsi instance. Check
      authentication, lobby admission and media negotiation before expanding support.
- [ ] Join, mute, change devices and leave a group conference from Trochee.
      Document supported deployments and any limits.

**Try it:** join a room's Jitsi conference and talk to a browser participant
without opening a browser on the Trochee side.

### Video in supported terminals

- [ ] Render live video with the Kitty graphics protocol and evaluate Sixel
      and iTerm2 image support for sustained playback.
- [ ] Receive video in a resizable pane, starting with one remote participant.
      Limit frame rate and resolution to keep typing and audio responsive.
- [ ] Add camera selection, local preview and explicit camera on/off controls.
- [ ] Extend to group calls with an active-speaker view. Document video support
      by call backend and terminal, and keep audio usable without graphics.

**Try it:** resize a live video pane while chatting, turn the camera off and
continue talking. In a text-only terminal the same call works as audio-only.
