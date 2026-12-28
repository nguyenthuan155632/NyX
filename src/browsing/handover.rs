use super::*;

impl Page {
    /// The person takes the page from the agent that drives it.
    pub fn take_over(&mut self, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        let Driver::Agent(name) = &self.driver else { return out };
        let name = name.clone();
        let mut waiters = Vec::new();
        let mut wanted = None;
        if let Some(job) = self.job.take() {
            if matches!(job.act, Act::HandBack) {
                waiters = job.tickets;
                if let (Stage::Changes(tag), Some(pause)) = (job.stage, &mut self.pause) {
                    pause.asked.push(tag);
                }
            } else {
                let begun = job.begun();
                let halted = self.halt(&job, &mut out);
                let mut text = format!("paused  the person took over, {}", if halted { job.act.cut_short() } else { job.act.cut(begun) });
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
                        true => "you took over",
                        false => job.act.cut_note(),
                    };
                    self.note(line, note);
                }
                if let Act::Click { id, .. } | Act::Press { id: Some(id), .. } = job.act
                    && !begun
                {
                    wanted = Some((id, "press"));
                }
                if let Some(id) = job.prompt {
                    self.outcome(id, &text);
                }
                reply(&mut out, &job.tickets, &text);
            }
        }
        if let Some(asked) = self.asked.take() {
            let text = format!("paused  the person took over, {}", asked.held.cut(false));
            self.note(asked.line, asked.held.cut_note());
            self.outcome(asked.prompt.id, &text);
            reply(&mut out, &asked.waiters, &text);
            out.extend(asked.held.no_download());
            wanted = match asked.prompt.ask {
                Ask::Submit { id, .. } | Ask::Files { id, at: None, .. } | Ask::Site { link: Some((id, _)), .. } => Some((id, "press")),
                Ask::Password { id, key: Some(_), .. } => Some((id, "press a key in")),
                Ask::Password { id, .. } => Some((id, "type into")),
                Ask::Site { link: None, .. } | Ask::Files { .. } | Ask::Download { .. } | Ask::Permission { .. } => None,
            };
        }
        if let Some((id, ..)) = self.offered.take() {
            out.push(Effect::Download { id, go: false });
        }
        for (ticket, _, act, ..) in std::mem::take(&mut self.queue) {
            reply(&mut out, &[ticket], &format!("paused  the person took over, {}", act.cut(false)));
        }
        self.eval(pagescript::unmark(), &mut out);
        if let Some((id, verb)) = wanted {
            self.eval(pagescript::mark(&[id], &format!("{name} wanted to {verb} e{id}"), 0), &mut out);
        }
        self.eval(pagescript::watch(), &mut out);
        self.write(Verb::You, "took over".into(), "");
        self.handled = true;
        // Taken again before the hand back ended: what was edited stays known.
        let pause = self.pause.get_or_insert_with(|| Pause {
            url: self.state.url.clone(),
            edits: Vec::new(),
            look: now,
            asked: Vec::new(),
            waiters: Vec::new(),
        });
        pause.look = now + LOOK;
        pause.waiters.append(&mut waiters);
        self.driver = Driver::Paused(name);
        self.taken(now);
        self.coming = None;
        self.resumed = None;
        self.wanted = None;
        self.late = None;
        self.last = "you took over".into();
        self.tell_edits();
        out.push(Effect::Redraw);
        self.settle(out, now)
    }

    /// The person gives the page back to the agent they took it from.
    pub fn hand_back(&mut self, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        let Driver::Paused(name) = &self.driver else { return out };
        self.driver = Driver::Agent(name.clone());
        // Given on purpose, whatever page it is.
        self.theirs = false;
        self.floor = None;
        self.driven = Some(now);
        self.eval(pagescript::unmark(), &mut out);
        let tag = self.changes(&mut out);
        let mut tickets = Vec::new();
        if let Some(pause) = &mut self.pause {
            tickets = std::mem::take(&mut pause.waiters);
        }
        self.now = Act::HandBack.doing();
        let mut job = Job::new(Act::HandBack, tickets, now, PATIENCE, now);
        job.stage = Stage::Changes(tag);
        job.until = now + HAND_BACK;
        self.job = Some(job);
        out.push(Effect::Redraw);
        self.settle(out, now)
    }

    /// Nobody asks for this ticket any more (its command line gave up):
    /// what waits for the person no longer answers it, and a command still
    /// in line is not carried out. A step under way goes on, unless it only
    /// waits for the page.
    pub fn forget(&mut self, ticket: u64, now: Instant) -> Vec<Effect> {
        self.queue.retain(|(t, ..)| *t != ticket);
        let lists = [
            self.asked.as_mut().map(|a| &mut a.waiters),
            self.pause.as_mut().map(|p| &mut p.waiters),
            self.job.as_mut().map(|j| &mut j.tickets),
        ];
        let saving = self.saving.iter_mut().map(|s| &mut s.waiters);
        for list in lists.into_iter().flatten().chain(saving).chain(self.wants.iter_mut().map(|w| &mut w.waiters)) {
            list.retain(|&t| t != ticket);
        }
        if !self.waits() || self.job.as_ref().is_some_and(|job| !job.tickets.is_empty()) {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.finish("stopped".into(), &mut out);
        self.settle(out, now)
    }

    /// Nothing more is done of `job`: whether a click, a key or typing was
    /// under way.
    pub(super) fn halt(&mut self, job: &Job, out: &mut Vec<Effect>) -> bool {
        let under_way = matches!(job.stage, Stage::Press(_) | Stage::Fill(_));
        if under_way {
            self.stops(out);
        }
        if matches!(job.act, Act::Scroll { .. }) {
            self.eval(pagescript::stay(), out);
        }
        under_way
    }

    /// What the page is under way with goes no further, and is as if it had not
    /// begun as far as that can be.
    pub(super) fn stops(&mut self, out: &mut Vec<Effect>) {
        out.push(Effect::Halt);
        self.eval(pagescript::halt(), out);
    }

    /// The agent's program ended, or the pane closes: whatever it waits for
    /// is answered with `error` and `why`, and the page is the person's.
    pub fn leave(&mut self, why: &str, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        self.records.clear();
        let mut tickets: Vec<u64> = self.queue.drain(..).map(|(ticket, ..)| ticket).collect();
        if let Some(job) = self.job.take() {
            self.halt(&job, &mut out);
            if let Some(line) = job.line {
                self.note(line, "stopped");
            }
            tickets.extend(job.tickets);
        }
        if let Some(asked) = self.asked.take() {
            self.note(asked.line, asked.held.cut_note());
            out.extend(asked.held.no_download());
            tickets.extend(asked.waiters);
        }
        if let Some((id, ..)) = self.offered.take() {
            out.push(Effect::Download { id, go: false });
        }
        // What was allowed goes on; nobody waits for it now.
        tickets.extend(self.saving.drain(..).flat_map(|s| s.waiters));
        if let Some(pause) = self.pause.take() {
            tickets.extend(pause.waiters);
        }
        // What the page itself asked stays open, for the person.
        tickets.extend(self.wants.iter_mut().flat_map(|w| std::mem::take(&mut w.waiters)));
        reply(&mut out, &tickets, &format!("error  {why}"));
        if self.driver != Driver::Person {
            self.eval(pagescript::unmark(), &mut out);
        }
        self.points_no_more("taken away", &mut out);
        if matches!(self.driver, Driver::Agent(_)) {
            self.taken(now);
        }
        self.driver = Driver::Person;
        self.forget_text();
        self.theirs = false;
        self.floor = None;
        self.coming = None;
        self.resumed = None;
        self.wanted = None;
        self.late = None;
        self.last.clear();
        self.now.clear();
        out.push(Effect::Redraw);
        self.settle(out, now)
    }

    /// Takes in what the page says was edited; whether any of it is new.
    pub(super) fn edited(&mut self, result: Result<String, String>) -> bool {
        let Ok(changes) = result.and_then(|json| pagescript::parse_changes(&json)) else { return false };
        let Some(pause) = &mut self.pause else { return false };
        let new: Vec<_> = changes.into_iter().filter(|(id, name)| !pause.edits.iter().any(|e| e.0 == *id && (*id != 0 || e.1 == *name))).collect();
        pause.edits.extend(new.iter().cloned());
        for (id, name) in &new {
            let text = if *id == 0 { format!("edited {}", edit(*id, name)) } else { format!("edited e{id} {}", tidy(name)) };
            self.write(Verb::You, text.trim_end().to_string(), "");
        }
        if matches!(self.driver, Driver::Paused(_)) {
            self.tell_edits();
        }
        !new.is_empty()
    }

    /// `you edited e4`: what the agent will be told, for the driver bar.
    fn tell_edits(&mut self) {
        let edits = self.pause.as_ref().map(|p| edits(&p.edits)).unwrap_or_default();
        self.now = if edits.is_empty() { edits } else { format!("you edited {edits}") };
    }

    /// When the page is next asked what the person edited.
    pub(super) fn looks(&self) -> Option<Instant> {
        let watched = matches!(self.driver, Driver::Paused(_)) && self.shown == Shown::Page;
        self.pause.as_ref().filter(|p| watched && p.asked.is_empty()).map(|p| p.look)
    }

    /// What the person changed is known: the agent goes on.
    pub(super) fn handed(&mut self, out: &mut Vec<Effect>) {
        let mut changes = Vec::new();
        if let Some(pause) = self.pause.take() {
            if !pause.edits.is_empty() {
                changes.push(format!("edited {}", edits(&pause.edits)));
            }
            if pause.url != self.url() {
                changes.push(format!("opened {}", short(self.url())));
            }
        }
        let text = if changes.is_empty() { NO_EDITS.into() } else { format!("resumed  the person {}", changes.join(", ")) };
        self.write(Verb::You, "handed back".into(), "");
        // Kept also when someone waits: that may be a `wait` that gave up a
        // moment ago, which nothing here tells from one that listens.
        self.resumed = Some(text.clone());
        // The prompts the take over ended are over, and so is the pause.
        for (_, outcome) in &mut self.outcomes {
            if let Some(what) = outcome.strip_prefix("paused  the person took over, ") {
                *outcome = format!("resumed  {what}");
            }
        }
        self.finish(text, out);
    }
}
