//! The runs and sessions of agents: what `crate::swarm` keeps only as names and
//! numbers. A command that names a session is answered here or not at all: it
//! never goes to the page of its terminal.
//!
//! `line` has the commands that wait for a slot, `turns` ends attempts and gives
//! slots away, `reports` takes what a helper says of its task, `pages` has the
//! pages, `shares` what those of one run have in common, `shown` is what the
//! person sees of it all, and `chosen` what they do with it.

mod chosen;
mod line;
mod pages;
#[cfg(debug_assertions)]
mod pressed;
mod reports;
mod shares;
mod shown;
mod turns;

use super::webevents::can_open;
use super::*;
use crate::swarm::{self, Able, Command, Drove, Gate, Look, Member, Order, Outcome, Pauser, Refused, Reply, Report, RunId, SessionId, Setup, Storage};
pub(crate) use line::{Line, Queued};
#[cfg(test)]
pub(super) use pages::roomiest;
pub(crate) use reports::Shots;
pub(crate) use shares::RunShares;
pub(crate) use shown::{Showing, SwarmKey};
use webpanes::Asker;

impl From<Refused> for String {
    fn from(why: Refused) -> String {
        why.to_string()
    }
}

impl App {
    /// The answer to a request about runs and sessions, or for the page of one.
    /// `None` for any other, which is for the page of its terminal.
    pub(super) fn swarm_request(&mut self, web: &instance::Web, now: Instant) -> Option<String> {
        #[cfg(debug_assertions)]
        if let Some(said) = self.swarm_pressed(web) {
            return Some(said);
        }
        if let Some(order) = swarm::parse(&web.args) {
            let reply = order.and_then(|order| self.swarm_order(web.pane, order, now));
            return Some(reply.unwrap_or_else(Reply::error).print(swarm::wants_json(&web.args)));
        }
        let report = swarm::report::parse(&web.args);
        let Some(handle) = &web.session else {
            let word = web.args.first().filter(|word| report.is_some() || web.args.len() == 1 && *word == "cancel")?;
            return Some(swarm::report::error(&web.args, format!("{word} needs a session: nyx web --session HANDLE {word}")));
        };
        let session = self.swarm.session(handle, web.pane).map_err(String::from);
        let reply = session.and_then(|session| match report {
            Some(report) => {
                let said = report.and_then(|(report, json)| {
                    self.agent_in(web.pane)?;
                    match report {
                        Report::Shot => self.report_shot(web, session, json),
                        report => Ok(self.report(session, &report, now).unwrap_or_else(Reply::error).print(json)),
                    }
                });
                said.inspect_err(|why| self.swarm.not_done(session, &web.args, why))
            }
            None => self.session_request(web, session, now),
        });
        Some(reply.unwrap_or_else(|why| swarm::report::error(&web.args, why)))
    }

    /// The same for the page of `session`, whose handle was good.
    fn session_request(&mut self, web: &instance::Web, session: SessionId, now: Instant) -> Result<String, String> {
        let from = Asker { terminal: web.pane, session: Some(session) };
        if let [word, ticket] = &web.args[..]
            && word == "result"
        {
            // Also of one that has ended: that is how its command hears of it.
            return Ok(self.tickets.ask(ticket, from, now));
        }
        let member = self.swarm.live(session)?;
        if web.args.iter().map(String::as_str).eq(["cancel"]) {
            let (waited, left) = self.teardown().cancel_commands(session, now);
            left.into_iter().for_each(|(page, effects)| self.web_effects(page, effects));
            return Ok(Reply::cancelled(&member, waited).print(false));
        }
        let (command, more) = self.page_command(&web.args)?;
        // Several of them show side by side.
        let name = format!("{} · {}", self.agent_in(web.pane)?, member.task);
        let engine = self.swarm.setup(session).unwrap_or_default().engine;
        if more.engine.is_some_and(|e| e != engine) {
            let other = if engine == browsing::Engine::WebKit { ". Chrome is only for a session that was made with --engine chrome, as the person asked for" } else { "" };
            return Err(format!("{member} is in {} and stays there{other}", engine.name()));
        }
        let timeout = web.timing.timeout;
        let page = match self.swarm.page(session) {
            Some(page) => page,
            None => {
                let browsing::Command::Open(url) = &command else {
                    return Err("no page yet: run nyx web --session HANDLE open URL first".into());
                };
                can_open(url, engine).map_err(webview::chrome::without_elsewhere)?;
                if self.teardown().asks(session, now) != Gate::Goes {
                    let ticket = self.tickets.hold(from, now);
                    let until = now + timeout.unwrap_or_else(|| self.swarm.time_of(session));
                    let queued = Queued { ticket, terminal: web.pane, name, command: command.and(more), timeout, until };
                    self.line.hold(session, queued);
                    return Ok(self.tickets.first(ticket));
                }
                self.open_session_page(&member, web.pane, &name).ok_or("NyX could not open a web pane")?
            }
        };
        let command = command.and(more);
        self.swarm.drove(session, drove(&command));
        Ok(self.run_command(page, from, &name, command, timeout))
    }

    /// `web` came too late to be carried out, and its sender was told so. A failure
    /// that it reports is not forgotten all the same.
    pub(super) fn swarm_too_late(&mut self, web: &instance::Web) {
        if let Some(session) = web.session.as_ref().and_then(|handle| self.swarm.session(handle, web.pane).ok()) {
            self.swarm.not_done(session, &web.args, instance::BUSY);
        }
    }

