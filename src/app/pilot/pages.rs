//! Pilot and the web pages in the panes: the view over each that has the mouse
//! while a click picks and shows what is pointed at (see `webview::pilotover`),
//! and what the page is asked. The rules are in `crate::pilot::web`. None of it
//! is an input of the person's to the page, or a step of the agent that drives
//! it.

use super::*;
use crate::pilot::web;

/// The tags of what Pilot asks of a page start here: this one is for where
/// things are, and those after it are for picks, by their tickets.
pub(in crate::app) const TAG: u64 = 1 << 62;
/// How long a page may take to say what was picked.
const PATIENCE: Duration = Duration::from_secs(2);

/// A pick that a page is asked about.
pub(crate) struct PageAsk {
    wid: WindowId,
    ticket: u64,
    question: web::Question,
    until: Instant,
}

impl App {
    /// The pointer is in the page of pane `id`, in points from its top left, or
    /// it left. Only told while a click picks.
    pub(in crate::app) fn pilot_moved(&mut self, id: u64, at: Option<(f64, f64)>) {
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        match at {
            Some(at) => {
                if let Some(at) = self.in_window(wid, id, at) {
                    self.cursor_moved(wid, at);
                }
            }
            // In another part of the window it is told of there, which may
            // have come first.
            None => {
                let area = self.web(id).and_then(|web| web.sees.area);
                let here = |win: &Win| area.is_some_and(|area| area.contains(win.pos().0, win.pos().1));
                if self.windows.get(&wid).is_some_and(here) {
                    self.cursor_left(wid);
                }
            }
        }
    }

    /// It was pressed there.
    pub(in crate::app) fn pilot_pressed(&mut self, id: u64, at: (f64, f64)) {
        self.pilot_moved(id, Some(at));
        let picks = |wid: WindowId| self.pilot_place(self.windows.get(&wid)?).filter(|place| *place == Place::Pane(id)).map(|place| (wid, place));
        if let Some((wid, place)) = self.panes.get(&id).and_then(|p| picks(p.window)) {
            self.pilot_pick(wid, place);
            self.sync_ime(wid);
        }
    }

    /// A point of the page of pane `id` in the pixels of window `wid`.
    fn in_window(&self, wid: WindowId, id: u64, (x, y): (f64, f64)) -> Option<PhysicalPosition<f64>> {
        let (area, scale) = (self.web(id)?.sees.area?, f64::from(self.windows.get(&wid)?.scale()));
        Some(PhysicalPosition::new(f64::from(area.x) + x * scale, f64::from(area.y) + y * scale))
    }

    /// Tells each page of window `wid` where the pointer is in it.
    pub(super) fn aim_at_pages(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let (place, pos) = (self.pilot_place(win), win.pos());
        let ids: Vec<u64> = self.panes.iter().filter(|(_, p)| p.window == wid && p.web.is_some()).map(|(&id, _)| id).collect();
        for id in ids {
            if let Some(web) = self.web_mut(id) {
                let at = if place == Some(Place::Pane(id)) { web.for_pilot(id).point(pos) } else { None };
                web.sees.aim(at);
            }
            self.ask_where(id);
        }
    }

    /// Asks the page of pane `id` where things are, if that is not known or
    /// not to be followed any more.
    fn ask_where(&mut self, id: u64) {
        let waits = self.page_asks.iter().any(|ask| ask.question.pane == id);
        let wanted: Vec<u64> = self.windows.values().flat_map(|w| w.pilot.iter().chain(&w.pilot_apart)).flat_map(|pilot| pilot.pins_in(id)).collect();
        let Some(browser) = self.browsers.get(&id) else {
            return;
        };
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        if let Some(script) = web.sees.due(web.page.document(), (!waits).then_some(&wanted), Instant::now()) {
            browser.eval(TAG, &script, false);
        }
    }

