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
size under it. A pull request's [review](#reviewing) spreads it by itself,
and closing the review gives back the width it had.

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

The Overview, Commits and Branches read the repository. Pull requests
read GitHub, through the [GitHub CLI](https://cli.github.com) (`gh`):
NyX keeps no token of its own. Outside a repository each section says the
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
once. A repository made in the shell (`git init`, `git clone … .`) shows
at the next read: when the shell is back at its prompt, the window comes
back to the front, or on `r`. NyX has no "open folder" action: to see
another repository, `cd` to it in the pane.

## Overview

The top card is the branch: its name with "current" (or the commit and
"detached"), Pull (⇧P) and Push (`p`), the commits ahead and behind its
upstream with the upstream's name, and the base branch the repository
compares with (its default branch). A merge, rebase, cherry-pick, revert or
bisect in progress is said on the card, with how to go on in the terminal;
commit and pull wait until it ends. When the branch has a pull request on
GitHub, the card's base line says so ("#418 open") and names a check that
fails on it ("Build NyX.app failing").

Signed in to GitHub, "Needs your attention" comes next: open pull requests
waiting for your review (a blue comment icon), yours with a failing check
(a red ✕) and yours with changes requested (orange), each with its title,
number, author, the reason and its age. `j` / `k` stop on them as on files,
and ↩ opens the pull request in Pull requests. Signed out, or with nothing
to do, the card is left out.

The working tree card below says how many files are staged, unstaged and
untracked, with Stage all (⇧S) and Commit… (`c`), then lists the files in
those three groups. Each row has the file's status letter (M, A, D, R, C, T,
U for a conflict, ? untracked), its folder dim and its name, and the lines
added and removed (or "binary"). A file with conflicts is marked
"conflict". A long folder is cut with "…" so the name always shows; a name
that is not UTF-8 shows with "�" for what cannot be read, and is still
staged and diffed under its real name. Only the rows in view are made, so
a tree with thousands of changed files stays quick. With nothing to commit
the card says "Working tree clean", with Push when commits are waiting to
be pushed.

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
the button is off and says why; while a commit runs, even one still waiting
behind a read of the repository, it says "Committing…" and is off. Esc
leaves the field and keeps what you
wrote: each repository keeps its own message until it is committed or NyX
quits. ⌘A selects it all, ⌘V pastes, ⌥⌫ deletes a word and ⌘⌫ back to the
start of the line; input methods compose in place.

### Push, pull and fetch

`p` pushes, ⇧P pulls and `f` fetches, in the background: the button says
"Pushing…" or "Pulling…" and the card "Fetching…" while it runs, and the
three are off until it ends. When it worked the counts update and nothing
else is said. A branch without an upstream is pushed to the remote, which
becomes its upstream, as the card says. A branch whose upstream is another
local branch is pushed to a branch of its own name on the remote and keeps
its upstream: a push never moves a local branch. Pull and push are for the
branch the card names, even if HEAD moves before they run. Without any
remote, Push and Pull
are off and the card says why; so they are on a detached HEAD and before
the first commit.

When the remote refuses a push because it has commits you do not, the
panel asks whether to force push that branch, naming the remote branch it
writes to (`origin/feat`) and listing the commits it would lose there as of
your last fetch. "With lease" is chosen first: it stops when that remote
branch changed since your last fetch. The force push runs only with ⌥⌘P or
a click on it, and pushes the branch the dialog named even if HEAD moved
meanwhile; if that branch is gone, or the remote branch moved since the
dialog was shown, it says so and pushes nothing. A push refused for another
reason (a failing pre-push hook, a protected branch, no write access) is
not offered a force push: a banner, "Push failed.", gives git's words.

A pull whose branches have both moved, no network, a refused login, a
command that took too long and a conflict each get a short banner saying
so. Where trying again can help the banner has Retry, and `r` runs it
again; otherwise `r` reads the repository again.

## Pull requests

The repository's pull requests on GitHub, most recently updated first,
read through `gh` a page at a time: the next page comes as the selection
nears the end. Chips at the top pick Open, Mine, Review requested, Draft or
Merged (keys `1` to `5`) with their counts; under them, when the list was
read and how many it has. A chip shows its key only beside its count;
when the chips are too wide the counts go first, then the keys, then
"Review requested" says "Review", and past that the row starts late
enough to keep the chosen chip in view. `/` filters what was read by title, author,
branch or `#number`.

