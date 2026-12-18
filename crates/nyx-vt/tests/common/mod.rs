//! Differential-test harness: one nyx-vt terminal and one crates.io
//! alacritty_terminal 0.26.0 terminal fed the same bytes, and a comparison
//! of everything both of them model.

#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event as AEvent, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags as AFlags;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config as AConfig, Term, TermMode as AMode};
use alacritty_terminal::vte::ansi::{
    Color as AColor, CursorShape as AShape, Processor, Rgb as ARgb,
};

use nyx_vt::{
    ColorKind, Config, CursorShape, Event, Flags, Quirks, TermMode, Terminal, UnderlineStyle,
};

pub const CELL_W: u16 = 10;
pub const CELL_H: u16 = 20;

#[derive(Clone, Default)]
pub struct Listener(Arc<Mutex<Vec<AEvent>>>);

impl EventListener for Listener {
    fn send_event(&self, e: AEvent) {
        self.0.lock().unwrap().push(e);
    }
}

/// Colour as both engines can express it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Col {
    Default,
    Idx(u8),
    Rgb(u8, u8, u8),
    /// An alacritty named colour with no counterpart (should not occur).
    Other(usize),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CellSnap {
    pub ch: char,
    pub zw: Vec<char>,
    pub fg: Col,
    pub bg: Col,
    pub flags: u32,
    pub ul: Option<Col>,
    pub link: Option<(Option<String>, String)>,
}

pub mod fl {
    pub const BOLD: u32 = 1;
    pub const DIM: u32 = 2;
    pub const ITALIC: u32 = 4;
    pub const UL: u32 = 8;
    pub const UL2: u32 = 16;
    pub const CURL: u32 = 32;
    pub const DOT: u32 = 64;
    pub const DASH: u32 = 128;
    pub const INVERSE: u32 = 256;
    pub const HIDDEN: u32 = 512;
    pub const STRIKE: u32 = 1024;
    pub const WIDE: u32 = 2048;
    pub const SPACER: u32 = 4096;
    pub const LEADING: u32 = 8192;
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Snap {
    pub history: usize,
    /// Rows from the oldest history row to the bottom of the screen.
    pub rows: Vec<(Vec<CellSnap>, bool)>,
    pub cursor: (usize, usize),
    pub pending_wrap: bool,
    pub shape: &'static str,
    pub modes: Vec<&'static str>,
}

/// Mode bits compared between the engines.
const MODES: &[(&str, TermMode, AMode)] = &[
    ("SHOW_CURSOR", TermMode::SHOW_CURSOR, AMode::SHOW_CURSOR),
    ("APP_CURSOR", TermMode::APP_CURSOR, AMode::APP_CURSOR),
    ("APP_KEYPAD", TermMode::APP_KEYPAD, AMode::APP_KEYPAD),
    (
        "MOUSE_CLICK",
        TermMode::MOUSE_REPORT_CLICK,
        AMode::MOUSE_REPORT_CLICK,
    ),
    ("MOUSE_DRAG", TermMode::MOUSE_DRAG, AMode::MOUSE_DRAG),
    ("MOUSE_MOTION", TermMode::MOUSE_MOTION, AMode::MOUSE_MOTION),
    (
        "BRACKETED_PASTE",
        TermMode::BRACKETED_PASTE,
        AMode::BRACKETED_PASTE,
    ),
    ("SGR_MOUSE", TermMode::SGR_MOUSE, AMode::SGR_MOUSE),
    ("UTF8_MOUSE", TermMode::UTF8_MOUSE, AMode::UTF8_MOUSE),
    ("LINE_WRAP", TermMode::LINE_WRAP, AMode::LINE_WRAP),
    (
        "LNM",
        TermMode::LINE_FEED_NEW_LINE,
        AMode::LINE_FEED_NEW_LINE,
    ),
    ("ORIGIN", TermMode::ORIGIN, AMode::ORIGIN),
    ("INSERT", TermMode::INSERT, AMode::INSERT),
    ("FOCUS", TermMode::FOCUS_IN_OUT, AMode::FOCUS_IN_OUT),
    ("ALT_SCREEN", TermMode::ALT_SCREEN, AMode::ALT_SCREEN),
    (
        "ALT_SCROLL",
        TermMode::ALTERNATE_SCROLL,
        AMode::ALTERNATE_SCROLL,
    ),
];

/// Observable side effects other than the grid.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Effects {
    pub replies: Vec<u8>,
    pub titles: Vec<Option<String>>,
    pub bells: usize,
    pub clipboard: Vec<String>,
}

