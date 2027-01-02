# Requirements coverage

Every requirement of both briefs, where it is designed, and how sure it is. The number is that of the section in the brief; `V` is the second one, `R` the review of version 2.

| Status | Means | Count |
| --- | --- | --- |
| Fully designed | Behaviour, owner, type, interaction or verb, failure and check are written down. **Nothing of it is built** | 95 |
| Designed, technically unverified | The same, but it rests on something that has not been seen to work, or only on Linux | 16 |
| Partially specified | Something is missing, and named | 1 |
| Needs a product-owner decision | Works either way; the person has to choose | 0 |
| Blocked by an external limitation | The best that can be done is designed; the limit is outside NyX or Council | 2 |

In all 114.

## First brief

| ID | Requirement | Design document | Domain component | UI or protocol | Validation method | Status | Remaining risk | Milestone |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1.1 | Think alone, reveal together | [collaboration-lifecycle](collaboration-lifecycle.md), [discussion-mechanics](discussion-mechanics.md) | `Envelope` | Reveal, `propose` | Seal test; scenario A | Fully designed | Agents may look around; fence only | M1 |
| 1.2 | Invent together, run experiments, build, cross-review, one result | [discussion-mechanics](discussion-mechanics.md), [implementation-workflow](implementation-workflow.md) | `Turn`, `Experiment`, `Task` | Talk, Plan, result | Scenarios A to C | Fully designed | – | M3 |
| 1.3 | Person takes part by text, voice, selection, code, page, diff, phone | [interaction-design](interaction-design.md), [android](android.md) | `Actor::Person`, `Ref` | Field, Pilot, Fn, phone | By hand, per source | Fully designed | – | M2 |
| 1.4 | Person controls what crosses the boundary | [conversation](conversation.md), [collaboration-lifecycle](collaboration-lifecycle.md) | `Envelope`, `Policy` | Seam ground, receivers | Seal test | Fully designed | – | M1 |
| 2.1 | Repository inspected, five kinds of capability kept apart | [repository-analysis](repository-analysis.md), [feasibility-validation](feasibility-validation.md) | – | – | Links checked against `6f00d2c` | Fully designed | Repository moves on | M0 |
| 3.1 | Two running panes, one pane, fresh sessions | [collaboration-lifecycle](collaboration-lifecycle.md) | `Seat`, `Occupant` | Start | Players; by hand | Fully designed | – | M2 |
| 3.2 | Same program twice, with other model or instruction | [collaboration-lifecycle](collaboration-lifecycle.md), [participant-identity](participant-identity.md) | `Occupant` | Start, line Members | Identity tests with two Codex | Designed, technically unverified | macOS not tried | M1 |
| 3.3 | Attach to repository, branch, workspace | [collaboration-lifecycle](collaboration-lifecycle.md), [implementation-workflow](implementation-workflow.md) | `scope` of the revision | Start, line Where | Git tests | Fully designed | – | M4 |
| 3.4 | Earlier conversation as context | [collaboration-lifecycle](collaboration-lifecycle.md) | `Knowledge` | Start, line They know | Players | Fully designed | – | M2 |
| 3.5 | Replace, detach, suspend, resume, close with artifacts kept | [collaboration-lifecycle](collaboration-lifecycle.md), [persistence-recovery](persistence-recovery.md) | `Occupant`, `Over` | Surface, phone | Scenario F | Fully designed | Resume on macOS | M1 |
| 3.6 | More than two participants | [collaboration-lifecycle](collaboration-lifecycle.md), [architecture](architecture.md) | `Vec<Seat>` | One thread for each | Property tests with 2 to 5 | Partially specified | Interface for 3 to 5 described, not drawn | M3 |
| 3.7 | Identity visible, hidden, configurable | [discussion-mechanics](discussion-mechanics.md) | `Lane` names | X and Y | Name test | Fully designed | Style gives hints | M3 |
| 4.1 | Four modes, one model, change without loss | [collaboration-lifecycle](collaboration-lifecycle.md) | `Mode`, `Phase` | `m` | Scenarios A to D; property test | Fully designed | – | M3 |
| 5.1 | Private session, context, drafts; shared context, artifacts | [collaboration-lifecycle](collaboration-lifecycle.md), [conversation](conversation.md) | `Envelope`, `Note` | Sharing line | Seal test | Fully designed | – | M1 |
| 5.2 | Leaks by repository, folders, files, memory, branches, transcripts, tasks, browser | [agent-integration](agent-integration.md), [security](security.md) | Fence | Start: the seal in words | Lab; by hand | Blocked by an external limitation | Same user can read all; two Claudes share memory | M1 |
| 5.3 | No hidden reasoning is needed | [agent-protocol](agent-protocol.md) | Claims, turns only | – | Review of fields | Fully designed | – | M1 |
| 5.4 | The boundary can be seen | [interaction-design](interaction-design.md) | `Form`, sharing | Dark ground between threads | Trial with five people | Designed, technically unverified | Is it understood? | M2 |
| 6.1 | Structured proposals with all 12 fields | [agent-protocol](agent-protocol.md), [domain-model](domain-model.md) | `Claim`, `ClaimKind` | `propose` | O4: real claims | Designed, technically unverified | Quality of claims | M0 |
| 6.2 | Slow, blocked, failed, changed objective, part, another round | [collaboration-lifecycle](collaboration-lifecycle.md), [approval-revisions](approval-revisions.md) | `Opens`, `held_back` | Reveal now, hold back | Players for each; regression 1 | Fully designed | – | M1 |
| 7.1 | Living plan with all 12 kinds of row | [living-plan](living-plan.md) | `Decision` | The figure | Render tests | Fully designed | – | M2 |
| 7.2 | Provenance, original proposals, history | [living-plan](living-plan.md), [replay](replay.md) | `Revision`, `Ref` | `o`, `h` | Property test | Fully designed | – | M2 |
| 7.3 | Similar is not agreed; both confirm | [living-plan](living-plan.md) | Two maps, `Stance` by hash | `map`, `stand` | Planted wrong wording | Designed, technically unverified | Signed too easily? Open question 6 | M1 |
| 7.4 | Works when large | [living-plan](living-plan.md), [interaction-design](interaction-design.md) | Folding, sections | `n` `p` | Render with 60 rows | Fully designed | – | M2 |
| 8.1 | Four forms of the divider | [interaction-design](interaction-design.md) | `Form` | Seam | Render; resize test | Designed, technically unverified | Flicker, O6 | M2 |
| 8.2 | Topics, threads, replies, mentions, unread, activity | [conversation](conversation.md), [discussion-mechanics](discussion-mechanics.md) | `Topic`, `Turn.re` | Talk | Journeys | Fully designed | – | M2 |
| 8.3 | Discussion to source and back | [alternatives](alternatives.md), [conversation](conversation.md) | `Ref::Terminal`, `Lines` | `w`, `g w` | By hand | Designed, technically unverified | Scrolling the clients, open question 10 | M2 |
| 8.4 | Keyboard, mouse, trackpad, voice | [interaction-design](interaction-design.md) | `Hit::Council` | Key tables | By hand | Fully designed | – | M2 |
| 8.5 | Narrow, several Councils, nested splits | [interaction-design](interaction-design.md) | Common parent split | Narrow form | Layout tests | Fully designed | – | M2 |
| 8.6 | Accessible, less motion | [interaction-design](interaction-design.md) | Rows as data | `nyx council read` | Keys only; contrast computed | Blocked by an external limitation | NyX has no accessibility tree | M2 |
| 9.1 | All 12 acts of the person | [collaboration-lifecycle](collaboration-lifecycle.md), [conversation](conversation.md) | `Ruling`, `Note`, `Policy` | Keys, field | Journeys | Fully designed | – | M2 |
| 9.2 | Changed requirements invalidate what rests on them | [living-plan](living-plan.md), [approval-revisions](approval-revisions.md) | `rests_on`, hashes | To be confirmed | Regression 1 and 2; property | Fully designed | – | M3 |
| 10.1 | Sealed opinion, with what they knew | [discussion-mechanics](discussion-mechanics.md) | `Envelope`, `Knowledge` | `s` | Seal test | Fully designed | – | M3 |
| 10.2 | Switch sides | [discussion-mechanics](discussion-mechanics.md) | `Turn.assigned` | `x` | Property 4 | Fully designed | – | M3 |
| 10.3 | Prove it, repeatable, with limits | [discussion-mechanics](discussion-mechanics.md) | `Experiment`, `Evidence` | `E` | Scenario A | Fully designed | Limits of threads are asked for, not enforced | M3 |
| 10.4 | Third idea | [discussion-mechanics](discussion-mechanics.md) | Claim with two parents | `I` | Scenario A | Fully designed | – | M3 |
| 10.5 | Silent objection that becomes something | [discussion-mechanics](discussion-mechanics.md) | `Concern` | `--concern` | Scenario B | Fully designed | – | M3 |
| 10.6 | Blind evaluation | [discussion-mechanics](discussion-mechanics.md), [implementation-workflow](implementation-workflow.md) | Names hidden | X, Y | Name test | Fully designed | – | M6 |
| 10.7 | Reconsideration, deadlock with seven ways | [discussion-mechanics](discussion-mechanics.md) | `Envelope`, limits | Card | Scenario G | Fully designed | – | M3 |
| 11.1 | Decision lifecycle, 13 words | [collaboration-lifecycle](collaboration-lifecycle.md) | `Decision` | Words, signs | Property 2 | Fully designed | – | M1 |
| 11.2 | Silence, absence, timeout, abstention are not consent | [collaboration-lifecycle](collaboration-lifecycle.md), [approval-revisions](approval-revisions.md) | "No answer", `Abstain` | Who abstains is named | Property 2; regression 3 | Fully designed | – | M1 |
| 11.3 | Overriding, dependencies, stale, competing updates | [collaboration-lifecycle](collaboration-lifecycle.md), [approval-revisions](approval-revisions.md) | `Ruling`, hashes, one walk | `stale_revision`, `held` | Property 3, 5, 9; regression 2 | Fully designed | – | M1 |
| 11.4 | Record of each decision | [collaboration-lifecycle](collaboration-lifecycle.md), [council-memory](council-memory.md) | `Remembered` | Plan, ADR | Snapshot of the text | Fully designed | – | M3 |
| 12.1 | Ownership, contracts, areas, progress | [implementation-workflow](implementation-workflow.md) | `Task`, `Area` | Board | Scenario B | Fully designed | – | M4 |
| 12.2 | Worktrees | [implementation-workflow](implementation-workflow.md) | `Worktree` in nyx-git | – | Git tests | Fully designed | New in NyX | M4 |
| 12.3 | Renegotiation without stopping the rest | [implementation-workflow](implementation-workflow.md), [approval-revisions](approval-revisions.md) | Held tasks | Contract topic | Journey C | Fully designed | – | M4 |
| 12.4 | Integration, validation, conflicts | [implementation-workflow](implementation-workflow.md) | `join_began`, `join_ended` | Board | Broken off at each step | Fully designed | – | M4 |
| 12.5 | The person's changes, history, identity, rules | [implementation-workflow](implementation-workflow.md) | Snapshot, `CommitApproval` | Landing, the look at a commit | Git tests; `commit.sh`; regression 6 | Fully designed | Signing, LFS, macOS not tried | M4 |
| 13.1 | Cross-review on lines, verified by the finder | [implementation-workflow](implementation-workflow.md) | `Origin::Council` | Review view, Git panel | Scenario B | Fully designed | – | M4 |
| 13.2 | Final result and the way back from a line | [implementation-workflow](implementation-workflow.md) | Patch ids | `g w` | By hand | Fully designed | – | M4 |
| 14.1 | All phone acts | [android](android.md) | Feature `council` | Screens | `fake_mac` | Fully designed | – | M5 |
| 14.2 | Notes, offline, reconnect, duplicates, size, battery | [android](android.md), [delivery-guarantees](delivery-guarantees.md) | `op`, topics | Phone | Lost link tests | Fully designed | Sizes not measured | M5 |
| 15.1 | Pure crate, coordinator, events, no third model | [architecture](architecture.md) | `nyx-council` | – | Unit, property | Fully designed | – | M1 |
| 15.2 | What is by rule, what is judged | [architecture](architecture.md) | Table | – | Review | Fully designed | – | M1 |
| 16.1 | Protocol: output, discovery, capabilities, ids, order, errors, size | [agent-protocol](agent-protocol.md) | `wire` | Verbs | Socket tests | Fully designed | – | M1 |
| 16.2 | News in each of seven states | [agent-protocol](agent-protocol.md), [agent-integration](agent-integration.md) | Inbox, bells | – | Lab, both clients | Designed, technically unverified | macOS; O1, O3 | M0 |
| 16.3 | No reliance on screen text, no unsafe input | [agent-integration](agent-integration.md) | `codex queue`, hook | – | Lab | Fully designed | – | M1 |
| 17.1 | Four policies, who may interrupt, limits, budgets, loops | [collaboration-lifecycle](collaboration-lifecycle.md), [discussion-mechanics](discussion-mechanics.md) | `Policy`, `Brings` | Start | Players that loop | Fully designed | Cost of Codex is seldom told | M1 |
| 17.2 | No agent widens its rights | [security](security.md), [collaboration-lifecycle](collaboration-lifecycle.md) | No such acts | – | Checklist; tests | Fully designed | – | M1 |
| 18.1 | Trust model, injection, secrets, retention | [security](security.md) | `Actor` | – | Checklist | Fully designed | – | M7 |
| 18.2 | Reliable in 13 kinds of failure | [persistence-recovery](persistence-recovery.md), [delivery-guarantees](delivery-guarantees.md) | Log | Recover | Fault injection | Fully designed | – | M1 |
| 19.1 | Performance, aims apart from results | [performance](performance.md) | – | – | As listed | Designed, technically unverified | Nothing is built | M7 |
| 20.1 | 26 states, annotated, all kinds of state | [user-experience](user-experience.md) | – | Still and live prototype | Rendered, looked at | Fully designed | – | M2 |
| 20.2 | Dark and light | [interaction-design](interaction-design.md) | Colours | Prototype | Contrast computed | Fully designed | NyX has no light look | M2 |
| 21.1 | Five original ideas, weighed | [alternatives](alternatives.md) | Tripwire and others | – | Read again | Fully designed | – | M3 |
| 22.1 | Scenarios A to G | [scenarios](scenarios.md) | – | – | Scripts for players | Fully designed | – | M1 |
| 23.1 | Written package, diagrams | [README](README.md) | – | – | All diagrams drawn, links checked | Fully designed | – | – |
| 24.1 | Full implementation plan | [implementation-plan](implementation-plan.md) | – | – | Read again | Fully designed | Sizes are guesses | – |
| 25.1 | Review from eight roles, matrix | [design-review-v2](design-review-v2.md) | – | – | Read again | Fully designed | – | – |

