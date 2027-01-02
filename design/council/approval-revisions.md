# Approvals and plan revisions

What exactly the person approves, and when that ends. **Source of truth for plan revisions, approvals and the words of consensus.**

![Approve what changed](prototype/shots/live-approval-stale.png)

## Three questions, kept apart

| Question | Answered by | Can it change the others? |
| --- | --- | --- |
| Do the agents agree? | Stances, each to one wording | No |
| What did the person decide? | A ruling on one wording | No. An objection stays an objection |
| What may be carried out? | An approval of one plan revision | No |

| In the surface | Stances | Ruling |
| --- | --- | --- |
| agreed by both | each seat that has to answer stands `agree` | – |
| agreed, with a concern | the same, one keeps a concern | – |
| decided by you | not all agree, nobody objects. Who abstained is named | yes |
| decided by you, over an objection | at least one objects | yes |
| to be confirmed | signed, but [something below it changed](#what-rests-on-what) | – |
| for later | any | put off |
| still open | otherwise, **also if one agrees and one abstains** | – |

**An abstention is never agreement**, in no count, no rule and no policy. It says "I have no view, and it does not hold me up". So nobody waits for that seat any more, but the point is settled only by a stance `agree` of it, or by a ruling of the person.

The head of an approval counts these, in this order. "Both signed" is not said anywhere, as it hid the fourth row. In the figure an overruled thread runs on beside the line, **also after the approval**: approval is a tick beside the row and never a shape.

## The revision

```rust
pub struct PlanRevision {
    pub objective: Hash,                         // its number and its text
    pub decisions: BTreeMap<DecisionId, Hash>,   // wording, when it counts as met, and all it rests on
    pub contracts: BTreeMap<DecisionId, Hash>,   // wording, files, shape, check, and all it rests on
    pub tasks: BTreeMap<TaskId, Hash>,           // what, owner, area, done when; all it carries out and needs; `touched`
    pub checks: Hash,                            // every command, word for word, in order, with folder and limits
    pub scope: Hash,                             // repository, policy, budgets, who sits where, what was allowed
    pub target: Hash,                            // the full name of the branch to land on, and `line`
}
pub struct Approval {
    pub plan: Hash, pub parts: BTreeMap<PartId, Hash>,
    pub ground: Ground,                          // where Git stood. Kept beside the hash, not in it
    pub by: Person, pub op: OpId, pub at: Seq,
}
pub struct Ground { pub base: Commit, pub target: RefName, pub tip: Commit }
```

- **Canonical form.** Each part is written as JSON with sorted keys, Unicode in form NFC, no spaces, lists in their own order where it matters and sorted where not. Its SHA-256 is its hash. The plan is the hash of the list of parts. A version number of this form is in it.
- **Each part has the hashes of all it rests on, down to the ground**, and of the objective. So a change below is seen above, at any depth. How: [what rests on what](#what-rests-on-what).
- **No commit id is in a hash.** `touched` and `line` are two numbers that count up when [Git moves in a way that matters](#when-git-moves). Else every commit of a colleague would end an approval.
- **Name for people**: `plan 3 · 7be2`. The number is counted up, four characters are shown, all are compared.
- It is never stored as changed. A new one is made.

| Part of the hash | Not part of it: changing it keeps the approval |
| --- | --- |
| Objective, wording, files, commands, owner, area, limits, members, the branch to land on | The commits that Git stands at, title, order, "why", turns, evidence, confidence, who signed when |

The title is left out with care: it must not say something the wording does not. Before an approval both agents have signed the wording *with* its title in view, and a changed title is shown once as "renamed".

## Approving

1. The surface shows a revision. The button carries its hash.
2. The act goes out with this hash and an `op`.
3. The coordinator compares it with the one **now** in force. The same: an `Approval` with the hash of every part. Another: `stale`, with the parts that differ. Nothing is approved.

The Mac and the phone do the same. What was approved first counts; the second gets "already approved, 10:42, on the phone".

**In part.** The person may approve a plan with open points, or leave tasks out. The approval then lists the parts it has. Tasks that rest on others are not in it, and the surface names them before.

## When it ends

A part is approved as long as two things are true: its hash is the one that was approved, and nothing it rests on is open. Nothing has to be "invalidated"; it is worked out each time it is asked.

| | In the surface | Comes back by |
| --- | --- | --- |
| The hash differs | **changed** | A new approval of the person |
| The hash is the same, but something below is open, reopened, shaken or to be confirmed | **waits** | Settling that. If its words stayed as they were, the old approval holds again, as its content is the same |

| Changed | No longer approved | Goes on |
| --- | --- | --- |
| **The objective** | **Everything**: each decision, contract and task, and the checks | Nothing. Agents finish their turn |
| A wording | The decision, all that rests on it at any depth, and the tasks that carry out or need any of these | All else |
| A contract | The same. So both tasks that use it | All else |
| A command | The checks | Building. Nothing is joined until the checks are approved again |
| An owner, an area | That task, and those that need it | All else |
| The policy, a budget, a member | The scope: no new task starts, nothing is joined | Tasks that run |
| The branch to land on, the base | [See below](#when-git-moves) | |

### When the objective changes

1. It gets a new number. Going back to the old text is a new number too: it does not bring an old approval back.
2. Every settled point is *to be confirmed*. Who signed, and what the person decided, **stays in the record as it was**.
3. Agents are asked once for each point whether it still holds: `stand` again, reword, or object.
4. What the **person** decided only the person confirms, with one key. No agent and no rule does it.
5. Sealed proposals for the old objective are not revealed as if they were for the new. Their authors confirm or renew them.
6. When all is settled the whole plan is approved again. Branches keep the objective they began with, and say so.

### What rests on what

`rests_on` of decisions and `needs` and `carries_out` of tasks make one graph without circles. Everything above uses the same walk over it:

```mermaid
flowchart BT
    D1[d1 Ids never change] --> D2[d2 What is sent]
    D2 --> D3[d3 Who wins]
    D3 --> T3[t3 carries out d3]
    T3 --> T4[t4 needs t3]
    D9[d9 apart] --> T9[t9]
    X((d1 changes)) -.-> D1
    D1 -.->|stale| D2 -.->|stale| D3 -.->|held| T3 -.->|held| T4
```

| `d1` … | What rests on it, at any depth | Tasks of these |
| --- | --- | --- |
| is open, reopened, shaken, put off | *waits*. Its signatures stand | Held |
| has a new wording | *to be confirmed*, each by who signed it or by the person who decided it. Settled from below to above | Held, until settled **and** approved again |
| is settled again with the same words | As before | Go on |
| was the ground of a task that is **done** | | "Done, for the old plan": it is not joined before it was approved and checked again |

`d9` and `t9` have no way to `d1`, so they go on. It is recomputed at each event, for at most 200 points, in well under a millisecond.

### When Git moves

| What happens | Approvals | Then |
| --- | --- | --- |
| The target moves ahead, **no file of the plan** is touched | All hold | Building goes on. Joined on the new tip, all checks run again |
| It moves ahead **in files of the plan** | The tasks in these files (`touched`), and those that need them, have to be approved again, with the diff in view | All else goes on |
| It was **rewritten**: the base is not in it any more | **Nothing holds** (`line`) | All is held. The person chooses: put the work on the new tip, or keep the old base |
| The person names **another branch to land on**, which has the base in it | Only the target: nothing is joined or landed | Building goes on. Files in between are looked at as in the first two rows |
| … which has **not** the base in it | Nothing holds | As rewritten |
| The branch was renamed or deleted | The target | The person names one. NyX does not guess |
| The person checks out something else in their own folder | All hold | The target is a full name, `refs/heads/main`, and never "what is checked out" |
| The worktrees are put on a newer base on purpose | As if the target had moved there | |

*Files of the plan* are the areas of tasks, the files of contracts, and lines that decisions or evidence name. They are compared with `git diff --name-only <old tip> <new tip>`, renames counted as both names. NyX looks when its own watcher of refs says that the target moved, when it comes to the front, and **always** right before joining and landing. It asks no server.

**Landing has its own approval**, which names four things: the joined commit, the target, the tip it was joined on, and how (merge, rebase, leave). NyX moves the branch only if it is still at that tip (`git update-ref <target> <new> <old tip>`, or a fast forward of the folder that has it checked out). If anyone was faster, nothing is landed, and it is joined and checked again.

![Main moved in files of the plan](prototype/shots/live-moved.png)

![A changed contract holds only what needs it](prototype/shots/live-contract.png)

The next approval shows **only what changed**, with the old text struck through, and keeps the rest.

Policies *Adaptive* and *Autonomous* allow the agents to settle a contract inside the approved area without asking first. Then the approval is renewed by rule, with the event `renewed` that names the rule, and the person is told. It is never called an approval of the person.

## Before anything outside is touched

Each of these compares the hashes again at the moment it happens, not when it was planned:

| Act | Needs a valid approval of |
| --- | --- |
| Make a worktree | Scope, and the line of the target |
| Start a task | The task and what it carries out |
| Commit for a seat, if it was turned on | The task, **and these very contents**: [commits](implementation-workflow.md#commits) |
| Ask an agent to run a check | The checks |
| Join | All joined tasks, the checks, the scope, the target |
| Land | All of that still, and the four things above, by a **separate** act of the person |

A task that runs while its part goes stale is **held**: the agent hears it at the next boundary, keeps its changes, and starts nothing new of it. What it did is not undone. After the new approval it goes on, and its checks are due again.

## Two at once

| | |
| --- | --- |
| The person approves while an agent rewords | One of them is first in the log. Reworded first: the approval is `stale`. Approved first: the decision is approved, then changed, and needs it again |
| Two phones | The second is told who was first |
| A tap without a connection | Kept on the phone with its hash and `op`, shown as *not sent*. **Not sent by itself** when the link is back: the phone shows what is in force first, and the person holds the button again. If the plan is another one, it says what changed |

![On the phone](prototype/shots/live-phone.png)

---

[Back to the Council README](README.md)
