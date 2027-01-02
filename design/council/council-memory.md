# Council memory

What a project decided, when the talk is long gone. **Source of truth for lasting decisions, retention and retrieval.**

![Memory](prototype/shots/live-memory.png)

## Two lives

| | Lives | Where |
| --- | --- | --- |
| Talk, private notes | `keep_days`, 90 by default, after the Council was closed | The Council |
| Experiments, large evidence | The same, or until 200 MB for each Council | The Council |
| **Approved decisions** | As long as the project | The memory |
| Rejected alternatives, each in a sentence, with why | With their decision | The memory |
| Open concerns and objections | Until settled or archived by the person | The memory |
| Evidence, in short: what was measured, result, commit, command | With the decision | The memory |
| Who signed, who objected, who ruled | With the decision | The memory |

A decision goes there when the **person approved it and the work was landed or the Council closed**. Not before: a plan that was given up is no knowledge. At the closing the person sees the list and can take single ones out. Private notes never go there.

## A record

```rust
pub struct Remembered {
    pub id: MemId,                    // m1, for the project
    pub title: String,
    pub wording: String,
    pub why: String,
    pub rejected: Vec<(String, String)>,      // what, why not
    pub stances: Vec<(String, Say, Option<String>)>,   // program, what it said, concern
    pub ruling: Ruling,
    pub evidence: Vec<Short>,
    pub files: Vec<PathBuf>,          // from contracts, areas and cited lines
    pub words: Vec<String>,           // given by the agents, at most 12, seen by the person
    pub reopen_if: Vec<Watch>,        // tripwires
    pub state: MemState,              // Stands, Challenged(council), Replaced(by), Archived
    pub from: (CouncilId, DecisionId, Hash),
    pub at: Millis,
}
```

On disk: `~/Library/Application Support/Nyx/projects/<key>/decisions.jsonl`, added to like a log. A later line with the same `id` replaces the earlier. 1,000 decisions are about 1.5 MB.

## Which project

The key has to be the same in every worktree, after a move, and on a second clone:

1. The root commit, by `git rev-list --max-parents=0 HEAD`. Of several, the smallest. Worktrees share it, as they share the history.
2. In a shallow clone there is none to trust. Then the address of `origin`, without user, `.git` and protocol.
3. Else the path of the common Git folder (`--git-common-dir`, as [src/git.rs](../../src/git.rs) asks for it today).

`names.json` beside it has all keys that were seen for this project, with the last path. A fork has the same root commit: when the address of `origin` differs, the person is asked once if it is the same project. Two projects can be joined and parted in the memory. Nothing is written into the repository.

## Finding

No index, no model, no service, nothing in the background. The file is read when it is asked for, and searched from top to bottom. Points are added for each record:

| | Points |
| --- | --- |
| A file of the question is a file of the record | 4 |
| One is in a folder of the other | 2 |
| A word of the question is one of `words` | 3 |
| … is in the title | 2 |
| … is in the wording or a rejected alternative | 1 |

Words are made small, cut at `-`, `_`, `::` and changes of case, without endings `s`, `ing`, `ed`; 60 very common ones do not count. Under 3 points nothing is offered. Of the same points the newer comes first. At most three are offered at once, and each says why: "found by *polling*, src/app.rs".

It is simple on purpose. It will miss "ask every second" when the record only says "timer". So the agents give `words` with synonyms when a decision is kept, and a rejected alternative is searched too: that is where "Poll every 500 ms" stands.

## When it speaks up

