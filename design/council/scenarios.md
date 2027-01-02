# Scenarios

Seven walks through the whole. Three of them can be played in the [prototype](prototype/README.md): A and part of E as *Debate*, C as *Ideas*, B as *Build*. Messages are shortened, and numbers are examples. `→` is what an agent sends, `←` what it gets, `·` an event, `▣` what the person sees. Each is also a script for the [fake agents](testing-strategy.md#fake-agents).

## A. Two architectures

*Objective: "The phone can work on findings without a connection, and both agree again when it is back." Mode Debate, then Build. Checkpoints. Claude Code and Codex, each in its own worktree.*

**Alone.** Both get the same brief.

```text
· 4   asked e1: proposals of a, b, opens when all are in
→ a   nyx council propose   6 claims: operations with ids, in order
· 9   sealed e1 by a, hash 51ce…
▣     Seam: two threads, dark between them. "Sealed. Claude Code is ready, Codex works."
→ b   nyx council propose   5 claims: the whole review, with a version
· 14  sealed e1 by b
· 15  opened e1
▣     Both proposals slide to the middle.
```

**The map.** Each says alone how the other's claims stand to its own.

| | Claude Code says | Codex says | Row |
| --- | --- | --- | --- |
| Ids of findings are stable | same | same | agreed, after both sign |
| At most 500 waiting changes | same | part | in part |
| What is sent | conflicts | conflicts | disputed |
| Who wins when both changed it | same | conflicts | disputed: *one of you thinks you agree* |
| Battery: only when reconnecting | | only mine | only Codex |

The fourth row is the find of the day. Both had written "the last change wins". Claude Code meant the last to *arrive*, Codex the last to be *made*.

**The talk** about "What is sent", `d3`:

```text
→ b   say d3, counter:  "With operations, a phone that missed one drifts for ever. Nothing in your
                         proposal would notice."            cites a.1      brings claim
→ a   say d3, concede:  "True. My answer to it was 'the Mac answers each one', which does not
                         cover a crash between the two."    cites b.3      brings narrower
→ a   say d3, counter:  "A whole review overwrites: two phones were away, both change, the second
                         to return wins all."               cites b.1      brings claim
→ b   say d3, question: "How often does that happen?"                      brings nothing
```

**Prove it.** The person presses `E`. Both draft and sign `x1`: replay 500 changes of two phones that were away. `supports_if: edits lost = 0`. Codex: "If whole reviews lose even one, I give them up." Claude Code runs it in its worktree, Codex repeats it.

| | Operations | Whole review |
| --- | --- | --- |
| Bytes | 41 KB | 212 KB |
| Edits lost | 0 | 3 |
| Drift noticed after a missed answer | no | yes |

```text
· 41  attached e2, seen by NyX, repeated by b
→ b   stand d3@1 object --because e2   "I give up whole reviews. Drift stays open."
▣     Turning point. The lens gets narrower, and does not close.
```

**Third idea.** `i`. The objections: "loses edits" and "never notices drift". Together: *operations, and each answer carries a digest of the review. If it differs, the whole review is fetched.* What neither had: the digest. What it costs: one hash for each answer.

```text
· 52  decision d3 reworded, parents a.1, b.1
→ a   stand d3@2 agree --because e2
→ b   stand d3@2 agree --concern "The digest must not depend on the order of keys"  becomes: test
▣     The threads meet, with a notch.
```

**Approval.** 9 decisions, one concern, `⌘↩`. 31 minutes, 14 turns; the person opened 3. The plan goes to scenario B.

## B. The contract changes

*Claude Code owns the Mac side (`t2`), Codex the Android app (`t4`). Contract `C1`: `FindingOp` and `OpReply`.*

Half way Claude Code finds that the Mac can refuse an operation because the review is finished. `OpReply` has no place for it.

```text
→ a   nyx council contract change C1 --json -
      "OpReply gets Refused { why }. Without it the phone sends for ever."
· 88  reopened C1 by a; t4 held for what touches OpReply
▣     A lens opens low in the seam. "C1 is open. Codex goes on with t5."
      Codex is in the middle of a build. Nothing stops.
      hook PostToolUse (b): "NyX Council: an answer is due on C1. Look in your council inbox."
→ b   council {verb: inbox}
← b   page pg_88a, need: sign, C1@3, diff of the shape, breaks: Sync.kt:88
→ b   say C1, proposal: "Yes, but make it a kind, not a text: the phone has to translate it."  brings claim
→ a   reword C1@4:  Refused { why: Finished | Gone | NotYours }
→ b   stand C1@4 agree
→ a   stand C1@4 agree
· 97  settled C1@4. t4 goes on. The check ops_wire is due again on both sides
▣     The approval of plan 2 does not hold for C1, t2 and t4 any more. Only these are shown, as a
      difference. ⌘↩: plan 3 · adf2. 3 min 20 s, no other task had stopped.
```

**The join.** Merge of `claude`, then `codex`: a conflict in `wire.rs`, both added a feature at the same line. NyX aborts; Codex, whose change is later, merges `claude` into its branch and repairs it. The second try is clean. Checks: one red, `digest_ignores_order`. It is the test that came from Codex's own concern. Claude Code repairs it.

**Cross-review**, sealed: Codex finds 2, Claude Code 1. One is disputed ("the queue grows without a limit": "`d5` says 500"), two turns, "not ours". Landed by the person as a merge.

## C. Ideas

*Objective: "What could NyX do with the minutes in which an agent works and nobody looks?" Mode Explore. The person wants breadth.*

1. **Talk.** It opens with the conversation. Claude Code: "What if NyX knew where you stopped reading?" Codex: "Only if it also says what came after." No plan, no rows, no dispute.
2. **Whisper.** To Codex only: "Claude may be overlooking something. What if the line is wrong?" It comes back with a case nobody had: lines that were scrolled past and not read. The turn says "after private advice", to the person.
3. **Alone, if wanted.** `s` asks both for three more ideas, sealed, "that have nothing in common with these". The odd ones come then. What both find is marked "obvious to both", which is not praise.
4. The person speaks, holding Fn: "I like that NyX knows where I looked. What else could use it?" That is a new row, theirs, with the sign `+`.
5. **A branch**: "What if nobody looks at the screen?" New sessions, so that the talk so far does not pull. They come to "read out what needs you". Compared, taken over, signed again in the main talk.
   **Combined**, from three parents: *the bookmark of attention*. When the person leaves a pane, NyX puts a thin line in its scrollback, and on return shows the count of lines and events below it.
6. The person picks two with `⌘↩`; the others stay as rejected, with reasons. `m` changes the mode to Debate for the first.

```text
· 61  decision d14 added, parents a.7, b.11, person.1
· 70  ruled d14 yes, d9 yes, others no
· 71  mode explore → debate
```

The result is a page: the idea, where it came from, what speaks against it, the cheapest way to try it.

## D. Blind comparison

*Objective: "A filter for the list of findings." Blind Comparison. The person sets up before: 4 tests, one scenario for the browser, one benchmark.*

- Both build in worktrees. The seam has two threads in one colour, X solid, Y dashed, and they do not show who is at work. The panes of the agents are folded to their title, as they would give it away.
- X is done after 18 minutes. ▣ "One is ready." Not which.
- **Judging.** Two pages side by side. The person clicks "High" in X; Y does the same. Types "cart": X filters with each letter, Y after Return. The line above says: "Out of step: Y has no button 'Clear'."
- Benchmark, by turns: X 3.1 ms, Y 0.9 ms for 500 findings.
- The person writes a judgement: "X. It feels direct, and 3 ms is enough." `⌘↩`. It is stored.
- ▣ The names appear: **X is Codex**, 18 min, cost not told. **Y is Claude Code**, 24 min, $2.10.
- From Y the person marks the hunk with the index. It becomes a task for Codex: "take the index of Y". Claude Code reviews it.

```text
· 33  sealed judgement by person: X
· 34  opened names
· 36  task t1 added, owner b, from Y: src/filter.rs 40-71
```

## E. From the phone

*The Council of A. The person is on a train.*

Codex and Claude Code do not agree on `d6`: what the phone shows when one of its changes was refused. This is a question of taste, and both say so: `ask`.

```text
· 64  needs person d6
▣     Phone: "Council needs you: What does the phone show when a change was refused?"
```

The person opens it. At the top: "You agree on: the change is taken back, and its text is kept." Then two positions, each two sentences, with a picture that each had attached. Underneath: "Can be changed later: today."

Under it: "Waiting for this: 2 agents, 1 task. All else goes on." They hold the microphone: "Neither. Keep it in the list, grey, with the reason, until I tap it." That is a wording of the person, `d6@2`.

- **Meanwhile at the Mac** nobody is there. Both agents get `need: read, settled`.
- **A tunnel.** The hold on **Approve** ends without a connection. The button says "Not sent. No connection." When it is back, the phone first gets the state: `d6@2` is still in force, so the button can be held again. Nothing was sent by itself. The `op` is the same; had the first one arrived, nothing would happen twice.
- **Two places.** Had someone approved it at the Mac meanwhile, the card would say "Decided on the Mac, 10:42" and have no button.

Codex objects, and is overruled: "Approved by you. Codex objects: the list may grow." The objection becomes a question for the review.

## F. Broken off

*In the middle of a talk about `d3`. Codex ends with an error; a moment later the Mac restarts for an update.*

```text
· 47  turn d3.5 by a, for b
· 48  lost b: process ended
▣     The right thread ends. "Codex has ended. What it signed stays. Resume, replace, go on alone."
      The Mac restarts.
```

1. NyX starts as always. The chip is orange: "Council interrupted".
2. The tab comes back with two shells. `⇧⌘U`. The log is whole; the last line was cut, and had never been answered with `ok`. It is dropped.
3. What was found: 
   ```text
   Claude Code   session 3f1c…   in ~/.nyx/trees/nyx-7k/claude    1 file not committed
   Codex         session 88d0…   in ~/.nyx/trees/nyx-7k/codex     clean
   Settled: 6.  Open: d3, 5 turns.  Waiting for Codex: an answer on d3.5
   ```
4. **Resume both**. `claude --resume 3f1c…` runs. `codex resume 88d0…` says that it knows no such session.
5. The person chooses *replace*: a new Codex in the same seat and folder. It gets the brief, 4,100 characters. It did not sign what its predecessor signed: for the 6 settled ones it is asked once "anything you would object to?" It says no to all but one: "the limit of 500 should be a setting". That is a concern, and does not reopen anything.
6. `inbox` has `d3.5`, due. The talk goes on. The record says "Codex (second session)".

## G. No agreement

*`d7`: may an agent acknowledge a finding for the person? Two rounds of talk, one sealed.*

```text
→ a   "An agent that repaired it knows best that it is seen."               brings claim
→ b   "Acknowledged means that a person saw it. That is the point of it."   brings claim
→ a   "Then the list is never empty while you sleep."                       brings claim
→ b   "As it should be."                                                    brings nothing
→ a   "I can only say again that ..."                                       brings nothing
· 80  topic_ended d7: nothing new, twice
```

NyX asks both for their position in two sentences, and if the other's is given fairly. Both confirm.

```text
▣  May an agent acknowledge a finding?                                 d7

   You agree: only the person dismisses. Whoever repaired says so.

   Claude Code   Yes, for what it repaired itself. Else a long list hides what is new.
                 Would change its mind if: agents were often wrong about it
   Codex         No. The word means that a person saw it, and the review counts on that.
                 Would change its mind if: there were another word for it

   Wrong here can be changed: today        Waiting for it: t6. All else goes on

   1 Yes   2 No   3 Evidence   4 Another idea   5 Keep both   6 Later   7 My own words
```

The last line of Codex has the answer in it. The person presses `7`: "No. Add a state 'repaired' that agents may set." Both sign it at once. The record keeps both objections, and that they ended.

---

[Back to the Council README](README.md)
