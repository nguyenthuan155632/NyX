//! Bodies (`rich::Block`s) laid out in lines for a column of the panel:
//! text wrapped by an estimate of its width that errs wide (as
//! `markdown::wrap` does), so every line's height is known before it is
//! drawn and a line is never wider than the column. Boxes that span lines
//! (code, quotes, table cells) become each line's slice of them.
//!
//! The links and folds of a body are its stops, numbered in reading
//! order; a fold's state comes from the screen (`Opts::open`), by the
//! fold's number in the body (`rich::count_details` order).

use super::rich::{Align, Block, Inline, Item, count_details};
use crate::ui::git::rich::{CHECK_W, Cell, Chip, Frame, FrameKind, RichLine, Run, RunFont, chip_pad};
use crate::ui::git::{CardPart, Tone};

/// What a stop of a body does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Open a link: its target as written (`rich::Inline::link`).
    Link(String),
    /// Fold or unfold fold `n` of the body.
    Fold(usize),
}

/// A body laid out: its lines, and what each stop of their runs does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flow {
    pub lines: Vec<RichLine>,
    pub stops: Vec<Act>,
}

/// How to lay a body out: the column's width, the mono font's advance per
/// point, and whether fold `n` is open (given whether it starts open).
pub struct Opts<'a> {
    pub width: f32,
    pub mono: f32,
    pub open: &'a dyn Fn(usize, bool) -> bool,
}

/// Body text size and line height.
pub const TEXT: f32 = 13.0;
pub const LINE: f32 = 20.0;
/// Room between blocks, and between the items of a list.
const GAP: f32 = 8.0;
const ITEM_GAP: f32 = 3.0;
/// Code: its size, line height, and the room inside its box.
const CODE: f32 = 12.0;
const CODE_LINE: f32 = 18.0;
const CODE_PAD: f32 = 10.0;
/// Room inside a table's cell, sideways and over and under its text.
const CELL_PAD: f32 = 8.0;
const CELL_V: f32 = 4.0;
/// How far a quote's and a fold's content is in.
const QUOTE_IN: f32 = 14.0;
const FOLD_IN: f32 = 16.0;

/// Lay `blocks` out as `o` says.
pub fn lay_out(blocks: &[Block], o: &Opts) -> Flow {
    let mut l = Lay { o, lines: Vec::new(), stops: Vec::new(), open: Vec::new(), next: 0, folds: 0, marker: None, dim: 0, lists: 0 };
    let w = o.width.max(40.0);
    l.blocks(blocks, 0.0, w, false);
    Flow { lines: l.lines.into_iter().map(|(line, _)| line).collect(), stops: l.stops }
}

/// The look of a run before its text: what text is drawn in.
#[derive(Clone, Copy)]
struct Base {
    size: f32,
    bold: bool,
    tone: Tone,
}

const BODY: Base = Base { size: TEXT, bold: false, tone: Tone::Text };

/// A piece of a paragraph to place: a word or a chip, whether a space is
/// before it, and its estimated width.
struct Atom {
    run: Run,
    space: bool,
    brk: bool,
    w: f32,
}

struct Lay<'a, 'b> {
    o: &'a Opts<'b>,
    /// The lines, each with the ids of its frames (as its frames are).
    lines: Vec<(RichLine, Vec<u32>)>,
    stops: Vec<Act>,
    /// The boxes open: their id, place and kind.
    open: Vec<(u32, f32, f32, FrameKind)>,
    next: u32,
    /// Folds numbered so far.
    folds: usize,
    /// A list item's marker, waiting for the item's first line.
    marker: Option<Cell>,
    /// Inside a quote (not an alert): text is dim.
    dim: u32,
    /// Lists open around what is laid out.
    lists: usize,
}

impl Lay<'_, '_> {
    /// Width of `text` in `run`'s look, by estimate.
    fn est(&self, text: &str, run: &Run) -> f32 {
        // The interface font by its characters' measured advances
        // (`markdown::ui_width`); bold and medium a little wider.
        let ui = |k: f32| super::markdown::ui_width(text, run.size) * k;
        match run.font {
            RunFont::Mono => text.chars().map(|c| unicode_width::UnicodeWidthChar::width(c).unwrap_or(0)).sum::<usize>() as f32 * self.o.mono * run.size,
            RunFont::Bold => ui(1.08),
            RunFont::Medium => ui(1.04),
            RunFont::Ui => ui(1.0),
        }
    }

    fn width(&self, run: &Run) -> f32 {
        match run.chip {
            Chip::Check(_) => CHECK_W,
            c => self.est(&run.text, run) + 2.0 * chip_pad(c),
        }
    }

    /// Add a line `height` tall with `cells`, inside the boxes open.
    fn emit(&mut self, height: f32, mut cells: Vec<Cell>) {
        if let Some(m) = self.marker.take() {
            cells.insert(0, m);
        }
        let frames = self.open.iter().map(|&(_, x, w, kind)| Frame { x, w, part: CardPart::Middle, kind }).collect();
        let ids = self.open.iter().map(|f| f.0).collect();
        self.lines.push((RichLine { height, frames, cells }, ids));
    }

