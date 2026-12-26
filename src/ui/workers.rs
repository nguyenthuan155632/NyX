//! The browser workers of a window's runs: the chip in the title bar with how
//! many stand how, and the list it opens, with a row for each task and buttons
//! for what can be done with the lit one.

use super::tabbar::robot_icon;
use super::*;
use crate::browsing::Engine;
use crate::sidebar_menu::Row as _;
use crate::swarm::{Counts, Outcome, Pauser, RunView, Stands, WorkerView};
use crate::swarmlist::{self, Deed, List, Lit, Row};

pub struct WorkersView<'a> {
    pub counts: Counts,
    /// The queue of a run is paused.
    pub paused: bool,
    /// While it is open.
    pub list: Option<WorkersList<'a>>,
}

pub struct WorkersList<'a> {
    pub runs: &'a [&'a RunView],
    pub list: &'a List,
    /// What the tab is called that the person can go back to.
    pub back: Option<&'a str>,
}

// Design sizes, CSS px.
const LIST_W: f32 = 640.0;
/// Between the list's edges and what is in it.
const PAD: f32 = 16.0;
const HEAD_H: f32 = 36.0;
const NOTE_H: f32 = 56.0;
const BUTTON_H: f32 = 26.0;
const BUTTON_GAP: f32 = 6.0;
const BAR_PAD: f32 = 10.0;
/// The buttons' bar without them: its edges, and the line that says whose they are.
const FOOT_H: f32 = 2.0 * BAR_PAD + 20.0;
/// What a window as small as they get leaves the list, over the status bar too.
const LEAST: f32 = 190.0;
const PANEL: Rgba = rgb(0x121726, 0.96);
const NONE_YET: &str = "No browser workers. A program in a terminal starts them with nyx web swarm start.";

// The chip ------------------------------------------------------------------

/// The chip of the title bar: a robot, then a dot and a number for each way that
/// tasks stand in now, the most urgent first.
pub(super) struct Chip {
    pub(super) rect: Rect,
    word: &'static str,
    /// Where each dot and its number start, from the chip's left edge.
    counts: Vec<(f32, Rgba, String)>,
    /// The same for the mark of a paused queue.
    paused: Option<f32>,
    lit: bool,
}

const DOT: f32 = 7.0;

impl Chip {
    /// Left of `next`.
    pub(super) fn new(ui: &mut Ui, next: Rect, of: &WorkersView, words: bool) -> Chip {
        let s = ui.s;
        let size = CHIP_SIZE * s;
        let word = if words { chip_word(Action::ToggleSwarm) } else { "" };
        let mut x = 10.0 * s + 14.0 * s;
        if !word.is_empty() {
            x += 6.0 * s + ui.width(word, Font::UiMedium, size);
        }
        // Those that wait for the person have a slot too, and are said once.
        let n = of.counts;
        let shown = [(n.asking, ORANGE), (n.active - n.asking, MINT), (n.queued, MUTED), (n.failed, RED)];
        let mut counts = Vec::new();
        for (n, ink) in shown.into_iter().filter(|(n, _)| *n > 0) {
            x += 8.0 * s;
            let text = thousands(n);
            let w = ui.width(&text, Font::UiMedium, size);
            counts.push((x, ink, text));
            x += (DOT + 4.0) * s + w;
        }
        let paused = of.paused.then_some(x + 8.0 * s);
        if of.paused {
            x += 8.0 * s + 7.0 * s;
        }
        let w = x + 10.0 * s;
        Chip { rect: Rect::new(next.x - 6.0 * s - w, next.y, w, next.h), word, counts, paused, lit: of.list.is_some() }
    }

