//! The runs and sessions of agents, and their pages: what `crate::swarm` keeps
//! only as names and numbers. A command that names a session is answered here
//! or not at all: it never goes to the page of its terminal.

use super::webevents::can_open;
use super::*;
use crate::swarm::{self, Able, Command, Look, Member, Order, Refused, Reply, RunId, SessionId, Setup, Storage};
use webpanes::Asker;

impl From<Refused> for String {
    fn from(why: Refused) -> String {
        why.to_string()
    }
}

/// The logins that sessions of a run share, when they ask for that, of each run
/// that is open. They are held here too, so that they outlive a session that
/// only signs in.
#[derive(Default)]
pub(crate) struct RunLogins(HashMap<RunId, webview::Apart>);

impl RunLogins {
    /// Where a page made now for a session of `run` keeps its cookies and
    /// logins: never where the person or another run does.
    pub(super) fn place(&mut self, run: RunId, storage: Storage) -> webview::Apart {
        match storage {
            Storage::Isolated => webview::Apart::default(),
            Storage::SharedAuth => self.0.entry(run).or_default().clone(),
        }
    }

    /// Lets those of closed runs go. To be called once their pages are gone.
    pub(super) fn forget_closed(&mut self, swarm: &swarm::Swarm) {
        self.0.retain(|&run, _| swarm.is_open(run));
    }
}

impl App {
    /// The answer to a request about runs and sessions, or for the page of one.
    /// `None` for any other, which is for the page of its terminal.
    pub(super) fn swarm_request(&mut self, web: &instance::Web, now: Instant) -> Option<String> {
        if let Some(order) = swarm::parse(&web.args) {
            let reply = order.and_then(|order| self.swarm_order(web.pane, order));
            return Some(reply.unwrap_or_else(Reply::error).print(swarm::wants_json(&web.args)));
        }
        let Some(handle) = &web.session else {
            let cancels = web.args.iter().map(String::as_str).eq(["cancel"]);
            return cancels.then(|| "error  cancel needs a session: nyx web --session HANDLE cancel".into());
        };
        let reply = self.swarm.session(handle, web.pane).map_err(String::from).and_then(|session| self.session_request(web, session, now));
        Some(reply.unwrap_or_else(|why| format!("error  {why}")))
    }

    /// The same for the page of `session`, whose handle was good.
    fn session_request(&mut self, web: &instance::Web, session: SessionId, now: Instant) -> Result<String, String> {
        let from = Asker { terminal: web.pane, session: Some(session) };
        if let [word, ticket] = &web.args[..]
            && word == "result"
        {
            // Also of one that is closed: that is how its command hears of it.
            return Ok(self.tickets.ask(ticket, from, now));
        }
        let member = self.swarm.live(session)?;
        if web.args.iter().map(String::as_str).eq(["cancel"]) {
            let waited = self.cancel_commands(&member);
            return Ok(Reply::cancelled(&member, waited).print(false));
        }
        let (command, more) = self.page_command(&web.args)?;
        // Several of them show side by side.
        let name = format!("{} · {}", self.agent_in(web.pane)?, member.task);
        let Setup { engine, storage } = self.swarm.setup(session).unwrap_or_default();
        if more.engine.is_some_and(|e| e != engine) {
            return Err(format!("{member} is in {}: make another session with --engine for the other", engine.name()));
        }
        let page = match self.swarm.page(session) {
            Some(page) => page,
            None => {
                let browsing::Command::Open(url) = &command else {
                    return Err("no page yet: run nyx web --session HANDLE open URL first".into());
                };
                can_open(url, engine).map_err(webview::chrome::without_elsewhere)?;
                self.open_session_page(&member, web.pane, &name, Setup { engine, storage }).ok_or("NyX could not open a web pane")?
            }
        };
        Ok(self.run_command(page, from, &name, command.and(more), web.timing.timeout))
    }

    /// Carries out `order` of the program in terminal pane `terminal`.
    fn swarm_order(&mut self, terminal: u64, order: Order) -> Result<Reply, String> {
        self.agent_in(terminal)?;
        match order.command {
            Command::Engines => Ok(Reply::engines(&[browsing::Engine::WebKit, browsing::Engine::Chrome].map(able), self.config.browser.agent_engine)),
            Command::Start { name, jobs } => {
                let (run, handle) = self.swarm.start(terminal, &name, jobs)?;
                Ok(Reply::started(run, &handle, &name, jobs))
            }
            Command::Create { run, name, engine, storage } => {
                let run = self.swarm.open_run(&run, terminal)?;
                let setup = Setup { engine: engine.unwrap_or(self.config.browser.agent_engine), storage };
                let can = able(setup.engine).can();
                let (member, handle) = self.swarm.create(run, &name, setup, can.clone())?;
                Ok(Reply::created(&member, &handle, setup, &can))
            }
            Command::CloseSession { session } => {
                let member = self.swarm.current(self.swarm.session(&session, terminal)?)?;
                Ok(self.close_session(&member))
            }
            Command::CancelTask { run, task } => {
                let member = self.swarm.task(self.swarm.open_run(&run, terminal)?, &task)?;
                Ok(self.close_session(&member))
            }
            Command::Status { run } => {
                let run = self.swarm.run(&run, terminal)?;
                Ok(self.swarm.status(run, |pane| self.look_of(pane)))
            }
            Command::CloseRun { run } => {
                let run = self.swarm.open_run(&run, terminal)?;
                let sessions = self.swarm.open_sessions(run);
                let pages = self.swarm.close_run(run);
                for &page in &pages {
                    self.on_page(page, browsing::Page::cancel);
                }
                self.close_pages(&pages);
                self.run_logins.forget_closed(&self.swarm);
                Ok(Reply::run_closed(run, sessions))
            }
        }
    }

