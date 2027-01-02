# The design system of NyX for Android

The boards are in `design/android/`; the code is in
`app/src/main/kotlin/dev/nyx/android/design/`. One CSS pixel of a board is one dp.
Take colours, text styles, spaces and corners from here, and never write a value
of your own. Every component has a preview in `design/gallery/`, and
`ComponentScreenshots` draws each group in every theme:

```sh
./gradlew :app:recordRoborazziDebug --tests '*ComponentScreenshots*'
# pictures: app/build/outputs/roborazzi/
```

## Tokens

| What | Where | Use |
| --- | --- | --- |
| Colours | `Nyx.colors` (`NyxColors`) | The colours of the theme in use. |
| Theme | `NyxPalette` | The colours of a theme and those of its terminal. `NyxTheme` takes one. |
| Terminal | `Nyx.terminal` (`TerminalColors`) | Background, text, cursor, selection and the 16 ANSI colours. Only inside a terminal. |
| Code | `Nyx.terminal`, by `diff/CodeLine.kt` | Words in a diff have the colours of the terminal that goes with the theme. |
| Text | `NyxType` | One style per role. Do not change the size of a style in place. |
| Space | `Space.s4` to `Space.s48` | Also by role: `touch` (48 dp, the least a finger needs) and `quietRow` (30 dp, only for the quiet lines of a conversation). |
| Corners | `Corners`, `TagShape`, `KeyShape`, `FieldShape`, `CardShape`, `QuestionShape`, `SheetShape` | 8, 12, 16, 20, 24 and 28 dp. |
| Window | `windowShape()` | Which arrangement to use: `Phone`, `Low`, `Medium`, `TwoPane` or `Large`. Do not compare widths yourself. |

Figtree (`res/font/figtree.ttf`) has Vietnamese letters added to this copy; the original has no ơ, ư or letters with two marks.

Names that differ from the boards:

| Board | Code |
| --- | --- |
| Tint | `sunken`. In code, `tint` is the soft accent (`accentSoft`). |
| Text, Quiet text | `ink`, `muted` |
| Finished, Working, Problem | `finished`, `working`, `problem`, each with a `Soft` colour for its ground |

The dark theme is neutral: the grounds, the lines and the quiet text are greys without a tone, from `#141414` for a screen over
`#212121` for a card to `#2B2B2B` for what is recessed, and the text is white. The accent and the colours of states are the only
ones with a tone, and their soft forms keep it, so that a chip or the chosen pane is told from a grey one. `window_background` in
`res/values-night` is the same as `background`. Text has a contrast of at least 4.5 to 1 on each of them.

Colour is never the only sign: a state has an icon or a word beside its colour.

### Themes with a name

Beside light and dark, which **Same as phone** goes between, there are twelve themes that stay as they are whatever the phone
is set to. Each is a `NyxPalette` in a file of its own in `design/themes/`, and an entry of `ThemeChoice`.

| Theme | | What is its own |
| --- | --- | --- |
| Last Wash | dark | Teal, with orange only for what waits. A problem is nearly white on black, not red. |
| Radar | dark | Near black, with signal colours and a pink accent. |
| Aisle | light | Grey, with the states on plates in full colour. |
| Clothesline | light | Pale green and ink blue, with a red accent. |
| Foil | dark | Hibiscus, with a lavender accent and the states in the colours of a hologram. |
| Mac | dark | The colours of NyX on the Mac, with its mint. |
| Two Inks | light | Paper and black, with black lines, and a fluorescent red only for what waits and for a problem. |
| Teams | dark | A blackboard with warm chalks. No state is blue or green. |
| Low Water | dark | Greys, with one warm colour for what waits and a paler one for a problem. |
| Candle | dark | Amber on black. The states differ in how bright they are, and a problem is nearly white. |
| Thaw | dark | Colour is temperature: hot waits, warm works, lukewarm runs, and frozen is finished. |
| Shift | dark | Violet dusk, with an orange accent. |

- Only colours differ. Nothing may ask for the name of a theme, and what asks whether it is dark asks `Nyx.colors.isDark`.
- A terminal that is set to dark or light has the colours of the theme when that is of the same kind, and the standard ones
  otherwise. What is always dark (see below) keeps `TerminalColors.Dark`.
- The icons of the system bars follow the theme. So does the accent of a notification, but only for a theme with a name.
- The window that Android shows while the app starts takes its background from `start_…` in `res/values/colors.xml`, the same
  as `background`. `StartWindow.kt` tells the system which; before Android 12 it can only follow the phone.
