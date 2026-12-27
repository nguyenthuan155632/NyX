use super::*;

/// Saving the session and opening it again.
impl App {
    /// Something worth saving changed; save a little later, once.
    pub(super) fn mark_session(&mut self) {
        self.remote_changed();
        if self.config.restore_session && self.session_due.is_none() {
            self.session_due = Some(Instant::now() + SESSION_DELAY);
        }
    }

    /// The windows open now, the focused one last so it opens on top.
    pub(super) fn snapshot(&self) -> Session {
        let mut wins: Vec<&Win> = self.windows.values().collect();
        wins.sort_by_key(|w| w.recency());
        // Nothing is kept of a private page, nor of one of a session.
        let left_out = |id: u64| self.web(id).is_some_and(|w| !w.kept());
        let kept = |tab: &Tab| session::saved_panes(&tab.tree, tab.focus, left_out);
        let windows = wins
            .iter()
            .map(|win| WindowState {
                frame: win.saved_frame(),
                sidebar: Some(session::SidebarState { open: win.sidebar.open, width: win.sidebar.width }),
                git: {
                    let g = session::GitState { open: win.git.open, section: Some(win.git.section()).filter(|&s| s != gitpanel::Section::Overview).and_then(|s| s.key().chars().next()), expanded: win.git.expanded };
                    (g != session::GitState::default()).then_some(g)
                },
                active: session::saved_active(&win.tabs.iter().map(|t| kept(t).is_some()).collect::<Vec<_>>(), win.active),
                tabs: win
                    .tabs
                    .iter()
                    .filter_map(|tab| Some((kept(tab)?, tab)))
                    .map(|((tree, focus), tab)| {
                        TabState::capture(&tree, focus, tab.name.as_deref(), |id| {
                            match self.panes.get(&id).and_then(|p| p.web.as_ref()) {
                                Some(web) => {
                                    let agent = web.profile == browsing::Profile::Agent;
                                    session::Saved::Web(self.pane_cwd(id), session::WebPage { url: web.url().to_string(), agent, chrome: web.engine == browsing::Engine::Chrome, state: web.keeps.state.clone() })
                                }
                                None => (self.pane_cwd(id), self.pane_edit(id)).into(),
                            }
                        })
                        .keeping(&tree, |id| self.agents.is_kept(id))
                    })
                    .collect(),
            })
            .collect();
        Session::new(windows)
    }

    pub(super) fn save_session(&mut self) {
        self.session_due = None;
        // With no window left there is nothing to keep; closing the last one
        // has already cleared the file (unless a quit's editors closed it).
        if !self.config.restore_session || (self.windows.is_empty() && !self.quit_session.pending()) {
            return;
        }
        let session = self.quit_session.to_save(|| self.snapshot()).into_owned();
        let Some(text) = session.to_text() else {
            return;
        };
        let states: std::collections::HashSet<&str> = session.web_states().collect();
        self.keep_states(&states);
        if self.session_text.as_ref() == Some(&text) {
            return;
        }
        match store_session(self.config.restore_session, Some(&text), &states, &self.stores, session::store) {
            Ok(()) => self.session_text = Some(text),
            Err(err) => eprintln!("nyx: cannot save session: {err}"),
        }
    }

    /// Saves where the web panes named in `states` are, those that have a
    /// view: one not shown since the start is still where its file says.
    fn keep_states(&mut self, states: &std::collections::HashSet<&str>) {
        for (id, browser) in &self.browsers {
            let Some(web) = self.panes.get_mut(id).and_then(|p| p.web.as_mut()) else {
                continue;
            };
            if !web.kept() || !states.contains(web.keeps.state.as_str()) {
                continue;
            }
            self.stores.keep_state(&web.keeps.state, browser.state_bytes().as_deref(), browser.is_dead(), &mut web.keeps.disk);
        }
    }

    /// The file pane `id`'s editor (`nyx edit`) has open, and where, while
    /// it runs in a pane NyX opened on the file (`nyx edit` typed in a
    /// shell gives none: the shell comes back).
    fn pane_edit(&self, id: u64) -> Option<session::Edit> {
        let pane = self.panes.get(&id).filter(|p| !p.ended)?;
        if pane.editor == Some(startup::Editor::View) {
            return session::Edit::view(pane.path.as_deref()?);
        }
        let edit = session::Edit::of(pane.editing, pane.editor.is_some(), pane.edit_file.as_deref(), pane.edit_pos)?;
        Some(session::Edit { preview: pane.preview.is_some(), ..edit })
    }

