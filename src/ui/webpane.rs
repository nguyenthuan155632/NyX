//! The chrome of a web pane: the address row, who is driving, what the
//! person is asked, the last steps and the status line.
//!
//! `bands` says where each part goes, `draw` draws them from the same plan,
//! so the app can place the web view exactly in the page's band: a native
//! view lies over everything NyX draws, and nothing here may count on being
//! seen on top of it. Text that comes from a page (names, values, addresses)
//! is cleaned of characters that would hide or reorder what is around it.

use unicode_segmentation::UnicodeSegmentation;

use super::git::Icon;
use super::git::widgets::{
    self, AMBER, BLUE, BORDER, DANGER, DIM, DIM_RAISED, HOVER, MINT, ORANGE, PURPLE, SELECTED, SELECTED_BORDER, SURFACE_1, SURFACE_2, TEXT,
    TEXT_2, WINDOW, framed, keycap, keycap_width, quad, text, text_cut,
};
use super::webextras::{
    self, Dialog, Downloads, Find, List, Suggestions, Tool, dialog_height, downloads_beside, draw_dialog, draw_downloads, draw_find, draw_list,
    draw_engine, draw_private, draw_suggestions, draw_tool, find_height, no_room, suggestions_height,
};
use super::{Hit, Ui, tab_field, white};
use crate::actions::Action;
use crate::browsing::{Ask, Driver, Engine, Failure, LogLine, Profile, Prompt, Shown, Verb, View};
use crate::commands;
use crate::pagescript::{FormField, Submit};
use crate::scene::{Font, Measure, Prim, Rect, Rgba, rgb};

// Design sizes, in points; they are multiplied by the scale at use.

/// The pane's outline. The bands start inside it, whatever its colour, so
/// the page does not move when the driver or the focus changes.
const OUTLINE: f32 = 2.0;
/// Under this width the pane keeps only what must stay: the domain, who is
/// driving and the button to take over.
pub(super) const NARROW: f32 = 340.0;
const ADDRESS_H: f32 = 40.0;
const DRIVER_H: f32 = 58.0;
const DRIVER_NARROW_H: f32 = 44.0;
const STATUS_H: f32 = 27.0;
const LOG_ROW: f32 = 25.0;
const LOG_ROWS: usize = 3;
const LOG_H: f32 = 1.0 + 10.0 + LOG_ROWS as f32 * LOG_ROW;
const LOG_NARROW_H: f32 = 28.0;
/// The log takes no room from a page shorter than this: three lines, one.
/// The downloads leave the second too, down to one row.
const PAGE_FOR_LOG: f32 = 160.0;
const PAGE_FOR_LOG_LINE: f32 = 80.0;
pub(super) const BUTTON_H: f32 = 32.0;

// A prompt shows all of what it asks about when the pane has the room, and
// only then can it be allowed. These are for one that is cut.

/// Lines of a new site's address, and of the address a form is sent to.
const URL_LINES: usize = 8;
const ACTION_LINES: usize = 4;
/// Lines of a form's contents, and of one field of it.
const FORM_LINES: usize = 12;
const FIELD_LINES: usize = 3;
/// In a short pane the prompt goes down to this many lines of contents;
/// a shorter one only says that the pane is too small.
const LEAST_LINES: usize = 3;
/// Lines of the words around that: a title, who asks for what.
const TITLE_LINES: usize = 3;
/// Longest name of an element shown in a prompt, in characters.
const NAME_CHARS: usize = 120;
/// Most characters of a line that is cut to its room anyway (a path, a
/// step): a page can make one of any length, and all of it is measured.
pub(super) const LINE_CHARS: usize = 512;

pub(super) const DISABLED: Rgba = rgb(0x565C6B, 1.0);
const NONE: Rgba = [0.0; 4];
/// Text on the mint and on the purple button.
const MINT_INK: Rgba = rgb(0x0D1712, 1.0);
const PURPLE_INK: Rgba = rgb(0x160F24, 1.0);

/// The bands of a web pane, top to bottom, in the same units as `pane`. A
/// band there is no room for is absent, or has no height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bands {
    pub address: Rect,
    /// Under the toolbar: what the address could be, and the search.
    pub suggestions: Option<Rect>,
    pub find: Option<Rect>,
    pub driver: Option<Rect>,
    pub prompt: Option<Rect>,
    /// What the page says or asks with a dialog.
    pub dialog: Option<Rect>,
    /// Where the page goes, or a list in its place; the app places the web
    /// view here.
    pub page: Rect,
    pub downloads: Option<Rect>,
    pub log: Option<Rect>,
    pub status: Rect,
}

/// What a web pane shows for the person beside its page (see `webextras`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Extras<'a> {
    pub suggestions: Option<&'a Suggestions>,
    pub find: Option<&'a Find>,
    /// Its field has the pane's keys.
    pub find_keys: bool,
    pub dialog: Option<&'a Dialog>,
    /// It has the pane's keys, and not another field.
    pub dialog_keys: bool,
    pub downloads: Option<&'a Downloads>,
    /// In place of the page.
    pub list: Option<&'a List>,
    /// The toolbar's small buttons, as each is now; `None` leaves one out.
    pub star: Option<bool>,
    pub shield: Option<bool>,
    pub bigger: Option<bool>,
}

/// Said when what was asked for has no room.
const CRAMPED: &str = "Make this pane bigger";

/// The field of the address keeps this much when the small buttons are
/// placed, in points: one more goes in only if it does.
const FIELD_KEEPS: f32 = 170.0;
/// And this much, or its site's whole name, beside what draws the page.
const ENGINE_KEEPS: f32 = 120.0;
/// The narrowest address row with a ✕: that of a pane 180 points wide, less its
/// border.
const CLOSES: f32 = 176.0;

/// Where the parts of the web pane `pane` go.
pub fn bands(pane: Rect, view: &View, extras: &Extras, scale: f32, measure: &mut dyn Measure) -> Bands {
    let s = scale.max(0.1);
    let mut ui = Ui {
        s,
        hair: s.round().max(1.0),
        hover: Hit::None,
        m: measure,
        under: Vec::new(),
        over: Vec::new(),
        hits: Vec::new(),
        caret: None,
    };
    plan(&mut ui, pane, view, extras).bands
}

/// Draws the pane's chrome and registers its hit regions. `index` is the
/// pane's place in the window's pane list, as other pane hits use it.
/// Everything goes under the palettes and popovers. A pane with the focus
/// can be without the keys, while a tab gets its name.
pub(super) fn draw(ui: &mut Ui, pane: Rect, (focused, keys): (bool, bool), index: usize, view: &View, extras: &Extras) {
    let plan = plan(ui, pane, view, extras);
    let hover = match ui.hover {
        Hit::WebExtra(i, hit) if i == index => hit,
        _ => webextras::Hit::None,
    };
    let b = plan.bands;
    let mood = Mood::of(view);
    // The address has the keys while it is edited, whatever else is open.
    let (typing, keys) = (keys, keys && view.editing.is_none());
    let mut out = Vec::new();
    let (border, width) = match (mood, focused) {
        (Mood::You, false) => (BORDER, ui.hair),
        _ => (mood.ink(), OUTLINE * ui.s),
    };
    // Square: the page inside is a plain rectangle, and round corners beside it
    // leave a notch between the frame and the page.
    framed(&mut out, pane, 0.0, SURFACE_1, border, width);
    if b.address.h > 0.0 {
        address_row(ui, &mut out, b.address, plan.narrow, index, view, (extras, hover, typing));
    }
    if let (Some(r), Some(v)) = (b.suggestions, extras.suggestions) {
        let hits = draw_suggestions(ui, &mut out, r, v, hover);
        answer_to(ui, index, hits);
    }
    if let (Some(r), Some(v)) = (b.find, extras.find) {
        let hits = draw_find(ui, &mut out, r, v, hover, keys && extras.find_keys);
        answer_to(ui, index, hits);
    }
    if let Some(r) = b.driver {
        driver_bar(ui, &mut out, r, plan.narrow, index, view);
    }
    if let (Some(r), Some(sheet)) = (b.prompt, plan.sheet) {
        prompt(ui, &mut out, r, sheet, keys, index);
    }
    if let (Some(r), Some(v)) = (b.dialog, extras.dialog) {
        let hits = draw_dialog(ui, &mut out, r, v, hover, keys && extras.dialog_keys);
        answer_to(ui, index, hits);
    }
    if let (Some(r), Some(v)) = (b.downloads, extras.downloads) {
        let hits = draw_downloads(ui, &mut out, r, v, hover);
        answer_to(ui, index, hits);
    }
    if b.page.h > 0.0 && b.page.w > 0.0 {
        match view.shown {
            _ if let Some(list) = extras.list => {
                let hits = draw_list(ui, &mut out, b.page, list, hover, keys);
                answer_to(ui, index, hits);
            }
            Shown::Failed { url, failure } => error_page(ui, &mut out, b.page, plan.narrow, index, url, failure),
            Shown::Blank | Shown::Page => quad(&mut out, b.page, 0.0, WINDOW),
        }
    }
    if let Some(r) = b.log {
        log_strip(ui, &mut out, r, view.log);
    }
    if b.status.h > 0.0 {
        let cramped = extras.list.is_some_and(|list| no_room(ui, b.page, list));
        status_line(ui, &mut out, b.status, view, if cramped { CRAMPED } else { view.status });
    }
    ui.under.append(&mut out);
}

/// Registers what `webextras` drew in web pane `index`.
fn answer_to(ui: &mut Ui, index: usize, hits: webextras::Hits) {
    ui.hits.extend(hits.into_iter().map(|(r, hit)| (r, Hit::WebExtra(index, hit))));
}

/// The bands, and what `draw` needs that was worked out on the way.
struct Plan {
    bands: Bands,
    narrow: bool,
    sheet: Option<Sheet>,
}

/// Shares the pane's height out. Who is driving comes first, then the
/// address, the status line and the prompt; the page has what is left, and
/// the log only what the page can spare.
fn plan(ui: &mut Ui, pane: Rect, view: &View, extras: &Extras) -> Plan {
    let s = ui.s;
    let r = pane.inset((OUTLINE * s).min(pane.w / 2.0).min(pane.h / 2.0).max(0.0));
    let narrow = r.w < NARROW * s;
    let mut left = r.h;
    let mut take = |want: f32| {
        let want = (want * s).round();
        if want > left {
            return 0.0;
        }
        left -= want;
        want
    };
    let barred = *view.driver != Driver::Person || view.profile == Profile::Agent;
    let driver = if barred { take(if narrow { DRIVER_NARROW_H } else { DRIVER_H }) } else { 0.0 };
    let address = take(ADDRESS_H);
    let status = take(STATUS_H);
    let sheet = view.prompt.and_then(|p| prompt_sheet(ui, r.w, left, p, (agent(view), view.profile == Profile::Private), narrow));
    let asked = sheet.as_ref().map_or(0.0, |p| p.h);
    left -= asked;
    // Then the dialog: the page stands still until it is answered.
    let dialog = extras.dialog.map_or(0.0, |v| dialog_height(ui, r.w, left, v));
    left -= dialog;
    // Those are shown whole before these get their room.
    let suggestions = extras.suggestions.map_or(0.0, |v| suggestions_height(ui, r.w, left, v));
    left -= suggestions;
    let find = extras.find.map_or(0.0, |_| find_height(ui, r.w, left));
    left -= find;
    let downloads = extras.downloads.map_or(0.0, |v| downloads_beside(ui, r.w, left, PAGE_FOR_LOG_LINE * s, v));
    left -= downloads;
    let mut log = 0.0;
    if driver > 0.0 && !view.log.is_empty() {
        let (tall, line) = ((LOG_H * s).round(), (LOG_NARROW_H * s).round());
        if !narrow && left - tall >= PAGE_FOR_LOG * s {
            log = tall;
        } else if left - line >= PAGE_FOR_LOG_LINE * s {
            log = line;
        }
    }
    let page = (left - log).max(0.0);
    let mut y = r.y;
    let mut band = |h: f32| {
        let b = Rect::new(r.x, y, r.w, h);
        y += h;
        b
    };
    let some = |b: Rect| (b.h > 0.0).then_some(b);
    let bands = Bands {
        address: band(address),
        suggestions: some(band(suggestions)),
        find: some(band(find)),
        driver: some(band(driver)),
        prompt: some(band(asked)),
        dialog: some(band(dialog)),
        page: band(page),
        downloads: some(band(downloads)),
        log: some(band(log)),
        status: band(status),
    };
    Plan { bands, narrow, sheet }
}

// Who is driving ------------------------------------------------------------

/// What the pane's colour says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mood {
    You,
    Agent,
    Waiting,
}

impl Mood {
    fn of(view: &View) -> Mood {
        match view.driver {
            _ if view.prompt.is_some() => Mood::Waiting,
            Driver::Agent(_) => Mood::Agent,
            Driver::Person | Driver::Paused(_) => Mood::You,
        }
    }

    fn ink(self) -> Rgba {
        match self {
            Mood::You => MINT,
            Mood::Agent => PURPLE,
            Mood::Waiting => ORANGE,
        }
    }

    /// The driver bar's fill, its border and its quiet text.
    fn bar(self) -> (Rgba, Rgba, Rgba) {
        match self {
            Mood::You => (SELECTED, SELECTED_BORDER, rgb(0xB0C4BB, 1.0)),
            Mood::Agent => (rgb(0x241F38, 1.0), rgb(0x6B5AA0, 1.0), rgb(0xA99FC9, 1.0)),
            Mood::Waiting => (rgb(0x2E2620, 1.0), rgb(0x7A5540, 1.0), rgb(0xC0AA9C, 1.0)),
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            Mood::You => Glyph::Person,
            Mood::Agent => Glyph::Robot,
            Mood::Waiting => Glyph::Ask,
        }
    }
}

/// The agent's name, as the prompts and bars say it.
fn agent<'a>(view: &View<'a>) -> &'a str {
    match view.driver {
        Driver::Agent(name) | Driver::Paused(name) => name,
        Driver::Person => "the agent",
    }
}

// Text ----------------------------------------------------------------------

pub(super) type Style = (Font, f32, Rgba);
/// Pieces of one line, each in its own style.
pub(super) type Runs = Vec<(String, Style)>;

/// `t` on one line, without the characters that hide or reorder text: a
/// page could use them to make a prompt say something else.
pub fn clean(t: &str) -> String {
    t.chars()
        .map(|c| match c as u32 {
            _ if c.is_control() => ' ',
            0x2028 | 0x2029 => ' ',
            // Turn the text around, or show as nothing or as a space. The
            // joiner of emoji (U+200D) stays.
            0x00AD | 0x034F | 0x061C | 0x180E | 0x200B | 0x200C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2060..=0x2069 => '\u{FFFD}',
            0x2800 | 0x3164 | 0xFEFF | 0xE0000..=0xE007F => '\u{FFFD}',
            _ => c,
        })
        .collect()
}

/// The first `most` characters of `t`, with "…" when there are more.
pub(super) fn head(t: &str, most: usize) -> String {
    match t.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &t[..end]),
        None => t.to_string(),
    }
}

/// `n` things, in words.
fn count(n: usize, thing: &str) -> String {
    format!("{n} {thing}{}", if n == 1 { "" } else { "s" })
}