    /// The page of a pane is asked what was picked there for `ticket`.
    pub(super) fn ask_page(&mut self, wid: WindowId, ticket: u64, question: web::Question) {
        let Some(browser) = self.browsers.get(&question.pane) else {
            return self.pilot_answer(wid, ticket, Err(web::MUTE));
        };
        browser.eval(TAG + ticket, &question.script(), false);
        self.page_asks.push(PageAsk { wid, ticket, question, until: Instant::now() + PATIENCE });
    }

    /// The page of pane `id` answered what was asked as `tag`.
    pub(in crate::app) fn page_answers(&mut self, id: u64, tag: u64, answer: Result<String, String>) {
        let asked = self.page_asks.iter().position(|ask| ask.question.pane == id && TAG + ask.ticket == tag);
        let asked = asked.map(|at| self.page_asks.remove(at));
        let Some(web) = self.web_mut(id) else {
            return;
        };
        let (document, driver) = (web.page.document(), web.led_from());
        match asked {
            Some(PageAsk { wid, ticket, question, .. }) => {
                let came = question.answer(answer, &mut web.sees, document, driver);
                self.pilot_answer(wid, ticket, came);
            }
            None if tag == TAG && web.sees.answered(document, &answer) => self.pilot_page(id),
            // Nothing is elsewhere. Or a pick took too long: what it pinned is
            // let go of.
            None => {}
        }
        self.ask_where(id);
    }

    /// The page of pane `id` says that something is elsewhere.
    pub(in crate::app) fn page_sees(&mut self, id: u64, seen: crate::pagescript::pilot::Seen) {
        if self.web_mut(id).is_some_and(|web| web.sees.hear(web.page.document(), seen)) {
            self.pilot_page(id);
        }
    }

    /// What Pilot shows of the page of pane `id` may be another thing now.
    pub(in crate::app) fn pilot_page(&mut self, id: u64) {
        let Some(pane) = self.panes.get(&id).filter(|_| self.windows.values().any(|w| w.pilot.is_some())) else {
            return;
        };
        let wid = pane.window;
        let pilots = self.windows.iter().filter(|(other, _)| **other != wid).filter_map(|(&other, win)| Some((other, win.pilot.as_ref()?)));
        for other in outdated(pilots, id, pane.web.as_ref().map(|web| web.for_pilot(id))) {
            self.redraw(other);
        }
        if !self.moved_over(wid, id) {
            self.redraw(wid);
        }
    }

    /// Whether the view over the page of pane `id` shows all that is another
    /// thing now, which it does at once: an element can move with each frame of
    /// its page, and nothing of the window is drawn again for that.
    fn moved_over(&mut self, wid: WindowId, id: u64) -> bool {
        self.see_marks(wid);
        let Some(win) = self.windows.get(&wid) else {
            return false;
        };
        let (now, scale) = (self.pilot_view(win), win.scale());
        let web = self.panes.get(&id).and_then(|p| p.web.as_ref());
        let there = web.and_then(|web| Some((web.pilot_over.as_ref()?, web.sees.area?)));
        let chrome = self.windows.get_mut(&wid).and_then(|win| win.chrome.as_mut());
        let (Some(now), Some((over, page)), Some((key, layout)), Some(gpu)) = (now, there, chrome, self.gpu.as_mut()) else {
            return false;
        };
        if !key.pilot.as_ref().is_some_and(|was| was.only_over(&now, id)) {
            return false;
        }
        let prims = ui::pilotbar::over_page(&now, id, scale, gpu);
        over.show(&prims, (page.x, page.y), scale);
        // As if it had been laid out with the rest.
        layout.pilot_pages.retain(|(of, _)| *of != id);
        layout.pilot_pages.push((id, prims));
        key.pilot = Some(now);
        true
    }