    /// Every window was closed by hand: the next start opens a fresh window.
    pub(super) fn clear_session(&mut self) {
        self.session_due = None;
        self.session_text = None;
        if let Err(err) = store_session(self.config.restore_session, None, &Default::default(), &self.stores, session::store) {
            eprintln!("nyx: cannot clear session: {err}");
        }
    }

    /// Open the windows of a saved session. False if none could be opened.
    pub(super) fn restore_session(&mut self, event_loop: &ActiveEventLoop, saved: Session) -> bool {
        let screens: Vec<Frame> = event_loop
            .available_monitors()
            .map(|m| {
                let scale = m.scale_factor();
                let pos = m.position().to_logical::<f64>(scale);
                let size = m.size().to_logical::<f64>(scale);
                Frame {
                    x: pos.x,
                    y: pos.y,
                    width: size.width,
                    height: size.height,
                }
            })
            .collect();
        for state in saved.windows {
            let place = state.frame.map(|f| session::place(f, &screens));
            let wid = match self.create_window(event_loop, place) {
                Ok(Some(wid)) => wid,
                Ok(None) => break,
                Err(err) => {
                    eprintln!("nyx: cannot open window: {err}");
                    continue;
                }
            };
            if let (Some(saved), Some(win)) = (state.sidebar, self.windows.get_mut(&wid)) {
                win.sidebar.open = saved.open;
                win.sidebar.width = saved.width;
            }
            // Reopened, the panel shows; the keys stay with the panes,
            // unless it was expanded over them.
            if let (Some(saved), Some(win)) = (state.git, self.windows.get_mut(&wid)) {
                win.git.open = saved.open;
                win.git.expanded = saved.expanded;
                win.git.focused = saved.open && saved.expanded;
                if let Some(s) = saved.section.and_then(|c| gitpanel::Section::of_key(&c.to_string())) {
                    win.git.go(s);
                }
            }
            let mut active = 0;
            for (index, tab) in state.tabs.iter().enumerate() {
                if self.restore_tab(wid, tab) && index <= state.active {
                    active = self.windows.get(&wid).map_or(0, |w| w.tabs.len() - 1);
                }
            }
            let Some(win) = self.windows.get_mut(&wid) else {
                continue;
            };
            if win.tabs.is_empty() {
                self.windows.remove(&wid);
                continue;
            }
            win.active = active;
            // A session saved before the groups may mix them.
            self.regroup(wid);
            self.after_focus(wid, None);
            self.show_window(wid);
        }
        // Not used if the first window could not be restored.
        self.prespawned = None;
        !self.windows.is_empty()
    }

