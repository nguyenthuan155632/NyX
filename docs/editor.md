# Editor

NyX has a text editor of its own: `nyx edit FILE` edits a file right in the
pane. It is a plain editor, like TextEdit: no modes, the Mac keys you
expect, and syntax highlighting for popular languages. Files picked in the
[finder](finder.md) open in it in a new tab, and the tab closes with the
file.

```sh
nyx edit src/main.rs        # open a file
nyx edit src/main.rs:120    # at line 120 (also FILE:LINE:COLUMN)
nyx edit src/main.rs:120:   # as grep -n and compilers print it, colon and all
nyx edit +120:5 -- a.rs:2   # line 120, column 5 of a file named "a.rs:2"
nyx edit notes.md           # a file that does not exist is made on the first save
nyx edit --wrap main.rs     # wrap long lines (--no-wrap: do not)
```

Markdown, HTML and CSV files can also be seen as a
[preview](preview.md): ⌘⇧V or the chip at the top right of the pane
switches between the source and the preview.

It runs in the terminal like any program, so it uses your font and the
window's glass shows through the text. The top line shows the file name,
its directory, a dot when there are unsaved changes, and the language; the
bottom line shows the cursor's line and column, the selection, the
indentation, the line endings and the encoding, "Wrap" while long lines
wrap, and messages such as "Saved".

## Keys

| Keys | Action |
|---|---|
| ⌘S | Save |
| ⌘W | Close; with unsaved changes it asks: ↩ save, D discard, Esc cancel |
| ⌘Z / ⌘⇧Z | Undo / redo (typing in a row undoes as one step; the oldest steps go once undo keeps more than 64 MB of text) |
| ⌘C / ⌘X / ⌘V | Copy / cut / paste; with nothing selected, copy and cut take the whole line |
| ⌘A | Select all |
| ⌘F | Find in the file |
| ⌘G / ⌘⇧G | Next / previous match (also ↩ / ⇧↩ in the find field) |
| ⌘L or ⌃G | Go to a line (`LINE` or `LINE:COLUMN`) |
| ⌘/ | Comment the selected lines out, or back in |
| Tab / ⇧Tab | Indent; with several lines selected, indent or outdent them all |
| ↩ | A new line, indented like the one before |
| ← → ↑ ↓ | Move by character and row (a wrapped line has several) |
| ⌥← / ⌥→ | Move by word |
| ⌥↑ / ⌥↓ | Move by paragraph |
| ⌘← / ⌘→, Home / End | Start / end of the row; again: start of the line's text (again: of the line) / end of the line |
| ⌘↑ / ⌘↓ | Start / end of the file |
| PageUp / PageDown | Move a page |
| ⌥Z | Wrap long lines, or stop wrapping them |
| ⇧ + any of the moves | Extend the selection |
| ⌫ / ⌦ | Delete the character before / after (in leading spaces, ⌫ goes back one indentation level) |
| ⌥⌫ / ⌥⌦ | Delete the word before / after |
| ⌘⌫ / ⌘⌦ | Delete to the start / end of the line |
| Esc | Drop the selection |

With the mouse: click to place the cursor, drag to select, double-click
selects a word and triple-click a line, ⇧-click extends the selection, and
the wheel scrolls.

## Long lines

Prose wraps: in Markdown, reStructuredText, plain text and files of no
language NyX knows, a line too long for the window goes on over as many
rows as it needs, broken after a space (a word longer than a row breaks
anywhere, never inside a character). The rows after the first start under
the line's indentation, so lists and indented code stay readable, and only
the first row has a line number. Code does not wrap: the view scrolls
sideways to follow the cursor.

