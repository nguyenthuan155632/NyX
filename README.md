<p align="center">
  <img src="assets/icon-1024.png" width="128" alt="Nyx icon">
</p>

<h1 align="center">Nyx</h1>

<p align="center">
  A small, fast, GPU-rendered terminal for macOS.<br>
  Glass window, tabs, splits and a command palette, in about 7,000 lines of Rust.
</p>

<p align="center">
  <img src="docs/screenshots/splits.png" width="820" alt="Nyx with two panes">
</p>

## Why Nyx

Most terminals grow until they are a platform. Nyx goes the other way: it does
the things a terminal is used for every day, does them fast, and leaves the
rest out.

- **It opens instantly.** The shell is started before the window exists, fonts
  and the GPU are set up on background threads, and the first frame is drawn
  before the window is shown. Your prompt is waiting for you, not the other way
  round.
- **It keeps up with output.** Nyx has its own terminal engine, written for
  this app: 16-byte cells, fast paths for runs of plain text, colour sequences
  and scrolling into history, and a reader thread that never waits for the
  renderer. In the tests below it finishes the same output two to three times
  sooner than Ghostty.
- **It is its own code, top to bottom.** The escape-sequence parser, the grid,
  the pty layer and the image protocols are three small crates in this
  repository. The engine has no dependencies and no `unsafe`.
- **It is quiet when idle.** Nothing is polled and nothing blinks. An idle Nyx
  uses 0% CPU.
- **It looks like one thing.** One translucent window with its own tab bar,
  status bar, palette and controls, drawn by the same renderer as the text.
- **It is small enough to read.** The app is about 8,000 lines of Rust in
  thirteen files, and the engine crates about 16,000 more. No plugin system, no scripting language, no settings UI to
  maintain.

## Features

**Window**
- Translucent "glass" background with adjustable fill and blur (⌘⇧O), with
  Clear, Default, Frosted and Opaque presets
- Tabs in the title bar, with overflow scrolling when there are many
- Split panes, right and down, nested as deep as you like, with draggable
  dividers and dimming of inactive panes
