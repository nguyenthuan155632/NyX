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

## Kept

Whether the sidebar is shown and how wide it is are kept per window in the
saved session, so windows reopen as they were. A window too narrow for the
sidebar and a usable pane hides it until it is wide again; ⌘B then widens
the window to make room.
