# nyx-images

Inline images for [`nyx-vt`](../nyx-vt): the kitty graphics protocol
(including virtual placements shown by Unicode placeholder cells) and
iTerm2's `OSC 1337 ; File=` inline images.

nyx-vt streams image payloads to a `GraphicsHandler` and keeps placements
anchored to its rows: they scroll with the text, move into the scrollback,
are cleared with the screen, kept apart per screen and remapped when lines
are rewrapped. This crate is the handler. It parses the protocols, reads and
decodes the data, keeps decoded images within a memory budget, answers
kitty commands, and tells the renderer what to draw.

Dependencies: `nyx-vt` (path), `png`, `zune-jpeg` + `zune-core`, `flate2`,
`gif`, and `libc` on Unix (shared memory). Base64 is built in.

## What is supported

* **Kitty graphics.** Transmission direct (chunked with `m=1`/`m=0`), from a
  file (`t=f`), a temporary file (`t=t`: only in the usual temporary
  directories, resolved so `/tmp` and `/private/tmp` match, including
  `$TMPDIR`; the name must contain `tty-graphics-protocol`; deleted after
  reading) and POSIX shared memory (`t=s`, unlinked after reading). Formats
  `f=100` (PNG), `f=24`, `f=32`, with `o=z`. Actions `t`, `T`, `p`, `q`, `d`;
  every delete mode (`a c i n p q r x y z`) in both the keep (lowercase) and
  free (uppercase) forms. Ids `i`, `I` (the terminal assigns an `i` and
  reports it), `p`; `OK` and error replies honouring `q=1` and `q=2`.
  Placement at the cursor with `c`/`r` or the native size, source rectangle
  `x y w h`, cell offsets `X Y`, cursor policy `C=0`/`C=1` (after the image,
  on its last row; at the right edge, the start of the next line), z layers
  (below backgrounds under -2^30, below text under 0, above text).
* **Virtual placements and Unicode placeholders.** `U=1` placements are
  shown only by cells holding U+10EEEE: the foreground colour gives the image
  id (with the high byte from the third diacritic), the underline colour the
  placement id, and the row/column diacritics the slice; missing diacritics
  are inferred from the cell to the left. The image is fitted into the
  placement's box, keeping its aspect ratio, centred.
* **Not supported** (reply `EINVAL`): animation (`a=f`, `a=a`, `a=c`) and
  relative placements (`P`, `Q`). Sixel payloads are ignored.
* **iTerm2.** `File=` with `inline=1`: PNG, JPEG and the first frame of a
  GIF; `width`/`height` in cells, `px`, `%` or `auto`;
  `preserveAspectRatio`; `size` checked. `inline=0` (downloads) are dropped
  without being decoded or written anywhere. Multipart transfers are
  ignored.
* **Limits.** Decoded data per terminal within a budget (default 320 MiB),
  least recently used images evicted first, images off screen before images
  on screen; images larger than the budget are refused before decoding.
  At most 4096 images and 4096 placements (and 4096 virtual placements) per
  screen, 10000x10000 pixels, 1000x1000 cells per placement, 4 KiB of
  control data, an iTerm2 file of at most 64 MiB decoded; base64 and zlib
  output are bounded by the budget or the declared raw size.
