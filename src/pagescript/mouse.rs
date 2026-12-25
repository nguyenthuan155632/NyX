//! What the mouse does beside a plain click: how it is told, and the calls to
//! the script for it (see `assets/mouse.js`).

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{call, quote};

/// A key that is held during a click.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Held {
    Shift,
    Command,
    Option,
    Control,
}

impl Held {
    pub const ALL: [Held; 4] = [Held::Shift, Held::Command, Held::Option, Held::Control];

    /// Its name, for people and for the script.
    pub fn name(self) -> &'static str {
        match self {
            Held::Shift => "shift",
            Held::Command => "command",
            Held::Option => "option",
            Held::Control => "control",
        }
    }

    pub fn named(name: &str) -> Option<Held> {
        Held::ALL.into_iter().find(|key| key.name() == name)
    }
}

/// How a click is done; by default a plain one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct How {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub double: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub right: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<Held>,
}

impl How {
    pub fn is_plain(&self) -> bool {
        *self == How::default()
    }

    /// `click`, `double-click` or `right-click`.
    pub fn verb(&self) -> &'static str {
        match self {
            How { right: true, .. } => "right-click",
            How { double: true, .. } => "double-click",
            _ => "click",
        }
    }

    /// ` with shift and command`, or nothing.
    pub fn with(&self) -> String {
        let names: Vec<&str> = self.keys.iter().map(|key| key.name()).collect();
        match names.split_last() {
            None => String::new(),
            Some((last, [])) => format!(" with {last}"),
            Some((last, more)) => format!(" with {} and {last}", more.join(", ")),
        }
    }
}

/// Where the mouse goes: to an element, or to a point of the page as it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Ref(u32),
    At(f64, f64),
}

/// Where a drag goes to: a place, or so far to the right and down.
#[derive(Clone, Debug, PartialEq)]
pub enum Goal<T> {
    To(T),
    By(f64, f64),
}

/// One end of a drag for the script. `id`: for a point, what was found there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct End {
    pub id: Option<u32>,
    pub at: Option<(f64, f64)>,
}

impl End {
    fn words(self) -> String {
        let End { id, at } = self;
        quote(&match (id, at) {
            (Some(id), Some((x, y))) => json!({ "id": id, "x": x, "y": y }),
            (None, Some((x, y))) => json!({ "x": x, "y": y }),
            (id, None) => json!({ "id": id }),
        })
    }
}

fn goal(to: &Goal<End>) -> String {
    match to {
        Goal::To(end) => end.words(),
        Goal::By(dx, dy) => quote(&json!({ "by": [dx, dy] })),
    }
}

/// Clicks element `id`, or what was found in it at a point.
pub fn click_as(id: u32, at: Option<(f64, f64)>, how: &How) -> String {
    let (x, y) = at.unzip();
    let how = json!({ "double": how.double, "right": how.right, "keys": how.keys });
    call("click", &[quote(&id), quote(&x), quote(&y), quote(&how)])
}

/// Moves the mouse onto element `id`, or to a point in it, and leaves it there.
pub fn hover(id: u32, at: Option<(f64, f64)>) -> String {
    let (x, y) = at.unzip();
    call("hover", &[quote(&id), quote(&x), quote(&y)])
}

/// As `aim`, for both ends of a drag.
pub fn aim_drag(n: u64, from: End, to: &Goal<End>) -> String {
    call("aimDrag", &[quote(&n), from.words(), goal(to)])
}

/// What is at both ends, answered with a `Target` that has the other in `to`.
/// What a point is on gets a number from `next` on.
pub fn describe_drag(from: End, to: &Goal<End>, next: u32) -> String {
    call("describeDrag", &[from.words(), goal(to), quote(&next)])
}

/// Outlines both ends.
pub fn mark_drag(from: End, to: &Goal<End>, label: &str, ms: u32) -> String {
    call("markDrag", &[from.words(), goal(to), quote(label), quote(&ms)])
}

/// Drags it, once both are described.
pub fn drag(from: End, to: &Goal<End>) -> String {
    call("drag", &[from.words(), goal(to)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calls_name_both_ends_and_how_it_is_clicked() {
        let to = Goal::To(End { id: Some(9), at: Some((300.0, 20.5)) });
        assert!(drag(End { id: Some(5), at: None }, &to).contains(r#"__nyx.drag({"id":5}, {"id":9,"x":300.0,"y":20.5})"#));
        assert!(aim_drag(7, End { id: None, at: Some((1.0, 2.0)) }, &Goal::By(-40.0, 0.0)).contains(r#"__nyx.aimDrag(7, {"x":1.0,"y":2.0}, {"by":[-40.0,0.0]})"#));
        let how = How { double: true, keys: vec![Held::Shift], ..How::default() };
        assert!(click_as(3, None, &how).contains(r#"__nyx.click(3, null, null, {"double":true,"right":false,"keys":["shift"]})"#));
        assert!(hover(3, Some((1.0, 2.0))).contains("__nyx.hover(3, 1.0, 2.0)"));
    }

    #[test]
    fn a_click_is_told_by_its_button_and_its_keys() {
        let keys = |keys: &[Held]| How { keys: keys.to_vec(), ..How::default() }.with();
        assert_eq!(keys(&[]), "");
        assert_eq!(keys(&[Held::Shift]), " with shift");
        assert_eq!(keys(&[Held::Shift, Held::Command, Held::Option]), " with shift, command and option");
        assert_eq!(How { right: true, ..How::default() }.verb(), "right-click");
    }
}
