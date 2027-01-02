# User experience: the states

Every state with its picture, what is on it, and what happens. The numbers are those in the pictures. The same states
are in the prototype as [still pictures](prototype/states.html), and most of them alive in [three journeys](prototype/index.html). Keys, focus, motion, colours and sizes that hold for all of them are in
[interaction design](interaction-design.md).

Hierarchy, everywhere the same: **what needs me**, then **how do they stand**, then **what was said**.

## Map

```mermaid
flowchart LR
    N[No Council] -- "⇧⌘U" --> ST[1 to 3 Start]
    ST --> AL[4, 5 Alone<br/>seam sealed]
    AL --> RV[6 Reveal]
    RV --> R[8 Rest]
    R <--> C[Compact]
    C <--> O[9, 11 Open]
    O <--> F[7, 10 Focused]
    O --> M[12 to 17 Moves]
    M --> O
    F --> AP[18 Approval]
    AP --> B[19, 20 Build]
    B --> X[21 Cross-review]
    X --> E[22 Result]
    R -. "anything ends" .-> I[23 Recovered]
```

## Start

### 1. Creating a Council

![1](prototype/shots/01-creating.png)

- **1** One question. The field has the keys; Fn speaks into it.
- **2** All else is filled in from what is in the tab. A letter opens its line in place; `Esc` closes it again.
- **3** What publishing means, once for each Council.

The start stands where the second pane will be, so nothing jumps when it begins. `Esc` leaves all as it was; the text is kept until the
tab is closed. **Empty**: `⌘↩` without a text puts the keys into the field and does nothing else. **Loading**: after the start each
line of a member says "starts", "asked to join", "here". **Wrong**: "Codex cannot reach NyX from its sandbox", with the setting, and *Try again*.
The start waits; the other agent gets no brief before both are there.

### 2. Selecting participants

![2](prototype/shots/02-participants.png)

- **1** Agents that run in this window, with what they know already. One in another Council can be seen and not chosen.
- **2** An instruction for one seat.
- **3** What the seal holds and what depends on the agents, for *this* choice. It changes with the folders and programs chosen.

`Space` chooses. A third is added to the first two; a hint says that the whole is made for two. Fewer than two: **Use these** is not there, and the line says
"Choose one more".

### 3. Entering the objective

![3](prototype/shots/03-objective.png)

- **1** The words of the person, unchanged, up to 4,000 characters.
- **2** References from Pilot, as in its strip.
- **3** What is sent, before it is sent.

Long text grows the field up to half of the surface, then it scrolls. A later change of the objective opens the same field with the old text and shows the
difference to both agents.

## Alone

### 4. Independent planning

![4](prototype/shots/04-independent.png)

- **1** Two threads with dark ground between them: the boundary.
- **2** The chip is there while there is a Council.
- **3** The status line says it in words.

Nothing else. The person can type to each agent; what they type is theirs and is not passed on. Nobody is told of the other.

### 5. One is ready before the other

![5](prototype/shots/05-one-finished.png)

- **1** The line in words.
- **2** What it waits for. **Reveal now** asks once: "Codex will have seen nothing. Its proposal counts as not independent from then on."

After twice the time of the first the mark for the person appears, once. What Codex does comes from its hooks. If it has asked for a permission, this is
the line that says it, in orange.

### 6. Simultaneous reveal

![6](prototype/shots/06-reveal.png)

- **1** One event for both.
- **2** Short claims, in the order of their authors. Conflicts are not marked yet: no one has compared them.
- **3** On to the plan, hold a claim back, or go round again.

The two sides come in from left and right in 320 ms; with less motion they are there. While the agents make their maps the plan is one sentence, "Each compares
for itself", and the threads come row by row when both are in. A proposal longer than the window scrolls by itself; both can be scrolled together with ⇧.

## Discuss

### 7. The living plan

![7](prototype/shots/07-living-plan.png)

- **1** How much is open.
- **2** One line through one text where they agree, a lens where they do not. See [the living plan](living-plan.md).
- **3** False agreement, found by the two maps.

![7 in light](prototype/shots/07-living-plan-light.png)

### 8. The seam at rest

![8](prototype/shots/08-seam-collapsed.png)

- **1** Each stretch is a row of the plan.
- **2** Orange: a person is needed. The surface stays closed.