| Moment | To whom |
| --- | --- |
| The person starts a Council | The person: "3 earlier decisions touch this. Look?" |
| A point is raised, a claim is published, a contract gets a file | The person. The agents that may read it, after the reveal |
| An agent asks: `nyx council recall "polling" --file src/app.rs` | That agent, [if it may](#who-may-read-it) |
| The same outside a Council, from any agent in a pane of this project | The same, read only |
| A diff in the Git panel touches a file of a record | Nobody by itself. `g w` shows it |

### Who may read it

What an agent reads goes to the company of its model. Old decisions were made before anyone asked about that, maybe with only one company at the table. So an agent, in a Council or outside, reads the memory only if the person said yes to **both**:

| | Asked | Default |
| --- | --- | --- |
| **The project**: may agents read what this project decided? | Once for each project, at the first `recall` or in *Memory* | No |
| **The company**: may Anthropic get it? May OpenAI? | Each by itself, for this project | No |

```rust
pub struct Grant { pub project: ProjectKey, pub provider: Provider, pub by: Person, pub at: Millis }   // in projects/<key>/grants.json
pub fn may_recall(project: bool, provider: bool, known: Sure, sealed: bool) -> bool { project && provider && known.is_sure() && !sealed }
```

- One without the other is a no. The refusal is `not_allowed`, and tells the agent neither which of them is missing nor whether there is a memory.
- The company is that of the **model that answers**, as far as NyX knows it. If it does not (another address is set for the client), the answer is no.
- The ticks are in *Memory*, for each project, and are taken back there. What was read, was read; the list says which agent read which record, and when.
- An agent known [by its own word only](participant-identity.md#what-it-may-read) gets nothing, and no subagent does.
- The box about sharing in the start of a Council is about what is said **in it**. It does not stand for this one.
- The person may hand a single decision to both in a Council with *Keep it, tell both*. That is their own message.
- A clone or a fork that NyX [asks about](#which-project) has no consent before the answer.

![Who may read the memory](prototype/shots/live-grant.png)

### Not while they think alone

A memory says what was right last time, and that is the strongest way to spoil an independent view. So while an envelope of proposals is closed, `recall` is refused with `sealed`, and nothing is offered. The **person** is told how many were found, and may say "give it to both". After the reveal they are shown to the person beside the plan: "This was decided before, differently."

An agent can read an ADR in the repository at any time. NyX does not hide files. The start offers to name those files in the brief as "not to be read yet".

## Using one again, or not

| | What happens |
| --- | --- |
| **Keep it** | It is a settled row in the plan, with "from 3 July". The agents are told, as it is the person who says it, and need not sign. They may object |
| **Challenge it** | It is a *disputed* row. The old reason and evidence are on the table, and what has changed since in its files. The record stands until a new approval replaces it |
| **Replaced** | The old one is kept, `Replaced(by)`, and found only with "also replaced ones" |
| **Archive** | By the person. Not offered any more |

A record whose files are gone, or that had its tripwire, says so, and is offered last.

## ADRs

`x` on a record writes `docs/decisions/0007-avoid-background-polling.md`, or where the project has such a folder: number, title, status, date, decision, why, also considered, objections. No names of models, no costs, no paths outside the repository. It is a normal file in the tree of the person, not committed by NyX. If the file is changed by hand later, the memory says "the file says something else" and shows both; it takes nothing from it by itself.

## Privacy and deletion

- The memory is on this Mac. The phone can read it while it is connected, as it can read a Council.
- **What agents read goes to their companies**, also from the memory. So it needs [two consents](#who-may-read-it), and has none at first.
- *Forget this decision* overwrites the line on the disk, and every earlier one with its id, in a new file that takes the place of the old. *Forget the project* deletes the folder. Exported files are named, and left.
- Evidence that ran out: the short form stays, and says "the whole output was deleted on 1 October".
- A Council can be deleted without its decisions, and the other way round. The question says which.

## Why not …

| | |
| --- | --- |
| a file in the repository for everything | It would be in every diff, and private things would end up in Git. The export is for what should be there |
| a search by meaning | Needs a model that is always there, or a service. First it has to be seen how much the simple way misses ([open question 12](open-questions.md)) |
| the memory of the agents themselves | Each has only its own, and it cannot be challenged, dated or taken back |

---

[Back to the Council README](README.md)