Each row has the state's icon (open mint, draft dashed, merged purple,
closed red), the title, the number and how long ago it changed; under it
the author, `head → base`, the number of files when there are many, the
checks passed of all (✓ mint, ✕ red, a clock amber while they run, "—"
without checks), the review ("Review pending", "Your review", "Approved",
"Changes requested", "No reviews", "Draft") and the comment count. At the
narrow width the comment count goes first, then the author's name (the
avatar stays).

`c` checks out the selected pull request's branch with `gh pr checkout`
(a banner says when it runs, and why when it fails), `o` opens it on
GitHub, `y` copies its link and ↩ opens it. `r` reads GitHub again.
The panel opens only `https` pages on the repository's GitHub host (or
one of its subdomains) in the browser; a link elsewhere, such as a
check's page on an outside CI service, is not opened, and NyX's log says
so (copy it with `y` where there is one). Text the panel copies or types
at a prompt is one line without control characters.
GitHub is read when the section shows, after the panel's own actions, on
`r`, and every three minutes while the panel shows in the focused window,
counted from when the last read finished (whoever asked for it, and never
while one is out); never while it is hidden. A slow GitHub never holds up the working tree.
Until GitHub answers, the list, the chips' counts and "Needs your
attention" show as they were last read (kept on disk), with "refreshing…"
beside when the list was read; GitHub's answer takes their place. Who is
signed in is asked of `gh` once per repository while NyX runs, and again
only after a read finds you signed out.
A read that failed (offline, rate limited, timed out) is not retried by
itself: only on `r` or Retry, when the section shows again, or at the next
three-minute read.

When GitHub cannot be reached, the last list read (kept on disk in
`~/Library/Application Support/Nyx/github`) shows faded under "Offline.
Showing pull requests from 12m ago." with Retry; commits, branches and the
working tree still work. A rate limit says so, with GitHub's message and
Retry.

Without `gh`, the section says to install it (`brew install gh`). Signed
out, "Sign in with gh auth login" (or ↩) types `gh auth login` at the
focused pane's prompt without running it and gives the pane the keys:
Return there runs it. Retry (`r`) checks again. A repository with no
GitHub remote says so; everything else in the panel works without GitHub.

### A pull request

↩ on a row opens its page: ← Pull requests (Esc), Review (⇧R), Checkout
(`c`) and GitHub (`o`) at the top, the title and number, its state and "you
want to merge 4 commits into main from feat/history-palette", then the tabs
Conversation, Commits, Checks and Files (`[` and `]` move between them).

Conversation has the description (its markdown as text, with inline code
in mono; images are their alt text), the checks with how long they took
and their summary, the reviewers and their review, the labels, and the
timeline: pushes with their commits, reviews, comments and review threads
with their file, line and code. A resolved thread shows its place only.