    /// Room `h` tall, the boxes open going on through it.
    fn gap(&mut self, h: f32) {
        if !self.lines.is_empty() {
            let frames = self.open.iter().map(|&(_, x, w, kind)| Frame { x, w, part: CardPart::Middle, kind }).collect();
            let ids = self.open.iter().map(|f| f.0).collect();
            self.lines.push((RichLine { height: h, frames, cells: Vec::new() }, ids));
        }
    }

    fn push_frame(&mut self, x: f32, w: f32, kind: FrameKind) -> u32 {
        let id = self.next;
        self.next += 1;
        self.open.push((id, x, w, kind));
        id
    }

    /// Close box `id`: its first line has its top, its last its bottom.
    fn pop_frame(&mut self, id: u32) {
        self.open.retain(|f| f.0 != id);
        let mut at: Vec<(usize, usize)> = Vec::new();
        for (i, (_, ids)) in self.lines.iter().enumerate().rev() {
            match ids.iter().position(|&x| x == id) {
                Some(k) => at.push((i, k)),
                None if !at.is_empty() => break,
                None => {}
            }
        }
        let n = at.len();
        for (j, (i, k)) in at.into_iter().rev().enumerate() {
            self.lines[i].0.frames[k].part = match (j == 0, j + 1 == n) {
                (true, true) => CardPart::Whole,
                (true, false) => CardPart::Top,
                (false, true) => CardPart::Bottom,
                _ => CardPart::Middle,
            };
        }
    }

    fn blocks(&mut self, bs: &[Block], x: f32, w: f32, tight: bool) {
        for (k, b) in bs.iter().enumerate() {
            if k > 0 {
                let g = match b {
                    Block::Heading(..) => 14.0,
                    _ if tight => 4.0,
                    _ => GAP,
                };
                self.gap(g);
            }
            self.block(b, x, w);
        }
    }

    fn block(&mut self, b: &Block, x: f32, w: f32) {
        match b {
            Block::Heading(level, inl) => {
                let size = match level {
                    1 => 20.0,
                    2 => 17.0,
                    3 => 15.0,
                    4 => 13.5,
                    5 => 13.0,
                    _ => 12.5,
                };
                let tone = if *level >= 6 { Tone::Dim } else { Tone::Text };
                self.para(inl, x, w, Base { size, bold: true, tone });
                if *level <= 2 {
                    let id = self.push_frame(x, w, FrameKind::Rule { bottom: false });
                    self.emit(9.0, Vec::new());
                    self.pop_frame(id);
                }
            }
            Block::Para(inl) => {
                let base = if self.dim > 0 { Base { tone: Tone::Dim, ..BODY } } else { BODY };
                self.para(inl, x, w, base);
            }
            Block::List { start, items } => self.list(*start, items, x, w),
            Block::Quote { alert, blocks } => {
                let tone = alert.map_or(Tone::Dim, |a| a.tone());
                let id = self.push_frame(x, w.min(3.0), FrameKind::Bar(tone));
                let (ix, iw) = (x + QUOTE_IN, (w - QUOTE_IN).max(20.0));
                if let Some(a) = alert {
                    let run = Run { text: a.title().into(), font: RunFont::Bold, size: TEXT, tone, ..Run::default() };
                    self.emit(LINE, vec![Cell { x: ix, w: iw, align: Align::Left, runs: vec![run] }]);
                    if !blocks.is_empty() {
                        self.gap(4.0);
                    }
                } else {
                    self.dim += 1;
                }
                self.blocks(blocks, ix, iw, false);
                if alert.is_none() {
                    self.dim -= 1;
                }
                self.pop_frame(id);
            }
            Block::Code { lang, text } => self.code(lang, text, x, w),
            Block::Table { align, head, rows } => self.table(align, head, rows, x, w),
            Block::Rule => {
                let id = self.push_frame(x, w, FrameKind::Rule { bottom: false });
                self.emit(17.0, Vec::new());
                self.pop_frame(id);
            }
            Block::Details { summary, open, blocks } => {
                let n = self.folds;
                self.folds += 1;
                let shown = (self.o.open)(n, *open);
                let stop = self.stops.len() as u32;
                self.stops.push(Act::Fold(n));
                let mark = Run { text: if shown { "▼".into() } else { "▶".into() }, size: 10.0, tone: Tone::Dim, stop: Some(stop), ..Run::default() };
                let mut atoms = vec![Atom { w: self.width(&mark) + 6.0, run: mark, space: false, brk: false }];
                let base = if self.dim > 0 { Base { tone: Tone::Dim, ..BODY } } else { BODY };
                for mut a in self.atoms(summary, base) {
                    a.run.stop = Some(stop);
                    a.run.underline = false;
                    if a.run.tone == Tone::Blue {
                        a.run.tone = base.tone;
                    }
                    atoms.push(a);
                }
                // The summary's own links are the fold's: they were given
                // stops of their own, which nothing shows now.
                self.stops.truncate(stop as usize + 1);
                if let Some(first) = atoms.get_mut(1) {
                    first.space = true;
                }
                self.place(atoms, x, w);
                if shown {
                    if !blocks.is_empty() {
                        self.gap(6.0);
                    }
                    self.blocks(blocks, x + FOLD_IN, (w - FOLD_IN).max(20.0), false);
                } else {
                    self.folds += count_details(blocks);
                }
            }
        }
    }

