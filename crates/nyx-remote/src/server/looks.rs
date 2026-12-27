//! What a phone sees of each topic, as the host says it is.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::Value;

use super::connection::Visit;
use super::dispatch::Then;
use super::shared::Shared;
use super::terminal::Outcome;
use super::watches::Watches;
use crate::findings::{tidy_reviews, tidy_targets};
use crate::git::tidy_repos;
use crate::limits::MAX_WATCHED;
use crate::loaded::Loaded;
use crate::outbox::Outbox;
use crate::topic::{Shot, Topic};
use crate::wire::FromMac;

impl Shared {
    /// Where those who watch `topic` are.
    pub(crate) fn watches(&self, topic: &Topic) -> &Watches {
        match topic {
            Topic::GitRepos | Topic::GitStatus(_) => &self.git,
            Topic::Findings => &self.findings,
        }
    }

    fn unix(&self) -> u64 {
        self.timing.clock.now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs()
    }
}

/// Ask the host once.
pub(crate) fn look(shared: &Shared, topic: &Topic) -> Result<FromMac, String> {
    let at = shared.unix();
    match topic {
        Topic::GitRepos => shared.host.git_repos().map(|repos| FromMac::GitRepos { repos: tidy_repos(repos) }),
        Topic::GitStatus(repo) => {
            let status = shared.host.git_status(repo)?.tidy();
            Ok(FromMac::GitStatus { repo: repo.clone(), status: Loaded::new(Ok(status), at) })
        }
        Topic::Findings => {
            let reviews = tidy_reviews(shared.host.findings_reviews()?);
            // Without anybody to ask, there still is something to read.
            let agents = shared.host.findings_agents().map(tidy_targets).unwrap_or_default();
            Ok(FromMac::Findings { reviews: Loaded::new(Ok(reviews), at), agents })
        }
    }
}

/// What tells a phone that `topic` could not be read. `None` when it has no
/// words for that.
pub(crate) fn failed(topic: &Topic, error: String) -> Option<FromMac> {
    match topic {
        Topic::GitRepos => None,
        Topic::GitStatus(repo) => Some(FromMac::GitStatus { repo: repo.clone(), status: Loaded::new(Err(error), 0) }),
        Topic::Findings => Some(FromMac::Findings { reviews: Loaded::new(Err(error), 0), agents: Vec::new() }),
    }
}

/// Look at `topic` for a phone. It is watched only once the reply is on its
/// way, and what was seen comes right after that.
pub(crate) fn watch(visit: &Visit, outbox: &Outbox, topic: Topic) -> (Outcome, Then) {
    if !outbox.has_topic_room(&topic) {
        return (Err(format!("only {MAX_WATCHED} things can be watched at once")), Then::Nothing);
    }
    let watches = visit.shared.watches(&topic);
    let (mark, revision) = (watches.mark(), watches.revision());
    match look(&visit.shared, &topic) {
        Ok(message) => (Ok(Value::Null), Then::Show { topic, shot: Arc::new(Shot { revision, message }), mark }),
        // Also when it was watched: after an error it is not.
        Err(error) => {
            let _ = unwatch(visit, outbox, &topic);
            (Err(error), Then::Nothing)
        }
    }
}

pub(crate) fn unwatch(visit: &Visit, outbox: &Outbox, topic: &Topic) -> Outcome {
    visit.shared.watches(topic).end(topic, visit.id);
    outbox.close_topic(topic);
    Ok(Value::Null)
}
