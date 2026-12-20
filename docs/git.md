# Git panel

⇧⌘G, or the "Git ⇧⌘G" chip in the title bar, shows a panel for the
repository of the focused pane on the right of the window, under the tabs
and above the status bar. The panes make room for it and get their space
back when it hides; the chip is lit while it shows. Each window has its
own, and one left open is open again when NyX restores the session.

The panel is 640 points wide, 520 in a window narrower than 1180 points. In
a window narrower than 1000 points it lies over the panes' right side
instead of taking room from them. ⇧⌘\ (or the button at the top right of
the panel) spreads it over the whole window and back; the panes keep their
size under it.

## What it shows

The header names the repository of the focused pane's directory, found the
way the [sidebar](sidebar.md) finds its root, and the branch the status bar
shows. Focus a pane in another project and the panel follows. Under them is
the command field (⌘K).

The rail on the left has the four sections: Overview, Pull requests,
Commits and Branches, each with the keys that go to it. The section shown
is mint. `?` at the bottom lists the panel's keys.

Under the branch, the header says how far it is from its upstream: "↑2
ahead ↓1 behind · fetched 2m ago", the ahead count in mint and the behind
count in amber. Without an upstream it says "no upstream", on a detached
HEAD "detached at" and the commit, in a repository without commits "no
commits yet", and "… is gone" when the upstream branch was deleted from
the remote. "Fetched" is the time of the last fetch, from whatever fetched
(the panel, the terminal, an editor); it keeps up as the minutes go by.

The Overview reads the repository. Pull requests, Commits and Branches do
not yet: each says it is waiting for it, or, outside a repository, that the
directory is not one. The footer says which keys work where you are.

### When it reads the repository