pub struct Pair {
    pub nyx: Terminal,
    pub ala: Term<Listener>,
    pub processor: Processor,
    pub listener: Listener,
    pub nyx_fx: Effects,
    pub ala_fx: Effects,
    pub cols: usize,
    pub lines: usize,
    /// See `same_cell`: only set by tests that resize.
    pub tolerate_stale_bg: bool,
}

/// The quirks that make nyx-vt reproduce alacritty where nyx-vt follows
/// xterm instead. Each one is a documented, deliberate difference; the
/// differential tests compare with them on so everything else must match
/// exactly. See `Quirks` for the xterm behaviour each replaces.
pub fn alacritty_quirks() -> Quirks {
    Quirks {
        index_keeps_pending_wrap: true,
        last_column_write_clears_wrap: true,
        drop_stray_c1_bytes: true,
        delete_lines_at_top_saves_history: true,
        clear_screen_always_saves_a_row: true,
        cursor_motion_ignores_margins: true,
        resize_lines_first: true,
        ignore_c1_controls: true,
        restore_keeps_origin_mode: true,
        cbt_needs_tab_stop: true,
        origin_reset_keeps_cursor: true,
        locking_shift_is_global: true,
        edits_keep_wide_halves: true,
        per_codepoint_width: true,
    }
}

impl Pair {
    pub fn new(cols: usize, lines: usize) -> Pair {
        Pair::with_scrollback(cols, lines, 1000)
    }

