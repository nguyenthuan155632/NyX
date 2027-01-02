# Android

The phone is where the one question arrives that needs a person. It is not a small Mac.

![Overview](prototype/shots/24-phone-overview.png)
![Discussion](prototype/shots/25-phone-discussion.png)
![Decision](prototype/shots/26-phone-decision.png)

## What comes first

1. **What needs me.** One card, as for an agent that asks today (`QuestionCard`).
2. **How does it stand.** One sentence and the two threads.
3. **Everything else**, when it is opened.

No new entry in the bar at the bottom: a Council is a card in **Workspace**, above the tabs of its agents. It is there only while there is
one.

## Screens

| Screen | Content | Main act |
| --- | --- | --- |
| Overview | Title, phase in a sentence, what needs the person, **since you last looked**, the plan as a rail with rows, both agents with what they do | The need |
| Talk | The conversation, with a long press on the field for *both, one, sealed* | Write or speak |
| Decision | Question, what is agreed already, two positions, what would change them, evidence, **what waits for it** | Hold to approve |
| Approval | The [counts](approval-revisions.md#three-questions-kept-apart), objections that stay, what changed since the last approval, the commands | Hold to approve |
| Branches | A list, and a comparison one row at a time | Take over |
| Decided before | The [memory](council-memory.md), searched on the Mac | Keep, challenge |
| Past | Moments as a list, no bar | |
| Discussion | One topic: turning points first, then turns | Write or speak |
| Proposals | One at a time, swipe sideways between both; a claim that conflicts is marked in both | |
| Evidence | The result in large, then table or picture, then the log | |
| Result | As on the Mac, in the same order | Accept. Landing only if the Mac allows it |
| New | Objective, folder, members, mode. As **New session** today | Start |

On a tablet or an open foldable (`TwoPane`, `Large` in `windowShape()`) the plan stands at the left and the topic at the right.

### The rail

The two threads run down the left edge, 28 dp wide, with the same shapes as on the Mac. Each row is one decision: title, one line, sign and
word. Rows are at least 48 dp. Agreed ones are folded.

### What waits for it

![Approval on the phone](prototype/shots/live-phone.png)

"Waiting for this: 2 agents, 3 tasks, 1 experiment. Other work goes on." Counted by the coordinator from tasks that are *held* and topics that rest. With nothing waiting it says "Nothing waits for this. It can wait as well", and the note for it is quiet.

**More than one Council.** The one that needs the person is on top; of several the one for which most is waiting. A swipe on the head goes to the next.

**Since you last looked** is kept on the phone, as a `seq` for each Council: "2 points settled, Codex changed its mind once, 1 new question." No new traffic: it is worked out from the state that came anyway.

### Approving

- The button is *held* for 600 ms and fills meanwhile. A tap says "hold to approve". With TalkBack or a switch it is two normal presses: **Approve**, then
  **Confirm**.
- Above it stands exactly what is approved: the wording or the plan with its [revision](approval-revisions.md#the-revision), `plan 3 · 7be2`, not a summary. The act carries the whole hash.
- If it is not in force any more, nothing is approved, and the phone shows what changed, old above new.
- Rejecting asks for a reason, by voice or text. It may be empty.
- After a new objective, or when something below changed, a decision of the person asks "Does it still hold?" with **Hold to confirm**, before the plan can be approved.

### Look

All from `android/DESIGN.md`: `Nyx.colors`, `NyxType`, `QuestionCard`, `NyxCard`, `StepGroup`, `ReplyField`, `SheetStep`. New are three components:
`ThreadRail`, `PositionPair` and `HoldButton`. Colours of the agents are not tokens there today: two are to be added (`seatA`, `seatB`), with 4.5 to 1 on
`card` in each theme, checked by `NamedThemesTest`. In themes where two states look alike the shape has to tell them apart, and here it does.

## What the phone may do

| | Phone | Why not |
| --- | --- | --- |
| Read, write, private notes | yes | |
| Approve, reject, choose | yes | |
| Ask sealed, evidence, experiment, third idea | yes | |
| Pause, resume, freeze | yes | |
| Start one | yes, in the folders it may use today | |
| Detach, replace | yes | |
| Land on the branch | Only if allowed on the Mac, off by default | The phone may be lost |
| Allow waking, raise a budget, change who may talk | On the Mac. Taking waking back: yes | Seldom, and easy to do by accident |
| Commit for a seat | On the Mac | It needs a look at the diff |
| Say yes to the memory for agents | On the Mac | The same as for sharing |
| Delete | On the Mac | |

A participant whose pane is "kept on the Mac" (`Agents::is_kept`): the whole Council is hidden from phones. Half a discussion would tell more than it
hides.

## On the wire

A new feature `council` in `features`. A phone that does not know it is sent nothing of it; a Mac without it shows no card.

```rust
// crates/nyx-remote/src/topic.rs
Topic::Councils,                 // the short list
Topic::Council(String),          // one, as a whole but without long texts

// crates/nyx-remote/src/request.rs
CouncilWatch { council: Option<String> },
CouncilUnwatch { council: Option<String> },
CouncilTurns { council: String, decision: String, before: Option<u64>, count: u32 },
CouncilThing { council: String, id: String, from: u64, max: u32 },
CouncilAct { council: String, op: String, act: PhoneAct },
CouncilPast { council: String, seq: u64 },
CouncilRecall { project: String, words: String },
CouncilNew(NewCouncil),
```

```mermaid
sequenceDiagram
    participant M as Mac
    participant F as Phone
    F->>M: hello, knows council
    M-->>F: welcome, features council
    F->>M: council_watch cn_7k
    M-->>F: council: seq 88, rows, needs
    Note over M: d3 gets a ruling in the window (seq 89)
    F->>M: council_act op 7, rule d3@2, yes
    M-->>F: error stale: d3 was decided on the Mac
    M-->>F: council: seq 89
    F->>F: The card becomes "Decided on the Mac, 10:42"
```

- **Latest only.** As `Findings`: if three changes come before the phone took the last, it gets one. Turns are fetched when a topic is opened, 20 at a time.
- **Once.** `op` is made by the phone for each tap and kept until an answer came. [It is known on the Mac as long as the Council is](delivery-guarantees.md#how-long).
- **For one revision.** A ruling names it. If it changed meanwhile, nothing is approved, and the new wording is shown with what is different.
- **Who was first.** The log decides. Both devices show who it was and when.
- **Large things.** A message may have 4 MiB. Texts come in pieces of 64 KiB, pictures scaled as `term_picture` today, and nothing over 2 MiB without a tap on
  a mobile network.

## Notes

They come over the connection NyX has; there is no push service. So they come only while the link is there, which the phone says today.

| Note | Channel |
| --- | --- |
| "Council needs you: What is sent between phone and Mac?" | As an agent that asks |
| "Both proposals are ready" | Quiet |
| "The plan waits for your approval" | As an agent that asks |
| "Claude Code is gone" | As a problem |
| Everything else | None |

One note for a Council: a new one takes its place. Actions: **Open**, **Later**. There is no **Approve** in a note: nobody should approve what they have not
read. If someone at the Mac looks at the surface, the phone is not rung for 20 s.

## Without a connection

- What was loaded can be read, with "as of 10:31".
- What is written stays in the field. It is not sent by itself later, as with agents today.
- Nothing can be approved. The button says why.
- A tap just before the link went is shown as "not sent". It is [never sent later by itself](approval-revisions.md#two-at-once).
- When the link is back the state comes first, then the button.

## Battery and data

- Nothing of a Council is sent while no screen of it is open, but the list with what needs the person.
- A list entry is under 300 bytes, the whole state of a normal Council under 40 KB. Aims, to be measured.
- The rail is drawn once for each state. It does not move.

---

[Back to the Council README](README.md)
