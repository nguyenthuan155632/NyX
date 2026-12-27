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

| | With a Mac | With sample content |
| --- | --- | --- |
| Pairing, the workspace, new tabs | yes | yes |
| Notifications, answering from them | what a pane says of itself | yes |
| Answering an agent | with a line of text | in its conversation |
| Conversation of an agent, changes, findings | not yet | yes |
| Terminal | not yet | yes |

Where there is nothing of the Mac to show yet, the app says so. Sample content never
shows in its place. NyX does send its terminals and conversations: what is missing for
those is the way through `core` and an implementation of `TerminalLink` and `AgentLink`.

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

## Trying it without NyX

`fake_mac` is a stand-in for the Mac: a small workspace that changes by itself,
with an agent that asks something now and then.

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

In a debug build, hold the NyX logo to open the debug menu. **Show sample content**
puts a made-up Mac in the place of yours, with everything the app can show, and
the menu then jumps to any of its states. It lasts until the app is started again.
Holding the name of an agent over its conversation does the same for that agent.

## Where things are

Everything is under `app/src/main/kotlin/dev/nyx/android`. `AppContainer` puts the
parts together and `main/MainScreen` leads from page to page.

| Folder | What is in it |
| --- | --- |
| `link` | What the app knows of a Mac, as interfaces and data. `link/real` reaches a real one through the Rust library, `link/fake` is the sample |
| `pair` | The first screen, the scanner, links that are pasted, shared or opened |
| `home` | The workspace. `home/wide` is for foldables and tablets |
| `agent` | The conversation of an agent and its questions |
| `terminal` | A pane as a terminal: drawing, keys, selection |
| `voice` | Speech recognition, and spoken words as typed commands |
| `changes`, `findings`, `diff` | The Git panel, the findings of a review, and the lines both show |
| `notify` | Notifications and the service that keeps the link open |
| `settings` | What the user can choose, and where it is stored |
| `design` | Colours, type and controls. `design/gallery` shows them in the previews |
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

They go to `app/build/outputs/roborazzi`.