    fn para(&mut self, inl: &[Inline], x: f32, w: f32, base: Base) {
        let atoms = self.atoms(inl, base);
        self.place(atoms, x, w);
    }

    /// Wrap `atoms` to `w` and add their lines.
    fn place(&mut self, atoms: Vec<Atom>, x: f32, w: f32) {
        for runs in self.wrap(atoms, w) {
            let size = runs.iter().map(|r| r.size).fold(0.0, f32::max);
            let height = (size * 1.5).round().max(LINE);
            self.emit(height, vec![Cell { x, w, align: Align::Left, runs }]);
        }
    }

    /// `inl` as atoms in `base`'s look; each link a stop (its runs side
    /// by side one stop).
    fn atoms(&mut self, inl: &[Inline], base: Base) -> Vec<Atom> {
        let mut out = Vec::new();
        let mut last: Option<(String, u32)> = None;
        for i in inl {
            let stop = match i.link() {
                Some(l) => match &last {
                    Some((p, s)) if p == l => Some(*s),
                    _ => {
                        let s = self.stops.len() as u32;
                        self.stops.push(Act::Link(l.to_string()));
                        last = Some((l.to_string(), s));
                        Some(s)
                    }
                },
                None => {
                    last = None;
                    None
                }
            };
            let url = i.link().is_some_and(|l| !l.starts_with('@') && !l.starts_with('#'));
            match i {
                Inline::Break => out.push(Atom { run: Run::default(), space: false, brk: true, w: 0.0 }),
                Inline::Text { text, style, .. } => {
                    let small = style.small;
                    let size = if small { (base.size - 2.0).max(10.5) } else { base.size };
                    let font = if style.bold || base.bold { RunFont::Bold } else { RunFont::Ui };
                    let tone = if stop.is_some() {
                        Tone::Blue
                    } else if small {
                        Tone::Dim
                    } else if style.italic && base.tone == Tone::Text {
                        Tone::Text2
                    } else {
                        base.tone
                    };
                    let run = Run { text: String::new(), font, size, tone, underline: url, strike: style.strike, chip: Chip::None, stop };
                    // Spaces (tabs and newlines too) between words are one;
                    // a no-break space is a letter of its word.
                    let blank = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r');
                    let mut space = text.starts_with(blank);
                    for word in text.split(blank) {
                        if word.is_empty() {
                            space = true;
                            continue;
                        }
                        let r = Run { text: word.to_string(), ..run.clone() };
                        out.push(Atom { w: self.est(word, &r), run: r, space, brk: false });
                        space = true;
                    }
                    // A space after the last word, or text that is only a
                    // space (between a badge and a link), is before the next
                    // run: it is never lost where one element meets another.
                    if text.ends_with(blank) {
                        out.push(Atom { run: Run { text: String::new(), ..run }, space: true, brk: false, w: 0.0 });
                    }
                }
                Inline::Code { text, .. } => {
                    let r = Run { text: text.clone(), font: RunFont::Mono, size: (base.size * crate::ui::git::widgets::CODE_EM * 2.0).round() / 2.0, tone: if stop.is_some() { Tone::Blue } else { Tone::Text }, chip: Chip::Code, stop, ..Run::default() };
                    out.push(Atom { w: self.width(&r), run: r, space: false, brk: false });
                }
                Inline::Kbd(k) => {
                    let r = Run { text: k.clone(), font: RunFont::Mono, size: 11.0, tone: Tone::Text, chip: Chip::Kbd, stop, ..Run::default() };
                    out.push(Atom { w: self.width(&r), run: r, space: false, brk: false });
                }
                Inline::Pill { text, tone, .. } => {
                    let r = Run { text: text.clone(), font: RunFont::Medium, size: 11.0, tone: *tone, chip: Chip::Pill, stop, ..Run::default() };
                    out.push(Atom { w: self.width(&r), run: r, space: false, brk: false });
                }
                Inline::Image { alt, .. } => {
                    let r = Run { text: format!("🖼 {alt}"), font: RunFont::Ui, size: 12.0, tone: Tone::Text2, chip: Chip::Image, stop, ..Run::default() };
                    out.push(Atom { w: self.width(&r), run: r, space: false, brk: false });
                }
            }
        }
        // An empty atom only carried a space: drop those that lead nothing.
        let mut cleaned: Vec<Atom> = Vec::with_capacity(out.len());
        let mut pending = false;
        for a in out {
            if !a.brk && a.run.text.is_empty() && a.run.chip == Chip::None {
                pending = true;
                continue;
            }
            let space = a.space || pending;
            pending = false;
            cleaned.push(Atom { space, ..a });
        }
        cleaned
    }

