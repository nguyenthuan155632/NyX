//! Differential tests for the vendored terminal engine.
//!
//! The vendored `alacritty_terminal` and `vte` carry fast paths (printable ASCII
//! runs, Term shortcuts). Whatever the input and however it is split into
//! reads, the vendored engine must end in exactly the state that the unmodified
//! crates.io release reaches when fed the same bytes in one go.
//!
//! Inline images (kitty graphics APC, iTerm2 `OSC 1337 ; File=`) are a
//! deliberate difference: upstream ignores them, while the vendored engine
//! stores images, replies and moves the cursor past them. Inputs that create,
//! place or delete images are therefore tested in `tests/images.rs`. Here only
//! image sequences that change nothing (malformed, quiet queries, deletes
//! with nothing to delete, `inline=0` files) are fed, and those must leave the
//! engine exactly where upstream ends, damage included.
//!
//! Environment knobs:
//! - `DIFF_FUZZ_CASES`: number of fuzz cases (default 10000).
//! - `DIFF_FUZZ_SEED`: base seed of the fuzzer.
//! - `DIFF_FUZZ_CASE_SEED`: run only the fuzz case with this seed (printed on failure).
//! - `DIFF_BENCH_DIR`: directory holding the benchmark inputs.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

const DEFAULT_BENCH_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/benches/data");
const DEFAULT_FUZZ_CASES: usize = 10_000;
const DEFAULT_FUZZ_SEED: u64 = 0x5EED_D1FF_0000_0001;

/// Failures beyond this many per test are listed without shrinking.
const DETAILED_FAILURES: usize = 3;
const SHRINK_BUDGET: Duration = Duration::from_secs(20);

// ---------------------------------------------------------------------------
// Random numbers (SplitMix64).

#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }

    /// Uniform in `lo..=hi`.
    fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + self.below(hi - lo + 1)
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T: ?Sized>(&mut self, items: &[&'a T]) -> &'a T {
        items[self.below(items.len())]
    }
}

fn mix(a: u64, b: u64) -> u64 {
    Rng::new(a ^ b.wrapping_mul(0xD1B5_4A32_D192_ED03)).next_u64()
}

// ---------------------------------------------------------------------------
// Inputs and the ways of splitting them into reads.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GridSpec {
    cols: usize,
    lines: usize,
    history: usize,
}

#[derive(Clone, Copy)]
struct Plan<'a> {
    data: &'a [u8],
    /// `(offset, columns, lines)`: resize the terminal once `offset` bytes were fed.
    /// Offsets are ascending and at most `data.len()`.
    resizes: &'a [(usize, usize, usize)],
    grid: GridSpec,
}

#[derive(Clone, Debug)]
enum Chunking {
    Whole,
    Bytewise,
    /// Feed `[..k]`, then `[k..]`.
    Split(usize),
    /// Seeded random read sizes in `1..=max`; `biased` favours small reads and
    /// throws in runs of single bytes.
    Random { seed: u64, max: usize, biased: bool },
}

struct ChunkGen {
    chunking: Chunking,
    rng: Rng,
    first: bool,
    ones_left: usize,
}

impl ChunkGen {
    fn new(chunking: &Chunking) -> Self {
        let seed = match chunking {
            Chunking::Random { seed, .. } => *seed,
            _ => 0,
        };
        ChunkGen { chunking: chunking.clone(), rng: Rng::new(seed), first: true, ones_left: 0 }
    }

    fn next_len(&mut self) -> usize {
        match self.chunking {
            Chunking::Whole => usize::MAX,
            Chunking::Bytewise => 1,
            Chunking::Split(k) => {
                if std::mem::take(&mut self.first) {
                    k
                } else {
                    usize::MAX
                }
            },
            Chunking::Random { max, biased: false, .. } => self.rng.range(1, max),
            Chunking::Random { max, biased: true, .. } => {
                if self.ones_left > 0 {
                    self.ones_left -= 1;
                    return 1;
                }
                let r = self.rng.below(100);
                match r {
                    0..=4 => {
                        self.ones_left = self.rng.range(1, 64);
                        1
                    },
                    5..=19 => 1,
                    20..=49 => self.rng.range(1, max.min(8)),
                    50..=74 => self.rng.range(1, max.min(64)),
                    75..=91 => self.rng.range(1, max.min(512)),
                    _ => self.rng.range(1, max),
                }
            },
        }
    }
}

fn describe_chunking(chunking: &Chunking, len: usize) -> String {
    match chunking {
        Chunking::Whole => "whole buffer in one read".to_owned(),
        Chunking::Bytewise => "one byte per read".to_owned(),
        Chunking::Split(k) => format!("two reads: [..{k}] then [{k}..]"),
        Chunking::Random { seed, max, biased } => {
            let mut chunk_gen = ChunkGen::new(chunking);
            let mut sizes = Vec::new();
            let mut total = 0usize;
            while total < len {
                let size = chunk_gen.next_len().min(len - total);
                total += size;
                sizes.push(size);
            }
            let shown: Vec<String> = sizes.iter().take(48).map(usize::to_string).collect();
            format!(
                "random reads (seed {seed:#x}, max {max}, biased {biased}): {} reads, sizes [{}{}]",
                sizes.len(),
                shown.join(", "),
                if sizes.len() > 48 { ", ..." } else { "" }
            )
        },
    }
}

enum Step<'a> {
    Feed(&'a [u8]),
    Resize(usize, usize),
}

/// Walk the plan with the given read sizes. A read never crosses a resize
/// offset, so both engines see the resize after exactly the same bytes.
fn drive(plan: &Plan, chunking: &Chunking, mut step: impl FnMut(Step)) {
    let data = plan.data;
    let mut chunk_gen = ChunkGen::new(chunking);
    let mut resizes = plan.resizes.iter().peekable();
    let mut pos = 0;
    loop {
        while let Some(&(_, cols, lines)) = resizes.next_if(|r| r.0 <= pos) {
            step(Step::Resize(cols, lines));
        }
        if pos >= data.len() {
            break;
        }
        let mut end = pos.saturating_add(chunk_gen.next_len()).min(data.len());
        if let Some(&&(offset, ..)) = resizes.peek() {
            end = end.min(offset);
        }
        step(Step::Feed(&data[pos..end]));
        pos = end;
    }
}

// ---------------------------------------------------------------------------
// Snapshots: a plain, comparable copy of everything observable.

const COLOR_NAMED: u32 = 1 << 24;
const COLOR_RGB: u32 = 2 << 24;
const COLOR_INDEXED: u32 = 3 << 24;