    pub(super) fn draw(&self, ui: &mut Ui) {
        let (s, r) = (ui.s, self.rect);
        let hover = ui.hover == Hit::SwarmButton;
        let asks = self.counts.first().is_some_and(|(_, ink, _)| *ink == ORANGE);
        let (fill, ink) = match (self.lit, hover) {
            (true, _) => (mint(if hover { 0.22 } else { 0.16 }), MINT),
            (false, true) => (white(0.12), BRIGHT),
            (false, false) => (white(0.08), CHIP),
        };
        // An orange edge: somebody waits.
        if asks {
            framed(&mut ui.under, r, 8.0 * s, fill, ORANGE, ui.hair);
        } else {
            quad(&mut ui.under, r, 8.0 * s, fill);
        }
        let (cy, size) = (r.y + r.h / 2.0, CHIP_SIZE * s);
        robot_icon(&mut ui.under, r.x + 10.0 * s, cy, 14.0 * s, ink);
        if !self.word.is_empty() {
            label(&mut ui.under, r.x + 30.0 * s, cy, self.word, (Font::UiMedium, size, ink), None);
        }
        for (x, dot, text) in &self.counts {
            let x = r.x + x;
            quad(&mut ui.under, Rect::new(x, cy - DOT * s / 2.0, DOT * s, DOT * s), DOT * s / 2.0, *dot);
            label(&mut ui.under, x + (DOT + 4.0) * s, cy, text.as_str(), (Font::UiMedium, size, BRIGHT), None);
        }
        if let Some(x) = self.paused {
            pause_icon(&mut ui.under, r.x + x, cy, s, ORANGE);
        }
        ui.hits.push((r, Hit::SwarmButton));
    }
}

/// Two bars, 7 wide from `x`.
fn pause_icon(out: &mut Vec<Prim>, x: f32, cy: f32, s: f32, c: Rgba) {
    for dx in [0.0, 4.5] {
        quad(out, Rect::new(x + dx * s, cy - 4.5 * s, 2.5 * s, 9.0 * s), 1.0 * s, c);
    }
}

// The list ------------------------------------------------------------------

/// Draws the list under the title bar. Where it is, and how high its rows may be
/// together, in points: the rest scrolls.
pub(super) fn list(ui: &mut Ui, st: &UiState, of: &WorkersList) -> (Rect, f32) {
    let (s, hair) = (ui.s, ui.hair);
    let w = (LIST_W * s).min(st.width - 16.0 * s).max(0.0);
    let x = (st.width - 14.0 * s - w).max(0.0);
    let inner = Rect::new(x + PAD * s, 0.0, (w - 2.0 * PAD * s).max(0.0), 0.0);
    let deeds = of.list.deeds(of.runs, of.back.is_some());
    let mut buttons = place_buttons(ui, &deeds, of.back, inner.w);
    let chosen = of.list.chosen(of.runs);
    let area = (content_rect(st.width, st.height, s).h / s - 12.0).max((st.height / s - TITLE_H - 14.0).min(LEAST));
    // One row always has room, so the last lines of buttons may not: their keys
    // work all the same.
    let line_h = BUTTON_H + BUTTON_GAP;
    let most = ((area - HEAD_H - 8.0 - swarmlist::TASK_H - FOOT_H + BUTTON_GAP) / line_h).max(1.0) as usize;
    buttons.retain(|b| b.line < most);
    let lines = buttons.last().map_or(0, |b| b.line + 1);
    let bar_h = if lines == 0 { 0.0 } else { FOOT_H + lines as f32 * line_h - BUTTON_GAP };

    let rows = swarmlist::rows(of.runs);
    let all: f32 = rows.iter().map(|row| row.height()).sum();
    let room = (area - HEAD_H - bar_h - 8.0).max(swarmlist::TASK_H);
    let body = if rows.is_empty() { NOTE_H } else { all.min(room) + 8.0 };
    let panel = Rect::new(x, TITLE_H * s + 6.0 * s, w, (HEAD_H + body + bar_h) * s);
    framed(&mut ui.over, panel, 14.0 * s, PANEL, white(0.16), hair);
    ui.hits.push((panel, Hit::Swarm));

    let (top, end) = of.list.shown(&rows, room);
    head(ui, of, inner, panel.y + HEAD_H * s / 2.0, (top, rows.len() - end));
    let mut y = panel.y + HEAD_H * s;
    quad(&mut ui.over, Rect::new(panel.x, y - hair, panel.w, hair), 0.0, white(0.09));
    if rows.is_empty() {
        let text = ellipsize(ui, NONE_YET, Font::Ui, 12.5 * s, inner.w);
        label(&mut ui.over, inner.x, y + NOTE_H * s / 2.0, text, (Font::Ui, 12.5 * s, MUTED), Some(inner.w));
    }
    y += 4.0 * s;
    for row in &rows[top..end] {
        let r = Rect::new(panel.x + 6.0 * s, y, (panel.w - 12.0 * s).max(0.0), row.height() * s);
        y += r.h;
        draw_row(ui, of, *row, r, of.list.is_lit(row.lit, &rows));
    }

    if lines > 0 {
        let mut y = panel.y + panel.h - bar_h * s;
        quad(&mut ui.over, Rect::new(panel.x, y, panel.w, hair), 0.0, white(0.09));
        y += BAR_PAD * s;
        // To whom the buttons do it: the lit row may be out of sight.
        if let Some((run, task)) = chosen {
            let name = task.map_or_else(|| run.name.clone(), |task| format!("{} · {}", run.name, task.task));
            let name = ellipsize(ui, &name, Font::UiMedium, 11.5 * s, inner.w);
            label(&mut ui.over, inner.x, y + 6.0 * s, name, (Font::UiMedium, 11.5 * s, DIM), Some(inner.w));
        }
        y += 20.0 * s;
        for b in &buttons {
            let r = Rect::new(inner.x + b.x, y + b.line as f32 * (BUTTON_H + BUTTON_GAP) * s, b.w, BUTTON_H * s);
            b.draw(ui, r);
        }
    }
    (panel, room)
}

