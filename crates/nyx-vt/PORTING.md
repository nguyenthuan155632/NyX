# Porting Nyx from `alacritty_terminal` to `nyx-vt`

`nyx-vt` replaces the emulation half of the vendored `alacritty_terminal` and
`vte`: `Term`, its grid, cells, colours, selection and events. The PTY half
(`tty`, `EventLoop`, `Msg`, `FairMutex`, `Wakeup`/`Exit`) moves to `nyx-pty`;
see its `PORTING.md`. This file lists every engine item Nyx's code uses today
and what to call instead. Call sites are given as `file:function`.

## The model in one paragraph

`Terminal` does no I/O and has no listener, lock or thread. Bytes go in with
`advance(&[u8])`. Afterwards the host takes `drain_events()` (things to act
on) and `take_replies()` (bytes to write to the PTY). Colour queries
(OSC 4/10/11/12 `?`) and size reports (CSI 14/16/18 t) are answered inside
the crate from `palette()` and `set_cell_size_px()`, so the closures carried
by `ColorRequest`, `TextAreaSizeRequest` and `ClipboardLoad` are gone.

## Locking

There is no `FairMutex` in the crate and nothing in it locks. The host owns
the `Terminal`. With `nyx-pty` the terminal sits in an
`Arc<nyx_pty::TermLock<_>>`, which the PTY consumer and the UI share.
`nyx_pty::Sink` is a foreign trait and `Terminal` a foreign type, so wrap the
terminal in a small Nyx type. This also lets query replies go out from the
PTY thread at once, without waiting for the UI:

```rust
pub struct PaneTerm {
    pub term: nyx_vt::Terminal,
    writer: nyx_pty::Writer,
}

impl nyx_pty::Sink for PaneTerm {
    fn advance(&mut self, bytes: &[u8]) {
        self.term.advance(bytes);
        if self.term.has_replies() {
            let _ = self.writer.write(self.term.take_replies());
        }
    }
}
```

`Terminal::new(cols, lines, config)` takes no writer. Replies queued by calls
the UI makes (`resize` with mode 2048 set, `clipboard_reply`) must be flushed
the same way after the call. `scene.rs:PaneView::term` becomes
`&TermLock<PaneTerm>`.

## Construction and sizing

| Nyx today | nyx-vt |
|---|---|
| `term::Config { scrolling_history: n, ..Default::default() }` (`main.rs:start_pane`) | `nyx_vt::Config { scrollback: n, ..Default::default() }` |
| `Term::new(config, &TermSize::new(c, l), listener)` | `Terminal::new(c, l, config)` |
| `Arc::new(FairMutex::new(term))` | `Arc::new(TermLock::new(PaneTerm { term, writer: pty.writer() }))` |
| `term.resize(TermSize::new(c, l))` (`main.rs:Pane::resize`) | `term.resize(c, l)`, then flush replies |
| `WindowSize { cell_width, cell_height, .. }` given to `Msg::Resize` | also `term.set_cell_size_px(w, h)` when the grid is created and in `main.rs:refresh_metrics`; CSI 14 t, 16 t, mode 2048 and the image context use it |
| `term.screen_lines()`, `grid.columns()` (`Dimensions`) | `term.lines()`, `term.cols()` |
| theme colours handed out in `main.rs:theme_color` | `term.palette_mut().set_theme(&table, fg, bg, Some(cursor))` once per pane after `new`; convert `[u8; 3]` with `Rgb::new` |

