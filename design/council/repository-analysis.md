# Repository analysis

What NyX has today, what Council can stand on, and what is missing. Read at
commit `6f00d2c` (2 January 2027). The first design was made at `85e4d4b`; what
came since is in [section 7](#7-what-changed-since-the-first-design). Paths are from the root of the repository.
NyX was not run, as there is no Mac here. The two clients were, in a
[lab](feasibility-validation.md).

## 1. What NyX has, and Council uses as it is

| Capability | Where | What Council takes from it |
| --- | --- | --- |
| Panes in a tree of splits | `Tree`, `Divider` in [src/panes.rs](../../src/panes.rs) | The divider between two participants is found by its `path` |
| Opening and closing panes | `App::split`, `start_pane` in [src/app/opening.rs](../../src/app/opening.rs), `Teardown::close` in [src/app/teardown.rs](../../src/app/teardown.rs) | Fresh participants; the end of one |
| Which agent a pane has | `Agents`, `Known` in [src/agents.rs](../../src/agents.rs) | Session id, state, model, mode, folder |
| What an agent does | `HookEvent`, `Kind` in [crates/nyx-agents/src/hook.rs](../../crates/nyx-agents/src/hook.rs) | `ToolStarting`, `ToolDone`, `TurnEnded`, `PermissionAsked`, `SessionStart` |
| Who sent a request, for Claude Code | `From::runs` in [src/instance/agent.rs](../../src/instance/agent.rs) | The sender is an ancestor or child of the agent of the pane, checked by process |
| Typing to an agent without harm. **Council does not use it** | `deliver`, `destination::recheck` in [src/app/pilot/delivery.rs](../../src/app/pilot/delivery.rs) and [src/pilot/destination.rs](../../src/pilot/destination.rs); `Typed` in [src/remote/typed.rs](../../src/remote/typed.rs) | Nothing: NyX types nothing for a Council |
| Starting an agent with settings | `like` in [crates/nyx-agents/src/start.rs](../../crates/nyx-agents/src/start.rs), `spawn_pane_at` in [src/app/opening.rs](../../src/app/opening.rs) | Fresh participants, started as the program of a pane with the first prompt as an argument. `first` in [src/remote/first.rs](../../src/remote/first.rs) types it, and is not used |
| Pointing at things | `Pilot`, `Target` in [src/pilot.rs](../../src/pilot.rs) | References to terminal output, lines, diffs and page elements |
| Voice | [crates/nyx-voice](../../crates/nyx-voice), [src/app](../../src/app) | Talking into the field of a topic |
| Reviews | `Service`, `Origin`, `Anchor` in [crates/nyx-review](../../crates/nyx-review) | Cross-review, findings on lines, checks |
| Browser workers | `Swarm` in [src/swarm.rs](../../src/swarm.rs) | The same scenario on two builds |
| Git reads, commits, compare | `Repo` in [crates/nyx-git](../../crates/nyx-git) | Diffs, merge bases, commits that run hooks |
| The phone | `Host` in [crates/nyx-remote/src/server/host.rs](../../crates/nyx-remote/src/server/host.rs), `Topic` in [crates/nyx-remote/src/topic.rs](../../crates/nyx-remote/src/topic.rs) | An encrypted channel with features and "latest only" topics |
| Less motion | `less_motion` in [src/app/native.rs](../../src/app/native.rs) | Animations off |

## 2. What can be extended

| Today | Needs |
| --- | --- |
| `PANE_GAP` is `0.0` ([src/main.rs](../../src/main.rs)) and `layout_without` takes one gap for all splits. The line between panes is a hairline that `pane_chrome` draws inside a pane ([src/ui/overlays.rs](../../src/ui/overlays.rs)) | A gap for one split, by its path |
| A hook prints nothing but a decision on a permission ([src/cli/agent.rs](../../src/cli/agent.rs)) | It may also print a fixed notice for the agent (see [agent integration](agent-integration.md)) |
| The socket answers within 2 s (`ANSWER_WAIT` in [src/instance.rs](../../src/instance.rs)); what takes longer gives a `pending` ticket that the command asks for again | A parked connection that is answered when there is news, so that waiting costs no wake-ups |
| `Origin` of a review is `Agent`, `Import` or `Run` ([crates/nyx-review/src/origin.rs](../../crates/nyx-review/src/origin.rs)) | `Council`, with the task and the decision |
| A phone knows features by name ([crates/nyx-remote/src/wire.rs](../../crates/nyx-remote/src/wire.rs), the list in [src/remote/host.rs](../../src/remote/host.rs)) | `council` |
| Pilot sends its draft to an agent | A topic of a Council as a destination |
| The title bar has chips for Pilot, Web, Git, History, Files, Review and the workers ([src/ui/titlebar.rs](../../src/ui/titlebar.rs)) | One for Council, only while there is one |
| `nyx setup` writes hooks and the status line ([src/setup.rs](../../src/setup.rs)). Skills are linked by hand | For Claude Code one more hook; for Codex two lines that allow the tool |
| `nyx codex-statusline` is a tool server, one for each session of Codex ([src/cli/codex_bar.rs](../../src/cli/codex_bar.rs)). Its only tool does nothing | The tool `council` |
| The limits of both subscriptions are known ([src/remote/usage.rs](../../src/remote/usage.rs)) | Shown in the start with their age; may stop a wake-up, never allow one |

## 3. What is new

- **Worktrees.** NyX can be used inside a linked worktree, but nothing in
  `crates/nyx-git` creates, lists or removes one. This is the largest gap for
  building in parallel.
- **The Council domain**: a crate `nyx-council` with decisions, stances, topics,
  tasks, contracts and policies.
- **A log that survives a restart.** Reviews and browser runs are in memory and
  gone when NyX quits. A Council must not be.
- **The seam**: a surface in the gap between two panes, with four forms.
- **A memory of the project** that outlives a Council, and a key for a project.
- **A binding to sessions.** The number of a pane is new in each run of NyX and is
  not in `session.toml` ([src/session.rs](../../src/session.rs)). A Council has to know its
  participants by the session id of the agent.
- **Bringing an agent back.** NyX restores a shell, not the agent that ran in it.
  Council offers the command that resumes the session.

## 4. What the agent clients do not allow

Read in the documentation of both on 1 January 2027. None of it was tried out.

| | Claude Code | Codex |
| --- | --- | --- |
| News after a tool | `additionalContext` of `PostToolUse` ([hooks](https://code.claude.com/docs/en/hooks)) | The same field ([hooks](https://learn.chatgpt.com/docs/hooks.md)) |
| News at the end of a turn | `Stop` with `decision: "block"`. After eight in a row without a tool Claude Code ends the turn all the same | The same; the reason becomes the next prompt |
| News while it rests | A hook with `asyncRewake` that ends with code 2 | `codex queue` ([commands](https://learn.chatgpt.com/docs/developer-commands?surface=cli)) |
| How long a command may hold | 2 min, 10 if the call says so | 30 s, then it goes on beside the turn |
| The sandbox | Commands are not in one by default | `workspace-write`: no socket, no commit |
| Who a call is from | The process | Only `threadId` in the calls to a tool server |
| Push from outside | Channels: a research preview, a channel of one's own needs a flag named `--dangerously-load-development-channels` ([reference](https://code.claude.com/docs/en/channels-reference)) | |
| Messages between sessions | On by default from 2.1.224 ([documentation](https://code.claude.com/docs/en/cross-session-messaging)) | `codex queue`, from any shell outside the sandbox |
| Trust | As the settings say | Each new or changed hook has to be trusted with `/hooks`, each tool allowed |

Most of it was [tried](feasibility-validation.md), on Linux. Four facts shape the design:

1. **Both can be woken by official means**, so nothing has to be typed for them.
2. **A Codex can only be recognised by its tool server**, not by process or environment.
3. **Two agents of the same kind can write to each other behind NyX's back.** For Claude Code that can be closed for sessions NyX starts.
4. **"Don't ask again" and the memory of Claude Code travel** between the worktrees of a repository
   ([worktrees](https://code.claude.com/docs/en/worktrees)).

Known limits that NyX documents itself: hooks of Codex run in a server in the
background, so `NYX_PANE` there can be wrong ([docs/status-bar.md](../../docs/status-bar.md#codex));
Codex waits for each hook; its cost is missing with a ChatGPT plan.

## 5. Assumptions to be validated

V1 to V8 were tried, three of them turned out otherwise in at least one client, and six questions are left: all in
[feasibility validation](feasibility-validation.md).

## 6. Rules of the repository that the design keeps

- Nothing polls, and NyX at rest uses no CPU ([docs/performance.md](../../docs/performance.md)).
- [src/ui.rs](../../src/ui.rs) is a function from `UiState` to what is drawn; rows are cached by
  content.
- A domain crate draws nothing and does no I/O of its own, as `nyx-review`.
- One owner for each fact; where there are two, [docs/architecture.md](../../docs/architecture.md)
  says so.
- No `unsafe` outside the few places that have it, no plugin system, no settings UI.
- NyX draws nothing over a web page.

## 7. What changed since the first design

Six commits lie between `85e4d4b` and `6f00d2c`, four of them after the second design was made at `eb69277`. All links and names in these documents were checked against the last one.

| New | For Council |
| --- | --- |
| Skills of Codex are found and called with `$name`; a text for Codex that ends with one gets a space after it (`in_parts` in [src/app/remote/pictures.rs](../../src/app/remote/pictures.rs)) | The skill is `$nyx-council` there. What NyX puts into a prompt never ends with a `$` word |
| `nyx agent claude StatusLine` and the status line of Codex tell the limits of 5 hours and a week as numbers; a vendor may be asked for a phone (`ask_usage`) | "Codex has used 71 % of its week" in the start, and a stop at a percentage. Council asks no vendor itself |
| A feature `usage` for phones | The example for adding `council` |
| `docs/agents.md` says that Return does not send a prompt ending with `$name` | One more reason not to type into terminals |

Since `eb69277`:

| New | For Council |
| --- | --- |
| What a status line says about limits is as old as the first time it said so; the vendor's answer holds 5 minutes; an answer without a limit replaces nothing ([src/remote/usage.rs](../../src/remote/usage.rs), [docs/agents.md](../../docs/agents.md)) | These numbers can be old or missing. So they are shown with their age, and may stop a wake-up but never allow one |
| The switch for usage in the configuration takes anything but `true` as off ([src/config/remote.rs](../../src/config/remote.rs)) | The same rule for each yes of Council: what is not clearly yes is no |
| Skills that Codex refuses are left out of the list: names over 64 characters, no UTF-8, broken front ([src/agents/commands/codex/front.rs](../../src/agents/commands/codex/front.rs)) | `skills/nyx-council/SKILL.md` has to keep to it. A test reads it with the same code |
| A page for usage in the Android app | The example for the screens of Council |

It did not make anything in the design impossible. It made the tool server of the status line more important, as it already carries more than a footer.

---

[Back to the Council README](README.md)
