# Conversation, and the three views

Talk, Plan and Evidence are three ways to look at one Council. **Source of truth for the views, open talk, private guidance and confidence.**

![Talk](prototype/shots/live-talk.png)

## Why

The first design had no general talk, so that nothing would drift. It was good at settling things and poor at having ideas: "What could we build next?" had to become a row with a dispute before anyone could answer. Now **talk comes first when there is no
question yet**, and structure is added to what was said, later, by whoever wants it.

What was right about the old rule stays for decided matters: a discussion *of a point* still needs something new in every turn ([mechanics](discussion-mechanics.md#each-turn-has-to-bring-something)).

## One state, three views

| | Shows | Ordered by | The threads show | Opens by itself in |
| --- | --- | --- | --- | --- |
| **Talk** `g c` | What was said | Time | Who spoke: a dot on a thread; you from the edge; a whisper reaches one thread; a branch leaves | Explore; Debate before the plan |
| **Plan** `g p` | Decisions, tasks | What rests on what | Who stands for what | Build; Debate after the reveal |
| **Evidence** `g e` | Results, tests, pictures, lines | What is newest | | Blind Comparison, beside the comparison |

- They are three words in the head of the surface, in the place where the title was. No bar, no icons. In compact form there is only the plan; in focused form the plan stands at the left and talk or a point at the right.
- **A selection is shared.** A point chosen in Plan, then `g c`: the talk scrolls to what was last said about it. Each view keeps its place, its selection and its draft, per branch.
- **Each thing leads to the others**: a turn names its point; a point has "Where it was said first"; a piece of evidence has *it touches* and *it changed*; a change of mind names its evidence.
- NyX never changes the view while the person is in it. The defaults hold when the surface is opened.

They read the same `CouncilView`. There is no second store, and no view has a state the log does not know but for place and draft.

### Evidence

![Evidence](prototype/shots/live-evidence.png)

An entry says, in this order: **the result as a sentence**, who got it and who repeated it, if NyX saw it, the table or picture, the command, what it touches, what it changed. What speaks *against* the accepted choice is not left out: in the
table above whole reviews win one row. `/` filters by word, `f` by kind: experiment, test, output, diff, page, picture, code.

## Open talk

Turns without a point (`row` empty). Between agents, with the person, or both.

| | Rule | Why |
| --- | --- | --- |
| Who is next | The one who was addressed; else the other one | |
| How long | **Six turns of agents after the last word of the person.** Then it rests: "They have said what they had. Go on, or say something." `↩` in the empty field goes on | Two models can talk for ever. This is a limit that costs the person nothing while they are there |
| What a turn needs | Nothing but words. `brings` is not asked for | |
| How long a turn is | 1,200 characters, 400 asked for | So that it reads as talk |
| System messages | None, but for who came, went, and branches | |
| Name of the speaker | Only when it changes | |
| At work on something | One quiet line, from the hooks: "Codex looks at src/app/mouse.rs" | |

Side talks: three or more replies to the same turn fold to "4 replies". A reply is shown under a short quote of what it answers, not by moving in.

### From talk to structure

On a turn that is selected:

| Key | | What happens |
| --- | --- | --- |
| `i` | Idea | A mark. `I` lists all ideas. Nothing else |
| `D` | Make a point of it | A row in the plan, *unsettled*, with the turn as its origin and its author's words as the first claim. Its author drafts the wording, the other one signs, changes or objects |
| `E` | Prove it | A draft of an experiment about what it says |
| `B` | Branch here | [Branches](discussion-branches.md) |
| `r` | Reply | |

Several turns can be marked with `⇧↓` and become one point. Agents may *suggest* a point (`raise --from m12`); it stands as a suggestion until the person or the other agent takes it up. **Nothing said becomes a decision by itself.**

Who is who stays visible: text of an agent is plain text with its thread; words of the person have the mint line; what NyX says is never a turn but a line in the head or under the title.

## Whisper: a word to one agent

![Whisper](prototype/shots/live-whisper.png)

`⇥` in the field goes through *both, Claude Code, Codex, both sealed*. `⌥1` and `⌥2` begin a whisper from anywhere in the surface. With one receiver the field gets a dashed edge in the colour of that agent, the placeholder says "Say it privately",
and a line says who is **not** told. It goes out with `↩`, as all else; voice fills the field and never sends.

After a whisper the receiver goes back to *both* when the draft is empty, so that the next word is not private by accident, and not public by accident either: the field shows it before the first letter.

### What is private, and what is not

| | You | The one you told | The other agent | Phone | Export, memory |
| --- | --- | --- | --- | --- | --- |
| The words | yes | yes | **no** | yes | no |
| That there was one | yes, at all it says afterwards: "after private advice" | yes | Only if something is shown to it as *independent* (see below) | yes | as "after private advice" |
| What it found because of it | yes | yes | when it publishes | yes | yes |

- **Only to who is known.** To a seat that is known [by its own word only](participant-identity.md#what-it-may-read) nothing private is sent or shown. The words stay in the field.
- **A guard against quoting.** If a turn, claim or evidence of that agent has eight words in a row from the whisper, it is refused with `quotes_private`, and the agent is asked to say it in its own words. The person can share it instead: `P` on the note, the whole or a part, shown before it goes out, not to be taken back. An agent can still tell the sense of it; that cannot be prevented, and the help says so.
- **What is typed in the terminal of an agent is a whisper as well.** NyX hears of it by the hook (`PromptSubmitted`), keeps only *that* it happened, and counts it in the same way. Else the label would be wrong each time someone uses the terminal.

### Independence, told truthfully

Each sealed answer has a label, made by NyX from what it delivered: *new session*, *had talked for 41 min*, *knew 9 turns*, *after private advice*.

| In | A whisper is |
| --- | --- |
| Planning alone | Allowed. The proposal is labelled for the person. The other agent is told "one of the two had private advice" at the reveal, not which one and not what, as it would else weigh it as an unaided view |
| A sealed question | The same |
| A blind comparison | Allowed before the work, the same to both or labelled. The label is shown with X or Y *before* the judgement, as it is about fairness and not about who it is |
| A clean witness | Not possible. Nobody can write to it |

## Confidence

![How a position changed](prototype/shots/live-positions.png)

With a claim or stance an agent may say how sure it is: **uncertain, low, moderate, high**. It is its own word and always stands under "as it says". No percent, no average, no weight in any rule.

The feedback proposed a fifth level, *strong evidence*. It is left out of what an agent can say about itself, because evidence is the one thing here that NyX can check. Instead NyX adds, apart from it:

| Mark | When |
| --- | --- |
| backed | The stance names evidence that NyX saw |
| backed twice | The other agent repeated it, with the same result |
| (nothing) | Else |

### Why a mind changed

A stance that differs from the one before asks for a reason: `new evidence`, `failed experiment`, `an assumption was wrong`, `counterexample`, `the objective changed`, `the other's argument`, `the person`, or `none`. The first four need a reference.

| Pattern, found by counting | Shown as |
| --- | --- |
| Signs because of evidence | Quiet, with the evidence |
| Signs with `none`, or only `the other's argument` twice in a row, without raising its own confidence | "No reason given", orange. The hint: *ask it again, sealed* |
| Three changes on one point | "Keeps changing" |
| Objects, and still does after evidence | "Still objects" |
| Both uncertain or low | "Neither is sure". The hint: *prove it* or *later* |

These are facts about what was written. NyX does not say that somebody gave in.

## Challenge the plan

If everything was easy, someone should have tried to break it. One sealed envelope, two different tasks:

- one agent looks for **a real case in which the plan fails**;
- the other for **what everyone took for granted and nobody checked**.

Both open together. "I found nothing" is an answer, as good as another, and ends it. What is found becomes a concern or an open point.

**When NyX offers it** (a line at the approval, never by itself): at least five decisions, no objection ever, no evidence, and both maps were the same in nine of ten rows. Once for each plan. `suggest_challenge = false` ends it. The button is there always. It costs one turn of each.

| Related | Difference |
| --- | --- |
| Sealed question | The same question to both |
| Switch sides | About one point, for the other's view |
| Reconsideration | "Would you decide it again?", about one decision |
| Clean witness | Someone who did not take part. The challenge can be given to one, with `C` |

---

[Back to the Council README](README.md)
