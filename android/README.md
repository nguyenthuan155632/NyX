# NyX for Android

A remote for the NyX on your Mac. It shows the windows, their tabs and what each
pane is doing, tells you when an agent waits, and takes your answer. It reaches
the Mac through [Tailscale](https://tailscale.com) and nothing else. How both ends
talk is in [the remote](../docs/remote.md); how the app looks is in
[DESIGN.md](DESIGN.md).

- [What works with a real Mac](#what-works-with-a-real-mac)
- [Building](#building)
- [Trying it without NyX](#trying-it-without-nyx)
- [Sample content](#sample-content)
- [Where things are](#where-things-are)
- [Tests and pictures](#tests-and-pictures)

## What works with a real Mac

The app has everything a Mac can send: the workspace, the terminals, the conversations
of the agents, the changes and the findings of reviews. A NyX says as the phone connects
which of these it has (`features` in [the remote](../docs/remote.md)), and where one is
missing the app shows **Not available from this Mac yet**. Sample content never shows in
its place.

| | When the Mac has it | Without it |
| --- | --- | --- |
| Pairing, the workspace, new tabs | always there | |
| Terminal (`term`) | live, with its history; it keeps the size of the window on the Mac, so a wide one scrolls sideways | the page says so |
| Pictures in a terminal (`term_pictures`) | each in its cells, on the screen and in the history, as large as the text is; a tap opens it with the screen for itself. It is read as it comes into view, and once more when the text became much larger. Where the Mac tells of 100 and there are more, **+4 pictures** stands at the place of the next one | its cells are empty |
| Conversation of an agent (`agent`) | live, with answers and replies. When an agent waits for something that only its terminal can take, the card, the notification and a strip over the conversation say that a dialog is open there, and lead to it without an answer to tap; under the name the model, the effort, the context and the cost, and a tap shows the rest. Its subagents are a row where they were started, and one tap away from anywhere: from the bar at the top and, while one works, from a line over the field. Each leads to its own conversation, to read; a question of one says who asks | a line of text answers it, or its terminal opens |
| Another session like it (`agent_like`) | **New session** in the sheet of the **+** beside the reply opens a tab with a new agent: the same program, model, effort, mode and folder. The app goes there once the agent has started, or to its terminal when none shows up within 15 seconds, unless the person has left the page meanwhile | nothing offers it |
| What an agent thought and what its terminal says (`agent_notes`) | thoughts are among the steps, "Thought for 10s", and open where there is a text; "Worked for 51s", an interruption, a recap, an error and others are lines between the messages. A kind that is new is shown as a plain one | the conversation has neither |
| A new session with options (`new_session`) | **New session** over the tabs asks for the folder, one of those that the Mac offers, and for a shell, Claude Code or Codex. The folders that are open come first, then those begun in lately. From 8 folders or models on the list has a field to search it. An agent also gets a model, an effort, a mode and a first prompt, as far as the Mac offers them. All but the folder and the prompt are remembered. The app goes there as above, and the prompt stands in the conversation until the agent has it | **New tab** opens a shell |
| Folders with projects (`workspaces`) | **Workspaces** in the settings, and **Add a folder with projects…** below the folders of a new session: a path that is typed there adds a folder of the Mac, and a new session can then begin in every folder in it. One from the config file of the Mac can only be taken out there. What the Mac says against a path stands below it, and the path stays | nothing offers it, and only folders of open tabs can be chosen |
| How much of their limits the agents have used (`usage`) | the dial beside the name of the Mac over the tabs opens **Usage**: for each agent its plan, a bar and a percentage for each window of time, when that begins anew, and how old the numbers are. What the Mac says against one stands in its card, beside what is known. Refresh asks anew. A window that is over while it is shown is unknown, and is asked for again each minute until the Mac has the next one. Times are by the clock of the Mac, if it says what that shows (`now`) | there is no dial |
| The Councils: two agents that work out a plan together (`council`) | a card over the tabs while there is one, the one for which most waits first. It opens the Council: what needs you, how both stand to each point beside two threads, who does what. A point opens its discussion, 20 turns at a time, and a field to both, to one or sealed. What binds (to decide for a wording, to confirm, to approve a plan, to reject, to land) has to be held, and names the revision that stands over the button: when that is another one by now, nothing can be done before it was read. With TalkBack, a switch or a keyboard it is pressed twice. What was done and has no answer is kept over a restart and is **never sent again by itself**. A notification tells what waits, and only opens the page | there is no card |
| The menu of a tab (`tab_menu`) | the three dots on its card: **New session**, **Rename**, **Reset name** for one that was given, and **Close tab**, which asks first when something runs in it, and again when that has changed by the time of the yes | there are no dots |
| Changes (`git`) | live; a row drawn to the right is staged or unstaged | the page says so |
| Discarding (`git_discard`) | a row drawn to the left, its menu and the page of its diff ask whether to discard it, **Discard all…** is in the menu beside **Stage all**; **Undo** stays until the next change or until the page is left | nothing offers it |
| Findings (`findings`) | live | the page says so |
| Pictures of the Mac (`look`) | a page, a window or a screen, followed while it is in view; a page takes taps and text; what the Mac sent, with a silent notification | the page says so |
| Pictures for the Mac (`upload`) | **+** beside the reply takes up to 4 from the library, the camera or the clipboard; other apps, the keyboard and a drag bring them too. In a terminal the picture key pastes the path of one | nothing offers it |
| Any other file (`upload_files`) | **File** in the same sheet, and **Share** of any app; it goes as it is, up to the size in the `limits` of the Mac, 32 MB. Pictures and files together are at most 4 | only pictures are offered, up to 12 MB |
| Notifications | buttons for what an agent asks; only **See terminal** for a dialog | the plain question, with a text field |

Editors are for the Mac alone: no pane with one is shown, and no tab that has nothing else.

Some of it also needs a switch in the Phone panel of NyX. While one is off, the page says so in the words of the Mac:

| To | turn on |
| --- | --- |
| look at pages and windows | **Let phones see NyX's pages and windows** |
| look at a screen | **Let phones see the whole screen** |
| send pictures and files | **Let phones send pictures and files** |

While the app is in front it asks the Mac for a sign of life every ten seconds and says "Mac not
answering" when none comes within six seconds, or within three times what that Mac took lately if it
is far away; the connection is given up only much later. To open one it waits five seconds, and
twenty with every second try, as that takes four round trips. It does not wait for the end of such a
long one when somebody asks for the Mac or the phone gets another network. A Mac that dropped the pairing is
asked again only when somebody opens the app or presses a button: the page offers to pair again.

When the connection is lost, all of them keep what they showed last and go on as soon as
it is back. What was typed meanwhile is not sent later.

NyX counts its panes anew each time it starts. When the Mac says that it was started again (`run`), a draft for
an agent is put aside and offered, and pictures and files that waited are dropped. A Mac that does not say so is
judged by what its panes were doing.

## Building

You need:

- JDK 17 or newer
- the Android SDK with platform 35, build tools 35.0.0 and NDK 27.2.12479018
- Rust from [rustup](https://rustup.rs), with the target of the phone:
  `rustup target add aarch64-linux-android`
- [cargo-ndk](https://github.com/bbqsrc/cargo-ndk): `cargo install cargo-ndk`

Say where the SDK is in `local.properties` (`sdk.dir=/path/to/sdk`) or in
`ANDROID_HOME`. Then, in this folder:

```sh
./gradlew :app:assembleDebug
```

This builds the Rust library in `core` too (`:app:buildRustCore`) and packs it. It
is for arm64 alone, so an emulator has to be an arm64 one. The app is in
`app/build/outputs/apk/debug/app-debug.apk`.

### The build for every day

```sh
./gradlew :app:assembleRelease
adb install -r app/build/outputs/apk/release/app-release.apk
```

It is a quarter of the size and scrolls much more smoothly: a debug build can say nothing about speed. For now it is
signed with the debug key of the computer it is built on. So either build can be installed over the other, and the phone
stays paired. It is not for a store.

To measure, build it with `-Pnyx.samples`. It then has the [sample content](#sample-content) too, with **A long day** to
scroll through and **A long day that goes on** for what arrives meanwhile. `adb shell dumpsys gfxinfo dev.nyx.android` says
how long the frames took. The log of **dev server** in the sample is a terminal with a long history.

`app/src/main/baseline-prof.txt` names what is compiled ahead. Android does that by itself some time after installing. To
have it at once, start the app and then:

```sh
adb shell cmd package compile -m speed-profile -f dev.nyx.android
```

## Trying it without NyX

`fake_mac` is a stand-in for the Mac: a small workspace with an agent that works and asks
by itself, terminals that echo what is typed (`help` lists their commands, and that of the agent has pictures), changed files
and a review. A commit message with "refuse" in it is refused. There is a page to look at,
which changes and can be tapped, scrolled and typed into, its window, and a screen that is
refused. `note` sends one more note with a picture. With `--bare` it has only the workspace.
It has no agent with a dialog in its terminal; the sample content below has one.

```sh
./gradlew :app:buildFakeMac
../target/debug/examples/fake_mac               # for the emulator
../target/debug/examples/fake_mac --tailscale   # for a phone in your tailnet
```

It prints a code and a link to pair with. It listens on port 47601 of 127.0.0.1, so
it can run beside NyX. The emulator reaches it at `10.0.2.2:47601`, and a phone on a
cable at `127.0.0.1:47601` after `adb reverse tcp:47601 tcp:47601`. Only a debug
build of the app takes these addresses.

With `--tailscale` it adds a route to Tailscale Serve for its port and takes that
one away when it ends. Type `quit` to end it.

## Sample content

In a debug build, or any with `-Pnyx.samples`, hold the NyX logo to open the debug menu. **Show sample content**
puts a made-up Mac in the place of yours, with everything the app can show, and
the menu then jumps to any of its states. It also lets the next picture that is sent go wrong. It lasts until the app is started again.
Holding the name of an agent over its conversation does the same for that agent.

## Where things are

Everything is under `app/src/main/kotlin/dev/nyx/android`. `AppContainer` puts the
parts together and `main/MainScreen` leads from page to page.

| Folder | What is in it |
| --- | --- |
| `link` | What the app knows of a Mac, as interfaces and data. `link/real` reaches a real one through the Rust library: `Keeper` holds the session, `Wire` shares it, and each `Rust…Link` is on it. `link/fake` is the sample. `SwitchLink` is the one that everybody uses, and leaves out the editors (`withoutEditors`) |
| `pair` | The first screen, the scanner, links that are pasted, shared or opened |
| `home` | The workspace. `home/wide` is for foldables and tablets, `home/tabs` has the menu of a tab and the sheets for a new session, a name and closing. `PickList` is the list to choose a folder or a model from, `Offers` its order and its search |
| `projects` | The folders with projects, as a page of the settings and as a step of the sheet for a new session |
| `usage` | How much of their limits the agents have used. `UsageWords` has the lengths and the times, `ProgramSection` the card of one agent |
| `council` | The Councils. `CouncilRoutes` has the pages, `CouncilModel` what is done, `PointModel` the discussion, `CouncilWords` the words for what the Mac says by name, `CouncilSeen` how each was at the last look |
| `agent` | The conversation of an agent and its questions. `agent/steps` has what it did and thought, `NoticeLine` what its terminal says. `agent/sub` is that of a subagent, `agent/commands` what is offered after a `/`, and after a `$` to Codex: a part of a name is completed there and never sent |
| `attach` | Pictures and files on their way to the Mac. `Preparer` makes a file of what was picked: upright, smaller, without where it was taken; any other file is copied as it is (`Documents`). `Attachments` sends it, `Outgoing` hands it to an agent with the text, `Echoes` keeps what was said until the Mac tells it (`Reconcile`), `Pasting` to a terminal, and `Outbox` keeps both for every pane |
| `terminal` | A pane as a terminal: drawing, keys, selection. `terminal/pictures` has the pictures among its text: `Placed` says in which lines each is, `PictureArea` where that is on the view, and `PaneShots` which is read next |
| `voice` | Speech recognition, and spoken words as typed commands. `Dictation` starts a recogniser again after every pause, until the person stops it; `VoiceSheet` puts the text into the field |
| `changes`, `findings`, `diff` | The Git panel, the findings of a review, and the lines both show |
| `look` | Pictures of a page, a window or a screen of the Mac, and what the Mac sent. `LookModel` decides when something is watched |
| `notify` | Notifications and the service that keeps the link open |
| `settings` | What the user can choose, the theme among it, and where it is stored |
| `design` | Colours, type and controls. `design/themes` has the themes with a name. `design/gallery` shows them in the previews |
| `words` | Texts that are put together from the state of a pane |
| `debug` | The debug menu |

`core` is the Rust library: a thin layer over `crates/nyx-remote` for Kotlin.

## Tests and pictures

```sh
./gradlew :app:testDebugUnitTest :app:lintDebug
```

The tests run on the computer, without a phone. The ones that end in `Screenshots`
draw the pages, but write pictures only when asked to:

```sh
./gradlew :app:recordRoborazziDebug --tests '*Screenshots*'
```

They go to `app/build/outputs/roborazzi`. The library has tests of its own against a real
server: `cargo test` in `core`.

`EndToEndTest` goes the whole way, from the links of the app through the library to
`fake_mac`. It is skipped unless it is asked for:

```sh
(cd core && cargo build)
./gradlew :app:buildFakeMac
NYX_END_TO_END=1 ./gradlew :app:testDebugUnitTest --tests '*EndToEndTest'
```