⌥Z turns wrapping on or off for the file open (it needs Option to act as
Alt, NyX's default; elsewhere ⌥Z may type a character). `nyx edit --wrap`
and `--no-wrap` decide for a file from the start, and the
[config](configuration.md) for every file:

```toml
[editor]
wrap = "auto"            # prose wraps, code does not; or "on", "off"
```

With wrapping on, ↑ and ↓ go by row, keeping the column; Home and ⌘← go to
the start of the row, End and ⌘→ to its end (pressed again, to the line's);
PageUp and PageDown and the wheel go by rows; the window's width decides
where lines break, and a resize breaks them anew.

Find ignores case unless the query has a capital letter. It counts the
matches, marks them all, and wraps around at the end of the file. A match
is whole characters as shown: `cafe` does not match the start of `café`
written with a combining accent, nor does one flag's half and the next
one's half make a match.

The find and go-to fields close on any ⌘ or ⌃ key, which then acts on the
text (⌘W closes the editor from them).

In other terminals, which keep ⌘ for themselves, ⌃S saves, ⌃Q or ⌃W closes,
⌃F finds, ⌃G goes to a line and ⌃Z / ⌃Y undo and redo.

## The file changed on disk

The editor looks at the file about once a second (one `stat`), when its
pane gets the focus back, and right before it saves (then it reads the
file and compares its bytes, so a change that kept the file's size and
time is caught too). A file changed in the last 300 ms is left for a later
look, so a file another program is still writing (emptied, then written
again) is read once it is whole. When something else has changed the file
(`git checkout`, a formatter, another editor):

- Without unsaved changes, the editor reads it again at once and says
  "Reloaded"; the cursor keeps its line and column and the view its place.
  The reload is one step of undo: ⌘Z gives back what was there before.
- With unsaved changes, it leaves them alone and the bottom line says
  "File changed on disk" until that is settled. ⌘S then asks: O writes
  over the file, R reads it again and drops the changes, Esc does nothing;
  ⌘W while it asks makes the answer close the editor too. Undoing the
  changes reads the file at the next look.
- A file deleted (or no longer readable) stays open with a note on the
  bottom line and counts as unsaved, so closing asks; ⌘S writes it again.

A file written again with the same bytes, or only touched, is not a
change, nor is one changed into just what the buffer holds. The editor's
own saves are not either.

## Closing

Closing the editor's tab or pane any other way than ⌘W goes through the
editor too: the tab's close button, the window's close button and ⌘Q send
the editor ⌘W instead of ending it, so an editor with unsaved changes asks
its question (save, discard, cancel) and the tab is brought to the front
to show it. The tab closes once the editor has quit. With several editors,
each is asked in turn, and the window closes or NyX quits after the last;
cancelling in any of them (Esc, or a save that fails) calls off the whole
close. An editor without unsaved changes just quits. Other programs still
running in the panes (a build, an ssh session) are asked about first, in
NyX's usual question. An editor that neither quits nor asks within two
seconds gets that usual question instead.

While an editor's question is up, NyX waits for the answer as long as it
takes. Asking for the same close again (⌘Q again, or a second click on
the same close button) shows NyX's own question instead, "An editor is
still asking.", with Quit (or Close) and Cancel: going ahead closes the
editor without its answer, so what it has not saved is lost; Cancel goes
back to waiting for the editor. That is the way out when the question
can no longer be answered, say an editor killed while it asked on the
other side of an ssh session. A pane that is back at its shell's prompt
(the editor was killed at its question, or a file printed with `cat`
turned the editor mode on) is not waited for: it is closed like a shell.

Tabs, panes and windows opened while a close waits for an editor are not
closed without being asked either: when the editors are done, the new
panes go through the same steps (their editors are asked, their running
programs confirmed) before the tab, window or NyX closes. A quit keeps
the session as it was when ⌘Q was first pressed; what was opened while
it waited is not in it.

Held down, ⌘W, ⌘S, ⌘/ and the other ⌘ letter keys act once; the arrows,
the delete keys and ⌘Z / ⌘⇧Z repeat.

If the editor is ended anyway with unsaved changes (its pane's terminal
closed, NyX crashed or was killed, `kill` sent it SIGTERM or SIGHUP), it
writes them to a recovery copy next to the file, `.NAME.nyx-recover` (if
that exists already, `.NAME.nyx-recover-2` and so on, up to 9; it never
writes over the file itself or an older copy), readable by you only. The
next time the file is opened, the bottom line says where the copy is. Look
it over, take what you need and delete it: the editor does not delete it
for you.

## After a restart

With `restore_session` on (the default), a tab or pane that has a file
open in the editor comes back with the editor on that file, at the line
and column the cursor was on, in the same split and with the same name.
That holds for files opened from the finder, by ⌘-click, and with `nyx
edit` typed at a prompt; each comes back as an editor pane that closes
when the editor quits (the shell it was typed in is not restored under
it). A file that is gone by then gives a shell in its directory instead.
Unsaved changes are not brought back: quitting NyX asks about them first,
and an editor that was killed leaves a recovery copy (above). A pane
saved from NyX's own editor comes back in it even when `[finder] editor`
names another editor by then. Panes running another editor (`[finder]
editor`) come back as shells in their directory, and so does `nyx edit`
run on another machine (over ssh): NyX only takes the file to bring back
from its own editor running on this Mac.

A session file with a value that does not fit (edited by hand, say) loses
only that value: a bad editor entry gives the pane a shell, a line or
column that is not a number from 1 is the first one, and a bad sidebar
or tab name is left out.

⌘Q keeps the session as it was when you pressed it: the editors that
quit while NyX waits for their answers still come back.

## Files

- Text is UTF-8. A file with NUL bytes or that is not valid UTF-8 is not
  opened, nor is a directory, a FIFO or a device.
- Files up to 512 MB are opened. A larger one is refused before any of it
  is read, and one with a NUL byte in its first 8 KiB as soon as those are
  read.
- Line endings are kept: a file with CRLF line endings is saved with CRLF,
  and a file that does not end with a line break is saved without one. A
  byte order mark is kept too. A file is CRLF when at least half its line
  breaks are; in an LF file a stray CR is a character of its line, shown
  as `^M` and saved as it was.
- Indentation is read from the file: tabs, or spaces with the width the file
  uses (4 when it cannot tell). Tab inserts the same. Tabs show 4 columns
  wide.
- Saving writes a new file next to the old one and renames it over it, so a
  crash never leaves half a file. The file keeps its permissions, extended
  attributes (Finder tags, quarantine) and ACL, and a symlink keeps
  pointing at the file it points to; a symlink to a file that does not
  exist yet makes that file.
- A file that has other hard links, belongs to another user, or sits in a
  directory where no new file can be made is written in place instead, so
  the links and the owner stay. That way is not atomic: a crash in the
  middle of it can leave the file half written.
- A read-only file is not saved: the bottom line says there is no
  permission to write it.

## Languages

Highlighting follows the file's extension, its name (`Dockerfile`,
`Makefile`, `.zshrc`, `Cargo.lock`, ...) or its `#!` line. Among others:
Rust, Python, JavaScript, TypeScript, JSX and TSX, Go, C, C++, Objective-C,
C#, Java, Kotlin, Scala, Swift, Dart, Zig, Ruby, PHP, Perl, Lua, shell (sh,
bash, zsh, fish), SQL, HTML, CSS, SCSS, Sass, Less, Vue, Svelte, XML, JSON,
YAML, TOML, INI, Markdown, reStructuredText, LaTeX, Dockerfile, Makefile,
CMake, Nix, Terraform, GraphQL, Protocol Buffers, Haskell, Elm, OCaml, F#,
Elixir, Erlang, Clojure, R, Julia, Diff and git files.

