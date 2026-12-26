# Performance

Measured on an Apple M4 Pro, macOS 26, against Ghostty 1.3.1, both in a
94×29 window. The machine was in normal use during the runs, so read the
numbers as a comparison, not as absolutes.

**Startup** (process launch until the first command of a minimal shell runs,
six launches each)

| | NyX | Ghostty |
|---|---|---|
| Median | 19 ms | 204 ms |
| Range | 18–21 ms | 201–214 ms |

NyX puts its first frame on screen 110–125 ms after launch.

**Throughput** (`cat` of a file, then a cursor-position round trip so every
byte has been processed; median of six runs, lower is better)

| Input | NyX | Ghostty | |
|---|---|---|---|
| 50 MB of plain ASCII lines | 0.21 s | 0.47 s | 2.2× |
| 30 MB of truecolor text | 0.15 s | 0.44 s | 2.9× |
| 20 MB of mixed Unicode | 0.09 s | 0.17 s | 2.0× |
| `seq 1 2000000` | 0.10 s | 0.18 s | 1.8× |
| 20 MB of cursor addressing | 0.12 s | 0.24 s | 2.0× |

The macOS pseudo-terminal hands a terminal about 1 KB per read, which caps
what any terminal can do end to end. The engine on its own parses the same
files at 350–770 MB/s, so most of what is left is the kernel.

**Memory and idle.** A new window uses about 100 MB (Ghostty: 122 MB). After
the runs above, with a full 10,000-line scrollback, NyX held 124–132 MB and
Ghostty 146 MB. Idle, NyX uses no CPU at all.

You can reproduce the engine numbers:

```sh
python3 benches/gen_data.py benches/data     # creates about 135 MB of input
cargo bench --bench engine -- parse          # parser and grid only
cargo bench --bench engine -- full           # through a real pty
```

The [file finder](finder.md)'s match times on 500,000 made-up paths, the
most it lists, for a few queries (ASCII and not), on all threads and on one:

```sh
cargo test --release --bin nyx finder_speed -- --ignored --nocapture
```

What [Pilot](pilot.md) adds to a move of the pointer, closed and open over a
terminal with a full scrollback, over a diff of 3,000 lines and over a page
(without what the page does itself), and to a frame while an agent's marks
rest. While nothing happens it does nothing: no timer runs and no frame is drawn.

```sh
cargo test --release --bin nyx pilot_pointer_speed -- --ignored --nocapture
```

How `nyx web read --find` copes with the two kinds of page that once took it
seconds: a line of marks that are never closed (up to 20,000), and one letter
with a pile of accents (up to 60,000 pairs).

```sh
cargo test --release --bin nyx page_find_growth -- --ignored --nocapture
```

It prints the median of 21 searches for each of three sizes, each twice the
one before, and how much longer each takes than the last. It fails when four
times the page takes eight times as long or more, by the fastest search of
each. A search that reads the page once takes about 4 times as long (20,000
marks take 50 to 60 ms, 60,000 pairs 7 ms); one that goes back over the page
for each mark or accent takes 16 times. The normal run counts the steps of the
search instead of the time.

A test that feeds 300 MiB of OSC 52 to the parser, to check that a
clipboard string past its 256 MiB limit is dropped without being kept, is
left out of the normal run for its memory; run it with:

```sh
cargo test --release -p nyx-vt --lib -- --ignored clipboard
```

**The editor.** `crates/nyx-edit/tests/perf.rs` times pathological cases
against budgets a person would notice as a hang: typing at the end of a
5 MB line (wrapped and not), moving along it, ⌘↓ in a 4.5 MB JavaScript
file before it is coloured, frames and typing there while the background
colours it, lines that make a grammar slow, find in a 100 MB file and a
50 MB paste. The budgets only hold in release builds, so the file is empty
in a debug build:

```sh
cargo test --release -p nyx-edit --test perf -- --test-threads=1 --nocapture
cargo test --release -p nyx-edit --test perf -- --ignored   # also ⌘S of 200 MB
```

`crates/nyx-edit/benches/edit` measures the editor itself: open, typing,
scrolling, colouring, find, undo, save and wrap in process, and startup,
keys, memory and CSV scrolling end to end on a pty. Its first lines list
the modes:

```sh
cargo bench -p nyx-edit --bench edit -- inproc
```

The random tests run a few hundred cases by default; set `NYX_EDIT_SEEDS`
for a longer run, for example
`NYX_EDIT_SEEDS=30000 cargo test --release -p nyx-edit --test fuzz` (no
event sequence panics) or `NYX_EDIT_SEEDS=60 cargo test --release -p
nyx-edit --test undo_model`.

