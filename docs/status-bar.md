# Status bar

<p align="center">
  <img src="screenshots/splits.png" width="820" alt="The status bar under two panes: the NyX mark, branch, pane count and a Claude Code segment with a usage gauge">
</p>

The bar floats over the bottom of the window. After the NyX mark it shows
what NyX knows about the focused pane, and only what it knows (nothing is
shown in place of a missing value):

- `● Listening` and what is being said, while [voice typing](voice.md) is on.
  The bar keeps the same room for the words however many there are; one
  narrower than 900 points shows them after the other items, if there is room;
- the git branch, in a chip, with `±N` for N changed files;
- the program in the foreground, while it is not the shell itself, as a dot
  and its name (orange for `claude`, teal for `codex`, blue otherwise);
- how the last command ended, e.g. `✓ 1.2s` or `✗ 127 · 3m 05s`, when the
  shell marks commands with OSC 133 (`C` when a command starts, `D;<exit>`
  when it ends);
- the number of panes, when there is more than one;
- segments set by programs (below), after NyX's own items.

On the right are the grid size, the frame time and a button for the
[language of voice typing](voice.md#language), such as `Voice VI`; glass fill and blur appear
for two seconds after you change them. What NyX itself has to say, such as
which engine agents open pages in after ⌥⌘E, has the bar for six seconds, but
for `● Listening`.

A segment's parts are the pieces between ` · `. The first is its name; a
part with a percentage, such as `7d 4%`, is drawn after the others as a
gauge (name, bar, value) that turns orange from 75%.

When the window is too narrow for all of it, the bar gives way in steps:

1. the gauges lose their bars and keep name and value, and the language
   button keeps only its code;
2. long segment texts are cut with `…`; when some would get too narrow, the
   language button is left out, then those texts, last first;
3. the narrow bar: the mark, the branch and each segment's name on the left,
   the percentages on the right; the program, the last command, the pane
   count, the other parts of segments and the readouts are left out, and so
   is the language button unless there is room to spare.

Branch, changed files and the foreground program are refreshed at most once a
second per pane, when the focused pane prints something. Where `git status`
takes more than 150 ms, by the clock or of all processors together, as in a
repository of tens of thousands of files, what is printed has it run less
often: after 20 times as long as its last run took, and 15 seconds at the most.
It still runs at once when a command ends, the directory changes, a file is
saved in `nyx edit`, or you come to the pane. Of a shell that does not mark
commands (see below), only the end of one that printed for more than a second
is noticed.

In a repository whose own config (`.git/config` and what it includes) names
a program for `git status` to run, such as an fsmonitor hook or a clean
filter, only the branch is shown: NyX does not run `git status` there, so a
repository you merely `cd` into cannot run anything. Git LFS filters, and
filters set the same way in your global config, do not count.

The last-command item needs the shell to mark commands. `nyx setup zsh`
adds this to `~/.zshrc` (see [Setup](#setup)); or add it yourself:

```zsh
_nyx_preexec() { printf '\e]133;C\a' }
_nyx_precmd() { printf '\e]133;D;%s\a\e]133;A\a' "$?" }
preexec_functions+=(_nyx_preexec)
precmd_functions=(_nyx_precmd $precmd_functions)
```

The `A` mark (where the prompt starts) also keeps the prompt whole when the
pane's width changes, for example when the Git panel opens: NyX clears the
prompt and the shell draws it again for the new width, instead of the old
prompt being rewrapped (a right-aligned clock would land on a row of its own
and the redraw would leave blank rows behind). A shell that sends
`OSC 133 ; A ; redraw=0` keeps its prompt rewrapped as before; with
`redraw=last` only the prompt's last line is cleared. Without the mark, or
while a command runs, rows are rewrapped as usual.

Earlier prompts are not drawn again by the shell, so NyX lays them out
itself: once a prompt is finished (the `C` mark when a command starts, or
the next `D` when the line was empty), a line of it that the shell filled up
to the last column, with a run of blanks between a left part and a right
part (pills, then a clock), keeps its right part at the right edge on a width
change. Only the blanks between the two parts are added or taken away, so
colours and wide characters stay as they were and the old width gives back
the same rows. When the pane is too narrow for both parts side by side, one
blank stays between them and the line wraps as usual. Command output is
never changed this way, and a shell that sends no `C` mark keeps its old
prompts rewrapped as before. `nyx setup zsh` updates a
block an older NyX added; shells already open keep the old functions until
they are restarted.

## Segments from programs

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
  become spaces).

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
touches the terminal. Each shell NyX starts has the variables it needs:

- `NYX_PANE`: the pane, as `<app pid>:<pane id>`; requests for a pane of
  another app (a shell that outlived its NyX, in tmux say) are ignored;
- `NYX_SOCKET`: the app's socket;
- `NYX_BIN`: the `nyx` binary of the running app, so scripts need not find
  it on `PATH`.

Segments set this way follow the same rules as above (one set while a
command runs goes when it ends). `nyx segment` needs neither `jq` nor
`base64` and returns at once; outside NyX, or when the app is not there, it
does nothing and exits 0, and it never starts the app.

NyX sets these variables only when it listens on the socket: the app in
NyX.app does, while a development build run outside the bundle does so only
when no other NyX is running (the one that runs owns the socket). In a
shell without them, segments go through the terminal as before.

[`scripts/nyx-segment.sh`](../scripts/nyx-segment.sh) `<key> [text]` does
this for you (no text clears): with `NYX_PANE`, `NYX_SOCKET` and an
executable `NYX_BIN` it runs `"$NYX_BIN" segment`. Without them (an older
NyX, or a development build that does not listen) it falls back to writing
the sequence to `/dev/tty`, or, when it runs without a controlling terminal
(as the status line and hook commands of coding agents do), to the terminal
of the nearest ancestor process that has one: the pane the agent runs in.
That fallback can garble the output of a program redrawing in the pane at
the same moment. Outside NyX it does nothing. The status line of Claude Code
below uses it and needs `jq`; `scripts/test-status-scripts.sh` checks both against the data in
`scripts/fixtures/` (it sets `NYX_STATUS_TTY`, which makes the script write
the sequence to that file).

## Setup

`nyx setup` makes the Claude Code and Codex segments below work in one step:

```sh
nyx setup              # scripts, Claude Code and Codex
nyx setup --dry-run    # show what would change
nyx setup --remove     # undo
```

It installs the two scripts (built into the app) in
`~/.config/nyx/scripts`, sets them as the Claude Code status line in
`~/.claude/settings.json` (with a `SessionEnd` hook that clears the segment
when a session ends) and makes NyX the status line of Codex in
`~/.codex/config.toml`, changing nothing else in those files. Claude Code
and Codex are skipped when their directory does not exist; name targets to
do only some of it (`nyx setup claude`). Run it again after updating NyX to
update the installed scripts.

| Target | What it does |
|---|---|
| `scripts` | install or update the scripts in `~/.config/nyx/scripts` |
| `claude` | `statusLine` and a `SessionEnd` hook in `~/.claude/settings.json` (or `$CLAUDE_CONFIG_DIR`), and the [hooks that tell NyX what the agent does](agents.md#setting-it-up) |
| `codex` | the MCP server `nyx` and `tui.status_line_provider` in `~/.codex/config.toml` (or `$CODEX_HOME`), and the hooks that tell NyX what the agent does |
| `zsh` | the OSC 133 marks above, in a marked block of `~/.zshrc`; not by default |
| `path` | a `nyx` link to the app's binary in `~/.local/bin`; not by default |

| Option | |
|---|---|
| `--dry-run` | print what would change, change nothing |
| `--remove` | remove what setup added (all targets when none are named) |
| `--force` | replace a status line, or a `nyx` in the bin directory, that is not NyX's |
| `--bin-dir DIR` | put the `nyx` link in DIR instead of `~/.local/bin` |

Setup is safe to run again: what is already in place is left as it is. A
file it changes is first copied next to itself as
`<name>.nyx-backup-<UTC time>` (never over an earlier backup), and written
in one step, only if nothing else changed it meanwhile; a symlinked file
(dotfiles) is changed where the link points. A symlink to a missing file, a
read-only file or a directory where a file belongs is reported and left
alone. An existing status line other than NyX's is kept unless you pass
`--force`; setup then remembers it in `~/.config/nyx/setup-state.json`, and
`--remove` puts it back. Another status line provider of Codex is kept in the
same way, but `--force` leaves it in the backup only. It warns when `jq`, which the
scripts need, is not on `PATH`, and when the bin directory is not on `PATH`.

The entries setup writes are the ones below, with the scripts' full path;
use them to set things up by hand.

## Claude Code

[`scripts/statusline-nyx.sh`](../scripts/statusline-nyx.sh) is a
[Claude Code status line](https://code.claude.com/docs/en/statusline) that
puts the model, context use, session cost and, for subscribers, 5-hour and
7-day rate-limit use in the segment `claude`, e.g.
`Opus · ctx 8% · $1.23 · 5h 23% · 7d 41%`, and prints the same text as
Claude Code's own status line. It also hands NyX the limits as numbers, for
[a phone that asks](remote.md#usage). `nyx setup claude` enables it; by hand, in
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

## Codex

The segment `codex` has the model, how much it reasons with the service tier
(as in Codex's own footer), context use, session cost and the use of the
rate-limit windows, e.g.
`GPT-6.2 Sol · low fast · ctx 14% · $0.32 · 5h 6% · 7d 21%`. It is there as soon
as Codex is open, then without `ctx`, which starts with the first turn. It
follows a change of model, a turn and `/new` within about two seconds, and is
cleared as soon after Codex ends. The cost is left out when Codex does not
tell it, as with a ChatGPT plan.

Codex 0.180 asks an MCP server for a status line of your own, about
once a second. `nyx setup codex` makes the `nyx` of the app that server; by
hand, in `~/.codex/config.toml`:

```toml
[tui]
status_line_provider = { server = "nyx", tool = "statusline" }

[mcp_servers.nyx]
command = "/Applications/NyX.app/Contents/MacOS/nyx"
args = ["codex-statusline"]
```

It is no hook, so Codex does not ask you to trust it. The hooks that tell NyX
what the agent does, which setup adds to the same file, are: Codex asks about
them at its next start, and again when they change or move in the file. The
segment does not depend on them. They depend on the status line: without it NyX
does not know which pane they are of.

What this changes in Codex:

- NyX draws the footer. It has the items chosen with `/statusline`, but for
  those Codex does not tell a status line about, such as the git branch, the
  pull request and the progress of a task. To have the built-in footer back,
  and no segment, choose *Default status line* in `/statusline`. NyX then does not
  know the conversation either.
- `/mcp` lists the server `nyx`, and the model sees its name. Its only tool
  does nothing.
- A Codex that was open before setup, or before NyX was updated, has to be started
  again. The server in the background can stay.

Codex runs its sessions in a server in the background, which goes on when the
terminal is closed and has the environment of the pane it was first started
from. So NyX does not go by `NYX_PANE` there, but looks for the Codex in a
terminal that shows the session: by its arguments, its directory, when it
started and in which terminal something was typed last. When several in the same
directory leave a doubt, no segment is shown until one of them is typed in.
The same tells NyX [which agent the pane has](agents.md#which-pane-a-codex-is-in), and
where its hooks go. Hooks run in that server, too, which is why the hook script of earlier versions,
`codex-nyx-hook.sh`, set the segment of another pane or of none. Setup
takes its hooks out of the file. The script stays in `~/.config/nyx/scripts` for
sessions that are still open; `nyx setup --remove` deletes it.

---

[Back to the README](../README.md)
