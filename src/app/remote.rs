//! The phones that are paired with NyX: runs the server of `nyx_remote`, and
//! does here, on the thread of the windows, what it asks for (see
//! `crate::remote::host`). `snapshot` is what a phone is shown, `watch` finds
//! out what runs in the panes, `requests` does what a phone asks for and
//! `terminals` what it does in a terminal, `agents` what it does with an agent,
//! `like` starts another agent, `sessions` what a phone chose, `workspaces` what is kept for that, `tab_menu` is what can be done with a tab, `repos` what it does with the repositories and `findings` with the reviews,
//! `pictures` what it does with a picture that it sent, `look` what it looks at
//! and `notes` what an agent shows it, `shown` is the panel and `command` is `nyx remote`.

mod agents;
mod command;
mod findings;
#[cfg(test)]
mod inlaid_tests;
mod like;
pub(super) mod look;
mod notes;
mod pictures;
mod repos;
mod requests;
mod sessions;
mod shown;
mod snapshot;
mod tab_menu;
mod terminals;
mod watch;
mod workspaces;

use std::sync::Arc;

use nyx_remote::{Notice, Options, Server};

use super::*;
use crate::remote::panel::{Shown, Status};
use crate::remote::route::{Route, Way};
use crate::remote::{Event, Link};

/// What the app keeps of the phones.
#[derive(Default)]
pub(crate) struct Remote {
    running: Option<Running>,
    /// It is to be on and is not: why.
    failed: Option<String>,
    /// When it is tried again then.
    retry: Option<Instant>,
    watch: watch::Watch,
    /// Answers on their way to an agent.
    typing: Vec<requests::Typing>,
    /// Agents whose command is typed once the shell of their tab reads it.
    starting: Vec<like::Starting>,
    /// What those are told first, once they read it.
    first: Vec<sessions::Prompt>,
    /// How much of their limits the agents have used.
    pub(in crate::app) usage: Arc<crate::remote::usage::Usage>,
    /// What is kept for the next session that a phone begins.
    choices: crate::remote::choices::Choices,
    /// Pictures on their way to one.
    handing: Vec<pictures::Handing>,
    /// The last picture that came, as the panel says it, and when.
    news: Option<(String, Instant)>,
    /// What pages were asked for a phone.
    asks: look::Asks,
    /// Answers that are typed as keys, in a moment.
    keys: Vec<agents::Keys>,
    /// When something came into the reviews.
    times: crate::remote::reviews::times::Times,
    /// Since when the lines of the findings are to be looked for again.
    recheck: Option<Instant>,
    /// A pairing that `nyx remote pair` waits for.
    ticket: Option<command::Ticket>,
    tickets: u64,
    /// The last code that this printed. It is good for longer when the panel has it too.
    printed: Option<String>,
    /// What the panel shows, made anew when something of it changed.
    shown: Shown,
    said: Option<String>,
    qr: shown::Drawn,
    /// When the panel counts down next.
    tick: Option<Instant>,
    /// The way through Tailscale, from when it was needed first.
    route: Option<Route>,
    way: Way,
    /// When it is seen whether that is still there.
    again: Option<Instant>,
    /// The time by both clocks when this was looked at last: only one of them
    /// goes on while the Mac sleeps.
    awake: Option<(Instant, SystemTime)>,
}

/// How often it is seen whether the way through Tailscale is still there: while a phone
/// came by it, and while none is here, which may be because it is gone. How often while
/// it is not there, and how often while the panel says so.
const SEES: [Duration; 4] = [Duration::from_secs(300), Duration::from_secs(60), Duration::from_secs(30), Duration::from_secs(3)];
/// How soon after the last phone left it is.
const LEFT: Duration = Duration::from_secs(5);
/// How long after a start that failed the next one is: the port may be free by
/// then, or the file put right.
const RETRIES: Duration = Duration::from_secs(30);
/// The clocks are this much apart after a sleep that counts.
const SLEPT: Duration = Duration::from_secs(20);

struct Running {
    server: Arc<Server>,
    link: Arc<Link>,
    mac: String,
    /// Phones can pair now.
    pairing: bool,
}

