# Design review, second version

What was wrong, what was taken from the feedback and what was not, and a hard look from nine sides.

## What was wrong

| In the first design | Why it was wrong | Now |
| --- | --- | --- |
| "Codex cannot be woken without typing" | `codex queue` exists and does it. I had not looked at the list of its commands | [Waking](agent-integration.md#waking) |
| A token that exists only in NyX, and the process chain, tell who a Codex is | The token could not be shown by anyone, and the chain points to the wrong session | [Identity](participant-identity.md) |
| `wait --for 90` in both clients | Codex gives back control after 30 s | Agents end their turn |
| Agents commit in their worktrees | Codex cannot in its sandbox | [Commits](implementation-workflow.md#commits) |
| One waiting hook for each session | There was one more after each turn | NyX ends the one before |
| "Installed by `nyx setup` as the others" | Skills are linked by hand in NyX | All rules are in the brief |
| `inbox` marks as read | What was lost on the way was lost for good | [Pages and `ack`](delivery-guarantees.md#pages) |
| 500 operations are remembered | After 501 an old tap would count again | [For the life of the Council](delivery-guarantees.md#how-long) |
| An operation without an id gets the hash of its words | The second "yes" vanished | One id for one intent |
| `ok`, and a sync up to 200 ms later | Both cannot be promised | [One meaning](delivery-guarantees.md#what-ok-means) |
| The hash of a decision is that of its words | Commands, files and tasks could change under an approval | [Plan revisions](approval-revisions.md) |
| "Both signed", and approving made every row a double line | It hid an objection | Counts; approval is a tick |
| No general talk | It made having ideas a procedure | [Conversation](conversation.md) |
| Offered to people after step 9 of 14 | Without recovery and phone | [One release](implementation-plan.md#release) |

## Where I did not follow the feedback

| Asked for | Done instead | Why |
| --- | --- | --- |
| Waiting in `nyx council wait` as the first way | The last of the good ones | Seen in the lab: it holds 30 s in Codex. It would be a loop that costs tokens and keeps the person out of the terminal |
| Typing as a fourth way | Designed and off in version 2; out since 2.1 | The third is always there, and the second works with both |
| A level of confidence "strong evidence" | "Backed" and "backed twice", set by NyX | It is the one thing in this list that can be checked. An agent should not be able to claim it |
| Blind comparison opens with comparison *and* evidence | Yes, side by side. But without the talk, which is empty | |
| A memory that answers "an agent proposes background polling" | In a Council, by itself. Outside only when the agent asks | NyX does not read along in every session to match words. That would be surveillance, and work at rest |
| Merging branches | Taking over point by point, in one list | What was signed in another context is not signed here. A merge at one press would be false consensus |
| `PlanRevision` with vectors | Maps from id to hash, the texts stay in the log | Smaller, compared in a microsecond, and order cannot change the hash |
| Keep the 500 ids as a cache | Only of answers | |

## Nine sides

**1. Designer of Mac applications.** *The head now has up to nine things in one line.* True. Three words, a list that is only there with a branch, two words, two signs. Each was asked for: could it live elsewhere? *Past* and *Memory* have keys and could go into a menu. I leave them for the first trial with people, as what nobody sees nobody uses. What needs the person was taken out of the head into one line under it, never more than two.

**2. Engineer of a terminal.** *Two full-screen programs next to something that changes its width.* Still the weakest spot, and not tried (O6). The way out is ready: lie over, never resize. *`codex queue` is a process for each bell.* About one a minute at most; fine.

**3. Architect for Rust.** *Is there too much?* Branches, Replay, views, approvals are all readings of one log. The only new store is the memory, as it outlives the log. `Past` as a type without acts is better than a flag. Left out: a trait for clients. There are two, in two files; a third will show what they have in common.

**4. Engineer who keeps the clients working.** *`_meta.threadId` is not documented.* It is what Codex sends, and NyX already relies on `_meta` for the status line. If it goes away, a seat falls to "by its own word", which still works. The lab tells within minutes. *`asyncRewake` for 24 hours* is further than anyone tested.

**5. Engineer for Android.** *Ten screens.* Only approval and overview are drawn for V2. The others use components that exist; they need a look before they are built. This is said in the matrix.

**6. Engineer for performance.** *A sync for each event, with `F_FULLFSYNC`.* 5 to 30 ms, a few times a minute, on a thread. In open talk maybe ten a minute. No problem, and no reason for two kinds of `ok`. *States for Replay on the disk:* every thousandth, each under 2 MB; they go with the Council.

**7. Reviewer for security.** *NyX commits for an agent: that runs hooks of the repository outside its sandbox.* The best catch of this round; without the guard Council would have been a way out of the sandbox. *The tool is allowed without asking.* It can only speak. *A bell is `developer` text.* So it has no words of anyone. *The agent reads the other's text all the same:* yes, that risk stays, and it is why rights do not change.

**8. Someone who uses it every day.** *Do I have to sign off everything?* No: one approval for the plan, one for landing, and for a contract that changes with *Checkpoints*. Agents settle the rest. *Four turns each and then a limit?* In a point, yes. *I want to type into the terminal as always.* You can, and it is counted right.

**9. Someone who only wants two agents to think along, now and then.** `⇧⌘U`, a sentence, a tick, `⌘↩`. Then there is talk, and a field. No plan, no evidence, no approval is ever asked for, and closing it asks nothing. **This path was walked first and kept free of everything else.** The tick about sharing is the one thing that stands in the way, and it should.

## Made simpler in this round

| Was | Is |
| --- | --- |
| Futures, blind comparison, witness and branches as four things | One way to separate, one way to seal |
| Three places with retention | One table |
| Two kinds of durability | One |
| Two ways to tell who is who, each failing for Codex | What the client says |
| A skill that had to be there | The brief |
| Turning points beside a new view of confidence | One history of positions |

## What is left that I do not like

- Everything that was tried was tried on Linux, with a model that is played. The first day on a Mac may change [waking](agent-integration.md#waking) or [identity](participant-identity.md).
- Whether two agents give *better* results than one is not known, and no document here can show it. [Open question 9](open-questions.md#to-be-found-out) is the one I would ask first after M1.
- The matrix has only one row "partially specified". A design of this size has more gaps than its author sees.

## Version 2.1

A second review found eight faults in version 2. All were real. What was wrong, and where the one definition is now:

| | In version 2 | Now | Defined in |
| --- | --- | --- | --- |
| 1 | The table said that a new objective ends the whole approval, but no hash of a decision or task had it, and the prototype went on | It is in each part, with a number | [When the objective changes](approval-revisions.md#when-the-objective-changes) |
| 2 | Only direct dependents were marked, and the prototype compared one level. A task three steps up was built on sand | One walk, to any depth, through decisions and tasks | [What rests on what](approval-revisions.md#what-rests-on-what) |
| 3 | A yes and an abstention were "settled for work of Claude's own", and the prototype called them *agreed* | Never agreement, without exception | [The words](approval-revisions.md#three-questions-kept-apart) |
| 4 | Who was known by its own word could read its inbox, and so whispers | Only what both were shown, by one check | [What it may read](participant-identity.md#what-it-may-read) |
| 5 | The base commit was in the hash, and two paragraphs later it did not matter | No commit in a hash; eight cases; landing names the tip | [When Git moves](approval-revisions.md#when-git-moves) |
| 6 | "Only files of the task": a whole file, as it is at the moment of the commit, over the index of the folder | Approved contents, an index of its own | [A commit for a seat](implementation-workflow.md#a-commit-for-a-seat) |
| 7 | Everything unanswered came back in every page. 12 of them, and nothing new ever came | It stands beside the page | [Pages](delivery-guarantees.md#pages) |
| 8 | Checked at `eb69277` | At `6f00d2c` | [Repository analysis](repository-analysis.md#7-what-changed-since-the-first-design) |

**What it costs.** A change low in the plan now stops more, and a new objective asks the person to confirm each of their own decisions. That is meant. The way out is fewer dependencies, not weaker ones. And without the tool server Codex can no longer think alone in a Council, only talk; so its setup matters more than before.

---

[Back to the Council README](README.md)
