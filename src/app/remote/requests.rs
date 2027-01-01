//! What a phone asks for: a tab, and an answer for the program in a pane. The
//! answer is typed as a draft of Pilot is (see `app::pilot::delivery`), with a
//! Return after it once the agent has read it.

use super::pictures::ON_ITS_WAY;
use super::*;
use crate::app::pilot::delivery::deliver;
use crate::pilot::destination::{Agent, Held, Refused, recheck};
use crate::pilot::payload::Payload;
use crate::agents::commands::in_parts;
use crate::agents::of_kind;
use crate::pilot::Way;
use crate::remote::host::{Reply, TYPING, too_late};
use crate::remote::saying::clean;

/// How long after an agent read a text Return is pressed: one that comes with
/// the text may be taken for a part of it.
pub(super) const THEN: Duration = Duration::from_millis(150);

/// An answer on its way to an agent.
pub(super) struct Typing {
    to: Agent,
    way: Way,
    /// What goes after it, once that was read.
    rest: Option<Payload>,
    /// When Return is pressed, once the text was read.
    press: Option<Instant>,
    /// All of it, as it is typed.
    said: String,
    asked: Instant,
    reply: Reply,
}

const LATE: &str = "the answer is in the prompt of the agent, but was not sent: that took too long";
const ASKS: &str = "the agent asks something now: answer that first";
const ASKED: &str = "the text is in the prompt of the agent, but was not sent: the agent asks something now";

impl App {
    pub(super) fn tab_for_phone(&mut self, window: u64, asked: Instant) -> Result<(), String> {
        if too_late(asked, instance::ANSWER_WAIT, Instant::now()) {
            return Err(instance::BUSY.into());
        }
        let wid = self.window_numbered(window)?;
        let cwd = self.focused_pane(wid).and_then(|pane| self.pane_cwd(pane));
        self.add_tab(wid, cwd).map_err(|error| format!("no tab could be opened: {error}"))
    }

    /// Types `text` in pane `id` and presses Return. Whoever waits for `reply`
    /// hears when that is done, or why it is not.
    pub(super) fn type_for_phone(&mut self, id: u64, text: &str, asked: Instant, reply: Reply) {
        if too_late(asked, TYPING, Instant::now()) {
            let _ = reply.try_send(Err(instance::BUSY.into()));
            return;
        }
        // It would become a part of that.
        if self.is_on_its_way(id) {
            return drop(reply.try_send(Err(ON_ITS_WAY.into())));
        }
        // The Return would be the answer to what it asks.
        if let Err(why) = self.agents.takes(id).and_then(|ask| ask.map_or(Ok(()), |_| Err(ASKS))) {
            return drop(reply.try_send(Err(why.into())));
        }
        match self.agent_to_answer(id) {
            Ok(Some(to)) => self.type_for_agent(to, text, asked, reply),
            Ok(None) => {
                self.end_words_to(id);
                let _ = reply.try_send(self.type_line(id, &Payload::plain(text)));
            }
            Err(why) => drop(reply.try_send(Err(why))),
        }
    }

    /// The same for the agent `to` and nobody else, once it is seen that it can take it.
    pub(super) fn type_for_agent(&mut self, to: Agent, said: &str, asked: Instant, reply: Reply) {
        let (id, said) = (to.pane, clean(said));
        // What was said to it before does not go after this, or send it.
        self.end_words_to(id);
        if said.is_empty() {
            return drop(reply.try_send(self.press_return(to)));
        }
        let (first, rest) = in_parts(of_kind(to.job.kind), &said);
        match deliver(self.panes.get(&id), to, &Payload::plain(&first), self.went()) {
            Ok(way) => {
                let rest = rest.map(|rest| Payload::plain(&rest));
                self.remote.typing.push(Typing { to, way, rest, press: None, said, asked, reply });
                self.typed();
                if let Some(pane) = self.panes.get(&id) {
                    self.redraw(pane.window);
                }
            }
            Err(why) => drop(reply.try_send(Err(refused(to, why)))),
        }
    }

