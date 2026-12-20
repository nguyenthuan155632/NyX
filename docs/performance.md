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

---

[Back to the README](../README.md)