impl Running {
    fn start(port: u16, usage: Arc<crate::remote::usage::Usage>, proxy: EventLoopProxy<UserEvent>) -> Result<Self, String> {
        let state = instance::state_dir().ok_or("this Mac has no folder for the state of NyX")?;
        let link = Arc::new(Link::new(move |event| proxy.send_event(UserEvent::Remote(event)).is_ok()).with_usage(usage));
        let mac = crate::remote::mac_name();
        let options = Options { port, store: state.join(crate::remote::STORE), mac_name: mac.clone(), nyx_version: env!("CARGO_PKG_VERSION").into() };
        // Tailscale brings the phones here: no network reaches the port.
        let server = Server::start_on_loopback(options, link.clone()).map_err(|error| why(port, &error))?;
        let server = Arc::new(server);
        agents::follow(&link, &server).map_err(|error| why(port, &error))?;
        Ok(Self { server, link, mac, pairing: false })
    }
}

/// Dropping the server waits for what it asks the app, which may be the thread
/// that drops it.
impl Drop for Running {
    fn drop(&mut self) {
        self.link.end();
        self.server.stop();
    }
}

fn route_note() -> Option<std::path::PathBuf> {
    Some(instance::state_dir()?.join(crate::remote::ROUTE))
}

fn why(port: u16, error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::AddrInUse => format!("Port {port} is in use by another program. Set another port under [remote] in the config file."),
        _ => format!("Phones cannot reach NyX: {error}"),
    }
}

impl App {
    /// The windows are there: from now on phones are let in, if they are to be.
    pub(in crate::app) fn remote_ready(&mut self) {
        if self.has_phones() {
            self.load_choices();
        }
        if self.config.remote.on() && self.remote.running.is_none() && self.remote.failed.is_none() {
            self.start_remote();
        }
        // Also where no phone comes any more.
        if self.has_phones() {
            crate::remote::uploads::clean();
            crate::discards::clean();
        }
        // The NyX before this one crashed, and phones are not to get here now.
        if self.remote.running.is_none() && self.has_phones() && route_note().is_some_and(|note| Route::is_left(&note)) {
            self.route().map(Route::close);
        }
    }

    /// Whether this NyX is the one that has the session, and so the phones. Two
    /// would write one list of them.
    fn has_phones(&self) -> bool {
        self._instance.is_some()
    }

    fn start_remote(&mut self) {
        if self.remote.running.is_some() || !self.has_phones() {
            return;
        }
        self.remote.usage.allow(self.config.remote.ask_usage);
        match Running::start(self.config.remote.port, self.remote.usage.clone(), self.proxy.clone()) {
            Ok(running) => {
                self.remote.running = Some(running);
                (self.remote.failed, self.remote.retry) = (None, None);
                self.keep_screens();
                self.post_agents();
                self.see_way();
            }
            Err(why) => {
                // Said once, however often it is tried.
                if self.remote.failed.as_ref() != Some(&why) {
                    eprintln!("nyx: {why}");
                }
                self.remote.failed = Some(why);
                self.remote.retry = Some(Instant::now() + RETRIES);
            }
        }
    }

    /// Starts what did not start before, when it is time to. When it is next.
    fn retry_due(&mut self, now: Instant) -> Option<Instant> {
        if self.remote.retry? <= now {
            self.remote.retry = None;
            self.start_remote();
            self.sync_pairing(now);
            self.show_phones();
        }
        self.remote.retry
    }

    /// Has the way through Tailscale made, or seen to be there. What comes of
    /// it is told with `Event::Way`.
    fn see_way(&mut self) {
        let Some(port) = self.remote.running.as_ref().map(|running| running.server.port()) else { return };
        if let Some(route) = self.route() {
            route.open(port);
        }
        self.remote.again = Some(Instant::now() + SEES[2]);
    }

    /// The thread that has the route, from the first time that it is needed.
    fn route(&mut self) -> Option<&Route> {
        if self.remote.route.is_none() {
            let (note, proxy) = (route_note()?, self.proxy.clone());
            self.remote.route = Some(Route::new(note, move |way| drop(proxy.send_event(UserEvent::Remote(Event::Way(way))))));
        }
        self.remote.route.as_ref()
    }

    fn way_seen(&mut self, way: Way) {
        // The remote was turned off since.
        if self.remote.running.is_none() {
            return;
        }
        let every = match way {
            Way::Open(_) if self.a_phone_is_here() => SEES[0],
            Way::Open(_) => SEES[1],
            _ if self.windows.values().any(|win| win.phone.open) => SEES[3],
            _ => SEES[2],
        };
        self.remote.again = Some(Instant::now() + every);
        self.remote.way = way;
        self.sync_pairing(Instant::now());
        self.show_phones();
    }

    fn a_phone_is_here(&self) -> bool {
        self.remote.running.as_ref().is_some_and(|running| running.server.devices().iter().any(|phone| phone.connected))
    }

