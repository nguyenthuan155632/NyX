use super::*;

impl App {
    /// The answer to a `nyx web` command: its reply when there is one at
    /// once, else a ticket to ask about.
    pub(super) fn web_request(&mut self, web: &instance::Web) -> String {
        let now = Instant::now();
        // What names a session is answered there, and never comes back here,
        // whatever became of that.
        if let Some(reply) = self.swarm_request(web, now) {
            return reply;
        }
        let asker = webpanes::Asker { terminal: web.pane, session: None };
        if let [word, ticket] = &web.args[..]
            && word == "result"
        {
            return self.tickets.ask(ticket, asker, now);
        }
        let ((command, more), name) = match self.page_command(&web.args).and_then(|c| Ok((c, self.agent_in(web.pane)?))) {
            Ok(all) => all,
            Err(err) => return format!("error  {err}"),
        };
        let page = own_page(&self.panes, web.pane);
        // One of the other engine that was named is another page: the one
        // before stays, as the person's. Not while they have it: then the agent
        // is to wait, in whatever page.
        let other = |w: &Web| more.engine.is_some_and(|e| e != w.engine) && !matches!(w.page.view().driver, browsing::Driver::Paused(_));
        let left = page.filter(|&id| self.web(id).is_some_and(other));
        let page = page.filter(|_| left.is_none());
        let id = match page {
            Some(id) => id,
            None if let browsing::Command::Open(url) = &command => {
                let engine = more.engine.unwrap_or(self.config.browser.agent_engine);
                if let Err(why) = can_open(url, engine) {
                    return format!("error  {why}");
                }
                if let Some(left) = left {
                    if let Some(web) = self.web_mut(left) {
                        web.owner = None;
                    }
                    self.on_page(left, |page, now| page.leave("another page was opened", now));
                }
                match self.adopt_page(web.pane, engine).or_else(|| self.open_agent_page(web.pane, &name, engine)) {
                    Some(id) => id,
                    None => return "error  NyX could not open a web pane".into(),
                }
            }
            None => return "error  no page yet: run nyx web open URL first".into(),
        };
        if matches!(command, browsing::Command::Open(_)) {
            self.uncover_page(id);
        }
        self.run_command(id, asker, &name, command.and(more), web.timing.timeout)
    }

    /// The command for a page that `args` are, and what goes with it: an `open`
    /// is one also when more is to follow it.
    pub(super) fn page_command(&self, args: &[String]) -> Result<(browsing::Command, browsing::More), String> {
        let (command, more) = browsing::parse_command(args)?.first();
        let more = more.found()?;
        // The person is asked about the address as WebKit reads it.
        let command = match command {
            browsing::Command::Open(text) => {
                let url = webview::browser::plain_url(&browsing::address(&text, &self.browsing.search));
                browsing::Command::Open(url.ok_or("this is not an address NyX can open")?)
            }
            command => command,
        };
        Ok((command, more))
    }

    /// The agent in terminal pane `terminal`, by the name it goes by.
    pub(super) fn agent_in(&self, terminal: u64) -> Result<String, String> {
        let Some(pane) = self.panes.get(&terminal).filter(|p| !p.ended && p.web.is_none()) else {
            return Err("this terminal is not a pane of NyX any more".into());
        };
        // What the status bar shows can be from before the program started.
        let program = pane.git.process.clone().or_else(|| pane.pty.live_shell_pid().and_then(git::foreground_job));
        Ok(webpanes::agent_name(program.as_deref()))
    }

    /// Has the page of pane `id` carry out `command` of the agent `name`: its
    /// reply when there is one at once, else the ticket `from` can ask about.
    pub(super) fn run_command(&mut self, id: u64, from: webpanes::Asker, name: &str, command: browsing::Command, timeout: Option<Duration>) -> String {
        self.look_at_page(id);
        // What nobody took is not known to the agent.
        for ticket in self.tickets.unheard(id) {
            self.on_page(id, |page, _| page.unheard(ticket));
        }
        let ticket = self.tickets.open(id, from, Instant::now());
        self.carry_out(id, ticket, name, command, timeout);
        self.tickets.first(ticket)
    }

    /// The same for one that has its ticket.
    pub(super) fn carry_out(&mut self, id: u64, ticket: u64, name: &str, command: browsing::Command, timeout: Option<Duration>) {
        let seen = self.browsers.get(&id).is_some_and(|view| view.visible());
        self.on_page(id, |page, now| {
            page.in_view(seen);
            page.command(ticket, name, command, timeout, now)
        });
    }

