use super::*;

/// What a command that was only waiting is told.
const OVER: &str = "cancelled  the wait is over";

/// A step that was cut off before its agent heard what came of it, for who asks
/// later whether to do it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cut {
    /// `click e7 “Place order”`. What was to be typed is left out.
    pub command: String,
    pub sent: Sent,
    /// `e7 was already pressed`
    pub what: String,
}

/// Whether a step had reached the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    No,
    Yes,
    /// It was on its way: nobody can say.
    Unsure,
}

impl Page {
    /// The step that is cut off when the page is stopped now: `None` when there
    /// is none, or only the page is looked at.
    pub fn under_way(&self) -> Option<Cut> {
        let cut = |act: &Act, sent, what| act.acts().then(|| Cut { command: act.named(), sent, what });
        if let Some(job) = &self.job {
            if let Some(told) = &job.told {
                // It was done, and the page is read after it: who sent it knows
                // nothing of either yet.
                let done = told.lines().next().unwrap_or_default();
                return Some(Cut { command: done.trim_start_matches("ok").trim_start().into(), sent: Sent::Yes, what: "it was done".into() });
            }
            if matches!(job.stage, Stage::Press(_) | Stage::Fill(_)) {
                return cut(&job.act, Sent::Unsure, job.act.cut_short());
            }
            let sent = if job.begun() { Sent::Yes } else { Sent::No };
            return cut(&job.act, sent, job.act.cut(job.begun()));
        }
        let held = self.asked.iter().filter(|asked| !asked.unasked).map(|asked| &asked.held);
        let next = held.chain(self.queue.iter().map(|(_, _, act, ..)| act)).find(|act| act.acts())?;
        cut(next, Sent::No, next.cut(false))
    }

    /// What the agent's commands are at stops: each that waits is answered
    /// once, with whether it had reached the page. What the page was sent
    /// already is not taken back. The page stays whose it is, and takes the
    /// next command.
    pub fn cancel(&mut self, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        // What the person changed is still read as they hand the page back:
        // only nobody waits for it.
        let hands_back = self.job.as_ref().is_some_and(|job| matches!(job.act, Act::HandBack));
        if let Some(job) = &mut self.job
            && hands_back
        {
            reply(&mut out, &std::mem::take(&mut job.tickets), OVER);
        } else if let Some(job) = self.job.take() {
            let begun = job.begun();
            let halted = self.halt(&job, &mut out);
            let mut text = if halted { format!("cancelled  while it was sent to the page: {}", job.act.cut_short()) } else { stopped(&job.act, begun) };
            if let Some(gave) = &job.gave {
                text.push_str(&format!("\nnote  {gave}"));
            }
            if let Some(told) = &job.told {
                text.push_str(&format!("\nnote  the step before that was done: {}", told.lines().next().unwrap_or_default()));
            }
            self.tell_cut(&job, &mut text);
            if let Some(line) = job.line {
                let note = match begun {
                    _ if halted => UNSURE,
                    true => "cancelled",
                    false => job.act.cut_note(),
                };
                self.note(line, note);
            }
            if let Some(id) = job.prompt {
                self.outcome(id, &text);
            }
            reply(&mut out, &job.tickets, &text);
        }
        // What the page began by itself is still the person's to answer.
        if let Some(asked) = self.asked.take_if(|asked| !asked.unasked) {
            let text = stopped(&asked.held, false);
            self.note(asked.line, asked.held.cut_note());
            self.outcome(asked.prompt.id, &text);
            reply(&mut out, &asked.waiters, &text);
            out.extend(asked.held.no_download());
            self.eval(pagescript::unmark(), &mut out);
        }
        for (ticket, _, act, ..) in std::mem::take(&mut self.queue) {
            reply(&mut out, &[ticket], &stopped(&act, false));
        }
        self.result = None;
        // Those that wait for the person or for a file, which both go on.
        let mut waits: Vec<u64> = self.asked.iter_mut().flat_map(|a| std::mem::take(&mut a.waiters)).collect();
        waits.extend(self.pause.iter_mut().flat_map(|p| std::mem::take(&mut p.waiters)));
        waits.extend(self.wants.iter_mut().flat_map(|w| std::mem::take(&mut w.waiters)));
        reply(&mut out, &waits, OVER);
        let files: Vec<u64> = self.saving.iter_mut().flat_map(|s| std::mem::take(&mut s.waiters)).collect();
        reply(&mut out, &files, "cancelled  the wait is over, and the download goes on");
        if matches!(self.driver, Driver::Agent(_)) && !hands_back {
            self.last = "the agent cancelled it".into();
            self.now.clear();
        }
        out.push(Effect::Redraw);
        self.settle(out, now)
    }
}

/// What the command that does `act` is told, by whether it had `begun`.
fn stopped(act: &Act, begun: bool) -> String {
    let what = act.cut(begun);
    match (act.acts(), begun) {
        // It only looks at the page.
        (false, _) => format!("cancelled  {what}"),
        (true, false) => format!("cancelled  before it was sent to the page: {what}"),
        (true, true) => format!("cancelled  after it was sent to the page: {what}"),
    }
}

impl Act {
    /// The step by its name, without what it types.
    fn named(&self) -> String {
        match self {
            Act::Click { .. } => format!("click {}", self.subject()),
            Act::Open { url, .. } => format!("open {}", short(url)),
            _ => self.doing(),
        }
    }
}