Git runs in the background, never while you wait: the panel shows what it
read last until the new status comes. It reads the status when it opens,
when the focused pane moves to another repository, when the window comes
back to the front, when the shell in the focused pane is back at its prompt
(with the prompt marks of `nyx setup`, see the [status bar](status-bar.md#setup))
or the status bar sees the number of changed files change, after anything
done in the panel, and on `r`. While the panel is hidden it reads nothing.

Only the first read shows the loading state. A read that fails later keeps
what was read before under a red banner with the reason and Retry (`r`).
When `git` cannot be run at all, the panel says so, with Retry.

Outside a repository the panel says the directory is not one, with "git
init": ⌘↩ or a click starts a repository there, and the panel shows it at
once. NyX has no "open folder" action: to see another repository, `cd` to
it in the pane.

## Overview

The top card is the branch: its name with "current" (or the commit and
"detached"), Pull (⇧P) and Push (`p`), the commits ahead and behind its
upstream with the upstream's name, and the base branch the repository
compares with (its default branch). A merge, rebase, cherry-pick, revert or
bisect in progress is said on the card, with how to go on in the terminal;
commit and pull wait until it ends.

The working tree card below says how many files are staged, unstaged and
untracked, with Stage all (⇧S) and Commit… (`c`), then lists the files in
those three groups. Each row has the file's status letter (M, A, D, R, C, T,
U for a conflict, ? untracked), its folder dim and its name, and the lines
added and removed (or "binary"). A file with conflicts is marked
"conflict". A long folder is cut with "…" so the name always shows; a name
that is not UTF-8 shows with "�" for what cannot be read, and is still
staged and diffed under its real name. Only the rows in view are made, so
a tree with thousands of changed files stays quick. With nothing to commit the card says "Working tree
clean", with Push when commits are waiting to be pushed.

`j` / `k` move over the files (the selected one shows `s stage` or `u
unstage`, and `↩ diff`), `s` stages the selected file and `u` unstages it,
whichever group it is listed in. After a change the selection stays on the
same file in the same group, or on the next one when the file left the
group, so `s s s` stages files one after the other. A click selects a file,
a double-click opens it.

↩ shows the selected file's diff, with Esc to go back. Lines wrap at the
panel's width and are never cut. Hunk headers are blue; each line has its
old and new number, `+` or `−`, a green or red fill, and the words that
changed in a brighter one. Binary files, renames, copies, mode changes and
"No newline at end of file" are said, and so is a diff cut for being too
long (over 20,000 lines or 8 MB). `j` / `k` and the arrows scroll a line, Space and
PageUp / PageDown a page, `g g` / ⇧G or Home / End go to the ends, and the
wheel scrolls. `s` and `u` work there too, and the page follows the file
into its new group; once the file has no changes left it says so.

### Committing

`c` (or Commit…) opens the commit message field under the card's title.
Letters type into it, ↩ starts a new line, and ⌘↩ (or the Commit button)
commits what is staged. While nothing is staged, or the message is empty,
the button is off and says why. Esc leaves the field and keeps what you
wrote: each repository keeps its own message until it is committed or NyX
quits. ⌘A selects it all, ⌘V pastes, ⌥⌫ deletes a word and ⌘⌫ back to the
start of the line; input methods compose in place.

### Push, pull and fetch

`p` pushes, ⇧P pulls and `f` fetches, in the background: the button says
"Pushing…" or "Pulling…" and the card "Fetching…" while it runs, and the
three are off until it ends. When it worked the counts update and nothing
else is said. A branch without an upstream is pushed to the remote, which
becomes its upstream, as the card says. Without any remote, Push and Pull
are off and the card says why; so they are on a detached HEAD and before
the first commit.

When the remote refuses a push because it has commits you do not, the
panel asks whether to force push, listing the commits the remote would
lose. "With lease" is chosen first: it stops when the remote changed since
your last fetch. The force push runs only with ⌥⌘P or a click on it.

A pull whose branches have both moved, no network, a refused login, a
command that took too long and a conflict each get a short banner saying
so. Where trying again can help the banner has Retry, and `r` runs it
again; otherwise `r` reads the repository again.

## Keys

Showing the panel gives it the keys; a click in it does too. Esc at its top
level, or a click in a pane, gives them back to the pane. While the panel
has them nothing typed reaches the pane, and while a pane has them nothing
reaches the panel. ⌘ shortcuts work in both.

| Keys | Action |
|---|---|
| `g` then `o` / `p` / `c` / `b` | Overview / Pull requests / Commits / Branches |
| `j` / `k`, ↓ / ↑ | Next / previous row |
| `g g` / ⇧G | First / last row |
| PageUp / PageDown / Home / End | A page up / down, the first / last row |
| ↩, or a double-click | Open the row |
| Esc | Back one level: a field, the keys list, an open row, then the keys to the pane |
| `/` | The section's filter |
| `?` | The list of keys; Esc or `?` closes it, `j` / `k` and the wheel scroll it |
| ⌘K | The command field |
| ⇧⌘\ | Over the whole window, and back |
| `r` | Read the repository again, or retry what failed |

In the Overview:

| Keys | Action |
|---|---|
| `s` / `u` | Stage / unstage the selected file |
| ⇧S | Stage all |
| `c` | Write the commit message |
| ⌘↩ | Commit (in the message field) |
| `p` / ⇧P / `f` | Push / pull / fetch |
| ↩ | The selected file's diff |

While the command field or a filter has the keys, letters type into it:
←, →, ⌘← and ⌘→ move, ⌥⌫ deletes a word and ⌘⌫ the line, ⌘A selects it
all and ⌘V pastes the clipboard's first line. Input methods compose in
place. In a filter ↑ and ↓ move in the list and ↩ goes to it.

## Confirmations

An action that loses work asks first, over the panel. Cancel has the focus
to begin with, so ↩ or Space cancels; Tab and ⇧Tab move between the
controls, Space ticks a box and ↑ / ↓ choose between options. The action
itself runs only with its keys, ⌘⌫ for a delete and ⌥⌘P for a force push,
or a click on it: a plain ↩ on it does nothing.
