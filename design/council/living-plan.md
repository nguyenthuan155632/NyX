# The living plan

The plan is one document that both agents and the person write, and a figure
that shows how far they agree. The figure is the signature of Council.

![The living plan](prototype/shots/07-living-plan.png)

## The figure: two threads

Each participant has a thread that runs from the top of the plan to its end. A
row of the plan is a decision, and the threads show how the two stand to it:

| Shape | Meaning | Also told by |
| --- | --- | --- |
| The threads run as one line | Agreed by both, on the same text | `=` and the word "agreed" |
| One line with a notch | Agreed, and one of them keeps a concern | `=!` "agreed, 1 concern" |
| Close, tied by short bars | They agree on a part | `~` "in part" |
| They part and come back: a lens | Disputed | `<>` "disputed" |
| One goes on, the other passes at a distance | Only one of them has it | `<` or `>` "only Claude" |
| Both end in front of a gap | A question that nobody answered | `?` "open" |
| A line from the edge that meets them | Decided by the person | `+` "yours" |
| The same, and one thread runs on beside it | Decided by the person, over an objection | `+` "yours, Codex objects" |
| Both dashed | Put off | `-` "later" |
| A crack | A test on which it rests has failed | `!` "shaken" |
| Hatched | Replaced by a later decision | `x` "replaced" |

**Being approved is not a shape.** It is a tick beside the word, and "changed" when it is no
longer valid. An approval joins no threads: who objected still stands apart
([approvals](approval-revisions.md)).

The shapes do not depend on colour. The sign and the word are what is read by
`nyx council read`, on the phone by TalkBack, and by anyone who does not tell the two
colours apart.

The same figure has four sizes: the 14 points between two terminals, the compact
form with names, the plan in full, and the rail at the edge of the phone. Who
can read one can read them all.

## Where a row comes from

NyX does not compare texts. The plan is made in four steps, and each has an
author:

```mermaid
sequenceDiagram
    participant A as Claude Code
    participant N as NyX (coordinator)
    participant B as Codex
    participant P as Person
    A->>N: propose (sealed, claims c1..c9)
    B->>N: propose (sealed, claims d1..d8)
    N->>N: both in: reveal
    N-->>A: proposal of the other
    N-->>B: proposal of the other
    par each alone
        A->>N: map: c1 same d2, c3 conflicts d4, ...
        B->>N: map: d2 same c1, d4 conflicts c3, ...
    end
    N->>N: join the two maps by fixed rules
    N-->>A: wording to sign for each row both called "same"
    N-->>B: wording to sign
    A->>N: stand agree, text r1
    B->>N: stand agree, text r1
    N-->>P: the plan, rows settled and rows open
```

1. **Claims.** A proposal is a list of short claims with reasons, not an essay. Each
   has an id. This is the only thing that makes the rest possible.
