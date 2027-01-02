# Replay

How did we get here? **Source of truth for looking at the past.**

![Replay](prototype/shots/live-replay.png)

`g h`, or *Past* in the head. A bar appears below the surface; above it stands the Council **as it was then**: the same three views, the same figure, nothing new to learn.

## Moving

| | |
| --- | --- |
| `←` `→` | To the next moment **that mattered**: reveal, a changed mind, evidence, a decision, an approval, reopened, a branch, someone gone |
| `⇧←` `⇧→` | One event |
| Drag the bar | Any moment. The marks under it are those moments, in the colour of who changed its mind |
| `m` | Marks this moment; `=` then compares it with another: only what differs, as with [branches](discussion-branches.md#comparing) |
| `B` | Branch from here |
| `Esc` | Back to now |

On a point, `h` shows only its moments. In the bar stands the time, what happened, and "since the last one: 1 new wording, 2 turns".

What is shown: objective, published proposals, the position of each, decisions in their wording of then, evidence, open questions, tasks.

## It only looks

Replay is `fold(events up to n)` and a drawing. It has no way to do anything else:

- `Council::at(seq)` returns a `Past`, a type without `decide` and without `wants`. What cannot be called cannot happen.
- No command runs, no message goes out, no Git is asked. The state of files then is told from the log ("t2 had 3 files changed"), not made again.
- The field is gone, and all buttons but *branch* and *back*.
- The live Council goes on meanwhile. The head says "2 new since you look back", and the chip still turns orange.

## What may be seen

| | Shown at that moment | And now |
| --- | --- | --- |
| A proposal that was still sealed | "Sealed. Opened 8 min later" | `k` shows it, as "known now" |
| Your private notes | To you, as ever | |
| Names in a blind round | X and Y | `k` after the judgement |
| Something that was deleted since | "Deleted on 1 October", with its title if that was kept | |
| Evidence that ran out | The short form | |

An agent cannot replay. `read d3@1` gives an old wording of something published; what was sealed from it then and is open now it may read, as now.

On the phone Replay is the list of moments, without the bar.

## Fast, without keeping it all

- `state.json` is written every 200 events, and every fifth of them is kept as `state-1000.json` and so on. A moment is the nearest one before it, and at most 200 events from there on.
- Dragging asks for a new state at most once for each frame, and for the last place only. The states of the last 8 places are kept while Replay is open, and dropped with it.
- Aims: 30 ms for any moment in 10,000 events; 8 MB at most while it is open. Not measured.

## A branch from the past

The branch begins at that `seq`. It has everything that was known then, and its sessions are new, with a brief. The text of the button is "Branch from here, with new sessions", because [no agent can be put back](discussion-branches.md#who-talks-in-it).

With a decision from [the memory](council-memory.md) whose Council is still there, *Challenge it* offers the moment before it was approved as a start. That is how one goes back six months, with what is known today.

## When the log is not whole

Replay reads up to the first damaged line and says so. Later moments are greyed.

---

[Back to the Council README](README.md)
