//! The menus NyX opens from its own buttons: the commands, from the title
//! bar, and where agents open their pages, from a page's address row. What
//! their rows are and what typing leaves of them; the highlight, the
//! scrolling and the place in the window are `sidebar_menu`'s.

use crate::actions::Action;
use crate::browsing::Engine;
use crate::commands::{self, Group, Now};
use crate::sidebar_menu::{self, ITEM_H, Menu, SEP_H};

/// What an item does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Does {
    Run(Action),
    /// Agents open their next pages in this one.
    AgentsIn(Engine),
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
    Agents,
}

pub type Popup = Menu<Kind, Row>;

/// Said when the filter leaves nothing.
const NONE: &str = "No command with that name";
const STAY: &str = "Pages already open stay as they are";
/// Most characters of a filter: no name is as long.
const FILTER: usize = 40;

impl Popup {
    pub fn commands(now: Now, at: (f32, f32)) -> Popup {
        Self::open(Kind::Commands { now, filter: String::new() }, command_rows(&now, ""), at)
    }

    pub fn agents(engine: Engine, at: (f32, f32)) -> Popup {
        let item = |to: Engine| {
            let holds = to == engine;
            // The keys switch to the other one.
            let keys = if holds { "" } else { commands::keys(Action::SwitchEngine) };
            Row::Item(Item { does: Does::AgentsIn(to), name: to.name().into(), keys, dim: false, ticked: Some(holds) })
        };
        Self::open(Kind::Agents, vec![item(Engine::WebKit), item(Engine::Chrome), Row::Line, Row::Note(STAY)], at)
    }

    fn open(target: Kind, entries: Vec<Row>, at: (f32, f32)) -> Popup {
        Menu { highlight: sidebar_menu::first(&entries), target, entries, at, top: 0, scroll_px: 0.0 }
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
        self.scroll_px = 0.0;
    }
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
    fn the_engine_that_holds_is_ticked() {
        for engine in [Engine::WebKit, Engine::Chrome] {
            let mut p = Popup::agents(engine, (0.0, 0.0));
            let ticked: Vec<&str> =
                p.entries.iter().filter_map(|r| if let Row::Item(i) = r { i.ticked.unwrap().then_some(i.name.as_str()) } else { None }).collect();
            assert_eq!(ticked, [engine.name()]);
            assert!(p.entries.contains(&Row::Note(STAY)));
            let same = p.clone();
            p.typed("c");
            assert_eq!(p, same, "it has no filter");
        }
    }
}
