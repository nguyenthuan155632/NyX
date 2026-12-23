//! What a web pane shows for the person beside its page: suggestions for the
//! address, the search in the page, and the lists of the history, the
//! bookmarks and the downloads. Plain state, so it can be tested without a window; `ui`'s
//! `webextras` draws it. It is the person's also while an agent drives the
//! page: none of it touches the page until something is opened.

use std::time::{Duration, Instant};

use crate::bookmarks::Bookmarks;
use crate::history::civil;
use crate::tabs::Rename;
use crate::ui::webextras::{Clear, Find, List, ListDay, ListKind, ListRow, Place, RowState, Suggestion, Suggestions, list_row_from, list_row_place};
use crate::webdownloads::Downloads;
use crate::webhistory::{self, History, Source};

/// Suggestions shown at most.
const SUGGESTED: usize = 6;
/// Most characters of what is searched for in a page, and of a filter.
const TYPED: usize = 200;
/// How long after the last letter a page is searched.
const PAUSE: Duration = Duration::from_millis(150);

/// All of it, for one pane. The search and a list are not open together.
#[derive(Debug, Default)]
pub struct Tools {
    pub suggest: Suggest,
    pub find: Option<Finding>,
    pub list: Option<Listing>,
}

impl Tools {
    /// The field that has the keys, if one of these does.
    pub fn field_mut(&mut self) -> Option<&mut Rename> {
        match (&mut self.list, &mut self.find) {
            (Some(list), _) => list.shown.clear.is_none().then_some(&mut list.field),
            (None, Some(find)) => find.keys.then_some(&mut find.field),
            (None, None) => None,
        }
    }

    /// One of the fields has the keys, or a list has them.
    pub fn has_keys(&self) -> bool {
        self.list.is_some() || self.find.as_ref().is_some_and(|f| f.keys)
    }

    /// Letters typed go to a field.
    pub fn takes_text(&self) -> bool {
        match (&self.list, &self.find) {
            (Some(list), _) => list.shown.clear.is_none(),
            (None, find) => find.as_ref().is_some_and(|f| f.keys),
        }
    }

    /// What is drawn says what the fields hold, also what an input method
    /// composes in them.
    pub fn refresh(&mut self) {
        if let Some(find) = &mut self.find {
            find.shown.field = find.field.view();
        }
        if let Some(list) = &mut self.list {
            list.shown.filter = list.field.view();
        }
    }
}

// Suggestions ---------------------------------------------------------------

#[derive(Debug, Default)]
pub struct Suggest {
    pub shown: Suggestions,
    /// What they are for. An address that was not touched has none.
    typed: String,
}

impl Suggest {
    /// The address starts being edited, as `text`.
    pub fn start(&mut self, text: &str) {
        self.shown = Suggestions::default();
        self.typed = text.to_string();
    }

    /// The address is `text` now.
    pub fn typed(&mut self, text: &str, history: &History, bookmarks: &Bookmarks) {
        if self.typed == text {
            return;
        }
        self.typed = text.to_string();
        let row = |s: webhistory::Suggestion| Suggestion { bookmark: s.from == Source::Bookmark, title: s.title, url: s.url };
        let rows = webhistory::suggest(text, history, bookmarks, SUGGESTED).into_iter().map(row).collect();
        self.shown = Suggestions { rows, chosen: None };
    }

    /// Chooses the next one down (1) or up (-1); past the last none is, and
    /// ↩ goes where the text says again. False when there is none.
    pub fn step(&mut self, by: isize) -> bool {
        let of = self.shown.rows.len();
        if of == 0 {
            return false;
        }
        // One place more than the rows: what was typed.
        let at = self.shown.chosen.map_or(0, |c| c + 1) as isize;
        let to = (at + by).rem_euclid(of as isize + 1) as usize;
        self.shown.chosen = to.checked_sub(1);
        true
    }

    pub fn chosen(&self) -> Option<&str> {
        self.url(self.shown.chosen?)
    }

    pub fn url(&self, row: usize) -> Option<&str> {
        self.shown.rows.get(row).map(|r| r.url.as_str())
    }
}

// Find in page --------------------------------------------------------------

#[derive(Debug)]
pub struct Finding {
    pub field: Rename,
    pub shown: Find,
    /// The field has the keys; else the page does, with the band still open.
    pub keys: bool,
    /// The text the page was searched for last.
    asked: String,
    /// What was found of it, to show again when the field is back at it.
    counted: Option<(usize, usize)>,
    /// When what was typed since is searched for.
    pub due: Option<Instant>,
}

