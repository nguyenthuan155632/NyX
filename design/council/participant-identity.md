# Participant identity and transport

Who is speaking, how NyX knows it, and how sure that is. **Source of truth for identity, seats and credentials.**

## What was wrong

The first design took a request for the one of a seat if the process descended from the pane, a token fitted, and the session id matched. The token was said to be only in
the memory of NyX, so no command could ever show it. And [in the lab](feasibility-validation.md#what-nobody-had-asked) the process chain and the environment of a second Codex
pointed to the first one. Both checks fail exactly where they are needed.

## The principle

> The identity of a request comes from the **client program**, never from what a model wrote into it.

A model can put any text into a command, also another session id. It cannot change what its client puts around the call.

| | Claude Code | Codex |
| --- | --- | --- |
| Way | `nyx council …`, a command | The tool `council` of the server `nyx`, which `nyx setup codex` has registered for the status line |
| Who says who it is | macOS: the process at the other end of the socket, and its parents. Each session has a process of its own, and its tools are its children | Codex: `threadId` in `_meta` of each call. The server is started for one session and speaks over a pipe that nobody else has |
| Why it holds | A process cannot choose its parents | The model sees neither `_meta` nor the pipe |
| Reaches NyX | Commands are not in a sandbox by default | Yes: the server is outside the sandbox |
| Where it is today | `From::runs` in [src/instance/agent.rs](../../src/instance/agent.rs) | [src/cli/codex_bar.rs](../../src/cli/codex_bar.rs), one program for each session |

Nothing secret is given to an agent. What does not exist cannot leak into a transcript.

## Binding

```rust
pub struct Binding {            // in memory only, made new in each run of NyX
    pub seat: SeatId,
    pub via: Via,
    pub sure: Sure,             // Client, Process, Typed
}
pub enum Via {
    Process { agent: Process },                       // pid and start time
    Server { server: Process, thread: String },       // who runs `nyx codex-statusline`, and for which session
}
```

```mermaid
sequenceDiagram
    participant P as Person
    participant N as NyX
    participant A as Agent
    participant C as Client of the agent
    P->>N: start, seats a and b
    N->>N: invitation for seat b: pane 7, program Codex, code K7QM, 10 min
    N->>C: first prompt, or codex queue: the fixed sentence with K7QM
    A->>C: call council {verb: join, code: K7QM}
    C->>N: call, with threadId T (added by Codex)
    N->>N: is T the session that pane 7 shows? (Shown)
    N->>N: code valid, unused, for this program?
    N-->>A: seat b, brief
    Note over N: bound: seat b = T, by this server
    A->>C: call council {verb: say, ...}
    C->>N: threadId T
    N->>N: T holds seat b. Nothing else is asked
```

A code alone joins nobody: it has to come from the pane it was made for. So a code that leaks is useless elsewhere.

## Cases

| Case | What happens |
| --- | --- |
| **Joining** | As above. The pane that shows the session is known by `Shown` for Codex, and by the process for Claude Code |
| **Two Codex, one background server** | Two `threadId`s, two seats. Process and environment are not looked at |
| **Two Claude Code** | Two processes, two seats |
| **Several Councils in one repository** | A session holds one seat at a time. The seat leads to the Council, not the folder |
| **Subagents** | Of Claude Code: the same process, so the same seat. The hook events say that a subagent acts (`HookEvent::subagent`); `stand` and `propose` are then refused with `not_you`, as it has not read what it would sign. Of Codex: another `threadId`, no seat |
| **An agent started by an agent** (`claude -p` in a script) | `Runs::Nested` today. No seat |
| **`/clear`, new conversation** | Another session id. The seat is *someone new*: nothing signed carries over, the brief is sent, the person sees it |
| **`/compact`** | The same session. The brief is offered |
| **Resume in the same pane** | The same session id. Bound again after the check of `join`, without a code, if the person pressed *resume* in the Council |
| **Resume elsewhere** | The person is asked: "Codex is back in another tab. Is it still seat b?" |
| **Replacement** | The binding of the old one ends first. Then a new invitation. A late request of the old one gets `not_member` |
| **Restart of NyX** | All bindings are gone, as processes are. See [recovery](persistence-recovery.md#after-a-restart) |
| **Restart of the background server of Codex** | The pipe breaks, and the binding ends. If Codex starts another server for the session, which has to be tried, it is bound again by `threadId` and `Shown` |
| **The person types `nyx council` in a shell** | No agent above it. Only what reads (`list`, `read`, `log`, `export`) |
| **Revocation** | Detach, replace, close, or "kept on the Mac": at once, for the next request |

Bindings do not run out by time. They end with the process, the session or the seat.

## When it is not sure

| | Example | What is allowed |
| --- | --- | --- |
| **Client** | `threadId` from the tool server, and the pane shows that session | Everything a seat may do |
| **Process** | Claude Code above the command | The same |
| **Typed** | Codex without the tool server: it was not set up, or the person said no. It runs `nyx council` in its shell, with `CODEX_THREAD_ID` in the environment, which a command can set itself | Reads [what both were shown](#what-it-may-read). `say` and `evidence add`, marked "by its own word". **Not** `propose`, `answer`, `map`, `stand`, `reword`, `raise`, `contract`, `task`, `recall`: these bind, or give something private away. The person can confirm a single one with a key: "Is this from Codex?" It is not counted before |
| **None** | A process NyX cannot place | Refused, `not_member` |

### What it may read

Whoever says "I am seat b" and cannot show it may be anyone, the other agent as well. So it gets what the other agent may read too, and nothing else:

| | Client, Process | Typed |
| --- | --- | --- |
| Turns, decisions, evidence, tasks that were published to all | yes | yes |
| The brief | whole | Without private parts and without the phase "alone" |
| A **whisper** to this seat | yes | **no**, nor that there is one |
| **Sealed**: its own draft, and while an envelope is open anything in it | its own draft | **no** |
| **Private artifacts**: evidence not published yet, its experiments in draft, files the person gave to it alone | its own | **no** |
| [Memory](council-memory.md#who-may-read-it) of the project | if allowed | **no** |
| Pages of the inbox | its own | Own pages, private items left out |

- **The answer does not say that something was left out**, as that would give away that it exists. The person sees it: "2 things wait until Codex is known."
- The person cannot whisper to such a seat, nor ask it something sealed. The words stay in the field.
- A confirmation by the person is for one act. It opens no reading.
- It works in the other direction as well: a seat that was known and is not any more (the server ended) loses these at the next request.
- The check is made in one place, `visible_to(seat, sure)`, through which every answer, page, hook sentence and error goes. There is no second way to text.

So open talk works without the server. Thinking alone, whispers and signing need it, or the person for each act. The start says so before, and offers the setup.

## What is not promised

All programs of one user can read each other's files, attach to each other and speak to `nyx.sock`. A program that *wants* to play an agent can start from within its process. The checks here are against mistakes and
against a model that is led astray, which is what happens; they are no wall against hostile software. The [trust model](security.md) says what follows.

What holds even then: no request on the socket, from anyone, can approve, overrule, land, or change members and limits. Such acts do not exist there.

## Setting it up

`nyx setup codex` writes, next to what it has written for the status line, after it was asked for in the start of a Council or with `nyx setup codex --council`:

```toml
[mcp_servers.nyx]
tool_timeout_sec = 120

[mcp_servers.nyx.tools.council]
approval_mode = "approve"
```

The person sees these lines and what they mean first: "Codex will not ask before it speaks to the Council. It still asks for everything else." Without them Codex asks for each call; that works, and is tiresome.
For Claude Code the rule `Bash(nyx council:*)` is offered in the same way.

---

[Back to the Council README](README.md)
