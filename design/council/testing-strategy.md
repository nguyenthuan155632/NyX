# Testing strategy

Most of Council is rules over a list of events. So most of it can be tested without a window, an agent or a Mac.

| Level | What | Where |
| --- | --- | --- |
| Rules | `decide`, `apply`, envelopes, stances, limits | `crates/nyx-council`, unit tests |
| Properties | The [rules that always hold](domain-model.md#rules-that-always-hold), over random lists of acts of two to five seats, a person and a phone | the same, with a seed that is printed. Also with branches, and with each state compared to that of Replay |
| Old logs | One log of each version of the format is read and gives the state beside it | `crates/nyx-council/tests/logs/` |
| Canonical form | The same plan in another order, Unicode form or language of the system gives the same hash | the same |
| Identity | Two tool servers, two processes, one that lies about its session, a subagent, each case of [the table](participant-identity.md#cases) | `tests/council_identity.rs` |
| Socket | Two processes that play agents, a real `nyx.sock`, parked waits | `tests/council_socket.rs` |
| Memory | A list of 200 made-up decisions and 60 questions with what should be found | `crates/nyx-council` |
| Hooks | What is printed for each event of each client, compared with what its documentation shows | `crates/nyx-agents` |
| Git | Worktree, snapshot, join, conflict, broken off at each step. In a repository made for the test | `crates/nyx-git` |
| Drawing | Pictures of the seam in all forms, 2 to 5 lanes, 1 to 60 rows | `src/render/tests/council.rs` |
| Phone | Model and screens in all themes with `ComponentScreenshots`; lost connection, double tap, stale revision with `fake_mac` | `android/` |
| With real agents | By hand, with a list | `docs/` |

## Fake agents

`nyx-council-player` reads a script and behaves as an agent: answers, is late, repeats itself, lies about its seat, dies in the middle of a turn. Each of the [scenarios](scenarios.md) is such a pair of scripts. They run without
a model, cost nothing and give the same result each time.

## Failure, on purpose

| Broken | Expected |
| --- | --- |
| Each row of [broken off](persistence-recovery.md#broken-off-at-each-point), by `kill -9` at that point | After the start: all that was answered with `ok` is there, and nothing twice |
| The disk "forgets" what was not synced (a file system that drops it) | The same |
| A page is delivered, and the agent dies before its `ack` | The same page again |
| The same operation after 1,000 others and a restart | Done once |
| An approval for a revision that is gone, from the phone | Refused, with what changed |
| The last line cut at each byte | Opened, one line less |
| A byte changed in the middle | Read only up to there, said, copy kept |
| Disk full | Paused, no `ok` without a line |
| `kill -9` of `git merge` | Aborted and offered again |
| The bell is lost | The inbox still has it |
| The phone sends a ruling twice, with two connections | One ruling |
| Clock set back | Order by `seq` is not affected |

## Seal

A test that can only fail in one way: it seals a proposal that has a random word in it, then calls each command, as the other seat, as no seat and as a phone that is not told, with every argument it can think of, reads each answer, bell, error and hook output, and looks for
the word. It runs for each new verb by itself, since it takes the list of verbs from the parser. The same is done with a word in a whisper, and with names in a blind round.

## Regression tests of 2.1

`node prototype/regression.cjs` tests the rules in the simulated coordinator of the [prototype](prototype/README.md): 43 tests, without a browser. Each was also run against the parts of the second version, where all but two fail: those two check the setup and that a circle ends. They become tests of `crates/nyx-council` under the same names.

| | What must hold | Tests | In NyX it also needs |
| --- | --- | --- | --- |
| 1 | A new objective ends every approval; the old text does not bring it back; who signed stays; the person's decisions wait for the person; a sealed proposal is not carried over | 5 | Property: no part valid after `objective_changed` |
| 2 | Stale at any depth, through decisions and tasks; nothing else is touched; held tasks neither start nor end; done ones are not joined; same words, same approval; a circle ends | 6 | Property: held exactly if there is a way, against a slow and simple second version |
| 3 | An abstention is never agreement: with one yes, twice, with a ruling, after reopening | 3 | Property 2, with 2 to 5 seats |
| 4 | Known by its own word: no whisper, nothing sealed, nothing private, no signature that counts, nothing private sent | 4 | The test of the [seal](#seal), as a sender that is not known, for each verb, error and page |
| 5 | The target moves: apart, in files of the plan, rewritten, another one with and without the base | 5 | Real repositories; a target that moves between the question and the landing |
| 6 | Only approved contents; staged and unstaged work stays; another parent is refused; off by default | 4, and [commit.sh](feasibility/commit.sh): 11 | The same on macOS, with signing, LFS, hooks, `kill -9` at each step |
| 7 | 30 open questions do not keep the next item away; room for what is to be read; the same page without `ack` | 3 | Property 15 |
| | Waking needs consent and ends at its limit, and the news is kept; the memory needs project and company | 3 | `kill -9` between `rung` and the bell |
| | Consent, the limit and a pause are of the whole Council: one count over all branches, also one made from the past, and for requests that come at once; the past is only looked at. A limit or consent that changes is a change of the scope: no new task starts and nothing is joined until it is approved again, what runs goes on, and a used wake changes no approval | 8 | Two requests from two branches in the same moment, in the writer; `kill -9` between them |

## The lab

[feasibility/](feasibility/) runs the real clients against a model that is played. It finds out within minutes if a new version of a client still does what Council needs, without a login. It belongs to the tests of NyX when it is built.

## By hand, with the real clients

To be done with each new version of a client, in about 20 minutes:

1. Both join; new and running sessions. Two Codex at once; two Claude Code at once.
2. News arrives in each of the [states](agent-protocol.md#which-state-the-agent-is-in).
3. A word of the person stands half written in the prompt while the bell would ring. It must still be there, and not sent.
4. `/clear`, `/compact`, quit, resume.
5. A permission question stands open while news arrives.

## With people

Three things can only be learned from use. Each has a small trial before the surface is final:

| Question | Trial |
| --- | --- |
| Are the shapes of the threads understood without a legend? | Five people, the picture of the resting seam, "what is going on here?" Aim: four of five find the disputed rows |
| Is a decision made without reading all the turns? | Scenario G with the prototype; what was opened before deciding |
| Is the phone enough to decide? | Scenario E, on a real phone, standing |

## Running them

As `CLAUDE.md` of the repository says: four threads, only the tests of what was changed, no clean build. `cargo test -p nyx-council` should stay under 2 s, so that it is run.

---

[Back to the Council README](README.md)
