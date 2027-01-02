//! How much of the limits of their subscription the agents of the person have used. Numbers
//! only: nothing in it says whose the subscription is.

use serde::{Deserialize, Serialize};

use crate::clip;
use crate::limits::{MAX_LINE, MAX_USAGE_WINDOWS, MAX_USAGE_WORDS};

/// What the reply to `usage` has: every agent that there can be, also one that nothing is
/// known of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// What the clock of the Mac says as it answers, in seconds since 1970: that of the phone
    /// may be wrong, and all times here are by this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<u64>,
    pub programs: Vec<ProgramUsage>,
}

/// That of one agent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramUsage {
    /// `claude` or `codex`.
    pub program: String,
    /// Who said the newest of `windows`. None without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<UsageFrom>,
    /// When that was said, in seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_at: Option<u64>,
    /// What the vendor calls the subscription, such as `max`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<UsageWindow>,
    /// Why there is no window, or none that is newer, in words for the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsageFrom {
    /// The vendor was asked.
    Account,
    /// The status line of an agent that runs on the Mac.
    Status,
}

/// One limit: so much of it was used in a window of time, and it begins anew after that.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageWindow {
    /// How long the window is.
    pub minutes: u32,
    /// From 0 to 100.
    pub used_pct: u8,
    /// When it is over, in seconds since 1970. None when nobody said, as of one that
    /// has not begun.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
    /// The model that it is for, when it is not for all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// When this was said, where that is longer ago than `seen_at` of the program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_at: Option<u64>,
}

impl Usage {
    pub(crate) fn tidy(mut self) -> Self {
        for program in &mut self.programs {
            clip::maybe(&mut program.plan, MAX_USAGE_WORDS);
            clip::maybe(&mut program.error, MAX_LINE);
            program.windows.truncate(MAX_USAGE_WINDOWS);
            for window in &mut program.windows {
                window.used_pct = window.used_pct.min(100);
                clip::maybe(&mut window.label, MAX_USAGE_WORDS);
            }
        }
        self
    }
}