    /// Sees after the way when it is time to, and after the Mac slept.
    fn way_due(&mut self, now: Instant) -> Option<Instant> {
        let clock = SystemTime::now();
        let slept = self.remote.awake.replace((now, clock)).is_some_and(|(then, by)| {
            clock.duration_since(by).unwrap_or_default() > now.saturating_duration_since(then) + SLEPT
        });
        if self.remote.again? <= now || slept {
            self.see_way();
        }
        self.remote.again
    }

    /// Lets phones reach NyX, now and after the next start.
    fn turn_remote_on(&mut self) -> Result<(), String> {
        if !self.has_phones() {
            return Err("another NyX runs, which has the phones".into());
        }
        if !self.config.remote.on() {
            self.config.remote.enabled = Some(true);
            self.save_remote(true);
        }
        self.start_remote();
        self.remote.failed.clone().map_or(Ok(()), Err)
    }

    fn turn_remote_off(&mut self) {
        self.config.remote.enabled = Some(false);
        self.save_remote(false);
        self.stop_remote();
        (self.remote.failed, self.remote.retry) = (None, None);
    }

    fn save_remote(&mut self, on: bool) {
        if let Err(why) = config::save_remote(on) {
            eprintln!("nyx: cannot save whether phones can reach NyX: {why}");
            self.say(format!("Phones can{} reach NyX until it quits: the config file was not changed", if on { "" } else { "not" }));
        }
    }

    fn stop_remote(&mut self) {
        // Those who wait for an answer hear that there is none.
        self.remote.typing.clear();
        self.remote.handing.clear();
        self.remote.keys.clear();
        self.forget_sessions();
        self.remote.recheck = None;
        self.remote.running = None;
        self.remote.ticket = None;
        self.remote.watch = Default::default();
        self.remote.way = Way::default();
        self.remote.again = None;
        if let Some(route) = &self.remote.route {
            route.close();
        }
    }

    /// NyX quits: no phone gets here any more. `leave_tailscale` waits for the
    /// rest.
    pub(in crate::app) fn end_remote(&mut self) {
        self.stop_remote();
    }

    pub(in crate::app) fn leave_tailscale(&mut self) {
        if let Some(route) = self.remote.route.take() {
            route.quit();
        }
    }

    fn remote_status(&self) -> Status {
        match (&self.remote.running, &self.remote.failed) {
            (Some(_), _) => match &self.remote.way {
                Way::Asking => Status::Asking,
                Way::Open(_) => Status::On,
                Way::Closed(why) => Status::Waiting(why.clone()),
            },
            _ if !self.has_phones() => Status::Elsewhere,
            (None, Some(why)) => Status::Failed(why.clone()),
            (None, None) => Status::Off,
        }
    }

    /// Something that a phone is shown may be different now. Costs next to
    /// nothing: the server asks for the rest, when a phone watches.
    pub(in crate::app) fn remote_changed(&self) {
        if let Some(running) = &self.remote.running {
            running.server.changed();
            self.keep_screens();
        }
    }

    /// The person went to pane `id`: how its last command ended is no news.
    pub(in crate::app) fn looked_at(&mut self, wid: WindowId, id: u64) {
        if self.windows.get(&wid).is_some_and(|win| win.focused)
            && let Some(pane) = self.panes.get_mut(&id)
            && !std::mem::replace(&mut pane.kept.looked, true)
        {
            self.remote_changed();
        }
    }