    pub fn with_scrollback(cols: usize, lines: usize, scrollback: usize) -> Pair {
        let config = Config {
            scrollback,
            quirks: alacritty_quirks(),
            kitty_keyboard: true,
            ..Config::default()
        };
        let mut nyx = Terminal::new(cols, lines, config);
        nyx.set_cell_size_px(CELL_W, CELL_H);
        let listener = Listener::default();
        let aconfig = AConfig {
            scrolling_history: scrollback,
            kitty_keyboard: true,
            ..AConfig::default()
        };
        let ala = Term::new(aconfig, &TermSize::new(cols, lines), listener.clone());
        Pair {
            nyx,
            ala,
            processor: Processor::new(),
            listener,
            nyx_fx: Effects::default(),
            ala_fx: Effects::default(),
            tolerate_stale_bg: false,
            cols,
            lines,
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.nyx.advance(bytes);
        self.processor.advance(&mut self.ala, bytes);
        self.collect();
    }

    /// Feed the same bytes to both, but split differently for each side.
    pub fn feed_split(&mut self, bytes: &[u8], splits_nyx: &[usize], splits_ala: &[usize]) {
        let mut last = 0;
        for &s in splits_nyx {
            self.nyx.advance(&bytes[last..s]);
            last = s;
        }
        self.nyx.advance(&bytes[last..]);
        let mut last = 0;
        for &s in splits_ala {
            self.processor.advance(&mut self.ala, &bytes[last..s]);
            last = s;
        }
        self.processor.advance(&mut self.ala, &bytes[last..]);
        self.collect();
    }

    pub fn resize(&mut self, cols: usize, lines: usize) {
        self.cols = cols;
        self.lines = lines;
        let trace = std::env::var("FUZZ_TRACE").is_ok();
        self.nyx.resize(cols, lines);
        if trace {
            eprintln!("nyx resized");
        }
        self.ala.resize(TermSize::new(cols, lines));
        if trace {
            eprintln!("ala resized");
        }
        self.collect();
    }

    fn collect(&mut self) {
        let replies = self.nyx.take_replies();
        self.nyx_fx.replies.extend_from_slice(&replies);
        // Device attributes identify the terminal and are expected to
        // differ: nyx-vt reports a VT220 class with ANSI colour and
        // clipboard support, alacritty a VT102; DA2 carries each version.
        // Map nyx-vt's answers to alacritty's exact strings.
        normalize_da(&mut self.nyx_fx.replies);
        for e in self.nyx.drain_events() {
            match e {
                Event::Title(t) => self.nyx_fx.titles.push(Some(t)),
                Event::ResetTitle => self.nyx_fx.titles.push(None),
                Event::Bell => self.nyx_fx.bells += 1,
                Event::ClipboardStore { text, .. } => self.nyx_fx.clipboard.push(text),
                _ => {}
            }
        }
        let events: Vec<AEvent> = std::mem::take(&mut *self.listener.0.lock().unwrap());
        for e in events {
            match e {
                AEvent::PtyWrite(s) => self.ala_fx.replies.extend_from_slice(s.as_bytes()),
                AEvent::ColorRequest(i, f) => {
                    let c = self.ala.colors()[i]
                        .map(|c| (c.r, c.g, c.b))
                        .unwrap_or_else(|| theme_color(&self.nyx, i));
                    let s = f(ARgb {
                        r: c.0,
                        g: c.1,
                        b: c.2,
                    });
                    self.ala_fx.replies.extend_from_slice(s.as_bytes());
                }
                AEvent::TextAreaSizeRequest(f) => {
                    let s = f(WindowSize {
                        num_lines: self.lines as u16,
                        num_cols: self.cols as u16,
                        cell_width: CELL_W,
                        cell_height: CELL_H,
                    });
                    self.ala_fx.replies.extend_from_slice(s.as_bytes());
                }
                AEvent::Title(t) => self.ala_fx.titles.push(Some(t)),
                AEvent::ResetTitle => self.ala_fx.titles.push(None),
                AEvent::Bell => self.ala_fx.bells += 1,
                AEvent::ClipboardStore(_, text) => self.ala_fx.clipboard.push(text),
                _ => {}
            }
        }
    }

    pub fn snap_nyx(&self) -> Snap {
        snap_nyx(&self.nyx)
    }

    pub fn snap_ala(&self) -> Snap {
        snap_ala(&self.ala)
    }

    /// Compare everything; on mismatch return a readable report.
    pub fn diff(&self) -> Option<String> {
        let a = self.snap_nyx();
        let b = self.snap_ala();
        if let Some(d) = diff_snaps(&a, &b, self.tolerate_stale_bg) {
            return Some(d);
        }
        if self.nyx_fx != self.ala_fx {
            return Some(format!(
                "effects differ:\n  nyx: {:?}\n  ala: {:?}",
                show_fx(&self.nyx_fx),
                show_fx(&self.ala_fx)
            ));
        }
        None
    }

    #[track_caller]
    pub fn assert_same(&self, context: &str) {
        if let Some(d) = self.diff() {
            panic!("{context}\n{d}");
        }
    }
}

fn show_fx(fx: &Effects) -> String {
    format!(
        "replies={:?} titles={:?} bells={} clipboard={:?}",
        String::from_utf8_lossy(&fx.replies),
        fx.titles,
        fx.bells,
        fx.clipboard
    )
}

/// The host theme colour for alacritty's colour-request index.
fn theme_color(t: &Terminal, i: usize) -> (u8, u8, u8) {
    let p = t.palette();
    let c = match i {
        0..=255 => p.indexed(i as u8),
        256 => p.foreground(),
        257 => p.background(),
        258 => p.dynamic(nyx_vt::DynamicColor::Cursor),
        _ => p.foreground(),
    };
    (c.r, c.g, c.b)
}

fn col_nyx(c: nyx_vt::Color) -> Col {
    match c.kind() {
        ColorKind::Default => Col::Default,
        ColorKind::Indexed(i) => Col::Idx(i),
        ColorKind::Rgb(c) => Col::Rgb(c.r, c.g, c.b),
    }
}

fn col_ala(c: AColor) -> Col {
    use alacritty_terminal::vte::ansi::NamedColor as N;
    match c {
        AColor::Named(n) if (n as usize) < 16 => Col::Idx(n as u8),
        AColor::Named(N::Foreground | N::Background) => Col::Default,
        AColor::Named(n) => Col::Other(n as usize),
        AColor::Indexed(i) => Col::Idx(i),
        AColor::Spec(c) => Col::Rgb(c.r, c.g, c.b),
    }
}

pub fn snap_nyx(t: &Terminal) -> Snap {
    let g = t.grid();
    let mut rows = Vec::new();
    for i in 0..g.history() + g.lines() {
        let row = g.row_logical(i);
        let cells = row
            .cells()
            .iter()
            .map(|c| {
                let e = row.extra(c);
                let f = c.flags;
                let mut flags = 0;
                for (nf, b) in [
                    (Flags::BOLD, fl::BOLD),
                    (Flags::DIM, fl::DIM),
                    (Flags::ITALIC, fl::ITALIC),
                    (Flags::INVERSE, fl::INVERSE),
                    (Flags::HIDDEN, fl::HIDDEN),
                    (Flags::STRIKE, fl::STRIKE),
                    (Flags::WIDE, fl::WIDE),
                    (Flags::WIDE_SPACER, fl::SPACER),
                    (Flags::LEADING_SPACER, fl::LEADING),
                ] {
                    if f.contains(nf) {
                        flags |= b;
                    }
                }
                flags |= match f.underline() {
                    UnderlineStyle::None => 0,
                    UnderlineStyle::Single => fl::UL,
                    UnderlineStyle::Double => fl::UL2,
                    UnderlineStyle::Curly => fl::CURL,
                    UnderlineStyle::Dotted => fl::DOT,
                    UnderlineStyle::Dashed => fl::DASH,
                };
                CellSnap {
                    ch: c.ch,
                    zw: e.map(|e| e.zerowidth.clone()).unwrap_or_default(),
                    fg: col_nyx(c.fg),
                    bg: col_nyx(c.bg),
                    flags,
                    ul: e.and_then(|e| e.underline_color).map(col_nyx),
                    link: e
                        .and_then(|e| e.hyperlink.as_ref())
                        .map(|h| (h.id.clone(), h.uri.clone())),
                }
            })
            .collect();
        rows.push((cells, row.is_wrapped()));
    }
    let cur = t.cursor();
    let modes = MODES
        .iter()
        .filter(|m| t.mode().contains(m.1))
        .map(|m| m.0)
        .collect();
    Snap {
        history: g.history(),
        rows,
        cursor: (cur.line, cur.col),
        pending_wrap: cur.pending_wrap,
        shape: match t.cursor().shape {
            CursorShape::Block => "block",
            CursorShape::Underline => "underline",
            CursorShape::Beam => "beam",
            CursorShape::HollowBlock => "hollow",
            CursorShape::Hidden => "hidden",
        },
        modes,
    }
}

pub fn snap_ala(t: &Term<Listener>) -> Snap {
    let g = t.grid();
    let history = g.history_size();
    let mut rows = Vec::new();
    for l in -(history as i32)..g.screen_lines() as i32 {
        let row = &g[Line(l)];
        let mut cells = Vec::new();
        let mut wrapped = false;
        for x in 0..g.columns() {
            let c = &row[Column(x)];
            let f = c.flags;
            if x == g.columns() - 1 && f.contains(AFlags::WRAPLINE) {
                wrapped = true;
            }
            let mut flags = 0;
            for (af, b) in [
                (AFlags::BOLD, fl::BOLD),
                (AFlags::DIM, fl::DIM),
                (AFlags::ITALIC, fl::ITALIC),
                (AFlags::INVERSE, fl::INVERSE),
                (AFlags::HIDDEN, fl::HIDDEN),
                (AFlags::STRIKEOUT, fl::STRIKE),
                (AFlags::WIDE_CHAR, fl::WIDE),
                (AFlags::WIDE_CHAR_SPACER, fl::SPACER),
                (AFlags::LEADING_WIDE_CHAR_SPACER, fl::LEADING),
                (AFlags::UNDERLINE, fl::UL),
                (AFlags::DOUBLE_UNDERLINE, fl::UL2),
                (AFlags::UNDERCURL, fl::CURL),
                (AFlags::DOTTED_UNDERLINE, fl::DOT),
                (AFlags::DASHED_UNDERLINE, fl::DASH),
            ] {
                if f.contains(af) {
                    flags |= b;
                }
            }
            cells.push(CellSnap {
                ch: c.c,
                zw: c.zerowidth().map(|z| z.to_vec()).unwrap_or_default(),
                fg: col_ala(c.fg),
                bg: col_ala(c.bg),
                flags,
                ul: c.underline_color().map(col_ala),
                link: c
                    .hyperlink()
                    .map(|h| (Some(h.id().to_string()), h.uri().to_string())),
            });
        }
        rows.push((cells, wrapped));
    }
    let cur = &g.cursor;
    let style = t.cursor_style();
    let shape = if !t.mode().contains(AMode::SHOW_CURSOR) {
        "hidden"
    } else {
        match style.shape {
            AShape::Block => "block",
            AShape::Underline => "underline",
            AShape::Beam => "beam",
            AShape::HollowBlock => "hollow",
            AShape::Hidden => "hidden",
        }
    };
    let modes = MODES
        .iter()
        .filter(|m| t.mode().contains(m.2))
        .map(|m| m.0)
        .collect();
    Snap {
        history,
        rows,
        cursor: (cur.point.line.0 as usize, cur.point.column.0),
        pending_wrap: cur.input_needs_wrap,
        shape,
        modes,
    }
}

fn row_text(r: &[CellSnap]) -> String {
    r.iter()
        .map(|c| c.ch)
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// Hyperlink ids: alacritty invents an id when the program gives none, so
/// only compare ids the program set.
fn same_link(a: &Option<(Option<String>, String)>, b: &Option<(Option<String>, String)>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some((ia, ua)), Some((ib, ub))) => ua == ub && (ia.is_none() || ia == ib),
        _ => false,
    }
}