## Second brief

| ID | Requirement | Design document | Domain component | UI or protocol | Validation method | Status | Remaining risk | Milestone |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| V1 | Newest repository, all references | [repository-analysis](repository-analysis.md) | – | – | Script over all links and paths | Fully designed | – | – |
| V2 | Informal talk that becomes structured; manner of each agent kept | [conversation](conversation.md), [agent-integration](agent-integration.md) | Open `Turn` | Talk, brief for open talk | Journey B; with real models | Designed, technically unverified | Do models talk well with it? O2 | M0 |
| V3.1 | Conversation with its 13 abilities | [conversation](conversation.md) | `Turn`, `Note`, `idea` | `g c` | Journey B | Fully designed | – | M2 |
| V3.2 | Plan, and from a decision to where it was said | [living-plan](living-plan.md), [conversation](conversation.md) | `Ref::Turn` | "Where it was said first" | Journey B | Fully designed | – | M2 |
| V3.3 | Evidence, both directions, for and against | [conversation](conversation.md) | `Evidence.about` | `g e` | Journey A | Fully designed | – | M2 |
| V3.4 | Defaults; place, choice and focus are kept | [conversation](conversation.md), [interaction-design](interaction-design.md) | View state per branch | Head | Prototype test | Fully designed | – | M2 |
| V4.1 | Whisper: receiver, keys, voice, look, history, publishing | [conversation](conversation.md) | `Note` | `⇥`, `⌥1`, `P` | Prototype test | Fully designed | – | M2 |
| V4.2 | Independence told truthfully, sealed and blind rounds | [conversation](conversation.md), [participant-identity](participant-identity.md) | `guided`, `Knowledge`, `visible_to` | "After private advice" | Word test; regression 4 | Fully designed | An agent can tell the sense of it | M3 |
| V5.1 | Forking from message, proposal, decision, past; naming | [discussion-branches](discussion-branches.md) | `Branch` | `B` | Prototype test | Fully designed | – | M3 |
| V5.2 | Compare, import, combine, merge, archive, contradictions | [discussion-branches](discussion-branches.md) | Hashes, `taken_over` | `=`, `t` | Journey B; property 10 | Fully designed | – | M3 |
| V5.3 | An agent cannot forget: who sits in a branch | [discussion-branches](discussion-branches.md) | `Who` | Choice at the fork | Review | Fully designed | – | M3 |
| V5.4 | One mechanism with Futures, seal, witness, blind | [discussion-branches](discussion-branches.md) | Separate, seal | – | Read again | Fully designed | – | M6 |
| V6 | Confidence, reasons, patterns | [conversation](conversation.md) | `Confidence`, `Because` | Positions | Journey A | Fully designed | Models are badly calibrated | M3 |
| V7.1 | Memory of the project, retention | [council-memory](council-memory.md) | `Remembered` | `g m` | Survives deleting a Council | Fully designed | – | M3 |
| V7.2 | Project identity: moved, worktrees, clones | [council-memory](council-memory.md) | Key | Asked when in doubt | Git tests | Fully designed | – | M3 |
| V7.3 | Deterministic search, not in sealed rounds | [council-memory](council-memory.md) | Points | `recall` | 60 questions | Designed, technically unverified | May miss too much | M3 |
| V7.4 | Reuse, challenge, supersede, ADR, delete | [council-memory](council-memory.md) | `MemState` | Buttons, two consents | Prototype test; regression | Fully designed | The company behind a changed address is not known | M3 |
| V8 | Replay, read only, sealed as then, branch from it | [replay](replay.md) | `Past` | `g h` | Same as live at each `seq` | Fully designed | – | M3 |
| V9 | Challenge the consensus, offered with care, can be off | [conversation](conversation.md) | Envelope with two tasks | At the approval | Prototype | Fully designed | – | M3 |
| V10 | Agreement, ruling, approval kept apart; prototype corrected | [approval-revisions](approval-revisions.md) | `word` from facts | Counts | Test: approval changes no position | Fully designed | – | M3 |
| V11 | Immutable plan revision, in part, stale, from two devices | [approval-revisions](approval-revisions.md) | `PlanRevision`, `Approval` | Changed part only | Canonical form; regression 1, 2, 5 | Fully designed | – | M3 |
| V12 | Identity and transport, what who is not known may read | [participant-identity](participant-identity.md) | `Binding`, `Sure` | Tool `council` | Lab: two Codex; regression 4 | Designed, technically unverified | macOS; restart of the server | M0 |
| V13 | Delivery in four states, all cases, never blocked | [delivery-guarantees](delivery-guarantees.md) | `Inbox` | `page`, `ack`, `still` | Fault injection; regression 7 | Fully designed | – | M1 |
| V14 | Lasting idempotency | [delivery-guarantees](delivery-guarantees.md) | `ops` | `op` | 1,000 operations and a restart | Fully designed | – | M1 |
| V15 | `ok`, order, recovery of seven cases and more | [persistence-recovery](persistence-recovery.md), [delivery-guarantees](delivery-guarantees.md) | Writer | Recover | Fault injection | Fully designed | Drives that lie | M1 |
| V16.1 | Order of waking, consent, limits; no typing | [agent-integration](agent-integration.md) | `Bell`, `Wakes` | Start | Lab; regression | Designed, technically unverified | macOS; hours at rest | M0 |
| V16.2 | V1 to V8 tried, told apart from what was read | [feasibility-validation](feasibility-validation.md) | – | – | Lab, can be repeated | Designed, technically unverified | Linux, played model | M0 |
| V17 | Phone: impact, talk, whisper, branches, past, since last time | [android](android.md) | `CouncilAct` | Screens | `fake_mac` | Fully designed | Only approval and overview are drawn for V2 | M5 |
| V18 | Live prototype, three journeys, reset, tested | [prototype/README](prototype/README.md) | – | Prototype | 61 checks in a browser, 43 of the rules | Fully designed | – | – |
| V19 | Defaults, the same everywhere | [open-questions](open-questions.md), [architecture](architecture.md) | Configuration | Start | Read for contradictions | Fully designed | – | – |
| V20 | Costs by moment, aims, no needless store | [performance](performance.md), [architecture](architecture.md) | One log | – | As listed | Designed, technically unverified | Nothing is built | M7 |
| V21 | Critical review from nine roles | [design-review-v2](design-review-v2.md) | – | – | Read again | Fully designed | – | – |
| V23 | One release, milestones, gates | [implementation-plan](implementation-plan.md) | – | – | Gates | Fully designed | – | – |
| V24 | This matrix | – | – | – | Read again | Fully designed | – | – |

