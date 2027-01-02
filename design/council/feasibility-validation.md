# Feasibility validation

What was tried, with what, and what it changed. **Source of truth for V1 to V8.**

## The lab

On 2 January 2027 the real programs, **Claude Code 2.1.358** and **Codex 0.180.0** from npm, were run against a stand-in
model: a small server on `127.0.0.1` that does what the prompt says and writes down every request. So what a client hands to a model
can be read word for word, and nothing depends on how a model feels that day.

| | |
| --- | --- |
| Isolated | A home folder of its own, an empty environment, made-up keys. No login, no network, no cost. No file of NyX or of a person was touched |
| Real | Both clients with their terminal surface, hooks, sandbox, background server, resume |
| **Not** real | The model. Whether a model *follows* a notice was not tried. The system was **Linux**, not macOS. NyX itself was not running |

The parts are in [feasibility/](feasibility/): `mock.py` (the model), `mcp.py` (a tool server), `hook.sh`, `wake.sh`. They are for repeating this on a Mac,
with `LAB` set to an empty folder, and are no part of NyX. `commit.sh` needs only Git.

## Results

**Tried** means seen in the lab. **Read** means from documentation or source. **Open** means neither.

| | Assumption of the first design | Result | How |
| --- | --- | --- | --- |
| V1 | A notice after a tool reaches the model | **True, technically, in both.** Codex gets it with the role `developer`, Claude Code as a system message. That an agent acts on it: **open** | Tried |
| V2 | A waiting hook wakes Claude Code at rest | **True.** Woken after 66 s, text that stood half typed in the prompt was untouched. Hours and a sleeping Mac: **open** | Tried |
| V3 | `nyx council wait` may run 90 s in both | **False for Codex**: a command gives control back after at most 30 s, also when more is asked for. Claude Code: 150 s passed, if the call names a longer limit | Tried |
| V4 | Codex's sandbox lets `nyx` reach the socket | **False** in `workspace-write`: "Operation not permitted". True with `network_access = true` | Tried, Linux |
| V5 | A session comes back in a worktree with the same id | **True for both.** `/clear` in Claude Code gives a new id | Tried |
| V6 | Settings close the messages between two Claudes | **True.** Without them a message got through at once. With `crossSessionInbound: refuse` it was not delivered | Tried |
| V7 | A refused read does not upset the client | **True.** The reason reaches the model in both; the turn goes on | Tried |
| V8 | Notes are not shared between worktrees | **False for Claude Code**: a session in a linked worktree was given the memory folder of the main one. Codex: **open** | Tried |

## What nobody had asked

These came up on the way, and matter more than the eight.

