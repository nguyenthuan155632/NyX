//! What the mouse does beside a plain click: the words an agent has for it, and
//! those it is told of it.

use super::*;
use crate::pagescript::mouse::{self as script, Goal, Held, How, Spot};

const CLICK: &str = "click needs one reference, like e14, or --at with a point like 300,200";
const HOVER: &str = "hover needs one reference, like e14, or --at with a point like 300,200";
const DRAG: &str = "drag needs what it takes, a reference like e5 or --at X,Y, and then --to with a reference or a point, or --by with how far it goes, like 40,0";

/// `words` with each flag and what follows it in one: `--to=e9` for `--to e9`.
fn joined(words: &[String], flags: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match words.as_slice().first().filter(|_| flags.contains(&word.as_str())) {
            Some(value) => {
                all.push(format!("{word}={value}"));
                words.next();
            }
            None => all.push(word.clone()),
        }
    }
    all
}

/// Where the first of `words` says that the mouse goes, and the rest of them.
fn spot(words: &[String], usage: &str) -> Result<(Spot, Vec<String>), String> {
    let (at, rest): (Vec<&String>, Vec<&String>) = words.iter().partition(|w| w.starts_with("--at") || !w.starts_with("--"));
    let [word] = at[..] else { return Err(usage.into()) };
    let spot = match word.strip_prefix("--at") {
        Some(at) => at.strip_prefix('=').and_then(point).map(|(x, y)| Spot::At(x, y)).ok_or("--at takes a point like 300,200, and no reference goes with it")?,
        None => Spot::Ref(numbered(word, 'e').ok_or_else(|| format!("{word:?} is not a reference like e14"))?),
    };
    Ok((spot, rest.into_iter().cloned().collect()))
}

/// The words after `click`.
pub(super) fn click(rest: &[String]) -> Result<Command, String> {
    let (spot, flags) = spot(&joined(rest, &["--at", "--with"]), CLICK)?;
    let mut how = How::default();
    for flag in &flags {
        match flag.as_str() {
            "--double" if !how.double => how.double = true,
            "--right" if !how.right => how.right = true,
            flag if flag.starts_with("--with") && how.keys.is_empty() => {
                let names = || Held::ALL.map(Held::name).join(", ");
                for name in flag.strip_prefix("--with=").unwrap_or_default().split(',') {
                    let key = Held::named(name.trim()).ok_or_else(|| format!("--with takes one or several of {}, with commas between them", names()))?;
                    if !how.keys.contains(&key) {
                        how.keys.push(key);
                    }
                }
            }
            _ => return Err(CLICK.into()),
        }
    }
    if how.double && how.right {
        return Err("one of --double and --right goes with a click".into());
    }
    Ok(match spot {
        spot if !how.is_plain() => Command::ClickAs(spot, how),
        Spot::Ref(id) => Command::Click(id),
        Spot::At(x, y) => Command::ClickAt(x, y),
    })
}

/// The words after `hover`.
pub(super) fn hover(rest: &[String]) -> Result<Command, String> {
    match spot(&joined(rest, &["--at"]), HOVER)? {
        (spot, flags) if flags.is_empty() => Ok(Command::Hover(spot)),
        _ => Err(HOVER.into()),
    }
}

/// The words after `drag`.
pub(super) fn drag(rest: &[String]) -> Result<Command, String> {
    let (from, flags) = spot(&joined(rest, &["--at", "--to", "--by"]), DRAG)?;
    let [flag] = &flags[..] else { return Err(DRAG.into()) };
    let to = if let Some(to) = flag.strip_prefix("--to") {
        let to = to.strip_prefix('=').and_then(|to| numbered(to, 'e').map(Spot::Ref).or_else(|| point(to).map(|(x, y)| Spot::At(x, y))));
        Goal::To(to.ok_or("--to takes a reference like e9, or a point like 300,200")?)
    } else {
        let far = flag.strip_prefix("--by=").and_then(offset).filter(|far| *far != (0.0, 0.0));
        let (dx, dy) = far.ok_or("--by takes how far it goes to the right and down, like 40,0 or -40,0")?;
        Goal::By(dx, dy)
    };
    if to == Goal::To(from) {
        return Err("a drag goes to another place than the one it begins at".into());
    }
    Ok(Command::Drag(from, to))
}

