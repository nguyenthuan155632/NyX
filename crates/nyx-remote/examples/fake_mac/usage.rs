//! How much of their limits the two agents have used. Codex can be signed out, with the
//! command `usage`: then nothing is known of it but why.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use nyx_remote::{ProgramUsage, Usage, UsageFrom, UsageWindow};

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

#[derive(Default)]
pub struct Meter {
    signed_out: AtomicBool,
}

impl Meter {
    /// Signs Codex out, or in again. Whether it is out now.
    pub fn turn(&self) -> bool {
        !self.signed_out.fetch_xor(true, Ordering::Relaxed)
    }

    /// Claude Code was asked two minutes ago, or `fresh` just now.
    pub fn told(&self, fresh: bool) -> Usage {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
        let window = |minutes, used_pct, left| UsageWindow { minutes, used_pct, resets_at: Some(now + left), ..UsageWindow::default() };
        let opus = UsageWindow { label: Some("Opus".into()), ..window(10_080, 66, 4 * DAY) };
        let claude = ProgramUsage {
            program: "claude".into(),
            from: Some(UsageFrom::Account),
            seen_at: Some(if fresh { now } else { now - 120 }),
            plan: Some("max".into()),
            windows: vec![window(300, 12, 2 * HOUR), window(10_080, 41, 4 * DAY), opus],
            error: None,
        };
        let codex = ProgramUsage { program: "codex".into(), ..ProgramUsage::default() };
        let codex = if self.signed_out.load(Ordering::Relaxed) {
            ProgramUsage { error: Some("Codex is not signed in on the Mac with a ChatGPT account: run codex login there".into()), ..codex }
        } else {
            ProgramUsage { from: Some(UsageFrom::Status), seen_at: Some(now - 15 * 60), windows: vec![window(300, 91, HOUR), window(10_080, 0, 6 * DAY)], ..codex }
        };
        Usage { now: Some(now), programs: vec![claude, codex] }
    }
}