/// The first line: what it is, how all of it stands, and how many rows are out of
/// sight above and below.
fn head(ui: &mut Ui, of: &WorkersList, r: Rect, cy: f32, (above, below): (usize, usize)) {
    let s = ui.s;
    let title = "BROWSER WORKERS";
    label(&mut ui.over, r.x, cy, title, (Font::UiMedium, 12.0 * s, BRIGHT), Some(r.w));
    let mut end = r.x + r.w;
    let hidden: Vec<String> = [(above, "↑"), (below, "↓")].into_iter().filter(|(n, _)| *n > 0).map(|(n, way)| format!("{way} {n} more")).collect();
    if !hidden.is_empty() {
        end = at_right(ui, &hidden.join("  "), end, cy, (Font::Ui, 11.5 * s, DIM), r.w / 2.0) - 12.0 * s;
    }
    let x = r.x + ui.width(title, Font::UiMedium, 12.0 * s) + 12.0 * s;
    let sum = of.runs.iter().fold(Counts::default(), |sum, run| sum.and(run.counts)).told();
    if of.runs.len() > 1 && end > x {
        let sum = ellipsize(ui, &sum, Font::Ui, 11.5 * s, end - x);
        label(&mut ui.over, x, cy, sum, (Font::Ui, 11.5 * s, MUTED), Some(end - x));
    }
}

/// `text` so that it ends at `end`, cut at `max`; where it starts.
fn at_right(ui: &mut Ui, text: &str, end: f32, cy: f32, (font, size, ink): Style, max: f32) -> f32 {
    let text = ellipsize(ui, text, font, size, max.max(0.0));
    let w = ui.width(&text, font, size);
    label(&mut ui.over, end - w, cy, text, (font, size, ink), Some(w + 1.0));
    end - w
}

fn draw_row(ui: &mut Ui, of: &WorkersList, row: Row, r: Rect, lit: bool) {
    let (s, hit) = (ui.s, Hit::SwarmRow(row.lit));
    if lit {
        framed(&mut ui.over, r, 10.0 * s, mint(0.14), mint(0.34), ui.hair);
    } else if ui.hover == hit {
        quad(&mut ui.over, r, 10.0 * s, white(0.05));
    }
    ui.hits.push((r, hit));
    let (id, task): Lit = row.lit;
    let Some(run) = of.runs.iter().find(|run| run.run == id) else { return };
    let inside = Rect::new(r.x + 10.0 * s, r.y, (r.w - 20.0 * s).max(0.0), r.h);
    match task.and_then(|task| run.workers.get(task)) {
        Some(worker) => draw_task(ui, worker, inside),
        None => draw_run(ui, run, inside),
    }
}

