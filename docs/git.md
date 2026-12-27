# Git panel

⇧⌘G, or the "Git ⇧⌘G" chip in the title bar, shows a panel for the
repository of the focused pane on the right of the window, under the tabs
and above the status bar. The panes make room for it and get their space
back when it hides; the chip is lit while it shows. Each window has its
own, and one left open is open again when NyX restores the session.

The panel is 640 points wide, 520 in a window narrower than 1180 points. In
a window narrower than 1000 points it lies over the panes' right side
instead of taking room from them. ⇧⌘\ (or the button at the top right of
the panel) spreads it over the whole window and back, and opens it over the
whole window when it is hidden; the panes keep their size under it. A pull request's [review](#reviewing) spreads it by itself,
and closing the review gives back the width it had.

## What it shows

The header names the repository of the focused pane's directory, found the
way the [sidebar](sidebar.md) finds its root, and the branch the status bar
shows. Focus a pane in another project and the panel follows. Its section,
and whether it is expanded over the panes, come back with the window when
NyX opens again.

The rail on the left has the five sections: Overview, Pull requests,
Commits, Branches and [Review](#review), each with the keys that go to it. The section shown
is mint. `?` at the bottom lists the panel's keys.

Under the branch, the header says how far it is from its upstream: "↑2
ahead ↓1 behind · fetched 2m ago", the ahead count in mint and the behind
count in amber. Without an upstream it says "no upstream", on a detached
HEAD "detached at" and the commit, in a repository without commits "no
commits yet", and "… is gone" when the upstream branch was deleted from
the remote. "Fetched" is the time of the last fetch, from whatever fetched
(the panel, the terminal, an editor); it keeps up as the minutes go by.
A click on that line, or `f` in any section (outside a text field), fetches
in the background; the line says "fetching…" until it ends.

Ages read the same everywhere in the panel: "now", then minutes, hours,
days, weeks, months and years ("5m", "3h", "2d", "2w", "4mo", "1y"), or
"5m ago" where they make a sentence.

The Overview, Commits and Branches read the repository. Pull requests
read GitHub, through the [GitHub CLI](https://cli.github.com) (`gh`):
NyX keeps no token of its own. Outside a repository each section says the
directory is not one. The footer says which keys work where you are.

The panel keeps the keys while it is focused: Esc that closes a menu, a
popover or a notice does only that, and an answer from GitHub, a timer or
the window coming back never hands the keys to the terminal. A menu or
popover stays open when the window loses focus. A bar of actions too
narrow for its buttons drops their keycaps first (the keys still work),
then puts those that do not fit behind "⋯", a menu of them.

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

### What is kept on disk

Every screen shows at once what was read the last time, for every
repository, even after NyX was quit, and reads it again in the
background; what is read takes its place. A copy on disk never stands in
for a read: the screen is read when it shows, as without it. Going back
from a pull request to the list, or from one section to another and
back, shows what the session read, with no loading state.

| What | Kept | Read again |
|---|---|---|
| The status (Overview) | the last status read | at once; the copy shows faded until it comes, and nothing is staged, committed, pushed or pulled from it |
| Branches | the last list read | when the panel opens; faded until then, and no branch is checked out, made or deleted from it |
| Commits | the first 200 commits of HEAD's log and of every branch's | when the section shows; faded until then |
| Pull request lists | each filter and order, every page read | when the section or the filter shows, with "refreshing…" |
| A pull request's page | its last 50 opened, as shown (a write the panel made included) | when it opens; ↻ is dim while it is read |
| A review's files | the last 50 read, with their viewed marks | when the review opens |
| A review's diff | the last 20, by pull request and head commit | never again at the same head (⌃R reads it anyway); a new head is read |

The files are in `~/Library/Application Support/Nyx/github` (GitHub's,
one per repository and value, named after the host, the owner and the
repository) and its `local` folder (the status, branches and log, named
after the repository's folder and a hash of its path, so two checkouts
never share one). Each is written whole to a temporary file and renamed
into place. A file older than 30 days goes; the details, files and diffs
of one repository keep the most recently opened 50, 50 and 20, and the
local folder 150 files in all. A diff of more than 4 MB, or a page of
more than 8 MB, is not kept. A file that cannot be read (written by an
older NyX, cut short) is ignored and written over by the next read.

A write the panel makes shows at once and is kept on disk as it shows; a
read GitHub answers from before the write, in the seconds after it,
neither takes it back on screen nor on disk.

Outside a repository every section (Overview, Pull requests, Commits and
Branches alike, their icons on the rail all dim) says the directory is
not one, with "git
init": ⌘↩ (in any section) or a click starts a repository there, and the
panel shows it at once. A repository made in the shell (`git init`, `git clone … .`) shows
at the next read: when the shell is back at its prompt, the window comes
back to the front, or on `r`. NyX has no "open folder" action: to see
another repository, `cd` to it in the pane. The filters typed for one repository's lists are not
kept for the next one's.

## Overview

The top card is the branch: its name with "current" (or the commit and
"detached"), Pull (⇧P) and Push (`p`), the upstream's name (the header
says the commits ahead and behind it, so the card does not again), and the base branch the repository
compares with (its default branch). A merge, rebase, cherry-pick, revert or
bisect in progress is said on the card, with how to go on in the terminal;
commit and pull wait until it ends. When the branch has a pull request on
GitHub, the card's base line says so ("#418 open") and names a check that
fails on it ("Build NyX.app failing"); a click on "#418", or `v`, opens it.

Signed in to GitHub, "Needs your attention" comes next: open pull requests
waiting for your review (a blue comment icon), yours with a failing check
(a red ✕) and yours with changes requested (orange), each with its title,
number, author, the reason and its age. `j` / `k` stop on them as on files,
and ↩ opens the pull request in Pull requests. Signed out, or with nothing
to do, the card is left out.

The working tree card below says how many files are staged, unstaged and
untracked, with Stage all (⇧S) and Commit… (`c`), then lists the files in
those three groups. Each row has the file's status letter (M, A, D, R, C, T,
U for a conflict, ? untracked), its folder dim and its name (a rename shows
"old → new"), and the lines added and removed (or "binary"). Under the
pointer a row shows Stage or Unstage, which does what `s` or `u` does, and
Discard… (⌫) when it is not staged. A file with conflicts is marked
"conflict". A long folder is cut with "…" so the name always shows; a name
that is not UTF-8 shows with "�" for what cannot be read, and is still
staged and diffed under its real name. The labels Unstaged and Untracked have
Discard all… ([Discarding changes](#discarding-changes)). Only the rows in view are made, so
a tree with thousands of changed files stays quick. With nothing to commit
the card says "Working tree clean", with Push when commits are waiting to
be pushed.

`j` / `k` move over the files (the selected one shows `s stage` or `u
unstage`, and `↩ diff`), `s` stages the selected file and `u` unstages it,
whichever group it is listed in. After a change the selection stays on the
same file in the same group, or on the next one when the file left the
group, so `s s s` stages files one after the other. A click selects a file,
a double-click opens it.

↩ shows the selected file's diff, with "← Overview" at its top and Esc
to go back. Lines wrap at the
panel's width and are never cut. Hunk headers are blue; each line has its
old and new number, `+` or `−`, a green or red fill, and the words that
changed in a brighter one. Binary files, renames, copies, mode changes and
"No newline at end of file" are said, and so is a diff cut for being too
long (over 20,000 lines or 8 MB). `j` / `k` and the arrows scroll a line, Space and
PageUp / PageDown a page, `g g` / ⇧G or Home / End go to the ends, and the
wheel scrolls. `s` and `u` work there too, as does the Stage or Unstage
button in the diff's header, and the page follows the file into its new
group; once the file has no changes left it says so. ⌫ and Discard… in the
header discard what the page shows.

### Discarding changes

⌫, or Discard… on the row, discards the selected file's change that is not
staged. ⇧⌫, or Discard all… on a group's label, does it for all files of that
group. A dialog first names the files and says what becomes of them; Cancel has
the focus, and ⌘⌫ or a click on Discard does it.

| The file | Discarded |
|---|---|
| Changed or deleted, also when it was made a link or something else | Goes back to what is staged of it, or else to the last commit |
| New (untracked) | Is removed, with the folders that are empty without it |
| Staged | Refused: unstage it first. What is staged of a file is never touched |
| In conflict, renamed, ignored, a submodule or a repository of its own | Refused, in a sentence |

Afterwards a banner says what was discarded, with Undo. `z` is Undo too, also
once Esc has put the banner away, for the last discard of this repository until
the panel goes to another one. Undo puts everything back, or nothing when one of
the files has changed since: then a dialog says where the copies are.

Before NyX changes anything it copies the files to
`~/Library/Caches/Nyx/discarded/<repository>/<time>-<id>/files`, under the paths
that they have in the repository. Only your user can read them. They are the
bytes of the files and not a patch, so line endings, filters and binary files
come back as they were, and not in the Trash, which renames files and cannot
give them back to their place for sure. They are kept for 14 days, and 200 MB of
them at most: the oldest go first. One discard has 50 MB at most, and more is
refused.

All of the files are discarded or none. NyX refuses while a commit is made in the
repository, and when a file changes while it is copied. Git writes the files
itself, without `--force`, so something that is saved there in between stays.
A phone discards in the same way ([Remote](remote.md#discarding-changes)).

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
nears the end. The sort button at the right of the line under the chips
("Updated ▾", or `s`) opens the orders in a menu under it, the list
still showing: Recently updated, Newest, Oldest, Most commented and Least
recently updated. `j` / `k` (or ↑ / ↓) and ↩ (or a click) choose one;
Esc or a click outside closes it. GitHub sorts the whole list, not only what was
read; each repository keeps its order while NyX runs, and the list kept on
disk is kept per order. Chips at the top pick Open, Mine, Review requested, Draft or
Merged (keys `1` to `5`) with their counts; under them, when the list was
read and how many it has. A chip shows its key only beside its count;
when the chips are too wide the keys go first, then "Review requested"
says "Review", then the chips draw tighter, and only then the counts go
(the narrow 520-point panel keeps all five counts); past that the row
starts late enough to keep the chosen chip in view. `/` filters what was read by title, author,
branch or `#number`.

Each row has the state's icon (open mint, draft dashed, merged purple,
closed red), the title, the number and how long ago it changed; under it
the author, the head branch (cut in the middle when long, so both ends
show) and "→ base" whole after it (left out when the base is the
repository's default branch), the number of files when there are many, the checks (✓ alone when
all passed, ✕ and how many failed in red, ● and how many run in amber, "—"
without checks), the review ("Review pending", "Your review", "Approved",
"Changes requested", "No reviews", "Draft") and the comment count (left
out when there are none). At the narrow width the comment count goes
first, then the author's name (the avatar stays).

Outside a repository, ⌘↩ starts one here as in the other sections.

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
beside when the list was read; GitHub's answer takes their place (and
"refreshing…" goes then, also when the sign-in check fails). Who is
signed in is asked of `gh` once per repository while NyX runs, and again
only after a read finds you signed out.
A read that failed (offline, rate limited, timed out) is not retried by
itself: only on `r` or Retry, when the section shows again, or at the next
three-minute read. `r` on any screen reads GitHub itself, never what the
session holds; on a pull request's page and its review, where `r`
writes, it is ⌃R, or the ↻ button in the page's header (⌘R stays the
app's Reload); while that read is out the button is dim, as wide as
ever, and takes no click. When the window comes back to the front, what the
section shows of GitHub is read again if it was read more than 30 seconds
ago, so a change made on github.com meanwhile shows.

What the panel writes shows everywhere without `r`: on the page where it
was done, on the pages under it, and in the other sections when you go
back to them. Each write says what it changes (the pull request's page,
the lists and their counts, "Needs your attention" and the branch chips,
the status, the branches), and all of that is read again at once and,
because GitHub's lists answer from before a write for a few seconds, twice
more within about 15 seconds. What a write is known to have changed (an
approval or a request for changes, a close, a reopen, a draft, a merge, a
new title or description, a new comment or reply, an edited comment
(marked "edited"), a deleted one, a thread resolved or unresolved) shows
at once, before any read, and a read that comes back without it in those
seconds does not take it back.

Why a key or a click did nothing ("You can't request reviews on this
repository", "Not available.") and what the app says (a copied command)
show in a strip over the top of the list, which moves nothing (on a pull
request's page it sits under the row of the page's buttons, so they stay
clear): it goes at the next key or click, or after 4 seconds, in a window
in front or not. Why GitHub refused a write stays there until the next
key or click.

When GitHub cannot be reached, the last list read (kept on disk in
`~/Library/Application Support/Nyx/github`) shows faded under "Offline.
Showing pull requests from 12m ago." with Retry; commits, branches and the
working tree still work. A rate limit says so, with GitHub's message and
Retry.

Without `gh`, the section says to install it (`brew install gh`). Signed
out, "Sign in with gh auth login" (or ↩) types `gh auth login` at the
focused pane's prompt without running it and gives the pane the keys:
Return there runs it. Only a shell waiting at its prompt gets it: when the
focused pane runs something (an editor, vim, a REPL, a long command) or
shows a preview, the command goes on the clipboard instead and the panel,
which keeps the keys, says "Copied: gh auth login" and to paste it at a
shell prompt. Retry (`r`) checks again. A repository with no
GitHub remote says so; everything else in the panel works without GitHub.

### A new pull request

New pull request (`n`) on the list opens the form of the branch checked
out; the Overview's branch card and the Branches screen's bar have New
pull request (`v`) for a local branch without one (not the base branch).
Like GitHub's "Open a pull request", the form says what merges into what
("Merge 2 commits into main from feat/x") and lists those commits.
"base: main ▾" (or `b`) opens the branches on GitHub to merge into, the
default first: `j` / `k` and ↩ or a click choose, Esc closes. Draft (`d`)
opens it as a draft.

The field at the bottom holds the title on its first line, then a blank
line and the description, as a commit message does. It starts from the
repository's pull request template (`.github/`, the root or `docs/`, in
any case); without one, from the commit's subject and body when there is
one commit, else the branch's name in words and a line for each commit.
What you type stays when the form reads again. The field has the keys
when it opens; Esc (or Done) leaves it, and ↩, `e` or a click on it goes
back.

Create pull request (⌘↩, or a click) is off and says why while the branch
is not on GitHub, has commits GitHub does not have, has no commits the
base lacks, already has an open pull request (Open #N, `o`, goes to it),
or the title is empty. A branch GitHub lacks or is behind on shows Push
first (`p`), which pushes it as Push does (setting its upstream) and reads
the form again; a branch that moved on both sides says to pull, then push.
It is created once, as the field says, and its page opens over the list.
When GitHub refuses (a pull request already open, no permission), it says
why and keeps what you wrote.

### A pull request

↩ on a row opens its page: ← Pull requests (Esc), Review (⇧R), Checkout
(`c`), GitHub (`o`), ↻ (⌃R, read it again) and ⋯ at the top (a narrow
panel drops the keys first, then GitHub's word for its icon, then
Checkout, which ⋯ also has; Review always stays), the title and number, its state and "you
want to merge 4 commits into main from feat/history-palette", then the tabs
Conversation, Commits, Checks and Files (`[` and `]` move between them).

Conversation has the description, then the checks: five or fewer are
all listed; more, the ones that need eyes (failing, running or required,
the required failing ones first) with "Show all N checks" under them (↩ or a click shows the rest, again shows fewer; N is
the tab's count, "Show all 100 of 102 checks" when GitHub gave the first
100 of more; GitHub is read on, a hundred at a time, up to 500). A check's Details ↩ (and its Log and Re-run) show on the
one selected or under the pointer; a long name is cut, never its state
word. The Checks tab lists them all, failing, then running, passed and
skipped; with several workflows (or apps) they are grouped under a head
row each with its name and how many passed (✓), failed (✗) and run (●):
the groups with a failing check first and open, those that passed
folded; ↩ or a click on a head opens or folds it. Then the
reviewers and their review, the labels, and the timeline down a rail:
pushes with their commits, reviews, comments and review threads with
their file, line and code. A comment, a review with text, the description
and an open thread are each a box with a head strip (avatar, name, what
they did, when); their buttons show on the one selected or under the
pointer. A thread on several lines lights all of them. A resolved or
outdated thread is folded, as GitHub folds it: one line with ▸, its place,
"Resolved" or "Outdated", and "3 comments · Zoë" (kept whole: the path is
cut in its middle first), with Show (and Unresolve). A thread the code
moved under since says "originally line 291" (the line of its own time),
as the code it shows is numbered. ↩, Space or a click on it (or Show) opens it to its code and
every comment, with Reply…, Resolve and Hide; again folds it. `z` (or "Show resolved threads" in
the ⋯ menu) opens every one, and when all are open folds them again; what
is opened stays open while the page is. A review whose comments on the
code are all resolved says so under it ("3 comments on the code · all
resolved"), so they are not missed.

Bots’ comments and reviews (`github-actions`, Codecov, CodeRabbit, Copilot
and others) show like people’s, their login followed by a dim "bot".

Bodies (the description, comments, reviews and the comments of review
threads, here and in the review) show as GitHub renders them, markdown and
the HTML GitHub allows in it: headings (a rule under the first two
levels), bold, italic, struck text, inline code, `<sub>`, `<sup>` and
`<small>` smaller and dim, `<kbd>` keys, lists (nested, numbered, task
lists with their boxes), quotes with a bar and alerts (`> [!WARNING]`) in
their colour with their title, code blocks in a box with their language
(a `suggestion` block is a "Suggested change"; a `diff` block is coloured),
tables with their columns fitted to the page and wrapped, rules, and
`<details>` folds: "▶ summary", open when GitHub has it open. Links are
blue; @mentions and #123 too. An image is never loaded: a badge (small, or
in a `<picture>`, as Copilot's "High severity") is a pill of its alt text
coloured by what it says (high and critical red, medium and warning amber,
low and info blue, passed green); another image is a "🖼 alt" chip that
opens it; one with an empty alt shows nothing. HTML comments, scripts,
styles, SVG and frames go with their content; other tags go and their text
stays; entities are decoded. Nothing in a body is loaded or run.

Links and folds are stops inside their entry: Tab and ⇧Tab move between
them in reading order (selecting their entry), ↩ follows the link or opens
or shuts the fold (Space too, on a fold), `y` copies the link, and a click
does the same. A fold keeps its state while NyX runs. A link to a comment,
review or thread of the same pull request (`#discussion_r…`,
`#issuecomment-…`, `#pullrequestreview-…`) selects it on the page; #123
opens that pull request's page when the lists have read it, else GitHub's;
other links open in the browser. `j` / `k` go on from entry to entry.

A body with nothing to show (only markup) says "No text". One GitHub hides
says so ("Hidden on GitHub as outdated. Show"), folded as on GitHub;
Show (a click, or Tab to it and ↩) shows it, Hide folds it again.

The timeline is read as its first 100 entries and its last 100 (a bot
reviewing every push fills a hundred fast): on a longer pull request a row
between them says how many more are on GitHub ("104 more entries are on
GitHub (o).").
Commits lists the commits, Checks the checks, Files the changed files with
their lines added and removed; ↩ on a file opens the review at that file.

A long page scrolled past its header keeps a 36-point strip pinned at the
top: ← back, the number and title, the state and the four tabs with
their counts, each a click as in the header. A comment selected with `j`
/ `k` shows whole, under that strip and above the merge box.

`j` / `k` scroll, stopping on what can be acted on: a check (↩ opens its
page on GitHub), a thread, a commit (↩ or a double-click opens it in
Commits, `y` copies its SHA), a file. Space and PageDown go down a page,
PageUp up one, Home and End (or ⇧G) to the ends. `r` writes a comment, or a
reply in the selected thread, in a field at the bottom: Return is a new
line, ⌘↩ sends, Esc keeps the draft for the next `r`. While the field
shows, its draft kept, ⌘↩ is still its Send (the merge box is hidden
under it). A draft belongs to its pull request and thread: another pull
request starts its own, and a send still on its way (one at a time for
each) is answered on the pull request it was for, never on the one shown
since.

A comment or reply shows the moment it is sent: the field closes and the
new comment is at the end of the conversation (a reply at the end of its
thread), whole and in view above the merge box, with "Sending…" in its
head and no buttons until GitHub has it; then it is the real one, in the
same place. An edit shows its new text at once with "Saving…"; a delete
takes the comment away as it is confirmed. If GitHub refuses, it is put
back as it was: a new comment goes and its text is back in the field
(open again, when no other is), an edit shows the old text and its field
opens with the new, a deleted comment comes back; a notice says why.
While a send is on its way, ⌘↩ does nothing (not a merge). `x` resolves the selected thread, or unresolves it. The selection
stays on its thread or check when the page is read again.

Each of these is also a click. The conversation ends with "Write a
comment" (as `r`); an open thread ends with Reply… (as `r` on it) and
Resolve conversation (as `x`, off for those who can neither push nor
wrote the pull request), a resolved one has Unresolve; the field has Send
(⌘↩) and Cancel, which closes it and keeps the draft (as Esc). The tab
Conversation shows how many comments and reviews the pull request has.

The description, each comment, each review's text and each comment of a
thread is a stop for `j` / `k`, with what GitHub lets the viewer do with it
under it. Its reactions show as on GitHub, an emoji and a count, lit when
one is the viewer's: a click on one adds it or takes it back at once (one
at a time for each; it shows as asked until the page is read again, and
as it was if GitHub refuses). ☺ shows on the comment selected or under
the pointer, in its head strip beside Quote reply (in its reactions' row
where it has some, so a comment with none has no empty band under it); it (or `+` on the selected comment) opens the
eight reactions in a small menu by the ☺ (above it near the bottom of the
page), `1`–`8` or a click toggling one; Esc or a click outside closes it,
not the page. Quote reply (or `q` on the selected comment), on anyone's comment,
review text or the description, opens the composer with its markdown
quoted (`> ` on each line, then a blank line): a thread's comment in the
reply to that thread, anything else in a comment on the pull request.
A draft kept for it stays, the quote going after it. A comment that was
edited says "edited". Edit (or `e`) opens the
field with its text as GitHub has it; ⌘↩ or Save saves it, Esc keeps the
draft. The description can be emptied; the title (`t`) has one line,
Return adding none. Delete (or ⌫) asks first, naming the comment, and
deletes only with ⌘⌫ or a click; a review's text cannot be deleted, only
edited. What the viewer may not do is not offered.

A check is named as on GitHub, its workflow first ("CI / Build NyX.app"),
with a "Required" pill when branch protection needs it to pass. On a
failed GitHub Actions job, at its right while it is selected or under the
pointer, are Log (`l`), Re-run failed (`u`) and Re-run all (⇧U). Log reads the job's failed steps (`gh run view
--job --log-failed`) into the page: its last 400 lines, without the step,
the time, escape sequences or control characters; the whole log is on
GitHub (↩). A re-run asks first, names the workflow, and runs with ⌘↩ or a
click, once while it is on its way; the page is read again after. Without
write access to the repository the re-runs are off, and the card's header
says so once ("re-running takes write access"); a check of
another app (or a commit status) has neither, and opens on GitHub. `y` on
a check copies its link.

Reviewers are stops too. Under one who reviewed, Re-request review (or
`a`) asks them again at once; under one asked and not answered yet,
Remove request (or ⌫) asks first and takes the request back with ⌘⌫ or a
click. Request a review (⇧A) opens a picker under its button that takes
the keys: type part of a name or login, ↑ / ↓ choose, ⌘↩ or a click asks
that person, Esc closes it. It offers GitHub's suggestions, then the people
who can be asked that GitHub finds for the text, never the author or
someone already asked. Each is once while on its way, and the page is
read again after. Asking takes triage or write access to the repository;
without it these are not offered, and ⇧A says "You can't request reviews
on this repository".

⋯ (or `.`) opens a menu under it: Edit title, Convert to draft or Ready for review,
Close pull request or Reopen pull request, and Check out branch when the
header had no room for its own button. `j` / `k` move in it, past the
entries that are off, ↩ or a click picks, Esc or a click outside closes
it. One the viewer may not use is off and says why. Every menu of the
panel (this one, the sort, the reactions, the reviewers, a new pull
request's base) opens the same way: a card under its button, kept inside
the panel, the first entry that can be used lit. A change of state asks first and runs with ⌘↩ or a click, only while
the pull request is still in the state the question showed: when it
changed meanwhile, NyX says so and reads it again.

The merge box is pinned at the bottom of an open pull request, on every
tab, folded to one bar: its state ("Blocked.", "Can merge." or "Ready."),
why on one line, and the method chosen on its button ("Squash and merge
▾"). `m`, or a click on the bar or its button, opens the whole box: Squash
and merge, Merge commit and Rebase and merge (only those the repository
allows; one the branch cannot use is off, and says why), the whole reason,
and Merge. `m` or Esc folds it again. In the open box ← / → or Tab choose
the method. A merged or closed pull request has only its bar, in its
colour ("Merged.", "Closed."). A draft has no merge button and no ⌘↩
merge: its one button, the primary one, is Ready for review, which asks
first as the menu's does; to a viewer who cannot change the pull request
it shows disabled, with "You can't change this pull request." Merging cannot be undone: it takes ⌘↩ or a click on the
button, then a confirmation naming the pull request, the method and the
base, which also takes ⌘↩ or a click. A plain Return never merges. A
blocked pull request (failing required checks, changes requested,
conflicts, a review required, behind its base) cannot be merged from
NyX: its button shows dim, without ▾ or keys, under the reason, its merge
methods are drawn plain (no fill, no ring, no clicks), and neither ⌘↩ nor
a click does anything (a disabled button has a faint
border, dim words and a dim keycap). The merge is of the head
and the method the confirmation showed: when a push came in while it was
open, NyX does not merge, says the pull request has new commits, and reads
it again (and GitHub refuses the merge if the branch moves later still).
The confirmation has "Delete feat/x after the merge", ticked when the
repository deletes head branches after a merge (offered only for a branch
of this repository you can push to; Space ticks it, and Return on it does
nothing, so a Return meant for the merge never changes it), and for a squash or
a merge commit a field with the commit's title and message as GitHub
would write them, to edit: the first line is the title. Emptied, GitHub
writes its own; a rebase has none.

When the repository allows auto-merge and the pull request is blocked
only by what is still to come (checks running, reviews), the button is
Enable auto-merge (⌘↩ or a click): it asks, then GitHub merges it with the
chosen method once it can, unless new commits come first (it is pinned to
the head shown, like a merge). Auto-merge that is on says so in the box,
and the button is Disable auto-merge, which asks too.
After a merge the page shows it merged at once; the page, the lists, the
branch chips and the working tree are read again.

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
yours not yet submitted, then Reply… and Resolve. A resolved thread is
folded to one line, "N comments", with Show N comments and Unresolve:
Show (or `z` on its line) opens it to read every comment, Hide folds it
again, and `z` on a line without one opens or folds every resolved thread
of the file. What is opened stays open while the review is. Threads whose line is no longer in the diff are at
the top of the file under "Outdated". On a line with a thread, `r` replies
and `x` resolves it (or unresolves it).

⇧J / ⇧K (or ⇧↓ / ⇧↑, or a ⇧-click on a line) choose a range of lines
from where the cursor was, lit in the diff; `c` then comments on all of
them, as GitHub's "comment on lines 29–30", the field under the last one.
A range is within one hunk; across two, NyX says so. Esc lets the range
go (the review stays), and a plain `j` / `k` or click starts afresh.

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
GitHub after asking. A review submitted shows at once on the pull
request's page (your row among the reviewers, the review in the
Conversation, the merge box's approvals), in the lists (the review
column, out of Review requested, its count) and out of "Needs your
attention"; all of them are read again too. What GitHub refuses (a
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
author, the short SHA and how long ago it was made. The graph's column is
as wide as the lanes of the rows in view: a straight stretch of history
has no empty lanes beside it. The list opens on HEAD.

The button left of the filter says which history shows: the current
branch's, or "All branches" (`a` switches). The ▾ beside it (or ⇧B) lists
All branches, the current branch and every local and remote branch.
It opens typing into its filter: letters filter the branches at once
(no `/` first), ↑ / ↓ move and ↩ (or one click on a row) shows that
branch's history; Esc closes the picker. The filter (`/`) keeps the
commits whose message, author or SHA has what you type, without the graph;
the selected commit's card comes right under a few results.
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
stays in view with its selection. Esc, or "← Commits" left of the filter,
gives the keys back to the list.

`y` copies the commit's full SHA and the footer says so. `b` asks for the
name of a new branch at the commit and `t` for a new tag; ↩ makes it, Esc
cancels. The branch is not checked out. A name git does not accept is
refused under the field, which stays open.

The history is read again when HEAD or its upstream moves (a commit, a
push, a pull, a checkout, a fetch), after a branch or tag is made, renamed
or deleted from the panel, and on `r`; the selection stays on its commit.
When the branch the log is of is deleted or renamed, the log goes back to
the current branch and says so. A branch or tag made in the shell shows
after `r`.

## Branches

Local branches first, then each remote's, each section with its count; a
remote's says where it is ("origin · github.com/owner/repo"). The current
branch comes first, then the others by their last commit, merged and stale
ones last. A row has the branch's name (at most two fifths of the row,
cut in its middle with "…" when long, so its end shows), what it is, how far it is from its upstream (↑ ahead in mint, ↓ behind in amber,
"—" without one, "gone" when the remote deleted it), its last commit's
subject (in the room left, at least 160 points, else left out) and how long ago it was made, and its pull request's number when
GitHub has one: a click on it, or `v`, opens the pull request. "current" is the branch checked out; "merged" is in the
base branch, so deleting it loses nothing; "stale" has had no commit for 3
months. Each has its own word and icon in a pill, and merged and stale
rows are dim. In the narrow panel the subject
is left out. On a detached HEAD no branch is current and "detached at" and
the commit show above the list. The list opens on the current branch. The filter (`/`) keeps the branches whose
name has what you type.

Right under the list are what the words mean, and at the bottom a bar with the selected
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

## Review

What coding agents found in the repository, published with `nyx review`: a card
for each review, with its findings, each over its lines in the diff. It is not
the review of a pull request on GitHub, which is [above](#reviewing), and nothing
of it goes there. `↩` shows a finding, `n` / `p` go to the next and the previous
one, `o` opens its lines in the editor, `s` has what can be said of it, Space
selects several, and `c` copies a request to repair them. [Reviews by your
agents](review.md) has all of it.

## Pointing at lines of a diff

With [NyX Pilot](pilot.md) open (⇧⌘P), a click on a line of a diff points at it: in a
file of the Overview (staged, unstaged or untracked), in the commit of
Commits and in the review of a pull request. In a review it is all of the
range you chose with ⇧J or a ⇧-click when the pointer is in that. Picking
never acts: git is not run, and nothing is staged, opened, folded or selected.

- While Pilot points, a click anywhere in the diff is only for that, also on
  the buttons in it: Stage in the file's header, Viewed, Comment and what is
  in a review's threads. Their keys work once the panel has the keys. The
  wheel still scrolls, and the lists, the buttons around the diff, dialogs
  and menus work as ever.
- What is shared says where it is, as
  `git diff · src/login.rs · new 41-43 · unstaged`: the path from the root of
  the repository (`old → new` of a file with a new name), the side and the
  numbers it has there, and which diff it is, which is also `staged`,
  `untracked`, `commit abc1234` or `PR #418`. A line that did not change is
  `new`, or `old` in the left half of a split diff.
- The line comes with its hunk's `@@` line and three lines on either side,
  with their `+` and `-`; it is said when the hunk has more. Of a range of
  more than 40 lines or 5,000 characters the lines around the pointer are
  shared, and the numbers are of those.
- Only lines can be pointed at. A header, a thread, a file without a diff and
  a line of a conflict that git gives no number are not picked.
- The lines under a finding in [Review](#review) are not picked either: a click
  there does what it always does. Open them in the editor with `o` to point at
  them.

The line around a target goes with it as the diff scrolls, and hides while
another file or page shows or the panel is closed. When the diff is read
again it is the same target only if that diff still has all of its lines,
with their numbers, signs and text. Else it is gone and the agent cannot
point at it any more, as after a stage, a commit, a checkout or a line put
in above it: it is never moved to what is there now. While the diff does not
show, a file that is no longer in the status ends its targets at once;
another change to it is seen when the diff shows again.

## Keys

Showing the panel gives it the keys; a click in it does too. Esc at its top
level, or a click in a pane, gives them back to the pane. While the panel
has them nothing typed reaches the pane, and while a pane has them nothing
reaches the panel. ⌘ shortcuts work in both. With NyX's editor in the
focused pane, ⌘S, ⌘W, ⌘F and ⌘G the panel does not use go to the editor,
which gets the keys back, as from the sidebar.

The keys never go to a pane the panel hides. When they leave it for the
panes (Esc, a click outside it, another pane focused, ⌘F, a key the editor
takes), an expanded panel narrows back to its width first (a review it
spread over the window stays narrowed until the next one); in a window
narrower than 1000 points, where it lies over the panes, it closes. Docked
beside the panes it stays as it is. Expanding it (⇧⌘\) gives it the keys,
and so does a session reopened with it expanded.

⇧⌘G hides the panel from the panel itself, whatever the focused pane runs,
and shows or hides it from a shell's pane and from the sidebar beside one.
It stays the previous match, as in every macOS search field, where a search
is open: in NyX's editor (the keys with the editor's pane, or with the
sidebar, the finder, the history palette or a tab's name over it), and in a
pane's search field (⌘F).

| Keys | Action |
|---|---|
| `g` then `o` / `p` / `c` / `b` | Overview / Pull requests / Commits / Branches |
| `j` / `k`, ↓ / ↑ | Next / previous row |
| `g g` / ⇧G | First / last row |
| PageUp / PageDown / Home / End | A page up / down, the first / last row |
| ↩, or a double-click | Open the row |
| Esc | Back one level: a field, the keys list, an open row, then the keys to the pane (an expanded panel narrows, one over the panes closes) |
| `/` | The section's filter |
| `?` | The list of keys (the page shown first: on a pull request's page its keys, then the list's); Esc or `?` closes it, `j` / `k` and the wheel scroll it |
| `f` | Fetch, from any section (or a click on the header's sync line) |
| ⌘↩ | Start a repository, outside one |
| ⇧⌘\ | Over the whole window, and back |
| `r` | Read the repository again, or retry what failed (in Branches it renames; on a pull request it comments or replies) |

In the Overview:

| Keys | Action |
|---|---|
| `s` / `u` | Stage / unstage the selected file |
| ⇧S | Stage all |
| ⌫ / ⇧⌫ | Discard the selected file's change / all of its group (asks first) |
| `z` | Undo the last discard |
| `c` | Write the commit message |
| ⌘↩ | Commit (in the message field) |
| `p` / ⇧P / `f` | Push / pull / fetch |
| `v` | The branch's pull request, or a new one |
| ↩ | The selected file's diff |

In Commits:

| Keys | Action |
|---|---|
| ↩ | Give the diff the keys (Esc: back to the list) |
| `y` | Copy the commit's SHA |
| `b` / `t` | A new branch / tag at the commit |
| `a` | All branches, or the current one |
| ⇧B | Choose the branch whose history shows |

In Branches:

| Keys | Action |
|---|---|
| ↩ | Check out the selected branch |
| `n` | New branch from the selected one |
| `v` | Its pull request, or a new one |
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
| `n` | New pull request, of the branch checked out |
| `s` | Sort: recently updated, newest, oldest, most commented, least recently updated |
| `c` | Check out its branch (`gh pr checkout`) |
| `o` / `y` | Open it on GitHub / copy its link |
| `r` | Read GitHub again |

On a pull request:

| Keys | Action |
|---|---|
| `j` / `k` | Scroll, stopping on checks, threads, comments, commits and files |
| `[` / `]` | Previous / next tab |
| ↩ | Open the check's page or the commit, review the file, reply in the thread, or show all checks |
| Space | A page down (on a fold or a link: open it) |
| PageUp / PageDown | A page up / down |
| Home / End, ⇧G | The top / bottom of the page |
| Tab / ⇧Tab | Next / previous link or fold in the bodies |
| ↩ | Follow the selected link, open or shut the selected fold |
| ⇧R | Review the changes |
| `m` | Open or fold the merge box (← / → or Tab choose how; Esc folds it) |
| ⌃R | Read the page again from GitHub (or ↻) |
| ⌘↩ | Merge, or enable / disable auto-merge (asks first; not on a draft or a blocked one; in the reply field: send) |
| `r` | Comment, or reply in the selected thread |
| `x` | Resolve or unresolve the selected thread |
| `z` | Show or hide every resolved and outdated thread (↩ or Space: the selected one) |
| `q` | Quote the selected comment in a reply |
| ⇧A | Request a review (type, ↑ / ↓, ⌘↩ asks) |
| `a` | Re-request the selected reviewer's review |
| `e` | Edit the selected comment or the description |
| ⌫ | Delete the selected comment, or take back the selected reviewer's request (asks first) |
| `+` | React to the selected comment (`1`–`8` pick, Esc closes) |
| `t` | Edit the title |
| `l` | The selected failed check's log |
| `u` / ⇧U | Re-run the check's failed jobs / all its jobs (asks first) |
| `.` | More: edit title, draft or ready, close or reopen, check out |
| `c` / `o` / `y` | Check out / open on GitHub / copy the link (on a check, its link; on a link of a body, it; on a commit, its SHA) |

In a review:

| Keys | Action |
|---|---|
| `n` / `p` | Next / previous file |
| `]` / `[` | Next / previous change |
| `j` / `k`, ⌃N / ⌃P | Next / previous line |
| Space / ⇧Space, PageUp / PageDown | A page down / up |
| Home / End, ⇧G | The top / bottom |
| ← / →, `h` / `l` | Old / new side of a split diff |
| `v` | Mark the file viewed, or not viewed |
| `c` | Comment on the line, or on the range chosen |
| ⇧J / ⇧K | Choose a range of lines (⇧-click too; Esc lets it go) |
| `r` / `x` | Reply to / resolve the line's thread |
| `z` | Show or hide the line's resolved thread (every one of the file, elsewhere) |
| `d` | Unified / split |
| `t` | Filter files |
| ↩ | Fold or unfold the selected directory |
| `o` | Open the file on GitHub |
| ⌘↩ / ⇧⌘↩ / ⌥↩ | Approve / request changes / comment (each asks first) |
| ⌘⌫ | Discard the pending review (asks first) |
| Esc | Close the review |

While a filter has the keys, letters type into it: ←, →, ⌘← and ⌘→ (or
⌃A and ⌃E) move, ⌥⌫ deletes a word and ⌘⌫ (or ⌃U) the line, ⌘A selects
it all and ⌘V pastes the clipboard's first line. Input methods compose in
place. In a filter ↑ and ↓ move in the list and ↩ goes to it.

## Confirmations

An action that loses work or that others will see asks first, over the
panel. Cancel has the focus to begin with, so ↩ or Space cancels; Tab and
⇧Tab move between the controls, Space ticks a box (Return does not) and ↑ / ↓ choose between
options. The action itself runs only with its keys, or a click on it: ⌘⌫
for a delete (a branch, a comment) or discarding changes or a pending review, ⌥⌘P
for a force push, ⌘↩ for a merge, an approval, a re-run of checks or a pull
request's change of state (close, reopen, draft, ready), ⇧⌘↩ to request changes and ⌥↩ for a review that
comments. A plain ↩ on the action does nothing. Only the question whom a
[finding](review.md#what-becomes-of-a-finding) is assigned to starts in its field
and takes ↩, since that can be changed at any time. A review's question has a
field for its summary: Tab goes to it, and Return there is a new line.

Holding a key down does not confirm: the keys that open a question are
also the keys that answer it, so only a new press (or a click) runs the
action, never the key still held from the press that asked, even when
the question comes up a moment later after a read. Across the panel only
moving and typing repeat while a key is held; a key that opens, sends,
commits or switches acts once per press.

## Known issues

What is known to be wrong, missing or unchecked is listed in
[git-known-issues.md](git-known-issues.md).