And with names, after `⇧⌘U`:

![8b](prototype/shots/08b-seam-compact.png)

### 9. The discussion

![9](prototype/shots/09-seam-open.png)

- **1** The plan stays in view.
- **2** One topic, about one point.
- **3** Both terminals at the side, resized once.

New turns appear below. If the person has scrolled up, the place stays, and "2 new" stands at the lower edge. Unread turns have a bar at their
edge until they were in view for a second. While an agent writes a turn, the line "Claude Code answers" stands in place of it, from its hooks; there are no moving
dots. **Empty topic**: both claims, and "Nobody has said anything yet."

![9 in light](prototype/shots/09-seam-open-light.png)

### 10. Focused

![10](prototype/shots/10-focused.png)

- **1** The plan in full. **2** The topic beside it.

The terminals run on behind it. If one asks for a permission, a line at the top says so, and `↩` on it goes there.

### 11. Taking part

![11](prototype/shots/11-human.png)

- **1** The receiver, changed with `⇥`. A private note has a dashed edge in the colour of who gets it.
- **2** The consequence, while it is written.

After `↩` a turn is there at once, paler until it is in the log. If it could not be written, the text is back in the field.

## Moves

### 12. Sealed opinion

![12](prototype/shots/12-sealed-opinion.png)

- **1** Who has answered, not what. Rounds beside each other.
- **2** What each knew when it answered.

The ground of the topic is dark as the seam is when sealed, so the two are read as the same thing. At the opening both answers appear together.

### 13. Switch sides

![13](prototype/shots/13-switch-sides.png)

- **1** Assigned turns: dotted edge, and the word.
- **2** What they think themselves, sealed until both are in.

### 14. Third idea

![14](prototype/shots/14-third-idea.png)

- **1** The text that both signed. **2** What tells a new idea from an average.

### 15. Comparing evidence

![15](prototype/shots/15-evidence.png)

- **1** Only what was agreed on before. The heading says the result, not "Results".
- **2** Who saw it. **3** The output, as text.

Pictures stand beside each other, with one slider over both. Evidence without a second run says "Run once".

### 16. An experiment runs

![16](prototype/shots/16-experiment.png)

- **1** The contract. **2** What each would do with the result. **3** Where it runs, and with whose permissions.

If the permission of the agent is needed, this line says so and leads to it. When it ends, the topic shows the evidence and asks both again, sealed. Stopped:
"Partial. Counts for nothing."

### 17. Deadlock

![17](prototype/shots/17-deadlock.png)

- **1** One sentence, and what is settled. **2** Each position in its own words. **3** Why it stopped, what a mistake costs, what waits.

A number chooses at once for 3 to 6, which decide nothing for good. 1, 2 and 7 need `⌘↩`.

### 18. Approving the plan

![18](prototype/shots/18-plan-approval.png)

- **1** Where both agree it is one line. Where Codex objects its thread stays beside it, also after the approval. The small mark is a concern.
- The counts above say how each row came about: agreed, with a concern, decided by you, over an objection, open. See [approvals](approval-revisions.md).
- **2** Parts and files. **3** The commands that are approved with it.

If something changes while the person reads, **Approve** goes away for a second and the changed row is marked: nothing is approved that was not seen. A plan with an
open point can be approved without it; its tasks wait.

## Build

### 19. Building side by side

![19](prototype/shots/19-building.png)

- **1** What each does, from the hooks. **2** A file outside the task.

### 20. A contract has to change

![20](prototype/shots/20-contract.png)

- **1** The shape as a diff. **2** The person agrees too, with checkpoints. **3** How Codex hears of it.

### 21. Cross-review

![21](prototype/shots/21-cross-review.png)

- **1** Findings, each checked by who found it. **2** A disputed one. **3** Questions from concerns and objections.

`↩` opens the lines in the editor, as from the Git panel, where the same findings stand.

### 22. Final result

![22](prototype/shots/22-final.png)

- **1** Does it work, and what was not checked. **2** What is left. **3** Landing, by the person. **4** From a line back to the idea.

If a check is red, the heading says so and **Land** is not there; "Land anyway" is in the menu of it.

## Trouble

### 23. Interrupted and recovered

