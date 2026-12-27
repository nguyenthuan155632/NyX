//! How panes go. A pane, a tab or a window that closes, the editors a quit
//! waited for, and a page the other engine shows instead: all end in
//! `Teardown::close`. A page that only loses the terminal that drove it stays
//! (`Teardown::terminals_ended`). What a window holds of its panes is let go in
//! `close`, not here.

use super::*;

/// What the app holds of its panes that goes with them. `V` is a preview's
/// view and `B` a page's: only when they go matters here, so that tests can
/// have something else in their place.
pub(super) struct Teardown<'a, V, B> {
    pub(super) panes: &'a mut HashMap<u64, Pane>,
    pub(super) views: &'a mut HashMap<u64, V>,
    pub(super) browsers: &'a mut HashMap<u64, B>,
    pub(super) tickets: &'a mut webpanes::Tickets,
    pub(super) swarm: &'a mut crate::swarm::Swarm,
    pub(super) line: &'a mut Line,
    pub(super) downloads: &'a mut webdownloads::Tray,
}

/// What `App` still has to do after a `close`.
#[must_use]
pub(super) struct Left {
    pub(super) pages: Vec<Stays>,
    /// The downloads that are shown are others now.
    pub(super) band: bool,
}

/// A page that stays, by its pane, and what it asks of its view (see
/// `App::web_effects`). Its commands are answered already.
pub(super) type Stays = (u64, Vec<browsing::Effect>);

impl<V, B> Teardown<'_, V, B> {
    /// The panes `ids` close. The commands their pages did not finish are
    /// answered while the pages are there; then goes what the pages asked, then
    /// the panes, each before its view, which holds a live page. A session ends
    /// with its page, whoever closed that.
    pub(super) fn close(&mut self, ids: &[u64], now: Instant) -> Left {
        let mut sessions = Vec::new();
        for &id in ids {
            // The rest is for its view. Letting that go stops the page, and
            // says no to all it waits for: a permission, a dialog, a download.
            let web = self.panes.get(&id).and_then(|p| p.web.as_ref());
            let why = web.and_then(|w| w.session.as_ref()).map_or("the page was closed".into(), crate::swarm::Swarm::page_gone);
            sessions.extend(web.filter(|w| w.session.is_some()).map(|w| (id, w.page.under_way())));
            let _ = self.leave(id, &why, now);
            webpanes::set_takes(id, webpanes::Takes::default());
        }
        self.swarm.pages_gone(sessions, now);
        let pages = self.terminals_ended(ids, now);
        for &id in ids {
            self.downloads.pane_gone(id);
            webview::filepanel::close_for(id);
        }
        for id in ids {
            self.panes.remove(id);
            self.views.remove(id);
            self.browsers.remove(id);
        }
        Left { pages, band: self.forget_private() }
    }

    /// The programs in the terminal panes `gone` ended: the pages they drove
    /// answer what is waited for, and are the person's from now on.
    #[must_use]
    pub(super) fn terminals_ended(&mut self, gone: &[u64], now: Instant) -> Vec<Stays> {
        let driven = |p: &Pane| p.web.as_ref().and_then(|w| w.owner).is_some_and(|owner| gone.contains(&owner));
        let pages: Vec<u64> = self.panes.iter().filter(|(_, p)| driven(p)).map(|(&id, _)| id).collect();
        pages.into_iter().map(|id| (id, self.leave(id, "the terminal of this page ended", now))).collect()
    }

    /// Nobody drives the page of pane `id` any more: answers each command that
    /// waits, and gives back what else is to be done.
    fn leave(&mut self, id: u64, why: &str, now: Instant) -> Vec<browsing::Effect> {
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return Vec::new();
        };
        web.owner = None;
        let mut rest = Vec::new();
        for effect in web.page.leave(why, now) {
            match effect {
                browsing::Effect::Reply { ticket, text } => self.tickets.reply(ticket, text, now),
                effect => rest.push(effect),
            }
        }
        rest
    }

    /// Once no private tab and no session is open, nothing says what they
    /// downloaded. Whether something did.
    pub(super) fn forget_private(&mut self) -> bool {
        let open = self.panes.values().any(|p| p.web.as_ref().is_some_and(|w| !w.kept()));
        !open && self.downloads.forget_private()
    }
}

impl App {
    pub(super) fn teardown(&mut self) -> Teardown<'_, View, webview::view::View> {
        Teardown {
            panes: &mut self.panes,
            views: &mut self.views,
            browsers: &mut self.browsers,
            tickets: &mut self.tickets,
            swarm: &mut self.swarm,
            line: &mut self.line,
            downloads: &mut self.downloads,
        }
    }

    /// The panes `ids` close: no other code takes a pane off.
    pub(super) fn let_go(&mut self, ids: &[u64]) {
        let left = self.teardown().close(ids, Instant::now());
        ids.iter().for_each(|id| self.agent_closed(*id));
        ids.iter().for_each(|id| self.page_closed(*id));
        self.editors_closed();
        self.see_owners(ids);
        self.pages_stay(left.pages);
        if left.band {
            self.redraw_webs();
        }
    }

    /// The program in terminal pane `id` ended, and the pane is still there.
    pub(super) fn terminal_ended(&mut self, id: u64) {
        self.close_runs_of(&[id]);
        let pages = self.teardown().terminals_ended(&[id], Instant::now());
        self.see_owners(&[id]);
        self.pages_stay(pages);
    }

    fn pages_stay(&mut self, pages: Vec<Stays>) {
        for (id, effects) in pages {
            self.web_effects(id, effects);
        }
    }
}