    /// `atoms` in lines at most `max` wide: words where they fit, a word
    /// or a piece of code longer than a line cut in pieces that fit.
    fn wrap(&self, atoms: Vec<Atom>, max: f32) -> Vec<Vec<Run>> {
        let mut lines: Vec<(Vec<Run>, f32)> = vec![(Vec::new(), 0.0)];
        // Atoms with no space between them are one word: "(" and the code
        // after it, the code and the ")" or "," after it go to the next
        // line together, never one of them left at a line's end.
        let glued: Vec<f32> = (0..atoms.len())
            .map(|i| {
                let more = atoms[i + 1..].iter().take_while(|b| !b.space && !b.brk);
                let n = more.clone().count();
                if n == 0 { 0.0 } else { atoms[i].w + more.map(|b| b.w).sum::<f32>() }
            })
            .collect();
        for (i, a) in atoms.into_iter().enumerate() {
            if a.brk {
                lines.push((Vec::new(), 0.0));
                continue;
            }
            let word = glued[i];
            let used = lines.last().unwrap().1;
            if a.space && word > 0.0 && used > 0.0 && word <= max + 0.01 {
                let gap = self.est(" ", &Run { text: " ".into(), font: RunFont::Ui, size: a.run.size, ..Run::default() });
                if used + gap + word > max + 0.01 {
                    lines.push((Vec::new(), 0.0));
                }
            }
            // A space is the text's: a chip's (smaller) size is not the
            // space's beside it, the text's before it on the line is.
            let size = match a.run.chip {
                Chip::None => a.run.size,
                _ => lines.last().unwrap().0.iter().rev().find(|r| r.chip == Chip::None && !r.text.is_empty()).map_or(TEXT, |r| r.size),
            };
            let space_run = Run { text: " ".into(), font: RunFont::Ui, size, ..Run::default() };
            let sw = self.est(" ", &space_run);
            let used = lines.last().unwrap().1;
            let gap = if a.space && used > 0.0 { sw } else { 0.0 };
            if used + gap + a.w <= max + 0.01 {
                let line = lines.last_mut().unwrap();
                add(&mut line.0, a.run, (gap > 0.0).then_some(size));
                line.1 += gap + a.w;
                continue;
            }
            if used > 0.0 && a.w <= max + 0.01 {
                lines.push((vec![a.run], a.w));
                continue;
            }
            // Longer than a line.
            match a.run.chip {
                Chip::None | Chip::Code => {
                    let pad = 2.0 * chip_pad(a.run.chip);
                    let mut rest: &str = &a.run.text;
                    let mut first = true;
                    while !rest.is_empty() {
                        let used = if first { lines.last().unwrap().1 } else { 0.0 };
                        let gap = if first && a.space && used > 0.0 { sw } else { 0.0 };
                        let room = max - used - gap - pad;
                        let mut cut = 0;
                        let mut cw = 0.0;
                        for (i, c) in rest.char_indices() {
                            let w = self.est(&rest[i..i + c.len_utf8()], &a.run);
                            if cw + w > room && cut > 0 {
                                break;
                            }
                            if cw + w > room && used > 0.0 {
                                break;
                            }
                            cw += w;
                            cut = i + c.len_utf8();
                        }
                        if cut == 0 {
                            // Nothing fits after what is on the line.
                            lines.push((Vec::new(), 0.0));
                            first = false;
                            continue;
                        }
                        let line = lines.last_mut().unwrap();
                        add(&mut line.0, Run { text: rest[..cut].to_string(), ..a.run.clone() }, (gap > 0.0).then_some(size));
                        line.1 += gap + cw + pad;
                        rest = &rest[cut..];
                        first = false;
                        if !rest.is_empty() {
                            lines.push((Vec::new(), 0.0));
                        }
                    }
                }
                // A pill or a chip: alone on its line, cut when drawn.
                _ => {
                    if used > 0.0 {
                        lines.push((Vec::new(), 0.0));
                    }
                    let line = lines.last_mut().unwrap();
                    line.0.push(a.run);
                    line.1 = max;
                }
            }
        }
        let mut out: Vec<Vec<Run>> = lines.into_iter().map(|(r, _)| r).collect();
        while out.last().is_some_and(Vec::is_empty) {
            out.pop();
        }
        out
    }

    /// A code block: a box, its language over its lines, lines longer
    /// than the box cut where it ends. A suggested change is a diff's
    /// added lines under "Suggested change"; a diff's lines are in the
    /// colours of what they are.
    fn code(&mut self, lang: &str, text: &str, x: f32, w: f32) {
        let suggestion = lang == "suggestion";
        let id = self.push_frame(x, w, FrameKind::Code);
        let (ix, iw) = (x + CODE_PAD, (w - 2.0 * CODE_PAD).max(10.0));
        let label = if suggestion { "Suggested change" } else { lang };
        if label.is_empty() {
            self.emit(6.0, Vec::new());
        } else {
            let run = Run { text: label.into(), font: if suggestion { RunFont::Medium } else { RunFont::Mono }, size: 11.0, tone: Tone::Dim, ..Run::default() };
            let cell = Cell { x: ix, w: iw, align: Align::Left, runs: self.wrap(vec![Atom { w: self.width(&run), run, space: false, brk: false }], iw).into_iter().next().unwrap_or_default() };
            self.emit(22.0, vec![cell]);
        }
        let added = suggestion.then(|| self.push_frame(x + 1.0, (w - 2.0).max(0.0), FrameKind::Added));
        let base = Run { font: RunFont::Mono, size: CODE, ..Run::default() };
        let col = (self.o.mono * CODE).max(0.1);
        for line in text.split('\n') {
            let tone = match (lang, line.chars().next()) {
                ("diff", Some('+')) => Tone::Mint,
                ("diff", Some('-')) => Tone::Danger,
                ("diff", Some('@')) => Tone::Purple,
                _ if suggestion => Tone::Mint,
                _ => Tone::Text,
            };
            if line.is_empty() {
                self.emit(CODE_LINE, Vec::new());
                continue;
            }
            // Cut by columns: the mono font's every character is as wide.
            let mut piece = String::new();
            let mut cols = 0usize;
            let max = ((iw / col).floor() as usize).max(1);
            let mut pieces = Vec::new();
            for c in line.chars() {
                let n = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
                if cols + n > max && !piece.is_empty() {
                    pieces.push(std::mem::take(&mut piece));
                    cols = 0;
                }
                piece.push(c);
                cols += n;
            }
            pieces.push(piece);
            for p in pieces {
                let run = Run { text: p, tone, ..base.clone() };
                self.emit(CODE_LINE, vec![Cell { x: ix, w: iw, align: Align::Left, runs: vec![run] }]);
            }
        }
        if let Some(a) = added {
            self.pop_frame(a);
        }
        self.emit(6.0, Vec::new());
        self.pop_frame(id);
    }

