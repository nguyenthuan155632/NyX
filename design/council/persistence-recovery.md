# Persistence and recovery

## On disk

```text
~/Library/Application Support/Nyx/councils/
  index.json                    one line for each: id, title, state, folder, last change
  cn_7kq2mzpd/
    log.jsonl                   every event, one in a line; only ever added to
    state.json                  the fold up to seq N, to open it quickly
    sealed/e1-a.json            what is in an envelope that is not open
    things/<sha256>             evidence, pictures, logs
    lock                        held by the running NyX
```

- Folder mode 0700, files 0600.
- It is the same folder as `session.toml`, `recent.json` and the GitHub cache today.
- `log.jsonl` is the truth. `state.json` can be deleted at any time.
- A line is `crc32 SPACE json`. So a half written one is seen.
- `things` are named by content: the same picture is there once, and the log stays small.

`projects/` beside `councils/` has the [lasting decisions](council-memory.md).

## Order of writing

What `ok` means is said [once](delivery-guarantees.md#what-ok-means): on the disk, kept. For that the order is always the same:

```mermaid
sequenceDiagram
    participant E as event loop
    participant W as writer
    participant D as disk
    participant X as outside: Git, agents, phone
    E->>E: decide(act): events, or a refusal
    E->>W: bodies, events
    W->>D: 1. each body: new file, sync, rename to its hash, sync of the folder
    W->>D: 2. lines of the log, sync
    W-->>E: written
    E->>E: 3. apply
    E-->>X: 4. answer ok
    E->>X: 5. effects: bells, drawing, phone, Git
```

- **Body before event.** An event never names something that is not there.
- **Event before answer.** So `ok` can be relied on.
- **Answer before effect.** An effect that fails is an event of its own.
- **Effects outside are written twice**: `join_began` with what should come out (branches, both commits, the tree as it is), then Git, then `join_ended` with what did. So after a crash it can be told what happened, by looking.
- Events that come within 10 ms share one sync. Only the writer thread waits for the disk, never a frame.
- `state.json` is written to a new file and renamed, every 200 events. It has the number and the checksum of the last event in it.

## Starting

```mermaid
flowchart TD
    A[NyX starts] --> B{index.json there?}
    B -- no --> Z[Nothing is loaded]
    B -- yes, after the first frame --> C{One that was not closed?}
    C -- no --> Z
    C -- yes --> D[Chip: Council interrupted]
    D -- the person opens it, or its tab comes into view --> E[Read state.json, then the rest of the log]
    E --> F{Line damaged?}
    F -- the last one --> G[Cut it off. It was never answered with ok]
    F -- in the middle --> H[Read only, up to there. Copy kept as log.damaged]
    F -- no --> I[Look at the world: panes, sessions, worktrees, Git]
    G --> I
    I --> J[What does not fit is shown, one line each]
    J --> K[Paused until the person goes on]
```

Nothing starts again by itself. An agent that goes on working while nobody looks, after a crash, is the last thing a person
wants.

## After a restart

![Interrupted and recovered](prototype/shots/23-recovered.png)

NyX restores shells, not programs. So both agents are gone after a quit of NyX. For each seat it offers:

| | Command | Good when |
| --- | --- | --- |
| **The same session** | `claude --resume ID` / `codex resume ID`, in the folder it had | The normal case. It knows everything |
| **A new one with the brief** | As a new session | The session cannot be found, or its context was nearly full |
| **Leave it empty** | | The person wants to read only |

A button starts the command as the program of a new pane, in place of the restored shell, as an editor is started today (`spawn_pane_at` in `src/app/opening.rs`). Or the person copies it into the shell. Nothing is typed.
NyX finds the pane by folder and place in the tree, since pane numbers are new.

Both clients bring a session back with the same id, also in a worktree (tried). When an agent is back it gets `brief`. It tells it what was settled, what it had signed, what was open, and what had been
in its worktree.

If only NyX crashed and an agent was in the middle of a turn, its terminal is gone as well, and with it the process. What it had
changed is in the worktree. The surface says: "Claude Code had 3 files changed that are not committed."

## One agent ends

1. The process ends or `SessionEnd` comes. The seat is *gone*.
2. Its stances stay. Its open turn is taken back, and the one who waits is told.
3. Topics that need it rest. Tasks of the other go on, unless they need it.
4. The seam shows its thread as ended. The surface offers *resume*, *replace*, *go on alone*.
5. On alone, nothing can be "agreed" that was open. The person rules, or it stays open.

## Broken off at each point

| | Left behind | Found by | What happens |
| --- | --- | --- | --- |
| 1 | A sealed body without its event | A file in `sealed/` or `things/` that no event names | The agent never got `ok`. The file is removed after 24 h. It sends again, with the same `op` |
| 2 | An event whose body is missing | Cannot come from a crash, as the body is first. So someone deleted it, or the disk is damaged | The event counts, the body shows "missing". A sealed answer without a body: its seat is asked to send it again, with the same hash, or the envelope opens without it, by the person |
| 3 | Git did it, NyX did not write so | `join_began` without `join_ended` | Look: does the branch have a merge of exactly the two commits? Then `join_ended` is written now, marked "found". `MERGE_HEAD`? Broken off, offered again. Neither? It never began |
| 3b | A commit for a seat was begun | `commit_began` without `commit_ended` | Is the branch at the parent? It never was made. At a commit with the approved tree? Written now, marked "found". The index is then brought up to date for these paths |
| 4 | A plan was approved while an agent ended | Nothing is broken | The approval holds. The tasks of that seat are "ready, nobody there" |
| 5 | An operation comes again after the restart | Its id is in the log | The answer of then. [Details](delivery-guarantees.md#how-long) |
| 6 | A worktree was changed by someone else | Commits nobody told of, other files than at the last look | Shown: "3 commits by you in the folder of Codex". Counted in, or left. The approval is compared again before joining |
| 7 | An old `state.json` and a longer log | Its number is lower than the last of the log | The rest is applied. If its checksum does not fit the event it names, it is thrown away and the log read from the start |
| 8 | The last line is cut | Its checksum | Cut off. It was never answered |
| 9 | A line in the middle is damaged | Its checksum | Read up to there, **read only**. The whole file is copied to `log.damaged`. "Go on from here" makes a new Council from that state, by the person |
| 10 | `state.json` damaged | Its checksum | Thrown away |
| 11 | Disk full, no right to write | The writer | The act gets `cannot_save`. The Council pauses, in red. Nothing was applied |
| 12 | Power gone during a sync | 8, or nothing | Nothing that had `ok` is lost, as far as the drive does what it is told |
| 13 | The phone lost the link after a tap | The phone has the `op` | [It asks first](approval-revisions.md#two-at-once) |
| 14 | NyX killed between 3 and 5: bells were not rung | `rung` is in the log, the item was never delivered | It counts as rung. Rung again after the person goes on, and counted again |
| 15 | The target moved while NyX was not running | `ground` in the log and the ref differ | [Looked at](approval-revisions.md#when-git-moves) before anything goes on |

Each row is a test that breaks it on purpose ([testing](testing-strategy.md#failure-on-purpose)).

## When the state does not fit the world

| Found | Said | Offered |
| --- | --- | --- |
| Worktree gone | "The folder of Codex's work is gone. Its branch has 4 commits." | Make it again |
| Branch gone | "The branch is gone. Its last commit was 9f2c…, and is still there." | Branch again at that commit |
| Commits not in the log | "2 commits that the Council has not seen." | Count them in |
| Repository moved | "Not found at ~/code/nyx." | Choose the folder |
| The same Council open in another NyX | `lock` with its process. If that is gone the lock is taken over | Read only |
| Log of a newer version | "Made by a newer NyX." | Read only |
| Disk full | See [the surface](interaction-design.md#empty-loading-wrong) | Goes on when there is room |

## What is kept, and for how long

| | Kept | Deleted |
| --- | --- | --- |
| Open Council | Until it is closed | |
| Talk, notes and evidence of a closed one | `keep_days`, 90 by default. [Approved decisions stay](council-memory.md) | Then, at the next time one is opened, not by a timer |
| Worktree | Until the person removes it | NyX removes one only when it is clean and its commits are in another branch; else it says what would be lost |
| Branches `council/...` | Until the person removes them | Offered together with the worktree |
| Evidence over 20 MB | Named, not copied | |
| A single text with a secret in it | | `Remove from the record`: the text is overwritten in the log by a note with its hash, in `things` as well. What an agent has read already, it has read |
| All of one | | `Delete Council`, asks once |

Limits: 200 MB for each Council, 2 GB for all; the person is asked before the oldest closed ones go.

## Export

`nyx council export cn_… --to docs/decisions/` writes one Markdown file: objective, decisions with reasons, evidence in short, open
concerns. No names of models unless asked for, no talk, no absolute paths. It is a normal file in the repository; whether it is
committed is up to the person.

A single decision can be exported as an [ADR](council-memory.md#adrs).

---

[Back to the Council README](README.md)
