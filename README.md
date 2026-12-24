<p align="center">
  <img src="assets/icon-1024.png" width="128" alt="NyX icon: a terminal prompt inside a glowing solar eclipse">
</p>

<h1 align="center">NyX</h1>

<p align="center">
  <b>The fast terminal for macOS.</b><br>
  Opens in 19 ms. Finishes heavy output two to three times sooner than Ghostty.<br>
  Glass window, tabs, splits, a file finder, a sidebar and an editor, all built in.
</p>

<p align="center">
  <img src="docs/screenshots/splits.png" width="820" alt="NyX with two panes, the matching prompt, the sidebar, finder and watermark buttons in the title bar, and the status bar showing the git branch, the pane count and a Claude Code segment with a usage gauge">
</p>

## Why switch to NyX

**Your prompt is ready before you are.** NyX starts the shell before the
window exists and draws the first frame before showing it. From launch to a
working prompt takes 19 ms. Ghostty takes 204 ms on the same machine.

**Output never makes you wait.** `cat` a 50 MB log, run a noisy build, scroll
a huge diff: NyX gets through it two to three times faster than Ghostty, in
less memory.

**It costs nothing when you are not using it.** No polling, no blinking, no
background work. An idle NyX uses 0% CPU.

**Everything is already there.** Tabs, splits, scrollback search, a file
finder with text search, a project sidebar, an editor, session restore and
inline images work out of the box. No
multiplexer to set up, no plugins to install, one short config file if you
want to change something.

**It shows what your coding agent is doing.** Claude Code and Codex put their
model, context use, cost and rate limits in NyX's status bar, next to your
git branch. One command sets it up.

**It looks like one thing.** A single translucent window whose tab bar,
status bar and controls are drawn by the same renderer as your text, with
live controls for how much of the desktop shows through.

## Faster, measured

Apple M4 Pro, macOS 26, against Ghostty 1.3.1, same window size.

| | NyX | Ghostty | |
|---|---|---|---|
| Launch to first prompt | **19 ms** | 204 ms | 10× faster |
| 50 MB of plain text | **0.21 s** | 0.47 s | 2.2× faster |
| 30 MB of truecolor text | **0.15 s** | 0.44 s | 2.9× faster |
| 20 MB of mixed Unicode | **0.09 s** | 0.17 s | 2.0× faster |
| `seq 1 2000000` | **0.10 s** | 0.18 s | 1.8× faster |
| Memory, new window | **100 MB** | 122 MB | 18% less |
| CPU when idle | **0%** | | |

How these were measured, and how to run them yourself:
[docs/performance.md](docs/performance.md).

## What you get

**A window worth looking at**
- Translucent glass background with live fill and blur controls (⌘⇧O)
- Tabs in the title bar, in three groups: terminal sessions, files and web
  pages, each in its own tray with its own +; the groups you are not using
  fold into chips when room runs short. A session's dot is mint, or orange when its
  last command failed; a file shows its type (RS, MD, RB…) and a grey dot
  while it has unsaved changes. Tabs are named after the file or the current
  directory; double-click one (or ⌘⇧R) to give it a name of your own
- The NyX mark pressed faintly into the background, with a button to hide it
- Splits, right and down, nested as deep as you like, with draggable dividers
- Session restore: quit, relaunch, and your windows, tabs, splits and
  directories are back, with files open in NyX's editor at the same line

<p align="center">
  <img src="docs/screenshots/editor.png" width="820" alt="The title bar with two tab groups, two terminal sessions on the left and three files on the right, above the sidebar and a Rust file open in NyX's editor">
</p>

<p align="center">
  <img src="docs/screenshots/glass.png" width="820" alt="The glass controls open under the title bar, with sliders for fill and blur">
</p>

**A terminal that handles everything you throw at it**
- Truecolor, mouse support and full xterm compatibility: vim, tmux, htop and
  the rest just work