    pub(in crate::app) fn remote_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        match event {
            Event::Workspace(reply) => drop(reply.try_send(self.remote_workspace())),
            Event::NewTab { window, asked, reply } => {
                let _ = reply.try_send(self.tab_for_phone(window, asked));
            }
            Event::Open(reply) => drop(reply.try_send(self.open_for_sessions())),
            Event::Models(read) => self.models_read(read),
            Event::WorkspaceAdd { path, asked, reply } => drop(reply.try_send(self.add_workspace(path, asked))),
            Event::WorkspaceRemove { workspace, asked, reply } => drop(reply.try_send(self.remove_workspace(&workspace, asked))),
            Event::NewSession { window, session, asked, reply } => drop(reply.try_send(self.session_for_phone(window, session, asked))),
            Event::RenameTab { tab, name, asked, reply } => drop(reply.try_send(self.rename_for_phone(tab, &name, asked))),
            Event::CloseTab { tab, force, listed, asked, reply } => drop(reply.try_send(self.close_tab_for_phone(event_loop, tab, force, listed.as_deref(), asked))),
            Event::Answer { pane, text, asked, reply } => self.answer_from_phone(pane, &text, asked, reply),
            Event::AgentAnswer { pane, ask, answer, asked, reply } => self.agent_answer_from_phone(pane, ask, answer, asked, reply),
            Event::AgentAt { pane, reply } => drop(reply.try_send(self.agent_at(pane))),
            Event::AgentReply { pane, text, asked, reply } => self.agent_reply_from_phone(pane, &text, asked, reply),
            Event::AgentLike { pane, read, asked, reply } => drop(reply.try_send(self.agent_like(pane, read, asked))),
            Event::Pictures(reply) => drop(reply.try_send(self.config.remote.take_pictures)),
            Event::AgentPictures { pane, pictures, text, asked, reply } => self.pictures_from_phone(pane, pictures, &text, asked, reply),
            Event::PastePicture { pane, picture, asked, reply } => drop(reply.try_send(self.paste_picture(pane, &picture, asked))),
            Event::Input { pane, input, asked, reply } => drop(reply.try_send(self.input_from_phone(pane, input, asked))),
            Event::Split { pane, right, asked, reply } => drop(reply.try_send(self.split_for_phone(pane, right, asked))),
            Event::Close { pane, force, listed, asked, reply } => drop(reply.try_send(self.close_for_phone(event_loop, pane, force, listed.as_deref(), asked))),
            Event::Folders(reply) => drop(reply.try_send(self.open_folders())),
            Event::Repo(root) => self.repo_worked_on(&root),
            Event::Reviews(reply) => drop(reply.try_send(self.known_reviews())),
            Event::Mark { finding, mark, asked, reply } => drop(reply.try_send(self.mark_for_phone(&finding, mark, asked))),
            Event::Targets(reply) => drop(reply.try_send(self.agent_targets())),
            Event::Request { pane, text, rests, asked, reply } => self.request_from_phone(pane, &text, rests, asked, reply),
            Event::Takers(reply) => drop(reply.try_send(self.agent_takers())),
            Event::Offers(reply) => drop(reply.try_send(self.look_offers(event_loop))),
            Event::Look { target, asked, reply } => drop(reply.try_send(self.look_for_phone(event_loop, target, asked))),
            Event::Seen { target, reply } => drop(reply.try_send(self.still_seen(event_loop, target))),
            Event::Act { target, act, asked, reply } => self.act_for_phone(target, &act, asked, reply),
            Event::Notice(what) => self.remote_notice(what),
            Event::Looked(looks) => self.fronts_seen(looks),
            Event::Went => self.typed(),
            Event::Way(way) => self.way_seen(way),
            Event::Command(order, reply, asked) => {
                let late = instance::too_late(asked, Instant::now());
                let _ = reply.try_send(if late { Err(instance::BUSY.into()) } else { self.remote_command_asks(order) });
            }
        }
    }

    fn remote_notice(&mut self, what: Notice) {
        // From a server that was stopped since.
        if self.remote.running.is_none() {
            return;
        }
        match what {
            Notice::Paired { device } => {
                let said = format!("Paired with {}", device.name);
                if let Some(ticket) = &mut self.remote.ticket {
                    ticket.paired = Some(device.name);
                }
                self.say(said.clone());
                self.remote.said = Some(said);
            }
            Notice::PeersChanged => self.phones_came_or_went(),
            Notice::DevicesChanged | Notice::CodeChanged => {}
        }
        self.show_phones();
    }

    /// What of the remote is due: when to look again.
    pub(in crate::app) fn remote_due(&mut self, now: Instant) -> Option<Instant> {
        self.sync_pairing(now);
        let ticket = self.remote.ticket.as_ref().and_then(|ticket| ticket.ends(now));
        let retry = self.retry_due(now);
        let way = self.way_due(now);
        [ticket, retry, way, self.panel_due(now), self.watch_due(now), self.typing_due(now), self.starting_due(now), self.first_due(now), self.handing_due(now), self.keys_due(now), self.recheck_due(now)].into_iter().flatten().min()
    }

    /// Phones can pair exactly while a panel is open or `nyx remote pair` waits,
    /// and there is a way for them to come.
    fn sync_pairing(&mut self, now: Instant) {
        let open = self.windows.values().any(|win| win.phone.open) || self.remote.ticket.as_ref().is_some_and(|ticket| ticket.ends(now).is_some());
        let Some(running) = &self.remote.running else { return };
        let open = open && matches!(self.remote.way, Way::Open(_));
        match (open, running.pairing) {
            (true, false) => drop(running.server.open_pairing()),
            (false, true) => running.server.close_pairing(),
            _ => return,
        }
        if let Some(running) = &mut self.remote.running {
            running.pairing = open;
        }
    }
}
