# Reviews by your agents

A coding agent that reviews your code can show you what it found where you read
code anyway: in the [Git panel](git.md), over the lines it is about. Ask it in a
terminal of the repository:

> Review this branch and show me what needs improvement.

The agent reads the branch and publishes each finding with `nyx review` as soon
as it has it. You see it at once, go from one to the next with the keys, open
the lines in the editor, say what is to become of it, and ask an agent to repair
the ones you picked. Nothing an agent publishes moves your selection, your
scrolling or the keys, and nothing is repaired before you ask.

An agent has to know the command. The skill
[nyx-review](../skills/nyx-review/SKILL.md) teaches it;
[skills](../skills/README.md) says how to give it to one. Without it, tell the
agent to run `nyx review help` first. What the command takes and answers is in
[The command for agents](review-agents.md).

<p align="center">
  <img src="screenshots/review.png" width="410" alt="The Review section: one review with five rows. The first is a finding of two reviewers, others are resolved, dismissed or assigned">
  <img src="screenshots/review-finding.png" width="410" alt="A finding of two reviewers: who found it, how bad each says it is, its evidence, and under that the diff with the lines marked">
</p>

These reviews are yours alone, on this Mac. A review of a pull request that goes
to GitHub is [something else](git.md#reviewing), and the two share nothing.

## Where it is

Review is the fifth section of the Git panel: `g` then `r`, or the last icon of
the rail. As long as the repository has a review, the title bar has a chip,
"Review 4", with the number of findings that are left: those that still need
you, so all but the dismissed and the resolved ones. One that is acknowledged or
assigned counts, and so does a resolved one whose check failed. In a narrow
window it is "R 4", and while findings are left it stays longer than the chips
that are only [shortcuts](shortcuts.md). A click on the chip goes to the
section. When the panel shows another section and the first finding of a review
comes in, a line says so; it takes no key, and does not come over another line
that you are reading.

Each review is a card, the newest first: its title, whether its agent is still
at it (open) or done (finished), what is compared ("feat against main"), how
many findings there are and how many of them are left, and who reviews. On the
right it says which terminal it was started in, by the name of its tab, and a
click on that goes there; once that is closed it says so. A newer review goes
above the others without moving what you see: scroll up for it. Under that are
the findings in the order they came. A row has

- an icon and a word for how bad it is: Critical, High, Medium or Low;
- the title, and the file and lines it is about ("+1" when there is another
  place);
- who found it, and how sure they are: reproduced, likely or possible. That is
  apart from how bad it is: a critical finding can be a guess;
- what there is to know of it, if anything: that its lines are
  [stale](#when-the-code-changes), what [became of it](#what-becomes-of-a-finding).

↩ shows a finding: its words, and under them the diff of the review, scrolled to
its lines, which are marked. A finding can have several places; `]` and `[` go
through them, also those in a file that was not changed. `n` and `p` go to the
next and the previous finding without a way back to the list.

The lines also have an outline with a pointer, the name of the reviewer and the
title, as an agent makes one with [Pilot](pilot.md#how-the-agent-points-back). It
shows where the finding is that you have before you, and nothing else:

- it goes to another place only when you do, with `n`, `p`, `]`, `[` or `o`. What
  agents publish meanwhile does not move it;
- it is hidden while its lines are scrolled out of view or something lies over
  them, and there is none when the lines are not [as they were](#when-the-code-changes);
- once you opened the place in the editor, it is there instead, and moves with the
  lines as you type above them. It is gone when you change the lines themselves;
- it takes no click and no key, Pilot need not be open, and what you have typed and
  pinned there stays.

A place in a file that was not changed has no diff, so it has the outline in the
editor only.

`o` opens the place in NyX's [editor](editor.md#lines-of-a-review), with its lines
marked there too. When the file is open in a tab already, that one is used. ⌘[
brings you back to where you were: the tab, the finding and how far it was
scrolled. In the editor the cursor goes back to its line and column too, unless another
file is open there by now; text that was selected there is not selected again. When the pane you came from is closed and
you are in another repository, NyX says where the finding is instead of showing it.

## Keys

In the list and over a finding:

| Keys | Action |
|---|---|
| `n` / `p` | Next / previous finding |
| `s` | A menu of everything that can be said of it |
| `a` | Acknowledged (again: open) |
| `t` | Assigned: asks to whom |
| `v` | Resolved (again: open) |
| `x` | Dismissed (again: open) |
| `y` | Verified (again: not checked) |
| ⇧F | [Ask an agent to fix it](#asking-an-agent), with a draft of Pilot |
| `c` | Copy a [request to repair it](#a-request-to-repair) |
| ⇧X | Remove the whole review (asks first, ⌘⌫) |
| `r` | Read the diff again |

In the list:

| Keys | Action |
|---|---|
| `j` / `k`, `g g` / ⇧G | Move, go to the first / last row |
| ↩ | Show the finding |
| Space | Select the row, or not; the keys above are then about all selected |
| `/` | [Filter](#the-filter) |
| Esc | Deselect all; again: back to the terminal |

Over a finding:

| Keys | Action |
|---|---|
| `j` / `k` | Scroll the diff, or the words when there is none |
| ← / → (or `h` / `l`) | What the previous / next reviewer says of it |
| `b` | Not the same issue as the other reviewer's, or maybe it is |
| `]` / `[` | Next / previous place |
| `o` or ↩ | Open the place in the editor |
| ⌘[ | From the editor, back to the finding |
| `d` | Unified / split |
| `e` | All of its words, or the diff again |
| `u` | Use the lines offered for those that moved |
| Esc | Back to the list |

`?` lists them in the panel.

## What becomes of a finding

A finding is **open** until somebody says otherwise. You can make it

- **acknowledged**: it is an issue, and nobody is at it yet;
- **assigned**: somebody works on it. The name is free text, a person or an
  agent, and is only written down; nobody is told;
- **resolved**: it is repaired;
- **dismissed**: nothing is to be done about it. Dismissed findings stay in the
  list, dim, so that you can change your mind. (To have a whole review gone, remove
  it: ⇧X.)

Whether anybody **checked** is a fact of its own: a finding is unverified,
verified, or its check failed. An agent that repaired something says resolved;
who looks at it again, you or an agent, says whether that is true. A resolved finding
whose check failed is not dimmed in the list, since it still happens. The page of a
finding has both, with who said it and their note.

An agent says the same through the command, but not all of it:

| | You | The agent that started the review | A contributor |
|---|---|---|---|
| open, assigned, resolved | any finding | any finding of the review | its own findings |
| acknowledged, dismissed | any finding | no | no |
| verified, check failed | any finding | any finding of the review | its own findings |
| not the same issue | any finding | no | no |

Whether a finding is an issue at all is for you to say. What you dismissed or
resolved an agent cannot change, nor can it open again what you acknowledged or
assigned: it may go on with that and say that it is resolved, but when it opens it
after that, it is what you said again. When an agent changes the text of a finding,
its status stays and its check goes, since what was checked was another text.

## Several reviewers

The agent that starts a review can let others in, each under a name of its own,
for instance one that looks only for errors and one for speed. Every finding
says whose it is, and `agent:` in the filter shows those of one.

Two reviewers often find the same issue. NyX shows findings together, as one row
with "2 reviewers", when

- they are of different reviewers of one review and of the same category,
- their places are in the same file and on the same side of the diff, and the
  lines overlap or touch, and
- their titles and impacts have at least three words in common, and at least a
  third of the words of the shorter one (small words such as "the" and "with" do
  not count).

That is a rule and no more: it can be wrong. So nothing is merged. The row shows
the finding of whoever takes it for the worst; its page has all reviewers at the
top, each with how bad they say it is and how sure they are, and what each of the
others says below the first one's words. ← and → go from one to the next. When
they are not the same issue after all, `b` takes the one shown out for as long as
the review is there, and `b` on it again lets it back in.

In the list, a key is about all findings of a row. Over a finding, a status is
too, but `c` and ⇧F are about the one shown only.

## The filter

`/` filters by words of the title, the path, the category or the reviewer, and by

| | |
|---|---|
| `agent:perf` | who found it |
| `file:src/pages` | a part of the path of any of its places |
| `cat:perf` | correctness, performance, reliability, maintainability, improvement |
| `sev:high` | critical, high, medium, low |
| `conf:likely` | reproduced, likely, possible |
| `is:open` | open, acknowledged, assigned, resolved, dismissed |
| `is:unverified` | unverified, verified, failed |
| `is:stale` | here, stale, unavailable |

The start of a word is enough, as in `is:res`. All that is said has to hold, but
of one key said twice only one: `sev:high sev:critical` shows both.
A row of several reviewers shows when any of them is asked for. Rows that the
filter hides stay selected, and are not meant by any key until they show. When a
key makes a finding leave the list, as `x` does under `is:open`, the next one is
selected.

## When the code changes

A finding is tied to the text of its lines, not only to their numbers. As long as
the review's comparison still has that text at that place, the lines are marked.
When it has not, because you repaired it, or committed something above it, the
finding is **stale**: nothing is marked in its place, since it would be the wrong
lines, and the page shows the lines as they were when they were found. The same goes
for a line that is there twice when the lines beside it have changed: which of the
two is at its number now, nothing tells.

A review of a branch stays one of that branch. When you check out another one, its
diff is still the one of the reviewed branch, and so are the lines marked in it. The
files on disk are not, so a place in a file says that the branch is not checked out.
The same goes for a pull request, unless its last commit is checked out by another name.
When no branch was checked out as the review began (a detached HEAD), there is none to
follow: the review stays one of the commit that was checked out, also when you commit more
there or check out a branch.
A review against a branch or a tag follows that when it goes on; one against a
commit, such as `HEAD~1`, keeps that commit.

When the same text is at exactly one other place of the file, the page offers
that ("The same text is only at lines 47–51 now."), and `u` takes it. NyX does
not follow lines by itself. A place that never was there, such as a line beyond
the end of the file, or that is not UTF-8 text, is **unavailable**, with the reason.

The editor looks at the text it has, with what you have not saved yet. When the
lines say something else there, they are not marked and the page says so; the
text itself is never touched.

## A request to repair

`c` copies a text that asks for repairs, to paste at an agent's prompt or into an
issue: of the finding shown, or in the list of all selected rows, or of the row
the selection is on. For each finding it has the title, how bad and how sure, the
category and the reviewer, each place with its lines as they were reviewed (and
whether they are stale), the impact, the evidence, the steps, what was expected
and what happened, the suggestion, and when it is done: what has to be true, and
the commands to mark it resolved and to say how that was checked.

It has at most 32 KB. Long parts are cut, and what is cut or left out is said,
with the command that has all of it; of long lines, NyX itself keeps only the first
2 KB. What the reviewers wrote is quoted, or said to be theirs. An agent can also
ask for it itself, with `nyx review request r_1`.

### Asking an agent

⇧F, or **Fix…** beside the status of a finding and under the list when rows are
selected, or **Ask an agent to fix it** in the menu of `s`, gives the same text to
[Pilot](pilot.md#a-request-to-repair-findings). It is a part of the draft there,
called Fix, beside what you typed and pinned:

1. Read it, change it or write a line of your own. Nothing has been sent.
2. ↩ shows all that goes, and to which agent. ↩ again puts it in that agent's prompt.
3. Press ↩ there. Only then does the agent begin.

It says nothing of the finding: that stays open until the agent, or you, say what
became of it.

## What a run of browser tests found

A finding can come from a page instead of the code. When an agent tests your app with
[Browser Swarm](browser-swarm.md#from-a-failure-to-a-repair), each assertion that failed can
be a finding here, by `browser-swarm`, with the steps, what was expected and what the page
said. It has no place in the code until somebody who read it names one, and a cause that
is named with it is said to be a guess.

It stays readable when the page is long gone. Whether it is repaired is told by a later
attempt of the same test on a new build, and the note of the check says which one. When it
fails again after that, on a build that was not known to fail, it is open again. If you said
that it is resolved, it stays so, and the check says that it failed. `y` still says that you
checked it yourself; the report then calls it unproven, as no attempt shows it. What ran
before you looked does not take that back, only what ran after.

A check by an attempt stands only as long as all the attempts say the same. When the results
of another engine come in later and it had failed there too, it is not checked any more until
it holds there on the new build as well.

## What is kept

Reviews are kept in memory, the last 20, until NyX quits. Nothing of them is on
disk, and nothing goes to GitHub or to anybody else; for a review of a pull
request (`--pr`), GitHub is only asked which commits it compares, and what is known
of them shows meanwhile. ⇧X, or the command `nyx review dismiss`, removes a review
at once.

What is kept is what the agents sent, the text of the lines a finding is about (at
most 2 KB for each place), and what was said of it since. NyX adds nothing of
your terminals, your web pages or files outside of the repository, but it does
not look for secrets in what an agent sends either.

To keep a review, `nyx review export r_1 review.json` writes it to a file with all
findings, reviewers, statuses and checks, and `nyx review import review.json`
shows it again as a new review. The file has code of yours in it, and no path of
your Mac and no token. An imported review shows its lines only where the
repository still has them, and only when the text in the file is that of the lines.

---

[Back to the README](../README.md)