- Status bar with git branch and changed-file count, the running program,
  how the last command ended and how long it took, grid size and frame
  time; programs can add their own segments (see [Status bar](#status-bar))
- Session restore: after a quit or a restart, windows, tabs, splits and each
  pane's directory come back (running programs and scrollback do not)

**Terminal**
- xterm-compatible emulation with 256 colours and truecolor, alternate screen,
  mouse reporting and bracketed paste
- Bold, italic, underline, strikethrough, dim and inverse; wide characters,
  combining marks and colour emoji, with skin tones, flags and ZWJ sequences
  kept in one double-width cell
- 10,000 lines of scrollback by default
- Selection by drag, word (double-click) and line (triple-click); ⌘-click to
  open links (held ⌘ underlines the link under the pointer)
- Application keypad mode; the bell bounces the Dock icon when the window is
  in the background
- Input method support, including Vietnamese Telex, in panes and in the palette
- Inline images with the kitty graphics protocol and the iTerm2
  `OSC 1337 ; File=` protocol: PNG, JPEG, GIF (first frame) and raw RGB/RGBA,
  sized in cells or pixels, layered under or over text, scrolling with the
  text into scrollback. Kitty's Unicode placeholders (U+10EEEE cells that
  full-screen programs and multiplexers move around as text) are supported.
  Animation, relative placements and Sixel are not.

**Command palette**
- ⌘K opens a fuzzy-searchable list of every command, with its shortcut

<p align="center">
  <img src="docs/screenshots/palette.png" width="410" alt="Command palette">
  <img src="docs/screenshots/glass.png" width="410" alt="Glass controls">
</p>

## Performance

Measured on an Apple M4 Pro, macOS 26, against Ghostty 1.3.1, both in a
94×29 window. The machine was in normal use during the runs, so read the
numbers as a comparison, not as absolutes.

**Startup** (process launch until the first command of a minimal shell runs,
six launches each)

| | Nyx | Ghostty |
|---|---|---|
| Median | 19 ms | 204 ms |
| Range | 18–21 ms | 201–214 ms |

Nyx puts its first frame on screen 110–125 ms after launch.

**Throughput** (`cat` of a file, then a cursor-position round trip so every
byte has been processed; median of six runs, lower is better)

| Input | Nyx | Ghostty | |
|---|---|---|---|
| 50 MB of plain ASCII lines | 0.21 s | 0.47 s | 2.2× |
| 30 MB of truecolor text | 0.15 s | 0.44 s | 2.9× |
| 20 MB of mixed Unicode | 0.09 s | 0.17 s | 2.0× |
| `seq 1 2000000` | 0.10 s | 0.18 s | 1.8× |
| 20 MB of cursor addressing | 0.12 s | 0.24 s | 2.0× |

The macOS pseudo-terminal hands a terminal about 1 KB per read, which caps
what any terminal can do end to end. The engine on its own parses the same
files at 350–770 MB/s, so most of what is left is the kernel.

**Memory and idle.** A new window uses about 100 MB (Ghostty: 122 MB). After
the runs above, with a full 10,000-line scrollback, Nyx held 124–132 MB and
Ghostty 146 MB. Idle, Nyx uses no CPU at all.

You can reproduce the engine numbers:

```sh
python3 benches/gen_data.py benches/data     # creates about 135 MB of input
cargo bench --bench engine -- parse          # parser and grid only
cargo bench --bench engine -- full           # through a real pty
```

## How it compares

Nyx is not trying to replace a full-featured terminal. It is for people who
want the core of one, fast, on a Mac.

| | Nyx | Larger terminals |
|---|---|---|
| Platforms | macOS only | usually several |
| Size | about 8,000 lines of app code, 16,000 of engine | tens to hundreds of thousands |
| Configuration | one short TOML file | large option surface |
| Tabs, splits, palette | built in | built in or via a multiplexer |
| Translucent window with live controls | built in | varies |
| Ligatures | yes, when the font has them | often |
| Scripting, plugins, settings UI | no | often |
| Inline images | kitty and iTerm2 protocols | often |

If you rely on a scripting API or Linux and
Windows builds, a larger terminal is the better choice today.

## Install

Requires macOS 13 or later and a Rust toolchain.

```sh
git clone https://github.com/nguyenthuan155632/Nyx.git
cd Nyx
scripts/bundle.sh --install    # builds Nyx.app and copies it to /Applications
```

To build without installing, run `scripts/bundle.sh` (the app is written to
`target/Nyx.app`), or run straight from the source tree with
`cargo run --release`.

The app is signed ad hoc, not notarised.

### Command line

```sh
nyx setup path         # once: link `nyx` into ~/.local/bin
nyx                    # open the current directory
nyx ~/work/project     # open a directory
nyx --tab src          # as a tab in the front window instead
```

Run as `/Applications/Nyx.app/Contents/MacOS/nyx setup path` the first time.
`nyx [DIR]` opens a new window with the shell in DIR (the current directory
when none is given; relative paths are taken from where you run it) and
returns at once. If Nyx is running, the window opens there; otherwise Nyx
starts, restores the last session as usual and opens DIR on top of it. A
path that is not a directory is an error and opens nothing. Started from
Finder or the Dock, Nyx behaves as before; `open -a Nyx --args DIR` opens
DIR like `nyx DIR` (relative paths are taken from `/`).

Only one Nyx runs at a time, so two of them never restore and overwrite the
same session: the app holds `nyx.lock` in `~/Library/Application Support/Nyx`
and takes requests on `nyx.sock` next to it. A development build run while
the app is open (`cargo run`) still starts, but without restoring or saving
the session, as does a Nyx that cannot take the lock for any other reason.

## Shortcuts

| Keys | Action |
|---|---|
| ⌘K | Command palette |
| ⌘T / ⌘N | New tab / new window |
| ⌘W | Close pane, then tab, then window |
| ⌘D / ⌘⇧D | Split right / split down |
| ⌘⌥ + arrows | Move focus between panes |
| ⌘1 – ⌘8, ⌘9 | Go to tab / last tab |
| ⌘⇧[ / ⌘⇧] | Previous / next tab |
| ⌘⇧O | Glass controls |
| ⌘⇧K | Clear scrollback |
| ⌘C / ⌘V | Copy / paste |
| ⌘= / ⌘− / ⌘0 | Font size: larger / smaller / reset |
| ⇧PageUp / ⇧PageDown / ⇧Home / ⇧End | Scroll |

The command palette lists every command.

## Status bar

The bar under the panes shows what Nyx knows about the focused pane, and
only what it knows (nothing is shown in place of a missing value):

- the git branch, with `±N` for N changed files;
- the program in the foreground, while it is not the shell itself;
- how the last command ended, e.g. `✓ 1.2s` or `✗ 127 · 3m 05s`, when the
  shell marks commands with OSC 133 (`C` when a command starts, `D;<exit>`
  when it ends);
- the number of panes, when there is more than one;
- segments set by programs (below), after Nyx's own items.

On the right are the grid size and frame time; glass fill and blur appear
for two seconds after you change them.

Branch, changed files and the foreground program are refreshed at most once
a second per pane, when the focused pane prints something.

The last-command item needs the shell to mark commands. `nyx setup zsh`
adds this to `~/.zshrc` (see [Setup](#setup)); or add it yourself:

```zsh
_nyx_preexec() { printf '\e]133;C\a' }
_nyx_precmd() { printf '\e]133;D;%s\a' "$?" }
preexec_functions+=(_nyx_preexec)
precmd_functions=(_nyx_precmd $precmd_functions)
```

### Segments from programs

A program sets a segment of its pane with the user-variable sequence used by
iTerm2 and WezTerm, naming it `nyx_status_<key>` and giving the text in
base64; an empty value clears it:

```sh
printf '\e]1337;SetUserVar=nyx_status_build=%s\a' "$(printf 'build: ok' | base64)"
printf '\e]1337;SetUserVar=nyx_status_build=\a'
```

- Segments belong to the pane and go when it closes; the bar shows the
  focused pane's, ordered by key.
- A segment set while a command runs (between OSC 133 `C` and `D`) is
  removed when that command ends, so a tool's segments do not outlive it.
  Without OSC 133 they stay until cleared.
- At most 8 segments per pane; keys up to 32 characters of `A-Z a-z 0-9 _ -`;
  text up to 80 characters, on one line (control characters and newlines
  become spaces). Longer segments are cut with `…`, and those that would get
  too narrow are left out, last key first.

Write the sequence only to your own output, as part of what your program
prints. Written to the pane's terminal from another process (a status line
or hook command running beside a program that is redrawing), it can land in
the middle of one of that program's own sequences, and the rest of that
sequence shows up as text. From another process, use `nyx segment` instead:

```sh
nyx segment build 'build: ok'   # set
nyx segment build               # clear
```

It hands the segment to the app over the socket that `nyx DIR` uses
(`nyx 1 segment <pane> <key>` and a newline, then the text), and never
touches the terminal. Each shell Nyx starts has the variables it needs:

- `NYX_PANE`: the pane, as `<app pid>:<pane id>`; requests for a pane of
  another app (a shell that outlived its Nyx, in tmux say) are ignored;
- `NYX_SOCKET`: the app's socket;
- `NYX_BIN`: the `nyx` binary of the running app, so scripts need not find
  it on `PATH`.

Segments set this way follow the same rules as above (one set while a
command runs goes when it ends). `nyx segment` needs neither `jq` nor
`base64` and returns at once; outside Nyx, or when the app is not there, it
does nothing and exits 0, and it never starts the app.

Nyx sets these variables only when it listens on the socket: the app in
Nyx.app does, while a development build run outside the bundle does so only
when no other Nyx is running (the one that runs owns the socket). In a
shell without them, segments go through the terminal as before.

[`scripts/nyx-segment.sh`](scripts/nyx-segment.sh) `<key> [text]` does
this for you (no text clears): with `NYX_PANE`, `NYX_SOCKET` and an
executable `NYX_BIN` it runs `"$NYX_BIN" segment`. Without them (an older
Nyx, or a development build that does not listen) it falls back to writing
the sequence to `/dev/tty`, or, when it runs without a controlling terminal
(as the status line and hook commands of coding agents do), to the terminal
of the nearest ancestor process that has one: the pane the agent runs in.
That fallback can garble the output of a program redrawing in the pane at
the same moment. Outside Nyx it does nothing. The samples below use it and
need `jq`; `scripts/test-status-scripts.sh` checks them against the data in
`scripts/fixtures/` (it sets `NYX_STATUS_TTY`, which makes the script write
the sequence to that file).

### Setup

`nyx setup` makes the Claude Code and Codex segments below work in one step:

```sh
nyx setup              # scripts, Claude Code and Codex
nyx setup --dry-run    # show what would change
nyx setup --remove     # undo
```

It installs the three scripts (built into the app) in
`~/.config/nyx/scripts`, sets them as the Claude Code status line in
`~/.claude/settings.json` (with a `SessionEnd` hook that clears the segment
when a session ends) and adds the three Codex hooks to
`~/.codex/config.toml`, changing nothing else in those files. Claude Code
and Codex are skipped when their directory does not exist; name targets to
do only some of it (`nyx setup claude`). Run it again after updating Nyx to
update the installed scripts.

| Target | What it does |
|---|---|
| `scripts` | install or update the scripts in `~/.config/nyx/scripts` |
| `claude` | `statusLine` and a `SessionEnd` hook in `~/.claude/settings.json` (or `$CLAUDE_CONFIG_DIR`) |
| `codex` | `SessionStart`, `Stop`, `SessionEnd` hooks in `~/.codex/config.toml` (or `$CODEX_HOME`) |
| `zsh` | the OSC 133 marks above, in a marked block of `~/.zshrc`; not by default |
| `path` | a `nyx` link to the app's binary in `~/.local/bin`; not by default |

| Option | |
|---|---|
| `--dry-run` | print what would change, change nothing |
| `--remove` | remove what setup added (all targets when none are named) |
| `--force` | replace a status line, or a `nyx` in the bin directory, that is not Nyx's |
| `--bin-dir DIR` | put the `nyx` link in DIR instead of `~/.local/bin` |

Setup is safe to run again: what is already in place is left as it is. A
file it changes is first copied next to itself as
`<name>.nyx-backup-<UTC time>` (never over an earlier backup), and written
in one step, only if nothing else changed it meanwhile; a symlinked file
(dotfiles) is changed where the link points. A symlink to a missing file, a
read-only file or a directory where a file belongs is reported and left
alone. An existing status line other than Nyx's is kept unless you pass
`--force`; setup then remembers it in `~/.config/nyx/setup-state.json`, and
`--remove` puts it back. It warns when `jq`, which the
scripts need, is not on `PATH`, and when the bin directory is not on `PATH`.
Codex runs hooks only when its hooks feature is on (see `codex features list`).

The entries setup writes are the ones below, with the scripts' full path;
use them to set things up by hand.

### Claude Code

[`scripts/statusline-nyx.sh`](scripts/statusline-nyx.sh) is a
[Claude Code status line](https://code.claude.com/docs/en/statusline) that
puts the model, context use, session cost and, for subscribers, 5-hour and
7-day rate-limit use in the segment `claude`, e.g.
`Opus · ctx 8% · $1.23 · 5h 23% · 7d 41%`, and prints the same text as
Claude Code's own status line. `nyx setup claude` enables it; by hand, in
`~/.claude/settings.json`:

```json
"statusLine": { "type": "command", "command": "~/.config/nyx/scripts/statusline-nyx.sh" },
"hooks": {
  "SessionEnd": [
    { "hooks": [{ "type": "command", "command": "~/.config/nyx/scripts/nyx-segment.sh claude \"\"" }] }
  ]
}
```

The `SessionEnd` hook clears the segment after `/exit`, `/clear` or when
Claude Code ends otherwise; without it the last status stays in the bar.

### Codex

[`scripts/codex-nyx-hook.sh`](scripts/codex-nyx-hook.sh) is a
[Codex hook](https://learn.chatgpt.com/docs/hooks). Codex passes it the model
and the session's rollout file; from the last `token_count` event there it
shows the model, context use and the rate-limit windows in the segment
`codex`, e.g. `gpt-6-luna · ctx 4% · 5h 6% · 7d 21%`. It updates when a
session starts and after each turn, and clears when the session ends.
`nyx setup codex` adds the hooks; by hand, in `~/.codex/config.toml`, this
and the same for `Stop` and `SessionEnd`:

```toml
[[hooks.SessionStart]]
[[hooks.SessionStart.hooks]]
type = "command"
command = "/Users/you/.config/nyx/scripts/codex-nyx-hook.sh"
```

The rollout format is not documented by Codex; if it changes, the segment
falls back to the model name alone.

## Configuration

Nyx reads `~/.config/nyx/config.toml`. Every key is optional:

```toml
font_family = "Menlo"
font_size = 13.0
ligatures = true      # the font's coding ligatures (->, !=, >=), if it has any
padding = 14.0        # space around the text of each pane, in points
scrollback = 10000
option_as_alt = true
cols = 100            # initial window size, in cells
rows = 30
# shell = "/bin/zsh"  # defaults to your login shell; quoted like a shell line
#                     # ("zsh -c 'tmux new -A -s main'") or as words (["fish", "-l"])
image_memory = 320    # MiB of decoded inline images kept per terminal
# terminal_name = "nyx 0.1.0"  # XTVERSION reply; defaults to "nyx <version>"
restore_session = true  # reopen the last session's windows, tabs and splits

# [env]                # extra environment variables for every shell
# EDITOR = "nvim"

[glass]
fill = 0.55           # 0.20 - 1.0
blur = 36             # 0 - 60
dim_inactive = true

# [colors]
# foreground = "#DDE3F0"
# background = "#0A0E1C"
# cursor     = "#6FE3B6"
# selection  = "#26324F"
# palette    = ["#1C2233", "..."]   # 16 ANSI colours: 8 normal, then 8 bright
```

Fill and blur changed with the glass controls or a palette preset are written
back to the `[glass]` table; the rest of the file is left as it is.

A setting Nyx does not know, or a value of the wrong type, is skipped and the
rest of the file still applies; what was skipped is shown in the first pane
when Nyx starts. Only a file that is not valid TOML at all is ignored as a
whole.

`shell` names a program on `PATH` or in the usual places (`/etc/paths`,
`/opt/homebrew/bin`, `/usr/local/bin`, `~/.local/bin`, ...), since Nyx started
from the Dock has only the system's directories on its own `PATH`. Shells get
`LANG` for the system's language and region (as in Terminal) when Nyx's own
environment sets no locale, and none of the variables of the terminal, editor
or coding agent Nyx was started from (`CLAUDECODE`, `GIT_EDITOR`, `VSCODE_*`,
`NVIM`, `SHLVL`, ...). Variables in `[env]` are always set as written.

Ligatures come from the font: Menlo has none, while fonts such as
JetBrains Mono or Fira Code join `->`, `!=`, `>=` and the like. They are
drawn over the same cells as the characters they replace, so the grid,
selection and copy are unchanged. Cells of different colours or styles, and
the block cursor, are never joined. Set `ligatures = false` to draw each
character on its own.

`terminal_name` is what Nyx answers when a program asks for the terminal's
name and version (XTVERSION, `CSI > q`). Some programs choose features, such
as inline images, by that name; set it only if you know what the program
expects. It must be 1 to 64 printable ASCII characters, otherwise the default
is used.

`restore_session` brings back the windows, their size and position, tabs,
splits and each pane's working directory when Nyx starts; a new shell starts
in each pane. The session is kept in
`~/Library/Application Support/Nyx/session.toml`, saved shortly after each
change and when Nyx quits. Closing every window yourself ends the session, so
the next start opens a single fresh window. A directory that no longer exists
falls back to your home, and a window that was on a screen that is gone opens
where macOS puts new windows.

## How it works

- **Engine.** `crates/nyx-vt` is the terminal: a table-driven parser, a ring
  of 16-byte cells with scrollback and reflow, selection, and a damage list
  that tells the renderer which rows changed. It depends only on the standard
  library.
- **Shell I/O.** `crates/nyx-pty` starts the shell and moves bytes: one thread
  reads the pty into a lock-free buffer, another feeds the engine, and a window
  resize reaches the grid at the exact point in the output where the shell saw
  it, so a redraw in progress is never laid out at the wrong size.
- **Images.** `crates/nyx-images` implements the kitty and iTerm2 image
  protocols on top of the engine, decodes off the main thread and keeps images
  attached to their text when lines rewrap.
- **Renderer.** `src/render.rs` draws with wgpu on Metal: an instanced
  rounded-rectangle pipeline for the chrome and a glyph atlas for text, with
  rows cached by content so an unchanged line costs nothing.
- **Chrome.** `src/ui.rs` is a pure function from window state to rectangles,
  labels and hit regions, which keeps it easy to test.
- **Startup.** `src/startup.rs` spawns the shell first and loads fonts and the
  GPU device in parallel.

## Development

```sh
cargo test --release --workspace     # app, engine, pty and image tests
cargo clippy --release --all-targets --workspace
```

`tests/event_loop.rs` runs the reader and parser threads against a real pty.
The engine has its own suite in `crates/nyx-vt/tests`, including a
differential test that replays random input through a reference
implementation and compares the screens.

The app icon is drawn by `scripts/make-icon.swift`; run
`swift scripts/make-icon.swift` from the project root to regenerate it. The
design boards the interface was built from are in `design/`.

## Licence

Nyx is released under the [Apache License 2.0](LICENSE).

## Acknowledgements

Nyx stands on [wgpu](https://wgpu.rs),
[winit](https://github.com/rust-windowing/winit) and
[cosmic-text](https://github.com/pop-os/cosmic-text).