/// `stale_bg`: alacritty 0.26 resets a row only up to its "occupied" mark
/// when the template has the same background as the row's last cell, and
/// reflow leaves that mark short, so blank cells of rows it reflowed can
/// keep an old background through later clears (IL, ED, scrolling). With
/// `stale_bg`, a blank cell in the default colours on the nyx-vt side
/// matches a blank cell with any background on the alacritty side.
fn same_cell(a: &CellSnap, b: &CellSnap, stale_bg: bool) -> bool {
    if stale_bg
        && a.ch == ' '
        && b.ch == ' '
        && a.flags == 0
        && b.flags == 0
        && a.zw.is_empty()
        && b.zw.is_empty()
        && a.fg == Col::Default
        && b.fg == Col::Default
        && a.bg == Col::Default
        && a.ul.is_none()
        && a.link.is_none()
    {
        return true;
    }
    // The spacer after a wide character is never drawn or copied: only its
    // flags matter. (alacritty can leave stale attributes on it.)
    if a.flags & fl::SPACER != 0 && b.flags & fl::SPACER != 0 {
        return a.flags == b.flags;
    }
    // A leading spacer (the empty cell left when a wide character moves to
    // the next row) holds no character; reflow re-creates them, and
    // alacritty keeps the attributes of some original ones. Only its
    // presence is compared.
    if a.flags & fl::LEADING != 0 && b.flags & fl::LEADING != 0 {
        return true;
    }
    a.ch == b.ch
        && a.zw == b.zw
        && a.fg == b.fg
        && a.bg == b.bg
        && a.flags == b.flags
        && a.ul == b.ul
        && same_link(&a.link, &b.link)
}

