# File finder

⌘P, or the ⌘P button in the title bar, opens the finder on the focused
pane's current directory (the home directory when that is unknown). It lists
every file under it and narrows the list as you type. Return opens the
selected file in NyX's [editor](editor.md), in a new tab that starts in that
directory; the tab closes when the editor exits. A file an editor in a tab
of the window has open already selects that tab instead (the editor stays
where it is, also when a text search found a line elsewhere in it). ⌘P again, Esc or a click
outside closes the finder.

⌘⇧F opens it to [search the text](#search-in-files) of those files instead.
The two tabs at the top right, Files and Text, show which it does; Tab
switches between them and keeps the query.

| Keys | Action |
|---|---|
| Typing | Filter the list, or search (input methods work too) |
| ↑ / ↓, ⌃P / ⌃N | Move the selection |
| PageUp / PageDown | Move it a page |
| ↩ or a click | Open the file in a new tab (in Text, at the line) |
| Tab | Switch between Files and Text |
| ⌘P / ⌘⇧F | Switch to Files / Text, or close when already there |
| ⌥C / ⌥W / ⌥R | Text: match case / whole words / regular expression |
| ⌫ | Delete the last character |
| ⌘V | Paste the first line of the clipboard into the query |
| Esc | Close |

## What it lists

Files under the directory, including hidden ones, but not what `.gitignore`,
`.ignore` or git's global excludes ignore (inside a repository or not), and
never `.git`. Only regular files are listed, and symlinks to them, which are
not followed: not FIFOs, sockets or devices. At the home directory,
`~/Library` is skipped. The listing stops at 500,000 files and says so, also
when it is shown again from the last listing.

The list runs on background threads and fills in as files are found; the
footer shows "scanning…" until it is complete. While it fills in, the
selection stays on the best match; once you move it, it stays on its file.
Opening the finder again on the same directory shows the last listing at
once while a new one replaces it in the background; when it does, a
selection you moved stays on the same file.

## How it matches

The letters you type must appear in the path in that order, not
necessarily next to each other: `fmain` finds `src/finder/main.rs`. Matches
that start a file or directory name, follow `_`, `-` or `.`, start a
camelCase word, or run together rank higher, and so do letters matched in the
file name rather than its directories. A `/` in the query matches the path as
a whole, without the preference for the name. Case is ignored, also beyond
ASCII (`école` finds `École.md`, letter by letter: `ß` does not find `SS`),
so `DatacheckScript` finds `datacheck_script.rb`; a file that has the
letters in the case you typed ranks a little higher. Accented letters only
match themselves: `e` does not find `é`. Spaces are ignored. With an empty query the
shortest paths come first. The matched letters are highlighted.

The count on the right is matching files / files listed; the list shows the
best 300.

## Recent files

NyX remembers the files you open from the finder (from either tab), for
each directory it was opened on: the last 50, for the last 200 directories.
With an empty query they come first, the last one at the top and marked
"recent", so ⌘P then Return reopens the file you opened last, also before
the first listing of a directory has found it: the listing looks for the
recent files first, on its background thread, and shows those it lists
(not the ignored ones). With a query
they rank a little higher: a recent file wins over one that matches as well
or nearly as well, never over a clearly better match. A file that a finished
listing no longer has is forgotten; a listing that stopped at 500,000 files
forgets nothing. The list is kept in
`~/Library/Application Support/Nyx/recent.json`; delete it to start over.
Several NyX processes share it: each adds what it opened and forgot to the
file as it is at that moment, so none drops what another added. A file
written by another version of NyX is left as it is, and files opened
meanwhile are not saved.

## Search in files

In the Text tab (⌘⇧F, or Tab in the finder) the query is searched for in the
contents of the files the finder lists, with ripgrep's libraries. Each row
is a matching line: its number on the left, the line with the matches
highlighted (cut around the first one when long, without its indentation),
and the file under it. Rows are in path order, then line order, and only
ever added at the end while the search runs, so the selection stays put.
Return or a click opens the file at that line and column.

The query is plain text, and the search ignores case unless the query has an
uppercase letter. The toggles next to the tabs change that, by click or key:

| Toggle | Key | |
|---|---|---|
| Aa | ⌥C | Match case exactly |
| ab | ⌥W | Whole words only |
| .* | ⌥R | The query is a regular expression (Rust syntax, as ripgrep's) |

A regular expression that does not parse shows why in red in the footer.
Nothing is searched for under two characters. Only regular files are read:
binary files (those with a NUL byte), files over 16 MB, FIFOs and devices
are skipped. The search stops at 5,000 matching
lines and says so ("5,000+ matches in 312 files"); the footer shows the
counts and "searching…" while it runs, and "in the first 500,000 files" when
the listing stopped there.

The search runs on background threads, starts 40 ms after the last key and
is stopped by the next one. It searches the finder's listing: the last one
when the finder is opened again on the same directory, else, on the first
open, the one being made, once it is complete (it says "searching…" until
then).

## The editor

The file opens in NyX's built-in editor, `nyx edit` (see
[editor.md](editor.md)), run directly without a shell.

To use another editor, set `editor` in the `[finder]` table of the
[config](configuration.md), as a command line such as `"nvim"` or
`"zed --wait"`. NyX runs it through your shell as a login shell with
`-i -c`, so variables and `PATH` set in its startup files (`.zprofile`,
`.zshrc`, ...) apply, as do variables from `[env]` in the config; the file
is added as the last argument. `VISUAL` and `EDITOR` are not used. When the
command cannot be found, the tab says so and closes on Return. A match from
the Text tab opens at its line in the editors that take one on the command
line (vi, vim, nvim, nano, emacs, micro, kak, Helix, Zed, Sublime Text, VS
Code, Cursor and more), and at its column in those that count columns the
same way (Helix, Zed, Sublime Text, VS Code and its kin, see
[editor.md](editor.md)); others get the file alone.

A restored session brings such a tab back as an ordinary shell in the same
directory.
