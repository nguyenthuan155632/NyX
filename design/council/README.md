# NyX Council

*A design, version 2.1. Not built. 2 January 2027, for the code at `6f00d2c`.*

Two coding agents think with you: in an open talk, or on a problem that has to be settled. Each can think alone first. Then they compare, argue about what they see differently, test what can be tested, and build. You direct, and you decide.

![Talk between two terminals](prototype/shots/live-talk.png)

**[Play the live prototype](prototype/index.html)**: three journeys, with a state that stays. [All states as pictures](prototype/states.html).

## The idea in six sentences

1. **The line between the two terminals is where they meet.** Two threads run down it, one for each agent: as one line where they agree, apart where they do not. It is 14 points wide, and opens when you want it to.
2. **It shows the same thing in three ways**: what was said (*Talk*), what was settled (*Plan*), what it rests on (*Evidence*).
3. **Nobody sees the other's proposal before both are done.** Then each says alone how the other's stands to its own. Where the two answers differ, they only thought they agreed.
4. **Agreement is a signature under an exact text.** Your decision is another thing, and your approval a third. None paints over the others.
5. **You can go back to any moment, and try another way from there**, without losing where you were.
6. **No agent can approve anything.** There is no command for it.

## Two ways to use it

| | |
| --- | --- |
| *"What could we build next?"* | `⇧⌘U`, a sentence, `⌘↩`. They talk, you talk. Nothing else is asked of you, ever |
| *"Redesign the synchronization"* | The same start. They think alone, compare, prove, sign. You approve a plan, they build in their own folders and review each other. You land it |

The first becomes the second when you make a point of something that was said.

## The recommended design

| | | More |
| --- | --- | --- |
| **Surface** | The seam, in four forms | [Interaction](interaction-design.md) |
| **Talk, Plan, Evidence** | Three readings of one state. A whisper to one agent; what it says later is marked | [Conversation](conversation.md), [Living plan](living-plan.md) |
| **Thinking further** | Sealed question, switch sides, prove it, third idea, challenge | [Mechanics](discussion-mechanics.md) |
| **Branches** | "What if…", beside the main talk. Compare, take over, sign again | [Branches](discussion-branches.md) |
| **Memory and past** | Decisions live as long as the project, and can be challenged. Any moment can be looked at | [Memory](council-memory.md), [Replay](replay.md) |
| **Approval** | One identifiable revision of the whole plan. If a part changes, only that part needs you again | [Approvals](approval-revisions.md) |
| **Coordinator** | Rules in a crate without I/O, over one list of events. No third model | [Architecture](architecture.md) |
| **Agents** | They fetch, NyX only rings, by the official ways of both clients | [Integration](agent-integration.md) |
| **Phone** | The one question that needs you, and what waits for it | [Android](android.md) |

## What is new since the first version

- **Talk, whisper, branches, memory, replay, confidence, challenge.**
- **The real clients were tried**, in a lab. Three of eight assumptions were wrong in at least one client. Codex *can* be woken officially; the way to tell two Codex apart had to be replaced.
- **Identity, delivery, revisions, repetition, recovery** each have one exact definition.
- **One release** for all of it.

