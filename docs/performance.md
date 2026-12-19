# Performance

Measured on an Apple M4 Pro, macOS 26, against Ghostty 1.3.1, both in a
94×29 window. The machine was in normal use during the runs, so read the
numbers as a comparison, not as absolutes.

**Startup** (process launch until the first command of a minimal shell runs,
six launches each)

| | Nyx | Ghostty |
|---|---|---|
| Median | 19 ms | 204 ms |
| Range | 18–21 ms | 201–214 ms |

Nyx puts its first frame on screen 110–125 ms after launch.

**Throughput** (`cat` of a file, then a cursor-position round trip so every
byte has been processed; median of six runs, lower is better)

| Input | Nyx | Ghostty | |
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
the runs above, with a full 10,000-line scrollback, Nyx held 124–132 MB and
Ghostty 146 MB. Idle, Nyx uses no CPU at all.

You can reproduce the engine numbers:

```sh
python3 benches/gen_data.py benches/data     # creates about 135 MB of input
cargo bench --bench engine -- parse          # parser and grid only
cargo bench --bench engine -- full           # through a real pty
```

---

[Back to the README](../README.md)
