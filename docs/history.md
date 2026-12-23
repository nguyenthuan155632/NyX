# Command history

⇧⌘H opens your shell's past commands over the panes, the newest at the
top. Type to narrow the list; Return puts the selected command at the
focused pane's prompt without running it, so you can change it and press
Return yourself. ⇧⌘H again, Esc or a click outside closes it.

The **History** ⇧⌘H chip in the title bar, left of **Files** ⌘P, opens it too;
it shows wherever the tabs leave room for it.

<p align="center">
  <img src="screenshots/history.png" width="820" alt="The command history over a shell: past commands, the newest first, each with how long ago it ran">
</p>

| Keys | Action |
|---|---|
| Typing | Filter the list (input methods work too) |
| ↑ / ↓, ⌃P / ⌃N | Move the selection |
| PageUp / PageDown | Move it a page |
| ↩ or a click | Put the command at the prompt |
| ⌫ / ⌥⌫ / ⌘⌫ | Delete the last character / word / the whole query |
| ⌘V | Paste the first line of the clipboard into the query |
| Esc or ⇧⌘H | Close |

The command goes to the pane the way ⌘V pastes text: as a bracketed paste
when the program asked for one, so a shell does not run it, and with its
new lines when it has several lines. Over a [preview](preview.md) nothing
is pasted, as ⌘V pastes nothing there. ⌘P and the other shortcuts close
the history and run as usual; only one of the finder and the history is
open at a time.

## What it reads

The history file of your shell, read again each time the list opens, on a
background thread:

- **zsh**: `$HISTFILE`, else `.zsh_history` in `$ZDOTDIR` or your home.
  Plain lines and the extended format (`: <start>:<elapsed>;<command>`,
  with `setopt EXTENDED_HISTORY`) both work, and so do commands written on
  several lines and non-ASCII text.
- **bash**: `$HISTFILE`, else `~/.bash_history`. With `HISTTIMEFORMAT`
  set, bash writes a `#<time>` line before each command, which gives its
  age.
- **fish**: `fish/fish_history` in `$XDG_DATA_HOME`, else in
  `~/.local/share`.

The shell is the one in the `shell` setting of the
[config](configuration.md) when that is zsh, bash or fish, else `$SHELL`.
`$HISTFILE` counts only when NyX itself was started with it; shells
usually set it without exporting it, so the default place is what is read.
With another shell, or no file, the list says so and stays empty.

A shell writes its history when a command ends, or only when it exits,
depending on its options (in zsh, `INC_APPEND_HISTORY` or
`SHARE_HISTORY`; in bash, `history -a` in `PROMPT_COMMAND`). Commands
of a shell that has not written them yet are not in the list.

## Order and matching

Commands are sorted by when they ran, newest first; those without a time
keep their place in the file, later ones first. A command run more than
once shows once, where it ran last, and blank ones are left out. Typing
keeps that order: each word you type must occur in the command, in any
order, ignoring case (also beyond ASCII); the matching text is
highlighted. A command on several lines shows on one row, its lines joined
by `↵`, and is cut with "…" when it is wider than the row.

At the right of each row is how long ago it ran: "now", "5m", "3h", "2d",
then the day ("12 Dec"), with the year when it is more than a year old.
Commands without a time have none. The footer shows the file and the count
("1,234 commands", or "12 of 1,234 commands" while you type).

## Limits

Only the last 8 MB of the file are read, from the first whole command in
them, and the newest 20,000 different commands are kept.

---

[Back to the README](../README.md)
