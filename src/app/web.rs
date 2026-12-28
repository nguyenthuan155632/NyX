use super::*;

/// What a page the person opens is, unless they choose another kind.
pub(super) const PERSONS: (browsing::Profile, browsing::Engine) = (browsing::Profile::Person, browsing::Engine::WebKit);

impl Web {
    pub(crate) fn new((profile, engine): (browsing::Profile, browsing::Engine), agent: Option<(u64, String)>, shared: &browsing::Shared) -> Web {
        let (owner, name) = agent.unzip();
        Web {
            page: browsing::Page::new(profile, name, shared).on(engine),
            profile,
            engine,
            owner,
            session: None,
            of_run: false,
            apart: None,
            zoom: 1.0,
            asked: String::new(),
            waiting: Vec::new(),
            later: false,
            rev: 0,
            drawn: None,
            looked: Instant::now(),
            phoned: None,
            tools: Default::default(),
            dialogs: Default::default(),
            keeps: Keeps {
                state: if profile == browsing::Profile::Private { String::new() } else { webstores::new_key() },
                ..Keeps::default()
            },
            inspectable: false,
            sees: Default::default(),
            pilot_over: None,
        }
    }

    /// The page of the session `of`, for the agent `name`, with its cookies and
    /// logins in `apart`, or where any page of an agent has them, and what its run
    /// has in common in `shared`. No terminal is its owner: only the session leads
    /// to it.
    pub(crate) fn of_session(of: crate::swarm::Member, engine: browsing::Engine, name: String, apart: Option<webview::Apart>, shared: &browsing::Shared) -> Web {
        let mut web = Web::new((browsing::Profile::Agent, engine), Some((0, name)), shared);
        web.owner = None;
        (web.session, web.of_run, web.apart) = (Some(of), true, apart);
        web.keeps.state.clear();
        web
    }

    /// The terminal pane whose program drives the page, or does once the person
    /// hands it back: for a session that of its run. Only for saying whose page it
    /// is: where a command goes is up to `own_page` and to its session.
    pub(super) fn led_from(&self) -> Option<u64> {
        self.owner.or_else(|| self.session.as_ref().map(|of| of.parent))
    }

