# Interaction design

How Council behaves under the hand: the seam and its four forms, keys, focus,
mouse, voice, motion, sizes, light and dark, and access for everyone. What each
state looks like is in [user experience](user-experience.md).

## The seam

Two participants stand beside each other in a split. The gap between them is the
**seam**. It is the only place where Council lives on the Mac.

| Form | Width | Shows | How to get there |
| --- | --- | --- | --- |
| Rest | 14 pt | The two threads, one row per decision. A mark where the person is needed | By itself |
| Compact | 176 pt | The same with titles and signs | `⇧⌘U` while the seam rests, or a click on it |
| Open | 520 pt | One of three views, [Talk, Plan or Evidence](conversation.md#one-state-three-views), and the field | `↩` on a row, or `⇧⌘U` again |
| Focused | The whole area of the tab | The plan with both original texts, the talk or a point beside it | `⇧⌘↩`, as for a pane |

`Esc` goes one form back and, from compact, gives the keys to the pane that had
them. Nothing opens by itself. When the person is needed, the seam gets a mark,
the title-bar chip turns orange and the phone is told; the form stays.

### The boundary is drawn, not written

| Sharing | The seam at rest |
| --- | --- |
| Sealed: nobody sees the other's work | Two threads with dark ground between them, apart over the whole height. They cannot touch |
| Sealed, but both work in the same folder | The same, with the ground dotted: the seal depends on the agents ([guarantees](security.md#what-the-seal-holds)) |
| Open: what is published is shared | The threads meet where there is agreement |
| In the past | Paler, and the head says the time |
| One question is sealed in an open talk | Only the lens of that row has dark ground |
| Paused | Both threads dashed |

In compact and open form one line at the top says it in words: "Sealed. Neither
sees the other's work. Claude is ready, Codex writes." This line is always there,
because a shape alone may be misread.

### One resize, at the end

The two programs beside the seam are full-screen terminal programs. Each change
of their width makes them draw everything again. So:

1. The surface slides **over** the inner edges of both panes, in 160 ms. The
   terminals keep their size meanwhile.
2. When it has stood still for 150 ms, both panes get their new width, once.
3. If it closes before that, nothing was resized.
4. Dragging the edge of the seam works as dragging a divider today.

A **peek** (`Space` on a resting seam with the keys, or a hover of 400 ms) never
resizes.

### Where the seam is when the layout is not two panes

| Layout | Seam |
| --- | --- |
| Participants in nested splits | In the split that is the lowest common parent of both. Its `path` comes from `Tree::dividers` |
| Above each other | A lying seam, 14 pt high at rest. The figure turns by 90°. Open it is at most half the height |
| Other panes between them | The same common parent; the other panes stay |
| In different tabs or windows | No seam. The chip in the title bar and the status line show the same figure lying, and `⇧⌘U` opens the focused form in the tab of the first one |
| One of the panes hidden or over its tab (`⇧⌘↩`) | The seam moves to the edge of the one in view |
| Three to five participants | The common parent of all, one thread each. Agreement of all is one line; a lens shows sides, not persons |
| Several Councils in a window | Each has its own seam. A pane is in one Council at a time. The chip counts them, and `⇧⌘U` goes to the one of the focused pane, else to the one that needs the person |

A web page is never covered: when a pane beside the seam is a page, the seam does
not slide over it but resizes at once.

### When there is little room

| Width of the two panes | Open form |
| --- | --- |
| Each keeps 60 columns or more | Between them |
| Less | Over the pane that does **not** have the focus; the other keeps its size. A switch in the head changes sides |
| Window under 760 pt | Focused form at once |

The rest form is always 14 pt. Under 8 pt per row the seam shows groups of rows
with the worst state of each.

## Keys

One new shortcut for the whole app: **`⇧⌘U`**. It is free in `shortcut` of
[src/actions.rs](../../src/actions.rs); `⇧⌘C`, the obvious one, is Copy there. Inside the
surface single letters work as in the Git panel. Nothing else is taken from the
terminals.

| Key | Anywhere in the surface |
| --- | --- |
| `j` `k`, `↓` `↑` | Next, previous row or turn |
| `n` `p` | Next, previous point that is open |
| `↩` / `Esc` | Into it / back out |
| `⇧⌘↩` | Focused form, and back |
| `r` | Write. `⇥` in the field changes who gets it |
| `w` | Walk both terminals to the source of what is selected |
| `g c` `g p` `g e` | Talk, Plan, Evidence |
| `g h` `g m` | The past ([replay](replay.md)), the memory |
| `t` | Turning points instead of all turns |
| `m` | Change the mode |
| `P` | On a private note: publish it, or a part |
| `?` | All keys |

| Key | On a turn in the talk |
| --- | --- |
| `i` `D` `E` | Idea, make a point of it, prove it |
| `B` | Branch here |

| Key | On an open point |
| --- | --- |
| `s` | Ask sealed |
| `x` | Switch sides |
| `e` | Ask for evidence |
| `E` | Prove it: make an experiment |
| `I` | Third idea |
| `z` | Freeze, or go on |
| `c` | Say for myself: decide it now |

| Key | When something waits for the person |
| --- | --- |
| `v` | Reveal now |
| `⌘↩` | Approve |
| `⌘⌫` | Reject; a field for the reason opens |
| `1` to `9` | Choose an option of a decision request |

`⌘↩` and `⌘⌫` are what the Git panel has for yes and no. They work only after the row
was in view for half a second, so that a key meant for something else approves
nothing.

## Focus

- The keys are in one place: a pane, the surface, or its field. The ring is the one
  NyX has.
- What an agent does never moves the keys. Opening a seam with a click does not
  take them from the pane; a click into the field does.
- After a restart they are in the pane that had them, never in the surface.
- From the field, `Esc` keeps the draft. There is one draft per topic.

## The head

One line of 40 pt, in every open form: how it is shared, the three views as words, the branch if there is one, *Past*, *Memory*, larger, close. There is no second bar. What needs the person is a line under it, one at a time, with at most two buttons.

## The field

```text
 ┌──────────────────────────────────────────────────────────────────────┐
 │ to both ▾   Is the order kept when two phones were offline?▏   Fn  ↩ │
 └──────────────────────────────────────────────────────────────────────┘
```

| To | What happens | Look |
| --- | --- | --- |
| both | A turn of the person in the topic | Mint edge |
| Claude / Codex | A [whisper](conversation.md#whisper-a-word-to-one-agent) | Dashed edge, and the line "Only Codex gets this. Claude Code is not told." |
| both, sealed | A sealed question | Dark ground |
| the plan | A new wording or a new row | `+` |

A private note can be published later with `P` on it: the whole note or a selected
part, which is shown before it goes out. Publishing cannot be undone, so it asks.

`@claude` at the start of a line sets the receiver. In the text it is only a mention.

## Pilot and voice

- **Pilot.** With Pilot open, the list of destinations ([src/pilot/destination.rs](../../src/pilot/destination.rs)) has the
  open topic as well. What was pointed at becomes an artifact of the Council with
  its source (pane, file and line, diff side, or page element) and goes with the
  turn. The limits of Pilot hold: two targets, 6,000 characters and 60 lines each.
- **Voice.** Holding Fn types into the field that has the keys, as it does today. When
  the seam rests, Fn goes to the terminal as ever: there is no voice command for
  Council, since a voice that is heard wrongly could approve something.

## Mouse and trackpad

| Do | Result |
| --- | --- |
| Click the resting seam | Compact form; the keys stay |
| Click a mark | Open form at that row |
| Drag the seam | Moves it, as a divider does |
| Double click | Equal panes |
| Scroll over the resting seam | Nothing; it goes to no terminal either |
| Drag a file from the sidebar or a selection onto the field | An artifact with its source |
| Hover a turn | The line of the source in the terminal beside it gets a bar at its edge |

All targets are at least 24 pt high, also in the resting seam: a row there is
smaller, and the click takes the nearest.

## Long content

| What | Limit | Beyond it |
| --- | --- | --- |
| A turn | 1,200 characters | The agent is told to attach the rest as evidence |
| A claim | 280 characters, reason 1,000 | Refused, with the limit |
| A turn in the surface | 8 lines | Folded, `Space` opens it |
| A topic | The last 40 turns are laid out | Older ones when scrolled to |
| Output and logs | 60 lines shown | Opens in a pane with `nyx edit` |
| A long discussion | | It starts with its turning points; the rest is one row "21 more turns" |

## Empty, loading, wrong

| State | What is seen |
| --- | --- |
| No Council | Nothing at all. `⇧⌘U` in a pane with an agent opens the start |
| No agent in the tab | The start, with "Start two agents here" as the first choice |
| Waiting for proposals | The two threads and what each agent does, from its hooks. No spinner |
| A plan without a disagreement | "They agree on all 9 points." and a hint that this may be a reason to ask once more, sealed |
| A command failed | A line in the surface, in the words of the command's answer. Never a dialog |
| The log cannot be written | A red line at the top: "Council cannot save. Nothing new is accepted until it can." The Council is paused |
| An agent without hooks | It may take part; the seam says "answers are seen only when it writes" |

## Motion

| What | Time | With less motion |
| --- | --- | --- |
| The seam opens or closes | 160 ms, ease out | At once |
| Two threads meet | 220 ms, once | At once |
| The reveal: both proposals come from their side to the middle | 320 ms | At once |
| A thread moves while its agent works | Never | Never |
| A mark for the person | Appears, no pulse | The same |

Nothing in Council moves for longer than it takes to change. A resting NyX draws
no frames, and Council keeps that.

## Colours

Taken from the constants of [src/ui.rs](../../src/ui.rs) and [src/ui/statusbar.rs](../../src/ui/statusbar.rs).

| Role | Dark | Light (new) |
| --- | --- | --- |
| Ground of the surface | `#121726` at 0.92 | `#F3F1EB` |
| Sealed ground | `#05070D` | `#E8E5DD` |
| Text, quiet text | `#DDE3F0`, `#9AA3B8` | `#1D2129`, `#565D6C` |
| Claude | `#F2A184` | `#A8472A` |
| Codex | `#4FD1B0` | `#0B6B58` |
| The person | `#FFFFFF` with a mint edge `#6FE3B6` | `#1D2129`, edge `#1F7A5C` |
| Agreed | `#DDE3F0` | `#1D2129` |
| Needs the person | `#FF9E64` | `#9A4B00` |
| Broken, failed | `#FF7A85` | `#B3261E` |

- **Agreement is not green.** The mint of NyX and the green of Codex are close, and a
  green agreement would read as "Codex won". Agreed is the colour of text.
- In blind rounds both threads have the colour of text, one solid and one dashed,
  and are called **X** and **Y**.
- NyX on the Mac is dark glass only. The light colours are a proposal for when it
  has a light look; the phone has both today and uses its own tokens.
- Contrast was computed for the pairs above: see [the prototype's
  notes](prototype/README.md#contrast).

## Access for everyone

NyX draws its window itself and has no accessibility tree today, so VoiceOver
reads nothing of it. Council should not wait for that, nor pretend:

| Need | Answer |
| --- | --- |
| No mouse | All of it works with the keys |
| No colour | Each state has a shape, a sign and a word |
| Screen reader, now | `nyx council read` prints the plan and a topic as plain text in a terminal, in reading order, with signs as words. On the phone everything has a description |
| Screen reader, later | The surface is a list of rows with a role, a name and a state, kept as data (`CouncilView`), so an accessibility tree can be made from it. This is work for all of NyX ([open question 9](open-questions.md)) |
| Less motion | `less_motion` is asked before each movement |
| Larger text | The surface scales with the font size of the terminal |
| Time | Nothing that the person has to answer runs out. Limits of time hold for agents only |

---

[Back to the Council README](README.md)