    /// A table: columns as wide as their cells, or, when that is too wide,
    /// shared out by what they hold; cells wrap; the header is bold and
    /// shaded, and so is every other row.
    fn table(&mut self, align: &[Align], head: &[Vec<Inline>], rows: &[Vec<Vec<Inline>>], x: f32, w: f32) {
        let n = align.len().max(head.len()).max(1);
        let pad = 2.0 * CELL_PAD;
        let bold = Base { bold: true, ..BODY };
        // What each cell needs on one line, and its longest word.
        let mut natural = vec![0.0f32; n];
        let mut least = vec![0.0f32; n];
        let all = std::iter::once((head, bold)).chain(rows.iter().map(|r| (r.as_slice(), BODY)));
        for (row, base) in all {
            for (c, inl) in row.iter().enumerate().take(n) {
                let mark = self.stops.len();
                let atoms = self.atoms(inl, base);
                self.stops.truncate(mark);
                let mut line = 0.0f32;
                for a in &atoms {
                    if a.brk {
                        natural[c] = natural[c].max(line);
                        line = 0.0;
                        continue;
                    }
                    line += a.w + if a.space { 4.0 } else { 0.0 };
                    least[c] = least[c].max(a.w.min(w / n as f32));
                }
                natural[c] = natural[c].max(line);
            }
        }
        let natural: Vec<f32> = natural.iter().map(|v| v + pad + 1.0).collect();
        let least: Vec<f32> = least.iter().map(|v| (v + pad + 1.0).max(36.0)).collect();
        let widths: Vec<f32> = if natural.iter().sum::<f32>() <= w {
            natural
        } else {
            let sum: f32 = least.iter().sum();
            let base: Vec<f32> = if sum > w { least.iter().map(|v| v * w / sum).collect() } else { least.clone() };
            let left = (w - base.iter().sum::<f32>()).max(0.0);
            let want: Vec<f32> = natural.iter().zip(&base).map(|(a, b)| (a - b).max(0.0)).collect();
            let total: f32 = want.iter().sum();
            base.iter().zip(&want).map(|(b, v)| if total > 0.0 { b + left * v / total } else { *b }).collect()
        };
        let mut xs = Vec::with_capacity(n);
        let mut at = x;
        for wd in &widths {
            xs.push(at);
            at += wd;
        }
        let count = rows.len() + 1;
        for (r, row) in std::iter::once(head).chain(rows.iter().map(Vec::as_slice)).enumerate() {
            let base = if r == 0 { bold } else { BODY };
            let shade = r == 0 || r % 2 == 0;
            let last = r + 1 == count;
            let cells: Vec<Vec<Vec<Run>>> = (0..n)
                .map(|c| {
                    let inl = row.get(c).map(Vec::as_slice).unwrap_or(&[]);
                    let atoms = self.atoms(inl, base);
                    self.wrap(atoms, (widths[c] - pad).max(8.0))
                })
                .collect();
            let lines = cells.iter().map(Vec::len).max().unwrap_or(0).max(1);
            let ids: Vec<u32> = (0..n).map(|c| self.push_frame(xs[c], widths[c], FrameKind::Cell { right: c + 1 == n, bottom: last, shade })).collect();
            self.emit(CELL_V, Vec::new());
            for k in 0..lines {
                let line: Vec<Cell> = (0..n)
                    .map(|c| Cell { x: xs[c] + CELL_PAD, w: (widths[c] - pad).max(8.0), align: align.get(c).copied().unwrap_or_default(), runs: cells[c].get(k).cloned().unwrap_or_default() })
                    .collect();
                self.emit(LINE, line);
            }
            self.emit(CELL_V, Vec::new());
            for id in ids {
                self.pop_frame(id);
            }
        }
    }

