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
            zoom: 1.0,
            asked: String::new(),
            waiting: Vec::new(),
            later: false,
            rev: 0,
            drawn: None,
            looked: Instant::now(),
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

    /// The page, for Pilot, which is in pane `pane`.
    pub(super) fn for_pilot(&self, pane: u64) -> crate::pilot::web::Page<'_> {
        crate::pilot::web::Page { pane, document: self.page.document(), private: self.private(), driver: self.owner, sees: &self.sees }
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

    /// Whether the ads of `host` are let through on this page.
    pub(crate) fn ads_off(&self, sites: &sitesettings::Sites, host: &str) -> bool {
        self.keeps.ads.get(host).copied().unwrap_or_else(|| sites.ads_off(host))
    }

    /// How far the pages of `host` are zoomed here.
    pub(crate) fn zoom_of(&self, sites: &sitesettings::Sites, host: &str) -> f64 {
        self.keeps.zooms.get(host).copied().unwrap_or_else(|| sites.zoom(host))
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

/// The downloads, if web pane `id` is the one of its tab `tab` to show them:
/// the focused one, else the first. They are no pane's own.
pub(super) fn downloads_band<'a>(downloads: &'a webdownloads::Tray, panes: &HashMap<u64, Pane>, tab: &Tab, id: u64) -> Option<&'a ui::webextras::Downloads> {
    let ids = tab.showing();
    let web = |id: &u64| panes.get(id).is_some_and(|p| p.web.is_some());
    let shows = Some(tab.focus).filter(web).or_else(|| ids.into_iter().find(web));
    downloads.band().filter(|_| shows == Some(id))
}
