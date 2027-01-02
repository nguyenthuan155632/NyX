# Alternatives and original ideas

## The surface: what else was considered

| | Good | Why not |
| --- | --- | --- |
| **The seam** (chosen) | Is where the two meet; costs 14 points; the plan is seen without opening anything | Needs two panes beside each other; the opening changes their width |
| A third pane with the talk | Simple, all exists | Takes a third of the room all the time, and is a chat |
| A panel at the right, as Git | Known; fits long content | Says nothing about who stands where. Two panels fight for one side |
| A tab "Council" | Much room | Out of sight of the terminals; has to be looked for |
| Talk inside the terminals, as lines in the scrollback | Very much a terminal | NyX would write into the screen of another program |
| An overlay, as the finder | Quick | Gone when it is closed; nothing for a glance |

The focused form takes from the tab what is good in it, and the phone shows that the figure works without panes.

## Twelve ideas

Judged by: does it help to decide better or read less (use), can it be built with what the clients give (build), does it cost at rest (cost), does it need NyX (own).

| | Idea | Use | Build | Cost | Own | |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | Tripwires | high | easy | none | yes | **in** |
| 2 | Turning points | high | easy | none | partly | **in** |
| 3 | The walk | high | medium | none | yes | **in** |
| 4 | Clean witness | high | medium | a session | partly | **in** |
| 5 | Why lines and precedents | high | medium | none | yes | **in** |
| 6 | Futures | medium | hard | disk | yes | **in**, as a way out of a deadlock |
| 7 | Something new, or stop | high | easy | none | no | **in**, as the rule for turns |
| 8 | The price of being wrong | medium | easy | none | no | **in**, a line in the decision card |
| 13 | Forking a talk, comparing, taking over | high | medium | sessions | yes | **in**, from the review. [Branches](discussion-branches.md) |
| 14 | Going back in time | medium | easy | none | yes | **in**, from the review. [Replay](replay.md) |
| 15 | A memory of the project that can be challenged | high | medium | none | yes | **in**, from the review. [Memory](council-memory.md) |
| 16 | What was typed in an agent's terminal counts as a whisper | high | easy | none | yes | **in**, new. Without it the label of independence would be wrong |
| 17 | The clean past: a branch from *before* the two ever spoke, with today's evidence | medium | easy | sessions | yes | **in**, new: branch from the past at the reveal |
| 9 | Heat: tint each pane by how far its agent moved | low | easy | redraws | yes | out: pretty, says nothing to do |
| 10 | A third agent as judge | medium | easy | a model | no | out: moves the question to one who knows less. The clean witness is what was good in it |
| 11 | Replay of the discussion as a film | low | medium | none | no | out: turning points are shorter |
| 12 | Agents bet tokens on their claims | low | easy | none | no | out: models are badly calibrated, and it invites theatre |

### 1. Tripwires

*Can a failing test reopen the decision that caused it?*

A decision may have a wire: "this rests on `replay_two_phones`". NyX hears of every command an agent runs by its hooks: `ToolStarting` has the command, `ToolDone` says if it failed, and `tool_use_id` joins the two. So when *anyone* runs that test, in the Council or a month later in a pane with an agent, and it fails,
the decision is **shaken**: the line in the plan cracks, and the person is offered to reopen it with the output as evidence. NyX runs nothing and polls nothing.

![A decision is shaken](prototype/shots/28-tripwire.png)

It does not reopen by itself. A test can fail for a hundred reasons. Only commands that an agent ran are seen; one that a person types in a shell is known by its text and exit status only where the shell marks it (OSC 133), which can be added later. A wire is asleep while the tree has a merge going on, and after the Council was closed it lives on for `keep_days`, in the list of its repository.

### 2. Turning points

*Can the interface show where a position changed because of evidence? Can people skip the conversation?*

Stances are signed with what caused them. So the history of minds is exact, and is the default view of what is over. See [discussion mechanics](discussion-mechanics.md#turning-points).

### 3. The walk

*Can disagreement be a way to move around?*

`n` goes to the next disputed point, and `w` takes **both terminals** there: the left one scrolls to where Claude Code worked out its claim, the right one to where Codex did. A bar at the edge shows the lines. `Esc` lets both go back to the end. It is a diff of two minds, in the places where they worked.

How: when a claim is published, NyX notes the line number of the scrollback in that pane (nyx-vt counts lines from the start) and the item of the transcript. After a restart the scrollback is gone; then the item is shown as text over the pane. Where neither is known, nothing scrolls, and the surface says so. Full-screen programs that keep their own history cannot be scrolled from outside: then the text is shown in the same way.

### 4. Clean witness

*Can one question be isolated within a shared discussion?*

Both have read each other for an hour. Their "independent" view is none any more. A new session of the same program gets the question, the evidence and the code, not the talk, not the names. It answers once, sealed, and ends. What it says counts for nothing but as information: it has no seat. It runs in a hidden tab, which can be looked at, in a worktree without changes.

### 5. Why lines and precedents

*Can a discussion become something to use again?*

Two ends of one thread. From a changed line, `g w` leads back to the decision and the turn that moved it ([workflow](implementation-workflow.md#from-a-changed-line-back-to-the-first-idea)). And the next Council that touches the same files is offered what was decided about them, from the [memory](council-memory.md): "In December you chose operations over states here. Keep it, or ask again?" Agents get it as a settled decision or not at all, as the person says.

### 6. Futures

*Can several futures be kept and compared?*

If a point cannot be settled by words, and is worth it, both ways are built, each in a worktree, **up to the first point where they can be told apart**: a test, a number, a screen. That point is agreed on before. Then it is a small Blind Comparison. The plan shows two threads that run on side by side through the rows that depend on it, and the one not taken stays as a branch, with a note of why.

It costs twice. So the card names what will be built and a limit of time, and there is one at a time.

### 7. Something new, or stop

*Can NyX see that talking no longer helps?*

It cannot judge the sense. It can count what is new, and two turns without any are the end. See [each turn has to bring something](discussion-mechanics.md#each-turn-has-to-bring-something).

### 8. The price of being wrong

Both agents say of each decision how hard it is to change later: *today*, *a day*, *a migration*. It decides how much talk a point is worth: for "today" each has one turn, and then the point goes on a list that the person settles with one key each, at a time of their own. Most disputes are about things that can be changed in ten minutes.

## What was changed in the brief

| In the brief | Here | Why |
| --- | --- | --- |
| NyX types and presses Return. Out since 2.1 | `codex queue`, a waiting hook | Found by trying ([validation](feasibility-validation.md)) |
| Commands `vote`, `publish`, `object`, `agree` | `stand`, `propose` | One act, a signature. A vote suggests that a majority decides |
| Thirteen states of a decision | Facts, from which the words are computed | Otherwise "approved with an objection after new evidence" needs a fourteenth |
| "Similarity is no proof" | Two maps, made apart | The difference between the maps finds false agreement, which is the most expensive kind |
| Simultaneous reveal | The same, and a label for who saw what | A second round is not independent, and should not look so |
| Anonymous or visible | The person sees names while planning, agents never by default | Deference is a problem of the agents more than of the person |
| The divider expands | It slides over the panes, and resizes them once | Two full-screen programs that redraw at each step would flicker |
| NyX runs experiments | Agents run them, NyX keeps the contract and the result | Else Council would be a way around permissions |
| Autonomous | The person still approves the plan once, and always lands | The brief asks that no agent approves its own privileged act |

---

[Back to the Council README](README.md)
