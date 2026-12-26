//! What is beside a page of WebKit's in `pilotshown::scenarios`: a real
//! terminal with the agent in it, and the socket that `nyx pilot` asks. The
//! app's own `Pane` is not in this program, so `next` and `answer` do here
//! what `next_in`, `deliver` and `answer_in` of `app::pilot` do, by the same
//! rules of `crate::pilot`; for a page of Chrome's it is those themselves.

use std::sync::Arc;
use std::time::{Duration, Instant};

use nyx_pty::{Command, Pty, TermLock, WindowSize};
use nyx_vt::TermMode;

use crate::instance::pilot::{Does, UNKNOWN};
use crate::pilot::destination::{is_in, is_over, job_in, recheck};
use crate::pilot::stand_in::{Nyx, PATIENCE, Seat};
use crate::pilot::{Agent, Dest, Look, Next, Refused, Slot};
use crate::terminal::{PaneTerm, SharedTerm};
use crate::ui::pilotbar::PilotView;
use crate::webview::pilotshown::{self, Desk};
use crate::webview::testsite::Folder;

/// The agent's pane.
const PANE: u64 = 3;

pub struct Beside {
    nyx: Nyx,
    term: Arc<SharedTerm>,
    pty: Pty,
    now: Instant,
    folder: Folder,
}

impl Beside {
    /// A shell, and in it the agent, which says what `says` has.
    pub fn new(name: &str, says: &[&str]) -> Self {
        let (nyx, folder) = (Nyx::new(name), Folder::new());
        let mut shell = Command::new("/bin/sh");
        shell.args(["-i"]).cwd(&folder.0).env("HOME", &folder.0).env("PS1", "$ ").env("HISTFILE", "/dev/null");
        for name in ["ENV", "NYX_PANE", "NYX_SOCKET"] {
            shell.env_remove(name);
        }
        let pty = Pty::spawn(&shell, WindowSize::new(80, 24), Default::default()).unwrap();
        let theme = crate::config::Config::default().colors.theme();
        let term = PaneTerm::new(80, 24, nyx_vt::Config::default(), &theme, 1 << 20, Arc::new(|| {}), pty.writer());
        let term = Arc::new(TermLock::new(term));
        pty.attach(term.clone(), |_| {}).unwrap();
        let beside = Self { nyx, term, pty, now: Instant::now(), folder };
        beside.wait(|| beside.term.lock().term.row(0).unwrap().cells()[0].ch == '$');
        // `main` knows from the environment what it is started as.
        let line = beside.nyx.starts(beside.seat(), "claude", ("", ""), says);
        beside.pty.write(format!("{line}\r").into_bytes()).unwrap();
        beside.wait(|| job_in(&beside.pty).is_some() && beside.term.lock().term.mode().contains(TermMode::BRACKETED_PASTE));
        beside
    }

    fn seat(&self) -> Seat<'_> {
        Seat { dir: &self.folder.0, n: 0, pane: PANE }
    }

    fn wait(&self, done: impl Fn() -> bool) {
        let by = Instant::now() + PATIENCE;
        while !done() {
            assert!(Instant::now() < by, "it took too long; the agent did {:?}", self.seat().did());
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl pilotshown::Beside for Beside {
    /// As `App::pilot_next`, `next_in` and `deliver`.
    fn next(&mut self, page: &mut Desk) -> Next {
        self.now += Duration::from_secs(2);
        let live = job_in(&self.pty).map(|job| Dest { agent: Agent { pane: PANE, job }, label: "Claude".into() });
        page.pilot.agents_are(live.into_iter().collect(), self.now);
        page.pilot.next(self.now, true, |to, text| {
            let guard = self.term.lock();
            recheck(&self.pty, to.agent.job)?;
            let marked = guard.term.mode().contains(TermMode::BRACKETED_PASTE);
            if !marked {
                return Err(Refused::Unmarked);
            }
            self.pty.write(crate::input::paste(text.text(), TermMode::BRACKETED_PASTE)).map_err(|_| Refused::Closed)
        })
    }

    /// As `App::pilot_request` and `answer_in`.
    fn answer(&mut self, page: &mut Desk) -> Result<(), &'static str> {
        let mut answer = |ask: &crate::instance::pilot::Ask| {
            let gone = Slot::ALL.map(|slot| page.pilot.target(slot).is_some() && page.look(slot) == Look::Gone);
            let owner = page.pilot.given().map(|to| to.agent);
            let slot = page.pilot.reply().and_then(|reply| reply.slot(&ask.order.reference, self.now)).ok_or(UNKNOWN)?;
            let from = ask.from.is_some_and(|pid| is_in(&self.pty, pid));
            let owner = owner.filter(|agent| agent.pane == ask.pane && from && !is_over(&self.pty, agent.job));
            if owner.is_none() || gone[slot.index()] {
                return Err(UNKNOWN);
            }
            let reply = page.pilot.reply_mut().ok_or(UNKNOWN)?;
            match &ask.order.does {
                Does::Point(words) => reply.point(slot, words.clone(), self.now, false).map(drop).map_err(|_| "too often"),
                Does::Clear => {
                    reply.clear(slot);
                    Ok(())
                }
            }
        };
        self.nyx.answers(self.seat(), move |ask| (answer(ask), ())).0
    }

    fn view(&mut self, page: &mut Desk) -> PilotView {
        page.view_at(self.now)
    }

    fn rest(&mut self, page: &mut Desk) -> usize {
        let (reply, mut frames) = (page.pilot.reply_mut().unwrap(), 0);
        while let (draw, Some(next)) = reply.due(self.now) {
            frames += usize::from(draw);
            self.now = next;
        }
        assert_eq!(reply.due(self.now + Duration::from_secs(3600)), (false, None), "nothing is due any more");
        frames
    }

    fn say(&mut self, words: &[&str]) {
        self.pty.write(Seat::says(words).into_bytes()).unwrap();
    }

    fn did(&mut self, count: usize) -> Vec<String> {
        self.wait(|| self.seat().did().len() >= count);
        self.seat().did()
    }

    fn got(&self) -> String {
        self.seat().got()
    }
}