/// `t` in the interface font, with references to elements (`e14`) in the
/// bold mono font. Cut when it is longer than any line holds.
fn with_refs(t: &str, size: f32, color: Rgba) -> Runs {
    let t = head(&clean(t), LINE_CHARS);
    let (plain, bold) = ((Font::Ui, size, color), (Font::MonoBold, size * 0.95, color));
    let mut out: Runs = Vec::new();
    let mut from = 0;
    let mut before = None;
    for (i, c) in t.char_indices() {
        if c == 'e' && !before.is_some_and(char::is_alphanumeric) {
            let digits = t[i + 1..].bytes().take_while(u8::is_ascii_digit).count();
            let end = i + 1 + digits;
            if digits > 0 && !t[end..].starts_with(char::is_alphanumeric) {
                if i > from {
                    out.push((t[from..i].to_string(), plain));
                }
                out.push((t[i..end].to_string(), bold));
                from = end;
            }
        }
        before = Some(c);
    }
    if from < t.len() {
        out.push((t[from..].to_string(), plain));
    }
    out
}

fn runs_width(ui: &mut Ui, runs: &Runs) -> f32 {
    runs.iter().map(|(t, (font, size, _))| ui.width(t, *font, *size)).sum()
}

/// Draws `runs` from `x`, the last that fits cut with "…" at `max`; the
/// width drawn.
pub(super) fn draw_runs(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, runs: &Runs, max: f32) -> f32 {
    let mut used = 0.0;
    for (t, style) in runs {
        let room = max - used;
        if room <= 0.0 {
            break;
        }
        let whole = ui.width(t, style.0, style.1);
        used += text_cut(ui, out, x + used, cy, t, *style, room);
        if whole > room + 0.5 {
            break;
        }
    }
    used
}

/// How many bytes of `t` fit in `max`, whole characters as seen.
fn prefix(ui: &mut Ui, t: &str, font: Font, size: f32, max: f32) -> usize {
    let ends: Vec<usize> = t.grapheme_indices(true).map(|(i, g)| i + g.len()).collect();
    let (mut lo, mut hi) = (0, ends.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if ui.width(&t[..ends[mid]], font, size) <= max + 0.5 {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == 0 { 0 } else { ends[lo - 1] }
}

/// `t` cut at its start when it is wider than `max`: the end of a host says
/// whose site it is, so that is what stays.
pub(super) fn keep_end(ui: &mut Ui, t: &str, font: Font, size: f32, max: f32) -> String {
    if ui.width(t, font, size) <= max + 0.5 {
        return t.to_string();
    }
    let starts: Vec<usize> = t.grapheme_indices(true).map(|(i, _)| i).skip(1).collect();
    let (mut lo, mut hi) = (0, starts.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if ui.width(&format!("…{}", &t[starts[mid]..]), font, size) <= max + 0.5 {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    starts.get(lo).map_or("…".to_string(), |&i| format!("…{}", &t[i..]))
}

/// `runs` in at most `cap` lines `max` wide, broken between words, or
/// `anywhere`; and how many characters did not go in.
pub(super) fn wrap(ui: &mut Ui, runs: &Runs, max: f32, cap: usize, anywhere: bool) -> (Vec<Runs>, usize) {
    // More than any line holds; keeps the measuring of a huge value short.
    const LONGEST: usize = 512;
    let mut lines: Vec<Runs> = vec![Vec::new()];
    let (mut used, mut left, mut full) = (0.0, 0, false);
    for (t, style) in runs {
        let (font, size, _) = *style;
        let mut rest = t.as_str();
        while !rest.is_empty() {
            if full {
                left += rest.chars().count();
                break;
            }
            let mut end = if anywhere { rest.len() } else { rest.find(' ').map_or(rest.len(), |i| i + 1) };
            if let Some((i, _)) = rest[..end].char_indices().nth(LONGEST) {
                end = i;
            }
            let piece = &rest[..end];
            let word = if anywhere { piece } else { piece.trim_end_matches(' ') };
            let w = ui.width(word, font, size);
            let mut n = end;
            let mut ends_line = false;
            if used + w > max + 0.5 {
                ends_line = true;
                n = if !anywhere && used > 0.0 && w <= max { 0 } else { prefix(ui, word, font, size, max - used) };
                if n == 0 && used == 0.0 {
                    n = word.graphemes(true).next().map_or(end, str::len);
                }
            }
            if n > 0 {
                // A space that goes past the edge is left out: with it the
                // line would be too wide, and its last word cut.
                let (mut add, mut aw) = (&rest[..n], ui.width(&rest[..n], font, size));
                if !ends_line && used + aw > max + 0.5 {
                    (add, aw) = (word, w);
                }
                let line = lines.last_mut().expect("there is always a line");
                match line.last_mut() {
                    Some((t, last)) if *last == *style => t.push_str(add),
                    _ => line.push((add.to_string(), *style)),
                }
                used += aw;
                rest = &rest[n..];
            }
            if ends_line {
                if lines.len() >= cap {
                    full = true;
                } else {
                    lines.push(Vec::new());
                    used = 0.0;
                }
            }
        }
    }
    if lines.last().is_some_and(Vec::is_empty) {
        lines.pop();
    }
    (lines, left)
}

// Addresses -----------------------------------------------------------------

/// An address in the parts that are drawn differently.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Parts<'a> {
    /// `https://`, and a user name if there is one.
    pub(super) before: &'a str,
    /// The host with its port.
    pub(super) host: &'a str,
    pub(super) path: &'a str,
}

/// Only a web address has a host, also inside a `blob:` one: the `://` in
/// `about:blank?://bank.test/` names no site.
pub(super) fn parts(url: &str) -> Parts<'_> {
    let starts = |p: &&str| url.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
    let Some(scheme) = ["https://", "http://", "blob:https://", "blob:http://"].iter().find(|p| starts(p)).map(|p| p.len()) else {
        return Parts { path: url, ..Parts::default() };
    };
    let end = url[scheme..].find(['/', '?', '#', '\\']).map_or(url.len(), |i| scheme + i);
    let host = url[scheme..end].rfind('@').map_or(scheme, |i| scheme + i + 1);
    Parts { before: &url[..host], host: &url[host..end], path: &url[end..] }
}

/// A host and its port, apart.
fn port(host: &str) -> (&str, Option<&str>) {
    match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => (name, Some(port)),
        _ => (host, None),
    }
}

/// Whether `host` (with or without a port) is this Mac.
fn is_local(host: &str) -> bool {
    let name = port(host).0.to_ascii_lowercase();
    name == "localhost" || name.ends_with(".localhost") || name == "[::1]" || name.parse::<std::net::Ipv4Addr>().is_ok_and(|a| a.is_loopback())
}

/// An address in lines `max` wide with nothing left out but what is past
/// `cap` lines, the host in bold; then what to say about the part left out,
/// nothing when it is whole. `split`: each part of the query starts a line.
fn url_lines(ui: &mut Ui, url: &str, size: f32, max: f32, cap: usize, split: bool) -> (Vec<Runs>, Vec<Runs>) {
    let url = clean(url);
    let p = parts(&url);
    let (mono, bold, quiet) = ((Font::Mono, size, TEXT), (Font::MonoBold, size, TEXT), (Font::Mono, size, TEXT_2));
    let at = p.path.find('?').unwrap_or(p.path.len());
    let query = &p.path[at..];
    let mut head: Runs = vec![(p.before.into(), mono), (p.host.into(), bold), (p.path[..at].into(), mono)];
    if !split {
        head.push((query.to_string(), quiet));
    }
    let (mut lines, mut left) = wrap(ui, &head, max, cap, true);
    for part in query_parts(query).into_iter().filter(|_| split) {
        if left > 0 || lines.len() >= cap {
            left += part.chars().count();
            continue;
        }
        let more = wrap(ui, &vec![(part.to_string(), quiet)], max, cap - lines.len(), true);
        lines.extend(more.0);
        left += more.1;
    }
    let mut notes = Vec::new();
    if left > 0 {
        let note = (Font::Ui, 12.5 * ui.s, ORANGE);
        // A long user name or subdomain must not push the real site out.
        let shown = url.chars().count() - left;
        if shown < p.before.chars().count() + p.host.chars().count() {
            let says = "The site is ";
            let room = max - ui.width(says, note.0, note.1);
            let host = keep_end(ui, p.host, Font::MonoBold, size, room);
            notes.push(vec![(says.to_string(), note), (host, (Font::MonoBold, size, ORANGE))]);
        }
        notes.push(vec![(format!("{} not shown", count(left, "more character")), note)]);
    }
    (lines, notes)
}

/// A query cut before each `&`: `?from=a`, `&show=b`.
fn query_parts(query: &str) -> Vec<&str> {
    let mut cuts: Vec<usize> = query.match_indices('&').map(|(i, _)| i).filter(|&i| i > 0).collect();
    cuts.insert(0, 0);
    cuts.push(query.len());
    cuts.windows(2).map(|w| &query[w[0]..w[1]]).filter(|p| !p.is_empty()).collect()
}

// Buttons -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Look {
    /// Filled, with its text's colour: Take over, Hand back.
    Solid(Rgba, Rgba),
    /// Outlined in its text's colour: the answers of a prompt.
    Outline(Rgba),
    /// The one thing to do on an error page.
    Soft,
}

#[derive(Clone, Copy)]
pub(super) struct Button {
    pub(super) glyph: Option<Glyph>,
    /// Empty when only the glyph and the keys show.
    pub(super) label: &'static str,
    pub(super) keys: &'static str,
    pub(super) look: Look,
    pub(super) hit: fn(usize) -> Hit,
}

impl Button {
    /// Space left and right of what is in it.
    fn pads(&self) -> (f32, f32) {
        match self.look {
            _ if self.label.is_empty() => (7.0, 6.0),
            Look::Solid(..) => (11.0, 8.0),
            Look::Outline(_) => (11.0, 7.0),
            Look::Soft => (10.0, 10.0),
        }
    }

    fn keys_width(&self, ui: &mut Ui) -> f32 {
        match self.look {
            Look::Solid(..) => ui.width(self.keys, Font::MonoBold, 11.0 * ui.s) + 12.0 * ui.s,
            _ => keycap_width(ui, self.keys),
        }
    }

    pub(super) fn width(&self, ui: &mut Ui) -> f32 {
        let s = ui.s;
        let (a, b) = self.pads();
        let glyph = if self.glyph.is_some() { 22.0 * s } else { 0.0 };
        let label = if self.label.is_empty() { 0.0 } else { ui.width(self.label, Font::UiMedium, 13.0 * s) + 8.0 * s };
        (a + b) * s + glyph + label + self.keys_width(ui)
    }

    /// Draws the button in `r` and registers it. Narrower than `width` it
    /// loses its keys, then the end of its label. `keys`: they work now.
    pub(super) fn draw(&self, ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, index: usize, keys: bool) {
        let s = ui.s;
        let hit = (self.hit)(index);
        let hover = ui.hover == hit;
        let (fill, border, ink) = match self.look {
            Look::Solid(fill, ink) => (fill, NONE, ink),
            Look::Outline(ink) => (if hover { HOVER } else { SURFACE_1 }, ink, ink),
            Look::Soft => (SELECTED, if hover { MINT } else { SELECTED_BORDER }, MINT),
        };
        let radius = if self.look == Look::Soft { 7.0 } else { 8.0 } * s;
        framed(out, r, radius, fill, border, if border == NONE { 0.0 } else { ui.hair });
        if hover && matches!(self.look, Look::Solid(..)) {
            quad(out, r, radius, white(0.16));
        }
        let cy = r.y + r.h / 2.0;
        let (pad_l, pad_r) = self.pads();
        let (mut x, mut end) = (r.x + pad_l * s, r.x + r.w - pad_r * s);
        if r.w + 0.5 >= self.width(ui) {
            let kw = self.keys_width(ui);
            end -= kw;
            if let Look::Solid(..) = self.look {
                quad(out, Rect::new(end, cy - 10.0 * s, kw, 20.0 * s), 5.0 * s, rgb(0x0D1712, 0.16));
                text(out, end + 6.0 * s, cy, self.keys, (Font::MonoBold, 11.0 * s, ink), Some(kw));
            } else {
                let [cr, cg, cb, _] = DIM;
                keycap(ui, out, end, cy, self.keys, [cr, cg, cb, if keys { 1.0 } else { 0.4 }]);
            }
            end -= 8.0 * s;
        }
        if let Some(g) = self.glyph
            && r.w >= 14.0 * s
        {
            if x + 14.0 * s > r.x + r.w {
                x = r.x + (r.w - 14.0 * s) / 2.0;
            }
            glyph(out, g, x, cy - 7.0 * s, 14.0 * s, ink);
            x += 22.0 * s;
        }
        if !self.label.is_empty() && end > x {
            text_cut(ui, out, x, cy, self.label, (Font::UiMedium, 13.0 * s, ink), end - x);
        }
        ui.hits.push((r, hit));
    }
}

const TAKE_OVER: Button =
    Button { glyph: Some(Glyph::Person), label: "Take over", keys: "⌘.", look: Look::Solid(MINT, MINT_INK), hit: Hit::WebTakeOver };
const HAND_BACK: Button =
    Button { glyph: Some(Glyph::Robot), label: "Hand back", keys: "⇧⌘.", look: Look::Solid(PURPLE, PURPLE_INK), hit: Hit::WebHandBack };
const DENY: Button = Button { glyph: None, label: "Don’t allow", keys: "⌘⌫", look: Look::Outline(TEXT), hit: Hit::WebDeny };
const ONCE: Button = Button { glyph: None, label: "Allow once", keys: "⌘↩", look: Look::Outline(ORANGE), hit: Hit::WebOnce };
const ALWAYS: Button = Button { glyph: None, label: "Always allow this site", keys: "⇧⌘↩", look: Look::Outline(ORANGE), hit: Hit::WebAlways };
const TRY_AGAIN: Button = Button { glyph: None, label: "Try again", keys: "⌘R", look: Look::Soft, hit: Hit::WebRetry };
const GO_BACK: Button = Button { glyph: None, label: "Go back", keys: "⌘[", look: Look::Soft, hit: Hit::WebBack };
const EDIT_ADDRESS: Button = Button { glyph: None, label: "Edit address", keys: "⌘L", look: Look::Soft, hit: Hit::WebAddress };

// The address row -----------------------------------------------------------

/// A 26 point button that is only its glyph; dim and dead when `on` is false.
fn tool(ui: &mut Ui, out: &mut Vec<Prim>, (x, cy): (f32, f32), g: Glyph, hit: Hit, on: bool) {
    let s = ui.s;
    let r = Rect::new(x, cy - 13.0 * s, 26.0 * s, 26.0 * s);
    let hover = on && ui.hover == hit;
    if hover {
        quad(out, r, 7.0 * s, HOVER);
    }
    let c = match (on, hover) {
        (false, _) => DISABLED,
        (true, false) => TEXT_2,
        (true, true) => TEXT,
    };
    glyph(out, g, r.x + 5.5 * s, cy - 7.5 * s, 15.0 * s, c);
    if on {
        ui.hits.push((r, hit));
    }
}