![23](prototype/shots/23-recovered.png)

- **1** What NyX found. **2** What is safe. **3** Nothing goes on by itself.

More on this in [persistence and recovery](persistence-recovery.md).

## Phone

### 24. Overview

![24](prototype/shots/24-phone-overview.png)

### 25. Discussion

![25](prototype/shots/25-phone-discussion.png)

### 26. Approving a decision

![26](prototype/shots/26-phone-decision.png)

These three are described in [Android](android.md). In the dark theme: [overview](prototype/shots/24-phone-overview-dark.png),
[discussion](prototype/shots/25-phone-discussion-dark.png), [decision](prototype/shots/26-phone-decision-dark.png).

## V2: the living parts

These pictures are from the [live prototype](prototype/index.html).

| | |
| --- | --- |
| ![Talk](prototype/shots/live-talk.png) | **27. Talk.** Dots on the threads say who spoke. You come from the edge. Names stand only where the speaker changes |
| ![Whisper](prototype/shots/live-whisper.png) | **28. Whisper.** Who gets it, and who does not, before it is sent. What Codex says later has "after private advice" |
| ![Evidence](prototype/shots/live-evidence.png) | **29. Evidence.** The result as a sentence; what it touches; whose mind it changed |
| ![Positions](prototype/shots/live-positions.png) | **30. Positions.** Confidence "as it says", each change with its reason |
| ![Branch](prototype/shots/live-branch.png) | **31. A branch.** The line says that nothing here changes the main talk |
| ![Compare](prototype/shots/live-compare.png) | **32. Comparing.** Only what differs |
| ![Stale](prototype/shots/live-approval-stale.png) | **33. A changed plan.** Only the changed part is asked for again |
| ![Contract](prototype/shots/live-contract.png) | **34. A contract changed while building.** |
| ![Memory](prototype/shots/live-memory.png) | **35. Memory.** Why it was found, and what to do with it |
| ![Replay](prototype/shots/live-replay.png) | **36. The past.** The same view, paler, without a field |
| ![Lost](prototype/shots/live-lost.png) | **37. One is gone.** Its terminal is a shell again; what it signed stays |
| ![Recover](prototype/shots/live-recover.png) | **38. After a restart.** |
| ![Phone](prototype/shots/live-phone.png) | **39. Mac and phone**, the same revision |
| ![Narrow](prototype/shots/live-narrow.png) | **40. A narrow window.** Over the pane that does not have the keys |
| ![Light](prototype/shots/live-light.png) | **41. Light** |
| ![Start](prototype/shots/live-start.png) | **42. What is asked for before.** Sharing, waking with its limit, commits. None is ticked at first |
| ![Objective](prototype/shots/live-objective.png) | **43. A new objective.** The agents have confirmed their points. What you decided waits for you, and no approval holds |
| ![Moved](prototype/shots/live-moved.png) | **44. Main moved** in files of the plan. Only the tasks there have to be approved again |
| ![Commit](prototype/shots/live-commit.png) | **45. A commit for Codex.** What is in it, and what stays as it is |
| ![Grant](prototype/shots/live-grant.png) | **46. Who may read the memory.** The project and the company, both |
| ![Unknown](prototype/shots/live-unknown.png) | **47. Who is this?** A signature that NyX cannot place counts only after you said so |

| State | Empty | Loading | Wrong |
| --- | --- | --- | --- |
| Talk | "Nobody has said anything yet." | "Codex looks at …", from its hooks | The text is back in the field |
| Evidence | What could be here, in a sentence | The experiment, with what it does now | "Only told", if NyX did not see it |
| Branch list | Not there | "Two new sessions begin" | "Codex did not join. Go on with one?" |
| Memory | "Nothing was decided here yet" | Under 15 ms; nothing | "The file is damaged from line 40. What is before it is shown" |
| Replay | One moment | The bar stays, the view follows | Later moments are grey |
| Comparing | "They do not differ" | | "The branch rests on something that was deleted" |

Also as still pictures: [turning points](prototype/shots/27-turning-points.png), [a decision that is shaken](prototype/shots/28-tripwire.png),
[blind comparison](prototype/shots/29-blind-comparison.png), [a narrow window](prototype/shots/30-narrow.png).

---

[Back to the Council README](README.md)
