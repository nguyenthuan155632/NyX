# Architecture

```mermaid
flowchart LR
    subgraph Agents
        CC[Claude Code<br/>own session, own worktree]
        CX[Codex<br/>own session, own worktree]
    end
    subgraph nyx_cli[nyx, started by the agents]
        H[nyx agent: hooks]
        C[nyx council: commands]
        W[nyx council wake: Claude Code only]
    end
    subgraph App[NyX]
        S[nyx.sock<br/>src/instance.rs]
        APP[App: event loop<br/>src/app/council/]
        K[Council, the coordinator<br/>src/council.rs]
        D[(nyx-council<br/>rules, pure)]
        L[Writer thread<br/>log and artifacts]
        UI[Seam and surface<br/>src/ui/council/]
        G[Git worker<br/>nyx-git]
        R[nyx-review]
        SW[Swarm]
        RH[Remote host<br/>src/remote]
    end
    PH[Phone]
    CC --> H & C
    CX --> H
    CX -- tool council --> T[nyx codex-statusline<br/>one for each session] --> S
    CC -.-> W
    H & C & W --> S --> APP --> K --> D
    K --> L
    APP --> UI
    APP --> G
    APP <--> R
    APP <--> SW
    APP <--> RH <--> PH
```

**The intelligence is in the agents, the order is in NyX.** There is no third model, no
service and no other subscription. The coordinator is a set of rules: it seals, counts,
compares hashes, keeps who signed what, and says who is next. It never says what a text
means.

| Done by rule, by NyX | Judged by an agent, and signed |
| --- | --- |
| When an envelope opens | What a claim says about another (`map`) |
| Whether two stances are for the same text | The shared wording |
| The state of a decision | Whether evidence supports a claim |
| Who may write, and the limits | Whose turn it is on a matter of content |
| Which tasks are held | What a change of a contract breaks |
| Which files were changed | Whose fault a red test is |
| Names hidden, order at random | The quality of a proposal |

## The parts

| Part | New or changed | Job |
| --- | --- | --- |
| `crates/nyx-council` | new | Types, rules, the fold over events, wire format. No I/O, no clock, no random numbers: they come in as arguments. As `nyx-review` |
| `src/council.rs`, `src/council/` | new | Holds the open Councils, binds seats to sessions, parked waits, the writer |
| `src/app/council.rs`, `src/app/council/` | new | `App::council_request`, the keys and clicks, start, tasks, joining |
| `src/ui/council.rs`, `src/ui/council/` | new | `threads`, seam, plan, topic, field, cards |
| `src/instance/council.rs` | new | The verb `council` of the socket, and who sent it |
| `src/cli/council.rs` | new | `nyx council`, `nyx council wake` |
| `src/cli/codex_bar.rs` | changed | The tool `council` beside the status line |
| `src/council/projects.rs` | new | [Memory](council-memory.md) of projects |
| `crates/nyx-git/src/worktree.rs` | new | Worktrees, snapshot, merge in a worktree |
| `skills/nyx-council/SKILL.md` | new | For who wants it. What is needed is in the brief |
| `src/panes.rs` | changed | `layout_without` and `dividers` take the gap by path: `Gaps { all: f32, at: Option<(Vec<bool>, f32)> }` |
| `src/cli/agent.rs`, `crates/nyx-agents/src/setup/` | changed | A hook may print a notice; the hook that waits |
| `crates/nyx-review/src/origin.rs` | changed | `Origin::Council` |
| `crates/nyx-remote` | changed | Feature `council`, topics, requests |
| `src/main.rs`, `src/session.rs` | changed | `App::council`; which seam was where |

Where to change what, in the form of [docs/architecture.md](../../docs/architecture.md):

| Task | Start at | Who changes the state | Rule | Test |
| --- | --- | --- | --- | --- |
| A new kind of event | `nyx_council::Event` | `Council::apply` | Old logs must still be read | `crates/nyx-council/tests/logs/` |
| When an envelope opens | `nyx_council::envelope` | the fold | Nobody is told before the event is written | `envelope::tests` |
| The look of a decision | `src/ui/council/threads.rs` | none: a function | The same for all four sizes | `render/tests/council.rs` |
| What an agent is told | `src/council/notice.rs` | `App::council_told` | Only fixed words, never text of an agent | `notice::tests` |
| Who may send | `src/council/binding.rs` | none | [By what the client says](participant-identity.md) | `binding::tests` |
| What a plan revision is | `nyx_council::plan` | none: a function | The same bytes on every machine | `plan::tests` |

## Events

Everything that happens is an event in a list. The state is what comes out when they are
applied one after the other. That gives history, recovery, the phone and tests in one.

```rust
/// Pure: the same events give the same state.
impl Council {
    /// What `act` by `who` comes to. Nothing has changed yet.
    pub fn decide(&self, who: Actor, act: Act, at: Millis, ids: &mut dyn Ids) -> Result<Vec<Event>, Refusal>;
    /// One event that happened.
    pub fn apply(&mut self, event: &Event);
    /// As it was after event `seq`: a type that can be drawn and nothing else.
    pub fn at(log: &Log, branch: BranchId, seq: Seq) -> Past;
    /// What has to be done outside, after the events were written.
    pub fn wants(&self, events: &[Event]) -> Vec<Want>;
}
```

`decide` has the rules. `apply` has none: it believes the log. `wants` names effects:
`Tell(seat, Notice)`, `Open(envelope)`, `Hold(task)`, `AskPerson(..)`, `StartReview(..)`.