- `NamedThemesTest` holds the contrast of each: 7 to 1 for `ink`, 4.5 to 1 for the rest. `accent` is for text on a `card` and
  not on the `background`, where `onTint` is used; in the three light ones it would be just below 4.5 to 1 there.
- In Two Inks, Teams, Low Water and Candle some states have the same colour, or nearly so. There the icon and the word tell them
  apart, as they have to in any theme.
- `onTint` is also for links and quiet buttons on a `card` or the `background`, and `ink` stands on `tint` in the card of the
  pane in use. So `tint` is never the dark one of the two in a light theme.
- The terminal of Mac has the sixteen colours that `src/config.rs` starts with. Its grey (8) is below 4.5 to 1, there as here.
- To add one: its file, an entry of `ThemeChoice`, its name in `strings.xml`, and a colour and a style for the start.

## Components

| Board | Composable | Tokens | When |
| --- | --- | --- | --- |
| Buttons | `NyxButton` with a `ButtonLook` and a `ButtonSize` | `accent`, `tint`, `sunken`, `bad` | One `Primary` per screen. `Tinted` or `Outlined` for the second choice, `Text` for the way out, `Danger` for what takes something away, `Grave` for the second and last tap on it, `OnAccent` only on a question card. |
| Text button | `QuietButton` | `onTint` | An action inside a list or a line of text. |
| Icon button | `GlyphButton`, `RoundButton` | `ink`, `sunken` | Always with a description. |
| State | `StatusIcon`, `StatusChip` with a `Status` | one colour per `Status` | What a pane does. The chip has words too. |
| Tag | `Tag` with a `Tone` | soft colours, `TagShape` | A short fact, such as a severity. `Tone.Grave` has the full colour. |
| Badge | `CountBadge` | `accent` | A number on an icon. |
| Question card | `QuestionCard` | `accent`, `QuestionShape` | An agent waits. Nothing else fills a card with the accent. When only its terminal can take the answer, **See terminal** is the main button, **Open conversation** the outlined one, and there is nothing to approve. |
| Folded steps | `StepGroup` (package `agent.steps`), `ChangeCount` | `muted` | What an agent did between two messages, on one quiet line. Unfolded, each step has a line that opens its sheet, and each thought one that opens what was thought, if that is known. |
| Notice | `NoticeLine` (package `agent`) | `muted`, `bad` for an error | What the terminal of an agent says beside the conversation. One line with an icon for what it is about. |
| Tab card | `NyxCard`, `Divider` | `card`, `CardShape` | Any other card. |
| Tab menu | `TabMenu` (package `home.tabs`), with `Menu` | `muted`, `card`, `line` | The three dots at the end of a tab card: a new session in its folder, its name, closing it. |
| New session | `NewSessionSheet` (package `home.tabs`) | `card`, `sunken` | Where, what and with which first prompt. A choice from a list takes the place of the sheet's content and leads back to it. |
| List to choose from | `PickList` under a `SheetStep` (package `home.tabs`) | `card`, `line`, `muted` | One of few or of hundreds. The last part of a path or the name of a model is the row, the rest is its note. From 8 on there is a field above it, and the sheet keeps its height while the list gets shorter. What adds to the list stays below it, and gives its room away while a search finds something. |
| Workspaces | `ProjectsContent` (package `projects`) | `card`, `bad` | The same on its page and in the sheet: the field, what the Mac says against it, and the folders. What is wrong with one is in its row. A cross only where the phone may take it out. |
| Meter | `Meter` | `sunken`, `accent` | How much of something is used. The number always stands beside it or over it. In **Usage** the bar is `good`, `busy` from 70 % and `bad` from 90 %. |
| Threads | `ThreadRail` with a `Thread` | `seatA`, `seatB`, `ink`, `accent` | How two agents stand to one point. Each way has a shape of its own. The pieces of a list make one figure, so there is no space between its rows. Decoration: the row has the words. |
| Two positions | `PositionPair` | `seatA`, `seatB` | What each holds, beside a bar in its colour: under each other on a phone, side by side from 560 dp. |
| Hold | `HoldButton` | `tint`, `onTint`, `accent` | For what binds. Held for 600 ms, and it fills meanwhile. Over it stands exactly what it is for. A screen reader, a switch and a keyboard press twice. |
| Refresh | `RefreshButton` | `ink` | Turns while what was asked for is on its way. |
| Usage | `ProgramSection` (package `usage`) | `card`, `muted`, `bad` | The limits of one agent. The bars of a card begin and end at the same places; a name that is too long for that stands above its bar. |
| Split picture | `SplitPicture` with a `SplitSize`, `LayoutMiniature` for the panes of a tab | `sunken`, `accent` | How a tab is split, in small. |
| Split | `SplitPanes` | | Real content in the places of a `Layout`. |
| Pane strip | `PaneStrip` (package `terminal`) | `tint` | Switches between the panes of a tab. It scrolls when the names do not fit. |
| Keys | `KeyPad`, `KeyLine`, `KeyCap`; `ExtraKeys` (package `terminal`) puts them together | `sunken`, `card`, `KeyShape` | The keys a phone keyboard lacks. `KeyboardKey` stands after them, as high as all their lines, and puts the keyboard away or brings it back. While the Mac takes pictures, the key for one stands over it, or before it where there is only one line. |
| Reply field | `ReplyField` | `card`, `line`, `accent` | Writes to an agent: type, speak, send, all in one pill. With `floats` it lies over what scrolls below it. Also the note to an agent that repairs. `start` is a button before the text, `above` what goes with it. `Instead` gives the button to send something else to do. |
| Commands | `CommandList` (package `agent.commands`) | `card`, `sunken`, `Tone` for where one is from | What can be typed after a `/`, or after a `$` to Codex, over the field and over the conversation, which does not move for it. The row on `sunken` is what the button to send takes. |
| Attached pictures and files | `AttachedRow`, `AttachedThumb`, `FileTile`, `AttachNote` (package `attach`) | `PictureColors`, `sunken`, `bad` | What goes with a text: small pictures in the pill, over the text, and files with an icon, the name and the size. A ring fills while one is sent. The note over the pill says what is wrong and what helps; one at a time. |
| Field | `NyxField` | `card`, `FieldShape` | One line of text, or more with `minLines`. On a sheet pass `fill = Nyx.colors.background`. |
| Switch, segments | `NyxSwitch`, `SegmentedControl`, `Segments` with `Segment` for icons | `accent`, `sunken` | On or off; one of two to four. |
| List | `SectionTitle`, `ListCard`, `ListRow`, `RowDivider` | `card`, `line` | Settings and files. |
| Diff | `DiffView`, or `DiffLines` inside something that scrolls (package `diff`) | `addedLine`, `removedLine` | Changed code. It is the only one: the Git panel, the findings and the steps of an agent all use it. |
| Banner | `Banner` with a `Tone`, at `UnderBar` | soft colours | Something about the whole screen, with at most one action. `DialogBanner` (package `agent`) is the one for a dialog in the terminal of an agent. |
| Sheet | `NyxSheet`, `SheetBody` | `card`, `scrim`, `SheetShape` | A question or a short task over the screen. Pass its `title`; `dims = false` keeps what is behind readable. |
| Empty, error | `EmptyState` | `Tone` for the ground of the icon | A whole screen without content: say what is so, and what to do. |
| Loading | `SkeletonBar` | `sunken` | In the shape of what is about to come. |
| Mark | `Logo`, `Wordmark` | its own | The mark of the Mac app: a glowing ring around a prompt, in a near-black tile. The geometry and the colours are those of `scripts/make-icon.swift`, the same in every theme: on a light ground the tile stays dark. In one colour, without the tile, it is `ic_notification` and `ic_launcher_monochrome`. |
| Icons | `GlyphIcon` with `Glyphs` | | Add a new one to `Glyphs`. |

