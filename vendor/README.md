# Vendored crates

These directories are modified copies of crates published on crates.io.

| Directory | Upstream | Licence |
|---|---|---|
| `alacritty_terminal` | [alacritty_terminal 0.26.0](https://github.com/alacritty/alacritty) | Apache-2.0 |
| `vte` | [vte 0.15.0](https://github.com/alacritty/vte) | Apache-2.0 OR MIT (used here under Apache-2.0) |

Each directory keeps its upstream licence file.

## Changes from upstream

- `vte`: printable ASCII is handled in runs, CSI parameters are parsed in a
  tight loop, non-ASCII text is decoded in runs, and characters or C1 controls
  split across two reads are no longer dropped.
- `alacritty_terminal`: runs of ASCII are written to the grid in one step,
  rows recycled from scrollback are prefetched, and the pty event loop is
  replaced by separate reader, parser and writer threads.
- `alacritty_terminal`: `Msg::ResizeTerminal` resizes the grid and the pty
  from the event loop, after the output already read has been parsed (a held
  synchronized update included), so a redraw written for the old size is never
  laid out at the new one.
- `alacritty_terminal`: kitty graphics Unicode placeholders (`U=1` virtual
  placements shown by U+10EEEE cells) are supported.

`tests/differential.rs` in the project root checks that these copies produce
the same terminal state as the unmodified releases.