- Colour emoji, wide characters and font ligatures, drawn correctly
- Inline images, with the kitty and iTerm2 protocols
- Input methods, including Vietnamese Telex, in panes, search and the finder
- 10,000 lines of scrollback, and search through all of it with ⌘F

**The keys you already know**
- ⌥← / ⌥→ jump by word, ⌘← / ⌘→ to the ends of the line, ⌘⌫ clears it
- ⌘↑ / ⌘↓ jump from prompt to prompt through your history
- ⇧↩ or ⌘↩ adds a new line without sending, in Claude Code and similar tools
- ⌘-click opens links, ⇧-click extends the selection
- ⌘-click a file path in the output (`src/main.rs:12:5`, a traceback's
  `File "x.py", line 3`, a `git diff` header) to open it in NyX's editor at
  that line, or a directory to open a tab there
- ⌘Q, ⌘W and the close buttons ask before ending a program that is still
  running, and name it

**A file finder**
- ⌘P lists every file under the current directory, skipping what .gitignore
  ignores. Type a few letters of a path, press Return, and the file opens in
  NyX's editor in a new tab. Files you opened lately come first.
- ⌘⇧F searches the text of those files with ripgrep's engine, with match
  case, whole word and regex toggles; Return opens the file at the line.
  See [docs/finder.md](docs/finder.md).

<p align="center">
  <img src="docs/screenshots/finder.png" width="410" alt="The file finder over two panes, listing the files that match a few typed letters">
  <img src="docs/screenshots/search.png" width="410" alt="The finder in Text mode: lines that contain the query, each with its file and line number">
</p>

**Command history**
- ⇧⌘H lists your shell's past commands, newest first. Type a few words to
  narrow it, press Return, and the command is at the prompt, ready to edit.
  See [docs/history.md](docs/history.md).

<p align="center">
  <img src="docs/screenshots/history.png" width="820" alt="The command history over a shell: past commands, the newest first, each with how long ago it ran">
</p>

**A sidebar**
- ⌘B shows the project's files on the left: the git root of the focused
  pane, with changed files tinted and ignored ones left out. Click a file
  to edit it in a new tab.
- Right-click a file or a folder to rename it, move it to the Trash, copy
  its path, reveal it in Finder, or make a new file, folder or terminal
  tab there. See [docs/sidebar.md](docs/sidebar.md).

**An editor of its own**
- `nyx edit FILE` edits a file right in the pane, with syntax highlighting
  for popular languages and the Mac keys you expect (⌘S, ⌘Z, ⌘C, ⌘F). Files
  picked in the finder, the sidebar or by ⌘-click open in it.
- Long lines wrap in Markdown and plain text (⌥Z switches it for any file),
  and a file changed by another program is reloaded, or asked about when
  you have changes of your own. See [docs/editor.md](docs/editor.md).

**Previews**
- Markdown, images, HTML and CSV shown as they are meant to be seen, in the
  pane: ⌘⇧V or the chip at the top right switches a file between its source
  and its preview, and images open as previews. Previews follow the file as
  you save it, and load nothing from the network. See
  [docs/preview.md](docs/preview.md).

<p align="center">
  <img src="docs/screenshots/preview-markdown.png" width="410" alt="A Markdown file shown as a page, with a heading, a paragraph and a table">
  <img src="docs/screenshots/preview-csv.png" width="410" alt="A CSV file shown as a table with numbered rows and numbers aligned to the right">
</p>
<p align="center">
  <img src="docs/screenshots/preview-html.png" width="410" alt="An HTML report shown as a browser would show it, with cards and a table">
  <img src="docs/screenshots/preview-image.png" width="410" alt="An image fitted to the pane, with its name, pixel size and file size under it">
</p>

**A status bar that knows things**
- Git branch and changed files, the running program, how the last command
  ended and how long it took
- Percentages from your tools, such as rate-limit use, drawn as gauges that
  turn orange from 75%