### Kept apart

These look like something above and are not, so they stay where they are:

- `TerminalButton` and `NoTerminalPage` (`terminal`) take their colours from the `TermPalette`. The terminal can be
  dark in the light theme and the other way round, so the colours of `NyxButton` and `EmptyState` would not be
  readable there. `OpeningPage` has bars of its own for the same reason.
- `Options` (`agent.ask`) is an answer: one tap sends it. `OptionRow` (`diff`) only marks a choice, which a button then
  sends. `ChoiceRow` (`settings`) is a row of a `ListCard`.
- `FilterRow` (`diff`) scrolls sideways with any number of choices. `SegmentedControl` fits two to four.
- `BubbleButton` (`terminal`) stands on the dark bubble over a selection, close to others like it.
- `CodeBox` (`agent.markdown`) is code in an answer: part of a document, so it follows the theme (`sunken`), has the name
  of its language and a button to copy it. `CodeBlock` is what a terminal printed.
- `ReplyInstead` (`agent.ask`) has the shape of a `ReplyField` but is a button: it leads from the answers to the field.
- `PictureViewer` (`agent.pictures`) is dark in every theme, with `PictureColors`, like the camera with `ViewfinderColors`.
- `CodeBlock` (`agent.steps`) and the output on `RefusedCard` (`changes`) are always dark, as in a terminal: they use
  `TerminalColors.Dark` in every theme.