Bots’ comments and reviews (`github-actions`, Codecov, CodeRabbit, Copilot
and others) show like people’s, their login followed by a dim "bot". Their
bodies are mostly HTML, which is read as text: tags go and their text
stays, a `<summary>` is a bold line after "▸" with what it folds under it
(open), `<li>` an item, `<br>` a new line, table cells two spaces apart and
a row a line, an image its alt text ("[image]" without one, nothing for an
empty one), a GitHub alert (`> [!IMPORTANT]`) its title; comments, scripts
and styles go and entities are decoded. Nothing in a body is loaded or run,
and its links are not followed. A body with nothing left (only markup)
says "No text", and one GitHub hides says so ("Hidden on GitHub as
outdated."), folded as on GitHub; `o` opens the page. The same goes for the
comments of review threads, here and in the review.

The timeline is read as its first 100 entries and its last 100 (a bot
reviewing every push fills a hundred fast): on a longer pull request a row
between them says how many more are on GitHub ("104 more entries are on
GitHub (o).").
Commits lists the commits, Checks the checks, Files the changed files with
their lines added and removed; ↩ on a file opens the review at that file.

`j` / `k` scroll, stopping on what can be acted on: a check (↩ opens its
page on GitHub), a thread, a commit, a file. `r` writes a comment, or a
reply in the selected thread, in a field at the bottom: Return is a new
line, ⌘↩ sends, Esc keeps the draft for the next `r`. While the field
shows, its draft kept, ⌘↩ is still its Send (the merge box is hidden
under it). A draft belongs to its pull request and thread: another pull
request starts its own, and a send still on its way (one at a time for
each) is answered on the pull request it was for, never on the one shown
since. `x` resolves the selected thread, or unresolves it. The selection
stays on its thread or check when the page is read again.

The merge box is pinned at the bottom of an open pull request: Squash and
merge, Merge commit and Rebase and merge (one GitHub or the branch does not
allow is off, and says why), what blocks the merge ("Blocked." and why) or
"Ready.", and the button. `m` gives the box the keys, ← / → or Tab choose
the method. Merging cannot be undone: it takes ⌘↩ or a click on the
button, then a confirmation naming the pull request, the method and the
base, which also takes ⌘↩ or a click. A plain Return never merges, and a
blocked pull request cannot be merged from NyX. The merge is of the head
and the method the confirmation showed: when a push came in while it was
open, NyX does not merge, says the pull request has new commits, and reads
it again (and GitHub refuses the merge if the branch moves later still).
After a merge the page, the list and the working tree are read again.

### Reviewing

⇧R (or Review) opens the pull request's review at the first file you have
not viewed; ↩ on a file in Files opens it at that file. The panel spreads
over the whole window for it; Esc or "Close review" goes back to the pull
request's page and gives back the width the panel had. The bar at the top
has the number and title, Unified | Split (`d`), and "43 files · 12 viewed
· +612 −98".

On the left are the changed files by directory, a directory inside the one
above it named by the rest of its path. Each file has its status letter,
its name, the lines added and removed and a box ticked when you have viewed
it; a click on the box marks it without leaving the file shown. A
directory with more than 12 changed files starts folded into one row
("snapshots 36 · 9 viewed"); ↩ or a click on a directory's row folds or
unfolds it. Above the files, "12 of 43 viewed" with a bar, and the filter
(`t`): it keeps the files whose path has what you type, with every
directory unfolded; ↑ / ↓ move, ↩ goes to the file and Esc leaves the
field. `n` and `p` go to the next and previous file; a folded directory is
one stop, its files skipped until it is unfolded.

The file's diff is on the right, under its status, folder and name, its
lines added and removed, Comment (`c`) and Viewed (`v`). Split shows the
old file on the left and the new one on the right, a line beside the line
it replaced; a long line wraps and the other side keeps its row, so the
two stay level. Where the diff has less than 1000 points of width it is
unified, and Split is dim. Hunk headers are blue and changed words
brighter, as in the working tree's diff. `j` / `k` move a cursor (an
outline) from line to line and scroll with it, ← / → (or `h` / `l`) put it
on the old or the new side of a split row, `]` and `[` go to the next and
previous change, Space, PageUp / PageDown, Home / End and the wheel scroll.
The end of a file shows the next file (`n`, or a click); the last one says
so. A binary file, a rename without changes and a file GitHub sent no
diff for say so; one past where NyX stops reading (20,000 lines or 8 MB)
says the diff is cut, and `o` opens the file on GitHub.

Review threads show under their line (in a split diff, on their side):
each comment's author, age and text, inline code in mono, "Pending" on
yours not yet submitted, then Reply… and Resolve. A resolved thread is one
line, with Unresolve. Threads whose line is no longer in the diff are at
the top of the file under "Outdated". On a line with a thread, `r` replies
and `x` resolves it (or unresolves it).

`c` writes a comment on the cursor's line, in a field under it: Return is
a new line, ⌘↩ adds it to your pending review and Esc keeps the draft for
that line until NyX quits or the panel follows another repository. The
field stays under its line when the diff is read again or scrolled; when
its line is gone, or another file shows, it lets the keys go (the draft is
kept and shows again with its line). An added line is commented on the new side, a
removed one on the old side, an unchanged one on the new side (in a split
diff, on the side the cursor is on). Where GitHub takes no comment (a
binary file, a file without a diff) `c` says why.

`v` marks the file viewed, or not viewed. The mark shows at once and goes
to GitHub in the background; if GitHub refuses it, it comes back with a
banner saying why. Marking a file viewed goes on to the next file not
viewed, unfolding its directory, round to the first when it was the last.

The pending-review bar is at the bottom of an open pull request, and of
any with a pending review: "Pending review · 1 comment on 1 file · only
you can see it until you submit", Discard… (⌘⌫), Comment (⌥↩), Request
changes (⇧⌘↩) and Approve (⌘↩). Each asks first, naming the action and the
pull request, with an optional summary; Cancel has the focus, Return in the
summary is a new line, and only the action's keys or a click submit. The
review goes to the head and the pending review the dialog was opened on:
when a push or another pending review came in meanwhile, nothing is
submitted or discarded and a banner says why. GitHub is sent that pending
review by name, never the one it has at that moment, and a review without
one is made on that head, so a push landing as it is sent does not change
what it is on.
Approve and Request changes are off on your own pull request (GitHub does
not allow them) and say so. Discard deletes your pending comments from
GitHub after asking. After a review is submitted the pull request, the
list and "Needs your attention" are read again; what GitHub refuses (a
closed pull request, for one) shows in a banner with GitHub's reason.

The files and the diff are read once for each head of the pull request, and
again when a push moves it. Only the rows in view are made and each file's
layout is kept, so a pull request with 40 files and 20,000 lines scrolls as
a small one does. Offline, what was read still shows, faded, under a banner;
comments, viewed marks and reviews are off and say why.

## Commits

The history, newest first, with its graph on the left: each branch a
straight line in its own colour (the base branch's blue, the current one's
mint), a commit a dot, a merge a square, HEAD a ring. Where a line joins
another it turns at 45° and runs on straight. Before a commit's message
are its refs: HEAD, the current branch, other branches, remote branches
and tags; those that do not fit are counted as "+2". At the right are the
author, the short SHA and how long ago it was made.

The button left of the filter says which history shows: the current
branch's, or "All branches" (`a` switches). The filter (`/`) keeps the
commits whose message, author or SHA has what you type, without the graph.
The history is read a page at a time as you move or scroll toward its end,
so a long one opens as fast as a short one.

Under the list is the selected commit: its subject, Copy SHA (`y`) and
Branch here (`b`), who made it and when, its SHA and parent, the files it
changed with their lines added and removed, then its diff. A click on a
file scrolls the diff to it. A merge is shown against its first parent,
and says so; the first commit says "root commit". The list keeps about
two fifths of the height, in whole rows; in a window too short for both,
the list takes it all.

↩ gives the diff the keys: `j` / `k` and the wheel scroll it, and the list
stays in view with its selection. Esc gives the keys back to the list.

`y` copies the commit's full SHA and the footer says so. `b` asks for the
name of a new branch at the commit and `t` for a new tag; ↩ makes it, Esc
cancels. The branch is not checked out. A name git does not accept is
refused under the field, which stays open.

The history is read again when HEAD or its upstream moves (a commit, a
push, a pull, a checkout, a fetch) and on `r`; the selection stays on its
commit. A branch or tag made elsewhere shows after `r`.

## Branches

Local branches first, then each remote's, each section with its count; a
remote's says where it is ("origin · github.com/owner/repo"). The current
branch comes first, then the others by their last commit, merged and stale
ones last. A row has the branch's name (cut with "…" when long), what it
is, how far it is from its upstream (↑ ahead in mint, ↓ behind in amber,
"—" without one, "gone" when the remote deleted it), its last commit's
subject and how long ago it was made, and its pull request's number when
GitHub has one. "current" is the branch checked out; "merged" is in the
base branch, so deleting it loses nothing; "stale" has had no commit for 3
months. Each has its own word and icon, merged and stale rows are dim, and
a stale one's word is in a dashed outline. In the narrow panel the subject
is left out. On a detached HEAD no branch is current and "detached at" and
the commit show above the list. The filter (`/`) keeps the branches whose
name has what you type.

Under the list are what the words mean and a bar with the selected
branch's actions (the current branch's while none is selected): Checkout
(↩), Rename (`r`), Pull (⇧P), Push (`p`) and Delete (⌫). One that cannot
run is off, and its key or a click says why in place of the legend: the
current branch is already checked out and cannot be deleted, a branch
without an upstream has nothing to pull (Push sets one), and a remote
branch is not renamed, pulled or pushed here. Fetch (`f`) and New branch
(`n`) are beside the filter; without a remote, Fetch is off and says so.