    /// What says that it is known what became of a text.
    pub(super) fn went(&self) -> impl FnOnce() + Send + 'static {
        let proxy = self.proxy.clone();
        move || drop(proxy.send_event(UserEvent::Remote(Event::Went)))
    }

    /// Whether a text, pictures or its command are on their way to the agent in pane `id`:
    /// what comes between would become a part of them, and be sent with them.
    pub(super) fn is_on_its_way(&self, id: u64) -> bool {
        self.remote.typing.iter().any(|typing| typing.to.pane == id) || self.is_handing(id) || self.is_starting(id)
    }

    /// Pane `id`, when a program there reads what is typed.
    pub(super) fn pane_that_reads(&self, id: u64) -> Result<&Pane, String> {
        let pane = self.panes.get(&id).ok_or("this pane is closed")?;
        let not = if pane.web.is_some() {
            "this pane shows a web page: nothing can be typed there"
        } else if pane.ended {
            "the program in this pane has ended"
        } else if pane.preview.is_some() {
            "this pane shows a preview: nothing can be typed there"
        } else {
            return Ok(pane);
        };
        Err(not.into())
    }

    /// The agent that has the terminal of pane `id`; `None` when that is a shell
    /// or another program, and an error when nothing is to be typed there.
    pub(super) fn agent_to_answer(&self, id: u64) -> Result<Option<Agent>, String> {
        let pane = self.pane_that_reads(id)?;
        if pane.editing || pane.editor.is_some() {
            return Err("this pane has an editor open, which takes no answer".into());
        }
        Ok(Held::of(&pane.pty).and_then(Held::job).map(|job| Agent { pane: id, job }))
    }

    /// Types `text` and Return for a shell, or for what it runs, in one piece.
    pub(super) fn type_line(&mut self, id: u64, text: &Payload) -> Result<(), String> {
        let pane = self.panes.get(&id).ok_or("this pane is closed")?;
        let mut bytes = Vec::new();
        if !text.is_empty() {
            bytes = input::paste(text.text(), pane.term.lock().term.mode());
        }
        bytes.push(b'\r');
        pane.pty.write(bytes).map_err(|_| "the program in this pane does not read what is typed")?;
        pane.term.lock().term.scroll_display(nyx_vt::Scroll::Bottom);
        self.redraw(pane.window);
        Ok(())
    }

    /// Presses Return for the agent `to`, if it is still the one that reads it.
    pub(super) fn press_return(&self, to: Agent) -> Result<(), String> {
        let pane = self.panes.get(&to.pane).filter(|pane| !pane.ended).ok_or_else(|| refused(to, Refused::Closed))?;
        recheck(&pane.pty, to.job).map_err(|why| refused(to, why))?;
        pane.pty.write(&b"\r"[..]).map_err(|_| refused(to, Refused::Busy))
    }

    /// It is known of an answer whether the agent read it.
    pub(super) fn typed(&mut self) {
        let now = Instant::now();
        for mut typing in std::mem::take(&mut self.remote.typing) {
            match self.types_on(&mut typing, now) {
                Ok(()) => self.remote.typing.push(typing),
                Err(why) => drop(typing.reply.try_send(Err(why))),
            }
        }
    }

    /// The next step of `typing`, or why there is none.
    fn types_on(&self, typing: &mut Typing, now: Instant) -> Result<(), String> {
        let to = typing.to;
        while typing.press.is_none() {
            match typing.way.came() {
                None => break,
                Some(Err(why)) => return Err(refused(to, why)),
                Some(Ok(())) => match typing.rest.take() {
                    None => typing.press = Some(now + THEN),
                    Some(_) if !matches!(self.agents.takes(to.pane), Ok(None)) => return Err(ASKED.into()),
                    Some(rest) => typing.way = deliver(self.panes.get(&to.pane), to, &rest, self.went()).map_err(|why| refused(to, why))?,
                },
            }
        }
        Ok(())
    }

    /// Presses Return where it is time to. When it is next.
    pub(super) fn typing_due(&mut self, now: Instant) -> Option<Instant> {
        let due = |typing: &mut Typing| typing.press.is_some_and(|at| at <= now);
        for typing in self.remote.typing.extract_if(.., due).collect::<Vec<_>>() {
            // The phone was told that it did not work, and may say it again.
            let late = too_late(typing.asked, TYPING, now);
            let asks = !matches!(self.agents.takes(typing.to.pane), Ok(None));
            let done = match (late, asks) {
                (true, _) => Err(LATE.into()),
                (_, true) => Err(ASKED.into()),
                _ => self.press_return(typing.to),
            };
            if done.is_ok() {
                self.agent_got(typing.to.pane, typing.said);
            }
            let _ = typing.reply.try_send(done);
        }
        self.remote.typing.iter().filter_map(|typing| typing.press).min()
    }
}

pub(super) fn refused(to: Agent, why: Refused) -> String {
    format!("{} {}", to.job.kind.name(), why.says())
}
