# Sidebar

⌘B, or the button left of the tabs, shows the files of the project you are
working in on the left of the window. The panes make room for it and get
their space back when it hides.

## What it shows

The root is the git repository of the focused pane's directory, or that
directory when it is not in one (a repository at your home directory, as
dotfiles often are, counts only when you are at home itself). Focus a pane
in another project and the tree follows; go back and the first one is as
you left it, folders open and scrolled where they were. The trees of the 32
projects shown last are kept whole; an older one is read again when you
come back to it, with the same folders open and the same file selected.
A repository made (`git init`) or removed above the directory moves the
root at the sidebar's next look for changes (see below).

Folders come first, then files, in a natural order that ignores case
(`file2` before `file10`). What `.gitignore`, `.ignore` and your global git
excludes leave out is not listed, the same as in the [finder](finder.md);
`.git` is hidden, other dotfiles are shown.

Modified files are yellow, new and untracked ones green, and a folder takes
the colour of what changed inside it, from the git status the status bar
already looks up. The file open in the focused pane's editor is marked with
a mint bar.

A folder is read only when it is opened, in the background, so a folder of
tens of thousands of files opens without the window waiting. Every two
seconds, while the window has the focus, the open folders that changed are
read again: files created or deleted show up without anything closing.

## Mouse

- Click a folder to open or close it; click a file to open it in NyX's
  [editor](editor.md) in a new tab. If a tab already has it open in the
  editor (also one started with `nyx edit` at a prompt, or a restored one,
  and through a symlink, a hard link, or a name spelled with other case or
  accents the volume takes as the same file), that tab is selected
  instead.
- ⌘-click or middle-click a folder: a new tab with a shell in it.
- Drag the sidebar's right edge to make it wider or narrower (160 points at
  least, half the window at most).
- The wheel scrolls the tree.

## Keys

⌘⇧E gives the keys to the sidebar (and shows it); a click in it does too.
The selected row then has a mint frame.

| Keys | Action |
|---|---|
| ↑ / ↓ | Previous / next row |
| → | Open a folder, or go to its first entry |
| ← | Close a folder, or go to the folder it is in |
| ↩ | Open the file, or open or close the folder |
| PageUp / PageDown / Home / End | Move a page / to the top / to the bottom |
| Letters | Jump to the next name starting with them |
| Esc, ⌘⇧E, or a click in a pane | Keys back to the pane |

⌘ shortcuts work as usual while the sidebar has the keys, except the
editing ones: ⌘V, ⌘A, ⌘C, ⌘X and ⌘Z do nothing there (they never reach the
pane behind). Over NyX's editor, ⌘S, ⌘W, ⌘F and ⌘G give the keys back and
go on to the editor. Opening the search field (⌘F), a new tab or split, or
moving to another pane or tab also gives the keys back.

## Right-click

Right-click a file or folder (or ⌃-click it) for its menu, at the pointer,
kept between the title bar and the status bar.
The row is selected and the sidebar gets the keys. A right-click on the
sidebar's empty part, or on the project's name at its top, is the menu
of the root folder, without Rename and Move to Trash. Right-clicks in the
panes are as before.

| On a file | On a folder | Keys |
|---|---|---|
| Open | | ↵ |
| Open with Default App | | |
| | New Terminal Tab Here | ⌘T |
| | New File… | ⌘N |
| | New Folder… | ⇧⌘N |
| Reveal in Finder | Reveal in Finder | ⌥⌘R |
| Copy Path | Copy Path | ⌥⌘C |
| Copy Relative Path | Copy Relative Path | ⇧⌥⌘C |
| Copy Name | Copy Name | |
| Rename… | Rename… | F2 |
| Move to Trash | Move to Trash | ⌘⌫ |