fn address_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, narrow: bool, index: usize, view: &View, (extras, hover, keys): (&Extras, webextras::Hit, bool)) {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    let cy = r.y + (r.h - hair) / 2.0;
    let side = (6.0 * s).min(r.w / 2.0);
    let (mut x, mut end) = (r.x + side, r.x + r.w - side);
    // Also in a narrow pane: a page beside a terminal has no other button
    // that closes it. In the very narrowest whose site it is matters more.
    if r.w >= CLOSES * s {
        end -= 26.0 * s;
        tool(ui, out, (end, cy), Glyph::Git(Icon::Cross), Hit::WebClose(index), true);
        end -= 4.0 * s;
    }
    if !narrow {
        let tools = [
            (Glyph::Back, Hit::WebBack(index), view.can_back),
            (Glyph::Forward, Hit::WebForward(index), view.can_forward),
            (Glyph::Reload, Hit::WebReload(index), true),
        ];
        for (g, hit, on) in tools {
            tool(ui, out, (x, cy), g, hit, on);
            x += 30.0 * s;
        }
        end -= 26.0 * s;
        tool(ui, out, (end, cy), Glyph::External, Hit::WebSystem(index), true);
        end -= 4.0 * s;
    }
    if view.profile == Profile::Private {
        let w = draw_private(ui, out, x, cy, end - x - 60.0 * s);
        if w > 0.0 {
            x += w + 6.0 * s;
        }
    }
    // The first is the last to go.
    let tools = [extras.bigger.map(Tool::Bigger), extras.star.map(Tool::Star), extras.shield.map(Tool::Shield)];
    for tool in tools.into_iter().flatten() {
        // A narrow pane has room for one: the way to make it wider.
        let room = if narrow && !matches!(tool, Tool::Bigger(_)) { 0.0 } else { end - 30.0 * s - x };
        if room < FIELD_KEEPS * s {
            break;
        }
        end -= 26.0 * s;
        let hit = draw_tool(ui, out, Rect::new(end, cy - 13.0 * s, 26.0 * s, 26.0 * s), tool, hover);
        answer_to(ui, index, hit.into_iter().collect());
        end -= 4.0 * s;
    }
    // What draws the page goes before any of the address does.
    if !narrow {
        let host = clean(view.url);
        let host = ui.width(parts(&host).host, Font::MonoBold, 12.5 * s) + 40.0 * s;
        let room = end - x - 6.0 * s - host.max(ENGINE_KEEPS * s);
        if let Some(r) = draw_engine(ui, out, (x, cy), room, view.engine, ui.hover == Hit::WebEngine(index)) {
            ui.hits.push((r, Hit::WebEngine(index)));
            x += r.w + 6.0 * s;
        }
    }
    let field = Rect::new(x, cy - 14.0 * s, (end - x).max(0.0), 28.0 * s);
    let hit = Hit::WebAddress(index);
    if let Some(edit) = view.editing
        && field.w >= 24.0 * s
    {
        if !keys {
            webextras::still_field(ui, out, &edit.view(), field, "");
            ui.hits.push((field, hit));
            return;
        }
        // The tabs' field draws in the layer itself: after what is there.
        ui.under.append(out);
        tab_field(ui, &edit.view(), field, 13.0 * s);
        if let Some(last) = ui.hits.last_mut() {
            last.1 = hit;
        }
        return;
    }
    framed(out, field, (8.0 * s).min(field.w / 2.0), WINDOW, if ui.hover == hit { DISABLED } else { BORDER }, hair);
    ui.hits.push((field, hit));
    // A page that failed is named by the address that failed.
    let failed = match view.shown {
        Shown::Failed { url, failure } => Some((url.as_str(), failure)),
        _ => None,
    };
    let url = clean(failed.map(|f| f.0).filter(|u| !u.is_empty()).unwrap_or(view.url));
    let p = parts(&url);
    let (g, c) = match failed {
        Some((_, Failure::Certificate(_))) => (Glyph::Git(Icon::Warning), DANGER),
        _ if is_local(p.host) => (Glyph::Server, if failed.is_some() { DANGER } else { MINT }),
        None if view.secure && !p.host.is_empty() => (Glyph::Git(Icon::Lock), TEXT_2),
        _ => (Glyph::Globe, TEXT_2),
    };
    let mut x = field.x + 9.0 * s;
    let mut end = field.x + field.w - 9.0 * s;
    if end - x >= 14.0 * s {
        glyph(out, g, x, cy - 7.0 * s, 14.0 * s, c);
    }
    x += 22.0 * s;
    if end <= x {
        return;
    }
    let (bold, quiet) = ((Font::MonoBold, 12.5 * s, TEXT), (Font::Mono, 12.5 * s, DIM));
    let host = ui.width(p.host, bold.0, bold.1);
    let edit = commands::keys(Action::WebPage);
    let kw = keycap_width(ui, edit);
    let key_x = field.x + field.w - 5.0 * s - kw;
    if !narrow && key_x - 8.0 * s - x >= host {
        keycap(ui, out, key_x, cy, edit, DIM);
        end = key_x - 8.0 * s;
    }
    if url.is_empty() {
        text_cut(ui, out, x, cy, "Type an address", (Font::Ui, 12.5 * s, DIM), end - x);
        return;
    }
    if !p.host.is_empty() {
        let shown = keep_end(ui, p.host, bold.0, bold.1, end - x);
        text(out, x, cy, shown, bold, Some(end - x));
        x += host;
    }
    // Without a host (`about:blank`) the path is all there is to say.
    let room = end - x;
    let path = head(p.path, LINE_CHARS);
    let whole = ui.width(&path, quiet.0, quiet.1) <= room;
    if !path.is_empty() && (p.host.is_empty() || (!narrow && (whole || room >= 24.0 * s))) {
        text_cut(ui, out, x, cy, &path, quiet, room);
    }
}

// The driver bar ------------------------------------------------------------

/// What an agent may in a page of Chrome, after its name.
const FREE: &str = " is driving, and does not ask you first";

fn driver_bar(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, narrow: bool, index: usize, view: &View) {
    let (s, hair) = (ui.s, ui.hair);
    let mood = Mood::of(view);
    let (fill, border, quiet) = mood.bar();
    let ink = mood.ink();
    quad(out, r, 0.0, fill);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, border);
    let cy = r.y + (r.h - hair) / 2.0;
    let pad = (if narrow { 6.0 } else { 12.0 } * s).min(r.w / 2.0);
    let mut end = r.x + r.w - pad;
    let button = match view.driver {
        Driver::Agent(_) => Some(TAKE_OVER),
        Driver::Paused(_) => Some(HAND_BACK),
        // An agent opened the page and none is there to hand it to.
        Driver::Person => None,
    };
    if let Some(mut b) = button {
        if narrow {
            b.label = "";
        }
        let w = b.width(ui).min((r.w - 2.0 * pad).max(0.0));
        end -= w;
        b.draw(ui, out, Rect::new(end, cy - BUTTON_H * s / 2.0, w, BUTTON_H * s), index, true);
        end -= if narrow { 8.0 } else { 12.0 } * s;
    }
    let name = clean(agent(view));
    let (word, mono) = ((Font::UiMedium, 14.0 * s, ink), (Font::MonoBold, 14.0 * 0.94 * s, ink));
    let you = *view.driver == Driver::Person || mood == Mood::You;
    if narrow {
        let mut x = r.x + 10.0 * s;
        // The name matters more than the picture.
        if end - x >= 60.0 * s {
            glyph(out, mood.glyph(), x, cy - 8.0 * s, 16.0 * s, ink);
            x += 24.0 * s;
        }
        let who = if you { ("You".to_string(), word) } else { (name, mono) };
        draw_runs(ui, out, x, cy, &vec![who], end - x);
        return;
    }
    let tile = Rect::new(r.x + 12.0 * s, cy - 16.0 * s, 32.0 * s, 32.0 * s);
    framed(out, tile, 9.0 * s, WINDOW, border, hair);
    glyph(out, mood.glyph(), tile.x + 7.5 * s, cy - 8.5 * s, 17.0 * s, ink);
    let x = tile.x + tile.w + 12.0 * s;
    let title: Runs = match mood {
        _ if you => vec![("You are driving".into(), word)],
        // No agent waits for that.
        Mood::Waiting if view.prompt.is_some_and(|p| matches!(p.ask, Ask::Permission { .. } | Ask::Download { by_page: true, .. })) => vec![("The page is asking you".into(), word)],
        Mood::Waiting => vec![(name.clone(), mono), (" is waiting for you".into(), word)],
        _ if view.engine == Engine::Chrome => vec![(name.clone(), mono), (FREE.into(), word)],
        _ => vec![(name.clone(), mono), (" is driving".into(), word)],
    };
    let size = 12.5 * s;
    let room = (end - x).max(0.0);
    let steps: Vec<Runs> = match view.driver {
        Driver::Paused(_) => {
            let mut line: Runs = vec![(name, (Font::MonoBold, size * 0.94, quiet)), (" is paused.".into(), (Font::Ui, size, quiet))];
            if !view.now.is_empty() {
                line.extend(with_refs(&format!(" It will be told: {}", view.now), size, TEXT));
            }
            vec![line]
        }
        Driver::Person => vec![with_refs("An agent opened this page", size, TEXT)],
        Driver::Agent(_) => [("Last ", view.last), (if mood == Mood::Waiting { "Next " } else { "Now " }, view.now)]
            .into_iter()
            .filter(|(_, step)| !step.is_empty())
            .map(|(when, step)| {
                let mut line: Runs = vec![(when.into(), (Font::Ui, size, quiet))];
                line.extend(with_refs(step, size, TEXT));
                line
            })
            .collect(),
    };
    draw_runs(ui, out, x, if steps.is_empty() { cy } else { cy - 9.5 * s }, &title, room);
    let gap = 14.0 * s;
    // When both do not fit, what happens now is the one to say: the log has
    // the last step too.
    let both: f32 = steps.iter().map(|l| runs_width(ui, l)).sum::<f32>() + gap;
    let skip = usize::from(steps.len() > 1 && both > room);
    let mut at = x;
    for line in &steps[skip..] {
        at += draw_runs(ui, out, at, cy + 10.0 * s, line, room) + gap;
    }
}

// The prompt ----------------------------------------------------------------

/// A prompt laid out for a width, from its own top left corner.
#[derive(Default)]
struct Sheet {
    h: f32,
    boxes: Vec<Rect>,
    rules: Vec<Rect>,
    /// Left edge, middle, text and room.
    texts: Vec<(f32, f32, Runs, f32)>,
    buttons: Vec<(Rect, Button)>,
    /// Part of what is asked about is left out: it can only be refused.
    cut: bool,
}

/// How much of what is long a prompt shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Amount {
    /// All of it, given up past `cap` lines, which no pane this high holds.
    /// `split`: each part of an address's query starts a line.
    Whole { cap: usize, split: bool },
    /// About this many lines, and a word on what is left out.
    Cut(usize),
}

impl Amount {
    /// Lines of an address, `most` of them when it is cut, and whether its
    /// query is split.
    fn address(self, most: usize) -> (usize, bool) {
        match self {
            Amount::Whole { cap, split } => (cap, split),
            Amount::Cut(lines) => (lines.min(most), false),
        }
    }
}

