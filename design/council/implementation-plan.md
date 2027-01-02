# Implementation plan

The whole of V2, as one feature with one release. Milestones are for the order of work and for being sure, not a list of what may be left out.

## Release

**Nobody gets a part of Council.** The first design wanted to offer it after step 9, with recovery, phone, blind comparison, Pilot and voice still to come. That was wrong: without recovery a crash takes the work of an afternoon, and without the phone a question at night waits until morning.

| | Who has it | How |
| --- | --- | --- |
| M0 to M6 | Who builds it | `council.preview = true`, not in the guide, a word in the chip. Merged to `main` all the time, as it costs nothing when it is off |
| M7 | The person, for two weeks on real work in this repository | The same switch. Logs may still change; old ones are moved |
| Release | Everyone | The switch goes away. All of [the gates](#ready-for-release) are met |

After M7 the format of the log is fixed: version 1 is read for ever.

## Milestones

Sizes are S (days), M (one to two weeks), L (three to four), for one person who knows the code, and are guesses for the order only.

### M0. Be sure (S to M)

The [six open trials](feasibility-validation.md#still-open) on a Mac. Nothing else starts that rests on them.

| If it fails | Then |
| --- | --- |
| O1 the tool server of Codex cannot reach NyX | Codex speaks "by its own word", and the person confirms what binds |
| O2 models do not fetch after a bell | The sentence; then `Stop` only; if that fails as well the design has to be thought over |
| O3 the waiting hook dies over night | It is made new at the next event; else way 3 |
| O4 claims are bad | The form of `propose`, before any surface is built on it |

### M1. The core (L)

| Work | Files | Type |
| --- | --- | --- |
| Domain: types, `decide`, `apply`, `wants`, branches, revisions | `crates/nyx-council` (`act.rs`, `event.rs`, `state.rs`, `plan.rs`, `branch.rs`, `envelope.rs`, `limits.rs`, `wire.rs`, `past.rs`) | new |
| Log, bodies, state, index, damage | `src/council/store.rs`, `src/council/writer.rs` | new |
| Identity, parked requests | `src/instance.rs`, `src/instance/council.rs`, `src/council/binding.rs` | extend, new |
| Command and tool | `src/cli/council.rs`; `src/cli/codex_bar.rs` gets `tools/call` for `council` | new, extend |
| Waking, its consent and limit | `src/council/bell.rs`, `src/cli/agent.rs`, `crates/nyx-agents/src/setup/claude.rs`, `codex.rs` | new, extend |

**Checkpoint 1:** two real agents hold a sealed round and a debate from the command line; NyX is killed at each step of the writer and nothing that had `ok` is lost; two Codex are told apart.

### M2. The surface (L)

| Work | Files |
| --- | --- |
| A gap for one split | `src/panes.rs`, `src/app/win.rs`, `src/app/mouse.rs` |
| The figure, rest and compact form, chip | `src/ui/council/threads.rs`, `seam.rs`, `src/ui/titlebar.rs` |
| Start, Talk, Plan, Evidence, field, whisper, focused form | `src/ui/council/`, `src/app/council/`, `src/actions.rs` (`⇧⌘U`) |
| Rows as data, with role, name, state | `src/app/council/shown.rs` |

**Checkpoint 2:** the three journeys of the prototype up to the approval, with players; the figure is understood by four of five people without help.

### M3. Deciding and thinking further (L)

| Work | Files |
| --- | --- |
| All moves, confidence and its reasons, challenge, limits | `crates/nyx-council`, `src/app/council/moves.rs` |
| Approvals, comparing revisions | `crates/nyx-council/src/plan.rs`, `src/ui/council/approve.rs` |
| Branches, comparing, taking over | `branch.rs`, `src/ui/council/compare.rs` |
| Memory, its two consents, ADR, `recall` | `crates/nyx-council/src/memory.rs` (search, pure), `src/council/projects.rs` |
| Replay | `past.rs`, `src/ui/council/replay.rs` |
| Tripwires | `src/app/agents.rs`, where commands and their ends are heard |

**Checkpoint 3:** journey B whole; go back, branch, take over; a decision found again in another clone.

### M4. Building (L)

| Work | Files |
| --- | --- |
| Worktrees, snapshot, merge in one | `crates/nyx-git/src/worktree.rs` |
| Tasks, areas, contracts, joining, landing; the target and when it moves | `src/app/council/build.rs` |
| Commits for a seat, off by default | `crates/nyx-git/src/commit_for.rs` (an index of its own), `src/app/council/commit.rs` |
| Review and result, why lines | `crates/nyx-review/src/origin.rs`, `src/gitpanel/`, `src/ui/council/result.rs` |

**Checkpoint 4:** journey C whole in this repository, with a contract that changes, and a join that is broken off.

### M5. Beyond the window (L)

| Work | Files |
| --- | --- |
| Phone: feature, topics, requests, outbox of taps | `crates/nyx-remote` (`council.rs`, `topic.rs`, `request.rs`, `wire.rs`), `src/app/remote/council.rs` |
| Screens | `android/app/src/main/kotlin/dev/nyx/android/council/`, `design/` for `ThreadRail`, `PositionPair`, `HoldButton` |
| Pilot and voice | `src/pilot/destination.rs`, `src/app/pilot/` |

### M6. Comparing results (L)

Blind comparison and futures: one act on two pages, pictures, benchmark by turns, names. `src/app/swarm/`, `src/app/council/blind.rs`.

### M7. Hold (M)

Recovery with real programs, over versions; all aims measured; `docs/council.md`, shortcuts, configuration, command line, the lines in `docs/architecture.md`, the user guide; two weeks of use.

## What can be done side by side

```mermaid
flowchart LR
    M0[M0 Be sure] --> C1
    subgraph Core
      D[Domain] --> C1{{Checkpoint 1}}
      L[Log] --> C1
      I[Identity, waking] --> C1
    end
    F[Figure and gap] --> C2
    C1 --> S[Surface] --> C2{{Checkpoint 2}}
    C2 --> T[M3 Deciding] --> C3{{Checkpoint 3}}
    W[Worktrees in nyx-git] --> B
    C2 --> B[M4 Building] --> C4{{Checkpoint 4}}
    D --> R[Wire format for the phone] --> P
    C2 --> P[M5 Phone, Pilot, voice]
    C4 --> X[M6 Comparing]
    C3 --> H[M7 Hold]
    P --> H
    X --> H
    H --> Z([Release])
```

| Stream | Begins | Needs from others |
| --- | --- | --- |
| A. Domain and log | At once. No Mac needed | |
| B. Identity and waking | After M0 | The wire format of A |
| C. Figure, gap, surface | The figure at once; the rest after the types of A | `CouncilView` |
| D. Git | At once, for itself | |
| E. Phone | After the wire format, with `fake_mac` | |

## New and changed

| | |
| --- | --- |
| Protocol | The verb `council` of `nyx.sock`, parked requests; the tool `council` in the server of the status line; feature `council` of the phone |
| On disk | `councils/`, `projects/` ([persistence](persistence-recovery.md)); an optional entry for a tab in `session.toml` |
| Configuration | `[council]` ([architecture](architecture.md#configuration)) |
| Crates | No new ones from outside: `sha2`, `serde_json` and `toml` are in NyX already |

**Compatibility.** An older NyX ignores the folders and the entry. An older phone is sent nothing. A log of a newer NyX is opened read only. Who does not run `nyx setup` again has way 3 of waking. **Migration:** nothing that exists is changed. During the preview logs of an older format are converted at opening, with a copy kept.

## Testing and measuring

[Testing](testing-strategy.md) and [performance](performance.md) say how. Each milestone adds its rows to the list of breaks, and its numbers. `cargo test -p nyx-council` stays under 2 s. As `CLAUDE.md` asks: four threads, only what was changed.

## Risks

| Risk | Likely | Bad | What is done |
| --- | --- | --- | --- |
| A client changes its hooks, `queue` or `_meta` | High | Medium | Three ways of waking; the lab for each version; "by its own word" |
| Models do not keep to it, or write poor claims | Medium | High | M0 comes first. Few verbs, short brief |
| It becomes too much to look at | Medium | High | Three words in the head, one list of branches, no permanent rows. Checkpoint 2 with people |
| Two models agree politely | Medium | High | Two maps, reasons for a change, challenge. Measured after ten Councils |
| Two builds are too much for a Mac | Medium | Medium | Threads limited, one build check at a time |
| The one resize flickers | Unknown | Medium | The surface lies over the panes instead |
| The simple search of the memory misses too much | Medium | Low | Words with synonyms; counted in M7 |
| `App` grows | Certain | Low | Rules in the crate, effects in `App` |

## Done, for each part

A part is done when: it does what its document says, **also in the lines that begin with "if"**; its failures are tests; it works with the keys alone; its rows have a name and a state; it is in the guide; its cost is measured.

## Ready for release

- [ ] The seven scenarios with players, in the tests. A, B and F by hand with both real programs on macOS
- [ ] The three journeys by someone who did not build it
- [ ] Every row of [broken off](persistence-recovery.md#broken-off-at-each-point), each as a test
- [ ] The test of the seal over all verbs, both ways in, and the phone
- [ ] Two Codex and two Claude Code at once are never taken for each other
- [ ] No act for approving, overruling, landing or widening can be reached from the socket, the tool or a hook
- [ ] All [aims](performance.md) are measured, and those that were missed are written down
- [ ] All [regression tests of 2.1](testing-strategy.md#regression-tests-of-21), in the crate
- [ ] Nothing of Council writes to a terminal
- [ ] NyX without a Council: start, rest and frames as before
- [ ] Nothing in [requirements coverage](requirements-coverage.md) is "designed, technically unverified" without a result

---

[Back to the Council README](README.md)
