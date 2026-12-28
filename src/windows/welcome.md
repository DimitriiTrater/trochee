# Welcome to Trochee!

Type `:chats` and press `Enter`. Choose a chat with `j`/`k` and press `Enter`.

## Helix-style editing

- `i` starts typing. `Enter` sends, `Ctrl-J` or `Shift-Enter` adds a line.
- Start a draft with `/` to see message commands. Try `/con` then `Tab` for `/confetti `.
- Type `@` to mention a room member. Filter by name or Matrix ID and cycle with `Tab` / `Shift-Tab`.
- `Esc` returns to Normal mode. Select first, then act: `wd` deletes a word.
- `x` selects a line, `%` the whole draft. `d` deletes, `c` changes, `y` copies.
- `v` extends a selection as you move. `Esc` keeps it; `;` collapses it.
- `C` adds a cursor below, `,` keeps only the primary cursor.
- `s` selects regex matches. `u` undoes an edit and `U` redoes it.

## Getting around

- `:` lists commands and aliases. Type to filter, cycle with `Tab` / `Shift-Tab`, press `Enter` to run.
- `Space b` or `:buffers` lists open chats. Type to filter, use arrows and `Enter` to switch.
- `Ctrl-D` in the picker closes a buffer. Closing a pane keeps its chat and draft available.
- Pause after `Space`, `g` or `Ctrl-W` to see possible next keys. `Esc` cancels.
- `Space w` then `h`/`j`/`k`/`l` moves between panes.
- `Ctrl-W m` switches between the draft and the timeline. Try `vkk` then `y` to copy three messages.
- `gg` and `ge` jump to the beginning and end. `/` searches, `n` repeats.
- `gn` and `gp` switch tabs. `Ctrl-W z` toggles full screen for the current window.

## Room Commands

- `:dms` will open a list of direct messages
- `:rooms` will open a list of joined rooms
- `:chats` will open a list containing both direct messages and rooms
- `:members` will open a list of members for the currently focused room or space
- `:spaces` will open a list of joined spaces
- `:join` can be used to switch to join a new room or start a direct message
- `:split` and `:vsplit` can be used to open rooms in a new window

## Audio calls (default builds)

- `:call` starts a one-to-one audio call in a direct chat
- `:call answer` and `:call reject` respond to an incoming call
- `:call mute` and `:call unmute` control the microphone
- `:call hangup` ends the call from any tab

## Verification Commands

The `:verify` command has several different subcommands for working with
verification requests. When used without any arguments, it will take you to a
list of current verifications, where you can see and compare the Emoji.

The different subcommands are:

- `:verify request USERNAME` will send a verification request to a user
- `:verify confirm USERNAME/DEVICE` will confirm a verification
- `:verify mismatch USERNAME/DEVICE` will cancel a verification where the Emoji don't match
- `:verify cancel USERNAME/DEVICE` will cancel a verification
- `:verify recover RECOVERYKEY` will recover your encryption secrets and verify this session

## Other Useful Commands

- `:welcome` will take you back to this screen

## Additional Configuration

You can customize Trochee in your `$CONFIG_DIR/trochee/config.toml` file, where
`$CONFIG_DIR` is your system's per-user configuration directory. For example,
this is typically `~/.config/trochee/config.toml` on systems that use the XDG
Base Directory Specification.

See `trochee(1)`, `trochee(5)` or <https://github.com/DimitriiTrater/trochee>.

Adapted from iamb.