/// What a prompt says, line by line.
struct Says {
    lines: Vec<(&'static str, Value)>,
    /// What to do about the part left out, if any is.
    cut: Option<&'static str>,
}

/// The value of one line of a prompt.
enum Value {
    Lines(Vec<Runs>),
    /// An address in a box, with notes under it.
    Boxed(Vec<Runs>, Vec<Runs>),
}

/// The prompt in `w`, whole if it goes in `max_h`. Else fewer lines of what
/// is long, and in a pane too short even for those only a word on that; then
/// the only button is the one that refuses, as nobody should allow what they
/// cannot read. `None` when not even that fits, or no words would.
fn prompt_sheet(ui: &mut Ui, w: f32, max_h: f32, prompt: &Prompt, who: (&str, bool), narrow: bool) -> Option<Sheet> {
    if w < 90.0 * ui.s {
        return None;
    }
    let s = ui.s;
    let cap = (max_h / (18.0 * s)).max(0.0) as usize + 1;
    for split in [true, false] {
        let sheet = full_sheet(ui, w, prompt, who, narrow, Amount::Whole { cap, split });
        if !sheet.cut && sheet.h <= max_h {
            return Some(sheet);
        }
    }
    for lines in (LEAST_LINES..=FORM_LINES).rev() {
        let sheet = full_sheet(ui, w, prompt, who, narrow, Amount::Cut(lines));
        if sheet.h <= max_h {
            return Some(sheet);
        }
    }
    let mut sheet = Sheet { h: 6.0 * s, cut: true, ..Sheet::default() };
    let inner = (w - 30.0 * s).max(0.0);
    let note = vec![("Make this pane bigger to read what is asked".to_string(), (Font::Ui, 13.0 * s, ORANGE))];
    for line in wrap(ui, &note, inner, 3, false).0 {
        sheet.texts.push((15.0 * s, sheet.h + 10.0 * s, line, inner));
        sheet.h += 20.0 * s;
    }
    sheet.h += 4.0 * s;
    sheet.answers(ui, w, &[DENY]);
    sheet.h = (sheet.h + 6.0 * s).ceil();
    (sheet.h <= max_h).then_some(sheet)
}

/// The prompt with `amount` of its long parts. `name`: the agent's;
/// `private`: the page is a private tab's.
fn full_sheet(ui: &mut Ui, w: f32, prompt: &Prompt, (name, private): (&str, bool), narrow: bool, amount: Amount) -> Sheet {
    let s = ui.s;
    let mut sheet = Sheet { h: 13.0 * s, ..Sheet::default() };
    let pad = 15.0 * s;
    let inner = (w - 2.0 * pad).max(0.0);
    let (word, mono) = ((Font::UiMedium, 15.0 * s, TEXT), (Font::MonoBold, 15.0 * 0.94 * s, TEXT));
    let by_agent = |asks: &str| vec![("Let ".into(), word), (clean(name), mono), (asks.into(), word)];
    let title: Runs = match &prompt.ask {
        Ask::Site { .. } => by_agent(" open a new site?"),
        Ask::Submit { .. } => by_agent(" submit this form?"),
        Ask::Password { key: Some(_), .. } => by_agent(" press a key in a password field?"),
        Ask::Password { .. } => by_agent(" type into a password field?"),
        Ask::Download { host, by_page: true, .. } => {
            vec![(keep_end(ui, &clean(host), mono.0, mono.1, inner), mono), (" wants to download this file".into(), word)]
        }
        Ask::Download { .. } => by_agent(" download this file?"),
        Ask::Files { files, .. } if files.len() > 1 => by_agent(" give these files to the site?"),
        Ask::Files { .. } => by_agent(" give this file to the site?"),
        // The page asks, not an agent.
        Ask::Permission { host, what } => vec![(keep_end(ui, &clean(host), mono.0, mono.1, inner), mono), (format!(" wants to {what}"), word)],
    };
    for line in wrap(ui, &title, inner, TITLE_LINES, false).0 {
        sheet.texts.push((pad, sheet.h + 10.0 * s, line, inner));
        sheet.h += 20.0 * s;
    }
    sheet.h += 7.0 * s;

    // The names of the lines on the left, or over their values.
    let column = if narrow { 0.0 } else { 70.0 * s };
    let vw = (inner - column).max(0.0);
    let vx = pad + column;
    let says = values(ui, &prompt.ask, vw, amount);
    for (key, value) in says.lines {
        sheet.h += 3.0 * s;
        let key_w = if narrow { inner } else { 62.0 * s };
        sheet.texts.push((pad, sheet.h + 10.0 * s, vec![(key.into(), (Font::Ui, 13.0 * s, DIM_RAISED))], key_w));
        if narrow {
            sheet.h += 20.0 * s;
        }
        match value {
            Value::Lines(lines) => {
                for line in lines {
                    sheet.texts.push((vx, sheet.h + 10.0 * s, line, vw));
                    sheet.h += 20.0 * s;
                }
            }
            Value::Boxed(lines, notes) => {
                let top = sheet.h;
                let room = (vw - 24.0 * s).max(0.0);
                sheet.h += 6.0 * s;
                for line in lines {
                    sheet.texts.push((vx + 10.0 * s, sheet.h + 9.0 * s, line, room));
                    sheet.h += 18.0 * s;
                }
                sheet.h += 6.0 * s;
                if !notes.is_empty() {
                    sheet.rules.push(Rect::new(vx, sheet.h, vw, ui.hair));
                    sheet.h += 5.0 * s;
                    for note in notes {
                        sheet.texts.push((vx + 10.0 * s, sheet.h + 10.0 * s, note, room));
                        sheet.h += 20.0 * s;
                    }
                    sheet.h += 5.0 * s;
                }
                sheet.boxes.push(Rect::new(vx, top, vw, sheet.h - top));
            }
        }
    }
    sheet.h += 10.0 * s;
    // Nothing is kept of a private tab.
    let always = match prompt.ask {
        Ask::Site { .. } => true,
        Ask::Permission { .. } => !private,
        _ => false,
    };
    let mut answers: &[Button] = if always { &[DENY, ONCE, ALWAYS] } else { &[DENY, ONCE] };
    if let Some(cut) = says.cut {
        sheet.cut = true;
        answers = &[DENY];
        for line in wrap(ui, &vec![(cut.to_string(), (Font::Ui, 13.0 * s, ORANGE))], inner, TITLE_LINES, false).0 {
            sheet.texts.push((pad, sheet.h + 10.0 * s, line, inner));
            sheet.h += 20.0 * s;
        }
        sheet.h += 10.0 * s;
    }
    sheet.answers(ui, w, answers);
    sheet.h = (sheet.h + 13.0 * s).ceil();
    sheet
}

impl Sheet {
    /// The buttons, at the right, on as many rows as they need.
    fn answers(&mut self, ui: &mut Ui, w: f32, buttons: &[Button]) {
        let s = ui.s;
        let (pad, gap, h) = ((15.0 * s).min(w / 2.0), 8.0 * s, BUTTON_H * s);
        let inner = w - 2.0 * pad;
        let mut rows: Vec<(f32, Vec<(f32, Button)>)> = Vec::new();
        for b in buttons {
            let bw = b.width(ui).min(inner);
            match rows.last_mut() {
                Some((used, row)) if *used + gap + bw <= inner => {
                    *used += gap + bw;
                    row.push((bw, *b));
                }
                _ => rows.push((bw, vec![(bw, *b)])),
            }
        }
        for (k, (used, row)) in rows.into_iter().enumerate() {
            if k > 0 {
                self.h += gap;
            }
            let mut x = w - pad - used;
            for (bw, b) in row {
                self.buttons.push((Rect::new(x, self.h, bw, h), b));
                x += bw + gap;
            }
            self.h += h;
        }
    }
}

/// `e7 “Password”`, a very long name cut.
fn element(s: f32, id: u32, name: &str) -> Runs {
    let size = 13.0 * s;
    let mut out: Runs = vec![(format!("e{id}"), (Font::MonoBold, size * 0.95, TEXT))];
    let name = clean(name);
    let name = name.trim();
    if !name.is_empty() {
        out.push((format!(" “{}”", head(name, NAME_CHARS)), (Font::Ui, size, TEXT)));
    }
    out
}

/// What a prompt says, for values `vw` wide.
fn values(ui: &mut Ui, ask: &Ask, vw: f32, amount: Amount) -> Says {
    const ADDRESS: &str = "Make this pane bigger to read the whole address";
    const FILE: &str = "Make this pane bigger to read the whole name";
    const PATHS: &str = "Make this pane bigger to read where all the files are";
    const FORM: &str = "Make this pane bigger to read all that is sent";
    let s = ui.s;
    let plain = (Font::Ui, 13.0 * s, TEXT);
    let bold = (Font::MonoBold, 12.5 * s, TEXT);
    match ask {
        Ask::Site { link, from, url } => {
            let mut action: Runs = Vec::new();
            match link {
                Some((id, name)) => {
                    action.push(("Follow ".into(), plain));
                    action.extend(element(s, *id, name));
                }
                None => action.push(("Open an address".into(), plain)),
            }
            if !from.is_empty() {
                action.push((if link.is_some() { " on " } else { " from " }.into(), plain));
                action.push((clean(from), (Font::Mono, 12.5 * s, TEXT)));
            }
            let action = wrap(ui, &action, vw, FIELD_LINES + 1, false).0;
            let (cap, split) = amount.address(URL_LINES);
            let (shown, notes) = url_lines(ui, url, 12.0 * s, (vw - 24.0 * s).max(1.0), cap, split);
            let cut = (!notes.is_empty()).then_some(ADDRESS);
            Says { lines: vec![("Action", Value::Lines(action)), ("Opens", Value::Boxed(shown, notes))], cut }
        }
        Ask::Submit { id, name, key, submit } => {
            let press = key.map_or_else(|| "Press ".to_string(), |key| format!("Press {} in ", key.name()));
            let mut action: Runs = vec![(press, plain)];
            action.extend(element(s, *id, name));
            let action = wrap(ui, &action, vw, FIELD_LINES, false).0;
            let (cap, split) = amount.address(ACTION_LINES);
            let (mut to, notes) = url_lines(ui, &submit.action, 12.5 * s, vw.max(1.0), cap, split);
            let (fields, whole) = contents(ui, submit, vw, amount);
            let cut = match (whole, notes.is_empty()) {
                (true, true) => None,
                (true, false) => Some(ADDRESS),
                (false, _) => Some(FORM),
            };
            to.extend(notes);
            Says { lines: vec![("Action", Value::Lines(action)), ("Sends to", Value::Lines(to)), ("Contents", Value::Lines(fields))], cut }
        }
        Ask::Password { id, name, key, chars, host } => {
            let does = match key {
                Some(key) => format!("Press {} in ", key.name()),
                None => format!("Type {} into ", count(*chars, "hidden character")),
            };
            let mut action: Runs = vec![(does, plain)];
            action.extend(element(s, *id, name));
            let action = wrap(ui, &action, vw, FIELD_LINES, false).0;
            let host = clean(host);
            let (mut on, left) = wrap(ui, &vec![(host.clone(), bold)], vw, FIELD_LINES, true);
            if left > 0 {
                on = vec![vec![(keep_end(ui, &host, bold.0, bold.1, vw), bold)]];
            }
            Says { lines: vec![("Action", Value::Lines(action)), ("On", Value::Lines(on))], cut: None }
        }
        Ask::Download { name, host, .. } => {
            // The name's end says what kind of file it is, so all of it shows
            // or it cannot be allowed.
            let save: Runs = vec![(format!("Save “{}”", clean(name)), plain)];
            let (action, left) = wrap(ui, &save, vw, amount.address(ACTION_LINES).0, true);
            let from = vec![vec![(keep_end(ui, &clean(host), bold.0, bold.1, vw), bold)]];
            Says { lines: vec![("Action", Value::Lines(action)), ("From", Value::Lines(from))], cut: (left > 0).then_some(FILE) }
        }
        Ask::Files { id, name, at, files, host } => {
            let mut action: Runs = vec![("Click ".into(), plain)];
            match at {
                Some(at) => action.push((clean(at), plain)),
                None => action.extend(element(s, *id, name)),
            }
            let action = wrap(ui, &action, vw, FIELD_LINES, false).0;
            // Each with all of its path, or none can be given.
            let cap = amount.address(ACTION_LINES).0;
            let (mut paths, mut whole) = (Vec::new(), true);
            for file in files {
                let (lines, left) = wrap(ui, &vec![(clean(&file.to_string_lossy()), plain)], vw, cap, true);
                paths.extend(lines);
                if left > 0 || paths.len() > cap {
                    whole = false;
                    break;
                }
            }
            paths.truncate(cap);
            let to = vec![vec![(keep_end(ui, &clean(host), bold.0, bold.1, vw), bold)]];
            let lines = vec![("Action", Value::Lines(action)), (if files.len() > 1 { "Files" } else { "File" }, Value::Lines(paths)), ("To", Value::Lines(to))];
            Says { lines, cut: (!whole).then_some(PATHS) }
        }
        Ask::Permission { host, what } => {
            let action = wrap(ui, &vec![(format!("Let this site {what}"), plain)], vw, FIELD_LINES, false).0;
            let on = vec![vec![(keep_end(ui, &clean(host), bold.0, bold.1, vw), bold)]];
            Says { lines: vec![("Action", Value::Lines(action)), ("On", Value::Lines(on))], cut: None }
        }
    }
}

/// What a form would send, each field from a line of its own, and what did
/// not go in, in words; and whether everything did.
fn contents(ui: &mut Ui, submit: &Submit, vw: f32, amount: Amount) -> (Vec<Runs>, bool) {
    let s = ui.s;
    let note = (Font::Ui, 13.0 * s, ORANGE);
    if submit.fields.is_empty() {
        return (vec![vec![("Nothing".into(), (Font::Ui, 13.0 * s, DIM_RAISED))]], true);
    }
    let mut out: Vec<Runs> = Vec::new();
    let cap = match amount {
        Amount::Whole { cap, .. } => {
            for field in &submit.fields {
                let (lines, left) = wrap(ui, &field_runs(s, field), vw, cap, false);
                out.extend(lines);
                if left > 0 || out.len() > cap {
                    return (out, false);
                }
            }
            return (out, true);
        }
        Amount::Cut(lines) => lines,
    };
    let mut whole = true;
    for (i, field) in submit.fields.iter().enumerate() {
        let (mut lines, left) = wrap(ui, &field_runs(s, field), vw, FIELD_LINES, false);
        if left > 0 {
            whole = false;
            lines.push(vec![(format!("{} not shown", count(left, "more character")), note)]);
        }
        if i > 0 && out.len() + lines.len() > cap {
            let rest = &submit.fields[i..];
            let hidden = rest.iter().filter(|f| f.hidden).count();
            let mut says = format!("{} not shown", count(rest.len(), "more field"));
            if hidden > 0 {
                says.push_str(&format!(", {hidden} hidden"));
            }
            out.extend(wrap(ui, &vec![(says, note)], vw, 2, false).0);
            whole = false;
            break;
        }
        out.extend(lines);
    }
    (out, whole)
}

/// `e3 Page: “Present modes”`; a hidden field says so, and a password is
/// never spelled out.
fn field_runs(s: f32, field: &FormField) -> Runs {
    let size = 13.0 * s;
    let mut out: Runs = Vec::new();
    if let Some(id) = field.id {
        out.push((format!("e{id} "), (Font::MonoBold, size * 0.95, TEXT)));
    }
    if field.hidden {
        out.push(("hidden ".into(), (Font::UiMedium, size, ORANGE)));
    }
    let name = clean(&field.name);
    let name = if name.trim().is_empty() { "no name" } else { name.trim() };
    let value = if field.password { "a password, not shown".to_string() } else { format!("“{}”", clean(&field.value)) };
    out.push((format!("{name}: {value}"), (Font::Ui, size, TEXT)));
    out
}

/// `keys`: those of the buttons work now.
fn prompt(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, sheet: Sheet, keys: bool, index: usize) {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, r, 0.0, SURFACE_2);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, Mood::Waiting.bar().1);
    let at = |b: Rect| Rect { x: b.x + r.x, y: b.y + r.y, ..b };
    for b in sheet.boxes {
        framed(out, at(b), 7.0 * s, WINDOW, BORDER, hair);
    }
    for b in sheet.rules {
        quad(out, at(b), 0.0, BORDER);
    }
    for (x, cy, runs, max) in &sheet.texts {
        draw_runs(ui, out, r.x + x, r.y + cy, runs, *max);
    }
    if !keys {
        keyboard_hint(ui, out, r, &sheet.buttons);
    }
    for (b, button) in sheet.buttons {
        button.draw(ui, out, at(b), index, keys);
    }
}

/// How to get to the prompt from another pane, or from the address: left of the buttons, on the
/// lowest of their rows with room, without its words when they do not fit.
fn keyboard_hint(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, buttons: &[(Rect, Button)]) {
    let s = ui.s;
    let (keys, words) = (commands::keys(Action::WaitingPage), "Answer from the keyboard");
    let style = (Font::UiMedium, 13.0 * s, TEXT);
    let kw = keycap_width(ui, keys);
    let ww = ui.width(words, style.0, style.1);
    // The leftmost button of each row, from the highest.
    let mut rows: Vec<Rect> = Vec::new();
    for (b, _) in buttons {
        if rows.last().is_none_or(|l| l.y != b.y) {
            rows.push(*b);
        }
    }
    for need in [kw + 8.0 * s + ww, kw] {
        let Some(row) = rows.iter().rev().find(|b| b.x - 27.0 * s >= need) else {
            continue;
        };
        let (x, cy) = (r.x + 15.0 * s, r.y + row.y + row.h / 2.0);
        keycap(ui, out, x, cy, keys, DIM);
        if need > kw {
            text(out, x + kw + 8.0 * s, cy, words, style, None);
        }
        return;
    }
}

// The page's band when there is no page -------------------------------------

/// What an error page says: its glyph and colour, title, text and button.
struct Trouble {
    glyph: (Glyph, Rgba),
    title: String,
    text: Vec<String>,
    button: Button,
}

fn trouble(ui: &mut Ui, url: &str, failure: &Failure, max: f32) -> Trouble {
    let url = clean(url);
    let p = parts(&url);
    let whole = head(&url, LINE_CHARS);
    let host = keep_end(ui, if p.host.is_empty() { &whole } else { p.host }, Font::UiMedium, 16.0 * ui.s, max);
    let (glyph, title, text, button) = match failure {
        Failure::Refused if is_local(p.host) => {
            let port = port(p.host).1.unwrap_or(if p.before.starts_with("https") { "443" } else { "80" });
            ((Glyph::Server, DANGER), format!("Nothing on port {port}"), Vec::new(), TRY_AGAIN)
        }
        Failure::Refused => ((Glyph::Server, DANGER), format!("{host} refused the connection"), Vec::new(), TRY_AGAIN),
        Failure::Certificate(why) => {
            let text = vec![clean(why).trim().to_string(), "NyX does not open sites it can’t check.".into()];
            ((Glyph::Git(Icon::Warning), DANGER), "This site can’t prove who it is".into(), text, GO_BACK)
        }
        Failure::HostNotFound => {
            let text = vec!["Check the spelling of the address.".into()];
            ((Glyph::Git(Icon::Search), AMBER), format!("Can’t find {host}"), text, EDIT_ADDRESS)
        }
        Failure::Offline => ((Glyph::Git(Icon::Offline), AMBER), "You’re offline".into(), vec!["Pages on this Mac still open.".into()], TRY_AGAIN),
        Failure::Other(why) => {
            ((Glyph::Git(Icon::Warning), AMBER), "This page didn’t load".into(), vec![clean(why).trim().to_string()], TRY_AGAIN)
        }
    };
    Trouble { glyph, title, text, button }
}

