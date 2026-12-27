# The design system of NyX for Android

The boards are in `design/android/`; the code is in
`app/src/main/kotlin/dev/nyx/android/design/`. One CSS pixel of a board is one dp.
Take colours, text styles, spaces and corners from here, and never write a value
of your own. Every component has a preview in `design/gallery/`, and
`ComponentScreenshots` draws each group in both themes:

```sh
./gradlew :app:recordRoborazziDebug --tests '*ComponentScreenshots*'
# pictures: app/build/outputs/roborazzi/
```

## Tokens

| What | Where | Use |
| --- | --- | --- |
| Colours | `Nyx.colors` (`NyxColors`) | The colours of the theme in use. |
| Terminal | `TerminalColors.of(dark)` | Background, text, cursor, selection and the 16 ANSI colours. Only inside a terminal. |
| Code | `TerminalColors.of(dark)`, by `diff/CodeLine.kt` | Words in a diff have the colours of the terminal that goes with the theme. |
| Text | `NyxType` | One style per role. Do not change the size of a style in place. |
| Space | `Space.s4` to `Space.s48` | Also by role: `side`, `betweenCards`, `insideCard`, `touch` (48 dp, the least a finger needs). |
| Corners | `Corners`, `TagShape`, `KeyShape`, `FieldShape`, `CardShape`, `QuestionShape`, `SheetShape` | 8, 12, 16, 20, 24 and 28 dp. |
| Window | `windowShape()` | Which arrangement to use: `Phone`, `Low`, `Medium`, `TwoPane` or `Large`. Do not compare widths yourself. |

Names that differ from the boards:

| Board | Code |
| --- | --- |
| Tint | `sunken`. In code, `tint` is the soft accent (`accentSoft`). |
| Text, Quiet text | `text`, `quietText` |
| Finished, Working, Problem | `finished`, `working`, `problem`, each with a `Soft` colour for its ground |

Colour is never the only sign: a state has an icon or a word beside its colour.

## Components

| Board | Composable | Tokens | When |
| --- | --- | --- | --- |
| Buttons | `NyxButton` with a `ButtonLook` and a `ButtonSize` | `accent`, `tint`, `sunken`, `bad` | One `Primary` per screen. `Tinted` or `Outlined` for the second choice, `Danger` for what cannot be undone, `OnAccent` only on a question card. |
| Text button | `QuietButton` | `onTint` | An action inside a list or a line of text. |
| Icon button | `GlyphButton`, `RoundButton` | `ink`, `sunken` | Always with a description. |
| State | `StatusIcon`, `StatusChip` with a `Status` | one colour per `Status` | What a pane does. The chip has words too. |
| Tag | `Tag` with a `Tone` | soft colours, `TagShape` | A short fact, such as a severity. |
| Badge | `CountBadge` | `accent` | A number on an icon. |
| Question card | `QuestionCard` | `accent`, `QuestionShape` | An agent waits. Nothing else fills a card with the accent. |
| Step card | `StepCard`, `ChangeCount` | `card`, `line` | One step of an agent, with what it changed. |
| Tab card | `NyxCard`, `Divider` | `card`, `CardShape` | Any other card. |
| Split picture | `SplitPicture` with a `SplitSize` | `sunken`, `accent` | How a tab is split, in small. |
| Split | `SplitPanes` | | Real content in the places of a `Layout`. |
| Pane strip | `PaneStrip`, `PaneTab` | `tint` | Switches between the panes of a tab. |
| Keys | `KeyPad`, `KeyLine`, `KeyCap` | `sunken`, `card`, `KeyShape` | The keys a phone keyboard lacks. |
| Reply field | `ReplyField` | `card`, `accent` | Writes to an agent: type, speak, send. |
| Field | `NyxField` | `card`, `FieldShape` | One line of text. On a sheet pass `fill = Nyx.colors.background`. |
| Switch, segments | `NyxSwitch`, `SegmentedControl` | `accent`, `sunken` | On or off; one of two to four. |
| List | `SectionTitle`, `ListCard`, `ListRow`, `RowDivider` | `card`, `line` | Settings and files. |
| Diff | `DiffView`, or `DiffLines` inside something that scrolls (package `diff`) | `addedLine`, `removedLine` | Changed code. It is the only one: the Git panel, the findings and the steps of an agent all use it. |
| Banner | `Banner` with a `Tone` | soft colours | Something about the whole screen, with at most one action. |
| Sheet | `NyxSheet`, `SheetBody` | `card`, `scrim`, `SheetShape` | A question or a short task over the screen. |
| Empty, error | `EmptyState` | `Tone` for the ground of the icon | A whole screen without content: say what is so, and what to do. |
| Loading | `SkeletonBar` | `sunken` | In the shape of what is about to come. |
| Mark | `Logo`, `Wordmark` | `ink`, `accent` | |
| Icons | `GlyphIcon` with `Glyphs` | | Add a new one to `Glyphs`. |

## Wide screens

`WorkspaceScreen` picks the arrangement. What other features draw beside the tabs
comes in through `DetailSlots` (`home/wide/DetailArea.kt`):

- `single`: the one open pane, on a foldable (`TwoPane`).
- `inSplit`: each pane of the tab, in its card, on a large tablet (`Large`).
- `below`: a strip under either, for the keys.
- `menu`: the end of the bar over them.

Each slot is given the `OpenPane` it draws. Until it is filled, a slot shows the
state of the pane.

## Words

Texts are in `res/values/strings.xml`. A function that chooses words takes a
`Words` and stays free of Android; a composable gets one from `rememberWords()`.
