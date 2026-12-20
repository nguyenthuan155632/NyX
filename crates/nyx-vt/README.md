# nyx-vt

`nyx-vt` is the terminal emulation core of NyX. It replaces the vendored
`alacritty_terminal` and `vte`. It turns the byte stream a program writes
into screen state: a grid of cells with scrollback, the cursor, modes,
palette, title and selection. It also produces the events and reply bytes
the host has to act on. It does no I/O and starts no threads, has no
dependencies, and leaves the PTY (`nyx-pty`), rendering, input encoding and
locking to the host.

## Design

* **Parser** (`src/parser.rs`). Paul Williams' DEC-compatible state machine
  (vt100.net/emu/dec_ansi_parser), extended for UTF-8. Text in the ground
  state is decoded as UTF-8, and ill-formed input becomes U+FFFD by the
  maximal-subpart rule. C1 controls are recognised as the code points
  U+0080–U+009F, as xterm does in UTF-8 mode. The parser is resumable at any
  byte, including inside a UTF-8 sequence, so input can be split anywhere.
  Printable ASCII, CSI parameters and string payloads are handled in bulk
  loops. CSI and DCS keep up to 32 parameters, with `:` sub-parameters.
* **Control strings.** OSC, DCS and APC payloads are buffered up to
  `Config::max_string_len` (8 MiB by default); longer strings are dropped.
  Image payloads (kitty APC `G`, sixel DCS `q`, iTerm2 OSC 1337 `File=`)
  are not buffered. They are streamed in pieces to a host `GraphicsHandler`,
  or discarded when none is installed.
* **Cells** (`src/cell.rs`). A `Cell` is 16 bytes and `repr(C)`: `char`,
  packed foreground and background `Color` (4 bytes each), `Flags` (u16) and
  a u16 index into the row's side storage. Combining marks, OSC 8 hyperlinks
  and underline colours live in that per-row side storage (`CellExtra`), so
  the common cell stays small and a row's cells can be uploaded to the GPU
  as one slice.
* **Grid** (`src/grid.rs`). All rows of a screen, history included, are one
  ring buffer. Once the history is full, scrolling advances the ring start
  without allocating or moving rows. Rows have absolute line numbers that
  stay fixed while text scrolls; selections and image placements are
  anchored to them. Changing the width reflows soft-wrapped lines on the
  main screen.
* **Damage.** A bit per screen line, plus a full-damage flag for scrolls,
  viewport and palette changes. `damage()` lists viewport rows,
  `reset_damage()` clears them.