impl Default for Finding {
    fn default() -> Finding {
        Finding { field: Rename::new("", true).holding(TYPED), shown: Find::default(), keys: true, asked: String::new(), counted: None, due: None }
    }
}

impl Finding {
    /// The field may have changed: a new text is searched for after a pause.
    pub fn typed(&mut self, now: Instant) {
        if self.field.text != self.asked {
            self.shown.count = None;
            self.due = Some(now + PAUSE);
        } else {
            self.shown.count = self.counted;
            self.due = None;
        }
    }

    /// The text to search the page for now, and whether it is another than
    /// before: the search then starts from the top, or each letter typed
    /// would go on to the match after.
    pub fn ask(&mut self) -> (String, bool) {
        self.due = None;
        let new = self.asked != self.field.text;
        self.asked = self.field.text.clone();
        if new {
            self.counted = None;
            self.shown.count = None;
        }
        (self.asked.clone(), new)
    }

    /// The end of a search for `text`: its matches, and which is selected.
    pub fn found(&mut self, text: &str, matched: bool, at: Option<u32>, count: Option<u32>) {
        if text != self.asked {
            return;
        }
        let known = |n: u32| n as usize;
        self.counted = match (matched, count) {
            (false, _) => Some((0, 0)),
            // The count does not see into frames, where the match may be.
            (true, None | Some(0)) => None,
            (true, Some(of)) => Some((at.map_or(0, known), known(of))),
        };
        if self.field.text == self.asked {
            self.shown.count = self.counted;
        }
    }

    /// Another page is there: nothing of it is known.
    pub fn new_page(&mut self) {
        self.asked.clear();
        self.counted = None;
        self.shown.count = None;
        self.due = None;
    }
}

// Lists ---------------------------------------------------------------------

/// What a pane lists in place of its page.
#[derive(Debug)]
pub struct Listing {
    pub field: Rename,
    pub shown: List,
    /// What each row is, through all days: a page's address, or a
    /// download's number.
    urls: Vec<String>,
    /// What the rows were made from: the filter, the state of the stores
    /// (`WebStores::rev`) and the day.
    made: Option<(String, u64, i64)>,
}

/// The time rows are made for.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// In seconds since the epoch.
    pub now: u64,
    /// The local time's offset from UTC, in seconds.
    pub offset: i64,
}

impl Clock {
    pub fn read() -> Clock {
        let now = crate::history::now();
        Clock { now, offset: crate::history::local_offset(now) }
    }

    fn local(&self, time: u64) -> i64 {
        i64::try_from(time).unwrap_or(i64::MAX).saturating_add(self.offset)
    }

    fn day(&self) -> i64 {
        self.day_of(self.now)
    }

    fn day_of(&self, time: u64) -> i64 {
        self.local(time).div_euclid(24 * 60 * 60)
    }

    /// "14:06".
    fn hour(&self, time: u64) -> String {
        let minute = self.local(time).div_euclid(60).rem_euclid(24 * 60);
        format!("{:02}:{:02}", minute / 60, minute % 60)
    }
}

impl Listing {
    pub fn new(kind: ListKind) -> Listing {
        Listing {
            field: Rename::new("", true).holding(TYPED),
            shown: List { kind, ..List::default() },
            urls: Vec::new(),
            made: None,
        }
    }

