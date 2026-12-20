# File finder

⌘P, or the ⌘P button in the title bar, opens the finder on the focused
pane's current directory (the home directory when that is unknown). It lists
every file under it and narrows the list as you type. Return opens the
selected file in NyX's [editor](editor.md), in a new tab that starts in that
directory; the tab closes when the editor exits. ⌘P again, Esc or a click
outside closes the finder.

| Keys | Action |
|---|---|
| Typing | Filter the list (input methods work too) |
| ↑ / ↓, ⌃P / ⌃N | Move the selection |
| ↩ or a click | Open the file in a new tab |
| ⌫ | Delete the last character |
| ⌘V | Paste the first line of the clipboard into the query |
| Esc or ⌘P | Close |

## What it lists

Files under the directory, including hidden ones, but not what `.gitignore`,
`.ignore` or git's global excludes ignore (inside a repository or not), and
never `.git`. Symlinks are listed but not followed. At the home directory,
`~/Library` is skipped. The listing stops at 500,000 files and says so.

The list runs on background threads and fills in as files are found; the
footer shows "scanning…" until it is complete. Opening the finder again on
the same directory shows the last listing at once while a new one replaces
it in the background.

## How it matches

The letters you type must appear in the path in that order, not
necessarily next to each other: `fmain` finds `src/finder/main.rs`. Matches
that start a file or directory name, follow `_`, `-` or `.`, start a
camelCase word, or run together rank higher, and so do letters matched in the
file name rather than its directories. A `/` in the query matches the path as
a whole, without the preference for the name. Case is ignored, so
`DatacheckScript` finds `datacheck_script.rb`; a file that has the letters in
the case you typed ranks a little higher. Spaces are ignored. With an empty query the
shortest paths come first. The matched letters are highlighted.

The count on the right is matching files / files listed; the list shows the
best 300.

## The editor

The file opens in NyX's built-in editor, `nyx edit` (see
[editor.md](editor.md)), run directly without a shell.

To use another editor, set `editor` in the `[finder]` table of the
[config](configuration.md), as a command line such as `"nvim"` or
`"zed --wait"`. NyX runs it through your shell as a login shell with
`-i -c`, so variables and `PATH` set in its startup files (`.zprofile`,
`.zshrc`, ...) apply, as do variables from `[env]` in the config; the file
is added as the last argument. `VISUAL` and `EDITOR` are not used. When the
command cannot be found, the tab says so and closes on Return.

A restored session brings such a tab back as an ordinary shell in the same
directory.
