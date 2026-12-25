//! A drag with Chrome's mouse. It is the one thing where a button stays down
//! from one part of a step to the next, so what holds it is kept here: however
//! the step ends, the button is let go.
//!
//! A page may have the browser drag one of its elements (`draggable`). That
//! would be a drag of the system, with the person's own pointer, so Chrome is
//! told to hand it over before the button goes down (`Input.setInterceptDrags`)
//! and until it is up again: then it is only told to the page, with
//! `Input.dispatchDragEvent`.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Hand, Tab};

/// How long a drag may take. What the person does meanwhile waits for it.
const MOST: Duration = Duration::from_secs(8);
/// How long Chrome may take to say what it drags.
const LIFTS: Duration = Duration::from_secs(1);

/// The button that is down.
pub(super) struct Grab {
    /// The script it is for.
    pub(super) tag: u64,
    from: (f64, f64),
    since: Instant,
    /// It is down: Chrome was asked for its drags before.
    down: bool,
    /// What the browser itself drags, once it does, and whether the page was
    /// told where that is.
    data: Option<Value>,
    entered: bool,
    /// Since when that is waited for.
    waits: Option<Instant>,
}

/// How a drag of the browser's ends.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Last {
    Drop,
    Cancel,
}

/// A command for Chrome.
pub(super) type Order = (&'static str, Value);

fn mouse(kind: &str, x: f64, y: f64, down: u8) -> Order {
    ("Input.dispatchMouseEvent", json!({"type": kind, "x": x, "y": y, "button": "left", "buttons": down, "clickCount": u8::from(kind != "mouseMoved")}))
}

impl Tab {
    /// The button may go down for the script `tag`, as Chrome hands over what
    /// it would drag.
    pub(super) fn grabs(&mut self, tag: u64, from: (f64, f64)) {
        self.grab = Some(Grab { tag, from, since: Instant::now(), down: false, data: None, entered: false, waits: None });
    }

    pub(super) fn holds(&mut self, (x, y): (f64, f64)) -> Option<Order> {
        let grab = self.grab.as_mut()?;
        grab.down = true;
        Some(mouse("mousePressed", x, y, 1))
    }

    /// The mouse goes on with what it holds; nothing once that was called off.
    pub(super) fn drags(&mut self, (x, y): (f64, f64)) -> Option<Order> {
        let grab = self.grab.as_mut()?;
        let Some(data) = &grab.data else { return Some(mouse("mouseMoved", x, y, 1)) };
        let kind = if std::mem::replace(&mut grab.entered, true) { "dragOver" } else { "dragEnter" };
        Some(("Input.dispatchDragEvent", json!({"type": kind, "x": x, "y": y, "data": data})))
    }

    /// Whether Chrome said by now what it drags, or will not say it any more:
    /// then nothing is dragged.
    pub(super) fn lifted(&mut self) -> bool {
        let Some(grab) = &mut self.grab else { return true };
        grab.data.is_some() || grab.waits.get_or_insert_with(Instant::now).elapsed() > LIFTS
    }

    /// `Input.dragIntercepted`: the browser would drag this now.
    pub(super) fn intercepted(&mut self, data: &Value) {
        if let Some(grab) = &mut self.grab {
            grab.data = Some(without_files(data));
        }
    }

    /// Lets go of it at this place, as the person would.
    pub(super) fn drops(&mut self, (x, y): (f64, f64)) -> VecDeque<Hand> {
        let Some(grab) = self.grab.take() else { return VecDeque::new() };
        let ends = [Hand::Release(x, y, 0, 1), Hand::Loose];
        grab.data.map(|data| Hand::Tell(x, y, Last::Drop, data)).into_iter().chain(ends).collect()
    }

    /// Calls it off: what the browser drags is dropped nowhere, and anything
    /// else goes back to where it began before the button is let go.
    pub(super) fn off(&mut self) -> VecDeque<Hand> {
        let Some(grab) = self.grab.take() else { return VecDeque::new() };
        let (x, y) = grab.from;
        let mut ends = VecDeque::new();
        if grab.down {
            ends.push_back(match grab.data {
                Some(data) => Hand::Tell(x, y, Last::Cancel, data),
                None => Hand::Back(x, y),
            });
            ends.push_back(Hand::Release(x, y, 0, 1));
        }
        ends.push_back(Hand::Loose);
        ends
    }

    /// The same, and `then` goes on.
    pub(super) fn calls_off(&mut self, then: impl FnOnce(&mut Tab) + Send + 'static) {
        let ends = self.off();
        self.hand(ends, self.halts, then);
    }

    /// When it has to be over.
    pub(super) fn drag_ends(&self) -> Option<Instant> {
        self.grab.as_ref().map(|grab| grab.since + MOST)
    }
}

impl Hand {
    /// Whether it has to be done once the person took over as well.
    pub(super) fn ends(&self) -> bool {
        matches!(self, Hand::Release(..) | Hand::KeyUp(_) | Hand::Back(..) | Hand::Tell(..) | Hand::Loose)
    }
}

/// `data` as Chrome told it, without the files of this Mac it may name: what
/// comes with the drop may be read by the page.
fn without_files(data: &Value) -> Value {
    let mut data = data.clone();
    if let Some(all) = data.as_object_mut() {
        all.remove("files");
    }
    data
}

/// The mouse goes back to where it began, with the button still down.
pub(super) fn back(x: f64, y: f64) -> Order {
    mouse("mouseMoved", x, y, 1)
}

/// The page is told how it ended.
pub(super) fn tell(x: f64, y: f64, last: Last, data: &Value) -> Order {
    let kind = if last == Last::Drop { "drop" } else { "dragCancel" };
    ("Input.dispatchDragEvent", json!({"type": kind, "x": x, "y": y, "data": data}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_given_no_file_by_a_drag_of_its_own() {
        let data = json!({"items": [{"mimeType": "text/plain", "data": "7"}], "files": ["/Users/me/.ssh/id"], "dragOperationsMask": 1});
        assert_eq!(without_files(&data), json!({"items": [{"mimeType": "text/plain", "data": "7"}], "dragOperationsMask": 1}));
    }
}