    /// Makes the rows again when what they are made from changed; whether
    /// it did. All of the history is gone through, so not for each frame.
    pub fn update(&mut self, history: &History, bookmarks: &Bookmarks, downloads: &Downloads, rev: u64, clock: Clock) -> bool {
        let filter = &self.field.text;
        if self.made.as_ref().is_some_and(|(f, r, day)| f == filter && *r == rev && *day == clock.day()) {
            return false;
        }
        let typed = self.made.as_ref().is_some_and(|(f, ..)| f != filter);
        let chosen = self.chosen().map(str::to_string);
        self.made = Some((filter.clone(), rev, clock.day()));
        let mut urls = Vec::new();
        self.shown.days = match self.shown.kind {
            ListKind::History => webhistory::by_day(history.filter(filter), clock.now, clock.offset)
                .into_iter()
                .map(|day| ListDay {
                    name: day.name,
                    rows: day
                        .entries
                        .into_iter()
                        .map(|e| {
                            urls.push(e.url.clone());
                            let place = Place::Address(e.url.clone());
                            ListRow { time: clock.hour(e.time), title: e.title.clone(), place, agent: e.agent, ..ListRow::default() }
                        })
                        .collect(),
                })
                .collect(),
            ListKind::Bookmarks => {
                let rows = bookmarks.filter(filter).into_iter().map(|b| {
                    urls.push(b.url.clone());
                    ListRow { title: b.title.clone(), place: Place::Address(b.url.clone()), ..ListRow::default() }
                });
                vec![ListDay { name: String::new(), rows: rows.collect() }]
            }
            ListKind::Downloads => {
                let mut days: Vec<(i64, ListDay)> = Vec::new();
                for d in downloads.filter(filter) {
                    urls.push(d.id.to_string());
                    let state = match &d.failed {
                        Some(why) => RowState::Failed(why.clone()),
                        None if d.path.symlink_metadata().is_err() => RowState::Gone,
                        None => RowState::Fine,
                    };
                    let row = ListRow {
                        time: clock.hour(d.time),
                        title: d.name.clone(),
                        place: Place::Host(d.host.clone()),
                        size: d.size,
                        state,
                        ..ListRow::default()
                    };
                    let on = clock.day_of(d.time);
                    match days.last_mut().filter(|(day, _)| *day == on) {
                        Some((_, day)) => day.rows.push(row),
                        None => days.push((on, ListDay { name: webhistory::day_name(on, clock.day()), rows: vec![row] })),
                    }
                }
                days.into_iter().map(|(_, day)| day).collect()
            }
        };
        self.urls = urls;
        // A new filter starts at its first row. Else the same page stays
        // chosen, or the row now at its place.
        let last = self.urls.len().checked_sub(1);
        self.shown.chosen = if typed {
            last.map(|_| 0)
        } else {
            let same = chosen.and_then(|url| self.urls.iter().position(|u| *u == url));
            same.or_else(|| last.map(|last| self.shown.chosen.unwrap_or(0).min(last)))
        };
        if typed {
            self.shown.scroll = 0.0;
        }
        true
    }

    /// `update`, with the rows in view staying where they are drawn when
    /// others come or go above them.
    pub fn update_in_place(&mut self, history: &History, bookmarks: &Bookmarks, downloads: &Downloads, rev: u64, (clock, scale): (Clock, f32)) -> bool {
        let first = list_row_from(&self.shown, self.shown.scroll, scale);
        let top = self.url(first).map(str::to_string).zip(list_row_place(&self.shown, first, scale));
        if !self.update(history, bookmarks, downloads, rev, clock) {
            return false;
        }
        // At the top what is new shows.
        if self.shown.scroll > 0.0
            && let Some((url, (was, _))) = top
            && let Some((now, _)) = self.urls.iter().position(|u| *u == url).and_then(|row| list_row_place(&self.shown, row, scale))
        {
            self.shown.scroll = (self.shown.scroll + now - was).max(0.0);
        }
        true
    }

    /// Moves the choice by `rows`, stopping at the ends.
    pub fn step(&mut self, rows: isize) {
        if let Some(last) = self.urls.len().checked_sub(1) {
            let at = self.shown.chosen.unwrap_or(0);
            self.shown.chosen = Some(at.saturating_add_signed(rows).min(last));
        }
    }

    pub fn chosen(&self) -> Option<&str> {
        self.url(self.shown.chosen?)
    }

    pub fn url(&self, row: usize) -> Option<&str> {
        self.urls.get(row).map(String::as_str)
    }
}

/// How far down a list is scrolled so that its chosen row, `place` (its top
/// and height), shows in a view `height` high; as little as that takes.
pub fn scroll_to(scroll: f32, place: (f32, f32), height: f32) -> f32 {
    let (top, h) = place;
    if top < scroll {
        top
    } else if top + h > scroll + height {
        (top + h - height).max(0.0)
    } else {
        scroll
    }
}

/// `scroll` within what can be scrolled.
pub fn scroll_within(scroll: f32, content: f32, height: f32) -> f32 {
    scroll.min(content - height).max(0.0)
}

/// What "Clear…" starts with: only what the list shows. `separate`: agents
/// have a store of their own. `chrome`: there is a profile of Chrome's.
pub fn clear_sheet(separate: bool, chrome: bool) -> Clear {
    Clear { history: true, cookies: false, cache: false, agents: separate.then_some(false), chrome: chrome.then_some(false) }
}

// The source of a page ------------------------------------------------------