    /// An agent opens an address in web pane `id`: another page that fills
    /// its tab goes back in its place, and hidden pages show again, or this
    /// one would open unseen.
    fn uncover_page(&mut self, id: u64) {
        if self.web(id).is_none_or(|w| matches!(w.page.view().driver, browsing::Driver::Paused(_))) {
            return;
        }
        self.show_page(id);
    }

    /// The tab of pane `id`.
    pub(super) fn tab_of(&self, id: u64) -> Option<&Tab> {
        self.windows.get(&self.panes.get(&id)?.window)?.tabs.iter().find(|t| t.tree.contains(id))
    }

    /// Web pane `id` shows in its tab: not hidden, nor behind another pane.
    pub(super) fn show_page(&mut self, id: u64) {
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.iter_mut().find(|t| t.tree.contains(id))) else {
            return;
        };
        if webpanes::covers(tab.filled(), id) || tab.hidden().contains(&id) {
            tab.bigger = None;
            tab.hidden.clear();
            self.relayout(wid);
            self.update_ime_area(wid);
            self.redraw(wid);
        }
    }

    /// Read what pane `id`'s page is at now from its view.
    pub(super) fn look_at_page(&mut self, id: u64) {
        let Some(mut state) = self.browsers.get(&id).map(webview::view::View::state) else {
            return;
        };
        state.progress = webpanes::step(state.progress);
        let Some(web) = self.web_mut(id) else {
            return;
        };
        web.looked = Instant::now();
        let before = web.url().to_string();
        self.on_page(id, |page, now| page.changed(state, now));
        self.page_looked_at(id);
        if self.web(id).is_some_and(|w| w.url() != before) {
            self.mark_session();
        }
    }

    /// Read what pane `id`'s page fetches now, which nothing tells of.
    fn look_at_loads(&mut self, id: u64) {
        let fetching = self.browsers.get(&id).map(webview::view::View::fetching);
        if let (Some(fetching), Some(web)) = (fetching, self.web_mut(id)) {
            web.page.fetches(fetching);
        }
    }

    /// What happened in the web panes' views. Events of a pane that is gone
    /// do nothing.
    pub(super) fn browser_events(&mut self) {
        use webview::browser::Event;
        for event in webview::browser::take_events() {
            match event {
                Event::Pressed(id) => {
                    if let Some(web) = self.web_mut(id) {
                        web.page.touched(Instant::now());
                    }
                }
                Event::Clicked(id) => {
                    if let Some(web) = self.web_mut(id) {
                        web.page.touched(Instant::now());
                    }
                    if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
                        self.leave_web_fields(id);
                        self.give_keys_to_pane(wid);
                        self.focus_pane(wid, id);
                        self.sync_ime(wid);
                        self.redraw(wid);
                    }
                }
                Event::Changed(id) => self.look_at_page(id),
                Event::Committed(id) => {
                    self.look_at_page(id);
                    self.may_ask_again(id);
                    self.on_page(id, browsing::Page::committed);
                    self.page_came(id);
                    self.page_looks_different(id);
                    // What Pilot pointed at in the one before is gone.
                    self.pilot_page(id);
                }
                Event::Refused { pane, url, why } => self.on_page(pane, |page, now| page.refused(&url, &why, now)),
                Event::Ready { pane, since } => {
                    self.look_at_page(pane);
                    self.on_page(pane, |page, now| page.ready(since, now));
                }
                Event::Finished(id) => {
                    self.look_at_page(id);
                    self.on_page(id, browsing::Page::finished);
                    self.page_looks_different(id);
                }
                Event::Kept { pane, why } => {
                    self.look_at_page(pane);
                    self.page_stays(pane);
                    self.on_page(pane, |page, now| page.kept(&why, now));
                }
                Event::Again { pane, url, ours } => {
                    if let Some(browser) = self.browsers.get(&pane) {
                        if ours { browser.load(&url) } else { browser.load_made(&url) }
                    }
                }
                Event::Unsent { pane, why } => self.on_page(pane, |page, now| page.kept(&why, now)),
                Event::Failed { pane, url, failure } => {
                    self.page_stays(pane);
                    let failure = match failure {
                        // A session stays in the engine it has.
                        webview::browser::Failure::Other(why) if self.web(pane).is_some_and(|w| w.of_run) => {
                            webview::browser::Failure::Other(webview::chrome::without_elsewhere(why))
                        }
                        failure => failure,
                    };
                    self.on_page(pane, |page, now| page.failed(url, failure, now));
                }
                Event::Blocked { pane, url } => self.on_page(pane, |page, now| page.blocked(url, now)),
                Event::Evaluated { pane, tag: SOURCE_TAG, result } => self.show_source(pane, result),
                Event::Evaluated { pane, tag, result } if tag >= pilot::pages::TAG => self.page_answers(pane, tag, result),
                Event::Evaluated { pane, tag, result } if remote::look::is_ours(tag) => self.page_did(pane, tag, result),
                Event::Shot { pane, tag, taken } if remote::look::is_ours(tag) => self.page_drawn(pane, tag, taken),
                Event::PilotMoved { pane, at } => self.pilot_moved(pane, at),
                Event::PilotPressed { pane, at } => self.pilot_pressed(pane, at),
                Event::PilotSees { pane, seen } => self.page_sees(pane, seen),
                Event::Evaluated { pane, tag, result } => {
                    self.look_at_loads(pane);
                    self.on_page(pane, |page, now| page.evaluated(tag, result, now));
                }
                Event::Holds { pane, tag, idle } => {
                    // What it still fetches is only known by looking.
                    self.look_at_page(pane);
                    self.on_page(pane, |page, now| page.holds(tag, idle, now));
                }
                Event::Points { pane, n, points } => self.on_page(pane, |page, now| page.points_now(n, points, now)),
                Event::Shot { pane, tag, taken } => self.on_page(pane, |page, now| page.shot(tag, taken, now)),
                Event::Made { pane, tag, made } => {
                    self.on_page(pane, |page, now| page.made(tag, made, |file, png| std::fs::write(file, png).is_ok(), now));
                }
                Event::Moved { pane, tag, moved } => self.on_page(pane, |page, now| page.moved(tag, moved, now)),
                Event::NewTab { pane, url, front, asked } => {
                    let Some(wid) = self.panes.get(&pane).map(|p| p.window) else {
                        continue;
                    };
                    let Some(web) = self.web_mut(pane) else {
                        continue;
                    };
                    let (kind, one) = ((web.profile, web.engine), web.of_run);
                    match web.page.new_window(&url, asked, Instant::now()) {
                        browsing::Window::Here(effects) => self.web_effects(pane, effects),
                        browsing::Window::Tab(opener) => {
                            // A session has one page: what the person opens in
                            // it comes in place of it. So it is once the page is
                            // theirs: another tab might not have its logins, and
                            // would be remembered.
                            let id = if one { Some(pane) } else { self.add_web_tab(wid, kind, front) };
                            if let Some(id) = id {
                                self.on_page(id, |page, _| page.go_from(&url, opener));
                            }
                        }
                    }
                }
                Event::Found { pane, text, matched, at, count } => {
                    if let Some(find) = self.web_mut(pane).and_then(|w| w.tools.find.as_mut()) {
                        find.found(&text, matched, at, count);
                        self.web_redraw(pane);
                    }
                }
                Event::Menu { pane, item, link } => self.page_menu(pane, item, link),
                Event::RulesReady { identifier, result } => match result {
                    Ok(()) => eprintln!("nyx: ad blocking is ready ({identifier})"),
                    Err(why) => eprintln!("nyx: ads are not blocked: {why}"),
                },
                Event::DownloadBegan { pane, id, began, chosen } => {
                    if let Some(web) = self.web_mut(pane) {
                        if chosen { web.page.chose(id) } else { web.page.began(id, began) }
                    }
                }
                Event::DownloadAsked { pane, id, host, name, foreign, began } => self.download_asked(pane, id, host, &name, (foreign, began)),
                Event::DownloadDone { pane, id, path } => self.download_over(pane, id, Ok(&path)),
                Event::DownloadFailed { pane, id, why } => self.download_over(pane, id, Err(&why)),
                Event::PermissionAsked { pane, id, host, kind } => self.permission_asked(pane, id, host, kind),
                Event::DialogAsked { pane, id, host, kind, message, default, ours } => {
                    self.look_at_page(pane);
                    let Some(web) = self.web_mut(pane) else {
                        continue;
                    };
                    if kind == webview::browser::Dialog::Leave && matches!(web.page.view().driver, browsing::Driver::Agent(_)) {
                        // What is there is the agent's, which goes on.
                        webview::browser::dialog_answer(id, webview::browser::Answer::Ok);
                        continue;
                    }
                    if let Some((answer, effects)) = web.page.answers(kind, &message, &default, Instant::now()) {
                        webview::browser::dialog_answer(id, answer);
                        self.web_effects(pane, effects);
                        continue;
                    }
                    if !web.page.view().loading {
                        web.dialogs.at_rest(Instant::now());
                    }
                    let told = web.dialogs.ask(id, host, kind, message, &default, ours);
                    let stays = kind == webview::browser::Dialog::Leave && told.as_ref().is_some_and(|t| t.1 == webview::browser::Answer::Cancel);
                    self.tell_dialogs(pane, told.into_iter().collect());
                    if stays && self.page_is_kept(pane) {
                        self.on_page(pane, browsing::Page::held);
                    }
                }
                Event::FilesAsked { pane, id, host, many, folders } => self.files_asked(pane, id, &host, many, folders),
                Event::PrintAsked { pane, id } => self.print_asked(pane, id),
                Event::Returned(id) => {
                    if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
                        self.page_returned(wid, id);
                    }
                }
                Event::Withdrawn { pane, id } => {
                    webview::filepanel::close(id);
                    self.on_page(pane, |page, _| page.withdrawn(id));
                    if self.web_mut(pane).is_some_and(|w| w.dialogs.withdrawn(id)) {
                        self.dialogs_changed(pane);
                    }
                }
            }
        }
    }

    /// Does what is due at `now` for the web panes: a page's own delays, a
    /// look at the views that need one, tickets that ran out. When the next
    /// is due; `None` when nothing is.
    pub(super) fn web_time(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut sooner = |at: Instant| next = Some(next.map_or(at, |n| n.min(at)));
        let ids: Vec<u64> = self.panes.iter().filter(|(_, p)| p.web.is_some()).map(|(&id, _)| id).collect();
        for id in ids {
            let wake = |app: &App| {
                let page = &app.web(id)?.page;
                let shown = app.browsers.get(&id).is_some_and(webview::view::View::visible);
                page.wake().filter(|_| webpanes::wakes(page.view().driver, shown))
            };
            if wake(self).is_some_and(|at| at <= now) {
                self.look_at_loads(id);
                self.on_page(id, |page, _| page.tick(now));
            }
            let search = |app: &App| app.web(id)?.tools.find.as_ref()?.due;
            if search(self).is_some_and(|at| at <= now) {
                self.search_page(id, true);
            }
            if let Some(at) = search(self) {
                sooner(at);
            }
            // A page visited meanwhile, or another day.
            if self.update_web_list(id) {
                self.web_redraw(id);
            }
            let every = |app: &App| {
                let web = app.web(id)?;
                let shown = app.browsers.get(&id)?.visible() || webpanes::phone_sees(web.phoned, now);
                Some(web.looked + webpanes::look_every(shown, web.page.view().loading)?)
            };
            if every(self).is_some_and(|at| at <= now) {
                self.look_at_page(id);
            }
            if let Some(at) = every(self) {
                sooner(at);
            }
            // Never at once: something always due would spin the loop.
            if let Some(at) = wake(self) {
                sooner(at.max(now + Duration::from_millis(10)));
            }
        }
        for (page, ticket) in self.tickets.sweep(now) {
            match page {
                Some(page) => self.on_page(page, |page, now| page.forget(ticket, now)),
                None => self.line.forget(ticket).into_iter().for_each(|session| self.swarm.gives_up(session)),
            }
        }
        if let Some(at) = self.swarm_time(now) {
            sooner(at);
        }
        if let Some(at) = self.tickets.due() {
            sooner(at);
        }
        if self.downloads.due().is_some_and(|at| at <= now) && self.downloads.look(now, webview::browser::download_progress) {
            self.redraw_webs();
        }
        if let Some(at) = self.downloads.due() {
            sooner(at);
        }
        if self.stores.due().is_some_and(|at| at <= now) {
            let rev = self.stores.rev();
            self.stores.save();
            if self.stores.rev() != rev {
                // Bookmarks came that could not be read before: their stars.
                self.redraw_webs();
            }
        }
        if let Some(at) = self.stores.due() {
            sooner(at);
        }
        if let Some(what) = self.stores.says() {
            self.say(what);
        }
        next
    }
}

/// Whether a page in `engine` can be made for `url`, or why not: no pane is made
/// for what will not open in it.
pub(super) fn can_open(url: &str, engine: browsing::Engine) -> Result<(), String> {
    if browsing::host(url).is_none() {
        return Err("only http and https addresses open here".into());
    }
    // Never in the other one instead: that has other logins, and other rules.
    if engine == browsing::Engine::Chrome { webview::chrome::ready() } else { Ok(()) }
}