    /// Gives up on pages that do not answer. When the next is to be.
    pub(in crate::app) fn pages_due(&mut self, now: Instant) -> Option<Instant> {
        for ask in self.page_asks.extract_if(.., |ask| ask.until <= now).collect::<Vec<_>>() {
            self.pilot_answer(ask.wid, ask.ticket, Err(web::MUTE));
        }
        self.page_asks.iter().map(|ask| ask.until).min()
    }

    /// After window `wid` was drawn, and the views of its pages are where they
    /// are: puts Pilot's over them, with what was laid out for each.
    pub(in crate::app) fn sync_pilot(&mut self, wid: WindowId) {
        let open = self.windows.get(&wid).is_some_and(|w| w.pilot.is_some());
        let (ids, mut moved) = (under_pilot(&self.panes, wid, open), false);
        if ids.is_empty() {
            return;
        }
        for id in ids {
            let shows = open && self.browsers.get(&id).is_some_and(|b| is_under(b.visible(), b.is_full()));
            let area = if shows { self.web_area(id) } else { None };
            let Some(win) = self.windows.get(&wid) else {
                return;
            };
            let (picks, content) = (win.picks(), content_view(&win.window));
            let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
                continue;
            };
            let browser = self.browsers.get(&id);
            moved |= open && web.sees.area != area.map(|(page, _)| page);
            web.sees.area = area.map(|(page, _)| page);
            if !open {
                web.pilot_over = None;
            } else if web.pilot_over.is_none() {
                web.pilot_over = browser.and_then(webview::view::View::pilot_over);
            }
            let over = web.pilot_over.as_ref().zip(content);
            if let Some((over, content)) = &over {
                if let Some((page, scale)) = area {
                    let drawn = win.chrome.as_ref().and_then(|(_, l)| l.pilot_pages.iter().find(|(of, _)| *of == id));
                    over.show(drawn.map_or(&[], |(_, prims)| prims), (page.x, page.y), scale);
                }
                over.place(content, area.and_then(|(page, scale)| webpanes::frame(page, scale)));
                over.picks(picks);
            }
            if let Some(browser) = browser {
                browser.mouse_away(has_mouse(over.is_some() && area.is_some(), picks));
            }
        }
        self.aim_at_pages(wid);
        // It was laid out for where the page was.
        if moved {
            self.redraw(wid);
        }
    }
}

/// Which of `pilots`, each in a window that `page` of pane `id` is not in, point
/// at something that is gone from there: their chips are to say so. As long as it
/// only moves there is nothing of it to draw in those windows.
fn outdated<'a, W>(pilots: impl Iterator<Item = (W, &'a Pilot)>, id: u64, page: Option<web::Page>) -> Vec<W> {
    let gone = |target: &Target| matches!(&target.source, Source::Web(anchor) if anchor.pane == id && web::look(page, anchor) == Look::Gone);
    pilots.filter(|(_, pilot)| pilot.pointed().any(gone)).map(|(window, _)| window).collect()
}

/// The pages of window `wid` that Pilot has to do with at a frame. While it is
/// not `open` those are what it was over until now, for one last time: then
/// this look at the panes is all that a frame costs without it.
fn under_pilot(panes: &HashMap<u64, Pane>, wid: WindowId, open: bool) -> Vec<u64> {
    let has = |web: &Web| open || web.pilot_over.is_some() || web.sees.area.is_some();
    panes.iter().filter(|(_, p)| p.window == wid && p.web.as_ref().is_some_and(has)).map(|(&id, _)| id).collect()
}

/// Whether Pilot's view can lie over a page. One that has the whole screen is in
/// a window of its own, and Pilot's stays behind in NyX's.
fn is_under(visible: bool, full: bool) -> bool {
    visible && !full
}

/// Whether Pilot has the mouse of a page: only right under its view (`over`) and
/// while a click there picks. In all else the page has it, whatever took the
/// view away: the whole screen, another tab, or that Pilot closed.
fn has_mouse(over: bool, picks: bool) -> bool {
    over && picks
}

#[cfg(test)]
mod tests;
