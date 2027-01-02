# Discussion mechanics

How a discussion runs, how it ends, and the special moves. All of them are
compositions of four primitives, so that a new one needs no new state.

## Four primitives

| Primitive | What it is | Who keeps it |
| --- | --- | --- |
| **Turn** | A published text in a topic, with a kind and references | The log |
| **Envelope** | Answers that are kept sealed until a condition is met | The coordinator |
| **Stance** | A signature under one revision of one decision | The coordinator |
| **Evidence** | An artifact with its source, and what it is meant to show | The store |

| Move | Made of |
| --- | --- |
| Independent planning | An envelope whose answers are proposals |
| Sealed opinion | An envelope in a topic |
| Switch sides | Turns with an assigned position, then an envelope |
| Prove it | A small decision (the test), evidence, then an envelope |
| Third idea | Two turns, a claim with two parents, then stances |
| Silent objection | A stance "agree" with a concern |
| Blind evaluation | An envelope of the person, with names hidden |
| Reconsideration | An envelope about a settled decision |

## Topics and turns

- A topic belongs to one decision. What belongs to none is said in the
  [open talk](conversation.md#open-talk), which has other rules: nothing below about kinds,
  turns and something new holds there.
- A turn has a **kind**: `claim`, `counter`, `question`, `answer`, `evidence`,
  `proposal`, `concede`, `narrow`. The kind is chosen by the agent and shown as a
  word before the text.
- A turn can answer another (`re`). Answers are shown one level deep: a third level
  is a sign that the topic should be split, and NyX offers that.
- A turn says what it is about in `cites`: claims, turns, evidence, lines of code.

### Each turn has to bring something

A turn carries `new`, one of:

| `new` | Checked by NyX |
| --- | --- |
| `evidence` | An evidence id that the topic did not have |
| `claim` | A claim that is not word for word one it had |
| `stance` | The stance of the seat differs from before |
| `narrower` | The turn closes a part: a row split, or "we only differ in ..." |
| `answer` | It answers an open question of someone else |
| `nothing` | Always allowed, and honest |

NyX checks the form, not the sense. An agent that wraps the same thought in new
words gets through once or twice; the limit on turns stops it then. After **two
turns in a row with `nothing`**, or a repeated text, the topic stops and goes to
[deadlock](#deadlock). This is the loop detection: cheap, and it needs no judge.

### Order and turns

- Within a topic one agent writes at a time. The other may read. The turn goes to
  the one who was addressed, else to the one who wrote last before.
- A person can write at any time, and that gives the turn to whoever is addressed.
- Topics run beside each other. An agent has at most **one** open turn to answer at
  a time; the rest waits in its inbox by urgency.

### Limits

| | Default | Where |
| --- | --- | --- |
| Turns per agent in a topic | 4 | Policy |
| Rounds of envelopes about one decision | 3 | Policy |
| Turns without anything new | 2 in a row | Fixed |
| Time for an answer | 10 min at work, then a reminder; 20 min, then "no answer" | Policy |

"No answer" is a state of its own. It is never agreement.

## Turning points

The history of positions, with confidence and reasons, is defined in
[conversation](conversation.md#confidence). This is its short form.

![Turning points](prototype/shots/27-turning-points.png)

Most of a discussion is of no use afterwards. What matters is where a mind changed
and why. NyX knows these moments exactly, since a stance is signed and has to
name its reason:

```text
 Transport    14 turns · 3 turning points

   Claude   operations ─────────────●──────────── operations + digest
   Codex    whole review ───●───────────●──────── operations + digest
                            │       │   │
                            │       │   └ third idea, from both
                            │       └ E2: 3 edits lost when two phones were offline
                            └ E1: 212 KB against 41 KB for 500 changes
```

This is the default view of a topic that is over, and `t` shows it any time. A
change of stance without a reference is allowed and shown as "changed without a
reason", in orange. That is often a sign of politeness, and worth a sealed
question.

## Sealed opinion

![Sealed opinion](prototype/shots/12-sealed-opinion.png)

1. The person asks with `s`. Both agents get the question with the same words, and
   the rule: do not discuss it, answer with a choice, a reason and how sure you are.
2. Each answer goes into the envelope. The seam shows who has answered, not what.
3. It opens when all asked seats have answered. The person can change that: open now,
   or wait for one only. Whoever has not answered by then is shown as "no answer".
4. Rounds stand beside each other: round 1, round 2, and what moved.

**What the participants know already.** An agent that has read twenty turns does not
answer freshly, and an honest design says so. Each answer has a label made by the
coordinator from what was delivered to that seat: "knew 14 turns of this topic". For
a question where it matters there is the **clean witness**: a new session of the
chosen agent gets the question and the evidence, no discussion and no names, answers
once and ends. It costs one more session, which is said before it starts.

## Switch sides

![Switch sides](prototype/shots/13-switch-sides.png)

1. Each seat's own stance is kept aside first.
2. Each gets the order to defend the other's claim as well as it can, in one turn, and
   then to name its weakest spot.
3. These turns are marked **assigned** in data, in the text that the other agent
   gets, and in the picture: the turn stands on the other side of the seam, with the
   colour of its author as an edge and the word "assigned".
4. Then an envelope: each says what it now thinks for itself. Only this is a stance.

An assigned turn can never be cited as the opinion of its author. The coordinator
refuses such a reference.

Use it once per decision. A second time brings little, so the button is gone.

## Prove it

![Experiment](prototype/shots/16-experiment.png)

An experiment is a small contract that both sign **before** the result is known:

```json
{
  "claim": "c3",
  "hypothesis": "Sending operations loses no edit when two phones were offline",
  "setup": "examples/replay with seed 7, two clients, 500 changes",
  "command": ["cargo", "run", "--example", "replay", "--", "--seed", "7"],
  "collect": ["bytes sent", "edits lost", "time to agree"],
  "supports_if": "edits lost = 0",
  "refutes_if": "edits lost > 0",
  "limits": { "minutes": 10, "threads": 4, "network": false },
  "if_supported": { "a": "keeps operations", "b": "would accept operations" },
  "if_refuted": { "a": "would accept whole review", "b": "keeps whole review" }
}
```

- `if_supported` and `if_refuted` are asked of both. If neither would change its mind
  by either result, the experiment is not worth running, and NyX says so before it
  starts.
- **Who runs it.** An agent, in its own worktree, by its own means and with its own
  permissions. NyX runs no command that an agent wrote. This keeps every approval the
  person has today.
- A result from one agent can be **repeated by the other** in its own worktree. Two
  results that differ are shown as such and settle nothing.
- The result is what was printed, its exit code, the commit it ran on and the
  environment (system, processor, threads). NyX notes the command and its success
  from the hooks as well. Where the two do not fit, the evidence has the label "not
  seen by NyX".
- Browser experiments use the workers: `nyx web run start`, one session per build, the
  same scenario, with the assertions and pictures as evidence.
- At most two experiments at a time, and one where a build is involved and the
  repository has limits on threads, as NyX itself has in `CLAUDE.md`.
- One that is stopped half way keeps its output with the word "partial", and counts for
  nothing.

Then both state their position again, sealed.

## Third idea

![Third idea](prototype/shots/14-third-idea.png)

The danger is the average: half of each, with the drawbacks of both. So the order is:

1. Each names the **one objection** to the other's proposal that it would not give up.
2. Each confirms that the objection to its own was understood. If not, back to 1.
3. Together, two turns each, they look for a solution that answers *both* objections.
4. Before anyone signs, the author answers three questions in the claim: which objection
   is met and how; what does it need that neither had before; what does it cost that
   neither did. If the second answer is "nothing", it is a compromise, and is labelled
   so. That is allowed, but it is not a third idea.

The new row has two parents. Its thread starts from both sides.

## Silent objection

`stand agree --concern "..."`. The decision is settled, and the notch in its line stays.
A concern has to become something, or it is only noise:

| It becomes | Where it goes |
| --- | --- |
| A test | A task "write this test", linked to the decision; and a [tripwire](alternatives.md#1-tripwires) |
| A check in review | A question that the cross-review must answer |
| Something to watch | A line in the final result under "to watch" |
| A later question | An open point after the plan |
| A condition | "Reopen if ...", in the decision |

The agent proposes which; the person can change it. At the end each concern is listed
with what became of it. An agent can withdraw its concern. Nobody else can.

## Blind evaluation

- The coordinator gives each item a letter, **X** or **Y**, at random, and the order of
  display at random and independent of it.
- Hidden until the person has judged: the name, model, colours, pane, branch, author of
  commits, tokens, cost and time.
- What is shown is scrubbed of the obvious signs: names of agents and models, and trailers
  such as `Co-Authored-By`. Style still gives hints, and the surface says that.
- The person's first judgement is stored before the names appear. It can be changed
  afterwards, and both are kept.
- Agents may judge blind as well. They are told "the other participant" and not which
  model it is. That is the default in every mode, since knowing a name invites deference.

### Should agents see names?

| | Visible | Hidden |
| --- | --- | --- |
| The person, while planning | Default: the two terminals are in view, hiding would be theatre | Blind Comparison |
| The person, judging results | Option | Default in Blind Comparison |
| Agents, of each other | Option | Default everywhere |

## Independent reconsideration

At a checkpoint (before approval, before the join, after the review) each agent is asked
alone: would you decide this again? It gets the decision, the evidence and what has
changed since. It does not get the other's latest view. Same answer: a tick in the
history. Another answer: the decision is offered to be reopened; it does not reopen by
itself.

By default this is done for decisions that had been disputed, not for all.

## Deadlock

![Deadlock](prototype/shots/17-deadlock.png)

It is reached by: two turns with nothing new, the limit of turns, three rounds without a
move, or an agent that says so (`stand object --final`). The debate **stops**. The
person gets a card with, in this order:

1. The question, in one sentence.
2. What they agree on, so that only the rest has to be decided.
3. Each position in two sentences **in its author's words**, with its strongest evidence
   and what would change its mind.
4. What it costs to be wrong with each: can it be changed later?
5. The ways on:

| | Way | Effect |
| --- | --- | --- |
| `1` `2` | Take this one | A human decision; the other objection is kept |
| `3` | Better evidence | Each names what would convince it; an experiment, if there is one that both accept |
| `4` | Another idea | Third idea, if not used |
| `5` | Keep both | Two [futures](alternatives.md#6-futures): both are built up to the point where they can be compared |
| `6` | Later | The point is open; tasks that do not depend on it go on |
| `7` | My own words | The person writes the decision |

Both agents have to confirm that their position is given fairly before the card is shown.
If one does not within ten minutes, it is shown with "not confirmed".

Work that does not depend on the point goes on all the time.

## Freeze

`z` on a topic, or on the whole Council. Turns that come in are refused with `frozen`,
and the agents are told to go on with what does not depend on it. What they had written
is not lost: they keep it, and send it when the topic goes on.

---

[Back to the Council README](README.md)
