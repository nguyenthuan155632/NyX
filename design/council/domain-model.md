# Domain model

The types of `crates/nyx-council`. They are a design: names may change, the relations should
not.

```mermaid
erDiagram
    COUNCIL ||--|{ SEAT : has
    SEAT ||--|{ OCCUPANT : "one after another"
    COUNCIL ||--|{ OBJECTIVE : "revisions of"
    COUNCIL ||--o{ ENVELOPE : seals
    ENVELOPE ||--o{ ANSWER : holds
    SEAT ||--o{ PROPOSAL : writes
    PROPOSAL ||--|{ CLAIM : "consists of"
    DECISION }o--o{ CLAIM : "comes from"
    DECISION ||--|{ REVISION : has
    REVISION ||--o{ STANCE : "signed by"
    DECISION ||--o| RULING : "person"
    DECISION }o--o{ DECISION : "rests on"
    DECISION ||--o| TOPIC : "discussed in"
    TOPIC ||--o{ TURN : has
    TURN }o--o{ EVIDENCE : cites
    EXPERIMENT ||--o{ EVIDENCE : yields
    DECISION ||--o{ EXPERIMENT : tests
    DECISION ||--o{ TRIPWIRE : guards
    TASK }o--|{ DECISION : "carries out"
    TASK }o--|| SEAT : owner
    TASK }o--o{ COMMIT : made
```

## Names of things