- `SwipeRow` (`changes`) shows under a row what letting go does, over all of its height, and in full colour once it counts.
  Something `grave` only asks: `NyxSheet` with **Cancel** as the main button. All that can be drawn is in a `Menu` too, and
  among the actions of a screen reader.
- `cardRow` (`diff`) draws a card in pieces, one for each row of a lazy list. `ListCard` holds all of its rows.
- `AgentType`, `TerminalType` and `DiffType` have the sizes that only one feature uses. A size that two of them need
  belongs in `NyxType`.

## The conversation of an agent

It began as the boards in `design/android/agent-view/`. The paper, the serif question, the sheet with the answers and the
switch to the terminal are theirs. The rest reads as a chat:

- One column on the `background`, at most `ReadingWidth` wide and in the middle of a wide screen. No cards, no dividers.
- What the person said is a bubble at the right in `said`, up to 85 % of the width. After 8 lines it folds.
- It is there with the tap on Send, paler until the Mac has it, and the prompt that the Mac tells takes its place in the same
  frame. "Queued" is below one that the agent has not read. One that is refused goes back into the field. One that may have
  arrived says so below, and only a tap puts it back. An answer to a question is not shown before the agent has it.
- What the agent says has no frame: a document in `AgentType.reading`, with headings, lists, quotes, tables and code. A
  table and code scroll sideways in their own box and never widen the page.
- Steps between two messages are one line in words. Those that were denied, and those that are not done yet, are counted apart. Pictures stand below that line, never inside it. One that could not be read has the sign to try again, and one that the Mac does not have any more says so instead. What the agent does
  now is the last line, with `WorkingDots`.
- All quiet lines stand as close as those of a log: the folded line of steps, each step and thought in it, and a notice are
  `Space.quietRow` high, 30 dp, and grow with their words. Two of them have nothing between them. All of the width can be
  tapped, as the height is less than a finger needs. There are 12 dp to what the person said and 4 dp to an answer, which look
  like 17 and 9.
- A thought is among those steps, in its place, and the folded line begins with it: "Thought for 10s, read 3 files". It has an
  arrow only when there is a text to read. Thoughts between two subagents come after their row, which stays whole.
- What the terminal says beside the conversation, such as "Worked for 51s" or that the agent was interrupted, is a quiet line
  between the messages. Only an error has a colour. One with more to say has an arrow and opens in the sheet of a message.
- The first prompt of a new session stands there from the start and says that it goes to the agent once that is ready. If it is not
  there after two minutes, it says that quietly, and a tap puts it into the field.
- Subagents started one after the other are one row between the lines of steps, "3 agents · 2 working · 1 done", which
  unfolds to a line for each: its state, its name, cut in the middle, and its time. A single one is only its line.
- All of them are in the sheet "Agents": who asks first, then who works, then who was the last to end, each with its
  type, model, steps and time, and a way back to where it was started. The action with their number in the bar opens it,
  also when all are done, and so does the line over the field. That one is there while one works, the Mac is reached and
  their row in the conversation is not in view; it fades, and nothing jumps for it.
- A subagent opens its conversation, which looks the same and has no field, as nobody writes to a subagent.
- The bar has two lines: the name, with a quiet tag only for a mode that is not the usual one, and the state with the
  essentials, "Finished · Opus 5.6 · 14 %". The state is never cut; a long model is, in its middle. A tap shows the rest.
  The subagents are an action at the right with their number, coloured while one works. On a narrow phone, or with a large
  font, that one and the picture of the work are behind the three dots.
- The reply field floats over the end of the conversation, which fades out below it. From the field down to the keyboard
  there is only the ground. Under the bar at the top the text fades out too. When the agent asks, the sheet with the
  answers takes the place of the field, and its last row leads to the field.
- When the agent waits for something that only its terminal can take, a strip under the bar says so and leads there. Beside its
  terminal, on a wide screen, it has no button.