fn error_page(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, narrow: bool, index: usize, url: &str, failure: &Failure) {
    let s = ui.s;
    quad(out, r, 0.0, SURFACE_1);
    let pad = if narrow { 14.0 } else { 28.0 } * s;
    let (x, max) = (r.x + pad, r.w - 2.0 * pad);
    let bh = 28.0 * s;
    if max <= 0.0 || bh > r.h {
        return;
    }
    let t = trouble(ui, url, failure, max);
    let title = wrap(ui, &vec![(t.title, (Font::UiMedium, 16.0 * s, TEXT))], max, 4, false).0;
    let mut body = Vec::new();
    for says in t.text {
        body.extend(wrap(ui, &vec![(says, (Font::Ui, 13.5 * s, TEXT_2))], max, 4, false).0);
    }
    // A short band loses the picture, then the text, then the title.
    let mut h = bh;
    let title_h = title.len() as f32 * 20.0 * s + 14.0 * s;
    let body_h = if body.is_empty() { 0.0 } else { 8.0 * s + body.len() as f32 * 20.0 * s };
    let mut fits = |part: f32| {
        let fits = h + part <= r.h;
        if fits {
            h += part;
        }
        fits
    };
    let titled = fits(title_h);
    let told = titled && fits(body_h);
    let pictured = told && fits(30.0 * s);
    let mut y = r.y + (r.h - h) / 2.0;
    if pictured {
        if max >= 22.0 * s {
            glyph(out, t.glyph.0, x, y, 22.0 * s, t.glyph.1);
        }
        y += 30.0 * s;
    }
    if titled {
        for line in &title {
            draw_runs(ui, out, x, y + 10.0 * s, line, max);
            y += 20.0 * s;
        }
        if told && !body.is_empty() {
            y += 8.0 * s;
            for line in &body {
                draw_runs(ui, out, x, y + 10.0 * s, line, max);
                y += 20.0 * s;
            }
        }
        y += 14.0 * s;
    }
    let w = t.button.width(ui).min(max);
    t.button.draw(ui, out, Rect::new(x, y, w, bh), index, true);
}

// The log and the status line -----------------------------------------------

/// A step's word, glyph and colour.
fn verb(v: Verb) -> (&'static str, Glyph, Rgba) {
    match v {
        Verb::Open => ("Open", Glyph::Globe, PURPLE),
        Verb::Click => ("Click", Glyph::Pointer, PURPLE),
        Verb::Type => ("Type", Glyph::Letter, PURPLE),
        Verb::Press => ("Press", Glyph::Letter, PURPLE),
        Verb::Read => ("Read", Glyph::Lines, PURPLE),
        Verb::Scroll => ("Scroll", Glyph::Lines, PURPLE),
        Verb::Wait => ("Wait", Glyph::Lines, PURPLE),
        Verb::Ask => ("Ask", Glyph::Ask, ORANGE),
        Verb::You => ("You", Glyph::Person, MINT),
        Verb::Back => ("Back", Glyph::Back, PURPLE),
        Verb::Forward => ("Forward", Glyph::Forward, PURPLE),
        Verb::Reload => ("Reload", Glyph::Reload, PURPLE),
        Verb::Shot => ("Shot", Glyph::Picture, PURPLE),
    }
}

/// The last steps: three lines, or one without its time and note when that
/// is all the band has room for.
fn log_strip(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, log: &[LogLine]) {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, Rect::new(r.x, r.y, r.w, hair), 0.0, BORDER);
    if r.h < LOG_H * s - 1.0 {
        let Some(line) = log.last() else { return };
        let (_, g, c) = verb(line.verb);
        let cy = r.y + (r.h + hair) / 2.0;
        if r.w >= 33.0 * s {
            glyph(out, g, r.x + 10.0 * s, cy - 6.5 * s, 13.0 * s, c);
        }
        draw_runs(ui, out, r.x + 30.0 * s, cy, &with_refs(&line.text, 12.0 * s, TEXT_2), r.w - 40.0 * s);
        return;
    }
    let shown = &log[log.len().saturating_sub(LOG_ROWS)..];
    let mut cy = r.y + hair + (5.0 + LOG_ROW / 2.0) * s;
    for (k, line) in shown.iter().enumerate() {
        let (word, g, c) = verb(line.verb);
        let mut x = r.x + 12.0 * s;
        let mut end = r.x + r.w - 12.0 * s;
        text(out, x, cy, format!("{:02}:{:02}", line.at.0, line.at.1), (Font::Mono, 11.5 * s, DIM), Some(42.0 * s));
        x += 47.0 * s;
        glyph(out, g, x, cy - 6.5 * s, 13.0 * s, c);
        x += 22.0 * s;
        text(out, x, cy, word, (Font::UiMedium, 12.5 * s, c), Some(66.0 * s));
        x += 71.0 * s;
        let note = clean(&line.note);
        let nw = ui.width(&note, Font::Ui, 12.0 * s);
        if !note.is_empty() && end - nw - 9.0 * s - x >= 60.0 * s {
            text(out, end - nw, cy, note, (Font::Ui, 12.0 * s, DIM), None);
            end -= nw + 9.0 * s;
        }
        let color = if k + 1 == shown.len() { TEXT } else { TEXT_2 };
        draw_runs(ui, out, x, cy, &with_refs(&line.text, 12.5 * s, color), end - x);
        cy += LOG_ROW * s;
    }
}

fn status_line(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, view: &View, says: &str) {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, Rect::new(r.x, r.y, r.w, hair), 0.0, BORDER);
    if view.loading {
        let t = if view.progress.is_finite() { view.progress.clamp(0.0, 1.0) as f32 } else { 0.0 };
        quad(out, Rect::new(r.x, r.y, r.w * t, 2.0 * s), 0.0, BLUE);
    }
    let cy = r.y + (r.h + hair) / 2.0;
    let mood = Mood::of(view);
    let c = mood.ink();
    let (word, mono) = ((Font::UiMedium, 12.0 * s, c), (Font::MonoBold, 12.0 * 0.94 * s, c));
    let who: Runs = match (mood, view.driver) {
        (Mood::Waiting, _) => vec![("Needs you".into(), word)],
        (_, Driver::Paused(name)) => vec![("You · ".into(), word), (clean(name), mono), (" paused".into(), word)],
        (_, Driver::Agent(name)) => vec![(clean(name), mono)],
        (_, Driver::Person) => vec![("You".into(), word)],
    };
    let side = (12.0 * s).min(r.w / 2.0);
    let (left, right) = (r.x + side, r.x + r.w - side);
    let room = right - left;
    let glyph_w = if room >= 50.0 * s { 18.0 * s } else { 0.0 };
    let w = runs_width(ui, &who).min(room - glyph_w);
    let x = right - w;
    if glyph_w > 0.0 {
        glyph(out, mood.glyph(), x - glyph_w, cy - 6.5 * s, 13.0 * s, c);
    }
    draw_runs(ui, out, x, cy, &who, w);
    let status = head(&clean(says), LINE_CHARS);
    let max = x - glyph_w - 10.0 * s - left;
    if !status.is_empty() && max >= 16.0 * s {
        text_cut(ui, out, left, cy, &status, (Font::Mono, 11.5 * s, DIM), max);
    }
}

// Glyphs --------------------------------------------------------------------

/// The design's stroke icons of a web pane. Those the Git panel has too
/// are drawn by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Glyph {
    Git(Icon),
    Back,
    Forward,
    Reload,
    External,
    Globe,
    /// A server on this Mac.
    Server,
    Robot,
    Person,
    Ask,
    Pointer,
    Letter,
    Lines,
    Picture,
}

/// `g` in a square of `size` with its top left at (`x`, `y`), on the same
/// 24 unit grid as the design's drawings.
pub(super) fn glyph(out: &mut Vec<Prim>, g: Glyph, x: f32, y: f32, size: f32, c: Rgba) {
    let mut p = Pen { out, x, y, u: size / 24.0, c };
    match g {
        Glyph::Git(icon) => widgets::icon(p.out, icon, x, y, size, c),
        Glyph::Back => p.line(&[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)]),
        Glyph::Forward => p.line(&[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)]),
        Glyph::Reload => {
            // Seven eighths of a circle, clockwise from the right.
            let arc: Vec<(f32, f32)> =
                (0..=21).map(|k| (k as f32 * 15.0).to_radians()).map(|a| (12.0 + 7.0 * a.cos(), 12.0 + 7.0 * a.sin())).collect();
            p.line(&arc);
            p.line(&[(19.0, 4.0), (19.0, 8.0), (15.0, 8.0)]);
        }
        Glyph::External => {
            p.line(&[(14.0, 4.0), (20.0, 4.0), (20.0, 10.0)]);
            p.line(&[(20.0, 4.0), (11.0, 13.0)]);
            p.line(&[(18.0, 14.0), (18.0, 20.0), (4.0, 20.0), (4.0, 6.0), (10.0, 6.0)]);
        }
        Glyph::Globe => {
            p.rect(3.5, 3.5, 17.0, 17.0, 8.5);
            p.line(&[(3.5, 12.0), (20.5, 12.0)]);
            p.line(&[(12.0, 3.5), (8.0, 12.0), (12.0, 20.5), (16.0, 12.0), (12.0, 3.5)]);
        }
        Glyph::Server => {
            for top in [5.0, 13.0] {
                p.rect(4.0, top, 16.0, 6.0, 2.0);
                p.line(&[(8.0, top + 3.0), (9.0, top + 3.0)]);
            }
        }
        Glyph::Robot => {
            p.rect(4.0, 6.0, 16.0, 12.0, 3.0);
            p.line(&[(8.0, 11.0), (8.0, 13.0)]);
            p.line(&[(16.0, 11.0), (16.0, 13.0)]);
            p.line(&[(12.0, 3.0), (12.0, 6.0)]);
        }
        Glyph::Person => {
            p.rect(8.5, 4.5, 7.0, 7.0, 3.5);
            p.line(&[(5.0, 20.0), (5.0, 17.0), (19.0, 17.0), (19.0, 20.0)]);
        }
        Glyph::Ask => {
            p.rect(4.0, 4.0, 16.0, 16.0, 8.0);
            p.line(&[(12.0, 7.6), (12.0, 13.2)]);
            p.line(&[(12.0, 16.2), (12.0, 16.2)]);
        }
        Glyph::Pointer => p.line(&[(6.0, 4.0), (18.0, 11.0), (13.0, 13.0), (11.0, 18.0), (6.0, 4.0)]),
        Glyph::Letter => {
            p.line(&[(5.0, 6.0), (19.0, 6.0)]);
            p.line(&[(12.0, 6.0), (12.0, 19.0)]);
        }
        Glyph::Lines => {
            p.line(&[(5.0, 6.0), (19.0, 6.0)]);
            p.line(&[(5.0, 11.0), (19.0, 11.0)]);
            p.line(&[(5.0, 16.0), (14.0, 16.0)]);
        }
        Glyph::Picture => {
            p.rect(4.0, 5.0, 16.0, 14.0, 2.5);
            p.line(&[(5.0, 17.0), (10.0, 11.0), (14.0, 15.0), (16.0, 13.0), (19.0, 16.0)]);
        }
    }
}

/// Draws strokes 2 units wide on a 24 unit grid.
pub(super) struct Pen<'a> {
    pub(super) out: &'a mut Vec<Prim>,
    pub(super) x: f32,
    pub(super) y: f32,
    /// Pixels per unit.
    pub(super) u: f32,
    pub(super) c: Rgba,
}