| | Form | Why |
| --- | --- | --- |
| Council | `cn_` and 8 letters | Never guessed in a log |
| Seat | `a`, `b`, `c` | Short in text. Not the letters of a blind round, which are `X` and `Y` |
| Decision, task, evidence, experiment | `d3`, `t2`, `e5`, `x1` | Agents type them. Counted by the coordinator |
| Claim | `a.4` | Seat and number |
| Revision | `d3@2#9f2c41` | Number for people, hash for signing |
| Event | `seq`, from 1, no gaps | The order of everything |
| Operation | `op_` and 26 characters, [one for each intent](delivery-guarantees.md#operations) | To recognise a repeat |
| Branch | `f1`; `main` | |
| Remembered | `m1`, for the project | |

The hash of a decision, and of the whole plan, is defined in [approvals](approval-revisions.md#the-revision).

## Types

```rust
pub struct Council {
    pub id: CouncilId,
    pub mode: Mode,                     // Debate, Build, Explore, Blind
    pub phase: Phase,
    pub over: Option<Over>,             // Paused(by), Interrupted
    pub objective: Vec<Objective>,
    pub policy: Policy,
    pub seats: Vec<Seat>,               // 2..=5
    pub envelopes: Vec<Envelope>,
    pub decisions: Vec<Decision>,
    pub topics: BTreeMap<DecisionId, Topic>,
    pub evidence: Vec<Evidence>,
    pub experiments: Vec<Experiment>,
    pub tasks: Vec<Task>,
    pub inbox: BTreeMap<SeatId, Inbox>, // items with their state, and the page not yet acknowledged
    pub ops: HashMap<OpId, Seq>,        // all of this Council, out of the log
    pub branches: Vec<Branch>,          // each event names one
    pub approvals: Vec<Approval>,
    pub ground: Ground,                 // target, base and tip, as last seen
    pub wakes: Wakes,                   // allowed, limit, used
    pub commits_for_seats: bool,        // false unless ticked in the start
    pub seq: Seq,
}

pub struct Claim {
    pub id: ClaimId,
    pub kind: ClaimKind,                // Solution, Assumption, Risk, Alternative, Question, Need
    pub text: String,                   // at most 280 characters
    pub why: String,
    pub evidence: Vec<EvidenceId>,
    pub would_change_if: Option<String>,
    pub effort: Option<Effort>,         // Small, Medium, Large, with a reason; no hours
}

pub struct Envelope {
    pub id: EnvelopeId,
    pub asks: Asked,                    // Proposal, Map, Opinion, Reconsider, Split, Review, Judgement
    pub about: Option<DecisionId>,
    pub from: Vec<SeatId>,              // who has to answer
    pub opens: Opens,                   // AllIn, Person, OneIn
    pub answers: BTreeMap<SeatId, Sealed>,
    pub opened: Option<Opened>,         // when, by what, who was missing
}

pub struct Sealed { pub hash: Hash, pub at: Millis, pub knew: Knowledge, pub body: BodyRef }

pub enum Say { Agree, AgreeBut(Concern), Object { final_: bool }, Abstain }   // only the first two are agreement

pub struct Stance {
    pub seat: SeatId,
    pub occupant: usize,                // a successor did not sign this
    pub revision: Hash,
    pub say: Say,
    pub why: String,
    pub confidence: Option<Confidence>,
    pub because: Option<Because>,       // asked for when it differs from the one before
    pub refs: Vec<Ref>,                 // needed by the first four
    pub guided: bool,                   // after a whisper; set by NyX
    pub at: Seq,
}

pub enum Confidence { Uncertain, Low, Moderate, High }      // as the agent says it
pub enum Because { Evidence, Failed, Assumption, Counterexample, Objective, Argument, Person, NoReason }

pub struct Ruling { pub yes: bool, pub revision: Hash, pub why: Option<String>, pub by: Person, pub at: Seq }

/// Where the person was. Never a seat.
pub enum Person { Window, Phone(DeviceId) }

pub struct Turn {
    pub id: TurnId,
    pub by: Actor,                      // Seat, Person, Nyx
    pub kind: TurnKind,
    pub about: Option<DecisionId>,      // none: open talk
    pub idea: bool,
    pub guided: bool,
    pub assigned: bool,                 // switch sides: not its own opinion
    pub re: Option<TurnId>,
    pub text: String,
    pub cites: Vec<Ref>,
    pub brings: Brings,                 // what is new in it
}

pub enum Ref {
    Claim(ClaimId), Turn(TurnId), Evidence(EvidenceId), Decision(DecisionId),
    Lines { file: PathBuf, from: u32, to: u32, at: Commit },
    Diff { range: String, file: PathBuf, side: Side, line: u32 },
    Terminal { session: String, item: String },     // a place in a transcript
    Page { url: String, element: String },
    Finding(String),
}

pub struct Evidence {
    pub id: EvidenceId,
    pub title: String,
    pub shows: String,                  // in the words of who attached it
    pub about: Vec<DecisionId>,
    pub from: Source,                   // Command, Browser, File, Person, Review
    pub body: BodyRef,
    pub seen: Seen,                     // ByNyx, OnlyTold
    pub repeated: Vec<EvidenceId>,
    pub partial: bool,
}

pub struct Tripwire { pub decision: DecisionId, pub watch: Watch, pub state: Trip }
pub enum Watch { Command { contains: String }, Finding(String), Files(Vec<PathBuf>) }
```

## Events

Each has `v`, `seq`, `at`, `by`, `op` and one of these:

| Group | Events |
| --- | --- |
| Branches, approval | `forked`, `branch_rested`, `branch_archived`, `taken_over`, `approved`, `renewed` |
| Memory | `recalled`, `kept` (in the memory of the project) |
| Council | `created`, `objective_changed`, `mode_changed`, `policy_changed`, `phase`, `paused`, `resumed`, `closed`, `wakes_set`, `rung` |
| Ground | `target_moved` (tip, files, rewritten), `target_named` |
| Members | `invited`, `joined`, `sure_changed`, `vouched` (by the person, for one act), `lost`, `returned`, `replaced`, `left` |
| Envelopes | `asked`, `sealed`, `opened`, `held_back` |
| Plan | `decision_added`, `reworded`, `split`, `linked`, `stood`, `ruled`, `reopened`, `replaced_by`, `confirmed` |
| Talk | `turn`, `noted` (private), `published`, `frozen`, `topic_ended` |
| Evidence | `attached`, `experiment_drafted`, `experiment_signed`, `experiment_ended`, `tripped` |
| Build | `task_added`, `task_state`, `area_changed`, `strayed`, `tree_made`, `tree_removed`, `join_began`, `join_ended`, `commit_approved`, `commit_began`, `commit_ended`, `commit_seen`, `review_began`, `review_ended`, `landed` |
| Delivery | `delivered`, `acknowledged`, `cancelled` ([states](delivery-guarantees.md#four-states)) |

One in full:

```json
{"v":1,"seq":61,"at":1798812345678,"by":{"seat":"b"},"op":"op_01JGQ4T7W9M2",
 "stood":{"decision":"d3","revision":"9f2c41…","say":"agree_but",
          "concern":{"text":"The digest must not depend on the order of keys","becomes":"test"},
          "why":"Two offline phones lose edits with whole reviews",
          "because":[{"evidence":"e2"}]}}
```

## Rules that always hold

They are the property tests of the crate ([testing](testing-strategy.md)):

1. What is in a closed envelope is in no answer to any seat but its author's.
2. A decision is `agreed` only if each seat that has to answer, by its *present* occupant or
   one before, stands `agree` or `agree_but` for the revision in force. `abstain`, silence and a lost seat never count.
3. `ruled`, `approved`, `commit_approved`, `landed`, `policy_changed`, `objective_changed`, `wakes_set` and `vouched` have the actor `Person`.
4. An assigned turn is in no `because`.
5. `rests_on` has no circle.
6. An operation that was carried out once changes nothing the second time.
7. Applying a log twice from the start gives the same state.
8. A seat never has two open turns to answer.
9. A task runs only if all below it is settled, at any depth (decisions, what these rest on, tasks it needs), and its hash is the approved one. A task without a way to a change is not touched by it.
10. No event of a branch changes the state of another.
11. An approval changes no stance, and no stance an approval.
12. An item that needs an answer is available, delivered or acknowledged until it is completed or cancelled. Nothing else takes it away.
13. The words of a private note, a sealed draft or a private artifact are in no answer to the other seat, nor to one that is known by its own word only.
14. After `objective_changed` no part of an earlier approval is valid, whatever the text is.
15. Every item of an inbox comes in some page after finitely many `ack`s, however many others wait for an answer.
16. There are never more `rung` than the limit, and none without consent.

---

[Back to the Council README](README.md)
