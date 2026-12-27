# Agents in a pane

NyX can know what a coding agent in a pane does: whether Claude Code or Codex
works, waits for you, has finished or is gone, what it asks, and what was said
and done in the session. A [paired phone](remote.md) shows that and answers.

The part that knows how the two agents speak is `crates/nyx-agents`. It reads
no socket, starts no thread and draws nothing: it takes what an agent wrote (to a
hook, to its transcript, to its terminal) and says what that means. It depends on
`serde` and `serde_json` alone, and is the same code wherever it is built.

**What is there, and what is not yet.** The crate and its tests are there. NyX
does not use it yet: the `nyx agent` command below, the state a pane keeps and
what a phone is sent are still to be written, and this page says how.

- [The signals](#the-signals)
- [The state](#the-state)
- [What an agent asks](#what-an-agent-asks)
- [Answering](#answering)
- [The conversation](#the-conversation)
- [Setting it up](#setting-it-up)
- [The `nyx agent` command](#the-nyx-agent-command)
- [When something fails](#when-something-fails)
- [What leaves the Mac](#what-leaves-the-mac)
- [What is not verified](#what-is-not-verified)
- [Where to change what](#where-to-change-what)

## The signals

| Signal | From | Says | When it is used |
|---|---|---|---|
| Hooks | Claude Code, Codex | Every step: a prompt, a tool, a question, the end of a turn, with the session and its transcript | Always, once [set up](#setting-it-up) |
| `~/.claude/sessions/<pid>.json` | Claude Code | `idle`, `busy` or `waiting`, and what it waits for | Where no hook spoke |
| `OSC 7501` | Codex, in its terminal | `idle`, `working`, `blocked` with a kind, `done` | Where no hook spoke |
| The transcript | Both | What was said and done | For the conversation, never for the state |

A hook is a command the agent runs with a JSON object on its standard input.
`hook::parse` reads the object of either agent into one `HookEvent`: the agent, the
session, the transcript, the directory, whether a subagent did it, and what
happened (`Kind`). Fields it does not know are ignored, an event it does not know
is kept as `Other` with its name, and nothing in it can make the parser fail other
than not being a JSON object with an event name.

`hook::slim` makes the object small enough for a [request](#the-nyx-agent-command):
it drops what a tool answered and cuts long texts in what a tool was given, except
in a question, whose words are needed whole for the answer.

## The state

`AgentState` is what one pane knows of its agent:

| Field | Holds |
|---|---|
| `status` | `Idle`, `Working { activity }`, `Waiting`, `Finished` or `Stopped` |
| `since` | When it got that status, in milliseconds since 1970. A new activity while it works does not change it |
| `ask` | The question it waits with, the first of those that wait (`asks()` has all) |
| `session` | The session and its transcript |
| `last_message` | What the agent said last, when a turn ended |
| `waiting_for` | Why it waits, where no hook told the question: `permission prompt`, `permission` |

`apply(event, now)` takes a hook event in, and says what changed (`Changed`: the
status, the question, the session), so only that is sent on.

| Event | Becomes |
|---|---|
| `SessionStart` | `Idle`, bound to that session, questions forgotten. With `source: compact` only the session is bound: it happens in the middle of a turn |
| `UserPromptSubmit` | `Working` |
| `PreToolUse` | `Working` with an activity (`Running pnpm test`, `Editing timeout.ts`), unless it waits |
| `PermissionRequest` | `Waiting`, with the question |
| `PostToolUse`, `PostToolUseFailure` | The question of that tool call is gone. `Working`, unless another still waits |
| `Notification` that the agent needs the person | `Waiting` with `waiting_for`, when no question is there |
| `Stop` | `Finished`, with the last message |
| `StopFailure`, `Interrupt` | `Idle`, questions forgotten. Claude Code sends `Interrupt` and no `Stop` when a permission is denied at the Mac |
| `SessionEnd` | `Stopped` |
| Anything else | Nothing |

- An event of a session other than the bound one binds that one. So hooks that
  were set up while the agent ran start to count with its next step.
- **A subagent changes nothing**, with one exception: its question is a question to
  the person, so it is asked and the pane waits, and the end of that tool call
  takes it away again. Its prompts, tools and its end are not those of the pane.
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
- When it moves the status away from `Waiting`, the questions are forgotten. That
  is how an answer given at the Mac is noticed while a long command still runs
  and no hook has come yet.
- The next hook is believed again, whatever was seen.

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
| `Reply` on a permission | A `deny` with the text for its message: the agent reads it and does that instead |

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

- `Prompt { id, text, pictures }`: what the person asked;
- `Message { id, markdown }`: what the agent said;
- `Step`: something it did, with a `kind` (`Read`, `Edit`, `Run`, `Search`,
  `Other`), a `title` (`Read 3 files`, `Edited timeout.ts`, `Ran pnpm test auth`),
  a `note`, the lines `added` and `removed`, a `result`, `failed`, `pending`, an
  `excerpt` of its output, a `detail_ref` and its `pictures`.

What holds:

- **A step is there from its call.** It is `pending` until the line with its result
  comes and changes the same item: same id, same place. `feed` says which item
  was added or changed. A step that waits for a permission is such a pending
  step. Codex writes a step only when it is done, so none of its steps is
  pending.
- **Files read one after another are one step**, `Read 3 files` with their names
  for its note, under the id of the first.
- **Left out**: what the agent thinks, lines Claude Code writes for itself
  (commands, reminders, its side chains), and the whole of a file that was changed.
- **A result is told only where it can be read honestly.** A command that failed
  says `exit 1`. A count (`25 passed`, `1 failed`) is told only from the summary
  line of cargo, pytest, Jest, Vitest or Mocha at the end of the output. Anything
  else has no result.
- **Only places are kept.** The conversation holds no diff and no output, only
  where the line with it is. `detail(path, id)` reads that line again and gives
  `StepDetail::Diff(lines)` or `StepDetail::Output(text)`.
- **Every text is cut**, and ends with `… (truncated)` where it was: prompts and
  messages at 32 KiB, an output at 16 KiB (its start and its end are kept), a diff
  at 2,000 lines of 1 KiB, an excerpt at 8 lines. See `transcript::limits`.
- `keep_last(n)` forgets the oldest items, for a pane that runs for days.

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
- **Codex** names the file it looked at (`ImageView`), and that is all that is read
  of it. No rollout with a picture in a prompt or from a tool was at hand, so those
  are left out.

A hook says where the transcript is. Where none spoke, `claude_transcript` gives
the path Claude Code uses for a directory and a session.

## Setting it up

`setup` has the text to put into each agent's configuration. It reads and writes
no file: `nyx setup` does that, as for the [status bar](status-bar.md).

Every hook runs

```sh
sh -c '[ -x "$NYX_BIN" ] || exit 0; exec "$NYX_BIN" agent <claude|codex> <Event>'
```

`NYX_BIN` is set in every shell of a pane. Anywhere else the hook ends at once
and prints nothing, so the hooks can stay when the agent runs in another terminal.

- **Claude Code**, `~/.claude/settings.json`: `claude_install` adds one hook for
  each of `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`,
  `PostToolUse`, `PostToolUseFailure`, `Notification`, `Stop`, `StopFailure`,
  `Interrupt` and `SessionEnd`, each in a group of its own at the end of its event.
  They may take 5 seconds; the one of `PermissionRequest` an hour, because it
  waits for a person. Other hooks and the order of the keys stay.
- **Codex**, `~/.codex/config.toml`: `codex_install` adds one block at the end of
  the file, between `# >>> nyx agent hooks >>>` and `# <<< nyx agent hooks <<<`,
  with `[[hooks.<Event>]]` tables for `SessionStart`, `UserPromptSubmit`,
  `PreToolUse`, `PermissionRequest`, `PostToolUse`, `Stop`, `Interrupt` and
  `SessionEnd`. The file is changed as text and nothing outside the block is
  touched. Codex runs a hook only after you allowed it with `/hooks`.

Adding twice is adding once. Hooks of an older form are replaced. `claude_remove`
and `codex_remove` take away what was added and nothing else. A file that is not
understood (no JSON, `hooks` written as a value in TOML, marks that are no pair) is
refused with the reason, and left as it is.

## The `nyx agent` command

`nyx agent <claude|codex> <event>` is what the hooks run. **It does not exist
yet.** This is what it has to do.

1. Read the standard input to its end, at most 4 MiB. Take `NYX_PANE` and
   `NYX_SOCKET` from the environment. Without them, or when the socket does not
   answer within 200 ms: exit.
2. Send one request, as the [other commands](command-line.md) do:
   `nyx 1 agent <pane> <claude|codex> sent=<ms>` and a newline, then
   `hook::slim` of the input. When that is still longer than a request may be
   (64 KiB): send nothing and exit.
3. The app checks that the sender runs in that pane, as it does for `nyx pilot`,
   reads the body with `hook::parse`, and applies it to the state of the pane.
4. The app answers `ok` and an empty body, and the command exits. That is all
   for every event of Codex and for every event of Claude Code but one.
5. For Claude Code's `PermissionRequest` with a question that can be answered,
   the app answers `ok` and `pending <ask id>`. The command then asks, over a new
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

On the app's side, an answer from a phone for `<ask id>` is: `is_current`, then
`claude_output` and keep it for the command to fetch (Claude Code), or `may_type`,
`codex_keys` and write them to the pane (Codex); then `withdraw`.

## When something fails

| What | What happens |
|---|---|
| The hooks are not set up, or Codex was not allowed to run them | The state comes from the session file or `OSC 7501`: the status, and no question to answer |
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
files in it, cut as said above, and the pictures that you and its tools put there. A switch to turn the conversation off for one pane
is planned; until it is there, pair only a phone that may read all of it.

The crate itself opens the transcript it is given and, when a picture is asked for that
Codex looked at, the file that the transcript names. It opens nothing else.
What the state is made of is handed to it.

## What is not verified

These were built from the documentation or from memory, not from a run:

- Approving `ExitPlanMode` from a hook.
- Codex: Escape for *No*, and a text typed after it. Only `y` was tried.
- Codex's own question tools. They are marked `needs_terminal`.
- A subagent's question: that its hook events name the subagent, and that its
  hook can answer as the main agent's can.
- Whether a Claude Code older than the one tried (2.1.358) accepts settings that
  name `Interrupt` and `StopFailure`.
- What Codex calls a command it read or searched with (`parsed_cmd`). A command it
  does not name that way is a step that ran.
- What Codex writes for a picture in a prompt, or for one that a tool gave back.
- Codex does not promise the format of its rollout files.

## Where to change what

| To change | Start in | The rule to keep | Check |
|---|---|---|---|
| What a hook event means | `crates/nyx-agents/src/hook.rs` | Unknown input never fails: it is `Other`, or ignored | `cargo test -p nyx-agents hook::` |
| How the status follows events | `src/state.rs` in the crate | A subagent changes nothing but questions. `since` changes with the kind of status only | `cargo test -p nyx-agents state::` |
| What counts as risky | `src/state/risky.rs` | Explicit, and no when unsure | `cargo test -p nyx-agents risky` |
| Who wins, a hook or what was seen | `src/state/fallback.rs` | A hook goes first, for `HOOK_LEAD` and within one kind of status | `cargo test -p nyx-agents state::` |
| What is printed or typed for an answer | `src/answer.rs` | Only for the question that waits. The JSON is exactly what the agent documents | `cargo test -p nyx-agents answer::` |
| How a transcript line becomes an item | `src/transcript/claude.rs`, `src/transcript/codex.rs` | No contents are kept, only places. Every text is cut | `cargo test -p nyx-agents transcript::` |
| Which pictures there are, and how one is read | `src/transcript/picture.rs`, and `pictures` in `src/transcript/claude.rs` | Only places are kept. Of a file only what is a picture is given | `cargo test -p nyx-agents picture` |
| How the file is read | `src/transcript/tail.rs` | Never the whole file, never half a line | `cargo test -p nyx-agents tail::` |
| What is written into the agents' configuration | `src/setup/` in the crate | Adding twice is adding once. Nothing else in the file changes | `cargo test -p nyx-agents setup::` |