impl Pen<'_> {
    /// The edge of a rounded rect.
    pub(super) fn rect(&mut self, gx: f32, gy: f32, gw: f32, gh: f32, gr: f32) {
        let u = self.u;
        let r = Rect::new(self.x + (gx - 1.0) * u, self.y + (gy - 1.0) * u, (gw + 2.0) * u, (gh + 2.0) * u);
        framed(self.out, r, (gr + 1.0) * u, NONE, self.c, 2.0 * u);
    }

    /// Strokes through `points`, with round ends: level and upright ones in
    /// one piece, slanted ones as dots along them.
    pub(super) fn line(&mut self, points: &[(f32, f32)]) {
        let (w, x, y, u) = (2.0 * self.u, self.x, self.y, self.u);
        let at = |(gx, gy): (f32, f32)| (x + gx * u, y + gy * u);
        for pair in points.windows(2) {
            let (a, b) = (at(pair[0]), at(pair[1]));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            if dx.abs() < 0.01 || dy.abs() < 0.01 {
                let r = Rect::new(a.0.min(b.0) - w / 2.0, a.1.min(b.1) - w / 2.0, dx.abs() + w, dy.abs() + w);
                quad(self.out, r, w / 2.0, self.c);
                continue;
            }
            let steps = (dx.hypot(dy) / (w * 0.35)).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                quad(self.out, Rect::new(a.0 + dx * t - w / 2.0, a.1 + dy * t - w / 2.0, w, w), w / 2.0, self.c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{FakeMeasure as Fake, Label};
    use crate::tabs::Rename;

    /// What a `View` borrows, with a page the person opened to start from.
    struct Page {
        url: String,
        secure: bool,
        loading: bool,
        back: bool,
        forward: bool,
        editing: Option<Rename>,
        driver: Driver,
        profile: Profile,
        engine: Engine,
        last: String,
        now: String,
        prompt: Option<Prompt>,
        log: Vec<LogLine>,
        shown: Shown,
    }

    impl Page {
        fn person() -> Page {
            Page {
                url: "https://docs.nyx.test/surface/modes".into(),
                secure: true,
                loading: false,
                back: true,
                forward: false,
                editing: None,
                driver: Driver::Person,
                profile: Profile::Person,
                engine: Engine::WebKit,
                last: String::new(),
                now: String::new(),
                prompt: None,
                log: Vec::new(),
                shown: Shown::Page,
            }
        }

        fn driven() -> Page {
            let step = |verb, text: &str, note: &str| LogLine { at: (14, 6), verb, text: text.into(), note: note.into() };
            Page {
                driver: Driver::Agent("claude".into()),
                profile: Profile::Agent,
                last: "read the page".into(),
                now: "click e14".into(),
                log: vec![
                    step(Verb::Open, "docs.nyx.test/surface", "ok"),
                    step(Verb::Click, "e3 “Present modes”", "ok"),
                    step(Verb::Read, "the page, 1 reference", "ok"),
                    step(Verb::Click, "e14 “Fallback order”", "now"),
                ],
                ..Page::person()
            }
        }

        fn asking(ask: Ask) -> Page {
            Page { prompt: Some(Prompt { id: 2, ask }), ..Page::driven() }
        }

        fn failed(url: &str, failure: Failure) -> Page {
            Page { secure: false, shown: Shown::Failed { url: url.into(), failure }, ..Page::person() }
        }

        fn view(&self) -> View<'_> {
            View {
                url: &self.url,
                title: "Present modes",
                secure: self.secure,
                loading: self.loading,
                progress: 0.4,
                can_back: self.back,
                can_forward: self.forward,
                editing: self.editing.as_ref(),
                driver: &self.driver,
                profile: self.profile,
                engine: self.engine,
                last: &self.last,
                now: &self.now,
                prompt: self.prompt.as_ref(),
                log: &self.log,
                shown: &self.shown,
                status: "Loaded",
                dialog: false,
            }
        }
    }

    struct Drawn {
        labels: Vec<Label>,
        quads: Vec<crate::scene::Quad>,
        hits: Vec<(Rect, Hit)>,
        caret: Option<Rect>,
    }

    impl Drawn {
        /// Every label, in the order drawn, with nothing between them.
        fn text(&self) -> String {
            self.labels.iter().map(|l| l.text.as_str()).collect()
        }

        fn has(&self, hit: Hit) -> bool {
            self.hits.iter().any(|(_, h)| *h == hit)
        }
    }

    fn drawn(page: &Page, pane: Rect, scale: f32, focused: bool) -> Drawn {
        drawn_with(page, &Extras::default(), pane, scale, focused)
    }

    fn drawn_with(page: &Page, extras: &Extras, pane: Rect, scale: f32, focused: bool) -> Drawn {
        drawn_as(page, extras, pane, scale, (focused, focused))
    }

    /// `focus`: whether the pane has it, and whether it has the keys.
    fn drawn_as(page: &Page, extras: &Extras, pane: Rect, scale: f32, focus: (bool, bool)) -> Drawn {
        let mut m = Fake;
        let mut ui = Ui {
            s: scale,
            hair: scale.round().max(1.0),
            hover: Hit::None,
            m: &mut m,
            under: Vec::new(),
            over: Vec::new(),
            hits: Vec::new(),
            caret: None,
        };
        draw(&mut ui, pane, focus, 3, &page.view(), extras);
        let (mut labels, mut quads) = (Vec::new(), Vec::new());
        assert!(ui.over.is_empty(), "nothing over the palettes");
        for p in ui.under {
            match p {
                Prim::Label(l) => labels.push(l),
                Prim::Quad(q) => quads.push(q),
            }
        }
        Drawn { labels, quads, hits: ui.hits, caret: ui.caret }
    }

    fn pane(w: f32, h: f32) -> Rect {
        Rect::new(10.0, 20.0, w, h)
    }

    fn bands_of(page: &Page, pane: Rect, scale: f32) -> Bands {
        bands(pane, &page.view(), &Extras::default(), scale, &mut Fake)
    }

    fn site(url: &str) -> Ask {
        Ask::Site { link: Some((21, "Adapter list".into())), from: "docs.nyx.test".into(), url: url.into() }
    }

    fn field(id: Option<u32>, name: &str, value: &str, hidden: bool, password: bool) -> FormField {
        FormField { id, name: name.into(), value: value.into(), hidden, password }
    }

    fn form(fields: Vec<FormField>) -> Ask {
        let submit = Submit { action: "https://docs.nyx.test/report".into(), method: "post".into(), fields };
        Ask::Submit { id: 5, name: "Send report".into(), key: None, submit }
    }

    fn download(name: &str) -> Ask {
        Ask::Download { name: name.into(), host: "files.nyx.test".into(), by_page: false }
    }

    fn sent(name: &str) -> Ask {
        Ask::Download { name: name.into(), host: "files.nyx.test".into(), by_page: true }
    }

    fn give(files: &[&str]) -> Ask {
        let files = files.iter().map(|f| f.into()).collect();
        Ask::Files { id: 5, name: "Upload".into(), at: None, files, host: "docs.nyx.test".into() }
    }

    fn camera(host: &str) -> Ask {
        Ask::Permission { host: host.into(), what: "use your camera" }
    }

    fn every_state() -> Vec<Page> {
        let long = format!("https://gpu-notes.example/adapters?note={}", "x%3D".repeat(300));
        let fields = (0..40).map(|i| field(Some(i), &format!("Field {i}"), "some words to send along", i % 3 == 0, i == 4)).collect();
        vec![
            Page::person(),
            Page { url: String::new(), shown: Shown::Blank, ..Page::person() },
            Page { profile: Profile::Agent, loading: true, ..Page::person() },
            Page { editing: Some(Rename::new("https://docs.nyx.test/surface/modes", true)), ..Page::person() },
            Page::driven(),
            Page { driver: Driver::Paused("claude".into()), now: "you edited e4".into(), ..Page::driven() },
            Page::asking(site("https://gpu-notes.example/adapters?from=docs.nyx.test/surface/modes&show=metal")),
            Page::asking(site(&long)),
            Page::asking(form(fields)),
            Page::asking(Ask::Password { id: 7, name: "Password".into(), key: None, chars: 14, host: "docs.nyx.test".into() }),
            Page::asking(download("report.pdf")),
            Page::asking(give(&["/Users/me/a.png"])),
            Page::asking(give(&["/Users/me/a folder/a.png"; 60])),
            Page::asking(download(&"very-long-name-".repeat(200))),
            Page { prompt: Some(Prompt { id: 2, ask: camera("maps.nyx.test") }), ..Page::person() },
            Page { prompt: Some(Prompt { id: 2, ask: sent("report.pdf") }), ..Page::person() },
            Page::failed("http://localhost:3000/", Failure::Refused),
            Page::failed("https://old.nyx.test/", Failure::Certificate("The certificate for old.nyx.test expired on 2 November.".into())),
            Page::failed("https://docs.nyx.tset/", Failure::HostNotFound),
            Page::failed("https://docs.nyx.test/", Failure::Offline),
            Page::failed("https://docs.nyx.test/", Failure::Other("The answer made no sense.".into())),
        ]
    }

    const WIDTHS: [f32; 14] = [0.0, 1.0, 3.0, 20.0, 60.0, 110.0, 180.0, 236.0, 300.0, 343.0, 345.0, 430.0, 744.0, 1600.0];
    const HEIGHTS: [f32; 13] = [0.0, 1.0, 3.0, 26.0, 50.0, 90.0, 130.0, 180.0, 240.0, 318.0, 450.0, 800.0, 1400.0];

    #[test]
    fn bands_fill_the_pane_in_order_at_any_size() {
        for (n, page) in every_state().iter().enumerate() {
            for scale in [1.0, 1.5, 2.0] {
                for (w, h) in WIDTHS.iter().flat_map(|w| HEIGHTS.iter().map(move |h| (*w, *h))) {
                    let p = pane(w, h);
                    let b = bands_of(page, p, scale);
                    let all = [Some(b.address), b.driver, b.prompt, Some(b.page), b.log, Some(b.status)];
                    let edge = (2.0 * scale).min(w / 2.0).min(h / 2.0);
                    let mut y = p.y + edge;
                    for r in all.into_iter().flatten() {
                        assert!(r.w >= 0.0 && r.h >= 0.0, "state {n}, {w}x{h}: {b:?}");
                        assert!((r.y - y).abs() < 0.01, "state {n}, {w}x{h}: no gap and no overlap: {b:?}");
                        assert!(r.x >= p.x && r.x + r.w <= p.x + p.w + 0.01, "state {n}, {w}x{h}: {b:?}");
                        y += r.h;
                    }
                    assert!((y - (p.y + h - edge)).abs() < 0.05, "state {n}, {w}x{h}: the page has all that is left: {b:?}");
                }
            }
        }
    }

    #[test]
    fn nothing_is_drawn_over_the_page_or_out_of_the_pane() {
        for (n, page) in every_state().iter().enumerate() {
            let failed = matches!(page.shown, Shown::Failed { .. });
            for (w, h) in WIDTHS.iter().flat_map(|w| HEIGHTS.iter().map(move |h| (*w, *h))) {
                let p = pane(w, h);
                let band = bands_of(page, p, 2.0).page;
                let d = drawn(page, p, 2.0, false);
                let inside = |r: &Rect| r.x >= p.x - 0.6 && r.y >= p.y - 0.6 && r.x + r.w <= p.x + w + 0.6 && r.y + r.h <= p.y + h + 0.6;
                let crosses = |r: &Rect| {
                    r.x + 0.1 < band.x + band.w && band.x + 0.1 < r.x + r.w && r.y + 0.1 < band.y + band.h && band.y + 0.1 < r.y + r.h
                };
                for q in &d.quads {
                    assert!(inside(&q.rect), "state {n}, {w}x{h}: {q:?}");
                    assert!(q.rect == p || q.rect == band || failed || !crosses(&q.rect), "state {n}, {w}x{h}: {q:?}");
                }
                for (r, hit) in &d.hits {
                    assert!(inside(r), "state {n}, {w}x{h}: {hit:?} {r:?}");
                    assert!(failed || !crosses(r), "state {n}, {w}x{h}: {hit:?} {r:?}");
                }
                for l in &d.labels {
                    let lw = Fake.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
                    let r = Rect::new(l.x, l.y - l.size / 2.0, lw, l.size);
                    assert!(inside(&r), "state {n}, {w}x{h}: {l:?}");
                    assert!(failed || !crosses(&r), "state {n}, {w}x{h}: {l:?}");
                }
            }
        }
    }

    /// The hits of a wide pane, without its address row.
    fn answers(page: &Page) -> Vec<Hit> {
        let row = |h: &Hit| matches!(h, Hit::WebBack(_) | Hit::WebForward(_) | Hit::WebReload(_) | Hit::WebAddress(_) | Hit::WebSystem(_) | Hit::WebClose(_) | Hit::WebEngine(_));
        drawn(page, pane(744.0, 800.0), 1.0, true).hits.into_iter().map(|h| h.1).filter(|h| !row(h)).collect()
    }

    #[test]
    fn each_state_has_its_buttons_and_no_others() {
        assert_eq!(answers(&Page::person()), []);
        assert_eq!(answers(&Page { profile: Profile::Agent, ..Page::person() }), [], "nobody to hand it to");
        assert_eq!(answers(&Page::driven()), [Hit::WebTakeOver(3)]);
        assert_eq!(answers(&Page { driver: Driver::Paused("codex".into()), ..Page::driven() }), [Hit::WebHandBack(3)]);
        assert_eq!(
            answers(&Page::asking(site("https://gpu-notes.example/"))),
            [Hit::WebTakeOver(3), Hit::WebDeny(3), Hit::WebOnce(3), Hit::WebAlways(3)]
        );
        let two = [Hit::WebTakeOver(3), Hit::WebDeny(3), Hit::WebOnce(3)];
        assert_eq!(answers(&Page::asking(form(vec![]))), two, "a form is asked about every time");
        assert_eq!(answers(&Page::asking(Ask::Password { id: 7, name: "Password".into(), key: None, chars: 14, host: "a.test".into() })), two);
        assert_eq!(answers(&Page::failed("http://localhost:3000/", Failure::Refused)), [Hit::WebRetry(3)]);
        assert_eq!(answers(&Page::failed("https://a.test/", Failure::Offline)), [Hit::WebRetry(3)]);
        assert_eq!(answers(&Page::failed("https://a.test/", Failure::Certificate(String::new()))), []);
    }

    #[test]
    fn back_and_forward_answer_only_when_they_lead_somewhere() {
        let at = |back, forward| drawn(&Page { back, forward, ..Page::person() }, pane(744.0, 500.0), 2.0, true);
        let d = at(true, false);
        assert!(d.has(Hit::WebBack(3)) && !d.has(Hit::WebForward(3)));
        assert!(d.has(Hit::WebReload(3)) && d.has(Hit::WebAddress(3)) && d.has(Hit::WebSystem(3)));
        let d = at(false, true);
        assert!(!d.has(Hit::WebBack(3)) && d.has(Hit::WebForward(3)));
    }

    #[test]
    fn every_page_can_be_closed_at_any_width() {
        for (n, page) in every_state().iter().enumerate() {
            for w in [180.0, 236.0, 430.0, 744.0] {
                let d = drawn(page, pane(w, 800.0), 1.0, false);
                let at = |hit| d.hits.iter().find(|h| h.1 == hit).map(|h| h.0);
                let close = at(Hit::WebClose(3)).unwrap_or_else(|| panic!("state {n}, {w}: no way to close it"));
                assert_eq!(close.w, 26.0, "state {n}, {w}");
                // The last of its row, and over nothing else in it.
                for (r, hit) in d.hits.iter().filter(|h| h.1 != Hit::WebClose(3) && h.0.y < close.y + close.h) {
                    assert!(r.x + r.w <= close.x, "state {n}, {w}: {hit:?} {r:?}");
                }
            }
        }
    }

    #[test]
    fn a_plain_page_has_only_its_address_and_status() {
        let b = bands_of(&Page::person(), pane(744.0, 800.0), 1.0);
        assert_eq!((b.address.h, b.driver, b.prompt, b.log, b.status.h), (40.0, None, None, None, 27.0));
        let b = bands_of(&Page::driven(), pane(744.0, 800.0), 1.0);
        assert_eq!((b.driver.unwrap().h, b.log.unwrap().h), (58.0, 86.0));
        let b = bands_of(&Page { log: Vec::new(), ..Page::driven() }, pane(744.0, 800.0), 1.0);
        assert_eq!(b.log, None);
    }

    #[test]
    fn the_log_shows_the_last_three_steps() {
        let t = drawn(&Page::driven(), pane(744.0, 800.0), 1.0, true).text();
        assert!(!t.contains("docs.nyx.test/surfaceok"), "{t}");
        assert!(t.contains("14:06Clickok") && t.contains("Read") && t.contains("14:06Clicknow"), "{t}");
    }

    #[test]
    fn the_narrowest_pane_keeps_the_domain_the_driver_and_take_over() {
        let d = drawn(&Page::driven(), pane(236.0, 318.0), 1.0, true);
        let t = d.text();
        assert!(t.contains("docs.nyx.test") && t.contains("claude"), "{t}");
        assert!(!t.contains("/surface"), "the path goes: {t}");
        assert!(d.has(Hit::WebTakeOver(3)) && d.has(Hit::WebAddress(3)));
        assert!(!d.has(Hit::WebBack(3)) && !d.has(Hit::WebReload(3)));
        let b = bands_of(&Page::driven(), pane(236.0, 318.0), 1.0);
        assert_eq!((b.driver.unwrap().h, b.log.unwrap().h), (44.0, 28.0));
    }

    #[test]
    fn a_long_host_loses_its_start_and_never_its_end() {
        let url = "https://accounts.bank.test.sign-in.secure.deep.shell.example.test:8443/a/long/path";
        for w in [150.0, 180.0, 236.0, 300.0, 345.0, 400.0, 600.0, 900.0] {
            let d = drawn(&Page { url: url.into(), ..Page::person() }, pane(w, 300.0), 1.0, true);
            let host = d.labels.iter().find(|l| l.font == Font::MonoBold && l.size == 12.5).expect("the host is drawn");
            assert!(host.text.ends_with("test:8443"), "{w}: {}", host.text);
            assert!(Fake.text_width(&host.text, host.font, host.size) <= host.max_width.unwrap() + 0.6, "{w}: the renderer does not cut it");
            let whole = !host.text.starts_with('…');
            assert!(whole || !d.text().contains("/a"), "{w}: the path goes first");
        }
    }

    #[test]
    fn addresses_come_apart_where_a_browser_takes_them_apart() {
        let host = |url| parts(url).host;
        assert_eq!(parts("https://a.test/b?c"), Parts { before: "https://", host: "a.test", path: "/b?c" });
        assert_eq!(host("https://bank.test@evil.test/"), "evil.test", "what is before the @ is no host");
        assert_eq!(host("https://evil.test?@bank.test"), "evil.test");
        assert_eq!(host("https://evil.test\\@bank.test/"), "evil.test");
        assert_eq!(parts("about:blank").host, "");
        assert_eq!(host("HTTPS://a.test/"), "a.test");
        assert_eq!(host("blob:https://a.test/1"), "a.test");
        for none in ["about:blank?://bank.test/", "data:text/html,://bank.test/", "é://bank.test/", "http:/", ""] {
            assert_eq!(parts(none), Parts { path: none, ..Parts::default() }, "names no site");
        }
        assert!(is_local("localhost:3000") && is_local("127.0.0.1") && is_local("[::1]:80") && is_local("app.localhost"));
        assert!(!is_local("localhost.evil.test") && !is_local("127.0.0.1.evil.test") && !is_local("notlocalhost"));
    }

    #[test]
    fn a_new_sites_address_is_shown_whole() {
        let url = "https://gpu-notes.example/adapters?from=docs.nyx.test/surface/modes&show=metal";
        for w in [236.0, 430.0, 744.0] {
            let d = drawn(&Page::asking(site(url)), pane(w, 900.0), 1.0, true);
            assert!(d.text().contains(url), "{w}: {}", d.text());
            assert!(!d.text().contains("not shown"));
        }
        let t = drawn(&Page::asking(site(url)), pane(744.0, 900.0), 1.0, true).text();
        assert!(t.contains("Let claude open a new site?") && t.contains("Follow e21 “Adapter list” on docs.nyx.test"), "{t}");
    }

    #[test]
    fn a_very_long_address_says_how_much_is_left_and_where_it_leads() {
        let long = format!("https://gpu-notes.example/{}", "a".repeat(3000));
        let d = drawn(&Page::asking(site(&long)), pane(744.0, 900.0), 1.0, true);
        let shown: usize = d.labels.iter().filter(|l| l.size == 12.0 && l.font != Font::UiMedium).map(|l| l.text.chars().count()).sum();
        let t = d.text();
        // "ok" and the like are of that size too, so count what is said.
        let left: usize = t.split(" more characters").next().unwrap().rsplit(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap();
        assert!(left > 2000 && left + shown >= long.len(), "{left} {shown}");
        // The real host is named even when a user name pushes it out.
        let trick = format!("https://bank.test.{}@evil.example/", "a".repeat(3000));
        let t = drawn(&Page::asking(site(&trick)), pane(744.0, 900.0), 1.0, true).text();
        assert!(t.contains("The site is evil.example"), "{t}");
    }

    /// The answers a prompt offers in a pane: refuse, allow once, always.
    fn offers(ask: &Ask, w: f32, h: f32) -> (bool, bool, bool) {
        let d = drawn(&Page::asking(ask.clone()), pane(w, h), 1.0, true);
        (d.has(Hit::WebDeny(3)), d.has(Hit::WebOnce(3)), d.has(Hit::WebAlways(3)))
    }

    #[test]
    fn a_new_site_is_allowed_only_when_its_whole_address_shows() {
        let sent: String = (0..300).map(|i| format!("&k{i}=v{i}")).collect();
        for url in [format!("https://gpu-notes.example/{}Z", "a".repeat(3000)), format!("https://gpu-notes.example/?a=1{sent}&end=Z")] {
            let ask = site(&url);
            assert_eq!(offers(&ask, 744.0, 600.0), (true, false, false));
            let t = drawn(&Page::asking(ask.clone()), pane(744.0, 600.0), 1.0, true).text();
            assert!(t.contains("not shown") && t.contains("Make this pane bigger to read the whole address"), "{t}");
            // More room than eight lines is used when the address needs it.
            assert_eq!(offers(&ask, 744.0, 1400.0), (true, true, true));
            for h in (100..1600).step_by(20) {
                for w in [236.0, 430.0, 744.0] {
                    let d = drawn(&Page::asking(ask.clone()), pane(w, h as f32), 1.0, true);
                    let whole = d.text().contains(&url);
                    assert_eq!((d.has(Hit::WebOnce(3)), d.has(Hit::WebAlways(3))), (whole, whole), "{w}x{h}");
                }
            }
        }
    }

    #[test]
    fn a_form_is_allowed_only_when_all_it_sends_shows() {
        let many = form((0..30).map(|i| field(None, &format!("h{i}"), "1", true, false)).collect());
        let long = form(vec![field(Some(1), "Story", &format!("{}end", "word ".repeat(300)), false, false)]);
        let mut far = form(vec![field(Some(1), "Page", "Present modes", false, false)]);
        if let Ask::Submit { submit, .. } = &mut far {
            submit.action = format!("https://docs.nyx.test/report?{}", "x".repeat(2000));
        }
        for (ask, says) in [(many, "read all that is sent"), (long, "read all that is sent"), (far, "read the whole address")] {
            assert_eq!(offers(&ask, 744.0, 450.0), (true, false, false), "{says}");
            let t = drawn(&Page::asking(ask.clone()), pane(744.0, 450.0), 1.0, true).text();
            assert!(t.contains("not shown") && t.contains(says), "{t}");
            assert_eq!(offers(&ask, 744.0, 1200.0), (true, true, false), "{says}");
            assert!(!drawn(&Page::asking(ask), pane(744.0, 1200.0), 1.0, true).text().contains("not shown"));
        }
    }

    #[test]
    fn a_form_lists_its_hidden_fields_and_never_a_password() {
        let ask = form(vec![
            field(Some(3), "Page", "Present modes", false, false),
            field(None, "csrf", "abc123", true, false),
            field(Some(6), "Secret", "hunter2", false, true),
            field(None, "old", "hunter3", true, true),
        ]);
        for w in [236.0, 744.0] {
            let t = drawn(&Page::asking(ask.clone()), pane(w, 1200.0), 1.0, true).text();
            for says in ["e3 Page: “Present modes”", "hidden csrf: “abc123”", "e6 Secret: a password", "hidden old: a password", "docs.nyx.test/report"] {
                assert!(t.contains(says), "{w}: {says}: {t}");
            }
            assert!(!t.contains("hunter"), "{t}");
        }
    }

    #[test]
    fn a_long_form_says_what_it_leaves_out() {
        let mut fields = vec![field(Some(1), "Story", &"word ".repeat(900), false, false)];
        fields.extend((0..30).map(|i| field(None, &format!("h{i}"), "1", true, false)));
        let t = drawn(&Page::asking(form(fields)), pane(744.0, 700.0), 1.0, true).text();
        assert!(t.contains("more characters not shown"), "a huge value does not push the rest out: {t}");
        assert!(t.contains("hidden h0: “1”"), "{t}");
        assert!(t.contains("more fields not shown, ") && t.contains(" hidden"), "{t}");
    }

    #[test]
    fn a_pane_too_short_to_read_the_prompt_can_only_refuse() {
        let ask = form((0..20).map(|i| field(Some(i), "Name", "value", false, false)).collect());
        for h in (0..900).step_by(10) {
            let d = drawn(&Page::asking(ask.clone()), pane(500.0, h as f32), 1.0, true);
            let whole = d.text().contains("e0 Name: “value”") && d.text().contains("e19 Name: “value”");
            assert!(!d.has(Hit::WebOnce(3)) || (d.has(Hit::WebDeny(3)) && whole), "{h}");
        }
        assert!(drawn(&Page::asking(ask.clone()), pane(500.0, 220.0), 1.0, true).text().contains("Make this pane bigger"));
        assert!(!drawn(&Page::asking(ask.clone()), pane(500.0, 500.0), 1.0, true).has(Hit::WebOnce(3)));
        assert!(drawn(&Page::asking(ask), pane(500.0, 800.0), 1.0, true).has(Hit::WebOnce(3)));
    }

    #[test]
    fn text_from_a_page_cannot_hide_or_turn_around() {
        assert_eq!(clean("a\nb\u{202E}c\u{200B}d"), "a b\u{FFFD}c\u{FFFD}d");
        for c in ['\u{AD}', '\u{34F}', '\u{180E}', '\u{200C}', '\u{2800}', '\u{3164}', '\u{E0000}', '\u{E0041}', '\u{E007F}'] {
            assert_eq!(clean(&format!("a{c}b")), "a\u{FFFD}b", "{:x}", c as u32);
        }
        assert_eq!(clean("tiếng Việt 漢字 👩‍💻"), "tiếng Việt 漢字 👩‍💻");
    }

    #[test]
    fn the_password_prompt_counts_and_names() {
        let ask = Ask::Password { id: 7, name: "Password".into(), key: None, chars: 14, host: "docs.nyx.test".into() };
        let t = drawn(&Page::asking(ask), pane(744.0, 800.0), 1.0, true).text();
        assert!(t.contains("Let claude type into a password field?"), "{t}");
        assert!(t.contains("Type 14 hidden characters into e7 “Password”Ondocs.nyx.test"), "{t}");
    }

    #[test]
    fn a_prompt_names_the_key_it_is_about() {
        use crate::pagescript::Key;
        let says = |ask| drawn(&Page::asking(ask), pane(744.0, 800.0), 1.0, true).text();
        let t = says(Ask::Password { id: 7, name: "Password".into(), key: Some(Key::Backspace), chars: 0, host: "docs.nyx.test".into() });
        assert!(t.contains("Let claude press a key in a password field?") && t.contains("Press Backspace in e7 “Password”"), "{t}");
        let Ask::Submit { id, submit, .. } = form(vec![field(Some(4), "Search", "cats", false, false)]) else { panic!() };
        let t = says(Ask::Submit { id, name: "Search".into(), key: Some(Key::Return), submit });
        assert!(t.contains("submit this form?") && t.contains("Press Return in e5 “Search”"), "{t}");
    }

    #[test]
    fn a_line_that_just_fits_keeps_its_last_word() {
        let mut m = Fake;
        let mut ui =
            Ui { s: 1.0, hair: 1.0, hover: Hit::None, m: &mut m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
        let style = (Font::Ui, 10.0, TEXT);
        // Nine characters go in a line: the space after the second word does not.
        let (lines, left) = wrap(&mut ui, &vec![("four four four four".to_string(), style)], 54.0, 9, false);
        let lines: Vec<String> = lines.into_iter().map(|l| l.into_iter().map(|r| r.0).collect()).collect();
        assert_eq!((lines, left), (vec!["four four".to_string(), "four four".to_string()], 0));
    }

    #[test]
    fn a_download_prompt_shows_the_whole_name_and_is_never_for_good() {
        for w in [236.0, 744.0] {
            let t = drawn(&Page::asking(download("re\u{202E}port.pdf")), pane(w, 800.0), 1.0, true).text();
            assert!(t.contains("download this") && t.contains("Save “re\u{FFFD}port.pdf”") && t.contains("Fromfiles.nyx.test"), "{w}: {t}");
            assert!(w < 300.0 || t.contains("Let claude download this file?"), "{t}");
            assert_eq!(offers(&download("report.pdf"), w, 800.0), (true, true, false), "{w}");
        }
        // The end of a long name is what it is: without it, only refusing.
        let long = download(&format!("{}.app", "report.pdf ".repeat(120)));
        assert_eq!(offers(&long, 744.0, 400.0), (true, false, false));
        assert!(drawn(&Page::asking(long.clone()), pane(744.0, 400.0), 1.0, true).text().contains("read the whole name"));
        assert_eq!(offers(&long, 744.0, 1400.0), (true, true, false));
    }

    #[test]
    fn files_are_given_only_when_all_of_their_paths_show() {
        let ask = give(&["/Users/me/a\u{202E}b.png", "/Users/me/.ssh/id"]);
        let t = drawn(&Page::asking(ask.clone()), pane(744.0, 800.0), 1.0, true).text();
        assert!(t.contains("Let claude give these files to the site?") && t.contains("Click e5 “Upload”"), "{t}");
        assert!(t.contains("/Users/me/a\u{FFFD}b.png") && t.contains("/Users/me/.ssh/id") && t.contains("Todocs.nyx.test"), "{t}");
        assert_eq!(offers(&ask, 744.0, 800.0), (true, true, false));
        let t = drawn(&Page::asking(give(&["/Users/me/a.png"])), pane(744.0, 800.0), 1.0, true).text();
        assert!(t.contains("give this file to the site?"), "{t}");
        let many: Vec<String> = (0..30).map(|i| format!("/Users/me/{i}.png")).collect();
        let long = format!("/Users/me/{}/end.png", "folder ".repeat(200));
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        for ask in [give(&many), give(&[&long])] {
            assert_eq!(offers(&ask, 744.0, 450.0), (true, false, false));
            assert!(drawn(&Page::asking(ask.clone()), pane(744.0, 450.0), 1.0, true).text().contains("Make this pane bigger to read where"));
            assert_eq!(offers(&ask, 744.0, 1400.0), (true, true, false));
        }
    }

    #[test]
    fn a_permission_prompt_is_the_sites_own_and_may_be_for_good() {
        let asking = |host: &str| Page { prompt: Some(Prompt { id: 2, ask: camera(host) }), ..Page::person() };
        for w in [236.0, 744.0] {
            let d = drawn(&asking("maps.nyx.test"), pane(w, 800.0), 1.0, true);
            let t = d.text();
            assert!(t.contains("maps.nyx.test wants to") && t.contains("Onmaps.nyx.test"), "{w}: {t}");
            assert!(!t.contains("the agent"), "no agent asks: {t}");
            assert!(d.has(Hit::WebDeny(3)) && d.has(Hit::WebOnce(3)) && d.has(Hit::WebAlways(3)), "{w}");
            let long = drawn(&asking("accounts.bank.test.sign-in.secure.deep.shell.example.test"), pane(w, 800.0), 1.0, true).text();
            assert!(long.matches("shell.example.test").count() >= 2, "{w}: {long}");
        }
        assert!(drawn(&asking("maps.nyx.test"), pane(744.0, 800.0), 1.0, true).text().contains("Let this site use your camera"));
    }

    #[test]
    fn the_keyboard_hint_shows_from_another_pane() {
        let page = Page::asking(Ask::Password { id: 7, name: "Password".into(), key: None, chars: 1, host: "a.test".into() });
        let says = |focused| drawn(&page, pane(744.0, 800.0), 1.0, focused).text().contains("⌥⌘.Answer from the keyboard");
        assert!(says(false) && !says(true));
    }

    #[test]
    fn who_is_driving_is_said_in_words_and_colour() {
        let look = |page: &Page, focused| {
            let d = drawn(page, pane(744.0, 800.0), 1.0, focused);
            (d.text(), d.quads[0].border)
        };
        let (t, c) = look(&Page::driven(), false);
        assert!(t.contains("claude is drivingLast read the pageNow click e14") && c == PURPLE, "{t}");
        let paused = Page { driver: Driver::Paused("claude".into()), now: "you edited e4".into(), ..Page::driven() };
        let (t, c) = look(&paused, true);
        assert!(t.contains("You are drivingclaude is paused. It will be told: you edited e4") && c == MINT, "{t}");
        assert!(t.contains("You · claude paused"), "{t}");
        let (t, c) = look(&Page::asking(site("https://a.test/")), false);
        assert!(t.contains("claude is waiting for you") && t.contains("Next ") && t.contains("Needs you") && c == ORANGE, "{t}");
        assert_eq!(look(&Page::person(), true).1, MINT);
        assert_eq!(look(&Page::person(), false).1, BORDER, "no colour without the focus");
    }

    #[test]
    fn what_happens_now_has_the_whole_bar_when_both_steps_do_not_fit() {
        let page = Page { now: "click e1, opens a.test".into(), ..Page::driven() };
        let t = drawn(&page, pane(744.0, 800.0), 1.0, true).text();
        assert!(t.contains("Last read the pageNow click e1, opens a.test"), "{t}");
        let t = drawn(&page, pane(430.0, 800.0), 1.0, true).text();
        assert!(t.contains("Now click e1, opens a.test") && !t.contains("Last "), "{t}");
        // The last step alone still shows.
        let t = drawn(&Page { now: String::new(), ..page }, pane(430.0, 800.0), 1.0, true).text();
        assert!(t.contains("Last read the page"), "{t}");
    }

    #[test]
    fn a_huge_address_is_cut_before_it_is_measured() {
        let page = Page { url: format!("https://docs.nyx.test/{}", "é".repeat(100_000)), ..Page::person() };
        let d = drawn(&page, pane(9000.0, 400.0), 1.0, true);
        let path = d.labels.iter().find(|l| l.text.starts_with("/é")).expect("the path is drawn");
        assert_eq!(path.text.chars().count(), LINE_CHARS + 1);
        assert!(path.text.ends_with('…') && d.text().contains("docs.nyx.test/é"));
    }

    #[test]
    fn error_pages_say_what_is_wrong() {
        let says = |url: &str, failure| {
            let d = drawn(&Page::failed(url, failure), pane(430.0, 320.0), 1.0, true);
            (d.text(), d.hits.last().unwrap().1)
        };
        let (t, hit) = says("http://localhost:3000/", Failure::Refused);
        assert!(t.contains("Nothing on port 3000") && t.contains("Try again⌘R") || t.contains("⌘RTry again"), "{t}");
        assert_eq!(hit, Hit::WebRetry(3));
        assert!(says("http://localhost/", Failure::Refused).0.contains("Nothing on port 80"));
        assert!(says("https://a.test/", Failure::Refused).0.contains("a.test refused the connection"));
        let (t, hit) = says("https://old.nyx.test/", Failure::Certificate("The certificate expired.".into()));
        assert!(t.contains("This site can’t prove who it is") && t.contains("The certificate expired.NyX does not open sites it can’t check."), "{t}");
        assert!(!t.contains("Open anyway"));
        assert_eq!(hit, Hit::WebBack(3));
        let (t, hit) = says("https://docs.nyx.tset/", Failure::HostNotFound);
        assert!(t.contains("Can’t find docs.nyx.tset") && t.contains("Check the spelling of the address."), "{t}");
        assert_eq!(hit, Hit::WebAddress(3));
        assert!(says("https://a.test/", Failure::Offline).0.contains("You’re offline"));
    }

    #[test]
    fn the_address_field_reports_its_caret() {
        let page = Page { editing: Some(Rename::new("docs.nyx.test", true)), ..Page::person() };
        let p = pane(744.0, 400.0);
        let d = drawn(&page, p, 1.0, true);
        let row = bands_of(&page, p, 1.0).address;
        let c = d.caret.expect("the input method needs it");
        assert!(row.contains(c.x, c.y) && row.contains(c.x + c.w, c.y + c.h));
        assert!(d.has(Hit::WebAddress(3)) && !d.has(Hit::Rename));
        assert!(drawn(&Page::person(), p, 1.0, true).caret.is_none());
    }

    #[test]
    fn the_progress_line_runs_along_the_status_line() {
        let page = Page { loading: true, ..Page::person() };
        let p = pane(504.0, 400.0);
        let status = bands_of(&page, p, 1.0).status;
        let line = |page: &Page| drawn(page, p, 1.0, true).quads.into_iter().find(|q| q.fill == BLUE).map(|q| q.rect);
        assert_eq!(line(&page), Some(Rect::new(status.x, status.y, 200.0, 2.0)));
        assert_eq!(line(&Page::person()), None);
    }

    #[test]
    fn the_persons_bands_are_under_the_toolbar() {
        let page = Page::person();
        let row = webextras::Suggestion { bookmark: true, title: "Docs".into(), url: "https://docs.nyx.test/".into() };
        let suggestions = Suggestions { rows: vec![row], chosen: None };
        let find = Find::default();
        let extras = Extras { suggestions: Some(&suggestions), find: Some(&find), ..Extras::default() };
        for scale in [1.0, 2.0] {
            let at = pane(600.0 * scale, 400.0 * scale);
            let b = bands(at, &page.view(), &extras, scale, &mut Fake);
            let (s, f) = (b.suggestions.unwrap(), b.find.unwrap());
            assert_eq!((s.y, f.y, b.page.y), (b.address.y + b.address.h, s.y + s.h, f.y + f.h));
            assert_eq!(b.page.y + b.page.h, b.status.y);
            let d = drawn_with(&page, &extras, at, scale, true);
            assert!(d.has(Hit::WebExtra(3, webextras::Hit::Suggestion(0))) && d.has(Hit::WebExtra(3, webextras::Hit::FindField)));
        }
        // No room for them: the page's band is never less than nothing.
        for h in 0..200 {
            let b = bands(pane(600.0, h as f32), &page.view(), &extras, 1.0, &mut Fake);
            assert!(b.page.h >= 0.0, "{h}");
        }
    }

    #[test]
    fn a_list_takes_the_place_of_the_page() {
        let page = Page::person();
        let rows = vec![webextras::ListRow { title: "Docs".into(), ..Default::default() }];
        let list = List { days: vec![webextras::ListDay { name: "Today".into(), rows }], ..List::default() };
        let extras = Extras { list: Some(&list), ..Extras::default() };
        let d = drawn_with(&page, &extras, pane(600.0, 400.0), 1.0, true);
        assert!(d.has(Hit::WebExtra(3, webextras::Hit::ListRow(0))) && d.text().contains("Today"));
        assert_eq!(bands(pane(600.0, 400.0), &page.view(), &extras, 1.0, &mut Fake), bands_of(&page, pane(600.0, 400.0), 1.0));
    }

    #[test]
    fn the_small_buttons_give_way_to_the_address() {
        let page = Page { profile: Profile::Private, ..Page::person() };
        let extras = Extras { star: Some(false), shield: Some(true), bigger: Some(false), ..Extras::default() };
        let shown = |w: f32| {
            let d = drawn_with(&page, &extras, pane(w, 300.0), 1.0, true);
            let has = |hit| d.has(Hit::WebExtra(3, hit));
            let field = d.hits.iter().find(|(_, h)| *h == Hit::WebAddress(3)).unwrap().0;
            assert!(field.w >= 50.0, "{w}: {field:?}");
            for (i, (a, hit)) in d.hits.iter().enumerate() {
                for (b, other) in &d.hits[i + 1..] {
                    assert!(a.x + a.w <= b.x + 0.01 || b.x + b.w <= a.x + 0.01 || a.y + a.h <= b.y || b.y + b.h <= a.y, "{w}: {hit:?} {other:?}");
                }
            }
            [has(webextras::Hit::Bigger), has(webextras::Hit::Star), has(webextras::Hit::Shield)]
        };
        assert_eq!(shown(700.0), [true; 3]);
        assert_eq!(shown(320.0), [true, false, false]);
        assert_eq!(shown(200.0), [false; 3]);
        for w in 200..700 {
            let [bigger, star, shield] = shown(w as f32);
            assert!((bigger || !star) && (star || !shield), "{w}");
        }
        assert!(drawn_with(&page, &extras, pane(700.0, 300.0), 1.0, true).text().contains("Private"));
    }

    #[test]
    fn what_draws_the_page_is_said_until_the_address_needs_the_room() {
        for engine in [Engine::WebKit, Engine::Chrome] {
            for scale in [1.0, 2.0] {
                let mut last = false;
                for w in 180..900 {
                    let page = Page { engine, ..Page::person() };
                    let extras = Extras { star: Some(false), shield: Some(true), bigger: Some(false), ..Extras::default() };
                    let d = drawn_with(&page, &extras, pane(w as f32 * scale, 300.0 * scale), scale, true);
                    let at = |hit| d.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r);
                    let says = d.labels.iter().any(|l| l.text == engine.name());
                    assert_eq!(says, at(Hit::WebEngine(3)).is_some(), "{w}: said and clicked together");
                    assert!(says || !last || w < 500, "{w}: gone again in a wider pane");
                    last = says;
                    let (field, close) = (at(Hit::WebAddress(3)).unwrap(), at(Hit::WebClose(3)).unwrap());
                    if let Some(r) = at(Hit::WebEngine(3)) {
                        assert!(r.x + r.w <= field.x && field.x + field.w <= close.x, "{w}");
                        assert!(field.w >= ENGINE_KEEPS * scale, "{w}: {field:?}");
                        assert!(d.labels.iter().any(|l| l.text == "docs.nyx.test"), "{w}: the site is whole");
                    }
                }
                assert!(last, "a wide pane says it");
            }
        }
        // A long site has the room to itself.
        let url = format!("https://{}.test/", "long.".repeat(14));
        assert!(!drawn(&Page { url, ..Page::person() }, pane(700.0, 300.0), 1.0, true).has(Hit::WebEngine(3)));
    }

    /// The buttons' keys are those of the commands they run.
    #[test]
    fn buttons_show_the_keys_of_their_commands() {
        for (button, action) in [
            (TAKE_OVER, Action::TakeOver),
            (HAND_BACK, Action::HandBack),
            (TRY_AGAIN, Action::Reload),
            (GO_BACK, Action::WebBack),
            (EDIT_ADDRESS, Action::WebPage),
        ] {
            assert_eq!(button.keys, commands::keys(action), "{}", button.label);
        }
    }

    #[test]
    fn a_dialog_and_the_downloads_have_their_bands() {
        let page = Page::person();
        let says = Dialog { host: "a.test".into(), message: "Are you sure?".into(), kind: webextras::DialogKind::Confirm, stop: None };
        let done = webextras::Download { name: "a.pdf".into(), state: webextras::DownloadState::Done { size: 5 } };
        let downloads = Downloads { rows: vec![done] };
        let extras = Extras { dialog: Some(&says), dialog_keys: true, downloads: Some(&downloads), ..Extras::default() };
        for scale in [1.0, 2.0] {
            let at = pane(600.0 * scale, 500.0 * scale);
            let b = bands(at, &page.view(), &extras, scale, &mut Fake);
            let (dialog, files) = (b.dialog.unwrap(), b.downloads.unwrap());
            assert_eq!((dialog.y, b.page.y), (b.address.y + b.address.h, dialog.y + dialog.h));
            assert_eq!((files.y, b.status.y), (b.page.y + b.page.h, files.y + files.h));
            let d = drawn_with(&page, &extras, at, scale, true);
            assert!(d.has(Hit::WebExtra(3, webextras::Hit::DialogOk)) && d.has(Hit::WebExtra(3, webextras::Hit::DownloadShow(0))));
        }
        for h in 0..300 {
            let b = bands(pane(600.0, h as f32), &page.view(), &extras, 1.0, &mut Fake);
            assert!(b.page.h >= 0.0, "{h}");
        }
    }

    #[test]
    fn an_input_method_stays_with_the_field_that_has_the_keys() {
        let page = Page::person();
        let find = Find::default();
        let says = Dialog { kind: webextras::DialogKind::Prompt(Default::default()), ..Dialog::default() };
        let caret = |extras: &Extras| drawn_with(&page, extras, pane(600.0, 500.0), 1.0, true).caret.map(|c| c.y);
        let only = caret(&Extras { find: Some(&find), find_keys: true, ..Extras::default() });
        assert!(only.is_some());
        let both = Extras { find: Some(&find), find_keys: true, dialog: Some(&says), ..Extras::default() };
        assert_eq!(caret(&both), only);
        let asks = Extras { find_keys: false, dialog_keys: true, ..both };
        assert!(caret(&asks).is_some_and(|y| Some(y) != only));
        assert_eq!(caret(&Extras { find: Some(&find), ..Extras::default() }), None, "the page has the keys");
        // The address goes before all of them, and another pane before it.
        let editing = Page { editing: Some(Rename::new("docs.nyx.test", true)), ..Page::person() };
        let at = pane(600.0, 500.0);
        let address = drawn(&editing, at, 1.0, true).caret;
        for extras in [both, asks] {
            assert_eq!(drawn_with(&editing, &extras, at, 1.0, true).caret, address);
            assert_eq!(drawn_with(&page, &extras, at, 1.0, false).caret, None);
        }
    }

    #[test]
    fn a_pane_without_the_keys_shows_no_caret_while_a_tab_gets_its_name() {
        let editing = Page { editing: Some(Rename::new("docs.nyx.test", true)), ..Page::person() };
        let find = Find::default();
        let extras = Extras { find: Some(&find), find_keys: true, ..Extras::default() };
        let at = pane(744.0, 500.0);
        for (page, extras) in [(&editing, &Extras::default()), (&Page::person(), &extras)] {
            let with = drawn_as(page, extras, at, 1.0, (true, true));
            let without = drawn_as(page, extras, at, 1.0, (true, false));
            assert_eq!((with.caret.is_some(), without.caret), (true, None));
            // It still looks like the focused pane, and a click works.
            assert_eq!(without.quads[0], with.quads[0]);
            assert!(without.has(Hit::WebAddress(3)));
        }
        let still = drawn_as(&editing, &Extras::default(), at, 1.0, (true, false));
        assert!(still.labels.iter().any(|l| l.text.contains("docs.nyx.test")), "what was typed stays");
    }

    #[test]
    fn a_file_the_page_sends_by_itself_is_the_pages_question() {
        let page = Page { prompt: Some(Prompt { id: 2, ask: sent("report.pdf") }), ..Page::person() };
        let d = drawn(&page, pane(744.0, 600.0), 1.0, true);
        let text = d.text();
        assert!(text.contains("wants to download this file") && text.contains("report.pdf") && !text.contains("agent"), "{text}");
        assert!(d.has(Hit::WebOnce(3)) && d.has(Hit::WebDeny(3)) && !d.has(Hit::WebAlways(3)));
    }

    #[test]
    fn a_prompts_keys_are_dimmed_while_the_address_is_edited() {
        let asks = Page::asking(camera("a.test"));
        let editing = Page { editing: Some(Rename::new("a.test", true)), ..Page::asking(camera("a.test")) };
        let hint = |page: &Page, focused| drawn(page, pane(744.0, 600.0), 1.0, focused).text().contains("⌥⌘.");
        assert!(!hint(&asks, true) && hint(&asks, false));
        assert!(hint(&editing, true), "how to get to the prompt");
        assert!(drawn(&editing, pane(744.0, 600.0), 1.0, true).has(Hit::WebOnce(3)), "the buttons can be clicked");
    }

    #[test]
    fn a_sheet_without_room_is_said_in_the_status_line() {
        let page = Page::person();
        let all = webextras::Clear { history: true, ..Default::default() };
        let says = |list: &List, h: f32| drawn_with(&page, &Extras { list: Some(list), ..Extras::default() }, pane(600.0, h), 1.0, true).text();
        let cramped = List { cramped: Some(all), ..List::default() };
        assert!(says(&cramped, 180.0).contains(CRAMPED));
        assert!(!says(&cramped, 500.0).contains(CRAMPED), "there is room now");
        assert!(says(&List { clear: Some(all), ..List::default() }, 180.0).contains(CRAMPED), "open when the pane got smaller");
        assert!(!says(&List::default(), 180.0).contains(CRAMPED));
    }

    #[test]
    fn the_downloads_leave_the_page_some_room() {
        let page = Page::person();
        let done = |i: usize| webextras::Download { name: format!("{i}.pdf"), state: webextras::DownloadState::Done { size: 5 } };
        let downloads = Downloads { rows: (0..5).map(done).collect() };
        let extras = Extras { downloads: Some(&downloads), ..Extras::default() };
        let of = |h: f32| bands(pane(600.0, h), &page.view(), &extras, 1.0, &mut Fake);
        let one = (0..400).find_map(|h| of(h as f32).downloads).unwrap().h;
        for h in 0..500 {
            let b = of(h as f32);
            if let Some(d) = b.downloads {
                assert!(d.h == one || b.page.h >= PAGE_FOR_LOG_LINE, "{h}: {b:?}");
            }
        }
        assert!(of(499.0).downloads.unwrap().h > one);
    }

    #[test]
    fn a_private_tab_is_not_allowed_for_good() {
        let private = |ask| Page { profile: Profile::Private, driver: Driver::Person, ..Page::asking(ask) };
        let has = |page: &Page, hit| drawn(page, pane(744.0, 600.0), 1.0, true).has(hit);
        assert!(has(&private(camera("a.test")), Hit::WebOnce(3)));
        assert!(!has(&private(camera("a.test")), Hit::WebAlways(3)));
        assert!(has(&Page::asking(camera("a.test")), Hit::WebAlways(3)));
    }
}
