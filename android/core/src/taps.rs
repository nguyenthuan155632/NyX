//! What was done to a Council on this phone and has no answer yet. The app keeps
//! it as a string, and everything that happens to it happens in [`CouncilTaps`].

use nyx_remote::{CouncilStep, CouncilTaps};
use serde_json::json;

use crate::answer::{Failure, answer};

/// `kept` is what the call before gave as `taps`, or empty, and `step` is a
/// [`CouncilStep`]. What cannot be read is as good as none: of an act that nobody
/// knows any more nothing is sent.
///
/// `{"ok":true,"taps":{"taps":[…]}}`, with `"send":{…}` when there is a request to
/// send: that has to wait until `taps` is kept. With `"not":"lost"`, or another
/// state, what the person wants again is not to be sent. It fails with `refused`
/// when there are too many already.
pub(crate) fn council_taps(kept: &str, step: &str) -> String {
    answer(|| {
        let taps: CouncilTaps = serde_json::from_str(kept).unwrap_or_default();
        let step: CouncilStep = serde_json::from_str(step).map_err(|e| Failure::unreadable("the step", e))?;
        Ok(json!(taps.step(step).map_err(|why| Failure::new("refused", why))?))
    })
}