↩ checks the branch out. When git would overwrite your changes it refuses,
the banner says which files, and nothing changes. On a remote branch, ↩
makes a local branch that tracks it, or checks out the one that already
does.

`n` asks for a new branch's name under the list; ↩ makes it from the
selected branch's tip and checks it out, Esc cancels. `r` renames: the
field starts with the old name, all selected. A name git does not accept
is said above the field, which stays open.

⌫ asks before deleting, saying what is lost: "1 commit on this branch is
not on any other branch. Deleting it loses that commit.", or that it is
merged and loses nothing. When the branch's upstream is a branch on a
remote, "Also delete origin/…" names that remote branch and deletes exactly
it too; an upstream that is another local branch, or is gone, offers
nothing. The delete runs with ⌘⌫ or a click, never ↩;
a branch with commits on no other branch is deleted only after the dialog
said so. On a remote branch, ⌫ deletes it from the remote, after asking.

`p` pushes the selected branch (one without an upstream gets one; one
whose upstream is a local branch goes to a branch of its own name on the
remote, and keeps that upstream), ⇧P
pulls it (fast-forward only; a branch not checked out is moved without a
checkout), and `f` fetches every remote and drops the remote branches
deleted there. While one runs its button says so, and the three are off
until it ends. ⌥⌘P force pushes after asking, as in the Overview: the
dialog names the remote branch written and the commits it would lose, "With
lease" first, and the confirm pushes the branch it named wherever the
selection went. A push refused because the remote has commits you do not
asks the same; one refused for another reason gets a banner with git's
words. Checkout, New branch and Rename run once at a time: a second ↩ or
Create while one waits does nothing. Failures get a short banner, with
Retry where trying again can help.