    /// Stops what the page of `member` is at: how many commands that were.
    fn cancel_commands(&mut self, member: &Member) -> usize {
        let Some(page) = self.swarm.page(member.session) else {
            return 0;
        };
        let waited = self.tickets.waiting(page);
        self.on_page(page, browsing::Page::cancel);
        waited
    }

    fn close_session(&mut self, member: &Member) -> Reply {
        let waited = self.cancel_commands(member);
        let page = self.swarm.close_session(member.session);
        self.close_pages(page.as_slice());
        Reply::closed(member, waited)
    }

    fn look_of(&self, pane: u64) -> Option<Look> {
        let web = self.web(pane)?;
        let driver = if matches!(web.page.view().driver, browsing::Driver::Agent(_)) { "agent" } else { "person" };
        Some(Look { url: web.url().to_string(), driver, waiting: self.tickets.waiting(pane) })
    }

    // Pages

    /// The page of `member`, for the agent `name` in terminal pane `terminal`: in
    /// the tab of its run, which opens behind the one in front. What the person
    /// looks at and types into stays as it is.
    fn open_session_page(&mut self, member: &Member, terminal: u64, name: &str, setup: Setup) -> Option<u64> {
        let apart = self.run_logins.place(member.run, setup.storage);
        let web = Web::of_session(member.clone(), setup.engine, name.into(), apart, &self.browsing);
        let page = match self.place_in_run(member.run) {
            Some((beside, split)) => self.split_for(beside, split, web),
            None => {
                let title = format!("Swarm · {}", self.swarm.name(member.run).unwrap_or_default());
                self.add_tab_for(self.panes.get(&terminal)?.window, web, Some(title), false)
            }
        }?;
        self.swarm.page_opened(member.session, page);
        Some(page)
    }

    /// Beside which page of `run`, and on which side, its next one goes. `None`
    /// when it has none, and so no tab.
    fn place_in_run(&self, run: RunId) -> Option<(u64, Split)> {
        let of_run = |id: &u64| self.web(*id).and_then(|w| w.session.as_ref()).is_some_and(|s| s.run == run);
        let first = self.panes.keys().copied().find(of_run)?;
        let win = self.windows.get(&self.panes.get(&first)?.window)?;
        // Not beside what the person put there.
        let pages: Vec<(u64, Rect)> = self.tab_of(first)?.tree.layout(win.content(), PANE_GAP).into_iter().filter(|(id, _)| of_run(id)).collect();
        roomiest(&pages)
    }

    /// The page of a session is out of sight again, behind another tab: it gets
    /// the size it works in (see `web_bands_with`). For one that is still shown;
    /// it is hidden next.
    pub(super) fn back_to_work(&mut self, id: u64, content: &objc2::runtime::AnyObject) {
        let front = |win: &Win| win.tabs.get(win.active).is_some_and(|t| t.tree.contains(id));
        let shown = self.browsers.get(&id).is_some_and(webview::view::View::visible);
        if !shown || self.web(id).is_none_or(|w| w.session.is_none()) || self.panes.get(&id).and_then(|p| self.windows.get(&p.window)).is_none_or(front) {
            return;
        }
        if let Some(frame) = self.web_frame(id)
            && let Some(browser) = self.browsers.get(&id)
        {
            browser.place(content, Some(frame));
        }
    }

    // Closing

    /// The programs in the terminal panes `gone` end, and so do the runs they
    /// started. To be called while the tabs of those terminals are still there:
    /// then no window loses its last tab here.
    ///
    /// All pages of the runs close. One the person took over is to stay with
    /// them: it is to be left out here.
    pub(super) fn close_runs_of(&mut self, gone: &[u64]) {
        let pages = self.swarm.terminals_ended(gone);
        self.close_pages(&pages);
        self.run_logins.forget_closed(&self.swarm);
    }

    /// Closes the web panes `pages`, and the tab of a run with the last of them.
    /// The terminal that made the run is in the same window, so that stays.
    fn close_pages(&mut self, pages: &[u64]) {
        for &page in pages {
            let Some(wid) = self.panes.get(&page).map(|p| p.window) else {
                continue;
            };
            let before = self.focused_pane(wid);
            if self.remove_pane(page) == Some(false) {
                self.after_focus(wid, before);
            }
        }
    }
}

/// What `engine` can do for a session on this Mac now.
fn able(engine: browsing::Engine) -> Able {
    let (ready, apart) = match engine {
        browsing::Engine::WebKit => (webview::browser::ready(), webview::browser::can_be_apart()),
        browsing::Engine::Chrome => (webview::chrome::ready().map_err(webview::chrome::without_elsewhere), webview::chrome::can_be_apart()),
    };
    Able { engine, ready, apart }
}

/// Of the pages at these places, the one with the most room, and the side of it
/// where another one leaves both the most: so they tile the tab.
pub(super) fn roomiest(pages: &[(u64, Rect)]) -> Option<(u64, Split)> {
    // The first of those that are alike.
    let most = pages.iter().rev().max_by(|a, b| (a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h)))?;
    Some((most.0, if most.1.w >= most.1.h { Split::Right } else { Split::Down }))
}