* **Background decoding.** With a waker set, PNG/JPEG/GIF images over a
  million pixels decode on a worker thread. Their placement (and the cursor
  movement) happens at once, from the header; replies wait for the decode,
  and every reply after them (the terminal's own included) waits behind
  them.

## API

```rust
pub struct Images;                          // Clone; one per terminal
impl Images {
    pub fn new() -> Images;                 // DEFAULT_BUDGET (320 MiB)
    pub fn with_budget(bytes: usize) -> Images;
    pub fn attach(&self, term: &mut Terminal);          // installs the handler
    pub fn handler(&self) -> Box<dyn GraphicsHandler>;  // what attach installs

    pub fn advance(&self, term: &mut Terminal, bytes: &[u8]); // instead of term.advance
    pub fn take_replies(&self, term: &mut Terminal) -> Vec<u8>; // instead of term.take_replies
    pub fn has_replies(&self, term: &Terminal) -> bool;
    pub fn sync(&self, term: &mut Terminal);            // after resize, clear_history, ...
    pub fn set_waker(&self, waker: Option<Waker>);      // Arc<dyn Fn() + Send + Sync>
    pub fn poll(&self, term: &mut Terminal) -> bool;    // when the waker fired

    pub fn frame(&self, term: &Terminal, out: &mut Frame);
    pub fn removed_generation(&self) -> u64;
    pub fn has_uid(&self, uid: u64) -> bool;
    pub fn pixels(&self, uid: u64) -> Option<Arc<Pixels>>;

    pub fn set_budget(&self, bytes: usize);
    pub fn set_cell_size(&self, width: u32, height: u32);
    pub fn budget(&self) -> usize;
    pub fn used(&self) -> usize;
    pub fn image_count(&self) -> usize;
    pub fn placement_count(&self) -> usize;
    pub fn virtual_count(&self) -> usize;
}

pub struct Frame {
    pub draws: Vec<Draw>,                   // z order, lowest first
    pub placeholders: Vec<(usize, usize)>,  // (viewport row, col) of U+10EEEE cells
}
impl Frame { pub fn hides(&self, row: usize, col: usize) -> bool; }

pub struct Draw {
    pub uid: u64,              // texture cache key; new for every transmission
    pub image_id: u32,         // protocol id (informational)
    pub pixels: Arc<Pixels>,   // premultiplied RGBA8: width, height, rgba
    pub src: [f32; 4],         // source rect in image pixels: x, y, w, h
    pub dst: [f32; 4],         // viewport cells: left, top, width, height
    pub z: i32,
    pub layer: Layer,          // BelowBackground | BelowText | AboveText
}
```

`dst` is relative to the viewport's top-left cell and already includes the
display offset and the pixel offsets inside the first cell (as fractions of
a cell), exactly like `ImageDraw::dst` before: multiply by the cell size and
add the pane origin. `top` is negative for an image that starts above the
viewport. The public modules `base64`, `decode`, `kitty`, `iterm` and
`placeholder` hold the building blocks (decoders, parsers, diacritics
table) for tests and tools.

## How the app wires this in

**Who owns what.** Each pane owns one `Images` next to its
`nyx_vt::Terminal`, inside the same lock (the `PaneTerm` of nyx-vt's
`PORTING.md`). The handler installed in the terminal and the `Images` handle
share one store through an internal `Arc<Mutex<_>>`; that mutex is only
ever taken while the terminal lock is held, so it is never contended and
cannot deadlock. Never call `Images` methods that take the terminal without
holding the terminal lock.

```rust
pub struct PaneTerm {
    pub term: nyx_vt::Terminal,
    pub images: nyx_images::Images,
    writer: nyx_pty::Writer,
}

impl PaneTerm {
    fn new(cols: usize, lines: usize, config: nyx_vt::Config, image_memory_mib: usize,
           writer: nyx_pty::Writer, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let mut term = nyx_vt::Terminal::new(cols, lines, config);
        term.set_cell_size_px(cell_w, cell_h);
        let images = nyx_images::Images::with_budget(image_memory_mib << 20);
        images.set_cell_size(cell_w as u32, cell_h as u32);
        images.attach(&mut term);
        // Was `term.set_image_waker`: post `UserEvent::Images(pane_id)`.
        images.set_waker(Some(std::sync::Arc::new(wake)));
        PaneTerm { term, images, writer }
    }

    fn flush(&mut self) {
        if self.images.has_replies(&self.term) {
            let _ = self.writer.write(self.images.take_replies(&mut self.term));
        }
    }
}

impl nyx_pty::Sink for PaneTerm {
    fn advance(&mut self, bytes: &[u8]) {
        self.images.advance(&mut self.term, bytes);
        self.flush();
    }
}
```

**Replies.** All replies go out through `Images::take_replies`, which
returns the terminal's own replies and the image replies in order, and
holds back everything behind a reply that waits for a background decode.
Call it (via `flush`) wherever the app used to call `term.take_replies()`:
after `advance`, after `resize` (mode 2048 reports), after
`clipboard_reply`, and after `poll`.

**Events.**

| When | Call |
|---|---|
| bytes from the PTY | `images.advance(&mut term, bytes)`, then `flush()` (in `Sink::advance`) |
| the waker fired (`UserEvent::Images(id)`, from the decoder thread) | with the lock: `if images.poll(&mut term) { request_redraw }`, then `flush()` |
| resize | `term.resize(c, l)`, then `images.sync(&mut term)`, then `flush()` |
| cell size change (`refresh_metrics`) | `term.set_cell_size_px(w, h)` and `images.set_cell_size(w, h)` |
| screen switch, ED 2/3, RIS, scrolling | nothing: the terminal moves or drops the placements, the store follows at the next `advance`/`sync` |
| host actions `clear_history`, `set_scrollback` | the terminal call, then `images.sync(&mut term)` |
| `image_memory` config change | `images.set_budget(mib << 20)` |
| pane close | drop the `PaneTerm`; the decoder thread ends when the last handle goes |

**Each frame** (in `Snapshot::take`, under the lock, replacing
`term.image_draws(&mut self.images)`):

```rust
// `self.frame` is a nyx_images::Frame kept in the Snapshot; `frame`
// clears and refills it.
pane.images.frame(&term, &mut self.frame);
// Text: skip the glyph of placeholder cells (was `cell.c == PLACEHOLDER`).
if self.frame.hides(y, x) { /* draw a space */ }
// Textures (was `term.graphics().removed_generation()` / `has_uid`):
let removed = pane.images.removed_generation();
if removed != cache.images_removed {
    cache.images_removed = removed;
    cache.textures.retain(|uid, _| pane.images.has_uid(*uid));
}
// `add_images` works unchanged on `&self.frame.draws`: `d.uid`, `d.pixels`,
// `d.src`, `d.dst`, and `d.layer` instead of comparing `d.z` with
// BELOW_BACKGROUND.
```

`frame` costs one pass over the placements in view plus a scan of the
visible rows for U+10EEEE; nothing is allocated once the `Frame` has grown.

**Feeding the terminal directly.** If some path calls `term.advance` itself,
call `images.sync(&mut term)` afterwards. Without `Images::advance`, three
things are only approximate until that sync: frees after a positional
uppercase delete, `d=q` deletes, and the move to the next line after an
image that reaches the right edge; and replies waiting for a decode may be
queued after terminal replies that came later in the same input.

## Why `Images::advance` splits the input

Some work needs the terminal's state, which a `GraphicsHandler` cannot see
while the terminal is calling it: deleting by cell and z-index (`d=q`),
freeing images whose last placement was removed by a positional delete,
moving the cursor to the next line after a full-width image, and keeping a
reply that waits for a decode in front of the terminal's later replies.
`Images::advance` splits the input right after every `ESC \` (which ends
every kitty command) and after every `ESC c` (RIS, which the handler is not
told about), and after each piece calls `sync`. The parser is resumable at
any byte, so splitting changes nothing else; the tests compare the result of
every split position with the unsplit input. Each change listed below would
remove one of these workarounds.

## Changes needed in nyx-vt

1. **Placements below a scroll region that feeds the scrollback**
   (`src/term/control.rs`, `Terminal::scroll_up_from`). When the region
   starts at line 0 of the main screen and ends above the bottom, the rows
   below it keep their screen position but get new absolute line numbers.
   The code calls `region_changed(after + bottom, after + lines, 0)`, which
   clears placements under the *new* numbers; the placements anchored to
   those rows keep their *old* numbers and so show one row higher per
   scrolled line (inside the region). They should move by `+n` instead: for
   `before + bottom .. before + lines` add `n` to `line` (a
   `Placements::shift` without the range check of `shift_region`). Test:
   `lines_below_a_scroll_region_keep_their_images` (ignored until fixed).
2. **ED 0 and ED 1 should not remove placements** (`src/term/control.rs`,
   `Terminal::erase_display`, cases 0 and 1 call
   `clear_placements_on_screen`). kitty and the previous engine remove
   images only for ED 2 and ED 3, and nyx-vt's own documentation says so.
   As it is, `CSI J` with the cursor on an image's last row (where kitty
   leaves it after `C=0`) deletes the image. Test:
   `erasing_below_the_cursor_keeps_images` (ignored until fixed).
3. **Cursor after a placement at the right edge** (`src/term/strings.rs`,
   `Terminal::apply_graphics`, `GraphicsCommand::Place` with
   `move_cursor`). nyx-vt leaves the cursor on the last column with a
   pending wrap; kitty moves it to column 0 of the next line (index,
   scrolling if needed). Worked around in `Images::sync` by feeding `CR IND`
   when the cursor is still where the placement left it.
4. **Notify the handler of RIS and screen switches** (`src/graphics.rs`,
   `GraphicsHandler`; called from `full_reset`, `enter_alt`, `leave_alt` in
   `src/term/control.rs`). Add provided methods `fn reset(&mut self) {}` and
   `fn screen_changed(&mut self, alternate: bool) {}`. Worked around by
   splitting the input after `ESC c` and comparing `is_alt_screen()` at each
   sync and payload start; a switch to the alternate screen and back between
   two syncs goes unnoticed (stale alternate-screen images are then kept
   until evicted).
5. **A place in the reply stream for late replies** (`src/graphics.rs`,
   `GraphicsCommand`; `src/term/mod.rs`, `replies`). For example
   `GraphicsCommand::ReplyLater(token)` that holds the terminal's later
   replies back until `Terminal::complete_reply(token, bytes)`. Worked
   around by splitting the input after every ST and keeping an ordered
   queue in the store (`Images::take_replies`).
6. **Delete by cell and z-index** (`src/graphics.rs`, `DeleteTarget`):
   `AtCellZ(col, line, z)` for kitty `d=q`. Worked around in `sync` by
   deleting the matching placements one by one.
7. **Placements of the inactive screen** (`src/term/mod.rs`,
   `Terminal::placements`): add `placements_of(alternate: bool)` (and a
   screen for `GraphicsCommand::Delete`). Images evicted while their screen
   is inactive keep their placements in the terminal until that screen is
   active again; they are not drawn meanwhile and are removed at the next
   sync there.
8. **Cell size getter** (`src/term/mod.rs`): `Terminal::cell_size_px()`.
   Commands use the size in `GraphicsContext`; drawing placeholder cells
   uses the last size seen or `Images::set_cell_size`.
9. Only if iTerm2 multipart transfers are wanted: route `1337;FileEnd` to
   the handler (`src/term/strings.rs`, `is_iterm_image`).

## Tests

```sh
cargo test --release
cargo test --release -- --ignored   # the two cases waiting for nyx-vt fixes
```

* `tests/images.rs`: the 32 scenarios of the previous engine (queries,
  quiet levels, chunked transmission split anywhere, raw/zlib formats, ids,
  numbers and placement ids, every delete mode, scrolling and scroll
  regions, clears, alternate screen and RIS, resize, budget and eviction,
  file/temp file/shared memory, background decoding with ordered replies,
  iTerm2, hostile input, base64, decoders, kitty and iTerm2 arguments, and
  Unicode placeholders including two captures from a TUI program), plus one
  ignored case (nyx-vt change 1).
* `tests/anchoring.rs`: placements follow their text through reflow
  (narrower, wider, into the scrollback and back), screens keep separate
  ids, host scrollback clearing, cursor wrap at the right edge, deferred work
  done before the next byte, and one ignored case (nyx-vt change 2).
* `tests/protocol.rs`: refused actions, retransmission, layers, display
  offset, aborted and interleaved transmissions, sixel, iTerm2 limits,
  placement and image limits, reply pass-through, feeding the terminal
  directly.
* `tests/hostile.rs`: random kitty commands (random keys and values,
  truncated, cancelled) mixed with iTerm2 images, text, scroll regions,
  screen switches, resizes, RIS and scrollback clears, checking after each
  step that the store and the terminal agree and that limits hold; damaged
  PNG/JPEG/GIF/zlib through both protocols; giant declared sizes; the same
  input split at every byte, byte by byte and in random pieces, compared
  with the unsplit result.

No test reads files outside the crate (temporary files are created in the
system temporary directory and removed).