    fn list(&mut self, start: Option<u64>, items: &[Item], x: f32, w: f32) {
        let numbered = start.is_some();
        let last = start.unwrap_or(1) + items.len().saturating_sub(1) as u64;
        let num_w = self.est(&format!("{last}."), &Run { size: TEXT, ..Run::default() });
        let indent = if numbered { (num_w + 8.0).max(20.0) } else { 18.0 };
        let bullet = match self.lists {
            0 => "•",
            1 => "◦",
            _ => "▪",
        };
        for (k, item) in items.iter().enumerate() {
            if k > 0 {
                self.gap(ITEM_GAP);
            }
            let (runs, ind) = match item.task {
                Some(done) => (vec![Run { chip: Chip::Check(done), size: TEXT, ..Run::default() }], indent.max(CHECK_W + 4.0)),
                None if numbered => (vec![Run { text: format!("{}.", start.unwrap_or(1) + k as u64), size: TEXT, tone: Tone::Text2, ..Run::default() }], indent),
                None => (vec![Run { text: bullet.into(), size: TEXT, tone: Tone::Dim, ..Run::default() }], indent),
            };
            let ind = ind.min(w / 2.0);
            // A number or a bullet ends just before the item's text, as a
            // browser places a list's marker; a task's box stays at the left.
            let align = if item.task.is_none() { Align::Right } else { Align::Left };
            let mw = if align == Align::Right { ind - 6.0 } else { ind };
            self.marker = Some(Cell { x, w: mw.max(1.0), align, runs });
            self.lists += 1;
            self.blocks(&item.blocks, x + ind, (w - ind).max(20.0), true);
            self.lists -= 1;
            if self.marker.is_some() {
                self.emit(LINE, Vec::new());
            }
        }
    }
}

