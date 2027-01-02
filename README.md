<p align="center">
  <img src="assets/icon-1024.png" width="128" alt="NyX icon: a terminal prompt inside a glowing solar eclipse">
</p>

<h1 align="center">NyX</h1>

<p align="center">
  <b>The fast terminal for macOS.</b><br>
  Opens in 19 ms. Finishes heavy output two to three times sooner than Ghostty.<br>
  Tabs, splits, a file finder, an editor, a Git panel and a web browser, all built in.<br>
  Hold Fn and speak to type. Let your coding agent drive a web page while you watch.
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
finder with text search, a project sidebar, an editor, previews, a Git panel
with pull requests, a web browser, session restore and inline images work out
of the box. No multiplexer to set up, no plugins to install, one short config
file if you want to change something.

**It shows what your coding agent is doing.** Claude Code and Codex put their
model, context use, cost and rate limits in NyX's status bar, next to your
git branch. One command [sets it up](#4-connect-claude-code-and-codex).

**Your coding agent gets a browser you can see.** A program in a terminal
opens a web page beside it with `nyx web`, reads it as text, clicks and
types. You watch every step, are asked before it submits a form or types a
password, and take the page over with one key.

**You can talk to it.** Hold Fn, say what you want, let go: the words are
typed at the prompt, in a shell or in Claude Code and Codex.

**It has a remote for your phone.** With NyX for Android you answer an agent,
start a new one, type in a terminal or commit while you are away from the Mac,
and see how much of your limits is left. See
[NyX on your phone](#nyx-on-your-phone).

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
- A new window has 160 by 40 cells, or as many as the screen has room for;
  `cols` and `rows` in the [config](docs/configuration.md) change that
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
  <img src="docs/screenshots/preview-html.png" width="410" alt="An HTML report shown as a browser would show it, with cards, a chart and a table">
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
- Your own scripts can add segments with one command.
  See [docs/status-bar.md](docs/status-bar.md).

**A Git panel**
- ⇧⌘G shows the repository of the focused pane in a panel on the right:
  the branch and how far it is from its upstream, the changed files, and
  commit, push, pull and fetch without leaving the window.
- ⌫ discards what is not staged of a file, after asking, and `z` takes that
  back. What was discarded is kept on this Mac for up to 14 days.
- Pull requests on GitHub, read through `gh`: lists for Open, Mine, Review
  requested and Draft, a new pull request, and a review of the changed
  files, unified or split, with what you have viewed kept.
- The history with its graph, and the local and remote branches with how far
  each is ahead and behind. ⇧⌘\ spreads the panel over the whole window.
  See [docs/git.md](docs/git.md).

**Reviews by your coding agents**
- Ask an agent in a terminal to "review this branch and show me what needs
  improvement". What it finds shows in the Git panel as it goes on, each
  finding over its lines in the diff, with the evidence, how bad it is and how
  sure the agent is.
- `n` and `p` go from one to the next, `o` opens the lines in the editor and
  ⌘[ goes back. When the code has changed since, a finding says that it is
  stale instead of pointing at the wrong lines.
- Several agents can review together. What two of them found is one row, with
  what each says of it.
- Acknowledge, assign, resolve or dismiss each with one key, and put a request
  to repair the ones you picked into Pilot's draft with ⇧F, or copy it. Nothing
  is repaired before you send that. It all stays on this Mac, in memory. See
  [docs/review.md](docs/review.md).
- What failed in a run of browser tests can be a finding too. It counts as
  repaired once the same check passes on a new build, and the first failure
  stays beside it. See
  [docs/browser-swarm.md](docs/browser-swarm.md#from-a-failure-to-a-repair).

<p align="center">
  <img src="docs/screenshots/review-swarm.png" width="410" alt="A finding made of a failed browser test, open in the Git panel, and the editor beside it with the lines it is about outlined and labelled with the finding's title">
  <img src="docs/screenshots/review-verified.png" width="410" alt="A terminal where a check of the repair was refused before the test ran again and taken after it passed on a new build, and the finding beside it, now verified, with the attempt that shows it">
</p>

<p align="center">
  <img src="docs/screenshots/git.png" width="820" alt="The Git panel beside a terminal: the branch and how far it is from its upstream, the commits with their graph, and the diff of the chosen commit">
</p>

**A web browser in a pane**
- ⌘L opens a web page in a tab of its own; ⇧⌘L opens one beside the
  terminal, and hides it and shows it again. Pages are shown by the system's
  WebKit, the engine of Safari, and keep you signed in from one start of NyX
  to the next.
- What a daily browser needs: history (⌘Y), bookmarks (⌥⌘B, ⇧⌘B), find in
  page (⌘F), downloads that never overwrite a file, printing, the page's
  source and the inspector, and private tabs (⌥⌘N) that leave nothing behind.
- Requests to some 600 hosts known for ads and tracking are not made; the
  shield turns that off for a site that needs it. A page asks you before it
  uses the camera, the microphone or your location.
- ⌘-click a link in a terminal to open it here instead of your default
  browser (`links = "nyx"` in the config). After a restart your pages are
  back where they were, with their history and how far you had scrolled.
- ⌥⌘L shows a page in Google Chrome instead, for sites that want it. See
  [docs/browser.md](docs/browser.md).

<p align="center">
  <img src="docs/screenshots/browser.png" width="820" alt="A shop page spread over the window, with the address row above it, a mint outline and a bar that say you are driving, and what was done on the page listed under it">
</p>

**Pages your coding agent can drive**
- `nyx web open ADDRESS` in a terminal opens a page to its right for the
  program that ran it. It then reads the page as text, names what is on it
  by references such as `e14`, and clicks, types, presses keys, scrolls and
  waits for what it expects: `nyx web read`, `click e14`, `type e4 "…"`,
  `wait --text "3 results"`.
- You see who is driving: a bar under the address names the program and its
  last steps, the pane's outline is purple while an agent drives, orange
  while it waits for you and mint while you drive, and what it clicks is
  outlined on the page.
- It must ask first. Before an agent opens another site, submits a form,
  types into a password field, downloads a file or gives the page a file,
  NyX shows you exactly what would go where, and you allow it or not.
- ⌘. takes the page over at once; ⇧⌘. hands it back, and the agent is told
  which fields you edited.
- It need not look at whole screenshots: it can read only a part of a page,
  only what changed, or the words in a picture of one element, recognised on
  this Mac. Several steps go in one command (`nyx web batch`), and steps that
  worked can be kept and run again (`nyx web flow`).
- In a Chrome page (`nyx web open --chrome`) an agent is not stopped by any
  prompt, in a Chrome profile of NyX's own that is never your browser's.
  Read [what that means](docs/browser.md#chrome-pages) before you sign in
  there.
- Several pages at once: an agent gives each of its subagents a page of its
  own (`nyx web swarm`), up to 8 at a time, with your logins or, with
  `--isolated`, one of its own. The **Swarm** chip in the title bar (⇧⌘S) lists
  what every one is at; you can look at its page, take it over, cancel it or stop
  them all. See
  [docs/browser-swarm.md](docs/browser-swarm.md).
- [Skills](skills/README.md) teach Claude Code, Codex and Cursor the
  command, and how to keep a guide to a site as they drive it. See
  [docs/command-line.md](docs/command-line.md#web-pages).

<p align="center">
  <img src="docs/screenshots/web-agent.png" width="820" alt="A terminal on the left where a program ran nyx web commands, and the page it drives on the right, outlined in amber while NyX asks whether the agent may type into a password field">
</p>

<p align="center">
  <img src="docs/screenshots/swarm.png" width="410" alt="The list of browser workers under the Swarm chip: four tests of one run, two running and two queued, with buttons to inspect, take over, cancel, pause and stop">
  <img src="docs/screenshots/swarm-inspect.png" width="410" alt="Two sessions of one run side by side, each in a page of its own and signed in as another user of the same shop">
</p>

**Voice typing**
- Hold Fn (the 🌐 key), speak, and let go: what you said is typed into the
  terminal pane that has the keys. ⇧⌘M turns voice on
  hands-free, where a short pause ends each piece, and off again.
- The words are typed at the prompt as you say them. Said alone, "send" or
  "gửi" presses Return, "clear" or "xoá" clears the line, and "stop
  listening" or "tắt mic" turns voice off. Voice never presses Return by
  itself.
- A button at the end of the status bar picks the language: detected, or one
  of Vietnamese, English, Japanese, Chinese, Korean, French, German, Spanish,
  Portuguese and Russian.
- Speech becomes text at ElevenLabs, with your own key in
  `ELEVENLABS_API_KEY`. The sound of your microphone goes there while voice
  is on, and nowhere else; ElevenLabs bills by the second, so voice turns
  itself off after a minute without words. See [docs/voice.md](docs/voice.md).

**Point at it and ask**
- ⇧⌘P, or **Pilot** in the title bar, opens Pilot: click a line in a terminal, in the editor or in a diff, or
  an element of a web page, and a second one if you need two. Then type or
  say what you want, such as "make A look like B".
- You see all that is shared before it goes. Return puts it in the prompt of
  the Claude Code or Codex you chose, and you send it there yourself.
- The agent can point back: a mark in its colour, with a few words, on the
  very thing it talks about (`nyx pilot point`), and nothing more than that.
  See [docs/pilot.md](docs/pilot.md).

<p align="center">
  <img src="docs/screenshots/pilot.png" width="820" alt="Pilot's strip under a terminal: two targets picked in its text, A over seven lines and B over one of them, a question that names both, the agent it goes to, and the buttons to copy it or put it in that agent's prompt">
</p>

**A command for your scripts**
- `nyx DIR` opens a directory from any shell, `nyx edit FILE:LINE` edits a
  file in the terminal and `nyx preview FILE` shows one as a preview.
- `nyx tabs` lists the running app's tabs and `nyx tab` switches between
  them, for scripts and other programs. See
  [docs/command-line.md](docs/command-line.md).

## NyX on your phone

NyX for Android is a remote for the NyX on your Mac, not a terminal of its own:
what you see and type on the phone is in the panes that are open on the Mac.

<p align="center">
  <img src="docs/screenshots/phone-terminal.png" width="820" alt="Four screens of NyX for Android. Pairing: the Mac's name in Tailscale and three of the six characters of the code. The workspace: an agent that waits to run a command, with buttons to approve or deny it, above the tabs and panes of a window. A terminal with two pictures among its text and a row of keys under it. Voice typing over a terminal, with the spoken words and the git command they will be typed as">
</p>

**Pair it once**
- **Phone** in the title bar (⇧⌘I) shows a code of six characters, good for two
  minutes. Type it, scan the QR code beside it, or send yourself the link
  (**Copy link**).
- The two talk over your own [Tailscale](https://tailscale.com) network, which
  has to be on at both ends. Nothing listens until you open that panel the first
  time, and then only on the Mac itself: Tailscale leads your phone there, and
  nothing is open to the internet.
- What they say is encrypted from end to end, with a key of its own for each
  phone. There is no account and no server of ours.

**What you can do from it**
- **Terminals.** See your windows, tabs and panes with what runs in each. Open
  one to type, paste, read back, split or close it. Pictures that a program
  draws there show too. Rename a tab or close it.
- **New sessions.** Start a terminal, Claude Code or Codex in a new tab: in a
  folder that is open or one of your projects, with the model, the effort and
  the first prompt you choose.
- **Agents, as a chat.** Claude Code and Codex answer in Markdown, with their
  steps folded and what the terminal shows between them: how long the agent
  thought and worked, a conversation that was compacted, an error of the API.
  Allow, deny or choose in the app or from the notification. What you send while
  the agent works shows as queued. Send it pictures and files, and complete its
  commands after a `/` and the skills of Codex after a `$`. You see its model,
  effort, context and cost, as far as it tells them, and each subagent of Claude
  Code has a conversation of its own to read.
- **Usage.** How much of the 5-hour and weekly limits of Claude Code and Codex
  is used, for each model where they count apart, and when they begin anew.
- **Changes and findings.** Read a diff, stage, commit, and discard with Undo. Go
  through what a review found, and have an agent repair it.
- **Look.** See a web page, a window of NyX or, once you allow it, a whole
  screen. In a page you can also tap, scroll and type. `nyx remote show` sends
  the phone a note, with a picture if you like, from a script or an agent.
- **Voice and notifications.** Speak instead of typing, with the speech
  recognition of the phone. Notifications come over the same connection, without
  a push service.
- **Themes.** Light, dark, or one of twelve others, each with terminal colours
  of its own.

<p align="center">
  <img src="docs/screenshots/phone-agent.png" width="820" alt="Four conversations with Claude Code on the phone. A finished answer with a list and a block of code, its steps folded into single lines, and under it how long the agent worked and a recap. A question whether it may run a database migration, with the command, Approve once, Deny and a field for another reply. Three subagents in one card: one working, one done and one failed. What the terminal shows between answers: a conversation that was compacted, a scheduled task, a command that ended in the background, an error of the API and an interruption">
</p>

<p align="center">
  <img src="docs/screenshots/phone-changes.png" width="820" alt="Four more screens of the phone. The changed files of a repository under a question whether to discard the changes to one, which are kept on the Mac for 14 days. A finding of a review under the lines it is about, with buttons to ask an agent to repair it, acknowledge it or dismiss it. A checkout page of the Mac with keys and a field to type into it. Notes that the Mac sent, two of them with a picture">
</p>

<p align="center">
  <img src="docs/screenshots/phone-more.png" width="820" alt="Four more screens of the phone. A new session: Shell, Claude Code or Codex, with the folder, the model, the effort, the mode and a first prompt. Usage: bars for the 5-hour and the weekly limit of Claude Code, one for a model of its own, and those of Codex, each with the time it begins anew. A conversation with Codex where a dollar sign was typed and two skills are offered. The list of themes, in the theme Radar">
</p>

**The Mac decides**
- The Phone panel has a switch for each: **Let phones see NyX's pages and
  windows** and **Let phones send pictures and files** are on until you turn them
  off, and **Let phones see the whole screen** is off until you turn it on.
- **Keep on the Mac** hides the pane of an agent: its terminal, what it says and
  what it asks. Private web pages are never shown.
- A new session starts only in a folder the Mac offers: those that are open,
  and the projects in the folders you name as `workspaces` under `[remote]` in
  the config file or add from the phone.
- For the limits, NyX asks Anthropic and OpenAI with the login that Claude Code
  and Codex keep on the Mac, and for nothing else. The phone gets percentages
  and times only. `ask_usage = false` under `[remote]` turns the asking off; the
  status lines of the agents still tell what they know.
- **Remove** cuts a phone off at once, and **Turn off** does it for all. A paired
  phone can type in your terminals as if you sat at the Mac, so pair only your own.

**Get it**
- There is no store release. You build the app from `android/` and install it
  yourself, on a 64-bit ARM phone with Android 8 or later: see
  [Set up NyX](#6-build-the-phone-app).
- For the chat, the agent needs the hooks that `nyx setup` installs. All that a
  phone can do and is told is in [docs/remote.md](docs/remote.md).

## NyX and the others

| | NyX | Other terminals |
|---|---|---|
| Launch to prompt | 19 ms | 204 ms (Ghostty) |
| Heavy output | 1.8–2.9× faster than Ghostty | |
| Idle CPU | 0% | varies |
| Tabs, splits, search, file finder, sidebar, editor | built in | built in, through a multiplexer, or another app |
| Git panel with pull requests and reviews | built in | another app |
| Web pages beside the terminal, driven by a coding agent while you watch | built in | another browser, and a tool to drive it |
| Terminals and agents from an Android phone | an app of its own, over your Tailscale network | another app or service |
| Voice typing into the prompt | built in, with your own ElevenLabs key | another app |
| Coding-agent status in the bar | built in, one command | script it yourself, where a status bar exists |
| Glass window with live controls | built in | varies |
| Configuration | one short file | large option surface |

NyX is for the Mac only, with the phone as its remote, and it has no plugin
system or scripting language.
If you need Linux or Windows builds, or a scripting API, a larger terminal is
the better choice today.

## Set up NyX

From nothing to a terminal that shows your agents and a phone that answers
them. Steps 1 to 3 give you the terminal. The rest is for Claude Code and Codex,
and for the phone: leave out what you do not use.

### 1. What you need

| For | You need |
|---|---|
| NyX | macOS 13 or later, Apple's command line tools (`xcode-select --install`) and a current Rust toolchain from [rustup](https://rustup.rs) |
| Claude Code in the status bar | `jq` (`brew install jq`) |
| Codex in the status bar | a Codex that takes a status line from a program: NyX was tried with 0.180 |
| The phone | [Tailscale](https://tailscale.com) with MagicDNS on the Mac and on the phone, and a 64-bit ARM phone with Android 8 or later |

Some features use what is on your Mac already, and are simply not there
without it: pull requests in the Git panel need GitHub's `gh`, signed in;
Chrome pages need Google Chrome, Chromium or Edge; voice typing needs an
ElevenLabs key.

### 2. Build and install the app

```sh
git clone https://github.com/nguyenthuan155632/NyX.git
cd NyX
scripts/bundle.sh --install
```

This builds NyX and puts it in `/Applications/NyX.app`, in place of one that is
there. The app is signed ad hoc, not notarised.

### 3. Put `nyx` on your PATH and start it

```sh
/Applications/NyX.app/Contents/MacOS/nyx setup path
open -a NyX
```

The first line links `nyx` into `~/.local/bin`. If your shell does not look
there, it prints the line to add to `~/.zshrc`. Type the commands from here on
in a pane of NyX.

With zsh, let it mark your commands too. The status bar then shows how the last
one ended and how long it took. It counts for shells you open afterwards:

```sh
nyx setup zsh
```

### 4. Connect Claude Code and Codex

```sh
nyx setup --dry-run    # shows what would change
nyx setup
```

| Part | What it does |
|---|---|
| `scripts` | puts the status scripts in `~/.config/nyx/scripts` |
| `claude` | sets the status line and adds hooks in `~/.claude/settings.json` |
| `codex` | adds the MCP server `nyx`, the status line and hooks in `~/.codex/config.toml` |

The status line feeds the status bar. The hooks tell NyX what an agent does and
asks, which the phone needs. An agent that is not on your Mac is skipped, and
`nyx setup claude` or `nyx setup codex` does only one. A file that is changed is
first copied beside itself, as `<name>.nyx-backup-<time>`. A status line of your
own is kept, unless you add `--force`.

**Codex needs two more steps:**

1. Quit every Codex that was open, and start it again in a pane of NyX.
2. Type `/hooks` in it and trust the hooks of NyX. Until you do, Codex does not
   run them. It asks again when they change.

NyX draws the footer of Codex from now on. Do not choose *Default status line* in
Codex's `/statusline`: the segment goes then, and NyX no longer knows the
conversation. More in [Status bar](docs/status-bar.md#codex).

### 5. Allow what macOS asks for

macOS asks when a feature is first used, not at the start. You can say no to
what you do not use.

| Permission | What it is for |
|---|---|
| Microphone | voice typing, and a web page or a program in a terminal that you let use it |
| Camera, Location | only a web page you let use them |
| Screen & System Audio Recording | only to show a whole screen on the phone, which is off until you turn it on and needs macOS 14 |

They are in System Settings › Privacy & Security. As the app is signed ad hoc,
macOS may want the microphone and the screen allowed again after you install a new
build.

For voice typing, also put your key, with the Speech to Text permission, in
`~/.zshrc`, and set **Press 🌐 key to** to **Do Nothing** in System Settings ›
Keyboard. Then hold Fn and speak. More in [Voice typing](docs/voice.md).

```sh
export ELEVENLABS_API_KEY="..."
```

### 6. Build the phone app

There is no store release. You need JDK 17 or newer, `adb`, and the Android SDK
with platform 35, build tools 35.0.0 and NDK 27.2.12479018. Say where the SDK is
in `ANDROID_HOME`, connect the phone by USB with USB debugging on, and in the
folder of NyX:

```sh
rustup target add aarch64-linux-android
cargo install cargo-ndk
cd android
./gradlew :app:assembleRelease
adb install -r app/build/outputs/apk/release/app-release.apk
```

More in [NyX for Android](android/README.md#building).

### 7. Pair the phone

1. Turn on Tailscale on the Mac and on the phone, in the same Tailscale network.
2. On the Mac, click **Phone** in the title bar (⇧⌘I). It shows a code of six
   characters and a QR code, good for two minutes. The first time, this also turns
   the remote on.
3. On the phone, open NyX and type the code or scan it.
4. Tap **Allow notifications** when the app offers it, to hear when an agent
   needs you.

The same without the panel, with a code and a link to open on the phone:

```sh
nyx remote pair
```

There is nothing to set up in Tailscale: NyX adds the one route it needs with
`tailscale serve`, on port 47600, and takes it away when you quit. It is open to
your Tailscale network only. The phone is connected when it has a green dot in
the Phone panel; on the phone, a silent notification says "Connected to" and the
name of your Mac. More in [The remote](docs/remote.md#on-the-mac).

### 8. Check that it works

- [ ] `nyx --version` prints a version.
- [ ] `nyx setup --dry-run` says "up to date" or "already set up" for each part
      you use.
- [ ] Start `claude` in a pane and send it a prompt: the status bar shows its model
      and context use.
- [ ] Start `codex` in a pane: the status bar shows its model within a few seconds.
- [ ] `nyx remote` prints `remote on`, and your phone with `Connected`.
- [ ] Open the agent on the phone: its conversation is there.
- [ ] Have the agent do something it must ask you for: the question comes to the
      phone, and your answer there lets it go on.

### Update NyX

In the folder of NyX:

```sh
git pull
scripts/bundle.sh --install
```

A NyX that runs stays the old one: quit it with ⌘Q and open it again. Then update
what setup installed, and start each Codex again:

```sh
nyx setup    # and `nyx setup zsh`, if you use it
```

If Codex asks about the hooks again, trust them again. Your phone stays paired.
Build and install its app again as in step 6.

### Remove NyX

Unpair the phones first, as `nyx setup --remove` also takes away the `nyx` command:

```sh
nyx remote                     # lists the phones
nyx remote remove "Pixel 9"    # unpairs one, by its name or id
nyx setup --remove             # takes out all that setup added
```

Then quit NyX and move `/Applications/NyX.app` to the Trash. Your settings stay in
`~/.config/nyx`, the session and other data in `~/Library/Application Support/Nyx`,
and the backups beside the files that setup changed.

A phone can also leave by itself, with **Unpair this Mac** in the settings of the app.

### When something does not work

| What you see | What to do |
|---|---|
| `nyx: command not found` | `~/.local/bin` is not on your PATH: do step 3 again and add the line it prints, then open a new tab |
| No segment for Claude Code | Install `jq`. If `nyx setup` says that there is another status line, `nyx setup claude --force` replaces it, and `--remove` brings it back |
| No segment for Codex | Start Codex again. Check that *Default status line* is not chosen in `/statusline`. With two Codex in one folder, type something in one, so that NyX can tell them apart |
| The phone says "Can't read this conversation" | NyX does not know the session. For Codex, do the same as in the line above; for Claude Code, run `nyx setup` |
| The phone shows the conversation of Codex, but no questions | Trust the hooks with `/hooks`. If they are trusted, the background server of Codex may have been started in another terminal: see [Setting it up](docs/agents.md#setting-it-up) |
| The phone says "Mac offline" | The Mac has to be awake with NyX open, and Tailscale on at both ends. `nyx remote` and the Phone panel say what is missing |
| The Phone panel says that Tailscale passes the port on to something else | Set another `port` under `[remote]` in the [config](docs/configuration.md), and pair again |
| The phone cannot show the whole screen | Turn on **Let phones see the whole screen** in the Phone panel and allow NyX under Screen & System Audio Recording, again after a new build |

## Learn more

| | |
|---|---|
| [Shortcuts](docs/shortcuts.md) | Every key, plus search and prompt jumping |
| [File finder](docs/finder.md) | ⌘P: what it lists, how it matches, which editor opens the file |
| [Command history](docs/history.md) | ⇧⌘H: your shell's past commands, newest first, put back at the prompt |
| [Sidebar](docs/sidebar.md) | ⌘B: the project's file tree, its mouse and keys |
| [Git panel](docs/git.md) | ⇧⌘G: the working tree, commits, branches and pull requests in a side panel |
| [Reviews by your agents](docs/review.md) | `g r` in the Git panel: what agents found, over its lines, and what becomes of it; [the command](docs/review-agents.md) they use |
| [Editor](docs/editor.md) | `nyx edit`: the built-in editor, its keys and languages |
| [Preview](docs/preview.md) | ⌘⇧V: Markdown, images, HTML and CSV, their keys, and what a preview may do |
| [Browser](docs/browser.md) | ⌘L: web pages in a pane, with history, bookmarks and downloads, and what a program that drives one must ask you first |
| [Browser Swarm](docs/browser-swarm.md) | Several pages driven at once from one terminal, a session for each |
| [Browser Swarm, measured](docs/browser-swarm-benchmark.md) | How much sooner tests are done with 2, 4 and 8 pages at once, what limits it and what it costs |
| [Driving a page](docs/browser-benchmark.md) | What `nyx web` saves an agent beside whole screenshots, measured, and where it does not |
| [Voice typing](docs/voice.md) | Hold Fn, speak, let go (or ⇧⌘M): the spoken commands, the language button, the key it needs |
| [Pilot](docs/pilot.md) | ⇧⌘P: point at text, lines or parts of a page, ask Claude Code or Codex about them, and what is shared |
| [Phones](docs/remote.md) | ⇧⌘I: pair a phone, what it is told and what it can do, and how the two talk |
| [NyX for Android](android/README.md) | Building the phone app, what works with a real Mac, and trying it without one |
| [Configuration](docs/configuration.md) | Fonts, colours, glass, shell, session restore |
| [Status bar](docs/status-bar.md) | What it shows, Claude Code and Codex, your own segments |
| [Prompt](docs/prompt.md) | A Starship prompt in the status bar's colours, and how to set it up |
| [Command line](docs/command-line.md) | `nyx DIR`, `--tab`, how one app serves every shell, listing and switching tabs, and all of `nyx web` |
| [Skills](skills/README.md) | Instructions that teach a coding agent to drive a web page with `nyx web`, to keep a guide to a site, and to show a review with `nyx review` |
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
