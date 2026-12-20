# Editor

NyX has a text editor of its own: `nyx edit FILE` edits a file right in the
pane. It is a plain editor, like TextEdit: no modes, the Mac keys you
expect, and syntax highlighting for popular languages. Files picked in the
[finder](finder.md) open in it in a new tab, and the tab closes with the
file.

```sh
nyx edit src/main.rs        # open a file
nyx edit src/main.rs:120    # at line 120 (also FILE:LINE:COLUMN)
nyx edit notes.md           # a file that does not exist is made on the first save
```

It runs in the terminal like any program, so it uses your font and the
window's glass shows through the text. The top line shows the file name,
its directory, a dot when there are unsaved changes, and the language; the
bottom line shows the cursor's line and column, the selection, the
indentation, the line endings and the encoding, and messages such as
"Saved".

## Keys

| Keys | Action |
|---|---|
| ⌘S | Save |
| ⌘W | Close; with unsaved changes it asks: ↩ save, D discard, Esc cancel |
| ⌘Z / ⌘⇧Z | Undo / redo (typing in a row undoes as one step) |
| ⌘C / ⌘X / ⌘V | Copy / cut / paste; with nothing selected, copy and cut take the whole line |
| ⌘A | Select all |
| ⌘F | Find in the file |
| ⌘G / ⌘⇧G | Next / previous match (also ↩ / ⇧↩ in the find field) |
| ⌘L or ⌃G | Go to a line (`LINE` or `LINE:COLUMN`) |
| ⌘/ | Comment the selected lines out, or back in |
| Tab / ⇧Tab | Indent; with several lines selected, indent or outdent them all |
| ↩ | A new line, indented like the one before |
| ← → ↑ ↓ | Move by character and line |
| ⌥← / ⌥→ | Move by word |
| ⌥↑ / ⌥↓ | Move by paragraph |
| ⌘← / ⌘→, Home / End | Start of the line's text (again: of the line) / end of the line |
| ⌘↑ / ⌘↓ | Start / end of the file |
| PageUp / PageDown | Move a page |
| ⇧ + any of the moves | Extend the selection |
| ⌫ / ⌦ | Delete the character before / after (in leading spaces, ⌫ goes back one indentation level) |
| ⌥⌫ / ⌥⌦ | Delete the word before / after |
| ⌘⌫ / ⌘⌦ | Delete to the start / end of the line |
| Esc | Drop the selection |

With the mouse: click to place the cursor, drag to select, double-click
selects a word and triple-click a line, ⇧-click extends the selection, and
the wheel scrolls. Long lines do not wrap; the view scrolls sideways to
follow the cursor.

Find ignores case unless the query has a capital letter. It counts the
matches, marks them all, and wraps around at the end of the file.

In other terminals, which keep ⌘ for themselves, ⌃S saves, ⌃Q or ⌃W closes,
⌃F finds, ⌃G goes to a line and ⌃Z / ⌃Y undo and redo.

## Files

- Text is UTF-8. A file with NUL bytes or that is not valid UTF-8 is not
  opened.
- Line endings are kept: a file with CRLF line endings is saved with CRLF,
  and a file that does not end with a line break is saved without one. A
  byte order mark is kept too.
- Indentation is read from the file: tabs, or spaces with the width the file
  uses (4 when it cannot tell). Tab inserts the same. Tabs show 4 columns
  wide.
- Saving writes a new file next to the old one and renames it over it, so a
  crash never leaves half a file; the file keeps its permissions, and a
  symlink keeps pointing at the file it points to.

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

`nyx edit` itself is not affected.

## How NyX and the editor talk

NyX acts on most ⌘ keys itself, so a program in a pane never sees them. The
editor turns on private mode 5522 (`CSI ? 5522 h`) when it starts and off
when it quits; while it is on, NyX sends the editor's ⌘ keys (⌘S, ⌘Z, ⌘C,
the ⌘ and ⌥ arrows, ...) to the pane in the kitty keyboard protocol's form,
`CSI code ; mods u` with ⌘ as the super modifier, and ⇧-click goes to the
editor rather than to NyX's own selection. Copy and cut reach the clipboard
through OSC 52. Everything else, ⌘V included, works as in any pane.

The editor sets the window title (OSC 2) to the file name, with "● " in
front while there are unsaved changes, so the tab is named after the file,
in NyX and in other terminals. It saves the title it found on the
terminal's title stack when it starts (`CSI 22 ; 2 t`) and puts it back
when it quits (`CSI 23 ; 2 t`).

---

[Back to the README](../README.md)