* **Quirks.** The default behaviour follows xterm and the DEC
  specifications. `Config::quirks` switches individual behaviours to what
  alacritty does, so the differential tests can compare the two engines
  exactly. See [Quirks](#quirks).

## Usage

```rust
use std::time::Instant;
use nyx_vt::{Config, Damage, Event, Flags, Point, Rgb, Terminal};

let mut term = Terminal::new(80, 24, Config { scrollback: 10_000, ..Config::default() });
term.set_cell_size_px(9, 18); // for CSI 14/16 t, mode 2048 and images
let table = nyx_vt::color::default_table();
term.palette_mut().set_theme(&table, Rgb::new(0xd8, 0xd8, 0xd8), Rgb::new(0x18, 0x18, 0x18), None);

// Output from the PTY, in pieces of any size.
term.advance(b"\x1b]0;hello\x07\x1b[1;38;2;255;128;0mwarn\x1b[0m \xe4\xb8\xad\r\n\x1b[6n");

for event in term.drain_events() {
    match event {
        Event::Title(t) => println!("title: {t}"),
        Event::ClipboardStore { text, .. } => println!("copy: {text}"),
        _ => {}
    }
}
let replies = term.take_replies(); // here "\x1b[2;1R"; write it to the PTY

// Draw.
if !term.sync_pending(Instant::now()) {
    let palette = term.palette();
    let offset = term.display_offset() as i32;
    let selection = term.selection_range();
    let rows: Vec<usize> = match term.damage() {
        Damage::Full => (0..term.lines()).collect(),
        Damage::Rows(rows) => rows.collect(),
    };
    for y in rows {
        let row = term.viewport_row(y);
        for (x, cell) in row.cells().iter().enumerate() {
            if cell.flags.contains(Flags::WIDE_SPACER) {
                continue;
            }
            let fg = palette.resolve(cell.fg, true);
            let bg = palette.resolve(cell.bg, false);
            let marks = row.zerowidth(x);
            let link = row.extra(cell).and_then(|e| e.hyperlink.as_deref());
            let selected = selection.is_some_and(|s| s.contains(Point::new(y as i32 - offset, x)));
            // ...
        }
    }
    let cursor = term.cursor(); // viewport row: cursor.line as i32 + offset
    term.reset_damage();
}
```

Other entry points: `resize`, `scroll_display(Scroll::..)`, `clear_history`,
`start_selection` / `update_selection` / `selection_to_string`, `link_at`,
`clipboard_reply`, `mode`, `keyboard_flags`, `title`, `cwd`,
`semantic_marks`, `set_graphics_handler`, `visible_placements`.

## Supported control sequences

Everything below is taken from the dispatch code (`src/term/control.rs`,
`src/term/strings.rs`, `src/parser.rs`). Unlisted sequences are parsed and
ignored.

**C0:** BEL (`Event::Bell`), BS, HT, LF, VT and FF (LF, plus CR when LNM is
set), CR, SO (G1 into GL), SI (G0 into GL), CAN and SUB (abort the current
sequence), ESC. NUL, DEL and other C0 codes are ignored.

**C1** (as UTF-8 code points): IND, NEL, HTS, RI, SS2, SS3, DCS, SOS (ignored
string), DECID (0x9A, answered like DA1), CSI, ST, OSC, PM (ignored string),
APC.

**ESC:** `7` DECSC, `8` DECRC, `D` IND, `E` NEL, `H` HTS, `M` RI, `N` SS2,
`O` SS3, `Z` DECID, `c` RIS, `=` DECKPAM, `>` DECKPNM, `n` LS2, `o` LS3,
`\` ST, `# 8` DECALN, `( ) * +` designate G0–G3 with final `B` (ASCII), `0`
(DEC Special Graphics) or `A` (UK).

**CSI:**

| Final | Sequence |
|---|---|
| `@` | ICH |
| `A`, `B`, `C`, `D` | CUU, CUD, CUF, CUB |
| `E`, `F` | CNL, CPL |
| `G`, `` ` `` | CHA, HPA |
| `H`, `f` | CUP, HVP |
| `I`, `Z` | CHT, CBT |
| `J`, `? J` | ED 0–3 (`?` treated as plain ED) |
| `K`, `? K` | EL 0–2 (`?` treated as plain EL) |
| `L`, `M` | IL, DL |
| `P`, `X` | DCH, ECH |
| `S`, `T` | SU, SD (`T` with more than one parameter is ignored) |
| `a`, `e`, `d` | HPR, VPR, VPA |
| `b` | REP |
| `c`, `> c`, `= c` | DA1 (`CSI ?62;22;52c`), DA2 (`CSI >1;277;0c`, a fixed xterm patch level), DA3 (`DCS !\|00000000 ST`) |
| `g` | TBC 0 and 3 |
| `h`, `l`, `? h`, `? l` | SM, RM, DECSET, DECRST (see Modes) |
| `m` | SGR |
| `n`, `? n` | DSR 5 and 6, DECXCPR (`? 6`) |
| `r` | DECSTBM |
| `s`, `u` | SCOSC, SCORC |
| `t` | XTWINOPS 14 (text area pixels), 16 (cell pixels), 18 (size in cells), 22 and 23 (push and pop title) |
| `? u`, `> u`, `< u`, `= u` | kitty keyboard: query, push, pop, set (modes 1, 2, 3); stack of 16 per screen; only with `Config::kitty_keyboard` |
| `> q` | XTVERSION (`Config::version_string`) |
| `SP q` | DECSCUSR 0–6 |
| `$ p`, `? $ p` | DECRQM for ANSI and DEC modes |
| `! p` | DECSTR |

**Modes.** ANSI: 4 IRM, 20 LNM. DEC private: 1 DECCKM, 5 DECSCNM, 6 DECOM,
7 DECAWM, 9 X10 mouse, 12 cursor blink, 25 DECTCEM, 47, 1047 and 1049
(alternate screen), 66 DECNKM, 1000, 1002 and 1003 (mouse tracking), 1004
(focus events), 1005, 1006, 1015 and 1016 (mouse encodings), 1007 (alternate
scroll), 1036 and 1039 (state only, for the host's encoder), 1048 (save and
restore cursor), 2004 (bracketed paste), 2026 (synchronized output), 2048
(in-band resize reports). DECRQM reports all of these except 1036, 1039 and
1048, which it reports as not recognised.

**SGR:** 0; 1, 2, 3; 4 with `4:0`–`4:5` (none, single, double, curly,
dotted, dashed); 5 and 6 (blink); 7, 8, 9; 21 (double underline); 22, 23,
24, 25, 27, 28, 29; 30–37, 39, 40–47, 49, 90–97, 100–107; 38, 48 and 58 in
the forms `;5;n`, `;2;r;g;b`, `:5:n`, `:2:r:g:b` and `:2:cs:r:g:b`; 53 and
55 (overline); 59 (default underline colour).

**OSC:**

| Number | Meaning |
|---|---|
| 0, 2 | window title (`Event::Title`; an empty title is sent as `Title("")`) |
| 1 | icon name (`Event::IconName`) |
| 4 | set or query (`?`) palette entries; several pairs per sequence |
| 7 | working directory: `file://host/path` (percent-decoded) or a bare path (`Event::CwdChanged`) |
| 8 | hyperlink, with the `id=` parameter |
| 9 | notification (`9;4;…` progress reports are ignored) |
| 10, 11, 12 | set or query foreground, background and cursor colours; a chained `10;fg;bg` works |
| 52 | clipboard store; query only when `Config::allow_clipboard_read` is set |
| 104, 110, 111, 112 | reset palette entries (all or listed), foreground, background, cursor |
| 133 | shell integration `A`, `B`, `C`, `D[;exit]` (row marks, `Event::CommandFinished`) |
| 777 | `notify;title;body` |
| 1337 | `File=`, `MultipartFile=` and `FilePart=` streamed to the graphics handler; `CurrentDir=` |

Colour specs accepted: `rgb:R/G/B` (1–4 hex digits each), `#RGB`, `#RRGGBB`,
`#RRRGGGBBB`, `#RRRRGGGGBBBB`, `rgbi:R/G/B`. Queries are answered as
`rgb:RRRR/GGGG/BBBB` with the request's terminator (BEL or ST).

**DCS:** `$ q` DECRQSS for `m`, `r`, `SP q`, `" q` and `" p`; `+ q`
XTGETTCAP for `TN`/`name`, `Co`/`colors` and `RGB`; `q` sixel, streamed to
the graphics handler with its parameters (discarded without one). Other DCS
strings are ignored.

**APC:** `G` kitty graphics, streamed to the graphics handler (discarded
without one). Other APC strings, SOS and PM are ignored.

## Not supported

* Left and right margins: DECLRMM (`?69`), DECSLRM (`CSI s` with
  parameters is always SCOSC).
* DECCOLM (`?3`) 80/132 columns, DECSCLM, DECARM, reverse wrap (`?45`).
* Mode 2027 (grapheme clustering); widths are per code point.
* XTSAVE and XTRESTORE (`CSI ? s`, `CSI ? r`), XTMODKEYS (`CSI > m`),
  color-scheme reports (`?2031`, `CSI ? 996 n`).
* DECSCA protected areas; DECSED and DECSEL behave as ED and EL.
* Rectangular area operations (DECCRA, DECFRA, DECERA, DECRQCRA), DECIC,
  DECDC, SL, SR.
* Named X11 colours (`red`, `SlateGray`) in OSC colour specs.
* OSC 3, 5, 6, 13–19, 22 (pointer shape), 50 (font), 105, 106; OSC 1337
  commands other than images and `CurrentDir=`; kitty OSC 21, 66 and 99.
* C1 ST (U+009C) inside OSC, DCS and APC strings: strings end only at BEL
  (OSC), ESC (`ESC \`) or CAN/SUB. Raw 8-bit C1 bytes are not controls at
  all (they are invalid UTF-8).
* VT52 mode (DECANM, `?2`), ESC `% G`/`% @` (the terminal is always UTF-8),
  96-character sets (`ESC - . /`), locking shifts into GR.
* DECDHL and DECDWL (`ESC # 3/4/6`), DECSWL (`ESC # 5`).
* XTWINOPS window manipulation (1–13, 19–21), and separate icon and title
  stacks (`CSI 22;1 t` pushes the title like `CSI 22 t`).

## Unicode

Character widths come from tables generated for **Unicode 16.0.0**
(`src/unicode/tables.rs`, `UNICODE_VERSION`). Each code point takes 0, 1 or
2 cells on its own, as in wcwidth. The rules (controls 0;
Default_Ignorable, Grapheme_Extend, Hangul V/T and Prepend marks 0;
East_Asian_Width W/F 2; a few listed overrides) are in the header of
`tools/gen_unicode.py` and in `src/unicode/mod.rs`. They are tuned to match
the `unicode-width` crate used by alacritty; the known differences are
listed in `src/unicode/mod.rs`.

To regenerate (Python 3 standard library only):

```sh
python3 tools/gen_unicode.py --download /path/to/ucd   # fetches the UCD files
python3 tools/gen_unicode.py /path/to/ucd              # from files already there
```

The output defaults to `src/unicode/tables.rs` (`-o` to change it). To move
to a new Unicode version, change `UNICODE_VERSION` in the script (it sets
the download URL and the version written into the tables), regenerate, and
review the override lists in the script header. The UCD files are never
part of the crate.

## Tests and benchmark

```sh
cargo test                  # unit tests and differential tests
cargo test --release        # the same, with 1,500 fuzz cases per test instead of 100
```

`tests/differential.rs` feeds the same bytes to `nyx-vt` and the unmodified
crates.io `alacritty_terminal` 0.26.0 (the only dev-dependency). It compares
cells, wide-character layout, wrap flags, zero-width characters, hyperlinks,
underline colours, cursor, modes, titles, bells, clipboard stores and reply
bytes over the screen and scrollback. The nyx side runs with all `Quirks`
on. The corpus is checked whole, byte by byte and split at every position.
Random sequences are checked with and without resizes. None of this needs
external data.

The `bench_*` tests replay the benchmark files `ascii.txt`, `color.txt`,
`unicode.txt`, `seq.txt` and `cursor.txt` (NyX's `benches/gen_data.py`
writes them). They are skipped unless `NYX_BENCH_DATA` names the directory
holding them; debug builds use the first 256 KiB of each file.

```sh
NYX_BENCH_DATA=/path/to/data cargo test --release bench_
```

The throughput benchmark parses the same files with both engines in one
process, alternating runs:

```sh
cargo bench --bench throughput -- --dir /path/to/data
cargo bench --bench throughput -- --dir /path/to/data --engine nyx --size 211x53 --runs 15 unicode
```

Options: `--dir DIR` (or `NYX_BENCH_DATA`), `--runs N` (default 7),
`--chunk BYTES` (bytes per `advance`, default 65536), `--size COLSxLINES`
(repeatable; default 94x29 and 211x53), `--engine nyx|alacritty|both`, and
file names (a path, or a name looked up as `<name>.txt` in the directory).
Scrollback is 10,000 lines. It prints the minimum and median MB/s per engine
and their ratio.

## Quirks

`Config::quirks` holds behaviour switches, all off by default. Each one
replaces the xterm or DEC behaviour with alacritty's, so that
`tests/differential.rs` can compare the two engines exactly. An application
should leave them off.

| Flag | Default (xterm / DEC) | With the flag (alacritty) |
|---|---|---|
| `index_keeps_pending_wrap` | LF, VT, FF, IND and RI clear a pending wrap | they keep it |
| `last_column_write_clears_wrap` | a line keeps its soft-wrap state until erased | writing the last column (print, ICH, DCH) unmarks the wrap |
| `drop_stray_c1_bytes` | ill-formed bytes 0x80–0x9F become U+FFFD | they are dropped |
| `delete_lines_at_top_saves_history` | lines removed by DL are gone | DL at the top of the main screen pushes them into scrollback |
| `clear_screen_always_saves_a_row` | ED 2 moves the screen's text into scrollback | always pushes at least one row, and judges empty rows as alacritty does |
| `cursor_motion_ignores_margins` | CUU, CUD, CNL, CPL and VPR stop at the scroll margin | outside origin mode they go to the screen edge |
| `resize_lines_first` | reflow first; the top line stays and rewrapped text flows into the blank rows below the cursor (rows come back from scrollback when it needs fewer); only blank rows below the cursor are dropped; the saved cursor follows its line | height changes before reflow; rows below the cursor are dropped even with text; the saved cursor is only clamped; a pending wrap survives |
| `ignore_c1_controls` | C1 code points U+0080–U+009F act as their ESC equivalents | they are ignored |
| `restore_keeps_origin_mode` | DECRC and SCORC restore DECOM | DECOM is left alone |
| `cbt_needs_tab_stop` | CBT with no tab stop to the left moves to column 0 | the cursor stays |
| `origin_reset_keeps_cursor` | resetting DECOM homes the cursor | the cursor stays |
| `locking_shift_is_global` | the SI/SO locking shift is saved and restored with the cursor | one setting for the terminal, kept by DECRC and screen switches |
| `edits_keep_wide_halves` | ICH, DCH, ECH, EL and ED erase a whole wide character they cut | exactly the requested cells change, leaving half a wide character |
| `edits_keep_cursor` | ICH, DCH, IL and DL clear a pending wrap; IL and DL move the cursor to the left margin | the cursor and a pending wrap stay |
| `tab_wraps_at_margin` | HT with a pending wrap does nothing; the next character wraps | HT starts the next line and soft-wraps the row |
| `mouse_reset_keeps_other_modes` | resetting any mouse tracking mode (9, 1000, 1002, 1003) turns tracking off | only the named mode is turned off |

### Differences the differential tests work around

Beyond the quirks, a few alacritty 0.26 / vte 0.15 behaviours are kept out
of the comparison. Each is narrow and commented where it is applied in
`tests/differential.rs` and `tests/common/mod.rs`:

- vte drops the character after a UTF-8 sequence split across two
  `advance` calls, so the alacritty side is only split after ASCII bytes;
  vte also drops non-ASCII bytes inside escape sequences, so generated
  garbage is ASCII there.
- alacritty loops on reflow to one column and panics on some one-column
  inputs: fuzzed resizes keep at least 2 columns, and the tiny-grid corpus
  test skips cases alacritty panics on.
- Not generated: LNM, IRM and ICH next to wide characters, SGR 21, the
  `CSI = u` form, LS2/LS3/SS2/SS3, cursor motion under DECOM other than
  CUF/CUB/HPR (alacritty applies the origin offset twice), ED 1 on line 2,
  DCH past the right margin, DSR 6 under DECOM, OSC strings cancelled by
  CAN/SUB, the alternate screen in runs with resizes (alacritty moves the
  inactive screen's cursor by its own rules). Each of these is covered by
  `tests/terminal.rs` with the xterm behaviour instead.
- DA1/DA2 replies are normalised (nyx-vt reports VT220 with features;
  alacritty `?6c`), and RIS's silent title reset is not compared.
- Before a column change the cursor is parked below the text, because
  alacritty keeps the cursor row's text unwrapped during reflow.
- Leading spacers (the blank left when a wide character wraps) compare by
  presence only, and in resize runs a default blank on the nyx side matches
  an alacritty blank with a stale background (alacritty's reflow leaves its
  "occupied" mark short, so later clears skip those cells).
- `REFLOW_DIVERGENCES` lists 18 of the 1,500 resize seeds where the
  reflows differ in which rows the scrollback limit drops or in how a blank
  wrapped continuation is joined; they still run and must not panic.
