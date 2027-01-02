# Agents in a pane

NyX can know what a coding agent in a pane does: whether Claude Code or Codex
works, waits for you, has finished or is gone, what it asks, and what was said
and done in the session. A [paired phone](remote.md) shows that and answers.

The part that knows how the two agents speak is `crates/nyx-agents`. It reads
no socket, starts no thread and draws nothing: it takes what an agent wrote (to a
hook, to its transcript, to its terminal) and says what that means. It depends on
`serde` and `serde_json` alone, and is the same code wherever it is built.

NyX has one `AgentState` for each pane in `Agents` ([`src/agents.rs`](../src/agents.rs)),
which belongs to the thread of the windows. How it gets there and what is made of it
is under [In NyX](#in-nyx).

- [The signals](#the-signals)
- [The state](#the-state)
- [What an agent asks](#what-an-agent-asks)
- [Answering](#answering)
- [What it runs with](#what-it-runs-with)
- [The conversation](#the-conversation)
- [Which pane a Codex is in](#which-pane-a-codex-is-in)
- [Setting it up](#setting-it-up)
- [The `nyx agent` command](#the-nyx-agent-command)
- [In NyX](#in-nyx)
- [When something fails](#when-something-fails)
- [What leaves the Mac](#what-leaves-the-mac)
- [What is not verified](#what-is-not-verified)
- [Where to change what](#where-to-change-what)

## The signals

| Signal | From | Says | When it is used |
|---|---|---|---|
| Hooks | Claude Code, Codex | Every step: a prompt, a tool, a question, the end of a turn, with the session and its transcript | Always, once [set up](#setting-it-up) |
| `~/.claude/sessions/<pid>.json` | Claude Code | `idle`, `busy`, `shell`, or `waiting` and what it waits for | Where no hook spoke |
| `OSC 7501` | Codex, in its terminal | `idle`, `working`, `shell`, `blocked` with a kind, `done` | Where no hook spoke |
| The status line | Codex | Which session is on the screen, where its transcript is, and whether a turn runs | From the moment Codex is open: [Which pane a Codex is in](#which-pane-a-codex-is-in) |
| The transcript | Both | What was said and done | For the conversation, never for the state |

A hook is a command the agent runs with a JSON object on its standard input.
`hook::parse` reads the object of either agent into one `HookEvent`: the agent, the
session, the transcript, the directory, which subagent did it if one did, and what
happened (`Kind`). Fields it does not know are ignored, an event it does not know
is kept as `Other` with its name, and nothing in it can make the parser fail other
than not being a JSON object with an event name.

`hook::slim` makes the object small enough for a [request](#the-nyx-agent-command):
it drops what a tool answered and cuts long texts in what a tool was given, except
in a question, whose words are needed whole for the answer. To an event of a subagent
it adds what that was started for and by which tool call, which the hook does not say:
it stands in a small file beside [the transcript of the subagent](#subagents).

## The state

`AgentState` is what one pane knows of its agent:

| Field | Holds |
|---|---|
| `status` | `Idle`, `Working { activity }`, `Waiting`, `Finished` or `Stopped` |
| `since` | When it got that status, in milliseconds since 1970. A new activity while it works does not change it |
| `ask` | The question it waits with, the first of those that wait (`asks()` has all) |
| `session` | The session and its transcript |
| `last_message` | What the agent said last, when a turn ended |
| `info` | [What it runs with](#what-it-runs-with), as its hooks and its status line said it |
| `subs()` | The [subagents](#subagents) that were heard of: who they are, whether they work, and since when |
| `began` | When the session began, as nothing that ran before works any more |
| `waiting_for` | Why it waits, where no hook told the question: `permission prompt`, `permission` |

`apply(event, now)` takes a hook event in, and says what changed (`Changed`: the
status, the question, the session, what it runs with, its subagents), so only that is sent on.

| Event | Becomes |
|---|---|
| `SessionStart` | `Idle`, bound to that session, questions forgotten. With `source: compact` only the session is bound: it happens in the middle of a turn |
| `UserPromptSubmit` | `Working` |
| `PreToolUse` | `Working` with an activity (`Running pnpm test`, `Editing timeout.ts`), unless it waits |
| `PermissionRequest` | `Waiting`, with the question |
| `PostToolUse`, `PostToolUseFailure` | The question of that tool call is gone. `Working`, unless another still waits |
| `Notification` that the agent needs the person | `Waiting` with `waiting_for`, when no question is there |
| `Stop` | `Finished`, with the last message |
| `SubagentStart`, `SubagentStop` | Only the subagent works, or is done |
| `StopFailure`, `Interrupt` | `Idle`, questions forgotten. Claude Code sends `Interrupt` and no `Stop` when a permission is denied at the Mac |
| `SessionEnd` | `Stopped`. That of Codex is [not told](#which-pane-a-codex-is-in) |
| Anything else | Nothing |

- An event of a session other than the bound one binds that one. So hooks that
  were set up while the agent ran start to count with its next step.
- **A subagent changes nothing** but `subs()`, with one exception: its question is a question to
  the person, so it is asked and the pane waits, and the end of that tool call
  takes it away again. The question says which subagent asks. Its prompts, tools and its end are not those of the pane.
- `ended(now)` is for the app, when the program in the pane is gone and no
  `SessionEnd` came: `Stopped`.

### Where no hook spoke

`apply_session_file(json, now)` and `apply_osc7501(text, now)` take in the two
other signals. They are less than a hook (no question, no tool) and can be late,
so **a hook goes first**:

- What was seen at or before the last hook, or up to 250 ms after it
  (`HOOK_LEAD`), is ignored. The session file says when its status changed, and
  that time counts; for `OSC 7501` it is the time it arrived.
- What was seen later may move the status from one kind to another, never
  within one: a pane that waits with a question keeps the question when the file
  says `waiting`, and a pane that works keeps its activity.
- `idle` never undoes `Finished`: both say the turn is over, and the hook said
  how.
- `shell` is read as `idle`, in either signal: no turn runs, but a command of an
  earlier one still does in the background. No dialog is open then, so a pane that
  waited waits no more.
- When it moves the status away from `Waiting`, the questions are forgotten. That
  is how an answer given at the Mac is noticed while a long command still runs
  and no hook has come yet.
- The next hook is believed again, whatever was seen.

`shown(shown, now)` takes in what the status line of Codex shows. It binds the session, and another one than
before begins with nothing asked. Whether a turn runs counts as above, but takes no question away: a status line
does not say that Codex asks something.

Without hooks the state is these signals alone: the status and `waiting_for`,
and no question a phone could answer.

## What an agent asks

An `Ask` has an `id`, the `question` in words, `needs_terminal`, and a kind:

- `Permission { tool, command, folder, risky, note }`: may this tool run?
  `command` is there for a shell command, `note` is what the agent said of it.
- `Choice { options }`: Claude Code's `AskUserQuestion`, each option with its
  `label` and a `note`.

**The id** is that of the tool call (`tool_use_id`) where the agent started the
call with the same tool and input before it asked, which Claude Code does. Else it
is the session and a number, `<session>#<n>`, which is never used twice. An answer
names the id, and is refused for any other than the one that waits.

**`needs_terminal`** means the question cannot be answered from afar, and a phone
offers only *Open terminal*: an `AskUserQuestion` with several questions or with
several answers to one (the first question is shown), one whose options cannot be
read, and Codex's own question tools.

**`risky`** is true for a shell command that is one of an explicit list (see
`state::risky`): anything under `sudo`, `rm -rf`, a forced `git push`,
`git reset --hard`, `git clean -f`, `--no-verify`, `curl … | sh`, `dd of=`, `mkfs`,
`DROP` or `TRUNCATE` given to a database client, and a deploy or a migration that
names `prod`, `production` or `staging`. It looks into `sh -c '…'` and through
`env`, `time` and the like. When it is not sure, it says no: it is a hint to ask
twice, not a guard.

Several questions can wait at once, when the agent calls tools side by side.
They are answered in their order; each is taken away by the end of its own call.
One that is answered in the terminal says nothing of that, but its hook is gone: when it
has not asked NyX for 11 seconds while the hook of another one does, that one is next.

## Answering

A `Decision` is `Approve`, `Deny { message }`, `Choose { label }` or
`Reply { text }`. `is_current(state, ask_id)` holds while the pane waits with
exactly that question, and every answer is checked with it first.

**Claude Code** asks in its terminal and runs the `PermissionRequest` hook at the
same time. Whichever answers first counts; the other is ignored. So the hook
waits for the phone, and prints what `claude_output(ask, decision)` gives:

| Decision | The hook prints |
|---|---|
| `Approve` | `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}` |
| `Deny` | `… "decision":{"behavior":"deny","message":"…"}`, with a message of its own when none was given |
| `Choose`, `Reply` on a question | `… "decision":{"behavior":"allow","updatedInput":{…}}`: what the tool was given, and `answers` with the question's text for its key and the label or the text for its value |
| `Reply` on a permission | A `deny` whose message says that the tool was rejected and what the user said instead, in the words Claude Code has for an answer typed at its own prompt: a bare text would be taken for output of the tool |

`Approve` of a plan (`ExitPlanMode`) gives the input back as `updatedInput`.
An answer that does not fit is refused (`Refused`): a label that is no option, an
empty text, a choice for a permission, anything for a question that needs the
terminal. `Deny` always fits.

**Codex** does it the other way round: it runs the hook *before* it shows its
question, and shows nothing while the hook runs. So its hook returns at once, and
the answer is typed into its terminal: `codex_keys(ask, decision)` gives `y` for
`Approve`, and Escape for `Deny` and `Reply`, with the text to send to its prompt
after that. The keys are typed only while `may_type(state, ask_id)` holds. Once
the question is gone the same `y` would be a letter in its prompt, so the check
and the write happen in one step on the main thread, with nothing in between.

After an answer was handed over, the app calls `withdraw(ask_id, now)`: a denial
is followed by no event that would take the question away.

## What it runs with

`Info` has the model, how hard it thinks (`effort`), how full its context is, what it cost, what
it may do unasked (`mode`) and its folder. Each part is there only when one of these said it:

| | Claude Code | Codex |
|---|---|---|
| Model | Every hook but a few, the status line, and each answer in the transcript | Every hook, the status line, and the settings in the rollout |
| Effort | `effort.level` in the hooks around a tool and in `Stop`, and each answer in the transcript | The settings in the rollout |
| Context | Only the status line | The status line, and `token_count` in the rollout |
| Cost | Only the status line | Nothing |
| Mode | `permission_mode` in the hooks, and `permission-mode` lines in the transcript | The settings in the rollout, else `permission_mode` in the hooks |
| Folder | `cwd` in the hooks | The same |

- **What was said last counts**, part by part, of the hooks and the status line. A new session forgets
  what the one before ran with. What only the transcript says fills what is still missing.
- **The settings of Codex** are in two lines of its rollout: `turn_context`, at the start of each turn, and
  `thread_settings_applied`, when they are applied or changed. Each says all of them at once, so the last one counts
  whole, and before the hooks: those have no effort, and say `default` also of a session that only reads. `mode` is
  the approval policy and the sandbox, as "on-request, read-only"; "auto-review, workspace-write" when Codex
  reviews by itself what it would ask, and "bypass permissions" for `never` with `danger-full-access`.
- `rights` has the same in the words of the command line, for [another agent like
  it](remote.md#another-agent-like-it). `thread_settings_applied` names no sandbox, only a permission profile. Three are
  known: the one that is `disabled`, `:workspace`, and one that reads everything and writes nothing. Of any other the sandbox
  is not known.
- **The status line** is the one that `nyx setup` installs. It hands its text to NyX with
  [`nyx segment`](status-bar.md), under the key `claude` or `codex`, and `Info::of_status_line` reads
  `Opus 5.6 · ctx 14% · $0.32`. With a status line of your own that does not do so, the context and the
  cost of Claude Code are not known. The hooks do say how large its context is (`context_window_size`)
  but not how much is used, and that is not counted here from the transcript: what Claude Code
  shows is not the tokens of the last answer divided by that size.
- A model is told by its name: `claude-opus-5-6` is "Opus 5.6". One of somebody else keeps its id.
- **The id of the model** (`model_id`) is kept beside its name, as [another agent like
  it](remote.md#another-agent-like-it) is started with that. It is dropped when the name of another
  model is said without an id, and only the hooks tell the one with 1M of context from the other.
- What a subagent runs with is not what the pane does.

### How much of the limits is used

A subscription has limits for 5 hours and for a week, and may have one for a single model. NyX tells a phone
[how much of them is used](remote.md#usage), and has it from two sources:

| | Claude Code | Codex |
|---|---|---|
| The status line | `five_hour` and `seven_day` of `rate_limits`, after the first answer of a session. None of a single model | `primary_limit` and `secondary_limit` of the limit `codex` in `account.rate_limits` |
| The vendor | `GET https://api.anthropic.com/api/oauth/usage`, which has those of single models too | `GET https://chatgpt.com/backend-api/wham/usage` |
| With the login | `claudeAiOauth.accessToken` of `Claude Code-credentials` in the keychain | `tokens.access_token` and `tokens.account_id` of `auth.json` in `CODEX_HOME` or `~/.codex` |

- **The status line** hands them to NyX as numbers, beside its text: that of Claude Code with `nyx agent claude StatusLine`, that of
  Codex by itself. They are checked as the hooks are, and **dropped when the pane is
  [kept on the Mac](#what-leaves-the-mac)**. Run `nyx setup claude` again after an update for the script that does it.
- **A session says what it heard last**, every minute, and that can be hours ago. So what a pane says is as old as the first time that it said so.
  What was heard last counts, and not the window that is over last: after the person signed in to another account its window may be over sooner, and another
  pane may still say the old one. Of two that are over at the same time the one with more used is the newer, as the use only grows within a window, and
  the same number again does not make it newer. A limit of Codex without any window says nothing.
- **The vendor** is asked only for a phone, and not often, as Claude Code does for its `/usage` and Codex for its `/status`.
  What it answers replaces all that was known, and for 5 minutes after it no status line replaces that with a window that is over at another time: its
  agent may still be signed in to another account. An answer without any limit replaces nothing. A time at which a window is over that is more than a
  day later than its length allows is left out. The address and the headers of Codex are those in its sources for 0.180.0. Those of
  Claude Code are not documented by Anthropic, and may change: then the status lines are left.
- **The keychain** is read with `security` of macOS, as by Claude Code itself, so most often macOS does not ask the person. When it does, NyX waits for
  30 seconds. Once nobody waits for the answer any more, both are stopped, and it does not count as a refusal. The vendor is asked with `curl` of macOS, without the settings and the variables of the person, so also without their proxy. The
  login is on its input, where no other program sees it.
- Percents are rounded down, as Claude Code does in its status line. Anthropic has each number also rounded up, and NyX takes the
  exact one.
- Not looked for: a login of Claude Code under another `CLAUDE_CONFIG_DIR`, one of Codex in the keychain, and a workspace of ChatGPT for the
  government of the US, which needs a header of its own.

## The conversation

Both agents write a transcript of JSON lines as they go. Most of Claude Code's
file is its own bookkeeping, and one session can be tens of megabytes.

`transcript::Tail` follows the file:

- It reads from a place in the file, at most as many bytes as the call says
  (never less than 4 KiB), and remembers how far it got. A file of any size costs
  the same per call.
- It gives whole lines only. One that is still being written waits.
- A line longer than one call reads is skipped and counted, never loaded.
- When the file is another one (on unix, by its inode) or shorter than what was
  read, it starts again from the beginning and says `restarted`: forget the
  conversation and build it anew.
- `Tail::from_end` starts where the file ends now. `backward()` reads what lies
  before that in pages, each whole lines, towards the beginning. So a phone that
  opens a pane sees the end at once and the rest when it scrolls there.

`transcript::Conversation` turns lines into items: `feed(line)` for the next line,
`prepend(lines)` for an older page. An item is

- `Prompt { id, text, pictures, queued }`: what the person asked. `queued` while the agent
  works and [has not read it yet](#what-is-said-while-it-works);
- `Message { id, markdown }`: what the agent said;
- `Step`: something it did, with a `kind` (`Read`, `Edit`, `Run`, `Search`,
  `Agent`, `Other`), a `title` (`Read 3 files`, `Edited timeout.ts`, `Ran pnpm test auth`;
  `Run pnpm test auth` while it is pending, and `Denied pnpm test auth` where it was
  not let run),
  a `note`, the lines `added` and `removed`, a `result`, `failed`, `pending`, an
  `excerpt` of its output, a `detail_ref` and its `pictures`. One of the kind `Agent` has
  also the [subagent](#subagents) that it started, as `agent`;
- `Thought { id, text, seconds }`: the agent thought before it went on. Claude Code writes
  the words down only when it shows them, and most often it does not. `seconds` is what
  the transcript itself gives (`thinkingDurationMs`, or the two times of a `Reasoning` of
  Codex), never a guess from the times of the lines;
- `Notice { id, kind, title, text }`: what the terminal says [beside the
  conversation](#what-the-terminal-says-beside-it).

What holds:

- **A step is there from its call.** It is `pending` until the line with its result
  comes and changes the same item: same id, same place. `feed` says which item
  was added, changed or removed. A step that waits for a permission is such a pending
  step. Codex writes a step only when it is done, so none of its steps is
  pending.
- **What was not let run did not run.** Its step is `failed`, says `Denied …` and has
  `not run` or `not done` for its result, with the reason only where a rule gave one.
  What the person said instead, from a phone or at the Mac, follows as a `Prompt`.
- **A pasted text is shown without the marks** (`<pasted_content id="…">`) that
  Claude Code puts around it for the agent.
- **Files read one after another are one step**, `Read 3 files` with their names
  for its note, under the id of the first. What the agent thought between two of them, or a
  notice, does not part them: it follows the step. Nor does a prompt that was taken back. One that the
  agent took up between them does. A conversation reads the same in whatever pages it is read.
- **A command of Claude Code is a prompt**, as it was typed: `/compact keep the names`. What
  one of its own printed follows as a `Message`, without its colours and as a block of code
  when it has several lines. So does `Unknown command: /zzz`. A command of the shell is
  `! ls`, with what it printed. What the agent is told
  because of a command is left out.
- **What a plugin sends for the person is a prompt** too: its `origin` says `"asUser":true`.
- **Left out**: lines Claude Code writes for itself (reminders, caveats, what hooks said or
  did), what a plugin or a schedule says to the agent, what a subagent does, which is [a
  conversation of its own](#subagents), and the whole of a file that was changed.
- **A result is told only where it can be read honestly.** A command that failed
  says `exit 1`. A count (`25 passed`, `1 failed`) is told only from the summary
  line of cargo, pytest, Jest, Vitest or Mocha at the end of the output. Anything
  else has no result.
- **Only places are kept.** The conversation holds no diff and no output, only
  where the line with it is. `detail(path, id)` reads that line again and gives
  `StepDetail::Diff(lines)` or `StepDetail::Output(text)`.
- **Every text is cut**, and ends with `… (truncated)` where it was: prompts,
  messages, thoughts and the text of a notice at 32 KiB, an output at 16 KiB (its start and its end are kept), a diff
  at 2,000 lines of 1 KiB, an excerpt at 8 lines. See `transcript::limits`.
- `keep_last(n)` forgets the oldest items, for a pane that runs for days.

### What the terminal says beside it

`src/transcript/notice.rs` in the crate reads these. `id` is that of the line.

| `kind` | From | `title` | `text` |
| --- | --- | --- | --- |
| `Interrupted` | A `user` line `[Request interrupted by user]`, or `… for tool use]` | Those words | |
| `Compacted` | `system`, `compact_boundary` | `Conversation compacted` | |
| `Summary` | A `user` line with `isCompactSummary` | | The whole summary, without the reminders that stand on lines of their own |
| `Recap` | `system`, `away_summary` | | What was done so far |
| `Info` | `system`, `informational`, but for one with the `level` `info` and for `Unknown command`, which is a `Message`; and `model_refusal_fallback`, when another model goes on | The first line | All of it, when there is more |
| `Task` | `<task-notification>`, of a subagent or a command in the background | Its `<summary>`. Of a long one what is in quotes is cut, so that how it went is there | Its `<result>`, or else its `<event>`; before that the whole `<summary>` when it was cut |
| `Agent` | A line whose `origin` is a `peer`: another agent speaks to this one | The name of that agent, which can be its type, such as `Explore` | What it said, without what Claude Code puts around it |
| `Worked` | `system`, `turn_duration` | `Worked for 2m 3s`; nothing for less than a second | |
| `Scheduled` | `system`, `scheduled_task_fire` | The first line | As for `Info` |
| `Info` | `system`, `agents_killed` | `Background agents stopped` | |
| `Error` | An `assistant` line with `isApiErrorMessage`. It is in the place of an answer, so it is no note (`Item::is_note`) | The first line | As for `Info` |

An `attachment` is for the agent, but the terminal draws some
(`src/transcript/attached.rs`):

| Type | `kind` and `title` | `text` |
| --- | --- | --- |
| `compact_file_reference` | `Info`, `Referenced file src/a.rs`: one that the agent knows of after the conversation was compacted | |
| `file`, `directory` | `Info`, `Read a.md (12 lines)`, `Listed directory src/`: what the person named with an `@` | |
| `invoked_skills` | `Info`, `Skills restored (loop, run)`, after the conversation was compacted | |
| `task_status` | `Task`, `Task "Read the cart" completed in background`, or `failed`, `stopped`, `pending`, `still running in background` | |
| `goal_status` | `Info`, `Goal achieved`, `Goal not yet met… continuing` or `Goal couldn't be achieved`. Nothing for the line that sets it (`sentinel`) | Why it could not be |
| `hook_system_message` | `Info`, `PostToolUse:Bash says: …` | As for `Info` |
| `hook_non_blocking_error` | `Info`, `PostToolUse:Bash hook failed`, when it said anything | How it ended, and the first line it printed |
| `hook_permission_decision` | `Info`, `Allowed by PermissionRequest hook`, or `Denied …`. Also for an answer from a phone | |

- A title is one line of at most 200 characters. What says nothing is no notice.
- `Task` and `Agent` come as a `user` line, or, while the agent works, as an `attachment` of
  type `queued_command` alone. Several tasks in one line have the ids `id`, `id#1`, `id#2`. One begins
  a line, after the end of the one before: such a tag in what a task reports is a part of its report.
- A notice of a task also changes the step that started the [subagent](#subagents), as before.
- `stop_hook_summary` and every other `system` line give nothing, nor do the other attachments, such as
  `auto_mode`, `edited_text_file`, `hook_cancelled`, `plan_mode_exit`, `read_truncation_notice`, `skill_mention` and
  `blocked_prompts_withdrawn`: the terminal does not draw them. Nor does it draw lines of the types
  `pr-link`, `custom-title`, `declined-call` and `continued-in`, or the `No response requested.` of the model
  `<synthetic>`. Most of all these are not even parsed.
- Of Codex there are `Compacted` (`ContextCompaction`), `Interrupted` (`turn_aborted`),
  `Worked` (`duration_ms` of `task_complete`) and `Error` (`error` of `task_complete`, such as at a limit). All but
  the first have the id of the turn with `:end` after it.
- Only a phone that says it knows them gets thoughts and notices: see
  [the notes](remote.md#the-notes).

### What is said while it works

A message that comes while Claude Code works is no line of type `user` at first, and often
never becomes one. `src/transcript/queue.rs` in the crate reads the lines that tell of it:

| Line | Says |
| --- | --- |
| `queue-operation`, `enqueue` with its `content` | It waits. Written about 0.1 seconds after it was sent |
| `enqueue` without `content` | One waits, not which: the hooks of the prompt before it still ran. Then the line of that prompt comes after this one |
| `attachment` of type `queued_command`, and `remove` with the reason `absorbed_mid_turn`, in either order | The agent read it within its turn, after a tool. No `user` line follows |
| `dequeue`, then a `user` line with `"promptSource":"queued"`, or the lines of a command | The turn ended or was stopped, and it is the next prompt |
| `dequeue`, then a `user` line with `isMeta` and `"promptSource":"system"` and without an `origin` | A schedule gave it, such as a `/loop`, and not the person: it is shown no more |
| `popAll` with its `content` | The person took it back into the prompt at the Mac. Sent again it is a new `enqueue` |
| Nothing | Claude Code ended before it read it |

- **It stands where it was sent**, between what the agent had done by then and what it did
  next, with an id made of the place of its `enqueue`. When the agent reads it, it is the same
  item in the same place, without `queued`. So the order is that of a chat, nothing jumps, and
  a conversation that is opened later reads the same.
- **It is there once.** The lines have no id in common, so they are matched by their words,
  each with the first one that waits. In pages from the end, a message whose `enqueue` is in an
  older page than the line that took it up stays where it was taken up.
- **What was taken back goes.** So does what an agent that ended never read, once a prompt
  begins a new turn; until then it stays `queued`.
- **One without its words** is shown only when a phone sent it: `Conversation::sent` is given
  what was typed for a phone and when Return was pressed. The transcript has to say that something
  waits, sent within the 3 seconds before. So a prompt that the agent did not get is never
  shown. One that was typed at the Mac so early appears when it is read.
- The order is that of the lines. A slow hook for prompts holds up the `enqueue` of a text and not
  that of a command, so a command said right after can stand before it.
- Commands and `! ls` wait too, until the turn ends. `/model` and others with a menu do not
  wait, and leave no line at all.
- `<task-notification>` and `<agent-message>` wait in the same queue, and are nobody's words.
  They are [notices](#what-the-terminal-says-beside-it) once the agent read them, never before.
- Codex writes such a message as any other prompt, within the turn. That it waits is not
  written down, so there it is never `queued`.
- To a subagent, what the agent or the person says while it works is such an `attachment`
  alone.

### Pictures

A `Picture` says that there is one, never what is in it. It has an `id`, a `source`, the
name of its file for a `title` if it has one, a `media_type` and its `place`.

| `source` | From |
|---|---|
| `Prompt` | A picture the person put into a prompt of Claude Code. When there are no words with it, the prompt has an empty text |
| `Read` | A file that Claude Code or Codex read. The pictures of files read one after another are all of the one step |
| `Screenshot` | What a tool of Claude Code gave back whose name has `screenshot` in it, or that was called with the `action` `screenshot` or `zoom` |
| `Tool` | What any other tool of Claude Code gave back |

- `place` is `Inline`, where the base64 is in the transcript, or `File`, the path
  that the transcript names.
- `Conversation::picture(path, id)` reads the bytes and says what they are. It refuses
  more than 20 MiB, and of a file whatever is no PNG, JPEG, GIF or WebP: a
  transcript can name any file. A file that changed since is shown as it is now.
  `read_picture` does the same for a `Picture` that was kept.
- **A line with a picture is long**, and Claude Code writes the picture of a file
  twice into it. `Tail::poll` and `Backward::page` skip a line that is longer than
  they are told to read. Then there is no picture, and its step stays pending. So
  whoever wants pictures has to let them read more than the largest one takes: 16 MiB
  is enough for a picture of 5 MiB.
- **Codex** names the file it looked at (`ImageView`), as a path or, since 0.180, as a
  `file://` URL, and that is all that is read of it. No rollout with a picture in a prompt or from a tool was at hand, so those
  are left out.

A hook says where the transcript is. Where none spoke, `claude_transcript` gives
the path Claude Code uses for a directory and a session, and the status line of Codex
[says where it is](#which-pane-a-codex-is-in).

### Subagents

Claude Code gives each subagent files of its own beside the transcript of the session:

```
<session>.jsonl
<session>/subagents/agent-<id>.jsonl       what it said and did, line by line as in any transcript
<session>/subagents/agent-<id>.meta.json   the tool call that started it, its description, type and model
```

Those that a subagent starts are in the same folder. The step that started one says of it
(`SubAgent`): its `id`, `name` (the description), `agent_type`, `model`, `state` (`Running`,
`Done`, `Failed`), how many `steps` it took, and when it `started` and `ended`. The
`detail_ref` of the step is its report.

- **One that is waited for** is done with the result of the tool call. **One in the
  background** has that result at once, which says only its id; that it is done, failed or
  was stopped is a later line of the transcript, a notice, which changes the same step.
- **One that goes on later**, as the agent sends it a message, keeps its step: that is
  `Running` again, and the message is no step of its own subagent.
- **The hooks say it first.** `SubagentStart` and `SubagentStop` count when they are newer
  than what the transcript says. `Stop` lists what still works in the background.
- **They go with the agent.** What still worked when the process ended, or before the
  session was started anew, is `Failed` with the result `stopped`.
- **What it does is read only when somebody asks**, by `Conversation::of_subagent` from its
  own file. For the step nothing but the transcript of the agent is needed. The steps of one
  that works, or whose end does not say how many there were, are counted in its file, once a second,
  at most 8 MiB in one look, and only while a phone has the conversation open. So a session
  that had hundreds of them reads the files of those few that work.
- **Which step one belongs to** is in its `meta.json`. All of those are looked through only
  when a step does not say its id, as one that is waited for does not until it is done.
- **Lines of subagents in the same file** (`isSidechain` in the transcript of the session)
  are passed over. No session looked at had any, so what form they have is not known.
- **Codex has none here**: no rollout file looked at has a line about one.

## Which pane a Codex is in

Codex 0.180 runs its sessions in a server in the background that all of them share, and the hooks too. It goes on when
the terminal is closed, and has the variables of the pane it was first started from. So `NYX_PANE` in a hook of Codex is
that of any pane, or of a NyX that is gone, and what sends the hook does not run in the pane. Nor do hooks say when Codex
is opened or closed: `SessionStart` comes with the first prompt, and `SessionEnd` about a minute after Codex is gone.

Its [status line](status-bar.md#codex) does better. `nyx codex-statusline` is asked about once a second, and finds the
Codex in a terminal that shows the session
([`src/cli/codex_bar/clients.rs`](../src/cli/codex_bar/clients.rs)). It keeps that in
`~/Library/Caches/nyx/codex-panes`, in a file for each Codex, and in one more, `….sure`, while there is no doubt.

- **It tells NyX itself** which session the pane has, where the rollout is, and whether a turn runs, once there is no
  doubt. So the pane has an agent as soon as Codex is open. What changes is told at once, the session again every 5
  seconds.
- **A hook looks up its session there** (`showing`) and goes to the pane of that Codex, whatever `NYX_PANE` says. Only a
  Codex that runs in a terminal without the server is found as what started the hook.
- **What cannot be told apart is dropped.** That is so for two Codex that were opened in one folder at almost the same
  time, until something is typed in one; for a session of another program, such as an editor; and for hooks in the
  second before the status line is asked first. Nothing waits for that, as Codex waits for its hooks. Of a hook that was
  dropped the session, its rollout and that it works are told by the status line then; a question is not.
- **Before the first prompt there is no rollout.** The conversation is empty then, not one that cannot be read.
- **It ends with its process.** The status line takes its segment away within a second or two, and NyX looks at once
  which agents have ended. `nyx agent codex SessionEnd` does nothing: by then the pane may have another session.
- **Without the status line**, as with *Default status line* chosen in `/statusline`, no hook finds its pane unless Codex
  runs without the server. Then only what is seen of the pane is known.

## Setting it up

`setup` has the text to put into each agent's configuration. It reads and writes
no file: `nyx setup` does that, as for the [status bar](status-bar.md).

Every hook runs

```sh
sh -c '[ -x "$NYX_BIN" ] || exit 0; exec "$NYX_BIN" agent <claude|codex> <Event>'
```

`NYX_BIN` is set in every shell of a pane. Anywhere else the hook ends at once
and prints nothing, so the hooks can stay when the agent runs in another terminal.
For Codex it is the one that its server was started with. When that was in another
terminal the hooks do nothing, and only the status line tells NyX of its sessions,
until the server is started again from a pane.

- **Claude Code**, `~/.claude/settings.json`: `claude_install` adds one hook for
  each of `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`,
  `PostToolUse`, `PostToolUseFailure`, `Notification`, `SubagentStart`, `SubagentStop`,
  `Stop`, `StopFailure`, `Interrupt` and `SessionEnd`, each in a group of its own at the end of its event.
  They may take 5 seconds; the one of `PermissionRequest` an hour, because it
  waits for a person. Other hooks and the order of the keys stay.
- **Codex**, `~/.codex/config.toml`: `codex_install` adds one block at the end of
  the file, between `# >>> nyx agent hooks >>>` and `# <<< nyx agent hooks <<<`,
  with `[[hooks.<Event>]]` tables for `SessionStart`, `UserPromptSubmit`,
  `PreToolUse`, `PermissionRequest`, `PostToolUse`, `Stop`, `Interrupt` and
  `SessionEnd`. The file is changed as text and nothing outside the block is
  touched. Codex runs a hook only after you allowed it with `/hooks`.

`nyx setup claude` and `nyx setup codex` add them together with the status bar, and
`--remove` takes both away; a backup of the file is kept beside it. For Codex the block is
taken out first and put back at the end, so that nothing of the status bar gets into it. A
status line that is somebody else's stays, and the hooks are added all the same. Codex
is told of in the output: **its hooks do nothing until you trust them with `/hooks`**.

Adding twice is adding once. Hooks of an older form, or of a version that had fewer of them, are replaced
by those of now. `claude_remove`
and `codex_remove` take away what was added and nothing else. A file that is not
understood (no JSON, `hooks` written as a value in TOML, marks that are no pair) is
refused with the reason, and left as it is.

With `--council` both also get what a [Council](command-line.md#councils) needs, which is shown and asked for first
([`src/setup/council.rs`](../src/setup/council.rs)). Claude Code gets a second hook at `Stop`, `nyx council wake`, with
`asyncRewake` and a timeout of a day, and the rule `Bash(nyx council:*)`. Codex gets `tool_timeout_sec = 120` and
`approval_mode = "approve"` for the tool `council` of the server `nyx`, and for no other. Setting up again without
`--council` leaves them, and `--remove` takes them away.

## The `nyx agent` command

`nyx agent <claude|codex> <event>` is what the hooks run
([`src/cli/agent.rs`](../src/cli/agent.rs), and [`src/instance/agent.rs`](../src/instance/agent.rs)
for what is sent).

1. Read the standard input to its end, at most 4 MiB. Take `NYX_PANE` and
   `NYX_SOCKET` from the environment, for Codex from that of the Codex which
   [shows the session](#which-pane-a-codex-is-in). Without them, or when nobody
   listens there: exit.
2. Send one request, as the [other commands](command-line.md) do:
   `nyx 1 agent <pane> <claude|codex> sent=<ms>` and a newline, then
   `hook::slim` of the input, for which it reads the small file about a subagent when one
   did it. When that is still longer than a request may be
   (64 KiB): send nothing and exit.
   For a Codex whose server ran the hook, `shows=<pid>` stands before `sent`: the
   process of the Codex in the terminal.
3. The app checks that the sender runs in that pane, as it does for `nyx pilot`,
   reads the body with `hook::parse`, and applies it to the state of the pane. An
   agent that runs under the agent of the pane, such as a `claude -p` that it
   started, says nothing of the pane and is not heard. With `shows` the sender has to
   be started by a Codex without a terminal, and the process it names has to be a Codex
   that runs in the pane. So a command that Codex runs there can speak for any Codex that
   has its sessions in the same server, as one in a pane can for the agent of that pane.
4. The app answers `ok` and an empty body, and the command exits. That is all
   for every event of Codex and for every event of Claude Code but one. Only where the session has a seat in a
   [Council](command-line.md#councils) the answer to a hook of either can be a `decision`, which is printed:
   a fixed sentence of NyX that there is news, or that a file is not to be read yet.
5. For Claude Code's `PermissionRequest` with a question that can be answered,
   the app answers `ok` and `pending <ask id>`, when a phone could answer: the remote
   is on and the conversation is not [kept on the Mac](#what-leaves-the-mac). Else it is
   done like any other event. The command then asks, over a new
   connection every 300 ms, with `nyx 1 agent <pane> claude` and the body
   `{"result":"<ask id>"}`, until the body of the answer is one of
   - `decision` and a newline, then the JSON of `claude_output`: print that JSON
     to the standard output and exit;
   - `gone`: the question does not wait any more (it was answered at the Mac,
     the turn was interrupted, the session ended). Print nothing and exit. This
     is how a hook ends whose question was answered elsewhere: Claude Code
     does not stop it.
   It also exits, printing nothing, when NyX does not answer three times in a
   row, and after 59 minutes.

**It always exits with 0, and prints nothing but a decision.** To Claude Code a
hook that fails or prints something else can block a tool or put words into the
conversation; one that says nothing leaves the question in the terminal as it is.
It never writes to the terminal of the pane: a hook has none.

Times: a hook that only tells has to be done within a second (Claude Code gives
`SessionEnd` 1.5 seconds in all). Codex waits for each of its hooks before it goes
on, and shows its question only when the hook of `PermissionRequest` is over.

The status line of Codex sends `nyx 1 agent <pane> codex shows=<pid>` with the body
`{"shown":{"session":"…","transcript":"…","cwd":"…","works":true}}`, of which all but the
session can be `null`. It is checked in the same way.

How much of the [limits](#how-much-of-the-limits-is-used) is used comes as
`{"limits":[{"minutes":300,"used_pct":12,"resets_at":1798866000}]}`, for Codex from its status line with `shows=<pid>`, and for
Claude Code from `nyx agent claude StatusLine`, which its status line runs and which tells nothing else of what it is given.

On the app's side, an answer from a phone for `<ask id>` is: `is_current`, then
`claude_output` and keep it for the command to fetch (Claude Code), or `may_type`,
`codex_keys` and write them to the pane (Codex); then `withdraw`.

## In NyX

- **Whose state it is.** The agent that has the terminal of the pane, by its process.
  When that ends, the state is `Stopped`, whatever the hooks said last.
- **The other signals.** The session file is read together with what runs in the
  panes, every 2 seconds, only while a phone is connected
  ([`src/agents/sight.rs`](../src/agents/sight.rs)). `OSC 7501` comes with the output.
  An agent of which nothing was heard at all is `Working` while it has the terminal, as
  one was before there were hooks.
- **What a phone is told** is made in [`src/agents/told.rs`](../src/agents/told.rs): the
  state and the question of the pane, the question of the conversation, its items and
  the numbers of the lines in a diff. A plan is put into the question, as it is what the
  person says yes to.
- **What it runs with** goes to a phone with the conversation, at most once a second, and the
  model and the context also with the pane. The branch is the one that the title of the tab has.
- **The conversation** is read by one thread ([`src/agents/talks.rs`](../src/agents/talks.rs)),
  every 400 ms and after each hook, and only while a phone has it open. It begins with the
  end of the transcript; older pages, the detail of a step and pictures are read when they are
  asked for. After 4,000 new items it keeps only the end again. When an item is taken back, a
  phone gets the newest ones anew, as there is no word for one that goes.
- **A subagent** is followed the same way once a phone opens it, from its own file, and its
  agent is read for as long, as that says whether it is done
  ([`src/agents/subs.rs`](../src/agents/subs.rs) joins the transcript and the hooks). Of a
  pane that is kept, nothing of its subagents is told either. A file that is a link is not read.
- **A picture** is made as small as the phone wants it, by macOS
  ([`src/picture.rs`](../src/picture.rs)). It becomes a JPEG, or stays a PNG where one can see
  through it. A file of up to 512 KiB that is small enough is sent as it is.
- **An answer to Claude Code** is kept for the hook that waits. When that did not ask for
  2.5 seconds it is gone, and the answer is refused. Nothing is typed for it: a key would
  choose whatever is lit there by then.
- **An answer to Codex** is typed 700 ms after its question was heard at the soonest, as
  it shows it only then. The check and the key are one step on the thread of the
  windows. A text after it goes the way of every other: pasted as one, and Return
  once it was read.
- **A text without a question** goes into the prompt. When the agent waits for something
  that NyX does not know, or none is in front, it is refused: a shell would run it.
- `agent_restart` is refused. NyX does not know how the agent was started. `agent_like` starts another
  one with [what is known of it](#what-it-runs-with).

### Commands

[`src/agents/commands.rs`](../src/agents/commands.rs) reads what can be typed after a `/`, or after a
`$` to Codex, when a phone [asks for it](remote.md#commands), on the thread of that phone, and keeps it for five seconds.

| Which | From |
|---|---|
| Built in | A table for each agent in `src/commands/builtin.rs` of the crate. That of Claude Code is of 2.1.358. That of Codex is of 0.180.0, from its documentation, and none of it was tried |
| Of the person | `commands/**/*.md` in the folder of Claude Code: that of the transcript, or else `CLAUDE_CONFIG_DIR` or `~/.claude`. `git/fix.md` is `/git:fix` |
| Of the project | `.claude/commands/**/*.md` in the folder the agent works in, and in those above it up to the top of the repository |
| Skills | `skills/*/SKILL.md` in the same folders, by the name of their folder. Not those with `user-invocable: false` |
| Plugins | `commands` and `skills` of those that are installed and turned on, as `/plugin:command`. What a plugin names elsewhere in its manifest is not found |

- Only `description` and `argument-hint` between the `---` at the start are read, in the first 64 KiB. Where Claude
  Code shows the first line of a command that has no description, NyX says nothing: that is what it tells the agent.
- **No link is followed out of these folders.** Of a skill or a command that is one, only the name is told. The folder
  of the person may be a link itself, that of a project only within its repository.
- At most 3,000 entries of folders are looked at, six folders deep, and 16 MiB of files are read. Of a file after
  that only the name is told.
- Of several with one name the first is told: skills, then the project's, then the person's. One that has the name of a
  command that is built in is told instead of that, as Claude Code runs it.
- Not found: the prompts of MCP servers.

Codex has no commands from files, but skills, each of which is called with a `$` and its name.
[`src/agents/commands/codex.rs`](../src/agents/commands/codex.rs) finds them where Codex 0.180.0 does, by its sources
and by what its own list (`skills/list` of `codex app-server`) had for the same folders:

| Which | From |
|---|---|
| Of the project | `.agents/skills` and `.codex/skills` in the folder the agent works in, and in those above it up to the top of the repository, also of one that is not trusted |
| Of the person | `~/.agents/skills`, and `skills` in the folder of Codex: that of the transcript, or else `CODEX_HOME` or `~/.codex` |
| Of Codex | `skills/.system` there, without `skills.bundled.enabled = false` |
| Plugins | Those of `plugins` in `config.toml` that are turned on, from `plugins/cache/<market>/<plugin>/<version>`, as `$plugin:skill` |
| For all at the Mac | `/etc/codex/skills`. This is only from the sources |

- A skill is a folder with a `SKILL.md`, up to six folders deep. Its name is the `name` in the file, or else that of its
  folder, and without a `description` it is none. `user-invocable` is nothing to Codex.
- Left out are those that Codex itself refuses ([`codex/front.rs`](../src/agents/commands/codex/front.rs), by the sources and tried with its list): with
  a name of more than 64 characters, a file that is no UTF-8, or lines between the `---` that are no YAML or have a list or a table for the `name` or
  the `description`. `description: Use when: x` is no YAML either, but Codex puts quotes around such a text and takes it. A description may
  be of any length.
- Left out are those that `skills.config` turns off, and those with a name that no `$` calls: with a space or a dot in
  it, only of digits, or that of a variable such as `HOME`.
- The limits are those above. A skill that is a link out of its folder is told by the name of the folder it leads to,
  which is wrong if its file has another `name`, or if Codex refuses it.
- Not found: the plugins and skills that come with the account of the person, of which no file says whether they
  are turned on, and apps. `products` in the `agents/openai.yaml` of a skill is not looked at.

**A command is run only when it is the first thing in the prompt and was not taken for a text from elsewhere.** Claude
Code marks a long paste as such. So the name is pasted first and the rest after it when that is longer than 200 bytes or
has several lines, and pictures and files come after the text instead of before it. A part of a name is refused, see
[Commands](remote.md#commands).

**Codex finds a `$name` anywhere in a prompt, but Return does not send one that ends with it.** Its menu of skills is open
then, also for a whole name: Return puts in what is lit there, and the prompt stays. So a text for Codex whose last word
begins with a `$` is pasted with a space after it, which closes the menu and is cut off when the prompt is sent. This was
tried in the terminal of Codex 0.180.0, as was that `$tid` with a space is sent as it is and calls nothing.

## When something fails

| What | What happens |
|---|---|
| The hooks are not set up, or Codex was not allowed to run them | The state comes from the session file, `OSC 7501` or the status line of Codex: the status, and no question to answer |
| It is not certain which pane a session of Codex is in | Its hooks are dropped. Something typed in its terminal settles it |
| NyX is not running, or the agent runs in another terminal | The hooks do nothing. The agent asks in its terminal as always |
| The hook waits and the person answers at the Mac | The answer at the Mac counts. The next event takes the question away and the waiting command is told `gone` |
| The phone answers a question that is gone | Refused, by its id. Nothing is typed, nothing is printed |
| The phone answers after an hour | Claude Code has stopped the hook. The question is still in the terminal |
| NyX quits while a hook waits | The command exits. The question is still in the terminal |
| A hook sends something that cannot be read | It is ignored. The state stays |
| The agent is killed | No `SessionEnd` comes. The app sees the program end and calls `ended` |
| The transcript is not there yet, is replaced or is cut | The tail waits, or starts again and says so |
| A line of the transcript is longer than a call reads | It is skipped. When it was the result of a step, that step stays pending |
| The agent changes its format | Lines and events that are not understood are left out, never guessed at |

## What leaves the Mac

Nothing of this leaves the Mac on its own. The state and the conversation are
sent only to a phone that was [paired](remote.md#pairing), over the connection the
remote already has, and only for a pane that phone looks at. A transcript has
your prompts, the agent's answers, commands, their output and diffs of your
files in it, cut as said above, and the pictures that you and its tools put there.

**Keep on the Mac**, at the bottom of the [Phone panel](remote.md#on-the-mac), is for the
pane with the focus, when an agent is in it. Phones then see that there is a pane which is "Kept on the
Mac", and that its agent works, waits or has finished. They see and do nothing else with it:

- The conversation, what the agent does and what it asks are not sent, and the hook does not wait.
- The terminal is not shown, neither the screen nor the lines above it. A phone that has it
  open is told why it ends.
- Nothing from a phone is typed there: no text, no picture, no key, no answer, and no request for a commit
  message, a repair or a review.
- A window of NyX that has the pane in it cannot be looked at, nor a screen while the pane is
  open anywhere, as with a [private page](remote.md#what-leaves-the-mac).
- `nyx remote show` is refused there, and the notes that came from the pane are forgotten.
  One that a phone has already stays on that phone.
- What its status line says of the [limits](#how-much-of-the-limits-is-used) is dropped. They are of the account, so a phone may still
  hear of them from the vendor or from another pane.
- The tab is called by its folder, or by the name you gave it, and not by what the agent
  calls it. When something runs, a phone that closes the pane hears only that.

**Let phones see it** undoes that, and it is how each pane begins. NyX remembers it with the
session, and the switch is there also after the agent has ended. What the agent does outside of its pane is
not covered: a web page that it opened beside it, a review that it publishes, and the files it
changes.

**The login of an agent** leaves the Mac only for its own vendor, when a phone asks how much of the limits is used: see
[what leaves the Mac](remote.md#what-leaves-the-mac) for the remote.

The crate itself opens the transcript it is given and, when a picture is asked for that
Codex looked at, the file that the transcript names. It opens nothing else: the files of
subagents are opened by NyX, and only in the folder beside the transcript.
What the state is made of is handed to it.

## What is not verified

These were built from the documentation or from memory, not from a run:

- Approving `ExitPlanMode` from a hook.
- Questions of Codex, and answers to it: they were tried with recorded hooks and a program that
  stands in for it. With Codex 0.180.0 itself a session was opened, prompted and closed, two of
  them in one folder and with the `NYX_PANE` of a NyX that is gone, and rollouts of 0.172 to 0.180
  were read ([`src/agents/live.rs`](../src/agents/live.rs), with a stand-in for the windows of NyX).
  The command that starts [another like it](remote.md#another-agent-like-it) was run up to its first
  screen.
- Whether Codex asks for its status line while it shows a question. NyX does not depend on it.
- Codex: Escape for *No*, and a text typed after it. Only `y` was tried.
- Codex's own question tools. They are marked `needs_terminal`.
- Whether a Claude Code older than the one tried (2.1.358) accepts settings that
  name `Interrupt` and `StopFailure`.
- What Codex calls a command it read or searched with (`parsed_cmd`). A command it
  does not name that way is a step that ran.
- When Codex writes down what is said while it works: at once, or when it reads it.
- What Codex writes for a picture in a prompt, or for one that a tool gave back.
- Codex does not promise the format of its rollout files.

With the real Claude Code 2.1.358 these were run from a phone: commands, short and long, allowing, denying,
choosing an option, answering in other words, an answer at the Mac, a prompt, the
conversation with a diff and an output, a pane that is kept, and what is said while it works: read
within the turn, taken back, after Escape, with a picture, a file and a command, and with a slow hook.

## Where to change what

| To change | Start in | The rule to keep | Check |
|---|---|---|---|
| When a hook waits, and what an answer does | [`src/agents.rs`](../src/agents.rs) | An answer counts once, and only for the question that waits | `cargo test -p nyx --bin nyx agents::` |
| What a phone is told of an agent | [`src/agents/told.rs`](../src/agents/told.rs) | Of a pane that is kept only its state | `cargo test -p nyx --bin nyx agents::` |
| How an open conversation is followed | [`src/agents/convo.rs`](../src/agents/convo.rs), and [`src/agents/talks.rs`](../src/agents/talks.rs) for whom | The thread of the windows waits for no file. An item that a phone was not given is not told as new | `cargo test -p nyx --bin nyx agents::` |
| What is typed for a phone, and when | [`src/app/remote/agents.rs`](../src/app/remote/agents.rs) | The check and the write are one step | `tests/remote_live/agents.rs` |
| Which commands are offered, and how one is typed | [`src/agents/commands.rs`](../src/agents/commands.rs), and `src/commands.rs` in the crate | Nothing of what a command tells the agent leaves the Mac, and no link is followed | `cargo test commands`, and `agents::commands` of `tests/remote_live.rs` |
| What a status line says of the limits | [`src/limits.rs`](../crates/nyx-agents/src/limits.rs) of the crate, and [`src/remote/usage.rs`](../src/remote/usage.rs) for what becomes of it | Nothing from a pane that is kept, and nothing old over something new | `cargo test -p nyx-agents limits`, `cargo test -p nyx --bin nyx usage` |
| What `nyx agent` sends and prints | [`src/cli/agent.rs`](../src/cli/agent.rs) | It ends with 0, and prints nothing but a decision | `cargo test -p nyx --bin nyx agent` |
| Which pane a session of Codex is in | [`src/cli/codex_bar/clients.rs`](../src/cli/codex_bar/clients.rs), and `From::runs` in [`src/instance/agent.rs`](../src/instance/agent.rs) for who is believed | Where there is a doubt nothing is told. `NYX_PANE` of a hook of Codex is not used | `cargo test -p nyx --bin nyx -- codex_bar instance::agent cli::agent`, and by hand `codex_live` of [`src/agents/live.rs`](../src/agents/live.rs), which sends two prompts |
| What a hook event means | `crates/nyx-agents/src/hook.rs` | Unknown input never fails: it is `Other`, or ignored | `cargo test -p nyx-agents hook::` |
| What is known of the model, the context, the mode | `src/info.rs` in the crate, and `runs` in `src/transcript/claude.rs` and `src/transcript/codex.rs` | What nobody says is left out, never counted or guessed | `cargo test -p nyx-agents info`, `runs_with` |
| What is known of subagents | `src/transcript/subagent.rs` and `src/state/subs.rs` in the crate, joined in [`src/agents/subs.rs`](../src/agents/subs.rs) | Whoever said something last is right. No file of a subagent is read that nobody needs | `cargo test -p nyx-agents subagent`, `cargo test -p nyx --bin nyx agents::subs` |
| How the status follows events | `src/state.rs` in the crate | A subagent changes nothing but questions and `subs()`. `since` changes with the kind of status only | `cargo test -p nyx-agents state::` |
| What counts as risky | `src/state/risky.rs` | Explicit, and no when unsure | `cargo test -p nyx-agents risky` |
| Who wins, a hook or what was seen | `src/state/fallback.rs` | A hook goes first, for `HOOK_LEAD` and within one kind of status | `cargo test -p nyx-agents state::` |
| What is printed or typed for an answer | `src/answer.rs` | Only for the question that waits. The JSON is exactly what the agent documents | `cargo test -p nyx-agents answer::` |
| How a transcript line becomes an item | `src/transcript/claude.rs`, `src/transcript/codex.rs` | No contents are kept, only places. Every text is cut | `cargo test -p nyx-agents transcript::` |
| What is told of the terminal beside the conversation | `src/transcript/notice.rs` in the crate, and its kinds in [`crates/nyx-remote/src/agent.rs`](../crates/nyx-remote/src/agent.rs) | Who passes over thoughts and notices sees the same as without them. Nothing the terminal does not show | `cargo test -p nyx-agents notice_tests` |
| What is shown of a message that waits | `src/transcript/queue.rs` in the crate | Once, where it was sent, and only what the agent got | `cargo test -p nyx-agents queue`, and `steer` of `tests/remote_live.rs` |
| Which pictures there are, and how one is read | `src/transcript/picture.rs`, and `pictures` in `src/transcript/claude.rs` | Only places are kept. Of a file only what is a picture is given | `cargo test -p nyx-agents picture` |
| How the file is read | `src/transcript/tail.rs` | Never the whole file, never half a line | `cargo test -p nyx-agents tail::` |
| What is written into the agents' configuration | `src/setup/` in the crate | Adding twice is adding once. Nothing else in the file changes | `cargo test -p nyx-agents setup::` |