2. **Two maps.** After the reveal each agent says, alone, how the other's claims
   stand to its own: `same`, `part`, `conflicts`, `only mine`, `only theirs`. Neither
   sees the other's map before both are in. In an open talk there are no maps: a row begins
   with [a turn that someone makes a point](conversation.md#from-talk-to-structure).
3. **Joining by rule.** NyX puts the two maps together:

   | Claude says | Codex says | Row |
   | --- | --- | --- |
   | same | same | Agreed, *once both sign the wording* |
   | same | part | In part: what differs is asked first |
   | same | conflicts | Disputed, with the note "one of you thinks you agree" |
   | part | part | In part |
   | conflicts | any | Disputed |
   | not named | not named | Only one has it |

   The third line is worth most. Two agents that use the same word for different
   things are found before they build.
4. **Signing.** Who wrote the older claim writes the shared wording. The other signs
   it, changes it, or refuses. A row is agreed when both stand behind the same
   revision, by its [hash](approval-revisions.md#the-revision). That two texts look alike never counts.

## Provenance

A row keeps, for ever:

- the claims it came from, each with the proposal, the seat and the model that made it,
- each wording it had, with who changed it and why,
- each stance to each wording, with the evidence named in it,
- what it replaced, and what replaced it,
- the turn in which it was said first, and the [branch](discussion-branches.md) or [memory](council-memory.md) it came from.

`o` on a row shows the original claims beside the shared wording, with what was
left out of each struck through. `h` shows the row over time.

## Parts of a row

```text
 3  What is sent                                        <> disputed
    Claude  Operations, each with an id, in order
    Codex   The whole review, with a version
    2 turns, 1 experiment running        depends on: 1    needed by: 5, 6
```

- **Title**: a question or a noun, never an answer. An answer in the title would
  decide.
- **Depends on** is set by an agent or the person. NyX only refuses circles.
- **Replaced** and **rejected** rows leave the plan and stay in its history. `H` shows
  them in place.

## What happens when something changes

| Change | Result |
| --- | --- |
| The wording of an agreed row changes | All stances to the old wording no longer count. The threads part until both sign again |
| A row is reopened, shaken or put off | All rows that rest on it, at any depth, say "waits". They stay agreed. Their tasks are held: what runs ends its turn and starts nothing new |
| A row gets a new wording | All rows that rest on it, at any depth, are "to be confirmed", from below to above |
| The person changes the objective | Each row is asked once of both agents: does it still hold? Until both have said so it is "to be confirmed". What the person decided only the person confirms |
| The person writes into the plan | It is a new wording with the person as author. Agents may object; they cannot undo it |
| A test fails on which a row rests | "Shaken" (see [tripwires](alternatives.md#1-tripwires)) |

It is marked in one step, all the way, as a task three rows further up would else be built on sand. The exact rules are in
[what rests on what](approval-revisions.md#what-rests-on-what). So that a small edit does not shake the whole plan, a dependency is set
only where a row would be wrong without the other, and `n` leads through the ones to confirm, with one key each. Rows without a way to
the change are not touched.

## When the plan gets long

A branching picture is clear with ten rows and a maze with sixty. So:

- **Agreed rows fold.** A run of them is one row: "7 agreed". Its thread is one
  straight line, so the picture stays true.
- **At most one lens is open.** The others show title and sign.
- **Sections** are made from the first level of dependencies, with a limit of 12 rows
  each; the person can rename them.
- **`n` and `p` go from one open point to the next**, over folds and sections. With
  many rows this is how the plan is read.
- **Never more than two branches side by side.** A third alternative is a row
  inside the lens, not a third column. With more than two participants the lens
  groups them by stance: "2 for, 1 against".

Tried on paper and rejected: a free graph on a canvas (no order to read it in, no
place for text in a terminal window), a table of differences (clear, but it does
not show that something converges), and two documents side by side with lines
between them (the lines cross from about eight rows on).

## Drawing it in NyX

- A thread is a list of rectangles and quarter circles in the colours of
  `UiState`, made by the same code for all sizes: `threads(rows, lanes, scale)`.
  The renderer already draws rounded and framed rectangles (`quad`, `framed` in
  [src/ui/overlays.rs](../../src/ui/overlays.rs)); a lens is two rounded corners per side and two
  straight pieces. No curve shader is needed.
- Text rows use the cache of the panel: a row is laid out again only when its
  revision, its width or its scale changed.
- A new agreement moves the threads together in 220 ms. Only the rectangles of
  that row move. With less motion it changes at once.
- Cost is by rows in view, not by rows in the plan.

## Keys

| Key | In the plan |
| --- | --- |
| `j` `k` | Next, previous row |
| `n` `p` | Next, previous open point |
| `↩` | Open the topic of the row |
| `o` | The original claims |
| `h` | History of the row |
| `w` | Both terminals to where the claim was made |
| `H` | Show replaced and rejected rows |
| `Space` | Fold, unfold |
| `+` | Write a row of your own |

---

[Back to the Council README](README.md)
