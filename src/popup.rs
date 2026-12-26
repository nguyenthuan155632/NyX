//! The menus NyX opens from its own buttons: the commands, from the title
//! bar, which engine shows a page, from its address row, the language of
//! voice typing, from the status bar, and the agents Pilot can tell, from its
//! strip. What their rows are and what typing leaves of them; the highlight, the
//! scrolling and the place in the window are `sidebar_menu`'s.

use crate::actions::Action;
use crate::browsing::Engine;
use crate::commands::{self, Group, Now};
use crate::pilot::{Agent, Dest};
use crate::sidebar_menu::{self, ITEM_H, Menu, SEP_H};
use crate::voice::language;

/// What an item does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Does {
    Run(Action),
    /// The page of this pane shows in this engine.
    ShowIn(u64, Engine),
    /// Voice expects the language of this code; "" finds it out.
    Speak(&'static str),
    /// It goes on expecting the language that is set, one of the config that
    /// is not offered.
    KeepLanguage,
    /// What Pilot shares goes to this agent.
    Tell(Agent),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Heading(&'static str),
    Line,
    /// Words that are no item.
    Note(&'static str),
    Item(Item),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub does: Does,
    pub name: String,
    pub keys: &'static str,
    /// It cannot act now.
    pub dim: bool,
    /// One of a choice, and whether it is the one that holds.
    pub ticked: Option<bool>,
}

/// Height of a heading and of a note, in points.
const WORDS_H: f32 = 26.0;

impl sidebar_menu::Row for Row {
    fn height(&self) -> f32 {
        match self {
            Row::Heading(_) | Row::Note(_) => WORDS_H,
            Row::Line => SEP_H,
            Row::Item(_) => ITEM_H,
        }
    }

    fn chosen(&self) -> bool {
        matches!(self, Row::Item(item) if !item.dim)
    }
}

/// Which menu it is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The commands as things were when it opened, and what was typed.
    Commands { now: Now, filter: String },
    /// Which engine shows the page of a pane.
    Engines,
    /// Which language voice expects.
    Languages,
    /// Which agent gets what Pilot shares.
    Agents,
}

pub type Popup = Menu<Kind, Row>;

/// Said when the filter leaves nothing.
const NONE: &str = "No command with that name";
const AGAIN: &str = "It loads again with other logins";
pub const ONLY: &str = "Private pages show in WebKit only";
pub const SESSIONS: &str = "A session keeps the engine it was made with";
const NOBODY: &str = "No Claude Code or Codex runs in NyX";
/// Most characters of a filter: no name is as long.
const FILTER: usize = 40;

impl Popup {
    pub fn commands(now: Now, at: (f32, f32)) -> Popup {
        Self::open(Kind::Commands { now, filter: String::new() }, command_rows(&now, ""), at)
    }

    /// For the page of `pane`, which `engine` shows. One that `stays` there says
    /// why: a private one because Chrome keeps what is done there.
    pub fn engines(pane: u64, engine: Engine, stays: Option<&'static str>, at: (f32, f32)) -> Popup {
        Self::open(Kind::Engines, engine_rows(pane, engine, stays), at)
    }

    /// `current` is the code that is set. The highlight starts on it.
    pub fn languages(current: Option<&str>, at: (f32, f32)) -> Popup {
        let mut entries: Vec<Row> = std::iter::once(("", "Auto (detect)"))
            .chain(language::LANGUAGES)
            .map(|(code, name)| {
                let holds = language::holds(code, current);
                Row::Item(Item { does: Does::Speak(code), name: name.into(), keys: code, dim: false, ticked: Some(holds) })
            })
            .collect();
        let ticked = |entries: &[Row]| entries.iter().position(|r| matches!(r, Row::Item(item) if item.ticked == Some(true)));
        if ticked(&entries).is_none() {
            entries.insert(1, Row::Item(Item { does: Does::KeepLanguage, name: language::short(current), keys: "", dim: false, ticked: Some(true) }));
        }
        let holds = ticked(&entries);
        let mut popup = Self::open(Kind::Languages, entries, at);
        popup.highlight = holds.unwrap_or(popup.highlight);
        popup
    }

    /// The agents that run now, the `current` one ticked.
    pub fn agents(live: &[Dest], current: Option<Agent>, at: (f32, f32)) -> Popup {
        let item = |d: &Dest| Row::Item(Item { does: Does::Tell(d.agent), name: d.label.clone(), keys: "", dim: false, ticked: Some(current == Some(d.agent)) });
        let entries = if live.is_empty() { vec![Row::Note(NOBODY)] } else { live.iter().map(item).collect() };
        Self::open(Kind::Agents, entries, at)
    }

    fn open(target: Kind, entries: Vec<Row>, at: (f32, f32)) -> Popup {
        Menu { highlight: sidebar_menu::first(&entries), target, entries, at, top: 0, by_hand: false, scroll_px: 0.0 }
    }

    /// What the item at `i` does; `None` for a dim one or no item.
    pub fn does(&self, i: usize) -> Option<Does> {
        match self.entries.get(i) {
            Some(Row::Item(item)) if !item.dim => Some(item.does),
            _ => None,
        }
    }

    /// Letters typed: the commands with them in their names stay.
    pub fn typed(&mut self, text: &str) {
        self.filtered(|filter| {
            let room = FILTER.saturating_sub(filter.chars().count());
            filter.extend(text.chars().filter(|c| !c.is_control()).take(room));
        });
    }

    /// Takes the last letter typed away, or all of them.
    pub fn untyped(&mut self, all: bool) {
        self.filtered(|filter| {
            if all {
                filter.clear();
            } else {
                filter.pop();
            }
        });
    }

    /// Things changed under the open menu: its rows say how they are now,
    /// and the highlight stays on what it was on. Whether they changed.
    pub fn refresh(&mut self, now: Now) -> bool {
        let on = match self.entries.get(self.highlight) {
            Some(Row::Item(item)) => Some(item.does),
            _ => None,
        };
        let entries = match &mut self.target {
            Kind::Commands { now: was, filter } => {
                *was = now;
                command_rows(was, filter)
            }
            // A pane keeps its engine: another one takes its place.
            // The language changes only through its menu, which closes then.
            // An agent that went is refused once it is chosen.
            Kind::Engines | Kind::Languages | Kind::Agents => return false,
        };
        if entries == self.entries {
            return false;
        }
        self.entries = entries;
        let same = |r: &Row| matches!(r, Row::Item(item) if Some(item.does) == on);
        self.highlight = self.entries.iter().position(same).unwrap_or(self.highlight.min(self.entries.len() - 1));
        // Scrolled to where nothing can act, it stays there.
        if !self.by_hand && self.does(self.highlight).is_none() {
            self.highlight = sidebar_menu::first(&self.entries);
        }
        true
    }

    fn filtered(&mut self, change: impl FnOnce(&mut String)) {
        let Kind::Commands { now, filter } = &mut self.target else {
            return;
        };
        let before = filter.clone();
        change(filter);
        // A space alone asks for nothing.
        if filter.trim().is_empty() {
            filter.clear();
        }
        if *filter == before {
            return;
        }
        self.entries = command_rows(now, filter);
        self.highlight = sidebar_menu::first(&self.entries);
        self.top = 0;
        self.by_hand = false;
        self.scroll_px = 0.0;
    }
}

/// The engines, the one that holds ticked.
fn engine_rows(pane: u64, engine: Engine, stays: Option<&'static str>) -> Vec<Row> {
    let item = |to: Engine| {
        let holds = to == engine;
        Row::Item(Item { does: Does::ShowIn(pane, to), name: to.name().into(), keys: "", dim: stays.is_some() && !holds, ticked: Some(holds) })
    };
    vec![item(Engine::WebKit), item(Engine::Chrome), Row::Line, Row::Note(stays.unwrap_or(AGAIN))]
}

/// Closes the menus open over the panes, as another pane gets the keys: they
/// act on the one that had them. Whether one was open.
pub fn close_all(popup: &mut Option<Popup>, sidebar: &mut Option<Menu>) -> bool {
    popup.take().is_some() | sidebar.take().is_some()
}

/// The commands whose names have every word of `filter` in them, under the
/// headings of their groups.
fn command_rows(now: &Now, filter: &str) -> Vec<Row> {
    let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    let mut rows = Vec::new();
    for group in Group::ALL {
        let items: Vec<Row> = commands::TABLE
            .iter()
            .filter(|c| c.group == Some(group))
            .map(|c| (c, now.name(c)))
            .filter(|(_, name)| {
                let name = name.to_lowercase();
                words.iter().all(|w| name.contains(w.as_str()))
            })
            .map(|(c, name)| Row::Item(Item { does: Does::Run(c.action), name: name.into(), keys: c.keys, dim: !now.acts(c.action), ticked: None }))
            .collect();
        if !items.is_empty() {
            rows.push(Row::Heading(group.name()));
            rows.extend(items);
        }
    }
    if rows.is_empty() {
        rows.push(Row::Note(NONE));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Now {
        Now { text: true, tabs: 2, web_toggles: true, ..Now::default() }
    }

    fn names(p: &Popup) -> Vec<&str> {
        p.entries.iter().filter_map(|r| if let Row::Item(i) = r { Some(i.name.as_str()) } else { None }).collect()
    }

    #[test]
    fn every_command_of_the_menu_is_in_it_once() {
        let p = Popup::commands(now(), (0.0, 0.0));
        assert_eq!(names(&p).len(), commands::TABLE.iter().filter(|c| c.group.is_some()).count());
        assert_eq!(p.entries.iter().filter(|r| matches!(r, Row::Heading(_))).count(), Group::ALL.len());
        assert_eq!(p.does(p.highlight), Some(Does::Run(Action::WebPage)));
        let dim = p.entries.iter().position(|r| matches!(r, Row::Item(i) if i.does == Does::Run(Action::HandBack))).unwrap();
        assert_eq!(p.does(dim), None, "no page to hand back");
    }

    #[test]
    fn typing_filters_by_name() {
        let mut p = Popup::commands(now(), (0.0, 0.0));
        p.step(-1, 200.0);
        assert!(p.top > 0);
        p.typed("SPL");
        assert_eq!(names(&p), ["Split right", "Split down"]);
        assert_eq!((p.top, p.does(p.highlight)), (0, Some(Does::Run(Action::SplitRight))));
        p.typed(" down");
        assert_eq!(names(&p), ["Split down"]);
        p.untyped(true);
        assert_eq!(p, Popup::commands(now(), (0.0, 0.0)));
        p.typed(" ");
        assert_eq!(p, Popup::commands(now(), (0.0, 0.0)));
        p.typed("xyz");
        assert_eq!((p.entries.clone(), p.does(p.highlight)), (vec![Row::Note(NONE)], None));
        p.step(1, 200.0);
        p.scroll(3, 200.0);
        assert_eq!(p.does(p.highlight), None);
        for _ in 0..3 {
            p.untyped(false);
        }
        assert_eq!(p, Popup::commands(now(), (0.0, 0.0)));
        // Only what cannot act is left: nothing is highlighted to run.
        p.typed("hand page back");
        assert_eq!((names(&p).len(), p.does(p.highlight)), (1, None));
        p.typed(&"ế".repeat(500));
        assert!(matches!(&p.target, Kind::Commands { filter, .. } if filter.chars().count() == FILTER));
    }

    #[test]
    fn arrows_pass_over_what_cannot_act() {
        let mut p = Popup::commands(now(), (0.0, 0.0));
        let start = p.highlight;
        let able = (0..p.entries.len()).filter(|&i| p.does(i).is_some()).count();
        for n in 0..able {
            assert!(p.does(p.highlight).is_some(), "{n}");
            assert!(n == 0 || p.highlight != start);
            p.step(1, 300.0);
            let end = sidebar_menu::shown_end(&p.entries, p.top, sidebar_menu::body(&p.entries, 300.0).unwrap());
            assert!((p.top..end).contains(&p.highlight), "{n}: out of sight");
        }
        assert_eq!((p.highlight, p.top), (start, 0));
    }

    #[test]
    fn no_menu_outlives_the_pane_it_acts_on() {
        let target = sidebar_menu::Target { root: "/p".into(), rel: "a".into(), kind: sidebar_menu::Kind::File, lossy: false };
        for popup in [Popup::commands(now(), (0.0, 0.0)), Popup::engines(1, Engine::WebKit, None, (0.0, 0.0))] {
            let (mut popup, mut menu) = (Some(popup), None);
            assert!(close_all(&mut popup, &mut menu));
            assert_eq!((popup, menu), (None, None));
        }
        let (mut popup, mut menu) = (None, Some(Menu::new(target, (0.0, 0.0))));
        assert!(close_all(&mut popup, &mut menu) && menu.is_none());
        assert!(!close_all(&mut popup, &mut menu), "none is open");
    }

    #[test]
    fn an_open_menu_follows_what_can_act() {
        let mut p = Popup::commands(now(), (0.0, 0.0));
        p.typed("page");
        let at = |p: &Popup, action| p.entries.iter().position(|r| matches!(r, Row::Item(i) if i.does == Does::Run(action))).unwrap();
        let hand = at(&p, Action::HandBack);
        assert_eq!(p.does(hand), None);
        while p.does(p.highlight) != Some(Does::Run(Action::ToggleWebPanes)) {
            p.step(1, 300.0);
        }
        let later = Now { hand_back: true, web_shown: true, ..now() };
        assert!(p.refresh(later));
        assert_eq!(p.does(hand), Some(Does::Run(Action::HandBack)));
        assert!(names(&p).contains(&"Hide web pages") && !names(&p).contains(&"New tab"), "{:?}", names(&p));
        assert_eq!(p.does(p.highlight), Some(Does::Run(Action::ToggleWebPanes)));
        assert!(!p.refresh(later), "nothing changed");
        // What it was on can act no more: it goes to one that can.
        p.highlight = hand;
        assert!(p.refresh(now()));
        assert!(p.does(p.highlight).is_some());
        // The other menu is about its page, whatever agents use.
        let mut p = Popup::engines(1, Engine::WebKit, None, (0.0, 0.0));
        assert!(!p.refresh(Now { engine: Engine::Chrome, ..now() }));
    }

    #[test]
    fn the_wheel_moves_what_is_drawn_and_stays() {
        let height = 240.0;
        let drawn = |p: &Popup| {
            let room = sidebar_menu::body(&p.entries, height).unwrap();
            let top = sidebar_menu::shown_top(&p.entries, p.top, p.highlight, p.by_hand, room);
            (top, sidebar_menu::shown_end(&p.entries, top, room))
        };
        let mut p = Popup::commands(now(), (0.0, 0.0));
        assert_eq!(drawn(&p).0, 0);
        p.scroll(1, height);
        assert_eq!(drawn(&p).0, 1, "the first step shows");
        // Down over rows that are all dim, a step at a time, and up again.
        let mut p = Popup::commands(Now { tabs: 1, ..Now::default() }, (0.0, 0.0));
        let last = sidebar_menu::last_top(&p.entries, sidebar_menu::body(&p.entries, height).unwrap());
        let mut dim = 0;
        for top in (1..=last).chain((0..last).rev()) {
            let delta = if top > drawn(&p).0 { 1 } else { -1 };
            p.scroll(delta, height);
            let (from, end) = drawn(&p);
            assert_eq!(from, top);
            assert!((from..end).contains(&p.highlight), "{top}: the highlight is out of sight");
            dim += usize::from(p.does(p.highlight).is_none());
        }
        assert!(dim > 0, "no part had only dim rows");
        // The arrows go on from what is in sight.
        while p.does(p.highlight).is_some() {
            p.scroll(1, height);
        }
        let (from, end) = drawn(&p);
        p.step(1, height);
        assert!(p.highlight >= end && p.does(p.highlight).is_some(), "{from}..{end}: {}", p.highlight);
        assert!((drawn(&p).0..drawn(&p).1).contains(&p.highlight));
    }

    #[test]
    fn the_language_that_is_set_is_ticked() {
        let ticked = |p: &Popup| p.entries.iter().position(|r| matches!(r, Row::Item(i) if i.ticked == Some(true)));
        for (current, does) in [(None, ""), (Some("vi"), "vi"), (Some("RU"), "ru")] {
            let p = Popup::languages(current, (0.0, 0.0));
            assert_eq!((p.entries.len(), ticked(&p)), (11, Some(p.highlight)));
            assert_eq!(p.does(p.highlight), Some(Does::Speak(does)));
        }
        // One of the config that is not offered.
        let p = Popup::languages(Some("th"), (0.0, 0.0));
        assert_eq!((ticked(&p), p.does(p.highlight), names(&p)[1]), (Some(p.highlight), Some(Does::KeepLanguage), "TH"));
    }

    #[test]
    fn the_engine_that_holds_is_ticked() {
        for engine in [Engine::WebKit, Engine::Chrome] {
            let mut p = Popup::engines(7, engine, None, (0.0, 0.0));
            let ticked: Vec<&str> =
                p.entries.iter().filter_map(|r| if let Row::Item(i) = r { i.ticked.unwrap().then_some(i.name.as_str()) } else { None }).collect();
            assert_eq!(ticked, [engine.name()]);
            assert!(p.entries.contains(&Row::Note(AGAIN)));
            assert_eq!((p.does(0), p.does(1)), (Some(Does::ShowIn(7, Engine::WebKit)), Some(Does::ShowIn(7, Engine::Chrome))));
            let same = p.clone();
            p.typed("c");
            assert_eq!(p, same, "it has no filter");
        }
        for why in [ONLY, SESSIONS] {
            let p = Popup::engines(7, Engine::WebKit, Some(why), (0.0, 0.0));
            assert_eq!((p.does(1), p.entries.last()), (None, Some(&Row::Note(why))));
        }
    }
}
