# Shortcuts

| Keys | Action |
|---|---|
| ⌘P | Find a file and open it in a new tab ([finder](finder.md)) |
| ⌘B | Show or hide the [sidebar](sidebar.md) |
| ⌘⇧E | Keys to the sidebar and back (arrows, ↩, letters; Esc returns them) |
| ⌘⇧F | Search the text of the files under the current directory ([finder](finder.md#search-in-files)) |
| ⌘T / ⌘N | New tab / new window |
| ⌘W | Close pane, then tab, then window; asks first if a program is running in the pane |
| ⌘Q | Quit; asks first if a program is running in any pane (so do Quit in the menu and the Dock, and the window's close button for its own panes) |
| ⌘D / ⌘⇧D | Split right / split down |
| ⌘⌥ + arrows | Move focus between panes |
| ⌘1 – ⌘8, ⌘9 | Go to tab / last tab |
| ⌘⇧[ / ⌘⇧] | Previous / next tab |
| ⌘⇧R | Rename the tab (also a double-click on it) |
| ⌘⇧O | Glass controls |
| ⌘⇧K | Clear scrollback |
| ⌘C / ⌘V | Copy / paste |
| ⌘A | Select all: the focused pane's scrollback and screen |
| ⌘F | Search the focused pane's scrollback |
| ⌘G / ⌘⇧G | Next match up / down (also ↩ / ⇧↩ in the search field) |
| ⌘= / ⌘− / ⌘0 | Font size: larger / smaller / reset |
| ⌃⌘F | Full screen |
| ⌘↑ / ⌘↓ | Previous / next shell prompt (needs OSC 133 marks) |
| ⌘PageUp / ⌘PageDown / ⌘Home / ⌘End | Scroll a page / to the top / to the bottom |
| ⇧PageUp / ⇧PageDown / ⇧Home / ⇧End | The same |
| ⇧↩ or ⌘↩ | A new line without submitting in Claude Code and similar tools (sends LF, like ⌃J); Enter as usual in shells |
| ⌥← / ⌥→ | Back / forward a word |
| ⌥⌫ / ⌥⌦ | Delete the word before / after |
| ⌘← / ⌘→ | Start / end of the line |
| ⌘⌫ / ⌘⌦ | Delete to the start / end of the line |
| ⇧-click | Extend the selection to the click |
| ⌘-click | Open the link, or the file or directory path, under the pointer (see below) |

The search field (⌘F) sits at the top right of the pane it searches. It
matches text ignoring case, across soft-wrapped lines, in the screen and
the scrollback; every match is highlighted and the current one is brighter.
↩, ⌘G or ↑ go to the next match up (older output), ⇧↩, ⌘⇧G or ↓ to the
next one down; the count shows which match is current, counted from the
newest. ⌥⌫ deletes a word and ⌘⌫ the whole query. Esc closes the field and
clears the highlights; so does moving the focus to another pane.

⌘↑ and ⌘↓ show the previous or next prompt at the top of the view. They
use the shell's OSC 133 marks: prompt starts (`A`) when the shell sends
them, otherwise the command ends (`D`) that `nyx setup zsh` (see [Status bar](status-bar.md#setup)) sends before
each prompt.

## Tab titles

A tab is named after its focused pane: the file being edited, in `nyx edit`
or the editor the finder opened (with a ● while there are unsaved
changes); otherwise the shell's current directory, its last part only (`~`
for your home, `/` for the root). It follows a `cd` at the next prompt.
While a program the shell runs sets a title (vim, an ssh session), the tab
shows that title until the program ends. With no directory known, the tab
shows any title a program set, or "NyX". The window's own title (Mission
Control, the Window menu) is the active tab's.

To give a tab a name of your own, double-click it or press ⌘⇧R: the title
turns into a field with the text selected. Type the name (up to 64
characters), then ↩ to keep it or Esc to leave the tab as it was; clicking
elsewhere or switching tabs keeps it too. ←/→, ⌘←/⌘→ (or Home/End), ⌘A,
⌘⌫ and ⌘V work as in any text field. Keep the field empty and press ↩ to go
back to the automatic title. Names are kept with the session.

## In the editor

In a pane running `nyx edit` ([editor](editor.md)), ⌘S ⌘Z ⌘⇧Z ⌘C ⌘X ⌘A ⌘F
⌘G ⌘⇧G ⌘L ⌘/ ⌘W, ⌘ and ⌥ with the arrows, ⌘⌫ ⌘⌦ and ⌥⌫ ⌥⌦ go to the editor
instead of NyX, as do ⇧-click and ⇧-drag. ⌘V still pastes, and the other
shortcuts above keep working.


## ⌘-click

Hold ⌘ and links under the pointer are underlined, with a pointing hand;
click to open. Web and mail links (OSC 8 hyperlinks first, then URLs in
the text) open in your browser or mail app. Otherwise a path to a file or
directory that exists opens in a new tab: a file in NyX's editor (or the
`[finder] editor`), at its line and column when the text gives them, a
directory as a shell there. Recognised:

- `path`, `./x`, `../x`, `~/x`, `/abs/x`, and bare names like `Makefile`
  that exist in the pane's directory
- `path:LINE`, `path:LINE:COL`, with or without a `:` and a message after
  (compilers, `grep -n`, rustc's `--> src/main.rs:12:5`)
- `path(LINE)` and `path(LINE,COL)` (MSVC, TypeScript)
- `File "path", line LINE` (Python tracebacks), `at f (path:LINE:COL)`
  (Node stack frames)
- `a/path` and `b/path` of `git diff` headers, without the prefix when
  the path is not there with it
- paths in quotes, brackets or backticks, with spaces when quoted or
  escaped (`my\ file.txt`); a trailing `.`, `,`, `:` or `;` is left out

Relative paths are found from the pane's current directory, and a path
the terminal wrapped onto the next row counts whole. Whether a path
exists is looked up off the main thread, only while ⌘ is held, and once
per line while the pointer stays on it, so a slow network volume never
holds up the window. Without ⌘ nothing changes: dragging selects and
programs that use the mouse get it, as before; ⌘-click works in them too.

---

[Back to the README](../README.md)