## Review of version 2

| ID | Requirement | Design document | Domain component | UI or protocol | Validation method | Status | Remaining risk | Milestone |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| R1 | A new objective ends all approvals it affects | [approval-revisions](approval-revisions.md) | `objective` in each part | To be confirmed | Regression 1: 5 tests | Fully designed | Confirming is work for the person | M1 |
| R2 | Stale goes through dependencies to any depth; the rest goes on | [approval-revisions](approval-revisions.md), [implementation-workflow](implementation-workflow.md) | One walk over `rests_on`, `needs`, `carries_out` | *changed*, *waits*, *held* | Regression 2: 6 tests | Fully designed | Agents may leave out a dependency | M1 |
| R3 | An abstention is never agreement | [collaboration-lifecycle](collaboration-lifecycle.md), [approval-revisions](approval-revisions.md) | `Say::Abstain` | Named, stays open | Regression 3: 3 tests | Fully designed | – | M1 |
| R4 | Who is not known reads shared things only | [participant-identity](participant-identity.md), [security](security.md) | `visible_to` | "2 things wait" | Regression 4: 4 tests | Fully designed | Same user: no wall against hostile programs | M1 |
| R5 | Approval when the base or the target changes | [approval-revisions](approval-revisions.md) | `Ground`, `touched`, `line` | Eight cases | Regression 5: 5 tests | Fully designed | A change in another file can matter; only the checks see it | M4 |
| R6 | A commit for a seat has approved contents only | [implementation-workflow](implementation-workflow.md), [feasibility-validation](feasibility-validation.md) | `CommitApproval` | The look at a commit | Regression 6: 4 tests; `commit.sh`: 11 | Designed, technically unverified | Signing, LFS, submodules, macOS | M4 |
| R7 | Waiting items never block a page | [delivery-guarantees](delivery-guarantees.md) | `Inbox` | `still`, `due` | Regression 7: 3 tests | Fully designed | – | M1 |
| R8 | References at the newest commit | [repository-analysis](repository-analysis.md) | – | – | Script over links, paths, headings | Fully designed | Repository moves on | – |
| R9 | Waking with consent for each Council and limits | [agent-integration](agent-integration.md) | `Wakes`, `rung` | Start, seam | Regression: 2 tests | Designed, technically unverified | Cost of Codex is seldom told; macOS | M1 |
| R10 | No typing, no Return | [agent-integration](agent-integration.md), [security](security.md) | None | Way 3 | Checklist: no way to a terminal | Fully designed | – | M1 |
| R11 | Commits for a seat are off by default | [implementation-workflow](implementation-workflow.md), [collaboration-lifecycle](collaboration-lifecycle.md) | `commits_for_seats` | Start, not ticked | Regression 6 | Fully designed | – | M4 |
| R12 | Memory needs a yes for project and company | [council-memory](council-memory.md) | `Grant` | *Memory* | Regression: 1 test | Fully designed | As V7.4 | M3 |

## Checks that were made over all documents

| Check | Result |
| --- | --- |
| Every link, every heading that is linked, every path and name of NyX that is said to exist | By script, at `6f00d2c`. What does not exist is marked new in [architecture](architecture.md#the-parts) |
| Every Mermaid diagram | Drawn |
| One source for each term | The table in the [README](README.md#where-each-thing-is-defined) |
| Contradictions of the first design | Found and removed: [review](design-review-v2.md#what-was-wrong), [version 2.1](design-review-v2.md#version-21) |

---

[Back to the Council README](README.md)
