<div align="center">
  <img src="docs/trochee.svg" alt="" width="112" height="112">
  <h1>Trochee</h1>
  <p>A keyboard-driven Matrix client for the terminal, with one-to-one audio calls.</p>

[![CI](https://github.com/DimitriiTrater/trochee/actions/workflows/ci.yml/badge.svg)](https://github.com/DimitriiTrater/trochee/actions/workflows/ci.yml)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
</div>

Trochee is an independent fork of [iamb](https://github.com/ulyssa/iamb).
It keeps iamb's Vim-style editing, split windows, encrypted messaging, threads,
spaces, image previews and multiple profiles. You can start a voice call in a
direct chat and keep talking while you switch tabs.

**Status: alpha.** Helix-style selection-first editing is planned. See the
[roadmap](#roadmap) and [report issues here](https://github.com/DimitriiTrater/trochee/issues).

## Build and run

Install Rust 1.96 or newer with [rustup](https://rustup.rs/), a C/C++ toolchain
and CMake. Platforms without pre-generated miniaudio bindings also need libclang.

```sh
git clone https://github.com/DimitriiTrater/trochee.git
cd trochee
cargo build --locked
```

Create `~/.config/trochee/config.toml` on Linux (or `trochee/config.toml`
under your system's configuration directory). Replace the example ID with yours:

```toml
[profiles.personal]
user_id = "@me:example.org"
# url = "https://matrix.example.org"  # If automatic discovery fails
```

Run `cargo run --locked` and sign in. To install the `trochee` command, use
`cargo install --locked --path .`.

### Coming from iamb

Trochee uses separate configuration, cache and data directories. On Linux,
if you already have an iamb configuration, you can copy just the settings:

```sh
cfg="${XDG_CONFIG_HOME:-$HOME/.config}"
mkdir -p "$cfg/trochee"
cp -i "$cfg/iamb/config.toml" "$cfg/trochee/config.toml"
```

Review custom `dirs` paths so the two clients use separate databases. Copy
any included configuration files or custom themes you need. Existing `iamb://`
window URLs are accepted. Sign in and verify Trochee as a new Matrix device.

## Quick start

Press `Esc` to return to normal mode. Type a command and press `Enter`.

| Command | Action |
| --- | --- |
| `:chats` / `:dms` | Browse conversations or direct messages |
| `:join @user:example.org` | Open a direct chat |
| `:verify` | View verification requests |
| `:call` | Call the other person in the current direct chat |
| `:call answer` / `:call reject` | Respond to an incoming call |
| `:call mute` / `:call unmute` | Control your microphone |
| `:call hangup` | End a call from any tab |
| `:welcome` | Show keyboard shortcuts and common commands |

Calls use classic Matrix VoIP (`m.call.*`), WebRTC and Opus. Both clients need
to support this protocol. MatrixRTC / Element Call conferences use a different
protocol. Trochee opens the system microphone and speakers when the call connects.
Direct connections can reveal your IP address to the other person. Some networks
require a TURN relay, which Trochee requests from your homeserver.

Audio calls, desktop integration and bundled SQLite are enabled by default.
For a build without calls, run:

```sh
cargo build --locked --no-default-features --features bundled,desktop
```

## Documentation

- [Basic configuration](config.example.toml) and [full example](config.full.toml)
- `man ./docs/trochee.1` for commands and `man ./docs/trochee.5` for configuration
- [Themes](themes), [contributing](CONTRIBUTING.md) and [packaging](PACKAGING.md)

## Roadmap

- Add Helix-style editing: select a range, then apply an action.
- Add ringing feedback and audio device selection.
- Test call interoperability across more Matrix clients and networks.

## Origins and license

Trochee is maintained independently by [DimitriiTrater](https://github.com/DimitriiTrater).
It is based on [iamb](https://github.com/ulyssa/iamb) by Ulyssa Mello and
contributors. The original project does not maintain or endorse this fork.
The name refers to a trochee, the metrical opposite of an iamb.

Original software copyright 2024 Ulyssa Mello. Modified by DimitriiTrater for
Trochee. Distributed under the [Apache License, Version 2.0](LICENSE).