- A [prompt to match](docs/prompt.md), for Starship
- Claude Code and Codex: model, context use, cost and rate limits, set up with
  `nyx setup`
- Your own scripts can add segments with one command
- Voice typing: hold Fn, speak, let go, and the words are typed into the
  terminal (or ⇧⌘M, hands-free), with your own ElevenLabs key. See [docs/voice.md](docs/voice.md)

## NyX and the others

| | NyX | Other terminals |
|---|---|---|
| Launch to prompt | 19 ms | 204 ms (Ghostty) |
| Heavy output | 1.8–2.9× faster than Ghostty | |
| Idle CPU | 0% | varies |
| Tabs, splits, search, file finder, sidebar, editor | built in | built in, through a multiplexer, or another app |
| Coding-agent status in the bar | built in, one command | script it yourself, where a status bar exists |
| Glass window with live controls | built in | varies |
| Configuration | one short file | large option surface |

NyX is for the Mac only, and it has no plugin system or scripting language.
If you need Linux or Windows builds, or a scripting API, a larger terminal is
the better choice today.

## Install

Requires macOS 13 or later and a Rust toolchain.

```sh
git clone https://github.com/nguyenthuan155632/NyX.git
cd NyX
scripts/bundle.sh --install    # builds NyX.app and copies it to /Applications
```

The app is signed ad hoc, not notarised.

Then, if you like:

```sh
/Applications/NyX.app/Contents/MacOS/nyx setup path   # put `nyx` on your PATH
nyx setup                                             # Claude Code and Codex in the status bar
nyx ~/work/project                                    # open a directory from any shell
```

## Learn more

| | |
|---|---|
| [Shortcuts](docs/shortcuts.md) | Every key, plus search and prompt jumping |
| [File finder](docs/finder.md) | ⌘P: what it lists, how it matches, which editor opens the file |
| [Command history](docs/history.md) | ⇧⌘H: your shell's past commands, newest first, put back at the prompt |
| [Sidebar](docs/sidebar.md) | ⌘B: the project's file tree, its mouse and keys |
| [Git panel](docs/git.md) | ⇧⌘G: the working tree, commits, branches and pull requests in a side panel |
| [Editor](docs/editor.md) | `nyx edit`: the built-in editor, its keys and languages |
| [Preview](docs/preview.md) | ⌘⇧V: Markdown, images, HTML and CSV, their keys, and what a preview may do |
| [Browser](docs/browser.md) | ⌘L: web pages in a pane, with history, bookmarks and downloads, and what a program that drives one must ask you first |
| [Voice typing](docs/voice.md) | Hold Fn, speak, let go (or ⇧⌘M): the spoken commands, the key it needs |
| [Configuration](docs/configuration.md) | Fonts, colours, glass, shell, session restore |
| [Status bar](docs/status-bar.md) | What it shows, Claude Code and Codex, your own segments |
| [Prompt](docs/prompt.md) | A Starship prompt in the status bar's colours, and how to set it up |
| [Command line](docs/command-line.md) | `nyx DIR`, `--tab`, how one app serves every shell, listing and switching tabs |
| [Skills](skills/README.md) | Instructions that teach a coding agent to drive a web page with `nyx web` |
| [Performance](docs/performance.md) | The full benchmarks and how to reproduce them |
| [How NyX is built](docs/architecture.md) | The engine, the renderer, and how to work on the code |

## Licence

NyX is released under either of the [MIT licence](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), at your choice.

Unless you state otherwise, any contribution you submit for inclusion in NyX
is licensed the same way, without additional terms. The bundled copy of
winit in `vendor/winit` keeps its own licence (Apache-2.0).

## Acknowledgements

NyX stands on [wgpu](https://wgpu.rs),
[winit](https://github.com/rust-windowing/winit) and
[cosmic-text](https://github.com/pop-os/cosmic-text).