- The **+** before the text opens the sheet with what can be added: the ways to a picture or a file, and in a card of its
  own below them **New session**, whose note says what it has of this one. While that starts a note over the field says so.
- The keyboard comes up only with a tap in a field, or on the row that leads to it from the answers. It goes when
  something is sent, when the conversation is dragged, with Back and when the app is left (`Typing`). The same holds for
  every field that sends; a sheet is not dragged for it.
- The list keeps to its end only while the person is there. Else a round button leads back, with a dot for news.
- Holding a message offers to copy it or to select its text. What a held finger does is among the actions of a screen
  reader too.

## Pictures and files for the Mac

- A picture is sent as soon as it is picked, so that sending the text takes no time. The ring on it says how far it is.
- Nothing that was written or picked is lost: whatever goes wrong, both stay in the field until the agent has them, also
  on the way to the terminal and back.
- What the Mac says about it is shown in its own words. A button stands beside it only when there is something to do.
- When a picture may be in the prompt already, nothing is sent again by itself: the way to the terminal is offered.
- `[Image #1]` in a prompt stands for the picture above the bubble, so the bubble leaves it out.
- A file is an icon by its kind, its name with both ends, and its size. Under a bubble it is a chip. It cannot be opened
  from the phone, which a tap says.
- After a restart of NyX the text stands in the note over the field, and only a tap puts it back.
- The path in a terminal is pasted without Return: what becomes of it is up to the person.

## Pictures of the Mac

The picture is the page: it has all the room, on `sunken`, and what belongs to it stays at
the edges (package `look`).

- The picture stands at the top, so what is free is below it.
- A tap on refresh always answers: the button turns, and then the line says that it was checked and nothing changed, or
  that it is new. What fails is said over the picture, which stays.
- The line under the name says how old the picture is. A picture is sent only when it
  changed, so after a while without one the line says that it is live and the same, not that
  it is old.
- A page has a bar for its keys. A window and a screen have the tag **View only** instead,
  and nothing on them answers a tap.
- Where NyX refuses, its own words are shown as they come, with what to do about it.
- A low screen keeps its height for the picture: the controls stand at the side, and the
  age lies over a corner.
- After five minutes without a touch it stops, and says so over the picture.
- A picture is enlarged with `Modifier.enlarging` and `Zoom`, here as in the viewer of a
  conversation.

## The text of a terminal

A pane that keeps the size it has on the Mac can be wider than the phone. `TextWidth.kt` decides how large its text is:

- `Readable` is the size of the settings, and `Fit` as small as all columns need, but never below 7 sp. Upright a pane
  starts with the first, sideways with the second. `WidthButton`, or two taps with two fingers, goes between them.
- A pinch gives the pane a size of its own. What was chosen is remembered for each pane.
- Frames, blocks and the ends of the coloured parts of a prompt are drawn to fill their cells, not taken from a font. Icons
  come from Symbols Nerd Font Mono and are fitted into their cells. A dot stands only for what nothing can draw.
- Where lines go on, that edge fades out, and a thin bar shows the place while they move. The view stays with the cursor
  until a finger moves it, and goes back to it with the next key.

The keyboard comes up with a tap on the terminal or on its key, and never by itself. Back puts it away first.

No cell shows an empty box: `Fallback` tries the font, the fonts of the phone and a sign that looks alike, in this order.
The keys of a player (`⏵`, `⏺`) take the sign that looks alike first, as phones have only coloured pictures of them.
No Mark Left Behind has these keys itself, and a file of its own for bold. What it lacks, such as the letters of Polish
or Russian, comes from JetBrains Mono.

## Wide screens

`WorkspaceScreen` picks the arrangement. What other features draw beside the tabs
comes in through `DetailSlots` (`home/wide/DetailArea.kt`):

- `single`: the one open pane, on a foldable (`TwoPane`).
- `inSplit`: each pane of the tab, in its card, on a large tablet (`Large`).
- `below`: a strip under either, for the keys.
- `menu`: the end of the bar over them.

Each slot is given the `OpenPane` it draws. Until it is filled, a slot shows the
state of the pane.

When the open pane is closed on the Mac its place stays empty until the user opens another: keys must not reach a pane
that nobody chose. A pane in which an editor was started on the Mac is not closed: its page says so, and is back when the editor ends.

## Words

Texts are in `res/values/strings.xml`. A function that chooses words takes a
`Words` and stays free of Android; a composable gets one from `rememberWords()`.