`Config` also has `cursor_shape`, `cursor_blinking`, `allow_clipboard_read`
(default off, as with alacritty's default `Osc52::OnlyCopy`),
`allow_clipboard_write` (default on), `word_separators` (same default as
alacritty's `semantic_escape_chars`), `version_string` (XTVERSION),
`max_string_len`, `sync_timeout` and `quirks` (leave at default in the app).

## Feeding bytes and the PTY loop

| Nyx today | Replacement |
|---|---|
| `tty::new`, `tty::Options`, `tty::Shell` (`startup.rs`, `main.rs:spawn_pane`) | `nyx_pty::Pty::spawn`, `nyx_pty::Command` |
| `PtyLoop::new(term, listener, pty, ..).spawn()` (`main.rs:start_pane`) | `pty.attach(term.clone(), move \|ev\| ...)` |
| `Processor::advance(&mut term, bytes)` (inside the event loop) | `Terminal::advance(bytes)`, called by `PaneTerm`; any chunk size, split anywhere |
| `sender.send(Msg::Input(..))` (`main.rs:Pane::write`) | `pty.write(..)` |
| `sender.send(Msg::Resize(..))` | `pty.resize(..)` |
| `Msg::Shutdown` in `Drop for Pane` | drop the `Pty` |
| `impl EventListener for Listener` | removed; see Events |

Synchronized output (mode 2026) used to be buffered inside `vte`'s processor.
Now bytes are applied at once and `TermMode::SYNC_UPDATE` is set. Before
drawing a pane, call `term.sync_pending(Instant::now())` and skip the pane
while it returns true. Schedule a redraw for `term.sync_deadline()`, and
redraw on `Event::SyncEnded`.

## Rendering a frame (`render.rs:Snapshot::take`)

`renderable_content()` and `display_iter` are replaced by row access. Each
viewport row is one contiguous `&[Cell]` (16 bytes each, `repr(C)`).

```rust
let offset = term.display_offset() as i32;
let selection = term.selection_range();          // was RenderableContent::selection
let palette = term.palette();                    // was RenderableContent::colors
for y in 0..term.lines() {
    let row = term.viewport_row(y);
    for (x, cell) in row.cells().iter().enumerate() {
        let point = Point::new(y as i32 - offset, x);   // was cell.point
        // ...
    }
}
```

| Nyx today | nyx-vt |
|---|---|
| `cell.point.line.0 + offset` | the loop's `y` |
| `cell.c` | `cell.ch` (a literal `'\t'` can still be stored at a tab start; keep the `is_control()` check) |
| `cell.zerowidth()` | `row.zerowidth(x)` (`&[char]`, empty when none) |
| `cell.hyperlink()` / `link.uri()` | `row.extra(cell).and_then(\|e\| e.hyperlink.as_deref())`, field `.uri`, `.id: Option<String>` (no generated `<n>_alacritty` ids) |
| underline colour (`cell.underline_color()`, not used yet) | `row.extra(cell).and_then(\|e\| e.underline_color)`; `None` means the foreground |
| `cell.fg`, `cell.bg` (`vte::ansi::Color`) | `cell.fg`, `cell.bg` (`nyx_vt::Color`, packed; `.kind()` gives `ColorKind::{Default, Indexed(u8), Rgb(Rgb)}`) |
| `render.rs:resolve(color, colors, theme)` | `palette.resolve(cell.fg, true)` / `palette.resolve(cell.bg, false)`; it applies OSC 4/10/11 overrides and the theme |
| `Flags::WIDE_CHAR` | `Flags::WIDE` |
| `Flags::WIDE_CHAR_SPACER` | `Flags::WIDE_SPACER` |
| `Flags::LEADING_WIDE_CHAR_SPACER` | `Flags::LEADING_SPACER` |
| `Flags::ALL_UNDERLINES` | `cell.flags.underline() != UnderlineStyle::None` (`Single, Double, Curly, Dotted, Dashed`) |
| `Flags::STRIKEOUT` | `Flags::STRIKE` |
| `Flags::BOLD`, `ITALIC`, `DIM`, `INVERSE`, `HIDDEN` | same names |
| (none) | `Flags::OVERLINE`, `Flags::BLINK` |
| `RenderableContent::selection` + `s.contains(cell.point)` | `term.selection_range()` + `range.contains(point)` |
| `term.renderable_content().cursor` | `term.cursor()` → `CursorState { col, line, shape, blinking, pending_wrap }`; viewport row is `line as i32 + offset` |
| `CursorShape::{Block, Beam, Underline, HollowBlock, Hidden}` | `nyx_vt::CursorShape`, same variants; `Hidden` when DECTCEM is reset |
| `colors[NamedColor::Cursor]` with fallback `theme.cursor` | `palette.cursor()` (theme cursor or OSC 12); `None` only if the theme gave none |
| `NamedColor::Dim*`, `DimForeground` | no equivalent and not needed: SGR 2 sets `Flags::DIM` and Nyx's `dim()` applies it |

### Damage

Nyx does not use `TermDamage` today; it re-hashes every row. To skip
unchanged rows, use `term.damage()` (`Damage::Full`, or `Damage::Rows`
yielding viewport rows; the old and new cursor rows are included) and call
`term.reset_damage()` after drawing. Scrolling the viewport, selection
changes, palette changes and resize all report `Full`.

## Colours and palette

| Nyx today | nyx-vt |
|---|---|
| `TermEvent::ColorRequest(i, fmt)` + `term.colors()[i]` + `theme_color` (`main.rs:terminal_event`) | nothing: answered internally from the palette; delete `theme_color` |
| `term.colors()[i]` (program override) | `palette.indexed_override(i)`, `palette.dynamic_override(DynamicColor::..)` |
| `vte::ansi::Rgb { r, g, b }` | `nyx_vt::Rgb { r, g, b }` (`Rgb::new`, `to_array`) |
| (none) | `Event::ColorsChanged` after OSC 4/10/11/12/104/110-112; `palette.generation()` for caches |

## Modes for input encoding (`input.rs`, `main.rs`)

| Nyx today | nyx-vt |
|---|---|
| `*term.mode()` (`main.rs:Pane::mode`) | `term.mode()` (returns `TermMode` by value) |
| `TermMode::APP_CURSOR`, `BRACKETED_PASTE`, `FOCUS_IN_OUT`, `ALT_SCREEN`, `ALTERNATE_SCROLL`, `SGR_MOUSE`, `MOUSE_DRAG`, `MOUSE_MOTION`, `MOUSE_MODE` | same names; `contains`, `intersects` and `\|` work as before |

Differences: `MOUSE_MODE` also covers `MOUSE_X10` (mode 9). X10 reports
presses only, so `input.rs:mouse_report` should skip releases when only
`MOUSE_X10` is set. `UTF8_MOUSE`, `URXVT_MOUSE` and `SGR_PIXELS_MOUSE` are
tracked, but Nyx's encoder ignores them (it did before too). `APP_KEYPAD` and
`ALT_SENDS_ESC` are available. The kitty keyboard flags are in
`term.keyboard_flags()` (bits in `nyx_vt::modes::kitty`). The protocol is
off unless `Config::kitty_keyboard` is set, matching what Nyx advertised
before; turn it on once `input.rs` can encode keys that way.

## Selection (`main.rs:pane_button`, `pane_motion`, `run`)

| Nyx today | nyx-vt |
|---|---|
| `Point::new(Line(r - offset), Column(c))` (`main.rs:Pane::grid_point`) | `Point::new(r as i32 - offset as i32, c)` (`line` < 0 is scrollback) |
| `index::Side::{Left, Right}` | `nyx_vt::Side` |
| `SelectionType::{Simple, Semantic, Lines}` | `SelectionKind::{Simple, Semantic, Lines}` (also `Block`) |
| `term.selection = Some(Selection::new(ty, point, side))` | `term.start_selection(kind, point, side)` |
| `term.selection.as_mut().map(\|s\| s.update(point, side))` | `term.update_selection(point, side)` |
| `term.selection = None` | `term.clear_selection()` |
| `term.selection_to_string()` (`run`, `Action::Copy`) | same name |

Selections are anchored to absolute lines and survive scrolling. They are
cleared when their text is overwritten, scrolled out or reflowed by
`resize`.

## Scrolling and scrollback

| Nyx today | nyx-vt |
|---|---|
| `term.scroll_display(Scroll::Delta(n))` (`mouse_wheel`) | same; positive is towards older lines |
| `Scroll::PageUp`, `PageDown`, `Top`, `Bottom` (`key`, `run`) | same variants |
| `term.grid().display_offset()` | `term.display_offset()` |
| `term.grid_mut().clear_history()` + `selection = None` (`run`, `Action::ClearScrollback`) | `term.clear_history()` (also clears the selection) |
| (none) | `history_len()`, `set_scrollback(n)`, `semantic_marks()` (OSC 133 prompts) |

## Events (`main.rs:terminal_event`)

Drain after each `Wakeup` from `nyx-pty`, with the lock held only for the
drain: `let evs: Vec<_> = pane.term.lock().term.drain_events().collect();`.

| `alacritty_terminal::event::Event` | Replacement |
|---|---|
| `Wakeup` | `nyx_pty::Event::Wakeup` |
| `Exit`, `ChildExit(_)` | `nyx_pty::Event::Exit(status)` |
| `Title(t)`, `ResetTitle` | `Event::Title(t)`, `Event::ResetTitle` |
| `PtyWrite(text)` | `take_replies()` (in `PaneTerm::advance`) |
| `TextAreaSizeRequest(fmt)` | answered internally; keep `set_cell_size_px` current |
| `ColorRequest(i, fmt)` | answered internally from the palette |
| `ClipboardStore(_, text)` | `Event::ClipboardStore { clipboard, text }` |
| `ClipboardLoad(_, fmt)` | `Event::ClipboardLoad { clipboard, terminator }` → `term.clipboard_reply(clipboard, &text, terminator)`, then flush replies |
| `MouseCursorDirty` | `Event::MouseModeChanged` |
| `CursorBlinkingChange` | `Event::CursorStyleChanged` |
| `Bell` | `Event::Bell` |
| (none) | `IconName`, `CwdChanged(path)`, `Notification { title, body }`, `ColorsChanged`, `ScreenChanged { alternate }`, `CommandFinished { exit }`, `SyncEnded` |

## Title and working directory

`term.title()` returns the current title (`None` after a reset), so the pane
can read it instead of caching it from events. `term.cwd()` and
`Event::CwdChanged` carry the OSC 7 (or OSC 1337 `CurrentDir=`) directory.
These can be used before falling back to `nyx_pty`'s process lookup.

## URL or hyperlink at a point (⌘-click, `main.rs:link_at`)

Replace Nyx's `link_at` body with:

```rust
term.link_at(point)
    .map(|l| l.uri)
    .filter(|u| ["http://", "https://", "mailto:"].iter().any(|s| u.starts_with(s)))
```

`Terminal::link_at` returns the OSC 8 hyperlink under the point. Otherwise
it returns a URL found in the text: it follows soft wraps (up to 64 rows),
strips trailing punctuation and unbalanced closing brackets, and recognises
`https http file ftp sftp ssh git gemini gopher news: mailto:`. `Link` also
has `start`, `end` (for hover underlining) and `explicit`. Keep the scheme
filter if Nyx should still open only web and mail links.

## Images

Nyx has no image support today. `nyx-vt` streams kitty (APC `G`), iTerm2
(OSC 1337 `File=`) and sixel (DCS `q`) payloads to a host
`GraphicsHandler` installed with `set_graphics_handler`. The handler decodes
the image and returns `GraphicsCommand`s. Draw `term.visible_placements()`.
Without a handler, payloads are discarded at no cost.

## Items with no direct equivalent

* `EventListener`, `Listener`, `UserEvent::Term`: replaced by polling
  `drain_events()` on `nyx_pty::Event::Wakeup`.
* `FairMutex`, `EventLoop`, `EventLoopSender`, `Msg`, `tty`, `WindowSize`,
  `TermSize`: `nyx-pty` (`TermLock`, `Pty`, `Writer`, `WindowSize`); no type
  at all for `TermSize`.
* `RenderableContent`, `display_iter`, `Indexed<&Cell>`: the row loop above.
* `Colors` and `NamedColor`: `Palette`. Nyx's dim and selection colours stay
  in Nyx.
* `vi_mode`, `TermDamage`, `ansi::Processor`, `ansi::Handler`: Nyx's app code
  does not use them. `Processor` appears only in Nyx's `tests/differential.rs`
  and `benches/engine.rs`. They compare the vendored engine with upstream and
  can be removed: `nyx-vt` has its own differential tests and throughput
  bench, and `tests/event_loop.rs` maps onto `nyx-pty`'s tests.

## Gaps to decide on

* `Terminal` cannot implement `nyx_pty::Sink` directly (orphan rule); use the
  `PaneTerm` wrapper above.