```mermaid
sequenceDiagram
    participant A as agent
    participant C as nyx council say
    participant I as nyx-instance thread
    participant E as event loop
    participant W as writer thread
    A->>C: turn as JSON on stdin
    C->>I: nyx 1 council, body
    I->>I: who is it (process, or threadId)
    I->>E: Request::Council
    E->>E: decide: events, or a refusal
    E->>W: append events
    W-->>E: written
    E->>E: apply, redraw the seam, wake parked waits
    E-->>C: ok, seq 44, inbox 1
    C-->>A: printed, exit 0
```

- The event is **written before it is applied**, and answered after both. What `ok` means, and the order with
  bodies and effects, is defined in [delivery](delivery-guarantees.md#what-ok-means) and [persistence](persistence-recovery.md#order-of-writing).
- Writing is in a thread of its own, since a slow disk must not hold a frame. While a write
  is on the way, the next requests for the same Council wait in order.

### Why not something simpler

A file that both agents edit (`COUNCIL.md`) needs none of this. It was the first idea, and it
fails at four of the demands: nothing can be sealed in it, nobody can be held to what they
signed, both write at once, and who wrote what is a claim. As an *export* it is right, and it
is one (see [persistence](persistence-recovery.md#export)).

### One log, several readings

| | Is |
| --- | --- |
| The state | The fold over all events of a branch |
| A [branch](discussion-branches.md) | The events of its parent up to a point, then its own |
| [Replay](replay.md) | The same fold, ended earlier, without acts |
| The three [views](conversation.md) | Three drawings of the same state |
| An [approval](approval-revisions.md) | The hashes of parts of the state, kept |
| [Memory](council-memory.md) | What is written out of an approved state, once |

So five of the new things in V2 need no new store and no new engine.

## Routing

```mermaid
flowchart TD
    E[Event written] --> Q{Who has to know?}
    Q -- a seat --> I[Inbox of the seat]
    Q -- the person --> M[Mark on the seam, chip, phone]
    Q -- nobody --> X[History only]
    I --> S{State of the agent}
    S -- in wait --> A1[Answer the parked request]
    S -- a tool just ended --> A2[Sentence with the hook]
    S -- its turn ends --> A3{An answer is due?}
    A3 -- yes, and a wake-up is left --> A4[Stop hook: go on]
    A3 -- no --> A5[Leave it]
    S -- at rest --> A7{Consent for this Council, and a wake-up left?}
    A7 -- Claude Code --> A6[The waiting hook ends with 2]
    A7 -- "Codex, on the screen" --> A8[codex queue]
    A7 -- no, or it failed --> A9[Mark: it has news]
    S -- asks for permission --> A10[Codex: queued till after. Claude Code: wait]
    S -- gone --> A11[Wait for the seat]
```

The inbox is the truth; the ways to it are only bells. A lost bell costs time and no message.

## Binding a seat to a session

```rust
pub struct Occupant {
    pub agent: AgentKind,               // Claude, Codex
    pub session: String,                // from the hooks; the only lasting name
    pub model: Option<String>,
    pub folder: PathBuf,
    pub since: Millis,
    pub knew: Knowledge,                // new session, or had talked before
}

```

- Who may speak for a seat is defined in [participant identity](participant-identity.md).
- `/clear` and a new conversation in the same program give another session id. The seat is then
  "someone new": the brief is sent, and the person sees "Claude Code began a new
  conversation".
- `/compact` keeps the seat; the brief is offered again, since the agent may have forgotten.
- A fork of a session is not a member.

## Drawing

`UiState` gets `council: Option<&CouncilView>`. The view is made in `src/app/council/shown.rs`
when something in it changed, and not per frame:

```rust
pub struct CouncilView {
    pub at: Rect,                 // the seam, as it is in this frame
    pub form: Form,               // Rest, Compact, Open, Focused
    pub lanes: Vec<Lane>,         // one per seat: colour, dash, name or letter
    pub rows: Vec<Row>,           // decisions in view: shape, title, words
    pub topic: Option<TopicView>, // turns in view
    pub needs: Option<NeedCard>,  // what waits for the person
    pub field: Option<FieldView>,
    pub revision: u64,            // a layout is kept by this, the width and the scale
}
```

`Hit` gets `Council(CouncilHit)`. The surface goes to `over`, the resting seam to `under`.

## More than two

Nothing in the types says two. What grows:

| | Two | Three to five |
| --- | --- | --- |
| Envelope | Waits for 2 | Waits for the asked ones |
| Map | 2 maps | Each maps its own claims against a *joined list*, or it would be n² readings |
| Agreement | Both | All who have to answer; the person can name a smaller circle for each decision |
| Turn | To and fro | The one addressed, else who has waited longest |
| Joining | One merge | One after another |

A majority never decides. It is shown, no more.

## Errors

A refusal has a code, a sentence that says what to do, and the state as it is now. The list is
in [the protocol](agent-protocol.md#refusals). An error inside the coordinator (a rule broken
while applying) pauses that one Council, keeps the log and says so; the terminals go on.

## Configuration

`~/.config/nyx/config.toml`, read as the rest of it:

```toml
[council]
policy = "checkpoints"      # manual, checkpoints, adaptive, autonomous
wake_limit = 20             # what the start offers. Whether NyX may wake at all is asked for each Council
suggest_challenge = true    # "nobody has tried to break this plan"
trees = "~/.nyx/trees"
keep_days = 90              # talk of closed ones; 0 keeps it for ever. Decisions stay

[council.views]
explore = "talk"
build = "plan"

[council.limits]
turns = 4
rounds = 3
minutes = 90
experiments = 2
```

Three things have **no** setting here on purpose, as they need a yes of their own: waking and commits for a seat (each Council), and the memory for agents (each project and company). There is no switch to turn Council on. Where none was started, none of it runs.

---

[Back to the Council README](README.md)