    /// Add a saved tab to window `wid`, starting a shell in each pane's
    /// directory. Panes that fail to start are left out. False if none
    /// started.
    fn restore_tab(&mut self, wid: WindowId, saved: &TabState) -> bool {
        let Some(win) = self.windows.get(&wid) else {
            return false;
        };
        let (content, pad, metrics) = (win.content(), self.config.padding * win.scale(), win.metrics);
        let early = self.prespawned.as_ref().map(|p| p.id);
        let Some((restored, mut numbers)) = numbered(saved, early, &mut self.pane_ids) else {
            return false;
        };
        let mut tree = restored.tree;
        // The early shell is only for the first tab's first shell
        // (`Session::first_cwd`).
        self.prespawned.take_if(|p| !tree.contains(p.id));
        let rects = tree.layout(content, PANE_GAP);
        let mut started = 0;
        let mut previews = Vec::new();
        for (at, &(id, ..)) in restored.panes.iter().enumerate() {
            self.agents.keep(id, saved.kept.contains(&at));
        }
        for (id, cwd, edit) in restored.panes {
            let (view, preview) = edit.as_ref().map_or((false, false), |e| (e.view, e.preview));
            let (cwd, edit) = session::plan(cwd, edit);
            let rect = rects
                .iter()
                .find(|(p, _)| *p == id)
                .map_or(Rect::default(), |(_, r)| r.inset(pad));
            let page = restored.pages.iter().find(|(p, _)| *p == id).map(|(_, page)| page);
            let pane = match (self.prespawned.take_if(|p| p.id == id), numbers.remove(&id)) {
                (Some(mut pane), _) => {
                    pane.window = wid;
                    pane.rect = rect;
                    pane.force_resize(grid_of(metrics, rect), metrics);
                    Ok(pane)
                }
                // Not so: `numbered` gives each pane one or the other.
                (None, None) => Err("it has no number".into()),
                (None, Some(fresh)) if let Some(page) = page => self.restore_web_pane(wid, fresh, metrics, rect, cwd, page),
                (None, Some(fresh)) => match &edit {
                    // Saved from NyX's own editor: back in it, whatever
                    // `[finder] editor` says now.
                    Some((file, _, _)) if view && preview::Kind::of(Path::new(file)) == Some(preview::Kind::Image) => {
                        self.spawn_pane_at(wid, fresh, metrics, rect, cwd, Some((file.as_str(), startup::Editor::View)), None)
                    }
                    Some((file, line, col)) => {
                        let edit = Some((file.as_str(), startup::Editor::Builtin));
                        self.spawn_pane_at(wid, fresh, metrics, rect, cwd, edit, Some((*line, Some(*col)).into()))
                    }
                    None => self.spawn_pane(wid, fresh, metrics, rect, cwd, None),
                },
            };
            match pane {
                Ok(pane) => {
                    self.panes.insert(id, pane);
                    started += 1;
                    if preview || view {
                        previews.push(id);
                    }
                }
                Err(err) => {
                    eprintln!("nyx: cannot open pane: {err}");
                    tree.remove(id);
                }
            }
        }
        if started == 0 {
            return false;
        }
        for id in previews {
            self.start_preview(id);
        }
        let ids = tree.ids();
        let focus = if ids.contains(&restored.focus) { restored.focus } else { ids[0] };
        if let Some(win) = self.windows.get_mut(&wid) {
            win.tabs.push(Tab {
                name: saved.name.as_deref().and_then(tabs::clean_name),
                ..Tab::new(tree, focus)
            });
        }
        true
    }
}

/// The panes of the saved tab with their numbers, and those of them that are
/// new, by number. The shell started early, pane `early`, becomes the first
/// that runs a shell. `None`, and no number is used, when they form no tab.
pub(super) fn numbered(saved: &TabState, mut early: Option<u64>, ids: &mut PaneIds) -> Option<(session::Restored, HashMap<u64, PaneId>)> {
    ids.if_made(|ids| {
        let mut fresh = HashMap::new();
        let restored = saved.build(|editor| {
            early.take_if(|_| !editor).unwrap_or_else(|| {
                let id = ids.fresh();
                let number = id.get();
                fresh.insert(number, id);
                number
            })
        })?;
        Some((restored, fresh))
    })
}