    /// The `open` that `queued` for `session` has its slot now.
    fn goes_on(&mut self, session: SessionId, queued: Queued, now: Instant) {
        let Queued { ticket, terminal, name, command, timeout, .. } = queued;
        let page = self.swarm.live(session).ok().and_then(|member| self.open_session_page(&member, terminal, &name));
        let Some(page) = page else {
            return self.tickets.reply(ticket, "error  NyX could not open a web pane".into(), now);
        };
        self.swarm.drove(session, drove(&command));
        self.tickets.goes_to(ticket, page);
        self.carry_out(page, ticket, &name, command, timeout);
    }

    /// Does what is due for the runs at `now` (see `Teardown::turn`). When there
    /// is something next.
    pub(super) fn swarm_time(&mut self, now: Instant) -> Option<Instant> {
        let turn = self.teardown().turn(now);
        self.sessions_left(turn.left);
        for (session, queued) in turn.go {
            self.goes_on(session, queued, now);
        }
        self.close_pages(&turn.close);
        self.forget_shots();
        let shown = self.show_swarm(now);
        [self.swarm.due(), self.line.due(), shown].into_iter().flatten().min()
    }

    /// The attempt of `session` ends as this: how many of its commands were
    /// answered with that. `None` when it had ended.
    fn ends(&mut self, session: SessionId, ended: (Outcome, Option<String>), now: Instant) -> Option<usize> {
        let (waited, left) = self.teardown().end_attempt(session, ended, now)?;
        self.sessions_left(left);
        Some(waited)
    }

    /// Carries out `order` of the program in terminal pane `terminal`.
    fn swarm_order(&mut self, terminal: u64, order: Order, now: Instant) -> Result<Reply, String> {
        self.agent_in(terminal)?;
        match order.command {
            Command::Engines => Ok(Reply::engines(&[browsing::Engine::WebKit, browsing::Engine::Chrome].map(able))),
            Command::Start { name, plan } => {
                let (run, handle) = self.swarm.start(terminal, &name, plan.clone(), now)?;
                Ok(Reply::started(run, &handle, &name, &plan))
            }
            Command::Create { run, name, engine, storage, viewport, scenario } => {
                let run = self.swarm.open_run(&run, terminal)?;
                let setup = Setup { engine, storage, viewport };
                let (member, handle) = self.swarm.create(run, &name, (setup, scenario), able(setup.engine).can(setup.storage), now)?;
                Ok(self.swarm.created(member.session, &handle))
            }
            Command::Retry { run, task, build } => {
                let run = self.swarm.open_run(&run, terminal)?;
                let (setup, mut scenario) = self.swarm.again(run, &task)?;
                scenario.build = build.or(scenario.build);
                let held_up = self.swarm.held_up_by(run, &task);
                let (member, handle) = self.swarm.create(run, &task, (setup, scenario), able(setup.engine).can(setup.storage), now)?;
                Ok(self.swarm.created(member.session, &handle).and_held_up(&held_up))
            }
            Command::CloseSession { session } => {
                let session = self.swarm.session(&session, terminal)?;
                let waited = self.ends(session, self.swarm.closed_early(session), now);
                // Also the page of one that failed: who closes it needs it no more.
                self.close_pages(self.swarm.page(session).as_slice());
                Ok(self.swarm.ended(session, waited.unwrap_or_default()))
            }
            Command::CancelTask { run, task } => {
                let member = self.swarm.task(self.swarm.open_run(&run, terminal)?, &task)?;
                let waited = self.ends(member.session, (Outcome::Cancelled, Some("who planned it cancelled it".into())), now);
                Ok(self.swarm.ended(member.session, waited.unwrap_or_default()))
            }
            Command::Status { run } => {
                let run = self.swarm.run(&run, terminal)?;
                Ok(self.swarm.status(run, |pane| self.look_of(pane), &self.holds(run, terminal, now), now))
            }
            Command::Results { run } => Ok(self.swarm.results(self.swarm.run(&run, terminal)?, now)),
            Command::Pause { run, pause } => {
                let run = self.swarm.open_run(&run, terminal)?;
                let anew = self.swarm.pause(run, Pauser::Planner, pause)?;
                Ok(Reply::paused(run, pause, anew))
            }
            Command::CloseRun { run } => {
                let run = self.swarm.open_run(&run, terminal)?;
                Ok(Reply::run_closed(run, self.close_runs(&[run], "its run was closed", now)))
            }
        }
    }

    /// Closes `runs`, for `why`, with all their pages but those that the person
    /// took over: how many tasks still went on.
    fn close_runs(&mut self, runs: &[RunId], why: &str, now: Instant) -> usize {
        let mut tasks = 0;
        for &run in runs {
            let (ended, left) = self.teardown().close_run(run, why, now);
            tasks += ended;
            self.sessions_left(left);
        }
        self.close_pages(&self.swarm.ended_pages().0);
        tasks
    }

    /// The programs in the terminal panes `gone` end, and so do the runs they
    /// started. To be called while the tabs of those terminals are still there:
    /// then no window loses its last tab here.
    pub(super) fn close_runs_of(&mut self, gone: &[u64]) {
        let runs = self.swarm.runs_of(gone);
        if !runs.is_empty() {
            self.close_runs(&runs, "the program that started its run ended", Instant::now());
        }
    }
}

/// What `command` does, for the result of the task.
pub(super) fn drove(command: &browsing::Command) -> Drove {
    match command.clone().first().0 {
        command if !command.acts() => Drove::Looks,
        browsing::Command::Flow(_) => Drove::Flow,
        _ => Drove::Acts,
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
