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
- Status bar with git branch and changed-file count, shell, grid size and
  frame time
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
# shell = "/bin/zsh"  # defaults to your login shell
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