**In 2.1**, after a review: a new objective ends every approval; what is stale is followed to any depth; an abstention is never agreement; who is not known reads only what is shared; what happens when Git moves; commits with approved contents only; an inbox that cannot be blocked. [What changed in 2.1](design-review-v2.md#version-21).

What was wrong, and where I did not follow the feedback: [design review](design-review-v2.md).

## What you should know before you say yes

- **The lab was Linux with a played model.** What both do on a Mac, and whether real models follow the bell, is [the first milestone](implementation-plan.md#milestones).
- **Waking an agent costs tokens without you.** So it is asked for in each start, and has [a limit](agent-integration.md#consent-and-limits). Without it you send the agent a sentence yourself. NyX types nothing and presses no Return.
- **The seal is against mistakes, not against malice.** Two Claudes also share the memory of a project, in any folder.
- **NyX has no worktrees today**, and Codex cannot commit in its sandbox, so you commit its work, or [allow NyX to](implementation-workflow.md#a-commit-for-a-seat), one look at a time.
- **Two agents cost about twice as much.** Whether the result is better has to be found out.

## All documents

| | |
| --- | --- |
| **Why** | [Product vision](product-vision.md) · [Alternatives and original ideas](alternatives.md) · [Design review V2](design-review-v2.md) |
| **What is there** | [Repository analysis](repository-analysis.md) · [Feasibility validation](feasibility-validation.md) |
| **How it looks and feels** | [The states](user-experience.md) · [Interaction design](interaction-design.md) · [Conversation](conversation.md) · [Living plan](living-plan.md) · [Prototype](prototype/README.md) |
| **How it works** | [Mechanics](discussion-mechanics.md) · [Branches](discussion-branches.md) · [Memory](council-memory.md) · [Replay](replay.md) · [Lifecycle](collaboration-lifecycle.md) · [Approvals](approval-revisions.md) · [Building](implementation-workflow.md) · [Scenarios](scenarios.md) |
| **How it is built** | [Architecture](architecture.md) · [Domain model](domain-model.md) · [Protocol](agent-protocol.md) · [Identity](participant-identity.md) · [Delivery](delivery-guarantees.md) · [Integration](agent-integration.md) · [Persistence](persistence-recovery.md) · [Android](android.md) |
| **What holds it up** | [Security](security.md) · [Performance](performance.md) · [Testing](testing-strategy.md) |
| **What is next** | [Implementation plan](implementation-plan.md) · [Requirements coverage](requirements-coverage.md) · [Open questions](open-questions.md) |

### Where each thing is defined

One place for each. Others link to it.

| Term | Defined in |
| --- | --- |
| Views, open talk, whisper, independence, confidence, challenge | [conversation](conversation.md) |
| The figure, rows, maps | [living-plan](living-plan.md) |
| Topics, turns, envelopes, moves, deadlock | [discussion-mechanics](discussion-mechanics.md) |
| Branch, comparing, taking over, futures | [discussion-branches](discussion-branches.md) |
| Seats, modes, phases, policies, budgets | [collaboration-lifecycle](collaboration-lifecycle.md) |
| Words of consensus, hashes, approval, what rests on what, when Git moves | [approval-revisions](approval-revisions.md) |
| Who is speaking, and what who is not known may read | [participant-identity](participant-identity.md) |
| Inbox, operations, `ok` | [delivery-guarantees](delivery-guarantees.md) |
| Waking, its consent and limits, hooks, brief | [agent-integration](agent-integration.md) |
| Files, order of writing, recovery | [persistence-recovery](persistence-recovery.md) |
| What is kept, and how long; projects; who may read it | [council-memory](council-memory.md) |
| Events and types | [domain-model](domain-model.md) |
| Verbs, messages, refusals | [agent-protocol](agent-protocol.md) |

### What is shared, and when

```mermaid
flowchart LR
    subgraph A[Claude Code, private]
        A1[Session and context]
        A2[Worktree]
        A3[Draft]
    end
    subgraph N[Held by NyX]
        E[[Envelope, sealed]]
        S[(Shared: proposals, turns,<br/>signatures, evidence, plan)]
    end
    subgraph B[Codex, private]
        B3[Draft]
        B2[Worktree]
        B1[Session and context]
    end
    P((You))
    A3 -- propose --> E
    B3 -- propose --> E
    E -- "both in, or you open it" --> S
    S -- inbox --> A1
    S -- inbox --> B1
    P -- "to both" --> S
    P -. "private note" .-> A1
    P -. "private note" .-> B1
    A2 -- "only when joined" --> J[Joined branch]
    B2 -- "only when joined" --> J
    J -- "you land it" --> M[Your branch]
```