The colours are NyX's: keywords violet, strings mint, numbers and constants
orange, types yellow, functions blue, comments grey and italic. The text
shows at once; colours follow a moment later, and in a long file the rest
is coloured in the background. Files over 5 MB and lines over 5,000
characters are shown without colours.

## Another editor

To open files from the finder in another editor, set it in the
[config](configuration.md):

```toml
[finder]
editor = "nvim"          # or "zed --wait", "code --wait", "hx"
```

`nyx edit` itself is not affected. A match from the finder's search in
files, or a `FILE:LINE:COL` path ⌘-clicked in a pane, opens at its line in
vi, vim, nvim, mvim, gvim, mg, joe, jed, pico, nano, ne, emacs, emacsclient,
micro and kak (`+LINE`: these count columns in screen cells or bytes, so the
column is left out), Helix, Zed, Sublime Text (`FILE:LINE:COL`, the column
in characters) and VS Code, VSCodium, Cursor, Windsurf (`--goto
FILE:LINE:COL`, the column in UTF-16 units, as they count it; the line
alone when NyX cannot read that line); other editors get the file alone. A file name
that starts with `-` or `+` is given as `./NAME`, so it is not read as an
option or a command.

## How NyX and the editor talk

NyX acts on most ⌘ keys itself, so a program in a pane never sees them. The
editor turns on private mode 5522 (`CSI ? 5522 h`) when it starts, after it
switches to the alternate screen, and off when it quits; while it is on
and the alternate screen is in use, NyX sends the editor's ⌘ keys (⌘S, ⌘Z, ⌘C,
the ⌘ and ⌥ arrows, ...) to the pane in the kitty keyboard protocol's form,
`CSI code ; mods u` with ⌘ as the super modifier, and ⇧-click goes to the
editor rather than to NyX's own selection. Copy and cut reach the clipboard
through OSC 52. Everything else, ⌘V included, works as in any pane. With
the finder, the search field or a tab's name being edited over the pane,
the editor's ⌘ letter keys close that field and go to the editor.