/// `-40,0` as how far it goes.
fn offset(word: &str) -> Option<(f64, f64)> {
    let (dx, dy) = word.split_once(',')?;
    let one = |word: &str| {
        let plain = word.strip_prefix(['-', '+']).unwrap_or(word);
        let (far, _) = point(&format!("{plain},0"))?;
        Some(if word.starts_with('-') && far != 0.0 { -far } else { far })
    };
    Some((one(dx)?, one(dy)?))
}

/// What the mouse goes to, or one end of a drag. `id`: for a point only once
/// the page said what is there.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct End {
    pub(super) id: Option<u32>,
    pub(super) name: String,
    pub(super) at: Option<At>,
}

impl End {
    pub(super) fn of(spot: Spot) -> End {
        let (id, at) = match spot {
            Spot::Ref(id) => (Some(id), None),
            Spot::At(x, y) => (None, Some(At { x, y, what: None, size: None })),
        };
        End { id, name: String::new(), at }
    }

    pub(super) fn element(id: u32) -> End {
        End::of(Spot::Ref(id))
    }

    /// The page said what it is.
    pub(super) fn is(&mut self, target: &Target) {
        self.id = target.id.or(self.id);
        self.name = tidy(&target.name);
        if let Some(at) = &mut self.at {
            (at.what, at.size) = (target.what.clone(), target.size);
        }
    }

    /// Whether it is nothing with a reference, or not known yet.
    pub(super) fn bare(&self) -> bool {
        self.id.is_none() || self.at.as_ref().is_some_and(|at| at.what.is_some())
    }

    pub(super) fn point(&self) -> Option<(f64, f64)> {
        self.at.as_ref().map(|at| (at.x, at.y))
    }

    /// For the script.
    pub(super) fn told(&self) -> script::End {
        script::End { id: self.id, at: self.point() }
    }

    /// `e14`, or where it is for what has no reference.
    pub(super) fn short(&self) -> String {
        match (self.id, &self.at) {
            (Some(id), at) => clicks(id, at.as_ref()),
            (None, Some(At { x, y, .. })) => format!("{x},{y}"),
            (None, None) => String::new(),
        }
    }

    /// The same with its name.
    pub(super) fn words(&self) -> String {
        match (self.id, self.bare()) {
            (Some(id), false) => named(id, &self.name),
            _ => self.short(),
        }
    }
}

/// `to e9`, or `by 40,0`; `one` names an element.
pub(super) fn goes(to: &Goal<End>, one: impl Fn(&End) -> String) -> String {
    match to {
        Goal::To(end) => format!("to {}", one(end)),
        Goal::By(dx, dy) => format!("by {dx},{dy}"),
    }
}

/// `to` for the script.
pub(super) fn told(to: &Goal<End>) -> Goal<script::End> {
    match to {
        Goal::To(end) => Goal::To(end.told()),
        Goal::By(dx, dy) => Goal::By(*dx, *dy),
    }
}

/// What follows the name of what is clicked, in the log.
pub(super) fn how_so(how: &How) -> String {
    let button = match how {
        How { right: true, .. } => ", right button",
        How { double: true, .. } => ", twice",
        _ => "",
    };
    format!("{button}{}", how.with())
}

/// Why a click with keys is not done on `target`, if it is not: with one held a
/// browser opens a link or what a form leads to in a window of its own, or
/// saves it.
pub(super) fn no_keys(id: u32, target: &Target, how: &How) -> Option<String> {
    let what = match target {
        _ if how.keys.is_empty() || how.right => return None,
        Target { href: Some(_), .. } => "is a link",
        Target { submit: Some(_), .. } => "sends a form",
        _ => return None,
    };
    let name = tidy(&target.name);
    Some(format!("error  {} {what}, which a browser opens in another window or saves when a key is held, and there is only this page; click it without --with", named(id, &name)))
}
