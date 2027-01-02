//! The keys of the surface. What a letter does to a point or a turn is what
//! the button that shows this letter does: what is not offered cannot be done.

use std::time::{Duration, Instant};

use super::act::{CouncilAct, FieldId, PanelId, View};
use super::view::{Button, CouncilView, PanelView};
use crate::gitpanel::Key;

/// ⌘↩ and ⌘⌫ work when what they are for was in view this long, so that a key
/// meant for something else approves nothing.
const SEEN: Duration = Duration::from_millis(500);

/// For the list of all keys.
pub const KEYS: &[(&str, &[(&str, &str)])] = &[
    (
        "Anywhere",
        &[
            ("j k ↓ ↑", "The next row or turn, or the one before"),
            ("n p", "The next point that is open, or the one before"),
            ("↩ Esc", "Into it, and back out"),
            ("⇧⌘↩", "Over the whole tab, and back"),
            ("r", "Write. ⇥ changes who gets it"),
            ("w", "To where it was said, in both terminals"),
            ("g c g p g e", "Talk, plan, evidence"),
            ("g h g m", "The past, the memory"),
            ("t", "Only where minds changed"),
            ("m", "The next mode"),
            ("=", "Compares two branches"),
            ("Space", "Folds and unfolds"),
        ],
    ),
    ("On a turn", &[("i", "An idea"), ("D", "Make a point of it"), ("E", "Prove it"), ("B", "Branch here"), ("P", "Publish a private note")]),
    (
        "On an open point",
        &[
            ("s", "Ask sealed"),
            ("x", "Switch sides"),
            ("e", "Ask for evidence"),
            ("E", "Prove it with an experiment"),
            ("I", "A third idea"),
            ("z", "Freeze it, or go on"),
            ("c", "Decide it in your words"),
        ],
    ),
    ("When something waits for you", &[("v", "Reveal now"), ("⌘↩", "Approve"), ("⌘⌫", "Reject, with a reason"), ("1 – 9", "Choose a way")]),
    ("In the past", &[("← →", "By what mattered"), ("⇧← ⇧→", "One by one"), ("m", "Marks this moment"), ("=", "Compares with the marked one"), ("B", "Branch from here")]),
];

/// What the keys remember between two of them.
#[derive(Clone, Debug, Default)]
pub struct Keys {
    /// `g` was pressed.
    goes: bool,
    /// What ⌘↩ would do, and since when that is in view.
    main: Option<(CouncilAct, Instant)>,
}

impl Keys {
    /// To be told after each frame: what is in view since when.
    pub fn saw(&mut self, v: &CouncilView, now: Instant) {
        let main = v.main.as_ref().filter(|act| v.shows(act));
        if self.main.as_ref().map(|(act, _)| act) != main {
            self.main = main.map(|act| (act.clone(), now));
        }
    }

    /// The act of a key. None: it does nothing, or it is for the text of the
    /// field that has the keys.
    pub fn act(&mut self, v: &CouncilView, key: &Key, (cmd, shift): (bool, bool), now: Instant) -> Option<CouncilAct> {
        let goes = std::mem::take(&mut self.goes);
        if cmd {
            return match key {
                Key::Enter if shift => Some(CouncilAct::Bigger),
                Key::Enter => self.main.as_ref().filter(|(act, at)| v.main.as_ref() == Some(act) && now.duration_since(*at) >= SEEN).map(|(act, _)| act.clone()),
                Key::Backspace => {
                    let seen = self.main.as_ref().is_some_and(|(_, at)| now.duration_since(*at) >= SEEN);
                    (seen && v.writes.is_none() && matches!(v.panel, Some(PanelView::Approve(_)))).then_some(CouncilAct::Reject)
                }
                _ => None,
            };
        }
        if let Some((_, enter)) = &v.writes {
            return match key {
                Key::Escape => Some(CouncilAct::Back),
                Key::Tab => v.field.as_ref().filter(|f| f.keys && !f.receivers.is_empty()).map(|_| CouncilAct::NextReceiver),
                Key::Enter if !shift => enter.clone(),
                _ => None,
            };
        }
        match key {
            Key::Escape => Some(CouncilAct::Back),
            Key::Enter => Some(CouncilAct::Enter),
            Key::Down => Some(CouncilAct::Move(1)),
            Key::Up => Some(CouncilAct::Move(-1)),
            Key::Left | Key::Right if v.replay.is_some() => {
                let by = if *key == Key::Left { -1 } else { 1 };
                Some(if shift { CouncilAct::StepOne(by) } else { CouncilAct::Step(by) })
            }
            Key::Char(c) if goes => match c.as_str() {
                "c" => Some(CouncilAct::Show(View::Talk)),
                "p" => Some(CouncilAct::Show(View::Plan)),
                "e" => Some(CouncilAct::Show(View::Evidence)),
                "h" => Some(CouncilAct::Past),
                "m" => Some(CouncilAct::Panel(PanelId::Memory)),
                _ => None,
            },
            Key::Char(c) if c == "g" => {
                self.goes = true;
                None
            }
            Key::Char(c) => offered(v, c).or_else(|| if v.replay.is_some() { past(c) } else { common(c) }),
            _ => None,
        }
    }
}

/// In the past there is nothing to write and no mode to choose.
fn past(c: &str) -> Option<CouncilAct> {
    match c {
        "m" => Some(CouncilAct::MarkMoment),
        "r" => None,
        _ => common(c),
    }
}

fn common(c: &str) -> Option<CouncilAct> {
    Some(match c {
        "j" => CouncilAct::Move(1),
        "k" => CouncilAct::Move(-1),
        "n" => CouncilAct::MoveOpen(1),
        "p" => CouncilAct::MoveOpen(-1),
        "r" => CouncilAct::Write(FieldId::Say, None),
        "w" => CouncilAct::Source,
        "t" => CouncilAct::TurningPoints,
        "m" => CouncilAct::NextMode,
        "=" => CouncilAct::Compare,
        "?" => CouncilAct::Panel(PanelId::Keys),
        " " => CouncilAct::Fold,
        _ => return None,
    })
}

/// The act of a button in view that shows this key. What is selected comes
/// before what waits for the person.
fn offered(v: &CouncilView, key: &str) -> Option<CouncilAct> {
    let of = |all: &[Button]| all.iter().find(|b| b.keys == key && !b.off).map(|b| b.act.clone());
    let topic = v.topic.as_ref().filter(|_| v.panel.is_none());
    let turns = |all: &[super::view::TurnView]| all.iter().filter(|t| t.selected).find_map(|t| of(&t.buttons));
    let talk = v.panel.is_none().then(|| turns(&v.talk.turns)).flatten();
    talk.or_else(|| topic.and_then(|t| turns(&t.turns).or_else(|| t.deadlock.as_ref().and_then(|d| of(&d.ways))).or_else(|| of(&t.buttons))))
        .or_else(|| v.needs.as_ref().and_then(|n| of(&n.buttons)))
        .or_else(|| v.replay.as_ref().and_then(|r| of(&r.buttons)))
}