So that a program that was killed, or a file printed with `cat`, cannot
leave the mode on in a shell, NyX's terminal also turns it off when the
alternate screen is left, on a soft reset (DECSTR) and when the shell
marks a new prompt, a command starting or a command finishing (OSC 133
`A`, `C`, `D`); a pane whose program has ended never gets editor keys.

While the editor asks whether to save before closing, it sets the user
variable `nyx_edit_asking` (OSC 1337 SetUserVar) to `1`, and clears it if
the question is cancelled. NyX, closing the pane, uses it to know the
editor is waiting for an answer and when the close was called off. NyX
takes it only while the pane is in the editor mode, and forgets it when
the mode ends or the shell marks a command starting or finishing.

For the session, the editor reports the file it has open in
`nyx_edit_file` (its absolute path, set when it starts and cleared when it
quits) and the cursor in `nyx_edit_pos` (`LINE:COL`, from 1, the column in
characters), once the cursor has rested for half a second and as it quits.
NyX takes these two only from its own editor: while the pane is in the
editor mode, and the pane was opened on the editor or the program in
front in it is NyX's own executable. They are forgotten when the editor
mode ends, or a command starts or finishes.

The editor also sets `nyx_edit_modified` to `1` while the file has
unsaved changes, and clears it when they are saved, undone back to the
saved text or lost to a reload from disk, and when the editor quits. It is
sent only when that changes. NyX shows it as a dot on the file's tab, and
takes it only from its own editor, as with the file and the cursor.
An editor set as `[finder] editor` never shows that dot.

`nyx edit +LINE[:COL] -- FILE` opens a file at a place, the way NyX starts
it.

The editor turns on focus reports (mode 1004) to look at the file on disk
when its pane gets the focus back.

The editor sets the window title (OSC 2) to the file name, with "● " in
front while there are unsaved changes, so the tab is named after the file,
in NyX and in other terminals. It saves the title it found on the
terminal's title stack when it starts (`CSI 22 ; 2 t`) and puts it back
when it quits (`CSI 23 ; 2 t`).

---

[Back to the README](../README.md)
