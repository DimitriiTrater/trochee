<div align="center">
  <img src="docs/trochee.svg" alt="" width="112" height="112">
  <h1>Trochee</h1>
  <p>A keyboard-driven Matrix client for the terminal, with one-to-one audio calls.</p>

[![CI](https://github.com/DimitriiTrater/trochee/actions/workflows/ci.yml/badge.svg)](https://github.com/DimitriiTrater/trochee/actions/workflows/ci.yml)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
</div>

Trochee is an independent fork of [iamb](https://github.com/ulyssa/iamb).
It combines Helix-style editing with split windows, encrypted messaging,
threads, spaces, image previews and multiple profiles. You can start a voice
call in a direct chat and keep talking while you switch tabs.

**Status: alpha.** See the
[roadmap](ROADMAP.md) and [report issues here](https://github.com/DimitriiTrater/trochee/issues).

## Build and run

Install Rust 1.96 or newer with [rustup](https://rustup.rs/), a C/C++ toolchain
and CMake. On x86-64 Linux and macOS, Trochee uses pre-generated miniaudio
bindings. On other targets, including Windows, install LLVM with libclang
(20 or 21 recommended) to generate the bindings during the build.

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
Review any editing macros: `visual` still works as an alias for `select`.
Move `operator-pending` mappings to `normal` or `select` and rewrite their
key sequences to select text first.

## Quick start

Type `:chats` and press `Enter`. Move with `j`/`k` and press `Enter` to
open a chat. Press `i` to write a message, `Ctrl-J` to add a line, and
`Enter` to send. `Esc` returns to Normal mode.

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

### Editing and navigation

Select first, then act. With the cursor on the first letter of `one two three`,
`wd` deletes `one `, `2wd` deletes `two `, and `v2wd` deletes both words.

| Keys | Action |
| --- | --- |
| `w` / `b` / `e` | Select to the next word start, previous word start or word end |
| `x` / `%` / `miw` | Select a line, the whole draft or the word under the cursor |
| `v` / `Esc` / `;` | Extend the selection, stop extending, or collapse to the cursor |
| `d` / `c` / `y` | Delete, change or copy the selection |
| `p` / `P` / `R` | Paste after, before or over the selection |
| `u` / `U` | Undo or redo |
| `C` / `,` | Copy the selection to the line below or keep just the primary cursor |
| `s` / `S` | Select matches or split the selection by a regular expression |
| `/` / `?` / `n` / `N` | Search forward or backward, then repeat or reverse the search |
| `gg` / `ge` | Jump to the beginning or end |
| `:` | List commands and aliases. Type to filter, cycle with `Tab` / `Shift-Tab`, then press `Enter` to run |
| `/` at the start of a draft in Insert mode | Show message commands and examples. Try `/con`, press `Tab`, then type your own message |
| `@` in Insert mode | Filter room members by display name or Matrix ID. Cycle with `Tab` / `Shift-Tab` and keep typing to accept the mention |
| `Space b` / `:buffers` | Filter open chats and threads, select with ↑/↓, switch with `Enter` or close with `Ctrl-D` |
| `Space w` or `Ctrl-W` then `h` / `j` / `k` / `l` | Focus the pane to the left, below, above or to the right |
| `Ctrl-W m` | Toggle between the draft and the timeline; use `v` then `k` or `j` and `y` to copy several messages |
| `Ctrl-W z` / `gn` / `gp` | Zoom the window, switch to the next or previous tab |

Closing a pane keeps the chat buffer open for the rest of the session. Return
to it to resume a reply or pick up where you were reading. The picker won't
close a buffer with an unfinished draft.

Pause after a prefix like `Space w` to see the next keys for the current mode,
including your own macros. `Esc` cancels the sequence. See the [full example](config.full.toml)
to configure the delay or opt into `w` as a window prefix.

### Audio calls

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

The [roadmap](ROADMAP.md) covers the remaining alpha milestones,
beta testing and the criteria for `0.1.0-rc.1`. MatrixRTC, group calls, Jitsi
and terminal video are planned for later releases.

## Origins and license

Trochee is adapted from [iamb](https://github.com/ulyssa/iamb) by Ulyssa Mello
and contributors. The two projects are maintained independently.
The name refers to a trochee, the metrical opposite of an iamb.

Original software copyright 2024 Ulyssa Mello.
Distributed under the [Apache License, Version 2.0](LICENSE).