After each action the list is read again, and it is whenever the status
changes. The selection stays on its branch, follows a rename, and moves to
the next branch when one is deleted. In Branches `r` renames: the list
keeps up by itself, and `f` brings what the remote has.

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
| `r` | Read the repository again, or retry what failed (in Branches it renames; on a pull request it replies) |

In the Overview:

| Keys | Action |
|---|---|
| `s` / `u` | Stage / unstage the selected file |
| ⇧S | Stage all |
| `c` | Write the commit message |
| ⌘↩ | Commit (in the message field) |
| `p` / ⇧P / `f` | Push / pull / fetch |
| ↩ | The selected file's diff |

In Commits:

| Keys | Action |
|---|---|
| ↩ | Give the diff the keys (Esc: back to the list) |
| `y` | Copy the commit's SHA |
| `b` / `t` | A new branch / tag at the commit |
| `a` | All branches, or the current one |

In Branches:

| Keys | Action |
|---|---|
| ↩ | Check out the selected branch |
| `n` | New branch from the selected one |
| `r` | Rename the selected branch |
| ⌫ | Delete the selected branch (asks first) |
| `p` / ⇧P | Push / pull the selected branch |
| ⌥⌘P | Force push the selected branch (asks first) |
| `f` | Fetch |

In Pull requests:

| Keys | Action |
|---|---|
| `1`–`5` | Open / Mine / Review requested / Draft / Merged |
| ↩ | Open the pull request |
| `c` | Check out its branch (`gh pr checkout`) |
| `o` / `y` | Open it on GitHub / copy its link |
| `r` | Read GitHub again |

On a pull request:

| Keys | Action |
|---|---|
| `j` / `k` | Scroll, stopping on checks, threads, commits and files |
| `[` / `]` | Previous / next tab |
| ↩ | Open the check's page, review the file, or reply in the thread |
| ⇧R | Review the changes |
| `m` | The merge box (← / → choose how) |
| ⌘↩ | Merge (asks first; in the reply field: send) |
| `r` | Comment, or reply in the selected thread |
| `x` | Resolve or unresolve the selected thread |
| `c` / `o` / `y` | Check out / open on GitHub / copy the link |

In a review:

| Keys | Action |
|---|---|
| `n` / `p` | Next / previous file |
| `]` / `[` | Next / previous change |
| `j` / `k` | Next / previous line |
| ← / → | Old / new side of a split diff |
| `v` | Mark the file viewed, or not viewed |
| `c` | Comment on the line |
| `r` / `x` | Reply to / resolve the line's thread |
| `d` | Unified / split |
| `t` | Filter files |
| ↩ | Fold or unfold the selected directory |
| `o` | Open the file on GitHub |
| ⌘↩ / ⇧⌘↩ / ⌥↩ | Approve / request changes / comment (each asks first) |
| ⌘⌫ | Discard the pending review (asks first) |
| Esc | Close the review |

While the command field or a filter has the keys, letters type into it:
←, →, ⌘← and ⌘→ move, ⌥⌫ deletes a word and ⌘⌫ the line, ⌘A selects it
all and ⌘V pastes the clipboard's first line. Input methods compose in
place. In a filter ↑ and ↓ move in the list and ↩ goes to it.

## Confirmations

An action that loses work or that others will see asks first, over the
panel. Cancel has the focus to begin with, so ↩ or Space cancels; Tab and
⇧Tab move between the controls, Space ticks a box and ↑ / ↓ choose between
options. The action itself runs only with its keys, or a click on it: ⌘⌫
for a delete or discarding a pending review, ⌥⌘P for a force push, ⌘↩ for
a merge or an approval, ⇧⌘↩ to request changes and ⌥↩ for a review that
comments. A plain ↩ on the action does nothing. A review's question has a
field for its summary: Tab goes to it, and Return there is a new line.

Holding a key down does not confirm: the keys that open a question are
also the keys that answer it, so only a new press (or a click) runs the
action, never the key still held from the press that asked, even when
the question comes up a moment later after a read. Across the panel only
moving and typing repeat while a key is held; a key that opens, sends,
commits or switches acts once per press.
