use super::*;

/// What a command that was only waiting is told.
const OVER: &str = "cancelled  the wait is over";

impl Page {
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
