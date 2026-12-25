# How NyX is built

## Where to change what

| Task | Start at | Who changes the state | Rule | Test |
| --- | --- | --- | --- | --- |
| Give a pane its number: the first shell, a new tab, a split, a page shown in the other engine, a restored pane | `PaneIds` in [`src/workspace.rs`](../src/workspace.rs) | Only `PaneIds::fresh`. `App` and `startup::first_shell` ask it for a `PaneId`, and `Pane::start` uses that up | No number is given twice in a run, so what a closed pane still tells reaches no other pane. A tab that cannot be restored uses none (`PaneIds::if_made`) | `cargo test --locked -p nyx --bin nyx workspace` |
| Take panes away: one, a tab's or a window's, a page that is shown in the other engine instead, or a page's terminal | `Teardown` in [`src/app/teardown.rs`](../src/app/teardown.rs) | Only `Teardown::close` takes panes and the views of pages out of `App`, which calls it in `App::let_go`. `Teardown::terminals_ended` leaves a page to the person | A page answers each command that waits while it is there (`Tickets::reply` keeps the first answer), then its pane goes, then its view. A page that lost only its terminal stays, and `App::web_effects` does what it still asks | `cargo test --locked -p nyx --bin nyx teardown` |

## The parts

NyX is its own code from top to bottom: the escape-sequence parser, the
grid, the pty layer and the image protocols are three small crates in this
repository. The engine has no dependencies and no `unsafe`. There is no
plugin system, no scripting language and no settings UI to maintain.

- **Engine.** `crates/nyx-vt` is the terminal: a table-driven parser, a ring
  of 16-byte cells with scrollback and reflow, selection, and a damage list
  that tells the renderer which rows changed. It depends only on the standard
  library.
- **Shell I/O.** `crates/nyx-pty` starts the shell and moves bytes: one thread
  reads the pty into a lock-free buffer, another feeds the engine, and a window
  resize reaches the grid at the exact point in the output where the shell saw
  it, so a redraw in progress is never laid out at the wrong size. A prompt
  the shell marks (OSC 133 `A`) is cleared rather than rewrapped on a width
  change, so the shell's own redraw lands where the prompt started; earlier,
  finished prompts keep a right-aligned part at the right edge.
- **Images.** `crates/nyx-images` implements the kitty and iTerm2 image
  protocols on top of the engine, decodes off the main thread and keeps images
  attached to their text when lines rewrap.
- **Renderer.** `src/render.rs` draws with wgpu on Metal: an instanced
  rounded-rectangle pipeline for the chrome and a glyph atlas for text, with
  rows cached by content so an unchanged line costs nothing.
- **Chrome.** `src/ui.rs` is a pure function from window state to rectangles,
  labels and hit regions, which keeps it easy to test.
- **Startup.** `src/startup.rs` spawns the shell first and loads fonts and the
  GPU device in parallel.

## Development

```sh
cargo test --release --workspace     # app, engine, pty and image tests
cargo clippy --release --all-targets --workspace
```

`tests/event_loop.rs` runs the reader and parser threads against a real pty.
The engine has its own suite in `crates/nyx-vt/tests`, including a
differential test that replays random input through a reference
implementation and compares the screens.

The app icon is drawn by `scripts/make-icon.swift`; run
`swift scripts/make-icon.swift` from the project root to regenerate it. The
design boards the interface was built from are in [`design/`](../design).

---

[Back to the README](../README.md)
