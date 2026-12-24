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

mod bars;
mod buttons;
mod prompt;
mod words;
#[cfg(test)]
mod tests;

use bars::*;
pub(super) use buttons::*;
use prompt::*;
pub use words::*;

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