#[derive(Clone, Debug, PartialEq, Eq)]
struct CellSnap {
    c: char,
    fg: u32,
    bg: u32,
    flags: u16,
    extra: Option<Box<ExtraSnap>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExtraSnap {
    zerowidth: Vec<char>,
    underline: Option<u32>,
    /// `(uri, id)` with generated ids normalised.
    hyperlink: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct GridSnap {
    name: &'static str,
    topmost: i32,
    lines: Vec<Vec<CellSnap>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Snapshot {
    panic: Option<String>,
    meta: Vec<(&'static str, String)>,
    grids: Vec<GridSnap>,
    events: Vec<String>,
}

/// Hyperlinks opened without an id get `"<n>_alacritty"` from a process-wide
/// counter of each crate. Rename them by order of first appearance so two
/// snapshots compare equal when their links are structurally the same.
#[derive(Default)]
struct LinkIds(HashMap<String, usize>);

impl LinkIds {
    fn normalise(&mut self, id: &str) -> String {
        if !id.ends_with("_alacritty") {
            return id.to_owned();
        }
        let next = self.0.len();
        let n = *self.0.entry(id.to_owned()).or_insert(next);
        format!("<generated #{n}>")
    }
}

thread_local! {
    static QUIET_PANICS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f`, turning a panic into its message without printing it. Both engines
/// may legitimately panic on the same input; that is compared like any state.
fn quiet_catch<R>(f: impl FnOnce() -> R) -> Result<R, String> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let default = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !QUIET_PANICS.with(|quiet| quiet.get()) {
                default(info);
            }
        }));
    });
    QUIET_PANICS.with(|quiet| quiet.set(true));
    let result = panic::catch_unwind(AssertUnwindSafe(f));
    QUIET_PANICS.with(|quiet| quiet.set(false));
    result.map_err(|payload| {
        payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string panic payload>".to_owned())
    })
}

/// One engine wrapper per crate; the crates have distinct types, so the
/// state extraction is written once and instantiated twice.
macro_rules! engine {
    ($name:ident, $krate:ident) => {
        mod $name {
            use std::cell::RefCell;
            use std::rc::Rc;

            use $krate::event::{Event, EventListener, WindowSize};
            use $krate::grid::{Dimensions, Grid};
            use $krate::index::{Column, Line};
            use $krate::term::cell::Cell;
            use $krate::term::color::COUNT;
            use $krate::term::test::TermSize;
            use $krate::term::{Config, Osc52, Term, TermDamage, TermMode};
            use $krate::vte::ansi::{Color, Handler, Processor, Rgb};

            use super::{
                describe_cell, drive, quiet_catch, CellSnap, Chunking, ExtraSnap, GridSnap, GridSpec, LinkIds,
                Plan, Snapshot, Step, COLOR_INDEXED, COLOR_NAMED, COLOR_RGB,
            };

            #[derive(Clone, Default)]
            struct Listener(Rc<RefCell<Vec<String>>>);

            impl EventListener for Listener {
                fn send_event(&self, event: Event) {
                    // Events carrying reply formatters are recorded with the
                    // reply they produce for a fixed argument.
                    let text = match &event {
                        Event::ColorRequest(index, reply) => {
                            format!("ColorRequest({index}) => {:?}", reply(Rgb { r: 1, g: 2, b: 3 }))
                        },
                        Event::TextAreaSizeRequest(reply) => {
                            let size = WindowSize {
                                num_lines: 7,
                                num_cols: 9,
                                cell_width: 11,
                                cell_height: 13,
                            };
                            format!("TextAreaSizeRequest => {:?}", reply(size))
                        },
                        Event::ClipboardLoad(kind, reply) => {
                            format!("ClipboardLoad({kind:?}) => {:?}", reply("clip"))
                        },
                        other => format!("{other:?}"),
                    };
                    self.0.borrow_mut().push(text);
                }
            }

            fn color(color: Color) -> u32 {
                match color {
                    Color::Named(named) => COLOR_NAMED | named as u32,
                    Color::Spec(Rgb { r, g, b }) => {
                        COLOR_RGB | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
                    },
                    Color::Indexed(index) => COLOR_INDEXED | u32::from(index),
                }
            }

            fn cell(cell: &Cell, ids: &mut LinkIds) -> CellSnap {
                let zerowidth = cell.zerowidth().filter(|chars| !chars.is_empty());
                let underline = cell.underline_color();
                let hyperlink = cell.hyperlink();
                let extra = (zerowidth.is_some() || underline.is_some() || hyperlink.is_some())
                    .then(|| {
                        Box::new(ExtraSnap {
                            zerowidth: zerowidth.map(<[char]>::to_vec).unwrap_or_default(),
                            underline: underline.map(color),
                            hyperlink: hyperlink
                                .map(|link| (link.uri().to_owned(), ids.normalise(link.id()))),
                        })
                    });
                CellSnap {
                    c: cell.c,
                    fg: color(cell.fg),
                    bg: color(cell.bg),
                    flags: cell.flags.bits(),
                    extra,
                }
            }

            fn grid(name: &'static str, grid: &Grid<Cell>, ids: &mut LinkIds) -> GridSnap {
                let top = grid.topmost_line().0;
                let bottom = grid.bottommost_line().0;
                let columns = grid.columns();
                let lines = (top..=bottom)
                    .map(|line| {
                        let row = &grid[Line(line)];
                        (0..columns).map(|col| cell(&row[Column(col)], ids)).collect()
                    })
                    .collect();
                GridSnap { name, topmost: top, lines }
            }

            fn cursors(grid: &Grid<Cell>, ids: &mut LinkIds) -> [String; 2] {
                [&grid.cursor, &grid.saved_cursor].map(|cursor| {
                    format!(
                        "point={:?} input_needs_wrap={} charsets={:?} template=[{}]",
                        cursor.point,
                        cursor.input_needs_wrap,
                        cursor.charsets,
                        describe_cell(&cell(&cursor.template, ids))
                    )
                })
            }

            struct Engine {
                term: Term<Listener>,
                parser: Processor,
                events: Listener,
            }

            impl Engine {
                fn new(spec: GridSpec, events: Listener) -> Self {
                    let config = Config {
                        scrolling_history: spec.history,
                        kitty_keyboard: true,
                        osc52: Osc52::CopyPaste,
                        ..Config::default()
                    };
                    let size = TermSize::new(spec.cols, spec.lines);
                    let mut term = Term::new(config, &size, events.clone());
                    // A fresh terminal is fully damaged; start clean so the
                    // final damage reflects the input.
                    term.reset_damage();
                    Engine { term, parser: Processor::new(), events }
                }

                fn step(&mut self, step: Step) {
                    match step {
                        Step::Feed(bytes) => self.parser.advance(&mut self.term, bytes),
                        Step::Resize(cols, lines) => self.term.resize(TermSize::new(cols, lines)),
                    }
                }

                /// Consumes the engine: probing private state modifies it.
                fn snapshot(mut self) -> Snapshot {
                    let mut ids = LinkIds::default();
                    let mut grids = vec![grid("active", self.term.grid(), &mut ids)];
                    let mut meta = Vec::new();

                    let g = self.term.grid();
                    meta.push((
                        "size",
                        format!(
                            "{} columns x {} screen lines, {} total",
                            g.columns(),
                            g.screen_lines(),
                            g.total_lines()
                        ),
                    ));
                    meta.push((
                        "history",
                        format!(
                            "history_size={} display_offset={} topmost={} bottommost={}",
                            g.history_size(),
                            g.display_offset(),
                            g.topmost_line().0,
                            g.bottommost_line().0
                        ),
                    ));
                    let [cursor, saved] = cursors(g, &mut ids);
                    meta.push(("cursor", cursor));
                    meta.push(("saved cursor", saved));
                    let mode = *self.term.mode();
                    meta.push(("mode", format!("{:#x} {:?}", mode.bits(), mode)));
                    meta.push(("cursor style", format!("{:?}", self.term.cursor_style())));
                    let colors = self.term.colors();
                    let colors: Vec<String> = (0..COUNT)
                        .filter_map(|i| colors[i].map(|rgb| format!("{i}={rgb:?}")))
                        .collect();
                    meta.push(("colors", colors.join(" ")));
                    meta.push((
                        "sync",
                        format!(
                            "buffered={} pending={}",
                            self.parser.sync_bytes_count(),
                            self.parser.sync_timeout().sync_timeout().is_some()
                        ),
                    ));
                    let damage = match self.term.damage() {
                        TermDamage::Full => "full".to_owned(),
                        TermDamage::Partial(lines) => lines
                            .map(|d| format!("{}:{}..={}", d.line, d.left, d.right))
                            .collect::<Vec<_>>()
                            .join(" "),
                    };
                    meta.push(("damage", damage));

                    // The active charset (G0..G3) is private; reveal it by printing
                    // 'q', which the DEC line drawing set maps to a horizontal line.
                    self.term.carriage_return();
                    let line = self.term.grid().cursor.point.line;
                    self.term.input('q');
                    let probe = self.term.grid()[line][Column(0)].c;
                    meta.push(("active charset probe ('q' prints as)", format!("{probe:?}")));

                    // While the alternate screen is active, the primary screen and
                    // its scrollback are only reachable by swapping.
                    if mode.contains(TermMode::ALT_SCREEN) {
                        self.term.swap_alt();
                        grids.push(grid("primary (inactive)", self.term.grid(), &mut ids));
                        let [cursor, saved] = cursors(self.term.grid(), &mut ids);
                        meta.push(("primary cursor", cursor));
                        meta.push(("primary saved cursor", saved));
                    }

                    let events = self.events.0.borrow().clone();
                    Snapshot { panic: None, meta, grids, events }
                }
            }

            pub fn run(plan: &Plan, chunking: &Chunking) -> Snapshot {
                let events = Listener::default();
                let result = quiet_catch(|| {
                    let mut engine = Engine::new(plan.grid, events.clone());
                    drive(plan, chunking, |step| engine.step(step));
                    engine.snapshot()
                });
                result.unwrap_or_else(|message| Snapshot {
                    panic: Some(message),
                    events: events.0.borrow().clone(),
                    ..Snapshot::default()
                })
            }
        }
    };
}

engine!(upstream, alacritty_upstream);
engine!(vendored, alacritty_terminal);

// ---------------------------------------------------------------------------
// Reporting.

fn color_name(color: u32) -> String {
    let value = color & 0xFF_FFFF;
    match color & !0xFF_FFFF {
        COLOR_NAMED => format!("Named({value})"),
        COLOR_RGB => format!("#{value:06x}"),
        COLOR_INDEXED => format!("Indexed({value})"),
        _ => format!("?{color:#x}"),
    }
}

fn describe_cell(cell: &CellSnap) -> String {
    let flags = alacritty_upstream::term::cell::Flags::from_bits_retain(cell.flags);
    let mut out =
        format!("{:?} fg={} bg={} flags={:?}", cell.c, color_name(cell.fg), color_name(cell.bg), flags);
    if let Some(extra) = &cell.extra {
        if !extra.zerowidth.is_empty() {
            let _ = write!(out, " zerowidth={:?}", extra.zerowidth);
        }
        if let Some(underline) = extra.underline {
            let _ = write!(out, " underline={}", color_name(underline));
        }
        if let Some((uri, id)) = &extra.hyperlink {
            let _ = write!(out, " hyperlink=({uri:?}, id {id:?})");
        }
    }
    out
}

fn line_text(line: &[CellSnap]) -> String {
    let mut text = String::new();
    for cell in line {
        text.push(cell.c);
        if let Some(extra) = &cell.extra {
            text.extend(&extra.zerowidth);
        }
    }
    text
}

fn diff_grid(a: &GridSnap, b: &GridSnap, out: &mut String) {
    if a == b {
        return;
    }
    if a.topmost != b.topmost || a.lines.len() != b.lines.len() {
        let _ = writeln!(
            out,
            "grid '{}': upstream has {} lines (topmost {}), vendored has {} lines (topmost {})",
            a.name,
            a.lines.len(),
            a.topmost,
            b.lines.len(),
            b.topmost
        );
    }
    let differing = a.lines.iter().zip(&b.lines).filter(|(la, lb)| la != lb).count();
    let Some(row) = a.lines.iter().zip(&b.lines).position(|(la, lb)| la != lb) else {
        return;
    };
    let (la, lb) = (&a.lines[row], &b.lines[row]);
    let _ = writeln!(
        out,
        "grid '{}': first differing line is Line({}) (row {row} from the top of scrollback; {differing} line(s) differ)",
        a.name,
        a.topmost + row as i32,
    );
    let _ = writeln!(out, "  upstream line: {:?}", line_text(la));
    let _ = writeln!(out, "  vendored line: {:?}", line_text(lb));
    if let Some(col) = (0..la.len().max(lb.len())).find(|&col| la.get(col) != lb.get(col)) {
        let show = |cell: Option<&CellSnap>| cell.map_or("<missing>".to_owned(), describe_cell);
        let _ = writeln!(out, "  first differing cell: column {col}");
        let _ = writeln!(out, "    upstream: {}", show(la.get(col)));
        let _ = writeln!(out, "    vendored: {}", show(lb.get(col)));
    }
}

fn diff_report(upstream: &Snapshot, vendored: &Snapshot) -> String {
    let mut out = String::new();
    if upstream.panic != vendored.panic {
        let _ = writeln!(out, "panic: upstream {:?}, vendored {:?}", upstream.panic, vendored.panic);
    }
    for (key, value) in &upstream.meta {
        let other = vendored.meta.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        if other != Some(value) {
            let _ = writeln!(out, "{key}:\n  upstream: {value}\n  vendored: {}", other.map_or("<missing>", |v| v));
        }
    }
    for (key, value) in &vendored.meta {
        if !upstream.meta.iter().any(|(k, _)| k == key) {
            let _ = writeln!(out, "{key}:\n  upstream: <missing>\n  vendored: {value}");
        }
    }
    let names = |s: &Snapshot| s.grids.iter().map(|g| g.name).collect::<Vec<_>>();
    if names(upstream) != names(vendored) {
        let _ = writeln!(out, "grids: upstream {:?}, vendored {:?}", names(upstream), names(vendored));
    }
    for (a, b) in upstream.grids.iter().zip(&vendored.grids) {
        diff_grid(a, b, &mut out);
    }
    if upstream.events != vendored.events {
        let (ea, eb) = (&upstream.events, &vendored.events);
        let first = (0..ea.len().max(eb.len())).find(|&i| ea.get(i) != eb.get(i)).unwrap_or(0);
        let _ = writeln!(
            out,
            "events: upstream sent {}, vendored sent {}; first difference at index {first}",
            ea.len(),
            eb.len()
        );
        let window = first.saturating_sub(2)..first + 3;
        let _ = writeln!(out, "  upstream[{window:?}]: {:?}", ea.get(window.start..window.end.min(ea.len())));
        let _ = writeln!(out, "  vendored[{window:?}]: {:?}", eb.get(window.start..window.end.min(eb.len())));
    }
    if out.is_empty() {
        out.push_str("snapshots differ, but no individual difference was located\n");
    }
    out
}

fn hexdump(data: &[u8], limit: usize) -> String {
    let mut out = String::new();
    for (i, row) in data[..data.len().min(limit)].chunks(16).enumerate() {
        let _ = write!(out, "  {:08x} ", i * 16);
        for j in 0..16 {
            match row.get(j) {
                Some(byte) => {
                    let _ = write!(out, " {byte:02x}");
                },
                None => out.push_str("   "),
            }
        }
        out.push_str("  |");
        out.extend(row.iter().map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { '.' }));
        out.push_str("|\n");
    }
    if data.len() > limit {
        let _ = writeln!(out, "  ... {} more bytes", data.len() - limit);
    }
    out
}

fn escaped(data: &[u8], limit: usize) -> String {
    let mut out = String::from("b\"");
    for &byte in &data[..data.len().min(limit)] {
        out.extend(std::ascii::escape_default(byte).map(char::from));
    }
    out.push('"');
    if data.len() > limit {
        out.push_str(" ...");
    }
    out
}

// ---------------------------------------------------------------------------
// Comparison and shrinking.

enum Verdict {
    Same,
    /// Vendored differs from upstream fed in one go, but every part of its state
    /// matches either that or upstream fed with the same reads: upstream itself
    /// depends on read boundaries there, so this is not a regression.
    UpstreamChunkSensitive,
    Diverged { upstream: Box<Snapshot>, vendored: Box<Snapshot> },
}

fn compare(plan: &Plan, reference: &Snapshot, chunking: &Chunking) -> Verdict {
    let vendored = vendored::run(plan, chunking);
    if vendored == *reference {
        return Verdict::Same;
    }
    // The vendored parser fixes upstream's split UTF-8 handling, so the only
    // read-boundary dependency it still shares is the synchronized update
    // buffer. Without a synchronized update in the input it must match exactly.
    let has_sync = plan.data.windows(5).any(|w| w == b"?2026");
    if has_sync
        && !matches!(chunking, Chunking::Whole)
        && explained_by_either(&vendored, reference, &upstream::run(plan, chunking))
    {
        return Verdict::UpstreamChunkSensitive;
    }
    Verdict::Diverged { upstream: Box::new(reference.clone()), vendored: Box::new(vendored) }
}

/// Whether each component of `vendored` (panic, every meta entry, every grid,
/// the event list) equals the same component of `whole` or of `chunked`.
/// Upstream has several independent read-boundary dependencies (split UTF-8,
/// the synchronized update buffer); where the vendored engine fixes one of them
/// but shares another, its state is a mix of the two upstream outcomes.
fn explained_by_either(vendored: &Snapshot, whole: &Snapshot, chunked: &Snapshot) -> bool {
    let meta = |s: &Snapshot, key: &str| s.meta.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone());
    let keys_match = |s: &Snapshot| {
        s.meta.iter().map(|(k, _)| *k).eq(vendored.meta.iter().map(|(k, _)| *k))
            && s.grids.iter().map(|g| g.name).eq(vendored.grids.iter().map(|g| g.name))
    };
    if !keys_match(whole) && !keys_match(chunked) {
        return false;
    }
    (vendored.panic == whole.panic || vendored.panic == chunked.panic)
        && (vendored.events == whole.events || vendored.events == chunked.events)
        && vendored.meta.iter().all(|(key, value)| {
            meta(whole, key).as_ref() == Some(value) || meta(chunked, key).as_ref() == Some(value)
        })
        && vendored.grids.iter().enumerate().all(|(i, g)| whole.grids.get(i) == Some(g) || chunked.grids.get(i) == Some(g))
}

fn diverges(plan: &Plan, chunkings: &[Chunking]) -> bool {
    let reference = upstream::run(plan, &Chunking::Whole);
    chunkings.iter().any(|chunking| matches!(compare(plan, &reference, chunking), Verdict::Diverged { .. }))
}

/// Shrink `data` while `fails` holds, within `budget`. Large inputs are first
/// cut to the shortest failing prefix and then trimmed from the front (both by
/// bisection); what is left is reduced by dropping ever smaller ranges.
fn shrink(data: &[u8], budget: Duration, mut fails: impl FnMut(&[u8]) -> bool) -> Vec<u8> {
    let deadline = Instant::now() + budget;
    let mut current = data.to_vec();
    if current.len() > 4096 {
        let (mut lo, mut hi) = (0, current.len());
        while hi - lo > 1 && Instant::now() < deadline {
            let mid = lo + (hi - lo) / 2;
            if fails(&current[..mid]) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        current.truncate(hi);
        let (mut lo, mut hi) = (0, current.len());
        while hi - lo > 1 && Instant::now() < deadline {
            let mid = lo + (hi - lo) / 2;
            if fails(&current[mid..]) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        current.drain(..lo);
    }
    if current.len() > 64 * 1024 {
        return current;
    }
    let mut chunk = current.len().div_ceil(2).max(1);
    while Instant::now() < deadline && !current.is_empty() {
        let mut removed = false;
        let mut i = 0;
        while i < current.len() && Instant::now() < deadline {
            let end = (i + chunk).min(current.len());
            let candidate = [&current[..i], &current[end..]].concat();
            if fails(&candidate) {
                current = candidate;
                removed = true;
            } else {
                i = end;
            }
        }
        if !removed {
            if chunk == 1 {
                break;
            }
            chunk = chunk.div_ceil(2);
        }
    }
    current
}

fn failure_report(
    label: &str,
    plan: &Plan,
    chunking: &Chunking,
    upstream: &Snapshot,
    vendored: &Snapshot,
    seed: Option<u64>,
) -> String {
    let mut out = String::new();
    let g = plan.grid;
    let _ = writeln!(out, "=== DIVERGENCE: {label}");
    if let Some(seed) = seed {
        let _ = writeln!(out, "seed: {seed:#x}");
    }
    let _ = writeln!(out, "grid: {}x{} with {} lines of scrollback", g.cols, g.lines, g.history);
    if !plan.resizes.is_empty() {
        let _ = writeln!(out, "resizes (offset, columns, lines): {:?}", plan.resizes);
    }
    let _ = writeln!(out, "input: {} bytes", plan.data.len());
    let _ = writeln!(out, "chunking: {}", describe_chunking(chunking, plan.data.len()));
    let _ = writeln!(out, "--- upstream (one read) vs vendored (this chunking):");
    out.push_str(&diff_report(upstream, vendored));

    // Find a smaller input that still diverges.
    let minimal = if plan.resizes.is_empty() {
        let probe = |len: usize| -> Vec<Chunking> {
            let mut chunkings = match chunking {
                Chunking::Split(k) => vec![Chunking::Split((*k).min(len))],
                Chunking::Random { .. } => vec![chunking.clone()],
                _ => Vec::new(),
            };
            if len <= 1 << 20 {
                chunkings.extend([Chunking::Whole, Chunking::Bytewise]);
            }
            chunkings
        };
        shrink(plan.data, SHRINK_BUDGET, |data| diverges(&Plan { data, ..*plan }, &probe(data.len())))
    } else {
        plan.data.to_vec()
    };
    let small = Plan { data: &minimal, ..*plan };
    let _ = writeln!(out, "--- minimal input found: {} bytes", minimal.len());
    out.push_str(&hexdump(&minimal, 4096));
    let _ = writeln!(out, "  as a literal: {}", escaped(&minimal, 4096));
    let slug: String = label.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("differential-{slug}.bin"));
    if std::fs::write(&path, &minimal).is_ok() {
        let _ = writeln!(out, "  written to {}", path.display());
    }
    let reference = upstream::run(&small, &Chunking::Whole);
    let mut chunkings = vec![Chunking::Whole, Chunking::Bytewise];
    if minimal.len() <= 4096 {
        chunkings.extend((0..=minimal.len()).map(Chunking::Split));
    }
    let mut first_diff = None;
    let mut diverging = Vec::new();
    for candidate in &chunkings {
        if let Verdict::Diverged { upstream, vendored } = compare(&small, &reference, candidate) {
            diverging.push(describe_chunking(candidate, minimal.len()));
            first_diff.get_or_insert_with(|| diff_report(&upstream, &vendored));
        }
    }
    match first_diff {
        Some(diff) => {
            let _ = writeln!(out, "diverging chunkings of the minimal input ({}):", diverging.len());
            for description in diverging.iter().take(8) {
                let _ = writeln!(out, "  {description}");
            }
            let _ = writeln!(out, "--- minimal input, upstream vs vendored ({}):", diverging[0]);
            out.push_str(&diff);
        },
        None => {
            let _ = writeln!(out, "(the minimal input diverges only with the original read sizes)");
        },
    }
    out
}

#[derive(Default)]
struct Tally {
    cases: usize,
    /// Cases where upstream itself panics (compared like any other outcome).
    panicking: usize,
    runs: usize,
    upstream_chunk_sensitive: usize,
    sensitive_examples: Vec<String>,
    failures: Vec<String>,
}

fn check_case(
    label: &str,
    plan: &Plan,
    chunkings: &[Chunking],
    seed: Option<u64>,
    tally: &Mutex<Tally>,
) {
    let reference = upstream::run(plan, &Chunking::Whole);
    let mut runs = 0;
    for chunking in chunkings {
        runs += 1;
        match compare(plan, &reference, chunking) {
            Verdict::Same => {},
            Verdict::UpstreamChunkSensitive => {
                let mut tally = tally.lock().unwrap();
                tally.upstream_chunk_sensitive += 1;
                if tally.sensitive_examples.len() < 5 {
                    let g = plan.grid;
                    tally.sensitive_examples.push(format!(
                        "{label} at {}x{}/{}: {}; input {}",
                        g.cols,
                        g.lines,
                        g.history,
                        describe_chunking(chunking, plan.data.len()),
                        escaped(plan.data, 200)
                    ));
                }
            },
            Verdict::Diverged { upstream, vendored } => {
                let detailed = tally.lock().unwrap().failures.len() < DETAILED_FAILURES;
                let report = if detailed {
                    failure_report(label, plan, chunking, &upstream, &vendored, seed)
                } else {
                    format!(
                        "=== DIVERGENCE: {label} (grid {:?}, seed {seed:?}, {}; details omitted)\n",
                        plan.grid,
                        describe_chunking(chunking, plan.data.len())
                    )
                };
                tally.lock().unwrap().failures.push(report);
                break;
            },
        }
    }
    let mut tally = tally.lock().unwrap();
    tally.cases += 1;
    tally.panicking += usize::from(reference.panic.is_some());
    tally.runs += runs;
}

fn finish(test: &str, tally: Mutex<Tally>, started: Instant) {
    let tally = tally.into_inner().unwrap();
    println!(
        "{test}: {} cases ({} where upstream panics), {} vendored runs, {} upstream-chunk-sensitive, {} divergent, {:.1?}",
        tally.cases,
        tally.panicking,
        tally.runs,
        tally.upstream_chunk_sensitive,
        tally.failures.len(),
        started.elapsed()
    );
    if tally.upstream_chunk_sensitive > 0 {
        println!(
            "note: upstream itself ends differently with some read sizes; the vendored engine \
             matched upstream fed the same way there. Examples:"
        );
        for example in &tally.sensitive_examples {
            println!("  {example}");
        }
    }
    if !tally.failures.is_empty() {
        panic!("{test}: {} divergence(s)\n\n{}", tally.failures.len(), tally.failures.join("\n"));
    }
}

fn parallel<T: Sync>(jobs: &[T], work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(jobs.len()).max(1);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    work(job);
                }
            });
        }
    });
}

fn env_number(name: &str) -> Option<u64> {
    let value = std::env::var(name).ok()?;
    let value = value.trim();
    match value.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => value.parse().ok(),
    }
}

/// Whole, byte by byte, every two-way split (sampled for long inputs) and a
/// few random read sequences.
fn standard_chunkings(len: usize, seed: u64) -> Vec<Chunking> {
    let mut chunkings = vec![Chunking::Whole, Chunking::Bytewise];
    let step = if len <= 4096 { 1 } else { len.div_ceil(1024) };
    chunkings.extend((0..=len).step_by(step).map(Chunking::Split));
    chunkings.extend((0..4).map(|i| Chunking::Random { seed: mix(seed, i), max: 4096, biased: true }));
    chunkings
}

// ---------------------------------------------------------------------------
// 1. Benchmark files.

fn onlcr(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 8);
    for &byte in data {
        if byte == b'\n' {
            out.push(b'\r');
        }
        out.push(byte);
    }
    out
}

#[test]
fn bench_files() {
    let started = Instant::now();
    let dir = std::env::var_os("DIFF_BENCH_DIR").map_or_else(|| PathBuf::from(DEFAULT_BENCH_DIR), PathBuf::from);
    let limit = if cfg!(debug_assertions) { 1 << 20 } else { usize::MAX };
    let mut inputs = Vec::new();
    for name in ["ascii.txt", "color.txt", "unicode.txt", "seq.txt", "cursor.txt"] {
        match std::fs::read(dir.join(name)) {
            Ok(mut bytes) => {
                bytes.truncate(limit);
                let data = onlcr(&bytes);
                println!("bench input {name}: {} bytes after ONLCR", data.len());
                inputs.push((name, data));
            },
            Err(err) => println!("note: skipping {}: {err}", dir.join(name).display()),
        }
    }

    let jobs: Vec<(usize, usize, usize)> = (0..inputs.len())
        .flat_map(|i| [(i, 94, 29), (i, 211, 53)])
        .collect();
    let tally = Mutex::new(Tally::default());
    parallel(&jobs, |&(i, cols, lines)| {
        let (name, data) = &inputs[i];
        let plan = Plan { data, resizes: &[], grid: GridSpec { cols, lines, history: 10_000 } };
        let seed = mix(i as u64, (cols * 1000 + lines) as u64);
        let chunkings = [
            Chunking::Whole,
            Chunking::Random { seed, max: 64 * 1024, biased: false },
            Chunking::Random { seed: mix(seed, 1), max: 1024, biased: false },
        ];
        check_case(&format!("bench {name}"), &plan, &chunkings, Some(seed), &tally);
    });
    finish("bench_files", tally, started);
}

// ---------------------------------------------------------------------------
// 2. Hand-written adversarial cases.

struct Case {
    name: String,
    data: Vec<u8>,
    resizes: Vec<(usize, usize, usize)>,
}

enum Part<'a> {
    B(&'a [u8]),
    S(&'a str),
    Resize(usize, usize),
}

fn case(name: &str, data: impl AsRef<[u8]>) -> Case {
    Case { name: name.to_owned(), data: data.as_ref().to_vec(), resizes: Vec::new() }
}

fn case_parts(name: &str, parts: &[Part]) -> Case {
    let mut data = Vec::new();
    let mut resizes = Vec::new();
    for part in parts {
        match part {
            Part::B(bytes) => data.extend_from_slice(bytes),
            Part::S(text) => data.extend_from_slice(text.as_bytes()),
            Part::Resize(cols, lines) => resizes.push((data.len(), *cols, *lines)),
        }
    }
    Case { name: name.to_owned(), data, resizes }
}

fn adversarial_cases() -> Vec<Case> {
    use Part::{Resize as R, B, S};

    let mut cases = vec![
        // Printable runs against the right margin.
        case("fill exactly", "0123456789\x1b[2;1H01234567890123456789\x1b[3;1H0123456789012345678901234567890123456789"),
        case("overrun by one", "0123456789X\r\n01234567890123456789X\r\nabcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!"),
        case("runs across many lines", "abcdefghijklmnopqrstuvwxyz".repeat(12)),
        case(
            "wrap pending then controls",
            "0123456789\x08X\r\n0123456789\rY\r\n0123456789\x1b[CZ\r\n0123456789\tW\r\n0123456789\x1b[1;999HV\x1b[1;999H\x1b[KU",
        ),
        case("wrap pending at bottom scrolls", "\x1b[999;1H0123456789abcdefghijklmnop\x1b[999;999Hz1234\x1b[999;999H\x1b[?7lq\x1b[?7hrst"),
        // Wide characters at the last and second to last column.
        case("wide at last column", "abcdefghi中x\r\nabcdefgh中x\r\n\x1b[1;999H中ab\x1b[2;999H\x08中cd\x1b[3;999H😀e"),
        case("wide wrap with leading spacer", "\x1b[1;999H中AB\x1b[3;999H文\x1b[4;1Hxy\x1b[1;999H字\x1b[2;2HC"),
        case(
            "wide with DECAWM off",
            "\x1b[?7labcdefghijklmn中中xyz\x1b[1;999H中q\x1b[2;999H\x08文r\x1b[?7h中s\x1b[?7l\x1b[3;1H中文字符中文字符中文字符tu\x1b[?7h",
        ),
        case(
            "overwrite wide halves with ascii",
            "中文字符中文字符中文字符中文\r\x1b[1;2Hx\x1b[1;5Hyz\x1b[1;1Habcdefg\r\n中中中中中中\x1b[2;3Hq\x1b[2;4Hr\x1b[2;2HLONGRUNLONGRUNLONGRUN",
        ),
        case(
            "overwrite wrapped wide at columns 0 and 1",
            "\x1b[1;999H中\x1b[2;1Habc\x1b[3;999H文\x1b[4;2Hd\x1b[5;999H字\x1b[6;1H\x1b[1Ke\x1b[1;999H😀\x1b[2;1H😀\x1b[2;1Hf",
        ),
        case("wide fill rows", "中".repeat(40) + "x" + &"😀a".repeat(20)),
        // Combining marks, ZWJ and variation selectors.
        case(
            "combining after ascii and wide",
            "e\u{301}a\u{308}\u{30a} 中\u{301}x\u{200d}\u{301} \u{2764}\u{fe0f}\u{263a}\u{fe0e} 👨\u{200d}👩\u{200d}👧 👍🏽 \u{1f1fa}\u{1f1f8} 1\u{fe0f}\u{20e3}",
        ),
        case("combining after wrap pending", "0123456789\u{301}abcdefghij\u{200d}x\x1b[1;999H中\u{301}\x1b[2;999Hq\u{fe0f}r"),
        case("combining at origin", "\u{301}x\r\u{301}\x1b[H\u{200d}\x1b[2;1H\u{fe0f}"),
        // Tabs.
        case(
            "tabs",
            "a\tb\tc\t\t\t\t\td\x1b[3Ix\x1b[2Zy\x1bH\x1b[5G\x1bH\r\tq\x1b[g\x1b[1;1H\t\tz\x1b[3g\r\tw\x1b[99I!\x1b[99Z?\x1b[W\x1b[0W\x1b[2W\x1b[5W\t\x1b[?5W\tE",
        ),
        // Basic controls.
        case(
            "bs cr lf vt ff nel ind ri",
            "abc\x08\x08X\rY\nZ\x0bW\x0cV\x1bEU\x1bDT\x1bMS\x1b[H\x1bM\x1bM\x1bM\x1bMR\x08\x08\x08\x08\x08\x08Q\n\n\n\n\n\n\n\nP\x1bD\x1bD\x1bE\x1bE",
        ),
        // Insert mode.
        case(
            "insert mode",
            "0123456789\r\x1b[4hab中cd\x1b[4l\r\n0123456789\r\x1b[4hxyzxyzxyzxyzxyzxyz\x1b[4l\x1b[1;999H\x1b[4hQRS\x1b[4l\x1b[2;3H\x1b[4h\x1b(0qqq\x1b(B\x1b[4l",
        ),
        case("insert mode with wrap pending", "\x1b[4h0123456789abc\x1b[1;999H中de\x1b[4l"),
        // Line feed / new line mode.
        case("LNM", "\x1b[20habc\ndef\x0bghi\x0cjkl\x1b[20lmno\npqr\x1b[20h\x1bDstu\x1bEvwx"),
        // Origin mode and scroll regions.
        case(
            "origin mode and scroll region",
            "\x1b[2;4r\x1b[?6h\x1b[Hhello\x1b[10;1Hbottom\n\n\nscroll\x1b[2S\x1b[T\x1b[L\x1b[2M\x1b[3@\x1b[2P\x1b[4X\x1b[J\x1b[1J\x1b[2J\x1b[3J\x1b[K\x1b[1K\x1b[2K\x1b[6n\x1b[?6l\x1b[6n\x1b[r",
        ),
        case(
            "scroll region line feeds",
            "\x1b[1;3r1 line one\n2 line two\n3 line three\n4 four\n5 five\n6 six\x1b[2;3r\x1b[3;1Hseven\neight\nnine\x1b[r\x1b[999;1H\nten\x1b[2;2r\nx\ny",
        ),
        case(
            "scroll region with wrapping runs",
            "\x1b[2;3r\x1b[2;1Habcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz0123456789\x1b[?6h\x1b[2;1Hxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyz\x1b[?6l\x1b[r",
        ),
        case(
            "erase variants with colours",
            "\x1b[41mabcdefghij\x1b[1;5H\x1b[0K\x1b[2;1Hklmnopqrst\x1b[2;5H\x1b[1K\x1b[3;1Huvwxyz\x1b[3;3H\x1b[2K\x1b[4;5H\x1b[0J\x1b[2;5H\x1b[1J\x1b[2J\x1b[3J\x1b[m\x1b[5X\x1b[999X\x1b[?1J\x1b[?2K",
        ),
        case(
            "DECALN and edits",
            "\x1b#8\x1b[2;2H\x1b[3@\x1b[2P\x1b[4X\x1b[2L\x1b[M\x1b[3S\x1b[2T\x1b[1;999H\x1b[5@x\x1b[3;1H\x1b[99Py\x1b#8\x1b[2;3r\x1b[2;1H\x1b[5L\x1b[5M\x1b[r",
        ),
        // Charsets.
        case(
            "charsets",
            "\x1b(0lqqk\r\nx  x\r\nmqqj\x1b(Babc\x0e\x1b)0lqk\x0fabc\x0eqqq\x0f\x1b)Bqqq\x0eqq\x0f\x1b(0abcdefghijklmnopqrstuvwxyz`~_{|}abcdefghijklmnopqrstuvwxyz\x1b(B",
        ),
        case("charsets G2 G3 and single shifts", "\x1b*0\x1b+0\x1bNq\x1bOqq\x1bnq\x1boq\x1b(0q\x1b7\x1b(Bq\x1b8q\x0e\x1b7\x0fq\x1b8q\x0f"),
        // REP.
        case(
            "repeat",
            "abc\x1b[5b\r\n中\x1b[3b\r\nx\x7f\x1b[4b\r\n\x1b[3b\r\nq\r\n\x1b[2bab\x1b[30bz\x1b[1m\x1b[3by\x07\x1b[2b\x1b[?7lw\x1b[40b\x1b[?7h\x1b(0q\x1b[5b\x1b(B\u{301}\x1b[2b",
        ),
        // DEL inside runs.
        case("DEL in runs", "ab\x7fcd\x7f\x7fef\x7f\r\n\x7f\x7f\x7fghijklmnopqrstuvwxyz\x7f0123456789\x7f"),
        // Malformed UTF-8.
        case(
            "malformed utf8",
            [
                &b"a\x80b\xbfc\xc3"[..],
                b"d\xe2\x82e\xe2\x82\x1b[mX\xf0\x9f\x98f\xf0\x9f\x98\x1b[1mX\xe2\xf0\x9f\x98\x80g",
                b"\xc0\xafh\xe0\x80\xafi\xed\xa0\x80j\xed\xbf\xbfk\xf4\x90\x80\x80l\xf5\xf6\xf7\xf8\xf9\xfa\xfb\xfc\xfd\xfe\xffm",
                b"\xc3\xc3\xa9n hello\xe2world\xc3\xa9!\xe4\xb8\xad\xe4\xb8o\xe4p\xf0\x9f\x98\x80\xf0\x9fq",
            ]
            .concat(),
        ),
        case("truncated utf8 at end 2", b"abc\xc3"),
        case("truncated utf8 at end 3", b"abc\xe4\xb8"),
        case("truncated utf8 at end 4", b"abc\xf0\x9f\x98"),
        case("lone continuation at end", b"abc\x80"),
        case("utf8 split by controls", b"\xe4\r\xb8\n\xad\xe4\xb8\t\xad\xf0\x9f\x07\x98\x80"),
        // C1 controls, raw and UTF-8 encoded.
        case(
            "raw C1",
            [
                (0x80u8..=0x9F).flat_map(|b| [b'a', b]).collect::<Vec<_>>(),
                b"x\x9b2Jy\x9b1;1Hz\x9d0;t\x9c\x90q\x9c\x84\x85\x88\x8d".to_vec(),
            ]
            .concat(),
        ),
        case(
            "utf8 C1",
            [
                (0x80u8..=0x9F).flat_map(|b| [b'a', 0xC2, b]).collect::<Vec<_>>(),
                "x\u{9b}2Jy\u{9b}1;1Hz\u{9d}0;t\u{9c}\u{85}\u{84}\u{8d}\u{88}w".as_bytes().to_vec(),
            ]
            .concat(),
        ),
        // Long lines and long runs of line feeds.
        case("10k chars", "x".repeat(10_000) + "\r\n" + &"0123456789".repeat(1000)),
        case("long wide line", "中".repeat(3000) + &"a中".repeat(2000)),
        case("many line feeds", "top".to_owned() + &"\n".repeat(5000) + "bottom" + &"\r\n".repeat(3000) + "end"),
        case(
            "numbered lines",
            (0..2000).map(|i| format!("{i} line\r\n")).collect::<String>(),
        ),
        // SGR.
        case(
            "SGR combos",
            "\x1b[1;3;7;4mA\x1b[4:1mB\x1b[4:2mC\x1b[4:3mD\x1b[4:4mE\x1b[4:5mF\x1b[4:0mG\x1b[21mH\x1b[38;5;196mI\x1b[38;2;10;20;30mJ\x1b[38:2::40:50:60mK\x1b[48;2;1;2;3mL\x1b[58;2;9;8;7mM\x1b[58:5:33mN\x1b[59mO\x1b[22;23;24;25;27;28;29mP\x1b[39;49mQ\x1b[0mR\x1b[1;2;3;4;5;7;8;9;30;31;32;33;34;35;36;37;38;5;1;40;41;42;43;44;45;46;47;48;5;2;90;91;92;93;94;95;96;97;100;101;102;103;104;105;106;107mS\x1b[mT\x1b[2;5;6;8;9;53mU\x1b[38;5mV\x1b[38;2;1mW\x1b[48:5mX\x1b[58mY\x1b[38;2;300;400;500mZ",
        ),
        case(
            "SGR over runs and erase",
            "\x1b[44;33mcolored run across the margin of the grid\x1b[4:3;58;2;1;2;3mcurly underlined run\x1b[K\x1b[2J\x1b[7minverse\x1b[0m\x1b[3;3H\x1b[42m\x1b[2X\x1b[L\x1b[@",
        ),
        // OSC.
        case(
            "OSC titles",
            "\x1b]0;title one\x07\x1b]2;tïtle 中\x1b\\\x1b]1;icon\x07\x1b]2;\x07\x1b[22;0t\x1b]2;pushed\x07\x1b[23;0t\x1b[22t\x1b[23t\x1b]0;c1 st\u{9c}x",
        ),
        case(
            "OSC 8 hyperlinks",
            "\x1b]8;;http://a.example\x07link text spanning a long ascii run that wraps lines\x1b]8;;\x07 plain \x1b]8;id=x1;http://b\x07AB\x1b]8;;\x07\x1b]8;id=x1;http://b\x07CD\x1b]8;;\x1b\\\x1b]8;;http://c\x1b\\中文\x1b]8;;\x1b\\\x1b]8;;http://d\x07e\x1b]8;;http://e\x07f\x1b]8;;\x07",
        ),
        case(
            "OSC colours and clipboard",
            "\x1b]4;1;rgb:ff/00/00\x07\x1b]4;1;?\x07\x1b]4;300;?\x07\x1b]10;?\x07\x1b]11;?\x1b\\\x1b]12;?\x07\x1b]10;#123456\x07\x1b]10;?\x07\x1b]104;1\x07\x1b]4;1;?\x07\x1b]4;2;#abcdef;3;?\x07\x1b]104\x07\x1b]110\x07\x1b]111\x07\x1b]112\x07\x1b]52;c;aGVsbG8=\x07\x1b]52;p;?\x07\x1b]52;s;!\x07\x1b]52;;Zm9v\x1b\\\x1b]777;notify;a;b\x07\x1b]50;font\x07\x1b]1337;x\x07",
        ),
        case(
            "OSC with utf8 and odd terminators",
            ["\x1b]2;日本語のタイトル😀\x07\x1b]2;abc\x1b\x1b]2;def\x18x\x1b]2;ghi\x1ay".as_bytes(), b"\x1b]2;\xe4\xb8\x07z\x1b]2;raw st\x9cy"]
                .concat(),
        ),
        // DCS, APC, PM, SOS.
        case(
            "string sequences",
            "\x1bP1$r\x1b\\\x1bPq#0;2;0;0;0#1;2;100;100;0~~@@\x1b\\X\x1b_apc 中 data\x1b\\Y\x1b^pm\x1b\\Z\x1bXsos\x07W\x1bP$qm\x1b\\\x1bP=1s\x1b\\V\x1bP=2s\x1b\\\x1bP+q544e\x1b\\U\x1b_G\x1bPx\u{9c}T",
        ),
        // CSI oddities.
        case(
            "CSI oddities",
            "\x1b[?1;2;3;4;5;6;7;8;9;10;11;12;13;14;15;16;17;18;19;20;21;22;23;24;25;26;27;28;29;30;31;32;33;34;35h\x1b[99999999999999999999A\x1b[65535;65535H*\x1b[0;0H+\x1b[;;;H\x1b[1:2:3m\x1b[1;2:3;4m\x1b[1 !\"#$%&'H\x1b[1?2h\x1b[?1049;1000hx\x1b[?1049;1000l\x1b[!p\x1b[ q\x1b[2 q\x1b[5 q\x1b[?25$p\x1b[4$p\x1b[?2026$p\x1b[<1u\x1b[>1u\x1b[=5;1u\x1b[?u\x1b[>c\x1b[=c\x1b[>0q\x1b[18t\x1b[14t\x1b[16t\x1b[0x\x1b[?25l\x1b[?25h",
        ),
        case("many params", "\x1b[".to_owned() + &(0..100).map(|i| (i % 7).to_string()).collect::<Vec<_>>().join(";") + "mA\x1b[" + &"9".repeat(40) + "Cb"),
        // Save and restore.
        case(
            "save restore cursor",
            "\x1b[2;5Hsave\x1b7\x1b[1;31m\x1b(0moved\x1b8restored\x1b[s\x1b[5;1Hx\x1b[u y0123456789\x1b7\x1b[Hq\x1b8Z\x1b[?1048h\x1b[3;3H\x1b[?1048lW",
        ),
        // Alternate screen.
        case(
            "alt screen round trips",
            "primary text\r\n\x1b[?1049halt text\x1b[2Jmore\x1b[?1049lback\x1b[?47hA47\x1b[?47l\x1b[?1047hB\x1b[?1047l\x1b[?1048h\x1b[?1048lC",
        ),
        case(
            "ends in alt screen",
            (0..30).map(|i| format!("line {i}\r\n")).collect::<String>() + "\x1b[?1049h\x1b[44malt\x1b[3;3Hscreen 中\x1b]8;;http://alt\x07link\x1b]8;;\x07",
        ),
        // Synchronized updates.
        case("sync update", "a\x1b[?2026hbcd\x1b[2Jefg\x1b[?2026lh"),
        case("sync nested", "\x1b[?2026hX\x1b[?2026hY\x1b[?2026lZ\x1b[?2026l\x1b[?2026hW\x1b[?2026lV\x1b[?2026h"),
        case("sync ends pending", "\x1b[?2026hpending \x1b[31m text\x1b[?2026$p"),
        case("sync with queries", "\x1b[?2026h\x1b[5n\x1b[6n\x1b[c\x1b[?2026$p\x1b[?2026l\x1b[?2026$p"),
        // Device status and attributes.
        case(
            "image no-ops",
            "A\x1b_Ga=d,q=2\x1b\\B\x1b_Ga=q,i=1,q=2,s=1,v=1,f=24;AAAA\x1b\\C\x1b_Gzzz=1;\x1b\\D\x1b_Ga=d,d=I,i=7,q=2\x1b\\\
             E\x1b]1337;File=inline=0;size=4:AAAA\x07F\x1b]1337;File=inline=1:\x07G\x1b_Gm=1;AAAA\x18H",
        ),
        case("queries", "\x1b[5n\x1b[6n\x1b[c\x1b[>c\x1b[0c\x1b[14t\x1b[16t\x1b[18t\x1b[?6n\x1b[?996n\x1b[3;5H\x1b[6n0123456789\x1b[6n"),
        // Reset.
        case("RIS", "\x1b[31;1m\x1b(0\x1b[?7l\x1b[4h\x1b[2;3r\x1b]2;t\x07abc\x1bcdef\x1b[6n"),
        // Escape sequences interleaved with runs.
        case("escape inside runs", "abc\x1bdef\x1b[ghi\x1b]jkl\x07mno\x1bPpqr\x1b\\stu\x1b\x1b[1mvwx\x1b[\x1b[2Ayz"),
        // Resizes in the middle of the stream.
        case_parts(
            "resize mid stream",
            &[S("0123456789abcdefghij0123456789"), R(5, 3), S("after shrink 中文 text"), R(30, 10), S("after grow\r\nmore")],
        ),
        case_parts(
            "resize mid escape and mid utf8",
            &[S("\x1b[3"), R(7, 4), S("1mX"), B(b"\xe4\xb8"), R(12, 2), B(b"\xad"), S("Y\x1b[?1049hZ"), R(4, 6), S("alt\x1b[?1049lW")],
        ),
        case_parts(
            "resize with region and wrap pending",
            &[S("\x1b[2;3r0123456789\x1b[1;999H"), R(3, 3), S("ab\x1b[1;999H中"), R(20, 4), S("cd")],
        ),
    ];

    // Bytes the ASCII scanner must stop at, placed at every offset of a run so
    // that each position within an 8/16-byte word is covered.
    let stoppers: &[u8] = b"\x00\x07\x08\x0a\x0d\x1b\x1f\x7f\x80\x9b\xc3\xe4\xff";
    for &stopper in stoppers {
        let mut data = Vec::new();
        for offset in 0..34 {
            data.extend((0..34).map(|i| if i == offset { stopper } else { b'a' + (i % 26) as u8 }));
            data.extend_from_slice(b"\x18\r\n");
        }
        cases.push(case(&format!("stopper {stopper:#04x} at every offset"), data));
    }
    cases
}

#[test]
fn adversarial() {
    let started = Instant::now();
    let cases = adversarial_cases();
    let grids = [
        GridSpec { cols: 10, lines: 5, history: 3 },
        GridSpec { cols: 20, lines: 4, history: 0 },
        GridSpec { cols: 1, lines: 3, history: 100 },
        GridSpec { cols: 2, lines: 2, history: 3 },
        GridSpec { cols: 80, lines: 24, history: 100 },
        GridSpec { cols: 10, lines: 5, history: 100 },
    ];
    let jobs: Vec<(usize, GridSpec)> = (0..cases.len()).flat_map(|i| grids.map(|g| (i, g))).collect();
    let tally = Mutex::new(Tally::default());
    parallel(&jobs, |&(i, grid)| {
        let case = &cases[i];
        let plan = Plan { data: &case.data, resizes: &case.resizes, grid };
        let chunkings = standard_chunkings(case.data.len(), mix(i as u64, 0xAD));
        check_case(&format!("adversarial '{}'", case.name), &plan, &chunkings, None, &tally);
    });
    println!("adversarial: {} hand-written inputs x {} grids", cases.len(), grids.len());
    finish("adversarial", tally, started);
}

// ---------------------------------------------------------------------------
// 3. Random token fuzzer.

const PRINTABLE: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 !\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";

fn push_params(out: &mut Vec<u8>, params: &[usize]) {
    let text: Vec<String> = params.iter().map(usize::to_string).collect();
    out.extend_from_slice(text.join(";").as_bytes());
}

fn csi(out: &mut Vec<u8>, private: &str, params: &[usize], fin: &str) {
    out.extend_from_slice(b"\x1b[");
    out.extend_from_slice(private.as_bytes());
    push_params(out, params);
    out.extend_from_slice(fin.as_bytes());
}

fn string_terminator(rng: &mut Rng) -> &'static [u8] {
    rng.pick(&[&b"\x07"[..], b"\x1b\\", b"\x9c", b"\xc2\x9c", b"\x1b\\"])
}

fn fuzz_token(rng: &mut Rng, out: &mut Vec<u8>, grid: GridSpec) {
    let col = |rng: &mut Rng| rng.range(0, grid.cols + 2);
    let row = |rng: &mut Rng| rng.range(0, grid.lines + 2);
    let small = |rng: &mut Rng| rng.range(0, 5);
    match rng.below(100) {
        0..=21 => {
            let len = if rng.chance(10) { rng.range(1, 400) } else { rng.range(1, grid.cols + 3) };
            out.extend((0..len).map(|_| PRINTABLE[rng.below(PRINTABLE.len())]));
        },
        22..=27 => {
            let control = rng.pick(&[
                &b"\r"[..], b"\n", b"\r\n", b"\t", b"\x08", b"\x0b", b"\x0c", b"\x0e", b"\x0f", b"\x07", b"\x00",
                b"\x7f", b"\x18", b"\x1a", b"\x1b",
            ]);
            out.extend_from_slice(control);
        },
        28..=33 => {
            let text = rng.pick(&[
                "中", "文", "😀", "👍🏽", "한", "ｱ", "é", "─", "│", "\u{301}", "\u{200d}", "\u{fe0f}", "\u{fe0e}",
                "\u{20e3}", "👨\u{200d}👩", "\u{1f1fa}\u{1f1f8}", "\u{a0}", "\u{ad}", "\u{200b}", "\u{e000}",
                "\u{10ffff}", "\u{3000}", "中文字", "e\u{301}",
            ]);
            out.extend_from_slice(text.as_bytes());
        },
        34..=36 => {
            let bytes = rng.pick(&[
                &b"\x80"[..], b"\xbf", b"\xc3", b"\xe2\x82", b"\xf0\x9f\x98", b"\xc0\xaf", b"\xe0\x80\xaf",
                b"\xed\xa0\x80", b"\xf4\x90\x80\x80", b"\xf5", b"\xf8", b"\xfe", b"\xff", b"\xc3\xc3", b"\xe4\xb8",
                b"\xf0", b"\xe4",
            ]);
            out.extend_from_slice(bytes);
        },
        37..=38 => {
            let c1 = 0x80 + rng.below(32) as u8;
            if rng.chance(50) {
                out.push(c1);
            } else {
                out.extend_from_slice(&[0xC2, c1]);
            }
            if rng.chance(30) {
                out.extend_from_slice(b"1;2H");
            }
        },
        39..=48 => {
            let fin = rng.pick(&["H", "f", "A", "B", "C", "D", "E", "F", "G", "d", "`", "a", "e"]);
            match fin {
                "H" | "f" => {
                    let params = match rng.below(4) {
                        0 => vec![],
                        1 => vec![row(rng)],
                        _ => vec![row(rng), col(rng)],
                    };
                    csi(out, "", &params, fin);
                },
                "G" | "`" | "a" => {
                    let c = col(rng);
                    csi(out, "", &[c], fin);
                },
                "d" | "e" => {
                    let r = row(rng);
                    csi(out, "", &[r], fin);
                },
                _ => {
                    let n = small(rng);
                    let params = if n == 0 { vec![] } else { vec![n] };
                    csi(out, "", &params, fin);
                },
            }
        },
        49..=56 => {
            let fin = rng.pick(&["@", "P", "X", "L", "M", "S", "T", "J", "K", "b", "#8"]);
            match fin {
                "#8" => out.extend_from_slice(b"\x1b#8"),
                "J" => {
                    let n = rng.range(0, 3);
                    csi(out, "", &[n], fin);
                },
                "K" => {
                    let n = rng.range(0, 2);
                    csi(out, "", &[n], fin);
                },
                _ => {
                    let n = if rng.chance(20) { col(rng) } else { small(rng) };
                    csi(out, "", &[n], fin);
                },
            }
        },
        57..=60 => {
            if rng.chance(25) {
                out.extend_from_slice(rng.pick(&[&b"\x1b[r"[..], b"\x1b[?6h", b"\x1b[?6l"]));
            } else {
                let top = row(rng);
                let bottom = row(rng);
                csi(out, "", &[top, bottom], "r");
            }
        },
        61..=66 => {
            let set = if rng.chance(50) { "h" } else { "l" };
            if rng.chance(25) {
                let mode = *rng.pick(&[&4usize, &20]);
                csi(out, "", &[mode], set);
            } else {
                let mode = *rng.pick(&[
                    &1usize, &3, &5, &6, &7, &7, &7, &12, &25, &47, &1000, &1002, &1003, &1004, &1005, &1006, &1007,
                    &1042, &1047, &1048, &1049, &2004,
                ]);
                csi(out, "?", &[mode], set);
            }
        },
        67..=73 => {
            if rng.chance(20) {
                let sgr = rng.pick(&[
                    &b"\x1b[4:3m"[..], b"\x1b[4:1m", b"\x1b[4:5m", b"\x1b[38:2::10:20:30m", b"\x1b[58:5:9m",
                    b"\x1b[58;2;1;2;3m", b"\x1b[59m", b"\x1b[38;5;200m", b"\x1b[48;2;5;6;7m", b"\x1b[m",
                ]);
                out.extend_from_slice(sgr);
            } else {
                let count = rng.range(1, 6);
                let params: Vec<usize> = (0..count)
                    .map(|_| {
                        *rng.pick(&[
                            &0usize, &1, &2, &3, &4, &5, &7, &8, &9, &21, &22, &23, &24, &25, &27, &28, &29, &31,
                            &39, &42, &49, &53, &91, &104,
                        ])
                    })
                    .collect();
                csi(out, "", &params, "m");
            }
        },
        74..=77 => {
            let esc = rng.pick(&[
                &b"\x1b7"[..], b"\x1b8", b"\x1bD", b"\x1bE", b"\x1bM", b"\x1bH", b"\x1b(0", b"\x1b(B", b"\x1b)0",
                b"\x1b)B", b"\x1b*0", b"\x1b+B", b"\x1b=", b"\x1b>", b"\x1bN", b"\x1bO", b"\x1b[s", b"\x1b[u",
                b"\x1b[!p", b"\x1bc",
            ]);
            // Full reset is rare so state has a chance to build up.
            if esc != b"\x1bc" || rng.chance(10) {
                out.extend_from_slice(esc);
            }
        },
        78..=79 => match rng.below(5) {
            0 => {
                let n = small(rng);
                csi(out, "", &[n], "I");
            },
            1 => {
                let n = small(rng);
                csi(out, "", &[n], "Z");
            },
            2 => out.extend_from_slice(b"\x1b[g"),
            3 => out.extend_from_slice(b"\x1b[3g"),
            _ => out.extend_from_slice(b"\x1bH"),
        },
        80..=85 => {
            out.extend_from_slice(b"\x1b]");
            match rng.below(6) {
                0 => {
                    out.extend_from_slice(rng.pick(&[&b"0;"[..], b"2;", b"1;"]));
                    out.extend_from_slice(rng.pick(&["title", "tïtle 中", "", "x😀y"]).as_bytes());
                },
                1 | 2 => {
                    out.extend_from_slice(b"8;");
                    if rng.chance(40) {
                        let id = rng.below(3);
                        out.extend_from_slice(format!("id={id}").as_bytes());
                    }
                    out.push(b';');
                    if rng.chance(70) {
                        let uri = rng.below(4);
                        out.extend_from_slice(format!("http://h{uri}.example/").as_bytes());
                    }
                },
                3 => {
                    let osc = rng.pick(&[
                        &b"4;1;rgb:ff/00/00"[..], b"4;1;?", b"4;20;#102030", b"10;?", b"11;?", b"12;?",
                        b"10;#123456", b"104;1", b"104", b"110", b"111", b"112",
                    ]);
                    out.extend_from_slice(osc);
                },
                4 => out.extend_from_slice(rng.pick(&[&b"52;c;aGVsbG8="[..], b"52;p;?", b"52;c;!", b"52;;Zm9v"])),
                _ => out.extend_from_slice(rng.pick(&[&b"777;notify;a"[..], b"50;x", b"", b";;;", b"133;A"])),
            }
            let terminator = string_terminator(rng);
            out.extend_from_slice(terminator);
        },
        86..=87 => {
            out.extend_from_slice(rng.pick(&[&b"\x1bP"[..], b"\x1b_", b"\x1b^", b"\x1bX", b"\x90"]));
            out.extend_from_slice(rng.pick(&[&b"1$r"[..], b"q#0;2;0;0;0~", b"$qm", b"=1s", b"=2s", "中 data".as_bytes()]));
            let terminator = string_terminator(rng);
            out.extend_from_slice(terminator);
        },
        88..=90 => {
            let query = rng.pick(&[
                &b"\x1b[5n"[..], b"\x1b[6n", b"\x1b[?6n", b"\x1b[c", b"\x1b[>c", b"\x1b[=c", b"\x1b[14t", b"\x1b[16t",
                b"\x1b[18t", b"\x1b[22;0t", b"\x1b[23;0t", b"\x1b[?u", b"\x1b[?2026$p", b"\x1b[?1$p", b"\x1b[4$p",
                b"\x1b[?996n",
            ]);
            out.extend_from_slice(query);
        },
        91..=92 => match rng.below(4) {
            0 => {
                let n = small(rng);
                csi(out, ">", &[n], "u");
            },
            1 => {
                let n = small(rng);
                csi(out, "<", &[n], "u");
            },
            2 => {
                let (a, b) = (rng.range(0, 31), rng.range(1, 3));
                csi(out, "=", &[a, b], "u");
            },
            _ => {
                let n = rng.range(0, 6);
                csi(out, "", &[n], " q");
            },
        },
        93..=94 => {
            // A sequence cut short, followed by whatever comes next.
            let full = rng.pick(&[
                &b"\x1b[38;2;1;2;3m"[..], b"\x1b]2;title\x07", b"\x1b[?1049h", b"\x1bP1$r\x1b\\", b"\x1b(0",
                b"\x1b[12;34H", "\x1b]8;;http://x\x07".as_bytes(),
            ]);
            let cut = rng.range(1, full.len() - 1);
            out.extend_from_slice(&full[..cut]);
        },
        95..=96 => {
            let len = rng.range(1, 8);
            out.extend((0..len).map(|_| rng.below(256) as u8));
        },
        97 => out.extend_from_slice(rng.pick(&[&b"\x1b[?2026h"[..], b"\x1b[?2026l"])),
        _ => {
            let count = rng.range(1, 40);
            let params: Vec<usize> = (0..count)
                .map(|_| if rng.chance(20) { rng.next_u64() as u32 as usize } else { rng.below(300) })
                .collect();
            let fin = rng.pick(&["H", "m", "J", "K", "r", "A", "C", "S", "T", "L", "@", "P", "b", "X", "I", "Z"]);
            csi(out, "", &params, fin);
        },
    }
}

fn fuzz_case(seed: u64) -> (GridSpec, Vec<u8>, Vec<(usize, usize, usize)>) {
    let mut rng = Rng::new(seed);
    let cols = match rng.below(100) {
        0..=2 => 1,
        3..=62 => rng.range(2, 12),
        63..=89 => rng.range(13, 40),
        _ => 80,
    };
    let lines = if rng.chance(10) { 24 } else { rng.range(1, 8) };
    let history = *rng.pick(&[&0usize, &1, &3, &10, &100]);
    let grid = GridSpec { cols, lines, history };
    let target = rng.range(200, 5000);
    let mut data = Vec::with_capacity(target + 64);
    while data.len() < target {
        fuzz_token(&mut rng, &mut data, grid);
    }
    let mut resizes = Vec::new();
    if rng.chance(10) {
        let offset = rng.below(data.len() + 1);
        // Upstream never returns from a resize to a single column when the
        // reflow meets a wide character, so resizes keep at least two.
        resizes.push((offset, rng.range(2, 30), rng.range(1, 10)));
    }
    (grid, data, resizes)
}

#[test]
fn fuzz() {
    let started = Instant::now();
    let count = env_number("DIFF_FUZZ_CASES").map_or(DEFAULT_FUZZ_CASES, |n| n as usize);
    let base = env_number("DIFF_FUZZ_SEED").unwrap_or(DEFAULT_FUZZ_SEED);
    let seeds: Vec<u64> = match env_number("DIFF_FUZZ_CASE_SEED") {
        Some(seed) => vec![seed],
        None => (0..count as u64).map(|i| mix(base, i)).collect(),
    };
    let tally = Mutex::new(Tally::default());
    parallel(&seeds, |&seed| {
        let (grid, data, resizes) = fuzz_case(seed);
        let plan = Plan { data: &data, resizes: &resizes, grid };
        let chunkings = [
            Chunking::Whole,
            Chunking::Random { seed: mix(seed, 1), max: 4096, biased: true },
            Chunking::Random { seed: mix(seed, 2), max: 64, biased: false },
            Chunking::Random { seed: mix(seed, 3), max: 4096, biased: true },
            Chunking::Bytewise,
        ];
        let label = format!("fuzz case (rerun with DIFF_FUZZ_CASE_SEED={seed:#x})");
        check_case(&label, &plan, &chunkings, Some(seed), &tally);
    });
    finish("fuzz", tally, started);
}

// ---------------------------------------------------------------------------
// The harness itself must be able to see a divergence.

#[test]
fn harness_detects_divergence() {
    let grid = GridSpec { cols: 10, lines: 5, history: 3 };
    let plan = |data| Plan { data, resizes: &[], grid };
    let x = b"hello \x1b[1mworld\x1b[0m\r\nline two".to_vec();

    // One extra printable character must show up as a cell difference.
    let y = [&x[..], b"!"].concat();
    let a = upstream::run(&plan(&x), &Chunking::Whole);
    let b = vendored::run(&plan(&y), &Chunking::Bytewise);
    assert_ne!(a, b);
    let report = diff_report(&a, &b);
    assert!(report.contains("first differing cell: column 8"), "{report}");
    assert!(report.contains("cursor:"), "{report}");
    // The full failure report renders (no real divergence exists, so nothing shrinks).
    let full = failure_report("harness self-check", &plan(&x), &Chunking::Split(3), &a, &b, Some(1));
    assert!(full.contains("first differing cell") && full.contains("minimal input found"), "{full}");

    // A query reply must show up as an event difference.
    let z = [&x[..], b"\x1b[5n"].concat();
    let b = vendored::run(&plan(&z), &Chunking::Split(3));
    assert_ne!(a, b);
    let report = diff_report(&a, &b);
    assert!(report.contains("events:") && report.contains("PtyWrite"), "{report}");

    // Identical input compares equal, even though generated hyperlink ids come
    // from per-crate global counters that have advanced differently.
    let link = b"\x1b]8;;http://x\x07link\x1b]8;;\x07 \x1b]8;;http://y\x07two\x1b]8;;\x07";
    let first = upstream::run(&plan(link), &Chunking::Whole);
    let second = upstream::run(&plan(link), &Chunking::Whole);
    let third = vendored::run(&plan(link), &Chunking::Bytewise);
    assert_eq!(first, second);
    assert_eq!(first, third);
    // A state mixing two upstream outcomes component by component is accepted;
    // one matching neither is not.
    let other = upstream::run(&plan(b"abc"), &Chunking::Whole);
    let mut mixed = first.clone();
    mixed.events = other.events.clone();
    mixed.grids = other.grids.clone();
    assert!(explained_by_either(&mixed, &first, &other));
    assert!(!explained_by_either(&a, &first, &other));

    // ... but splitting one generated link into two does not.
    let split = b"\x1b]8;;http://x\x07li\x1b]8;;http://x\x07nk\x1b]8;;\x07 \x1b]8;;http://y\x07two\x1b]8;;\x07";
    assert_ne!(vendored::run(&plan(split), &Chunking::Whole), first);

    // Panics are captured and compared rather than aborting the test.
    let panicked = quiet_catch(|| -> u8 { panic!("boom") });
    assert_eq!(panicked, Err("boom".to_owned()));

    // The shrinker finds the single offending byte in a large input.
    let mut noisy: Vec<u8> = (0..10_000u32).map(|i| b'a' + (i % 26) as u8).collect();
    noisy[7_777] = b'!';
    let minimal = shrink(&noisy, Duration::from_secs(10), |data| data.contains(&b'!'));
    assert_eq!(minimal, b"!");
}
