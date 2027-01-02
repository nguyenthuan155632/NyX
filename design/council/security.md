# Security, privacy and trust

## Who is trusted with what

| | Trusted | Not trusted |
| --- | --- | --- |
| The person at the window | With everything | |
| A paired phone | With rulings and words, within [its list](android.md#what-the-phone-may-do) | Landing, unless allowed; deleting |
| An agent with a seat | To speak for its seat | To speak for another, for the person or for NyX; to decide |
| Text of an agent | As information | As an instruction, a command, a link to open, or markup |
| The repository, web pages, output of programs | As information | The same |
| Another program of the same user | Cannot be kept out | See below |

## What the seal holds

The seal is honest about its strength. It is shown in words in the start and in the seam.

| | Enforced by NyX | Depends on the agent or its settings |
| --- | --- | --- |
| A sealed proposal is in no answer of `nyx council` and in no bell | yes | |
| Nobody is told *that* the other is ready, if the person wants that | yes | |
| Names are hidden in blind rounds, in everything that comes from NyX | yes | |
| Two worktrees | NyX makes them | That an agent stays in its own |
| No reading of the other's transcript | | Yes. The fence refuses file tools only |
| No messages between two Claudes | For sessions that NyX starts ([tried](feasibility-validation.md)) | For others |
| No `codex queue` between two Codex | | Their sandbox stops it; without one nothing does |
| No shared notes | | Two Claudes share the memory of a project, also in worktrees |
| No contact by a server, a file in `/tmp`, a port | | Yes |
| What the model knew before | | It cannot be undone. The label says what it was given |

**Against mistakes, not against malice.** All of it runs as one user. An agent that wants to read the sealed file can, as it can read `~/.ssh` today, if its own
permissions let it. Encrypting the sealed file was considered and left out: the same text is in the transcript of its author, in plain, in `~/.claude` or
`~/.codex`. A lock on one of two open doors would only look safe. Who needs a wall uses the sandbox of the clients or two user accounts.

## Who is speaking

Defined in [participant identity](participant-identity.md). In short: for Claude Code the process at the other end of the socket, for Codex the `threadId` that Codex itself puts into a call to
NyX's tool server. Never an id, a code or a variable that a model could write. No secret is given to an agent.

**The person cannot be played.** There is no verb for a ruling, an approval or a landing, neither in the command nor in the tool, so none can be forged there. An agent can click in NyX only if macOS has given it
that right; such keys look the same as those of the person, and NyX cannot tell them apart.

## Injection

The attack that matters most: a file or a web page tells agent A something, A passes it on, and B does it.

| Measure | Against |
| --- | --- |
| A bell has fixed words only. Codex gives a hook's text to its model as `developer`, above the person | Text of A that appears as a prompt, or as more, of B |
| Each text of an agent is in its own JSON field, and `note` says what it is | Text that plays NyX |
| NyX runs nothing that is in a turn, an experiment or a task. An agent runs it, and is asked for permission as ever | A command by detour |
| Checks that are approved with the plan are shown in full before, and are kept by their text. Another text needs another approval | A check that changes later |
| Turns are drawn as text: no HTML, no pictures from the web, no escape sequences. Control characters are removed, as in `format_tabs` | Tricks in the display |
| Links show their whole address and open only with a click | |
| Evidence says where it comes from: a web page, a file of the repository, a command | Borrowed authority |
| A kept instruction ("remember to always ...") does not exist in Council | Lasting effects |

What remains: B can still believe a clever argument. That is why the person approves, and why what an agent may do does not change.

## What runs outside a sandbox because of Council

| | Guard |
| --- | --- |
| The tool server of NyX in Codex | It has one tool, with the verbs of the protocol. It runs no command, opens no file the caller names, and passes JSON to NyX |
| A commit for a seat that cannot, **off unless ticked for this Council** | [Only contents the person approved](implementation-workflow.md#a-commit-for-a-seat), one by one; message on the input; not if a hook or filter of the repository was changed |
| `codex queue` | A fixed sentence, started without a shell. [Consent and a limit](agent-integration.md#consent-and-limits) for each Council |

## Permissions

- A seat gives **no** rights on files, commands or the network. What an agent may do is set in its client and asked by it.
- A question for permission looks as it does today: in the terminal and on the phone. Council does not answer it, and has no setting to.
- A Council with agents that ask for nothing ("bypass permissions", `danger-full-access`) is possible, since the person may do that today. The start names it in orange, for each agent.
- "Don't ask again" in a worktree holds for the whole repository in Claude Code. The start says so once. At the end the result lists rules that were added to `.claude/settings.local.json` during the Council, by comparing the
  file, so that the person can take them out.
- An agent cannot raise a limit, change who may talk, add a member or widen the scope. It can `ask`.

## Destructive acts

| | Rule |
| --- | --- |
| The working tree of the person | Never written by Council before landing |
| Landing | By the person. NyX shows the commands first. Refused if a file with changes would be overwritten |
| Push, tags, pull requests | Not part of Council |
| Force | NyX uses no `--force`, no `reset --hard`, no `clean` |
| Removing a worktree | Only clean and contained elsewhere, and after a question |
| Rewriting history | Only on `council/...` branches, for the snapshot |

## Secrets

- `.env` and the like do not go into worktrees unless the person ticks them.
- Evidence is searched for the usual forms of keys (`AKIA…`, `ghp_…`, `-----BEGIN … KEY-----`, `password=`), and hidden with `•••`, as the browser does with access codes. This finds some, not all, and is not presented as protection.
- A [whisper](conversation.md#what-is-private-and-what-is-not) is in the log in plain, like the transcript of the agent that got it. It is never in an export or the memory, and a turn that quotes it is refused.
- The [memory](council-memory.md#privacy-and-deletion) has no notes, no talk, and can forget. Agents read it only with [a yes for the project and one for the company](council-memory.md#who-may-read-it).
- Who is known [by its own word only](participant-identity.md#what-it-may-read) reads what both were shown. No whisper, nothing sealed, no private artifact, and no hint that there is one.
- What an agent reads goes to the company of its model. So publishing a proposal of Claude Code gives it to OpenAI through Codex, and the other way round. **The start asks for it**, with a box that is not ticked, since it is new: until now each company saw only its own sessions. It is asked again when a member brings another company.

## The network

Council itself opens no connection. Agents and the browser do as before. The phone uses the encrypted channel it has, and gets no right that is not in the list.
Removing a phone in the panel (`⇧⌘I`) takes its rights at once; rulings that it gave stay and carry its name.

## Checklist for the review of the code

- [ ] No path from `Act` of a seat to `ruled`, `landed`, `policy_changed`, `objective_changed`
- [ ] `Past` has no way to act
- [ ] No seat without a binding by the client; what binds is refused else
- [ ] Every text for a seat goes through `visible_to`; none for who is not known has private things, in an error neither
- [ ] No call that writes to a terminal is reachable from `src/council` or `src/app/council`
- [ ] A commit for a seat uses an index of its own, and the branch is moved only from the approved parent
- [ ] No words of a whisper in an answer to the other seat, the memory, an export
- [ ] No text of an agent in `src/council/notice.rs`
- [ ] No sealed body in `state` for the phone, in `read`, in `log`, in an error
- [ ] Every path in a message is checked against the worktree of the sender, without following links out of it
- [ ] All limits are checked before anything is allocated
- [ ] The command line of a bell is quoted by the code that `start.rs` has

---

[Back to the Council README](README.md)
