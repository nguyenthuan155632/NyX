# Configuration

NyX reads `~/.config/nyx/config.toml`. Every key is optional:

```toml
font_family = "Menlo"
font_size = 13.0      # 6 - 72
ligatures = true      # the font's coding ligatures (->, !=, >=), if it has any
padding = 14.0        # space around the text of each pane, in points
scrollback = 10000
option_as_alt = true
cols = 160            # size of a new window, in cells; never larger than the screen
rows = 40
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
watermark = true      # the NyX mark behind the text

# [finder]
# editor = "nvim"     # what ⌘P opens files in; NyX's own editor when unset

# [editor]
# wrap = "auto"       # long lines in `nyx edit`: "auto" (prose wraps), "on", "off"

# [preview]
# open = "source"     # Markdown, HTML, CSV from the finder, sidebar, ⌘-click: "source" or "preview"
# network = false     # let HTML files load from the network

# [browser]
# links = "system"    # where a ⌘-clicked web link opens: "system" (your browser) or "nyx"
# search = "https://duckduckgo.com/?q="  # what the address row puts before words to search for
# agent_profile = "shared"  # logins of the pages agents open: "shared" (yours) or "separate"
# agent_engine = "webkit"   # what shows the pages agents open: "webkit" or "chrome"
# block_ads = true    # block requests to known ad and tracking hosts in web pages

# [voice]
# language = "vi"     # the language you speak; found out from the speech when unset
# model = "scribe_v3_live"  # or "scribe_v2_realtime"
# pause = 0.8         # with ⇧⌘M: seconds of silence that end a piece of speech, 0.3 - 3.0
# idle = 60           # seconds without words until voice turns itself off, 5 - 3600

# [remote]
# enabled = true      # paired phones can reach NyX; the Phone panel (⇧⌘I) writes this
# port = 47600        # where they do
# show_pages = true   # they may look at the web pages and windows of NyX
# show_screen = false # and at the whole screen
# take_pictures = true # they may send pictures and files; the Phone panel writes these three
# ask_usage = true    # NyX may ask Anthropic and OpenAI how much of your limits is used, for a phone
# workspaces = ["~/workspaces"]   # they may start a session in each folder in these
# models = { claude = ["claude-opus-5-6"], codex = ["gpt-6.2-sol"] }  # offered first for one

# [council]
# preview = true        # Councils of several agents, which are not finished
# policy = "checkpoints"
# wake_limit = 20       # offered where you let NyX wake the agents
# [council.limits]
# turns = 4             # of one agent about one point

# [colors]
# foreground = "#DDE3F0"
# background = "#0A0E1C"
# cursor     = "#6FE3B6"
# selection  = "#26324F"
# palette    = ["#1C2233", "..."]   # 16 ANSI colours: 8 normal, then 8 bright
```

Fill and blur changed with the glass controls are written
back to the `[glass]` table; the rest of the file is left as it is.

`watermark` is the NyX mark pressed into the background in the middle of the
window, behind the text and any coloured cell backgrounds. The button with
an N in the title bar turns it off and on for every window, and writes the choice here once it has
been turned off.

A setting NyX does not know, or a value of the wrong type, is skipped and the
rest of the file still applies; what was skipped is shown in the first pane
when NyX starts. Only a file that is not valid TOML at all is ignored as a
whole.

`shell` names a program on `PATH` or in the usual places (`/etc/paths`,
`/opt/homebrew/bin`, `/usr/local/bin`, `~/.local/bin`, ...), since NyX started
from the Dock has only the system's directories on its own `PATH`. Shells get
`LANG` for the system's language and region (as in Terminal) when NyX's own
environment sets no locale, and none of the variables of the terminal, editor
or coding agent NyX was started from (`CLAUDECODE`, `GIT_EDITOR`, `VSCODE_*`,
`NVIM`, `SHLVL`, ...). Variables in `[env]` are always set as written.

Files picked in the [finder](finder.md) (⌘P) open in NyX's own
[editor](editor.md). `editor` in `[finder]` names another one as a command
line (`"nvim"`, `"zed --wait"`), run through your login shell with the file
added as the last argument; an empty value means NyX's editor. `VISUAL` and
`EDITOR` do not change it.

`open` in `[preview]` says how Markdown, HTML and CSV files picked in the
finder or the sidebar, or ⌘-clicked, open: `"source"` in the editor, or
`"preview"` as a [preview](preview.md) (a file opened at a line still opens
in the editor). Images always open as previews. `network = true` lets HTML
files load images, scripts and styles from the network; the previews NyX
makes of Markdown, CSV and images never do.

`links` in `[browser]` says where a web link ⌘-clicked in a terminal opens:
`"system"` in your default browser, or `"nyx"` in a web pane. Text typed in a
web pane's address row that is not an address is searched for: `search` is
the address of the search, up to where the words go. It must start with
`http://` or `https://`, otherwise the default is used.