## Editor

**Method.** All numbers come from `cargo bench -p nyx-edit --bench edit`
on an Apple M4 Pro (12 cores, macOS 26.6), with the generated inputs
(`small` is a 300-line Rust file, `rs10m`/`rs100m` Rust-like sources of
10 and 100 MB, `log50m` a 50 MB log, `csv5k` 5,000 rows × 12 columns,
`csvwide` 2,000 rows with 5–50 KB lines). "In process" is
`Editor::handle` plus drawing into a buffer; "on a pty" runs the editor as
its own process on a 120×40 pseudo-terminal and times from the bytes
written to the end of the frame read back. A wheel step is one report of
3 rows (as outside NyX; inside NyX a report is one row). Before is
423b324, after is the change that added this section; both were run on
the same quiet machine.

| | before | after |
|---|---|---|
| CSV wheel step, in process (csv5k, wrap off / on) | 110 / 76 µs | 76 / 67 µs |
| bytes and SGR sequences per CSV step (csv5k) | 14 KB, 836 | 1018 B, 58 |
| bytes per step, same file as .txt | 5426 B | 433 B |
| wheel step on 5–50 KB lines (csvwide, wrap off): median / max | 228 / 754 µs | 82 / 97 µs |
| one report → frame on a pty (csv5k / csvwide, wrap off) | 314 / 300 µs | 151 / 161 µs |
| 300 reports in one write → settled (csv5k / csvwide) | 1.43 ms, 4 frames / 4.41 ms | 0.89 ms, 1 frame / 0.84 ms |
| `Doc::open`, 100 MB / 50 MB log / 10 MB | 76.7 / 34.7 / 7.9 ms | 19.0 / 9.8 / 2.8 ms |
| first line shown on a pty, 100 MB / 50 MB log / 10 MB | 105 / 57 / 20 ms | 47 / 24 / 11 ms |
| RSS with 100 MB / 50 MB open | 216.7 / 109.8 MB (2.2×) | 116.8 / 59.8 MB (1.2×) |
| RSS once a 1 MB Rust file is coloured | 64.9 MB | 23.5 MB |
| highlighter cache per line | about 1.6 KB | 58 B |
| Enter on a pty after a long line was typed (small, p99) | 51.5 ms | 0.13 ms |
| 200 characters in one write on a pty (small, p99) | 40.9 ms | 3.0 ms |
| ⌘S of 100 MB / 10 MB | 124 / 30 ms | 115 / 18 ms |

What changed:

- A view that moved by a few rows is scrolled by the terminal (a scroll
  region between the title and status bars, then SU or SD) and only the
  rows that came in are drawn. Colour changes send only what changed, and
  blanks send no colour. A test draws every frame of random scrolling,
  editing, finding and resizing both ways and checks the screens are equal
  cell for cell.
- Rows of long lines read only the part on screen.
- The editor reads all input already waiting before it draws, so the
  reports of one swipe make one frame, and it draws only when something it
  shows changed.
- In NyX a wheel report scrolls one row: a trackpad moves the text a row
  for each row the fingers travel and a mouse notch (3 reports) 3 rows.
  NyX sends all reports of one wheel event in one write.
- Opening counts line endings only when the file has a `\r`, takes CRs out
  in place, builds the rope from parts on several threads, and hashes with
  XXH3. The bytes read, and the bytes a save writes, are mapped rather
  than taken from malloc, which kept a freed file-sized block as a second
  copy.
- The highlighter keeps one copy of each distinct parse state and packs
  its spans into 6 bytes; it colours in the background on a thread of its
  own, and a frame leaves a long line it has not coloured to that thread
  rather than parse it while a key waits.

**Budgets** and where they stand:

| budget | result |
|---|---|
| keystroke in an ordinary file, p99 end to end < 1 ms | met for Enter, Backspace, typing at the middle and end (0.06–0.28 ms); typing at the start of `small` measured 1.03 ms p99 (0.97 before), all of it the Rust grammar re-parsing the line |
| scroll step < 0.5 ms and < 1.5 KB | in process 38–84 µs, 0.3–1 KB; on a pty the median is 85–172 µs, the p99 0.33–0.8 ms |
| open 100 MB < 60 ms | 19 ms (`Doc::open`), 47 ms to the first line on a pty |
| find < 10 ms per character (stretch) | met in small files; 10 MB: 2.4 ms for a rare query, 36 ms for a common one; 100 MB: 25–35 ms |

CSV frames stay about 2.3× the bytes of the same text as .txt: each
coloured field costs its colour and the change back. Only colouring CSV
differently (fewer colours per line) would close that gap; at about 1 KB a
step it is under the budget anyway.

