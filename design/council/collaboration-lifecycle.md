# Collaboration lifecycle

Members, modes, phases, decisions and autonomy: who may do what, and when.

## Words

| Word | Meaning |
| --- | --- |
| **Council** | One objective, its members, its plan and its log |
| **Seat** | A place in a Council. It has a letter and stays when its agent changes |
| **Occupant** | The agent session in a seat: program, model, session id |
| **Decision** | A row of the plan |
| **Stance** | What a seat signed about one revision of a decision |
| **Topic** | The discussion of one decision |
| **Task** | A piece of work with one owner |
| **Contract** | An interface between tasks. It is a decision with files |

## Starting

![Creating a Council](prototype/shots/01-creating.png)

`⇧⌘U` in a tab. NyX looks at what is there and offers the most likely start first:

| In the tab | First choice |
| --- | --- |
| Two agents | "Claude Code and Codex, as they are" |
| One agent | "Claude Code here, and a new Codex beside it" |
| None | "A new Claude Code and a new Codex" |
| More than two | The two that had the focus last; the others can be chosen |

Then one field: what is this about? That is enough. What can be changed stands in one
line under it: mode, where they work, what they know already, who may talk when.

| Choice | Options | Default |
| --- | --- | --- |
| Members | Panes, or new: Claude Code or Codex with model, effort and an instruction. Two of the same program are fine | See above |
| Mode | Debate, Build, Explore, Blind Comparison | Build when the objective names a change, as the person chose last; there is no guessing from the text |
| Where | Repository and branch of the focused pane; each in a worktree of its own, or both in the folder as it is | New agents: own worktrees. Agents that run already: where they are |
| They know | Nothing; the conversation of one pane (its last messages, chosen by the person); files; an earlier Council | Nothing |
| Talking | Manual, Checkpoints, Adaptive, Autonomous | Checkpoints |
| Waking | NyX may wake an agent at rest, [by the official ways](agent-integration.md#consent-and-limits), at most so many times | **Not ticked**. 20 times when ticked. Not in Manual |
| Commits | NyX may [commit for a seat that cannot](implementation-workflow.md#commits), each time what the person looked at | **Not ticked** |
| First view | Talk, Plan | Talk in Explore, and in Debate until the plan; Plan in Build |
| Shared with | Each company reads what the other's agent publishes. Has to be ticked, and again when a new member brings another company | Not ticked |

Agents that run already bring what they know. The start says so: "Claude Code has talked
for 41 minutes in this session. It starts with that; Codex does not." The choice "new
session for both" is one key away.

Before it starts, each member has to answer `join`. An agent that cannot run `nyx` is seen
here, and not in the middle of the work.

## Members

```mermaid
stateDiagram-v2
    [*] --> Invited
    Invited --> Present: join, session known
    Invited --> Failed: no answer in 2 min
    Present --> Working: turn begins
    Working --> Present: turn ends
    Present --> AtWait: nyx council wait
    AtWait --> Working: news
    Working --> Asks: permission or question
    Asks --> Working: answered
    Present --> Limited: rate limit or context full
    Limited --> Present: works again
    Present --> Gone: process ended
    Working --> Gone: process ended
    Gone --> Present: same session resumed
    Gone --> Replaced: new occupant in the seat
    Replaced --> Invited
    Present --> Left: detached
    Left --> [*]
    Failed --> [*]
```

| Act | What happens |
| --- | --- |
| **Detach** | The seat is empty, its stances stay as history and no longer count for open decisions. The terminal and its session stay; the agent is told once |
| **Replace** | Another agent takes the seat and gets the brief: objective, plan, its tasks. It did not sign what the last one signed: open decisions need its stance; settled ones stay and are listed for it to object to |
| **Pause** | No message is delivered, no new task starts. Agents finish the turn they are in |
| **Resume** | The inboxes are delivered as one brief, not one by one |
| **Close** | The plan, the decisions and the result are kept. Worktrees are kept until the person removes them. Terminals stay |

A seat belongs to one Council at a time. A Council has two to five seats; the whole
interface is made for two.

## Modes

A mode is a list of phases and the defaults for them. The data is the same, so a Council
can change its mode at any time and loses nothing.

| Phase | Debate | Build | Explore | Blind Comparison |
| --- | --- | --- | --- | --- |
| Open talk | any time | any time | **from the start** | no |
| Alone, sealed | yes | yes | if the person wants it | yes: the whole build |
| Reveal | both at once | both at once | both at once | results only, without names |
| Map | yes | yes | yes, loose | no |
| Discuss | open points | open points | first *build on*, then doubt | no |
| Settle | agreement or the person | approval by the person | a shortlist, chosen by the person | the person judges |
| Build | no | tasks | no | done already |
| Cross-review | no | yes | no | optional, after the names |
| Result | decision record | commits on a branch | a proposal with parents | one of the two, or parts of both |

| From | To | What is taken along |
| --- | --- | --- |
| Debate | Build | Decisions become the plan; tasks are asked for |
| Explore | Debate | The chosen ideas become disputed rows |
| Explore, Debate | Blind Comparison | Two alternatives become two worktrees |
| Blind Comparison | Build | The winner is the base, and parts of the other become tasks |
| any | Explore | A new sealed round on one row only |

## Phases

```mermaid
stateDiagram-v2
    [*] --> Forming
    Forming --> Alone: all joined
    Forming --> Talking: Explore
    Alone --> Revealed: all proposals in, or the person reveals
    Revealed --> Talking: maps joined
    Revealed --> Alone: another round
    Talking --> Approval: no open point that blocks
    Talking --> Alone: another round
    Approval --> Talking: rejected or changed
    Approval --> Building: approved, Build
    Approval --> Result: approved, Debate or Explore
    Building --> Talking: a decision reopened (only its tasks stop)
    Building --> Joining: tasks done
    Joining --> Building: does not join
    Joining --> Review: joined and checks pass
    Review --> Building: changes asked for
    Review --> Result: reviews done
    Alone --> Judging: Blind Comparison
    Judging --> Result: judged
    Judging --> Building: parts to combine
    Result --> Closed: person accepts
    Result --> Talking: person reopens
    Closed --> [*]
```

`Paused` and `Interrupted` are not phases but lie over any of them, so that a Council comes
back to where it was.

`Building` and `Talking` overlap in practice: the phase says what most of the work is;
what may be done is decided per decision and per task.

### Alone

```mermaid
sequenceDiagram
    participant P as Person
    participant N as NyX
    participant A as Claude Code
    participant B as Codex
    P->>N: start, objective o1
    N->>A: brief (o1, rules, its folder)
    N->>B: the same brief
    A->>N: propose, sealed
    Note over N,B: Codex is told nothing
    N-->>P: seam: Claude ready, Codex works
    B->>N: propose, sealed
    N->>N: both in, reveal as one event
    par
        N->>A: proposal of Codex
        N->>B: proposal of Claude Code
    end
    N-->>P: reveal
```

| When | What |
| --- | --- |
| One is much slower | After twice the time of the first, the person is asked once: wait, remind, or reveal what is there. Nothing happens by itself. The fast one may refine its own proposal until the reveal; each version is kept |
| One meets a blocker | It says `ask`. The question goes to the person only. If the answer matters to both, the person is offered to send it to both |
| One fails | Its seat is *gone*. The sealed proposal of the other stays sealed. Replace, go on alone, or stop |
| The person changes the objective | Both get the new text with what changed, at the same time. Proposals that were in count as written for the old one, and are not revealed before their authors confirmed or renewed them. What was approved [is not any more](approval-revisions.md#when-the-objective-changes) |
| Only a part is to be shown | The person chooses claims on the reveal. What is held back is visible to the person, and the agents are told *that* something was held back, not what |
| Another round | New sealed proposals. Each has the label "has seen round 1" |
| Reveal before both are in | Possible for the person. The late one is from then on "not independent", and its proposal says so for ever |

## Decisions

### Two things, kept apart

What the agents think and what the person decided are not one scale. So the state of a
decision is computed from facts that are stored, and the words of everyday use
are only names for combinations:

```rust
pub struct Decision {
    pub id: DecisionId,
    pub revisions: Vec<Revision>,     // the last one is in force
    pub stances: Vec<Stance>,         // each for one revision
    pub ruling: Option<Ruling>,       // by the person, for one revision
    pub waits_for: Vec<Need>,         // evidence, an experiment, the person
    pub rests_on: Vec<DecisionId>,
    pub replaced_by: Option<DecisionId>,
    pub reopened: Vec<Reopening>,
}
```

| Word | When |
| --- | --- |
| Proposed | One seat stands for it, no other has answered |
| Under review | Delivered, answers outstanding |
| Disputed | At least one `object` for the revision in force |
| Experiment asked for | `waits_for` has an experiment |
| Awaiting evidence | `waits_for` has evidence |
| Agreed in part | It was split, and not all parts are settled |
| Agreed | All seats that have to answer stand `agree` for this revision. An abstention is not one |
| To be confirmed | It was settled, and the objective or something it rests on has changed |
| Agreed with objections | The same, and at least one concern |
| Needs the person | `waits_for` has the person |
| Yours | A ruling "yes" for this revision. Over an objection it says so |
| Rejected | A ruling "no" |
| Later | Put off by the person |
| Replaced | `replaced_by` is set |
| Reopened | A reopening after the last settlement |

```mermaid
stateDiagram-v2
    [*] --> Proposed
    Proposed --> UnderReview: delivered
    UnderReview --> Agreed: all sign this revision
    UnderReview --> AgreedWithConcern: all sign, one with a concern
    UnderReview --> Disputed: one objects
    Disputed --> UnderReview: new revision
    Disputed --> AwaitingEvidence: evidence or experiment asked for
    AwaitingEvidence --> UnderReview: evidence in
    Disputed --> NeedsPerson: limit, or asked for
    Agreed --> Approved: ruling yes
    AgreedWithConcern --> Approved: ruling yes
    NeedsPerson --> Approved: ruling yes (over an objection too)
    NeedsPerson --> Rejected: ruling no
    Approved --> Reopened: by the person, or after a tripwire
    Agreed --> Reopened: by any seat, with a reason
    Agreed --> ToConfirm: objective or ground changed
    AgreedWithConcern --> ToConfirm: the same
    Approved --> ToConfirm: the same
    ToConfirm --> UnderReview: both are asked, or the person
    Reopened --> UnderReview
    Agreed --> Replaced
    Approved --> Replaced
```

### Who may do what

| Act | Agent | Person | NyX |
| --- | --- | --- | --- |
| Propose a decision or a wording | yes | yes | no |
| Sign, object, abstain, keep a concern | for its own seat, if it is [known](participant-identity.md#when-it-is-not-sure) | no: a person rules | no |
| Approve, reject, overrule | **never** | yes, in the window of NyX or on a paired phone | no |
| Reopen what is agreed | yes, with a reason and a reference | yes | no |
| Reopen what is approved | may ask | yes | may mark it "shaken" |
| Close a topic | no | yes | yes, by the limits |
| Change the objective, members, policy, budget | may ask | yes | no |

There is **no command** for a ruling. `nyx council approve` does not exist: an agent could
run it. A ruling comes from a key or a click in the window, or from a paired phone.

### What counts as agreement

- `stand agree` with the id and the **hash of the wording**, from the seat that the
  session holds, and not assigned (see [switch sides](discussion-mechanics.md#switch-sides)).
- An **abstention** is an answer: "I have no view, and it does not hold me up." It is
  never counted as agreement. A decision with one yes and one abstention is "Claude Code agrees,
  Codex abstains" and **stays open**, until that seat agrees or the person rules. With a ruling it
  is "decided by you", not "agreed".
- Silence, a timeout, a lost session and a full inbox are "no answer". They block.
- Agreement in the text of a turn ("fair point, agreed") is no stance. NyX then asks for
  one.

### Ruling, approving, agreeing

Three things, and none changes another: see [approvals](approval-revisions.md#three-questions-kept-apart). A *ruling* is about one decision, an *approval* about one revision of the whole plan.

### When a person overrules

The ruling stands beside the stances and changes none. The row says "Approved by you.
Codex objects: ...". The objection is given to the cross-review as a question, and to the
result. The agents are told that it is decided, and that they need not agree.

### Updates at the same time

Each write names the revision it is based on. The coordinator takes writes one after
another, in the one thread of the app. The second of two gets `stale_revision` with the
text as it is now, and may send again. Nothing is merged by guess. When the person and an
agent write at once, the same rule holds, and the surface keeps the person's text in the
field.

### When a decision grows stale

| Sign | How it is seen | What follows |
| --- | --- | --- |
| Its wording changed | The hash | Stances for the old one do not count |
| What it rests on changed, [at any depth](approval-revisions.md#what-rests-on-what) | `rests_on`, all the way down | To be confirmed. While that is open: it waits |
| [The objective changed](approval-revisions.md#when-the-objective-changes) | Its number | To be confirmed, and no approval holds |
| Code it names changed | The anchors of `nyx-review`, when its files are seen to change | "The lines it speaks of have changed", no more |
| Its test failed | The hooks | Shaken |

### From decision to task

A decision gives rise to tasks; it is not one. In the phase Approval the agents propose
tasks, each with the decisions it carries out. A decision without a task, and a task
without a decision, are both shown before the person approves.

### The record

What is kept of each decision, and written out at the end:

```markdown
## 3. What is sent between phone and Mac

Operations in order, each with an id. Every answer carries a digest of the review;
when it differs, the whole review is fetched.

- **Why**: 41 KB against 212 KB for 500 changes (E1); no edit lost (E2).
- **Also considered**: whole review with a version (Codex, round 1): loses edits
  when two phones were offline. Operations alone (Claude Code, round 1): a phone that
  drifts is never noticed.
- **Agreed**: Claude Code, Codex. **Concern** of Codex: the digest must not depend on
  the order of keys. Became a test: `digest_ignores_order`.
- **Approved** by the person, 2 January 2027, 10:42, on the phone.
- **Reopen if** `digest_ignores_order` or `replay_two_phones` fails, or a review has
  more than 500 findings.
```

## Who may talk when

| | Manual | Checkpoints | Adaptive | Autonomous |
| --- | --- | --- | --- | --- |
| Who starts a topic | The person | The plan, at the end of a phase | An agent, for a decision, dependency, contradiction or blocker | An agent |
| Reveal | The person | When all are in | When all are in | When all are in |
| Who may interrupt | The person | The person | An agent, only for a contract or a contradiction | As Adaptive |
| Approval of the plan | The person | The person | The person | The person, once, with the scope and the budget |
| Contract changed during the build | The person | The person | Both agents, if it stays within the scope; the person is told | The same |
| Waking an agent at rest, **if it was allowed for this Council** | No: the seam says who has news | At checkpoints | Yes | Yes |
| Typing or pressing Return in a terminal | **Never** | **Never** | **Never** | **Never** |
| Joining | The person | The person | When checks pass | When checks pass |
| Landing on the person's branch | **The person, always** | **always** | **always** | **always** |

"Interrupt" never means to stop a turn: news waits for the next boundary between two
tools. Only the person can send Esc.

### Budgets

| | Default | Measured by |
| --- | --- | --- |
| Turns per agent and topic | 4 | NyX |
| Rounds | 3 | NyX |
| Wake-ups | 20 for the Council, 6 an hour for each seat | NyX, [counted before each one](agent-integration.md#consent-and-limits) |
| Time of the whole | 90 min of work, pauses not counted | NyX |
| Experiments at once | 2 | NyX |
| Files outside the tasks | 0 without a word | Git |
| Context | A notice at 70 %, no new topic at 85 % | `Info` of the agent, where it says it |
| Limits of the subscription | The person is asked at 90 % of the 5 hours | What the status lines tell |
| Cost | No limit by default. With one, it holds for what is known | Claude Code tells its cost by the status line; Codex only where it has it, not with a ChatGPT plan. The surface says "Claude $1.84, Codex not told" and never adds up what it does not know |

At 80 % of a budget the agents are told, and asked to finish what is open. At 100 % no new
topic, round or experiment starts; what runs may end; the person is asked. A budget is
never raised by an agent.

### Conditions that always ask the person

A ruling; a landing; anything outside the agreed scope; a new dependency or a change of
licence; a deletion of files nobody reserved; a second failed join; a lost member; a
deadlock that holds up work.

---

[Back to the Council README](README.md)