`agent_profile` says whose cookies and logins a page has that an agent
opens. With `"shared"` they are yours: the agent can read and do what you
can on every site you are signed in to, once that site is allowed. With
`"separate"` agents have logins of their own (see
[Logins](browser.md#logins)). A change counts for pages opened after it. It counts for the pages of a
[Browser Swarm](browser-swarm.md#cookies-and-logins) too, but for those that were made with
logins of their own.

`agent_engine` says what shows a page that an agent opens with a plain
`nyx web open`: `"webkit"` or `"chrome"`. **In a Chrome page agents act without
asking you**, and have the logins of the Chrome profile, not yours:
`agent_profile` does not count there (see [Chrome pages](browser.md#chrome-pages)).
⌥⌘E switches it while NyX runs and writes it here. Pages that are open stay
what they are. The pages of a [Browser Swarm](browser-swarm.md#engines-and-blocked-sessions)
do not go by it: they are in WebKit unless Chrome was asked for.

`block_ads` keeps web pages from loading anything from hosts known for ads
and tracking. The shield in the address row turns it off for one site.

What you set for a site while you browse is not in the config: its zoom, its
ads, and whether it may always use your camera, microphone or location are in
`site-permissions.json` in NyX's data folder. Delete a site's entry there,
while NyX is not running, to be
[asked again](browser.md#camera-microphone-and-location).

`[voice]` is about [voice typing](voice.md) (hold Fn, or ⇧⌘M). `language` is a code such
as `"vi"` or `"en"`; the button at the right end of the status bar changes it
here, and writes `""` for Auto. `pause` and `idle` outside their ranges are moved to the
nearer end. The key of the service is not in the config: it is the
`ELEVENLABS_API_KEY` variable of your shell.

`[remote]` is about [phones](remote.md#on-the-mac) that follow and answer your agents, through
Tailscale.
Without `enabled` nothing listens until you open the Phone panel, which writes `true`;
**Turn off** in the panel writes `false`. Another `port`, for NyX and for Tailscale, is for when 47600 is taken: pair
your phones again after you change it.
`show_pages`, `show_screen` and `take_pictures` are the three switches at the bottom of the panel, for what a phone
may [look at](remote.md#looking-at-the-mac) and whether it may
[send pictures and files](remote.md#pictures-and-files-from-a-phone) to an agent or a terminal.

`ask_usage` is for a phone that wants to know [how much of the limits](remote.md#usage) of your subscriptions is used. NyX then asks
Anthropic and OpenAI, each with the login that Claude Code or Codex keeps on this Mac, and sends it to nobody else. With `false`
no login is read and nobody asked, and a phone is told only what the status lines of agents in your panes say. It is
read when NyX starts. Anything else than `true`, such as `"false"` or `0`, counts as `false`, with a warning. So does a config file that
cannot be read, and one that is no valid TOML still turns it off where it says so.

`workspaces` are the folders that hold your projects. Each folder directly in one of them is offered on a phone
for a [new session](remote.md#folders-with-projects), also when it is not open. A path begins with `~/` or `/`, and
the first 16 are used. A phone can add others, which NyX keeps in `remote-choices.json` in its data folder, and not here.
One that a phone added and that you write here as well is yours from the next start: a phone cannot take it out any more.
`models` are ids of models that are offered before the [others](remote.md#a-new-session), as `claude --model` and
`codex -m` take them, 20 for each. Both are read when NyX starts.

`wrap` in `[editor]` says whether NyX's editor wraps long lines: `"auto"`
wraps Markdown, plain text and other prose but not code, `"on"` and `"off"`
every file. `nyx edit --wrap` / `--no-wrap` and ⌥Z in the editor go over it.

`[council]` is about [Councils](command-line.md#councils), in which several agents work out one plan. They are off without
`preview = true`, and then NyX makes no folder for them and does nothing. What they keep is in `councils` in NyX's data folder.
`policy` (`"manual"`, `"checkpoints"`, `"adaptive"`, `"autonomous"`) and `[council.limits]` (`turns`, `rounds`, `minutes`, `experiments`) are
what a new one has when you say nothing else. `wake_limit` is how often NyX may wake its agents once you allow that,
which is asked for each Council. All are read when NyX starts.

Ligatures come from the font: Menlo has none, while fonts such as
JetBrains Mono or Fira Code join `->`, `!=`, `>=` and the like. They are
drawn over the same cells as the characters they replace, so the grid,
selection and copy are unchanged. Cells of different colours or styles, and
the block cursor, are never joined. Set `ligatures = false` to draw each
character on its own.

`terminal_name` is what NyX answers when a program asks for the terminal's
name and version (XTVERSION, `CSI > q`). Some programs choose features, such
as inline images, by that name; set it only if you know what the program
expects. It must be 1 to 64 printable ASCII characters, otherwise the default
is used.

`restore_session` brings back the windows, their size and position, tabs
(and the names given to them), splits and each pane's working directory when NyX starts; a new shell starts
in each pane, and a pane that had a file open in NyX's editor opens it
again at the same line and column ([editor](editor.md#after-a-restart)). The session is kept in
`~/Library/Application Support/Nyx/session.toml`, which only your user can
read, saved shortly after each change and when NyX quits. Closing every window yourself ends the session, so
the next start opens a single fresh window. A directory that no longer exists
falls back to your home, and a window that was on a screen that is gone opens
where macOS puts new windows.

---

[Back to the README](../README.md)