/// Has `store` put `text` in the place of the session file (`None`: there is
/// no session any more), when NyX keeps one (`restore`), and then removes where
/// web pages were, but for `states`, which `text` names. Not when the file of
/// before is still there: it names others, and is what opens next.
fn store_session(
    restore: bool,
    text: Option<&str>,
    states: &std::collections::HashSet<&str>,
    stores: &webstores::WebStores,
    store: impl FnOnce(Option<&str>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    if restore {
        store(text)?;
    }
    stores.sweep_states(states);
    Ok(())
}

/// Outer position and inner size of a window, in points.
pub(super) fn window_frame(window: &Window) -> Option<Frame> {
    let scale = window.scale_factor();
    let pos = window.outer_position().ok()?.to_logical::<f64>(scale);
    let size = window.inner_size().to_logical::<f64>(scale);
    Some(Frame {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
    })
}

/// The frame to save for a window whose frame is `current`: while it is
/// fullscreen, its last frame from before (a screen-sized frame would
/// reopen as an ordinary window filling the screen); `None` lets the
/// system place it when no such frame is known.
pub(crate) fn frame_to_save(current: Option<Frame>, fullscreen: bool, windowed: Option<Frame>) -> Option<Frame> {
    if fullscreen { windowed } else { current }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use webstores::{OnDisk, WebStores, new_key};

    /// An empty folder of the test's own.
    fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-saving-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A session with one web page, which was where the state `key` says.
    fn with_page(key: &str) -> Session {
        let page = session::WebPage { url: "https://a.test/".into(), agent: false, chrome: false, state: key.into() };
        let tab = TabState::capture(&Tree::new(1), 1, None, |_| session::Saved::Web(None, page.clone()));
        Session::new(vec![WindowState { frame: None, sidebar: None, git: None, active: 0, tabs: vec![tab] }])
    }

    /// Saves `session` as the file in `dir`.
    fn save(dir: &Path, stores: &WebStores, session: &Session) -> PathBuf {
        let file = dir.join("session.toml");
        let store = |text: Option<&str>| session::store_at(&file, text);
        store_session(true, session.to_text().as_deref(), &session.web_states().collect(), stores, store).unwrap();
        file
    }

    /// The same, after where its pages are.
    fn saved(dir: &Path, stores: &WebStores, session: &Session) -> PathBuf {
        for key in session.web_states() {
            stores.keep_state(key, Some(b"there"), false, &mut OnDisk::default());
        }
        save(dir, stores, session)
    }

    /// The session in `file` when each state it names is there.
    fn whole(file: &Path, stores: &WebStores) -> Option<Session> {
        let session = Session::parse(&std::fs::read_to_string(file).ok()?)?;
        let whole = session.web_states().all(|key| stores.state(key).is_some());
        whole.then_some(session)
    }

    fn refused(_: Option<&str>) -> std::io::Result<()> {
        Err(std::io::ErrorKind::PermissionDenied.into())
    }

    #[test]
    fn a_session_that_could_not_be_removed_keeps_the_states_of_its_pages() {
        let dir = folder("clear");
        let stores = WebStores::load(Some(dir.clone()), true);
        let (key, none) = (new_key(), HashSet::new());
        let session = with_page(&key);
        let file = saved(&dir, &stores, &session);
        assert!(store_session(true, None, &none, &stores, refused).is_err());
        assert_eq!(whole(&file, &stores), Some(session));
        // The next time it can be: both go.
        let clear = || store_session(true, None, &none, &stores, |text| session::store_at(&file, text));
        clear().unwrap();
        assert!(!file.exists() && stores.state(&key).is_none());
        // No file at all is as good as one removed.
        stores.keep_state(&key, Some(b"left over"), false, &mut OnDisk::default());
        clear().unwrap();
        assert_eq!(stores.state(&key), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_session_takes_the_states_of_the_old_one_with_it_only_once_it_is_there() {
        let dir = folder("replace");
        let stores = WebStores::load(Some(dir.clone()), true);
        let (old, new) = (new_key(), new_key());
        let before = with_page(&old);
        let file = saved(&dir, &stores, &before);
        let after = with_page(&new);
        let text = after.to_text();
        let states = HashSet::from([new.as_str()]);
        assert!(store_session(true, text.as_deref(), &states, &stores, refused).is_err());
        assert_eq!(whole(&file, &stores), Some(before));
        saved(&dir, &stores, &after);
        assert_eq!(whole(&file, &stores), Some(after));
        assert_eq!(stores.state(&old), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The editors of a quit close the last window with a session to keep:
    /// the one from before they closed.
    #[test]
    fn a_quit_keeps_the_session_and_its_pages_though_all_windows_are_closed() {
        let dir = folder("quit");
        let stores = WebStores::load(Some(dir.clone()), true);
        let session = with_page(&new_key());
        let file = saved(&dir, &stores, &session);
        let mut quit = closing::QuitSession::default();
        quit.begin(|| session.clone());
        // The pages went with their windows: nothing more is known of them.
        save(&dir, &stores, &quit.to_save(|| Session::new(Vec::new())));
        assert_eq!(whole(&file, &stores), Some(session));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_session_to_keep_only_the_owner_removes_the_states() {
        let dir = folder("off");
        let stores = WebStores::load(Some(dir.clone()), true);
        let (key, none) = (new_key(), HashSet::new());
        let file = saved(&dir, &stores, &with_page(&key));
        let untouched = |_: Option<&str>| panic!("the session is not kept");
        let guest = WebStores::load(Some(dir.clone()), false);
        store_session(false, None, &none, &guest, untouched).unwrap();
        assert!(whole(&file, &stores).is_some());
        // The session of before it was turned off stays as it is.
        store_session(false, None, &none, &stores, untouched).unwrap();
        assert!(file.exists() && stores.state(&key).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