**Against other editors** (startup on a pty: spawn → first line of the
file shown; RSS once settled; median of 3–5 runs, same machine)

| file | nyx edit | vim | nvim | hx |
|---|---|---|---|---|
| 300-line Rust file | 8 ms | 33 ms | 53 ms | 96 ms |
| 10 MB Rust-like source | 13 ms | 54 ms | 74 ms | 559 ms |
| 50 MB log | 24 ms | 97 ms | 117 ms | 542 ms |
| RSS with the 50 MB log | 60 MB | 64 MB | 77 MB | 459 MB |

vim runs with `-u NONE` and syntax on, nvim with `--clean`, hx with an
empty config. Measure again with
`cargo bench -p nyx-edit --bench edit -- compare`.

## Saving

How long the window's thread is held up when NyX saves by itself, on made-up
data in a temporary folder:

```sh
cargo test --release --bin nyx save_speed -- --ignored --nocapture
```

**What is saved when.** `about_to_wait` runs at every turn of the event loop
and saves only what is due. The web history is written whole 4 s after its
first change (a page visited, or its title), so at most once in 4 s while
pages come, and never when nothing changes. A thread writes it, from a copy;
only clearing it and quitting wait for that. Bookmarks, downloads and site
settings are written in the same call when they changed. The session is due
1 s after the first change to a window, tab, pane or page. Then every window,
shell and web view is asked where it is, and what differs is written. Both can
come in one turn.

**Budget.** 8.3 ms, a frame at 120 Hz, which the built-in display of a MacBook
Pro shows. All the thread does for a frame has to fit in it, drawing too: a
save that takes longer costs a frame of whatever moves, and holds up a key by
as much.

**Method.** Apple M4 Pro (Mac16,8, 12 cores, 24 GB), macOS 26.6.2, release
profile. 200 samples in a row, and 100 with a rest of 25 ms before each, as a
save mostly comes when the thread has slept: the processor has slowed down
then. The thread has the priority of the window's. Each sample that writes is
checked to have put a new file with the new content there. Milliseconds; each
number is the middle one of three runs, which for the full history differ by
up to 10 % at p50. "Before" is c8a1b9b, where the window's thread wrote the
history itself.

| | in a row: p50 | p95 | after a rest: p50 | p95 |
|---|---|---|---|---|
| **history of 200 pages, 41 KB**, as JSON | 0.04 | 0.05 | 0.12 | 0.15 |
| copied, as for another thread | 0.01 | 0.03 | 0.04 | 0.05 |
| the file replaced | 1.1 | 1.4 | 1.9 | 2.5 |
| changed and saved, before | 1.2 | 1.6 | 2.0 | 2.6 |
| **the same now: a copy, and a thread started** | 0.06 | 0.08 | 0.10 | 0.14 |
| the same until it is on disk | 1.4 | 1.7 | 2.2 | 2.9 |
| **history of 20,000 pages (the most), 4.2 MB**, as JSON | 2.1 | 2.3 | 5.9 | 9.2 |
| copied, as for another thread | 0.4 | 0.6 | 2.4 | 2.6 |
| the file replaced | 2.3 | 6.1 | 6.3 | 8.7 |
| changed and saved, before | 4.4 | 7.0 | 10.4 | 14.0 |
| **the same now: a copy, and a thread started** | 0.6 | 0.6 | 2.5 | 2.8 |
| the same until it is on disk | 5.3 | 7.8 | 12.5 | 15.5 |
| **session of 20 tabs, 6 KB**: its text, and the file replaced | 0.6 | 1.0 | 1.8 | 2.6 |
| **state of one page, 64 KB**: the file replaced | 0.6 | 1.2 | 2.0 | 2.7 |

Written by the window's thread, a full history took more than the frame after
a rest, and half of it without one. Nearly all of that was the JSON and the
file, which need no window; the copy for a thread that writes them takes a
quarter of it or less. The rest of what is measured is well within the budget.

**What this does not show.** On the window's thread as well, and not measured:
asking each window for its frame, the kernel for the folder of each shell, and
WebKit for the state of each page (`state_bytes`), of which up to 8 MB are
kept. The files are not flushed to the disk (NyX does not ask for that either),
so these are the times of the system's cache on a quiet machine: a busy or full
disk takes longer. With 16 programs that never rest on the 12 cores, replacing
the small file took 80 to 130 ms at p50 and 210 to 300 ms at p95, and the
session and the states are still written by the window's thread. Longer
addresses and titles than these (about 210 bytes a page) take more of
everything.

---

[Back to the README](../README.md)