/// Add `run` to a line, after a space (of that size) when `space`: joined
/// to the run before when they look alike, a space outside a chip and a
/// link (never under a link's underline).
fn add(line: &mut Vec<Run>, mut run: Run, space: Option<f32>) {
    let size = space.unwrap_or(run.size);
    let space = space.is_some();
    let alike = |a: &Run, b: &Run| a.font == b.font && a.size == b.size && a.tone == b.tone && a.underline == b.underline && a.strike == b.strike && a.stop == b.stop;
    if let Some(last) = line.last_mut()
        && last.chip == Chip::None
        && run.chip == Chip::None
        && alike(last, &run)
    {
        if space {
            last.text.push(' ');
        }
        last.text.push_str(&run.text);
        return;
    }
    if space {
        match line.last_mut() {
            Some(last) if last.chip == Chip::None && last.stop.is_none() && !last.underline && !last.strike => last.text.push(' '),
            _ if run.chip == Chip::None && run.stop.is_none() && !run.underline && !run.strike => run.text.insert(0, ' '),
            _ => line.push(Run { text: " ".into(), size, ..Run::default() }),
        }
    }
    line.push(run);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitpanel::rich::{self, tests::COPILOT};
    use crate::ui::git::rich::FrameKind;

    const MONO: f32 = 0.6;

    fn lay(md: &str, width: f32, open: &dyn Fn(usize, bool) -> bool) -> Flow {
        lay_out(&rich::parse(md), &Opts { width, mono: MONO, open })
    }

    fn as_written(_: usize, start: bool) -> bool {
        start
    }

    /// No line, box or cell goes past the column; the runs of a cell fit
    /// in it (a pill or chip too long for any line has one to itself).
    fn fits(f: &Flow, width: f32) {
        let o = Opts { width, mono: MONO, open: &as_written };
        let probe = Lay { o: &o, lines: Vec::new(), stops: Vec::new(), open: Vec::new(), next: 0, folds: 0, marker: None, dim: 0, lists: 0 };
        for l in &f.lines {
            for fr in &l.frames {
                assert!(fr.x >= 0.0 && fr.x + fr.w <= width + 0.5, "box past {width}: {fr:?} in {:?}", l.text());
            }
            for c in &l.cells {
                assert!(c.x >= -0.5 && c.x + c.w <= width + 0.5, "cell past {width}: {:?}", l.text());
                let used: f32 = c.runs.iter().map(|r| probe.width(r)).sum();
                let alone = c.runs.iter().filter(|r| !r.text.trim().is_empty()).count() == 1;
                assert!(used <= c.w + 0.5 || alone, "{used} in a cell {} wide at {width}: {:?}", c.w, l.text());
            }
        }
    }

    const TABLE: &str = "| File | What changed | Risk |\n|:--|:--|--:|\n| `src/gitpanel/pull.rs` | Renders comment bodies the way GitHub does, folds and all, with links that open in the panel | high |\n| `src/ui/git/rich.rs` | Draws the lines | low |\n";

    const MIXED: &str = "# Title\n\nSome **bold**, _italic_, ~~gone~~ and `code` with a [link](https://example.com/a/very/long/path/that/goes/on/and/on) and @someone and #12.\n\n> [!WARNING]\n> Careful with this one, it is a long sentence that will need to wrap at narrow widths.\n\n```rust\nfn main() { println!(\"a line long enough to be cut at five hundred and twenty points wide, surely\"); }\n```\n\n- one\n  - nested item that is long enough to wrap somewhere around the right edge of the column\n- [x] done\n\n---\n\naverylongwordwithoutanyspacesthatcannotbreakanywhereatallbutmuststillfitinsidethecolumnwidth\n";

    #[test]
    fn nothing_goes_past_the_column() {
        for width in [520.0, 640.0, 1100.0] {
            for md in [COPILOT, TABLE, MIXED] {
                fits(&lay(md, width, &as_written), width);
            }
        }
    }

    /// With the font's characters measured one by one (narrow i and l,
    /// wide m and W), a paragraph wraps where its last word still fits:
    /// at a box's inner width at 640 and 520 points, each line fits, and
    /// the next line's first word would not have.
    #[test]
    fn a_paragraph_wraps_at_the_last_word_that_fits() {
        let table: Vec<f32> = (0x20u8..=0x7E)
            .map(|b| match b {
                b'i' | b'l' | b'j' | b'.' | b',' | b'\'' | b'I' => 0.24,
                b'm' | b'w' | b'M' | b'W' => 0.86,
                b' ' => 0.27,
                _ => 0.52,
            })
            .collect();
        crate::gitpanel::markdown::set_ui_advances(table);
        let md = "Will it fill the line? Illegible little lines in this illustrated list will wrap well, while MMMM and WWWW make it wide; a long sentence with simple, little words still has to fill each line until the last word that fits in it.";
        // A box's inner width in the docked panel at 640 and 520 points.
        for panel in [640.0f32, 520.0] {
            let width = panel - 56.0 - 2.0 * 14.0 - crate::ui::git::pr::RAIL_W - 2.0 * crate::ui::git::cards::CARD_PAD;
            let f = lay(md, width, &as_written);
            let lines: Vec<String> = f.lines.iter().map(|l| l.text()).filter(|t| !t.trim().is_empty()).collect();
            assert!(lines.len() >= 2, "{panel}: {lines:?}");
            let w = |t: &str| crate::gitpanel::markdown::ui_width(t, TEXT);
            for pair in lines.windows(2) {
                let (line, next) = (pair[0].trim_end(), pair[1].trim_start());
                assert!(w(line) <= width + 0.5, "{panel}: \"{line}\" is {} wide in {width}", w(line));
                let first = next.split(' ').next().unwrap_or_default();
                assert!(w(&format!("{line} {first}")) > width, "{panel}: \"{first}\" would still fit after \"{line}\" ({} of {width})", w(line));
            }
        }
        crate::gitpanel::markdown::set_ui_advances(Vec::new());
    }

    #[test]
    fn table_columns_share_the_width() {
        for width in [520.0, 640.0] {
            let f = lay(TABLE, width, &as_written);
            let rows: Vec<&RichLine> = f.lines.iter().filter(|l| l.frames.iter().any(|fr| matches!(fr.kind, FrameKind::Cell { .. }))).collect();
            assert!(!rows.is_empty());
            for l in rows {
                let sum: f32 = l.frames.iter().filter(|fr| matches!(fr.kind, FrameKind::Cell { .. })).map(|fr| fr.w).sum();
                assert!(sum <= width + 0.5, "columns {sum} wide at {width}");
            }
            // The long cell wraps rather than widening the table.
            assert!(f.lines.iter().filter(|l| l.text().contains("Renders") || l.text().contains("panel")).count() >= 1);
        }
        let narrow = lay(TABLE, 520.0, &as_written).lines.len();
        let wide = lay(TABLE, 1100.0, &as_written).lines.len();
        assert!(narrow > wide, "the long cell wraps at 520 ({narrow} lines) and not at 1100 ({wide})");
    }

    #[test]
    fn folding_changes_the_height_and_keeps_the_stops() {
        let height = |f: &Flow| f.lines.iter().map(|l| l.height).sum::<f32>();
        for width in [520.0, 640.0] {
            let open = lay(COPILOT, width, &as_written);
            let shut = lay(COPILOT, width, &|n, start| if n == 0 { false } else { start });
            let both = lay(COPILOT, width, &|_, _| true);
            assert!(height(&shut) < height(&open), "closing the first fold makes it shorter");
            assert!(height(&both) > height(&open), "opening the second makes it taller");
            // The folds are stops, in reading order, whatever is open.
            let folds = |f: &Flow| f.stops.iter().filter_map(|s| if let Act::Fold(n) = s { Some(*n) } else { None }).collect::<Vec<_>>();
            assert_eq!(folds(&open), vec![0, 1]);
            assert_eq!(folds(&shut), vec![0, 1]);
            assert_eq!(folds(&both), vec![0, 1]);
            // Open, the first fold has its eight links; shut, none of them.
            let links = |f: &Flow| f.stops.iter().filter(|s| matches!(s, Act::Link(_))).count();
            assert_eq!(links(&open), 8);
            assert_eq!(links(&shut), 0);
            assert_eq!(links(&both), 10);
            fits(&open, width);
            fits(&both, width);
        }
    }

    /// Copilot's severity badge starts where the item's text starts, with
    /// one space, not underlined, between it and its link; the bullet ends
    /// just before the text.
    #[test]
    fn a_badge_is_one_space_from_its_link() {
        let o = Opts { width: 640.0, mono: MONO, open: &as_written };
        let probe = Lay { o: &o, lines: Vec::new(), stops: Vec::new(), open: Vec::new(), next: 0, folds: 0, marker: None, dim: 0, lists: 0 };
        let f = lay(COPILOT, 640.0, &as_written);
        let items: Vec<&RichLine> = f.lines.iter().filter(|l| l.runs().any(|r| r.chip == Chip::Pill)).collect();
        assert_eq!(items.len(), 8, "the open fold's eight items");
        let space = probe.est(" ", &Run { size: TEXT, ..Run::default() });
        for l in items {
            let [marker, cell] = &l.cells[..] else { panic!("{:?}", l.cells) };
            assert_eq!(marker.runs[0].text, "•");
            assert_eq!(marker.align, Align::Right);
            assert!(marker.x + marker.w <= cell.x - 4.0, "the bullet ends before the text");
            // The pill is the first run: it starts at the text's left.
            assert_eq!(cell.runs[0].chip, Chip::Pill, "{:?}", cell.runs);
            let link = cell.runs.iter().position(|r| r.stop.is_some()).unwrap();
            let between = &cell.runs[1..link];
            let gap: f32 = between.iter().map(|r| probe.width(r)).sum();
            assert!((gap - space).abs() <= 0.5, "{gap} between the badge and the link, a space is {space}: {:?}", cell.runs);
            assert!(between.iter().all(|r| !r.underline && r.stop.is_none()));
            // No link's underline goes under a space.
            for r in cell.runs.iter().filter(|r| r.underline) {
                assert!(!r.text.starts_with(' ') && !r.text.ends_with(' '), "{:?}", r.text);
            }
        }
    }

    /// Where inline elements meet, the space written is one space, never
    /// lost and never added; a line starts with no space.
    #[test]
    fn inline_elements_keep_their_spaces() {
        let o = Opts { width: 1100.0, mono: MONO, open: &as_written };
        let probe = Lay { o: &o, lines: Vec::new(), stops: Vec::new(), open: Vec::new(), next: 0, folds: 0, marker: None, dim: 0, lists: 0 };
        let md = "x <picture><img src=\"h.png\" alt=\"High severity\"></picture>  [l](https://e.com) <code>c</code> <kbd>K</kbd> ![shot](s.png) <picture><img src=\"m.png\" alt=\"Medium severity\"></picture> y";
        let f = lay(md, 1100.0, &as_written);
        let [line] = &f.lines[..] else { panic!("{:?}", f.lines) };
        let runs = &line.cells[0].runs;
        assert!(!runs[0].text.starts_with(' '));
        // Between each two elements (chips and the link), one space.
        let solid: Vec<usize> = runs.iter().enumerate().filter(|(_, r)| r.chip != Chip::None || r.stop.is_some()).map(|(i, _)| i).collect();
        assert_eq!(solid.len(), 6, "{runs:?}");
        let space = probe.est(" ", &Run { size: TEXT, ..Run::default() });
        for w in solid.windows(2) {
            let between = &runs[w[0] + 1..w[1]];
            let gap: f32 = between.iter().map(|r| probe.width(r)).sum();
            assert!((gap - space).abs() <= 0.5, "{gap} between {:?} and {:?}", runs[w[0]].text, runs[w[1]].text);
        }
        // Before the first and after the last: a space joined to the text.
        assert_eq!(runs[solid[0] - 1].text, "x ");
        assert_eq!(runs[solid[5] + 1].text, " y");
    }

    /// An opening bracket stays with the code after it, a closing one
    /// and a comma with the code before it: none is left alone at a
    /// line's end or start, at any width.
    #[test]
    fn punctuation_stays_with_its_code() {
        let md = "Runs the whole suite of the workspace and then the narrow ones (`cargo test --workspace --all-targets`), so it is slow.";
        for width in (320..=520).step_by(4) {
            let f = lay(md, width as f32, &as_written);
            let lines: Vec<String> = f.lines.iter().map(|l| l.text()).collect();
            for (k, l) in lines.iter().enumerate() {
                assert!(!l.trim_end().ends_with('('), "{width}: \"(\" alone at the end of {l:?} in {lines:?}");
                if k > 0 {
                    assert!(!l.trim_start().starts_with(')') && !l.trim_start().starts_with(','), "{width}: {l:?} starts with what closes the line before, in {lines:?}");
                }
            }
        }
    }

    #[test]
    fn every_stop_is_on_a_line() {
        let f = lay(MIXED, 520.0, &as_written);
        for k in 0..f.stops.len() as u32 {
            assert!(f.lines.iter().any(|l| l.runs().any(|r| r.stop == Some(k))), "stop {k} drawn");
        }
        assert!(f.lines.iter().all(|l| l.height > 0.0));
    }

    /// The renderer reads nothing and fetches nothing: images are never
    /// loaded, links only open when followed.
    #[test]
    fn the_renderer_does_no_io() {
        let sources = [include_str!("rich.rs"), include_str!("flow.rs"), include_str!("../ui/git/rich.rs")];
        for src in sources {
            let code = src.split("#[cfg(test)]").next().unwrap_or(src);
            for word in ["std::fs", "std::net", "std::process", "std::io", "reqwest", "ureq", "Command::", "File::", "TcpStream", "spawn("] {
                assert!(!code.contains(word), "{word} in the renderer");
            }
        }
    }
}
