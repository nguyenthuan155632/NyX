//! What the sessions of one run have in common, and no others: the logins of
//! those that ask for that, and what the person always allows in one of them.

use super::*;
use crate::sitesettings::Kind;

/// By run, for those that are open. It is all in memory, and goes with the run.
#[derive(Default)]
pub(crate) struct RunShares(HashMap<RunId, Share>);

#[derive(Default)]
struct Share {
    /// Held here too, so that they outlive a session that only signs in.
    logins: Option<webview::Apart>,
    /// The sites an agent may go on to. From the first page of the run on, it is
    /// a set of its own.
    hosts: Option<browsing::Hosts>,
    /// What a site may use of this Mac.
    permits: Vec<(String, Kind)>,
}

impl RunShares {
    /// Where a page made now for a session of `run` keeps its cookies and
    /// logins: `None` for where any page of an agent does (see `Web::store`).
    /// What is apart is never that of the person or of another run.
    pub(in crate::app) fn place(&mut self, run: RunId, storage: Storage) -> Option<webview::Apart> {
        match storage {
            Storage::Profile => None,
            Storage::Isolated => Some(webview::Apart::default()),
            Storage::SharedAuth => Some(self.0.entry(run).or_default().logins.get_or_insert_default().clone()),
        }
    }

    /// What all pages are given, for one of `run`: a site that the person always
    /// allows in it is allowed in the others of the run, and nowhere else.
    pub(in crate::app) fn pages(&mut self, run: RunId, shared: &browsing::Shared) -> browsing::Shared {
        let hosts = self.0.entry(run).or_default().hosts.get_or_insert_with(|| shared.hosts.apart());
        browsing::Shared { hosts: hosts.clone(), ..shared.clone() }
    }

    /// The person always allows `host` these `kinds`, as far as `run` goes.
    pub(in crate::app) fn permit(&mut self, run: RunId, host: &str, kinds: &[Kind]) {
        if !self.permitted(run, host, kinds) {
            self.0.entry(run).or_default().permits.extend(kinds.iter().map(|&kind| (host.to_string(), kind)));
        }
    }

    pub(in crate::app) fn permitted(&self, run: RunId, host: &str, kinds: &[Kind]) -> bool {
        let permits = self.0.get(&run).map_or(&[][..], |share| &share.permits);
        !kinds.is_empty() && kinds.iter().all(|kind| permits.iter().any(|(h, k)| h == host && k == kind))
    }

    /// Whether there is a place for the logins that sessions of `run` share.
    pub(in crate::app) fn has_logins(&self, run: RunId) -> bool {
        self.0.get(&run).is_some_and(|share| share.logins.is_some())
    }

    /// Lets those of closed runs go. To be called once their pages are gone.
    pub(in crate::app) fn forget_closed(&mut self, swarm: &swarm::Swarm) {
        self.0.retain(|&run, _| swarm.is_open(run));
    }
}
