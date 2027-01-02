# Discussion branches

"What if we drop the Mac entirely?" without losing where we were. **Source of truth for branches, comparing and taking over.**

![A branch](prototype/shots/live-branch.png)

A branch of a discussion is **not** a Git branch. It has no files. In the surface it is called *branch* beside the talk, and *folder* or *Git branch* is said for the other.

## What it is

```rust
pub struct Branch {
    pub id: BranchId,             // f1
    pub name: String,             // a question, mostly
    pub parent: BranchId,         // main, or another
    pub at: Seq,                  // the last event it shares
    pub from: Option<Ref>,        // turn, claim, decision, or only a moment
    pub who: Who,                 // NewSessions, SameSessions, OneSeat(SeatId)
    pub state: BranchState,       // Open, Resting, Archived(why), Merged
}
```

- Each event names its branch. The state of a branch is the fold over the events of its parent **up to `at`**, and then its own. Nothing is copied: a branch costs one event, and afterwards what is said in it.
- The parent goes on. What happens there after `at` is not in the branch, and nothing in the branch is in the parent.
- An act names its branch. An agent that sits in both cannot hit the wrong one: `say` with a decision of `f1` and `"branch":"main"` is `wrong_branch`.

## Who talks in it

An agent cannot forget. This is the real question of a branch, and the person answers it with one choice:

| | Costs | They know | Good for |
| --- | --- | --- | --- |
| **New sessions** (default when the main talk goes on) | Two sessions | A brief made from the state at `at`: objective, decisions, open points, evidence, and the new question. Not the talk word for word | Another assumption, tried seriously |
| **The same sessions** | Nothing | Everything, also what came after `at` | A quick "what if". The main talk **rests** meanwhile, so that they do not mix up two threads |
| **One of them, and a new one** | One session | Labelled, each | To keep one advocate |

Going back to an earlier moment **always** means new sessions with a brief. The surface says it: "This starts from 10:14. New sessions get what was known then. Claude Code and Codex cannot be put back to how they were."

What a brief leaves out is told in the branch: private notes, and "14 turns, in short".

## Beginning one

`B` on a turn, a point, a proposal, or in [the past](replay.md). One line: the name. Under it, who talks. `↩`.

- The name is the first word of the person in it, so nothing has to be said twice.
- In the talk the turn it came from gets a small line that leaves the threads, and the name.
- In the head a list says where one is. With one branch only there is no list. **There is no picture of a tree.** With four open branches at most, and three levels, a list with "from *What is sent*" under each name is read faster than a graph.

An agent may suggest a branch. It does not begin one.

## Comparing

![Compare](prototype/shots/live-compare.png)

`=` shows two branches side by side: **only what differs**. That is a comparison of ids and hashes, and needs no judgement:

| Row | |
| --- | --- |
| In both with the same hash | Counted: "7 points are the same" |
| The same decision, another wording | Side by side, with the difference |
| Only in one | In its column |
| Evidence | With the point it belongs to |

If more is wanted, "ask both what speaks for each" is a sealed question to the agents of both.

## Taking something over

Nothing flows back by itself. `t` on a point of the other side takes it over:

1. It becomes a **new proposal** in the target, with its wording and its origin (`f1/d2@3`).
2. What was signed in the branch does **not** count here. The seats of the target sign, or object, or change it: they sit in another context.
3. What it rests on in the branch, [at any depth](approval-revisions.md#what-rests-on-what), is offered with it. Without that it gets "rests on something that is only in *No Mac*".
4. Evidence is named, not copied.

**Merging** a branch is this, for all that differs, in one list, each with *take*, *leave*, *both*. **Combining** makes one point from two: its wording is drafted by an agent, has both as parents, and is signed anew.

| A contradiction | |
| --- | --- |
| The target has the same decision with another wording | They stand as a disputed point, each with its branch as its advocate |
| It was already *approved* in the target | It is a request to reopen. The approval holds until the person says otherwise |
| Two branches bring the same point | The second says "already taken over from *No Mac*" |

Afterwards the branch stays open, or is **set aside**: its sessions end after a question, it leaves the list, and is kept as long as the Council. Nothing is deleted.

## One mechanism for four things

The first design had four ways to think apart. They are now one way to *separate* and one way to *seal*:

| | Separate (branch) | Seal (envelope) | New |
| --- | --- | --- | --- |
| **Branch** of a discussion | yes | no | |
| **Futures**: build both as far as they can be told apart | yes, with a worktree for each | no | A branch that got tasks |
| **Blind comparison** | two, one seat in each, nothing shared after `at` | the names, until the judgement | |
| **Clean witness** | one, with one new session, for one answer | yes | It has no seat |
| **Sealed question** | no | yes | |

So a discussion branch becomes a *future* by `Build it`, without beginning again.

## Limits

Four open branches, three levels, two of them with agents at work at the same time. Beyond that the person is asked which one should rest. Budgets of the Council count over all branches.

## When something goes wrong

| | |
| --- | --- |
| The parent was deleted from some point on (damaged log) | Branches from before that point are whole. Others open read only |
| The objective changes | The branch keeps the one it began with, and says so. What is taken over is signed for the new one |
| The agent of a branch ends | As in the main talk. Branches do not share bindings |
| An event of the parent that the branch rests on was removed by the person | It is removed there as well. It is one event |
| The Council is closed | Open branches are listed first: take over, set aside |

---

[Back to the Council README](README.md)