1. **`codex queue` exists.** `codex queue --thread ID --message TEXT` is in the [list of stable commands](https://learn.chatgpt.com/docs/developer-commands?surface=cli).
   Tried: it starts a turn in a session at rest; waits for the end of a turn that runs; waits while a question for permission is open; leaves half typed text alone.
   The first design said that Codex cannot be woken without typing. **That was wrong.**
2. **It also wakes a session that nobody sees.** After its terminal was closed, a queued message still ran a turn in the background server. So NyX has to check that
   the session is on the screen of its pane before it queues anything.
3. **Who a Codex is cannot be told by its process or its environment.** Two sessions in two terminals, one background server: the tools of the second had `NYX_PANE` and all
   variables of the *first*, and their chain of processes led to the first as well. The identity check of the first design would have taken one for the other.
4. **A tool server knows who calls.** Codex starts one for each session, outside the sandbox, and puts `threadId` and `callId` into each call itself; the model does not write them. A call may take
   long: 150 s passed with `tool_timeout_sec = 600`. NyX already has such a server, for the status line (`nyx codex-statusline`).
5. **Codex asks before it calls a tool server,** unless the person sets `approval_mode = "approve"` for that tool.
6. **Codex cannot commit** in `workspace-write`, neither in a repository nor in a worktree: the Git folder is read only for its commands.
7. **Waiting hooks pile up.** Each end of a turn starts another one. After eleven turns eleven processes waited, and they outlived the closed terminal.
8. **The two can also queue for each other.** From inside the sandbox `codex queue` failed. Without a sandbox nothing would stop it.
9. **Claude Code tells its model who is not speaking**: with a wake comes the note that no person wrote this and that it is no approval.

## The commit for a seat

Tried on 2 January 2027 with Git 2.43.0 on Linux, by [feasibility/commit.sh](feasibility/commit.sh), in a repository made for it. It has the [steps of the design](implementation-workflow.md#a-commit-for-a-seat), with other work staged and not staged around it. All 11 checks held:

| | |
| --- | --- |
| In the commit | Only the approved paths, with the contents at the time of the approval; of a file with two hands only the approved lines; a removed file and a name with a space |
| Left as it was | What was staged, also in the same file; what was not; every file of the folder, byte for byte |
| Hooks | `pre-commit` ran and saw only the approved paths. One that changed the contents: nothing was committed, the branch stayed |
| Refused | Another parent than the approved one |

**Open**: signing, LFS, submodules, `commit-msg` hooks, the Git of macOS.

## What it changed

| Found | Decision |
| --- | --- |
| 1, 2 | Codex is woken with `codex queue`. Nothing is typed into a terminal ([agent integration](agent-integration.md#waking)) |
| 3, 4, 5 | Codex speaks to a Council through the tool server that NyX has, Claude Code through the command ([identity](participant-identity.md)) |
| V3 | Agents end their turn and are woken. `wait` is for short exchanges only |
| 6 | NyX makes the commits of a seat that cannot, as part of the approved plan ([workflow](implementation-workflow.md#commits)) |
| 7 | One waiting hook for each session; a new one ends the last; it ends with its parent |
| V8 | Named in the list of leaks for two Claudes |

## Still open

| | To be tried | Who or what it needs |
| --- | --- | --- |
| O1 | All of the table above on macOS, whose sandbox is another one | A Mac, 1 day, the same scripts |
| O2 | Do real models fetch their inbox after a notice? 20 sessions of each | Logins of the person, some tokens |
| O3 | A hook that waits for hours, over sleep and a change of network | A Mac overnight |
| O4 | Do models write good claims and honest maps? 10 real objectives | As O2 |
| O5 | Does Codex share notes between worktrees? | A session with its memory turned on |
| O6 | The flicker of the one resize, in both clients | A build of NyX |

These are [milestone 0](implementation-plan.md#milestones). None was claimed as done anywhere else in this package.

## Milestone 0, on a Mac

Tried on 2 January 2027 on macOS (Darwin 25.6) with the same two versions, Git 2.53.0 and git-lfs 3.7.1: the rows above with the played model, and 12 short sessions of each client with real models. All of it, with the JSON of each hook, the settings that work and the process chains, is in [feasibility/macos-results.md](feasibility/macos-results.md).

| | Result |
| --- | --- |
| O1 | V1 to V8 and the findings 1 to 9 hold on macOS, with the differences below. The tool server of Codex runs outside the sandbox, reaches the socket and gets `_meta.threadId`; `approval_mode = "approve"` stops the question |
| O2 | 19 of 19 bells were followed by a fetch of the inbox (Claude Code 10, Codex 9; in 4 of Codex the model had said before that it would look). A small sample: 20 sessions of each are still to be done |
| O3 | **Open.** 10 minutes worked, half typed text stayed. Hours, sleep and a change of network need a night |
| O4 | 4 of 4 proposals had the form, and every file and line they named exists. Two objectives only; maps were not tried |
| O5 | The memory of Codex is off by default. When it is on, sessions in two worktrees read the same folder, so it is in the list of leaks |
| O6 | **Open** until the seam is seen in a build |

| Found on the Mac | Decision |
| --- | --- |
| Codex without its background server takes a queued message only after 6.6 to 10 s | The wait for `UserPromptSubmit` before way 3 is 20 s |
| A subagent of Codex has the `sessionId` of its parent and a `threadId` of its own | A seat of Codex is bound by `threadId` only |
| A subagent of Claude Code has the process chain and the environment of the main session; only `agent_id` in its hook events tells it apart, and the main `Stop` comes while it works | `not_you` rests on `agent_id`. A request that comes while a subagent has a tool open and cannot be told apart is taken as the subagent's for what binds |
| A wake of Claude Code also gives `UserPromptSubmit`, with a prompt that begins with `<task-notification>` | It does not count as the person typing, and does not end the waiting hook's successor |
| A queued sentence reaches Codex as a plain message of the user; its calls carry `turn_trigger: "queue"` | The brief says that sentences beginning with `NyX Council:` come from NyX and approve nothing |
| `git commit-tree` ignores `commit.gpgsign`; with `-S` a missing or locked key ends with 1 and no commit | The commit for a seat reads the setting and passes `-S`; a failure is a refusal and nothing is changed |
| `SessionStart` of Codex comes only with the first prompt | The thread of a new session is known from its status line |
| Models join commands, try `--help`, a bare `say`, `read d3@1#…` | Each is answered with the right form, and an answered item leaves the inbox |

---

[Back to the Council README](README.md)