    /// The page, for Pilot, which is in pane `pane`. Of a session's page is shared
    /// what is of any other, as its agent reads all of it anyway and the person
    /// sees what goes. That nothing of it is `kept` holds here too: Pilot writes
    /// nothing down of any page.
    pub(super) fn for_pilot(&self, pane: u64) -> crate::pilot::web::Page<'_> {
        crate::pilot::web::Page { pane, document: self.page.document(), private: self.private(), driver: self.led_from(), sees: &self.sees }
    }

    /// The page's address, or the one it is to load.
    pub(super) fn url(&self) -> &str {
        let url = self.page.view().url;
        if url.is_empty() { &self.asked } else { url }
    }

    pub(super) fn title(&self) -> String {
        let view = self.page.view();
        webpanes::title(view.title, view.url, &self.asked)
    }

    pub(super) fn editing(&self) -> bool {
        self.page.view().editing.is_some()
    }

    pub(super) fn private(&self) -> bool {
        self.profile == browsing::Profile::Private
    }

    /// Where its cookies and logins are. `shared`: agents have the person's, and
    /// so do sessions that did not ask for a place apart.
    pub(crate) fn store(&self, shared: bool) -> webview::Store {
        match &self.apart {
            Some(apart) => webview::Store::Apart(apart.clone()),
            None => webview::Store::Of(webpanes::store_of(self.profile, shared)),
        }
    }

    /// Whether anything of the page is remembered beside it: the history, the
    /// saved session, what is set or always allowed for a site, the list of
    /// downloads. Not of a private page, nor of one that a session tests with, or
    /// did before the person took it over, whosever logins it has.
    pub(super) fn kept(&self) -> bool {
        !self.private() && !self.of_run
    }

    /// The person has the page of an agent that still waits for it.
    pub(super) fn taken_over(&self) -> bool {
        matches!(self.page.view().driver, browsing::Driver::Paused(_))
    }

    /// The page is no longer of its session, and is the person's: with the
    /// cookies and logins it has, which go with it when they are apart, and
    /// remembered by nothing.
    pub(super) fn leaves_run(&mut self) {
        self.session = None;
        self.rev += 1;
    }

    /// The page waits for an answer of the person's.
    pub(super) fn asks(&self) -> bool {
        let view = self.page.view();
        view.prompt.is_some() || view.dialog
    }

    /// The pane has the keys, and not its page: a field of it or a list.
    pub(super) fn has_keys(&self) -> bool {
        self.editing() || self.tools.has_keys() || self.dialog_keys()
    }

    /// The page's dialog has them: the pane's own fields go first, so one
    /// that comes up takes no letter from what is typed there.
    pub(super) fn dialog_keys(&self) -> bool {
        !self.editing() && !self.tools.has_keys() && !self.dialogs.is_empty()
    }

    /// Letters typed go to a field of the pane.
    pub(super) fn takes_text(&self) -> bool {
        self.editing() || self.tools.takes_text() || (self.dialog_keys() && self.dialogs.takes_text())
    }

    /// The field they go to.
    pub(super) fn field_mut(&mut self) -> Option<&mut tabs::Rename> {
        if self.editing() {
            self.page.edit_field()
        } else if self.dialog_keys() {
            self.dialogs.field_mut()
        } else {
            self.tools.field_mut()
        }
    }

    /// What is drawn says what the fields hold.
    pub(super) fn refresh(&mut self) {
        self.tools.refresh();
        self.dialogs.refresh();
    }

    /// Whether the ads of `host` are let through on this page. As with
    /// `zoom_of`, the page of a session does not go by what the person chose for
    /// the site.
    pub(crate) fn ads_off(&self, sites: &sitesettings::Sites, host: &str) -> bool {
        self.keeps.ads.get(host).copied().unwrap_or_else(|| !self.of_run && sites.ads_off(host))
    }

    /// How far the pages of `host` are zoomed here. What the person likes for
    /// it is not what a session is to test.
    pub(crate) fn zoom_of(&self, sites: &sitesettings::Sites, host: &str) -> f64 {
        let liked = || if self.of_run { 1.0 } else { sites.zoom(host) };
        self.keeps.zooms.get(host).copied().unwrap_or_else(liked)
    }

    /// What the chrome shows beside the page. `bigger`: whether the pane
    /// fills its tab, `None` when it is alone there; `downloads`: those shown
    /// here (see `downloads_band`).
    pub(super) fn extras<'a>(
        &'a self,
        stores: &webstores::WebStores,
        block_ads: bool,
        bigger: Option<bool>,
        downloads: Option<&'a ui::webextras::Downloads>,
    ) -> ui::webpane::Extras<'a> {
        let host = browsing::host(self.url());
        let suggestions = Some(&self.tools.suggest.shown).filter(|s| self.editing() && !s.rows.is_empty());
        ui::webpane::Extras {
            suggestions,
            find: self.tools.find.as_ref().map(|f| &f.shown),
            find_keys: self.tools.has_keys() && !self.editing(),
            dialog: self.dialogs.shown(),
            dialog_keys: self.dialog_keys(),
            downloads,
            list: self.tools.list.as_ref().map(|l| &l.shown),
            star: host.as_ref().map(|_| stores.bookmarks.has(self.url())),
            shield: host.filter(|_| block_ads).map(|host| !self.ads_off(&stores.sites, &host)),
            bigger,
        }
    }
}

/// The page that takes the commands of terminal pane `terminal` when they name
/// no session. Never one of a session, whichever terminal that is of.
pub(super) fn own_page(panes: &HashMap<u64, Pane>, terminal: u64) -> Option<u64> {
    panes.values().find(|p| p.web.as_ref().is_some_and(|w| w.owner == Some(terminal) && w.session.is_none())).map(|p| p.id)
}

/// Of the panes `ids`, the page in `engine` that a terminal with none takes on
/// (see `webpanes::adopted`). One of a session is left alone, also once the
/// person has it.
pub(super) fn page_to_adopt(panes: &HashMap<u64, Pane>, ids: &[u64], engine: browsing::Engine) -> Option<u64> {
    let free = |id: &u64| Some((*id, panes.get(id)?.web.as_ref().filter(|w| w.engine == engine && !w.of_run)?));
    webpanes::adopted(ids.iter().filter_map(free).map(|(id, w)| (id, w.profile, w.owner)))
}

/// The downloads, if web pane `id` is the one of its tab `tab` to show them:
/// the focused one, else the first. They are no pane's own.
pub(super) fn downloads_band<'a>(downloads: &'a webdownloads::Tray, panes: &HashMap<u64, Pane>, tab: &Tab, id: u64) -> Option<&'a ui::webextras::Downloads> {
    let ids = tab.showing();
    let web = |id: &u64| panes.get(id).is_some_and(|p| p.web.is_some());
    let shows = Some(tab.focus).filter(web).or_else(|| ids.into_iter().find(web));
    downloads.band().filter(|_| shows == Some(id))
}
