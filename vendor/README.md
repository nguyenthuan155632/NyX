# Vendored crates

## winit

`winit/` is winit 0.30.13 exactly as published on crates.io (upstream commit
e9809ef54b18499bb4f2cac945719ecc2a61061b), wired in with `[patch.crates-io]`
in the top-level `Cargo.toml`. NyX's changes are kept in separate commits on
top of the import, so `git log -p -- vendor/winit` shows the whole patch.

To move to a newer winit, re-import the release over `winit/`, re-apply those
commits, and drop the patch once upstream handles the case itself.

### The patch: text from input methods

Upstream winit 0.30.13 turns `insertText:` into `Ime::Commit` only while
there is marked text, then hides the key press. An input method that clears
the marked text and inserts the word and the key that ended it (Vietnamese
Telex and VNI with space, `[` for ư) lost that text, and a key passed on with
`doCommandBySelector:` after a commit (Enter, Tab, arrows, Ctrl+C, Cmd
shortcuts) was dropped.

Patched, `keyDown:` records every `insertText:` and `doCommandBySelector:`
made while the key is interpreted and decides afterwards
(`src/platform_impl/macos/ime_press.rs`):

- a hidden press sends all inserted text, in order, as `Ime::Commit`;
- a press that only typed its own characters is sent as the key, as before;
- a non-text key (Enter, Tab, arrows, Backspace, Escape, Ctrl or Cmd held)
  passed on after a commit is sent after the commits;
- a Cmd press always reaches the app, so shortcuts such as Cmd+Q cannot be
  swallowed by an input method.

`insertText:` outside a key press (character viewer, dictation, a clicked
candidate) is always a commit. The tests in `ime_press.rs` run as part of
NyX's tests (`src/input.rs` includes the file).

Disallowing input (`Window::set_ime_allowed(false)`) also asks the input
method to discard its composition, so turning input off and on again ends a
composition for good (NyX does this when focus leaves a pane).

### The patch: asking before the app terminates

Upstream winit lets `terminate:` (the menu's Quit, the Dock, logout) end the
app without asking it. Patched, the application delegate implements
`applicationShouldTerminate:` and calls a handler the app registers with
`ActiveEventLoopExtMacOS::on_terminate_request`
(`src/platform_impl/macos/app_state.rs`, `event_loop.rs`,
`src/platform/macos.rs`). The delegate handles pending user events at once
and lets the app terminate only if it called `exit()`; with no handler it
terminates as before. NyX uses this to show its confirmation when a program
is still running.

### The patch: a key press sent round again

A web view in the window sends a key press its page made nothing of through
`NSApplication` once more, some time later. If the keys went to winit's view
in between, it would type what the page already had. Patched, `keyDown:` first
asks a function the app registers with
`winit::platform::macos::set_key_down_filter`, giving it the event's timestamp
and key code, and returns at once when that says no
(`src/platform_impl/macos/view.rs`, `src/platform/macos.rs`). With no function
registered nothing changes.

### The patch: resizes inside an event handler

A resize or a scale change that arrives while the app is inside its event
handler (a modal dialog) is queued instead of calling the handler again.