fn draw_run(ui: &mut Ui, run: &RunView, r: Rect) {
    let (s, cy) = (ui.s, r.y + r.h / 2.0);
    let end = at_right(ui, &run.counts.told(), r.x + r.w, cy, (Font::Ui, 12.0 * s, DIM), r.w * 0.55) - 12.0 * s;
    let size = 13.0 * s;
    let mark = match run.paused {
        _ if !run.open => Some(("closed", MUTED)),
        Some(Pauser::Person) => Some(("queue paused by you", ORANGE)),
        Some(Pauser::Planner) => Some(("queue paused", ORANGE)),
        None => None,
    };
    let mark_w = mark.map_or(0.0, |(text, _)| ui.width(text, Font::Ui, 12.0 * s) + 10.0 * s);
    let name = ellipsize(ui, &run.name, Font::UiBold, size, (end - r.x - mark_w).max(0.0));
    let w = ui.width(&name, Font::UiBold, size);
    label(&mut ui.over, r.x, cy, name, (Font::UiBold, size, BRIGHT), Some((end - r.x).max(0.0)));
    if let Some((text, ink)) = mark
        && r.x + w + mark_w <= end
    {
        label(&mut ui.over, r.x + w + 10.0 * s, cy, text, (Font::Ui, 12.0 * s, ink), None);
    }
}

/// What a task's state is called, and its colour.
fn state(stands: Stands) -> (&'static str, Rgba) {
    match stands {
        Stands::Queued => ("Queued", MUTED),
        Stands::Running => ("Running", MINT),
        Stands::Asking => ("Needs you", ORANGE),
        Stands::Yours => ("You have it", BLUE),
        Stands::Over(Outcome::Passed) => ("Passed", MINT),
        Stands::Over(Outcome::Failed) => ("Failed", RED),
        Stands::Over(Outcome::TimedOut) => ("Timed out", RED),
        Stands::Over(Outcome::Blocked) => ("Blocked", DIM),
        Stands::Over(Outcome::Cancelled) => ("Cancelled", DIM),
        Stands::Over(Outcome::Incomplete) => ("Incomplete", DIM),
    }
}

