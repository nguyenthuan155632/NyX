//! What a phone does with what it looks at, checked before the host is asked.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::connection::Visit;
use super::dispatch::Then;
use super::shared::Shared;
use super::terminal::{Outcome, value};
use crate::clip::{self, check};
use crate::id::DeviceId;
use crate::limits::{LOOK_EVERY, MAX_ACTS, MAX_CLICKS, MAX_DRAG, MAX_LOOK_EVERY, MAX_SCROLL, MAX_TYPED, MAX_WATCHED};
use crate::look::{LookAct, LookKind, LookTarget, Shot, tidy_offers};
use crate::outbox::Outbox;
use crate::picture;
use crate::sync::lock;
use crate::topic::Topic;
use crate::wire::feature;

pub(crate) const NO_LOOK: &str = "this NyX does not show pictures of the Mac";

/// For what the server does without asking the host.
pub(crate) fn supported(shared: &Shared) -> Result<(), String> {
    if shared.host.features().contains(&feature::LOOK) { Ok(()) } else { Err(NO_LOOK.into()) }
}

pub(crate) fn targets(shared: &Shared, device: DeviceId) -> Outcome {
    shared.host.look_targets_for(device).map(tidy_offers).and_then(value)
}

/// Ask the host once. What it says when it does not do it reaches the phone
/// as it is, but for its length.
pub(crate) fn take(shared: &Shared, target: LookTarget, max: u32) -> Result<Shot, String> {
    let shot = shared.host.look_shot(target, max).map_err(|mut why| {
        clip::text(&mut why, crate::limits::MAX_LINE);
        why
    })?;
    picture::fits(shot.data.len())?;
    Ok(shot)
}

pub(crate) fn shot(shared: &Shared, target: LookTarget, max: u32) -> Outcome {
    picture::side(max)?;
    value(take(shared, target, max)?)
}

/// The first shot follows the reply. The host is asked for it on the thread of
/// [`Gaze`](super::gaze::Gaze), so nothing else waits for that.
pub(crate) fn watch(visit: &Visit, outbox: &Arc<Outbox>, target: LookTarget, max: u32, every: Option<u32>) -> (Outcome, Then) {
    let shared = &visit.shared;
    let every = Duration::from_millis(every.unwrap_or(LOOK_EVERY).min(MAX_LOOK_EVERY).into()).max(shared.timing.look);
    let room = || if outbox.has_topic_room(&Topic::Look(target)) { Ok(()) } else { Err(format!("only {MAX_WATCHED} things can be watched at once")) };
    let kept = supported(shared).and_then(|()| picture::side(max)).and_then(|()| room()).and_then(|()| shared.gaze.keep(visit.id, outbox, target, max, every));
    match kept {
        Ok(()) => (Ok(Value::Null), Then::Look { target, revision: shared.gaze.revision() }),
        // Also when it was looked at: after an error it is not.
        Err(error) => {
            let _ = unwatch(visit, outbox, &target);
            (Err(error), Then::Nothing)
        }
    }
}

pub(crate) fn unwatch(visit: &Visit, outbox: &Outbox, target: &LookTarget) -> Outcome {
    visit.shared.gaze.end(visit.id, target);
    outbox.close_topic(&Topic::Look(*target));
    Ok(Value::Null)
}

/// What `device` does to `target`.
pub(crate) fn act(visit: &Visit, device: DeviceId, target: LookTarget, act: LookAct) -> Outcome {
    let place = |x: f64, y: f64| {
        let is = [x, y].iter().all(|part| (0.0..=1.0).contains(part));
        if is { Ok(()) } else { Err(format!("a place in a picture is from 0 to 1, not {x} and {y}")) }
    };
    match &act {
        LookAct::Tap { x, y, .. } | LookAct::Move { x, y } => place(*x, *y)?,
        LookAct::Press { x, y, count, .. } => {
            place(*x, *y)?;
            if !(1..=MAX_CLICKS).contains(count) {
                return Err(format!("a button is pressed from 1 to {MAX_CLICKS} times in a row, not {count}"));
            }
        }
        LookAct::Drag { from, to, ms } => {
            place(from.x, from.y)?;
            place(to.x, to.y)?;
            if *ms > MAX_DRAG {
                return Err(format!("something is dragged for {MAX_DRAG} milliseconds at most, not {ms}"));
            }
        }
        LookAct::Scroll { dx, dy } if ![dx, dy].iter().all(|part| part.abs() <= MAX_SCROLL) => {
            return Err(format!("{MAX_SCROLL} pictures can be scrolled by at once, not {dx} and {dy}"));
        }
        LookAct::Text(text) => check("text", text, MAX_TYPED)?,
        LookAct::Scroll { .. } | LookAct::Key(..) | LookAct::Nav(_) => {}
    }
    if target.kind != LookKind::Pane && !lock(&visit.pace).takes(Instant::now()) {
        return Err(format!("that is too much at once: {MAX_ACTS} things can be done in a second"));
    }
    visit.shared.host.look_act_by(device, target, act).map(Value::from)
}