pub fn diff_snaps(a: &Snap, b: &Snap, stale_bg: bool) -> Option<String> {
    let mut out = String::new();
    if a.history != b.history || a.rows.len() != b.rows.len() {
        out += &format!(
            "history/rows differ: nyx {}+{} ala {}+{}\n",
            a.history,
            a.rows.len() - a.history,
            b.history,
            b.rows.len() - b.history
        );
    }
    // Compare aligned at the bottom of the screen.
    let n = a.rows.len().min(b.rows.len());
    let (oa, ob) = (a.rows.len() - n, b.rows.len() - n);
    for i in 0..n {
        let (ra, wa) = &a.rows[oa + i];
        let (rb, wb) = &b.rows[ob + i];
        let line = i as i64 - (n as i64 - (a.rows.len() - a.history) as i64);
        if ra.len() != rb.len() {
            out += &format!("line {line}: width {} vs {}\n", ra.len(), rb.len());
            break;
        }
        if let Some(x) = (0..ra.len()).find(|&x| !same_cell(&ra[x], &rb[x], stale_bg)) {
            out += &format!(
                "line {line} col {x}:\n  nyx {:?}\n  ala {:?}\n  nyx row: {:?}\n  ala row: {:?}\n",
                ra[x],
                rb[x],
                row_text(ra),
                row_text(rb)
            );
            break;
        }
        if wa != wb {
            out += &format!("line {line}: wrapped {wa} vs {wb}: {:?}\n", row_text(ra));
            break;
        }
    }
    if a.cursor != b.cursor || a.pending_wrap != b.pending_wrap {
        out += &format!(
            "cursor: nyx {:?} wrap={} ala {:?} wrap={}\n",
            a.cursor, a.pending_wrap, b.cursor, b.pending_wrap
        );
    }
    if a.shape != b.shape {
        out += &format!("cursor shape: nyx {} ala {}\n", a.shape, b.shape);
    }
    if a.modes != b.modes {
        out += &format!("modes: nyx {:?} ala {:?}\n", a.modes, b.modes);
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Small deterministic generator (xorshift64*).
#[derive(Clone)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// Sorted split points for `len` bytes.
pub fn random_splits(rng: &mut Rng, len: usize, max_splits: usize) -> Vec<usize> {
    if len < 2 {
        return Vec::new();
    }
    let n = rng.below(max_splits + 1);
    let mut v: Vec<usize> = (0..n).map(|_| 1 + rng.below(len - 1)).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Text dump of a snapshot for failure messages.
pub fn dump(s: &Snap) -> String {
    let mut out = String::new();
    for (i, (row, wrapped)) in s.rows.iter().enumerate() {
        let line = i as i64 - s.history as i64;
        let text: String = row
            .iter()
            .map(|c| {
                if c.flags & fl::SPACER != 0 {
                    '_'
                } else if c.flags & fl::LEADING != 0 {
                    '>'
                } else {
                    c.ch
                }
            })
            .collect();
        out += &format!("{line:>4} |{text}|{}\n", if *wrapped { " W" } else { "" });
    }
    out += &format!("cursor {:?} pending_wrap={}\n", s.cursor, s.pending_wrap);
    out
}

fn replace_all(buf: &mut Vec<u8>, from: &[u8], to: &[u8]) {
    let mut out = Vec::with_capacity(buf.len());
    let mut i = 0;
    while i < buf.len() {
        if buf[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(buf[i]);
            i += 1;
        }
    }
    *buf = out;
}

fn normalize_da(buf: &mut Vec<u8>) {
    replace_all(buf, b"\x1b[?62;22;52c", b"\x1b[?6c");
    let v: Vec<u32> = env!("CARGO_PKG_VERSION")
        .split('.')
        .map(|s| s.parse().unwrap())
        .collect();
    let nyx_da2 = format!("\x1b[>1;{};0c", v[0] * 10000 + v[1] * 100 + v[2]);
    // alacritty_terminal 0.26.0 encodes its own version the same way.
    replace_all(buf, nyx_da2.as_bytes(), b"\x1b[>0;2600;1c");
}

/// Rows with the background colour of each cell marked, for debugging.
pub fn dump_bg(s: &Snap) -> String {
    let mut out = String::new();
    for (i, (row, wrapped)) in s.rows.iter().enumerate() {
        let line = i as i64 - s.history as i64;
        let text: String = row
            .iter()
            .map(|c| {
                if c.bg != Col::Default {
                    '#'
                } else if c.ch == ' ' {
                    '.'
                } else {
                    c.ch
                }
            })
            .collect();
        out += &format!("{line:>4} |{text}|{}\n", if *wrapped { " W" } else { "" });
    }
    out
}
