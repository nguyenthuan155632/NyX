# Product vision

Council lets two coding agents work on one problem as colleagues do: each
thinks alone first, then they compare, argue about what they see differently,
test what can be tested, and build. The person directs, takes part, and has the
last word.

## The one rule

> Agents think independently, collaborate on purpose, and go back to
> independent work whenever that is better. The person decides what crosses the
> boundary between them.

Every part of the design is checked against this rule. Where a feature would
make agents talk more without making the result better, it was cut or given a
stop (see [alternatives](alternatives.md)).

## Why two agents, and why alone first

Two agents that talk from the start are close to one agent that costs twice as
much. Published work on debate between language models points the same way:

- [Wynn and others, 2025](https://arxiv.org/html/2509.05396v2) measured debates
  that ended with a worse answer than one model alone, and more so when a weaker
  model joined a stronger one or when the debate went on for longer.
- [A 2026 study of debate against simpler
  setups](https://arxiv.org/html/2605.00914) names three ways it fails, among them taking over the answer of the
  majority without checking it.
- [Another from 2026](https://arxiv.org/pdf/2609.38324) finds that how much a
  discussion gains depends on whether those who disagree say so.

These studies are mostly about questions with a known answer, not about
software design, so they are a reason for caution and not a proof. They lead to
four choices that run through the design:

| What can go wrong | What Council does |
| --- | --- |
| The first answer pulls the second along | Proposals are sealed until both are in |
| Long debates drift | A debate needs something new in every turn, or it ends |
| Agents agree to be polite | Agreement is a signature under an exact text, and a concern can be kept without blocking |
| The louder agent wins | A change of mind has to name the evidence that caused it |

## Who it is for

A developer who already runs Claude Code and Codex in two NyX panes, carries
text from one to the other by hand, and is the only one who remembers why
something was decided. Council does the carrying and the remembering. It does not
do the deciding.

## Two ways to begin

"How should we redesign our synchronization?" and "What interesting things could we
build into NyX next?" are both a whole Council. The first thinks alone, compares and
decides. The second talks, and becomes as structured as the person wants it, when they
want it: a thought is made a point, a point is settled, a settled point is built.
Nobody has to fill in a form to have an idea.

Each agent keeps its own manner. NyX gives rules for what counts, and none for how to
sound.

## What it feels like

- **Nothing to see until there is something to see.** While the agents work
  alone, Council is a line 14 points wide between two terminals.
- **The line is the plan.** Two threads run down it, one per agent. Where they
  agree the threads run as one. Where they do not, they part. One look tells how
  much is open.
- **Read the disagreement, not the conversation.** NyX leads the person to the
  points that are open and to the moments in which a mind changed.
- **The terminals stay what they are.** Both agents keep their own sessions,
  tools, permissions and looks. A person can type to either at any time.

## What only NyX can do

| NyX owns | So Council can |
| --- | --- |
| Both terminals | Show, for a disputed claim, the place in *both* terminals where it came from |
| The hooks of both agents | Tell an agent of news at the boundary between two tools, not in the middle of a thought |
| Every command an agent runs, as its hooks report it | Notice that a test failed on which a decision rests, without running anything |
| The browser and its workers | Put two implementations through the same clicks and compare what is seen |
| The Git panel and the reviews | Lead from a changed line back to the decision that wanted it |
| The phone | Bring the one question that needs a person to where the person is |
| A log of all of it | Go back to any moment, and try another way from there |
| The history of the project | Say "this was decided in July, and why" |

## What Council is not

- Not a third model. NyX decides nothing about meaning; the agents do, and sign
  for it.
- Not a chat that never ends. Agents may simply [talk](conversation.md), and it
  rests after a few turns when nobody says something. What is to be *decided* is
  discussed point by point.
- Not a way around permissions. An agent in a Council may do exactly what it may
  do without one.
- Not a service. Nothing leaves the Mac but what the agents and the paired phone
  send already.

## How we know that it works

To be measured with real use; none of this has been measured yet.

| Question | Sign |
| --- | --- |
| Does the person read less? | Share of turns opened by the person before they decide. Aim: under a quarter |
| Is the independence worth its price? | How often the two proposals differ in a point that the person then decides |
| Do debates end? | Share of topics that end by agreement, evidence or a request to the person, and not by the limit |
| Does it hold? | Decisions reopened after the build began, and what reopened them |

---

[Back to the Council README](README.md)
