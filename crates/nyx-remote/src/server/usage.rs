//! How much of their limits the agents have used.

use super::shared::Shared;
use super::terminal::{Outcome, value};

pub(crate) const NO_USAGE: &str = "this NyX does not know how much of their limits the agents have used";

pub(crate) fn told(shared: &Shared, fresh: bool, gone: &(dyn Fn() -> bool + Sync)) -> Outcome {
    value(shared.host.usage(fresh, gone)?.tidy())
}