/// The name of the file the source of a page of `host` is shown from, the
/// `n`th. Only plain characters of the host go in: it is the page's word.
pub fn source_name(host: Option<&str>, n: u64, now: u64) -> String {
    let host: String = host.unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')).take(80).collect();
    let host = host.trim_matches(['.', '-']);
    let (year, month, day) = civil((now / (24 * 60 * 60)) as i64);
    let host = if host.is_empty() { "page" } else { host };
    format!("{host}-{year}{month:02}{day:02}-{:05}-{n}.html", now % (24 * 60 * 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 60 * 60;
    const CLOCK: Clock = Clock { now: 20_000 * DAY + 3_600, offset: 0 };

    fn stores() -> (History, Bookmarks) {
        let (mut h, mut b) = (History::default(), Bookmarks::default());
        h.visit("https://a.test/old", "Old", CLOCK.now - DAY, false);
        h.visit("https://a.test/agent", "By an agent", CLOCK.now - 120, true);
        h.visit("https://b.test/new", "New", CLOCK.now, false);
        b.toggle("https://b.test/new", "Mine", 1);
        b.toggle("https://c.test/", "Other", 2);
        (h, b)
    }

    #[test]
    fn suggestions_come_with_typing_and_are_walked_through() {
        let (h, b) = stores();
        let mut s = Suggest::default();
        s.start("https://a.test/old");
        s.typed("https://a.test/old", &h, &b);
        assert!(s.shown.rows.is_empty(), "nothing typed yet");
        assert!(!s.step(1), "the arrows are the field's");
        s.typed("test", &h, &b);
        assert_eq!(s.shown.rows.len(), 4);
        assert_eq!(s.chosen(), None);
        assert!(s.step(1));
        assert_eq!(s.chosen(), s.url(0));
        s.step(-1);
        assert_eq!(s.chosen(), None, "back to what was typed");
        s.step(-1);
        assert_eq!(s.chosen(), s.url(3));
        s.step(1);
        assert_eq!(s.chosen(), None);
        s.step(1);
        // More is typed: the choice was among others.
        s.typed("b.test", &h, &b);
        assert_eq!((s.shown.rows.len(), s.chosen()), (1, None));
        assert!(s.shown.rows[0].bookmark && s.shown.rows[0].title == "Mine");
        assert_eq!(s.url(7), None);
    }

    #[test]
    fn a_page_is_searched_after_a_pause() {
        let now = Instant::now();
        let mut f = Finding::default();
        f.typed(now);
        assert_eq!(f.due, None, "nothing to look for");
        f.field.insert("sur");
        f.typed(now);
        assert_eq!(f.due, Some(now + PAUSE));
        assert_eq!(f.ask(), ("sur".to_string(), true));
        assert_eq!(f.due, None);
        f.found("sur", true, Some(1), Some(17));
        assert_eq!(f.shown.count, Some((1, 17)));
        assert_eq!(f.ask(), ("sur".to_string(), false), "the next match");
        // The answer to a text that is no longer there says nothing.
        f.field.insert("f");
        f.typed(now);
        assert_eq!(f.shown.count, None);
        f.found("sur", true, Some(2), Some(17));
        assert_eq!(f.shown.count, None);
        // Back at it before the pause is over: nothing is searched, and what
        // was found still holds.
        f.field.backspace();
        f.typed(now);
        assert_eq!((f.due, f.shown.count), (None, Some((2, 17))));
        // Emptied: asked again, to take the marks away.
        f.ask();
        f.field.select_all();
        f.field.backspace();
        f.typed(now);
        assert!(f.due.is_some());
        assert_eq!(f.ask(), (String::new(), true));
    }

    #[test]
    fn what_was_found_is_said_as_far_as_it_is_known() {
        let mut f = Finding::default();
        f.field.insert("x");
        f.ask();
        for (matched, at, count, want) in [
            (false, None, None, Some((0, 0))),
            (false, None, Some(0), Some((0, 0))),
            (true, None, None, None),
            (true, None, Some(0), None),
            (true, None, Some(4), Some((0, 4))),
            (true, Some(3), Some(4), Some((3, 4))),
        ] {
            f.found("x", matched, at, count);
            assert_eq!(f.shown.count, want);
        }
        f.new_page();
        assert_eq!((f.shown.count, f.ask().1), (None, true));
    }

    #[test]
    fn a_list_is_made_again_only_when_it_changed() {
        let (mut h, b) = stores();
        let mut l = Listing::new(ListKind::History);
        assert!(l.update(&h, &b, &Downloads::default(), 1, CLOCK));
        assert!(!l.update(&h, &b, &Downloads::default(), 1, CLOCK));
        let names: Vec<_> = l.shown.days.iter().map(|d| (d.name.as_str(), d.rows.len())).collect();
        assert_eq!(names, [("Today", 2), ("Yesterday", 1)]);
        assert_eq!(l.shown.days[0].rows[0].time, "01:00");
        assert!(!l.shown.days[0].rows[0].agent && l.shown.days[0].rows[1].agent);
        assert_eq!(l.chosen(), Some("https://b.test/new"));
        l.step(1);
        assert_eq!(l.chosen(), Some("https://a.test/agent"));
        // A page visited meanwhile does not move the choice.
        h.visit("https://z.test/", "", CLOCK.now + 1, false);
        assert!(l.update(&h, &b, &Downloads::default(), 2, CLOCK));
        assert_eq!((l.shown.chosen, l.chosen()), (Some(2), Some("https://a.test/agent")));
        // Removed: the row that is there now.
        h.remove("https://a.test/agent");
        l.update(&h, &b, &Downloads::default(), 3, CLOCK);
        assert_eq!(l.chosen(), Some("https://a.test/old"));
        l.step(9);
        assert_eq!(l.chosen(), Some("https://a.test/old"));
        l.step(-9);
        assert_eq!(l.shown.chosen, Some(0));
        // Another day has other headings.
        assert!(l.update(&h, &b, &Downloads::default(), 3, Clock { now: CLOCK.now + DAY, ..CLOCK }));
        assert_eq!(l.shown.days[0].name, "Yesterday");
    }

    #[test]
    fn rows_that_come_above_do_not_move_those_in_view() {
        let (mut h, b) = stores();
        for i in 0..40 {
            h.visit(&format!("https://many.test/{i}"), "", CLOCK.now, false);
        }
        let files = Downloads::default();
        for scale in [1.0, 2.0] {
            let mut l = Listing::new(ListKind::History);
            l.update_in_place(&h, &b, &files, 1, (CLOCK, scale));
            let row = list_row_place(&l.shown, 0, scale).unwrap().1;
            h.visit(&format!("https://top.test/{scale}"), "", CLOCK.now + 1, false);
            l.update_in_place(&h, &b, &files, 2, (CLOCK, scale));
            assert_eq!(l.shown.scroll, 0.0, "at the top the new one shows");
            l.shown.scroll = 10.5 * row;
            h.visit(&format!("https://new.test/{scale}"), "", CLOCK.now + 2, false);
            assert!(l.update_in_place(&h, &b, &files, 3, (CLOCK, scale)));
            assert_eq!(l.shown.scroll, 11.5 * row);
            // A page from above the view comes to the top: nothing in view moves.
            let above = l.url(4).unwrap().to_string();
            h.visit(&above, "", CLOCK.now + 3, false);
            l.update_in_place(&h, &b, &files, 4, (CLOCK, scale));
            assert_eq!((l.url(0), l.shown.scroll), (Some(above.as_str()), 11.5 * row));
            l.field.insert("many");
            l.update_in_place(&h, &b, &files, 4, (CLOCK, scale));
            assert_eq!(l.shown.scroll, 0.0, "a filter starts at its first row");
        }
    }

    #[test]
    fn a_filter_starts_at_the_first_row_it_leaves() {
        let (h, b) = stores();
        let mut l = Listing::new(ListKind::History);
        l.update(&h, &b, &Downloads::default(), 1, CLOCK);
        l.step(2);
        l.shown.scroll = 50.0;
        l.field.insert("a.test");
        assert!(l.update(&h, &b, &Downloads::default(), 1, CLOCK));
        assert_eq!((l.shown.chosen, l.shown.scroll), (Some(0), 0.0));
        l.field.insert(" nowhere");
        l.update(&h, &b, &Downloads::default(), 1, CLOCK);
        assert_eq!((l.shown.chosen, l.chosen()), (None, None));
        l.step(1);
        assert_eq!(l.chosen(), None);
    }

    #[test]
    fn bookmarks_keep_their_order() {
        let (h, b) = stores();
        let mut l = Listing::new(ListKind::Bookmarks);
        l.update(&h, &b, &Downloads::default(), 1, CLOCK);
        assert_eq!((l.url(0), l.url(1)), (Some("https://b.test/new"), Some("https://c.test/")));
        assert_eq!(l.shown.days[0].rows[0].title, "Mine");
        l.field.insert("OTHER");
        l.update(&h, &b, &Downloads::default(), 1, CLOCK);
        assert_eq!((l.url(0), l.url(1)), (Some("https://c.test/"), None));
    }

    #[test]
    fn downloads_are_by_day_and_say_what_became_of_them() {
        use crate::webdownloads::Record;
        let (h, b) = stores();
        let mut d = Downloads::default();
        let here = std::env::current_exe().unwrap();
        let file = |name: &str, path: &std::path::Path, time| Record {
            id: 0,
            name: name.into(),
            path: path.into(),
            host: "files.test".into(),
            size: Some(9),
            time,
            failed: None,
        };
        d.add(file("old.zip", "/nowhere/at/all.zip".as_ref(), CLOCK.now - DAY));
        d.add(Record { failed: Some("The network went".into()), size: None, ..file("half.zip", &here, CLOCK.now - 60) });
        d.add(file("new.zip", &here, CLOCK.now));
        let mut l = Listing::new(ListKind::Downloads);
        l.update(&h, &b, &d, 1, CLOCK);
        let names: Vec<_> = l.shown.days.iter().map(|d| (d.name.as_str(), d.rows.len())).collect();
        assert_eq!(names, [("Today", 2), ("Yesterday", 1)]);
        let states: Vec<_> = l.shown.days.iter().flat_map(|d| &d.rows).map(|r| (r.title.as_str(), r.state.clone())).collect();
        let failed = RowState::Failed("The network went".into());
        assert_eq!(states, [("new.zip", RowState::Fine), ("half.zip", failed), ("old.zip", RowState::Gone)]);
        assert_eq!(l.chosen(), Some("3"));
        d.remove(3);
        l.update(&h, &b, &d, 2, CLOCK);
        assert_eq!(l.chosen(), Some("2"), "the row that is there now");
    }

    #[test]
    fn one_field_has_the_keys() {
        let mut t = Tools::default();
        assert!(!t.has_keys() && !t.takes_text() && t.field_mut().is_none());
        t.find = Some(Finding::default());
        assert!(t.has_keys() && t.takes_text());
        t.field_mut().unwrap().insert("x");
        t.refresh();
        assert_eq!(t.find.as_ref().unwrap().shown.field.text, "x");
        // The page was clicked: it has the keys, the band stays.
        t.find.as_mut().unwrap().keys = false;
        assert!(!t.has_keys() && !t.takes_text() && t.field_mut().is_none());
        t.list = Some(Listing::new(ListKind::History));
        assert!(t.has_keys() && t.takes_text());
        // The sheet takes keys but no text.
        t.list.as_mut().unwrap().shown.clear = Some(clear_sheet(false, false));
        assert!(t.has_keys() && !t.takes_text() && t.field_mut().is_none());
    }

    #[test]
    fn the_chosen_row_is_scrolled_into_view() {
        assert_eq!(scroll_to(0.0, (10.0, 30.0), 100.0), 0.0);
        assert_eq!(scroll_to(0.0, (90.0, 30.0), 100.0), 20.0);
        assert_eq!(scroll_to(80.0, (40.0, 30.0), 100.0), 40.0);
        assert_eq!(scroll_within(-5.0, 300.0, 100.0), 0.0);
        assert_eq!(scroll_within(500.0, 300.0, 100.0), 200.0);
        assert_eq!(scroll_within(50.0, 80.0, 100.0), 0.0);
    }

    #[test]
    fn a_store_apart_is_offered_only_when_there_is_one() {
        assert_eq!((clear_sheet(false, false).agents, clear_sheet(false, false).chrome), (None, None));
        assert_eq!(clear_sheet(false, true).chrome, Some(false), "deleted only when asked");
        assert_eq!(clear_sheet(true, false).agents, Some(false), "cleared only when asked");
        assert!(!clear_sheet(true, false).cookies && !clear_sheet(true, false).cache);
    }

    #[test]
    fn a_source_is_named_after_its_host_and_nothing_else() {
        assert_eq!(source_name(Some("docs.nyx.test"), 2, 86_400 + 61), "docs.nyx.test-19700102-00061-2.html");
        for host in [None, Some(""), Some("../../"), Some("...")] {
            assert_eq!(source_name(host, 1, 0), "page-19700101-00000-1.html");
        }
        let name = source_name(Some("../a/b\u{202e}\n[::1]"), 1, 0);
        assert!(!name.contains(['/', '\n', '[', ':', '\u{202e}']) && !name.starts_with('.'), "{name}");
        assert!(source_name(Some(&"a".repeat(5000)), 1, 0).len() < 120);
    }
}