The first item is highlighted when the menu opens. ↑ and ↓ (or ⌃P and
⌃N) move the highlight, going round at the ends; ↩ runs it, as does a
click on an item or the keys it shows. Esc, or a click anywhere else,
only closes the menu (a right-click on another row opens that row's).
Other ⌘ shortcuts close it and run as usual, and opening the finder, the
history, the search field, the glass controls or another tab closes it
too. Nothing behind the menu scrolls or lights up under the pointer while
it is open, and a preview hides under it.

In a window too short for the whole menu (between the title bar and the
status bar), the header stays and the items scroll under it: a dim
chevron above or below says there are more that way. ↑ and ↓ scroll the
highlighted item into view (going round to the first item shows the menu
as it opened, to the last its end), and the wheel over the menu scrolls
it (the highlight stays on an item in view).

Open is what a click does. Copy Relative Path copies the path from the
sidebar's root (`.` for the root itself). New Terminal Tab Here opens a
shell in the folder, as ⌘-click does.

### Keys without the menu

While the sidebar has the keys and a row is selected, the keys work
without the menu: F2 renames, ⌘⌫ moves to the Trash, ⌥⌘R reveals in the
Finder, ⌥⌘C and ⇧⌥⌘C copy the path. ⌘N and ⇧⌘N make a new file or folder
in the selected folder, or beside the selected file. ⌘T on a folder opens
a terminal tab there. Anywhere else, and on a file for ⌘T, the keys mean
what they always do: ⌘T a new tab, ⌘N a new window.

### Naming

Rename…, New File… and New Folder… put a text field in the tree: on the
row itself, or on a new row first in the folder (which opens). A rename
starts with the name selected without its extension, as in the Finder
(all of a folder's name, and of a dotfile like `.gitignore`); while text
is selected no caret is drawn, as the selection shows where typing goes.

| Keys | Action |
|---|---|
| ↩ | Make the file or folder, or rename |
| Esc | Leave it as it was |
| ← / → / ⌘← / ⌘→ (also Home, End, ⌃A, ⌃E) | Move |
| ⌫ / ⌥⌫ / ⌘⌫ (also ⌃U) | Delete a character / a word / to the start |
| ⌘A / ⌘V | Select all / paste the first line of the clipboard |

A click anywhere else, or another shortcut, drops the field: nothing is
made or renamed but with ↩. That click only drops the field; it does not
also select or open what is under it, as the rows move when the field's
row goes. The field goes by itself too when the file being renamed, or
the folder a new one goes in, is gone at a refresh, or another root
shows; what was being typed with an input method ends with it. On a deep
row in a narrow sidebar the field slides left over the indent, so it
always has room. An empty name, one with a `/`, `.` and `..`,
and a name already used in the folder (a broken symlink too) are refused,
with the reason under the field (on as many lines as it takes), which
stays open; so is an error from the
disk. Changing only the case of a name works also on a volume that
ignores case, as does a change of only the Unicode spelling; a name that
is another hard link to the same file is refused as already there.
Nothing is ever written over. Once done, the folder shows the change at
once and the new or renamed entry is selected; a new file opens in the
editor.

A name the ignore rules leave out (`.gitignore` and the like) is made or
renamed all the same, but is not shown nor selected, as the next read of
the folder would drop it: the selection stays where it was (for a new
entry, on its folder), a new file still opens in the editor, and the note
at the bottom says “name” is hidden by .gitignore.

A symlink is renamed or moved to the Trash itself, never what it points
to. Neither is done to the sidebar's root, or a folder it is in, reached
through a symlinked folder inside it (such as `up/proj` with `up -> ..`):
choosing Rename… or Move to Trash there (or F2, ⌘⌫) only shows a note at
the bottom of the sidebar, with no field and no question. New File… and
New Folder… inside such a folder work as anywhere.

A name that is not UTF-8 on disk (some network shares and FAT disks have
them) shows with a � in it, which is not the real name. On such a row,
and on anything inside such a folder, the menu has only the three Copy
items; Open, Rename, Move to Trash and the keys for them are refused with
a note.

### Move to Trash

Move to Trash asks first. The question has no default button: ↩ does
nothing, Esc (or Cancel) cancels, and only a click on Move to Trash goes
ahead. The file or folder goes to the system Trash, from where it can be
put back; nothing is deleted. The sidebar's root is never moved. When
moving, opening with the default app or revealing in the Finder fails,
the reason shows at the bottom of the sidebar for a few seconds; a click
on the note, or the next key, puts it away. These three run off
the main thread, so a slow or gone network volume does not hold up the
window.

### Limits

A file open in an editor tab keeps its old name in the tab after a
rename, and the editor goes on saving to the old path: close the tab and
open the file again. The same holds for files in a renamed folder.

## Kept

Whether the sidebar is shown and how wide it is are kept per window in the
saved session, so windows reopen as they were. A window too narrow for the
sidebar and a usable pane hides it until it is wide again; ⌘B then widens
the window to make room.
