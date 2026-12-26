//! `nyx review`: what an agent runs in its pane to publish what it found while
//! it reviews. It reads git itself, where the agent works, so that NyX only
//! gets findings that are tied to their lines already (`nyx_review::source`)
//! and its event loop never waits for git. The app's side is
//! `app::reviews`, and what is shown of it `gitpanel::findings`. What came of a
//! run of browser tests gets in the same way (`browser`).
//!
//! These reviews are of the person's own machine, also one of a pull request
//! (`--pr`): what it compares is all that GitHub is asked. A review that is
//! sent to GitHub is `gitpanel::review`; the two share nothing.

mod browser;
mod client;
mod help;
mod listed;
mod parse;
mod run;

pub use help::HELP;
pub use parse::{Command, parse};
pub use run::run;