/// `1:05`, `1:02:05`.
fn clock(ran: std::time::Duration) -> String {
    let all = ran.as_secs();
    let (h, m, s) = (all / 3600, all / 60 % 60, all % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// What is said at the right of a task's first line, each with how soon it goes
/// for want of room: the highest first.
fn facts(w: &WorkerView) -> Vec<(u8, String)> {
    let mut facts = vec![(3, if w.engine == Engine::Chrome { "Chrome" } else { "WebKit" }.to_string())];
    facts.extend(w.driver.as_ref().map(|name| (4, name.clone())));
    facts.push((5, w.worker.clone()));
    if w.attempt > 1 {
        facts.push((2, format!("attempt {}", w.attempt)));
    }
    let (n, of) = w.reported;
    if of > 0 {
        facts.push((1, format!("{n}/{of} checks")));
    }
    facts.extend(w.ran.map(|ran| (0, clock(ran))));
    facts
}

fn draw_task(ui: &mut Ui, w: &WorkerView, r: Rect) {
    let s = ui.s;
    let (first, second) = (r.y + 16.0 * s, r.y + 33.0 * s);
    let (word, ink) = state(w.stands);
    quad(&mut ui.over, Rect::new(r.x, first - 3.5 * s, 7.0 * s, 7.0 * s), 3.5 * s, ink);
    let x = r.x + 15.0 * s;
    let (name, says) = ((Font::UiMedium, 13.0 * s), (Font::UiMedium, 12.0 * s));
    let word_w = ui.width(word, says.0, says.1);
    let gap = 10.0 * s;
    // The name keeps some room, and what matters least goes first.
    let least = ui.width(&w.task, name.0, name.1).min(110.0 * s);
    let mut facts = facts(w);
    let small = (Font::Ui, 11.5 * s);
    let line = |facts: &[(u8, String)]| facts.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>().join(" · ");
    while !facts.is_empty() && x + least + gap + word_w + gap + ui.width(&line(&facts), small.0, small.1) > r.x + r.w {
        let last = facts.iter().map(|(goes, _)| *goes).max();
        facts.retain(|(goes, _)| Some(*goes) != last);
    }
    let mut end = r.x + r.w;
    if !facts.is_empty() {
        end = at_right(ui, &line(&facts), end, first, (small.0, small.1, DIM), r.w) - gap;
    }
    let text = ellipsize(ui, &w.task, name.0, name.1, (end - x - gap - word_w).max(0.0));
    let tw = ui.width(&text, name.0, name.1);
    label(&mut ui.over, x, first, text, (name.0, name.1, TEXT), Some((end - x).max(0.0)));
    label(&mut ui.over, x + tw + gap, first, word, (says.0, says.1, ink), Some((end - x - tw - gap).max(0.0)));
    let room = (r.x + r.w - x).max(0.0);
    let doing = ellipsize(ui, &w.doing, small.0, 12.0 * s, room);
    let ink = if w.stands == Stands::Asking { ORANGE } else { STATUS };
    label(&mut ui.over, x, second, doing, (small.0, 12.0 * s, ink), Some(room));
}

// Its buttons ---------------------------------------------------------------

struct Button {
    deed: Deed,
    label: String,
    keys: &'static str,
    /// From the left of the bar, and on which line of it.
    x: f32,
    w: f32,
    line: usize,
}

/// Where the buttons for `deeds` go in a bar `width` wide: beside each other, and
/// on one more line when they do not fit.
fn place_buttons(ui: &mut Ui, deeds: &[Deed], back: Option<&str>, width: f32) -> Vec<Button> {
    let s = ui.s;
    let (mut x, mut line) = (0.0, 0);
    let mut buttons = Vec::new();
    for &deed in deeds {
        let (word, keys) = deed.says();
        let label = match (deed, back) {
            (Deed::Back, Some(tab)) => {
                let tab = ellipsize(ui, tab, Font::UiMedium, 12.0 * s, 140.0 * s);
                format!("{word} to {tab}")
            }
            _ => word.to_string(),
        };
        let w = 10.0 * s + ui.width(&label, Font::UiMedium, 12.0 * s) + 8.0 * s + ui.width(keys, Font::UiMedium, 11.0 * s) + 10.0 * s;
        let w = w.min(width);
        if x > 0.0 && x + w > width {
            (x, line) = (0.0, line + 1);
        }
        buttons.push(Button { deed, label, keys, x, w, line });
        x += w + BUTTON_GAP * s;
    }
    buttons
}

impl Button {
    fn draw(&self, ui: &mut Ui, r: Rect) {
        let (s, hit) = (ui.s, Hit::SwarmDo(self.deed));
        let hover = ui.hover == hit;
        let ink = match self.deed {
            Deed::TakeOver(_) | Deed::Keep(_) => MINT,
            Deed::HandBack(_) => VIOLET,
            Deed::Cancel(_) | Deed::Stop(_) => RED,
            _ => TEXT,
        };
        framed(&mut ui.over, r, 7.0 * s, white(if hover { 0.14 } else { 0.07 }), white(if hover { 0.24 } else { 0.12 }), ui.hair);
        let cy = r.y + r.h / 2.0;
        let kw = ui.width(self.keys, Font::UiMedium, 11.0 * s);
        let (x, kx) = (r.x + 10.0 * s, r.x + r.w - 10.0 * s - kw);
        let room = kx - 8.0 * s - x;
        let text = ellipsize(ui, &self.label, Font::UiMedium, 12.0 * s, room);
        label(&mut ui.over, x, cy, text, (Font::UiMedium, 12.0 * s, ink), Some(room));
        label(&mut ui.over, kx, cy, self.keys, (Font::UiMedium, 11.0 * s, MUTED), Some(kw + 1.0));
        ui.hits.push((r, hit));
    }
}
