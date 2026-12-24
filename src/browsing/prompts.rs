use super::*;

impl Page {
    /// A frame that shows prompt `id` is on screen.
    pub fn seen(&mut self, id: u32, now: Instant) {
        if let Some(asked) = self.asked.as_mut().filter(|a| a.prompt.id == id) {
            asked.seen.get_or_insert(now);
        } else if let Some(want) = self.wants.front_mut().filter(|w| w.prompt.id == id) {
            want.seen.get_or_insert(now);
        }
    }

    /// The person answered prompt `id`, the one they saw. `Always` for
    /// anything but a site or a permission does nothing, and so does an
    /// answer to a prompt that is not open or was not shown yet (see `seen`),
    /// or one that allows it before it could be read.
    pub fn answer(&mut self, answer: Answer, id: u32, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        let read = |seen: Option<Instant>| seen.is_some_and(|at| answer == Answer::Deny || now >= at + READ_FIRST);
        if self.asked.is_none() {
            return self.permit(answer, id, read, now);
        }
        if !self.asked.as_ref().is_some_and(|a| a.prompt.id == id && read(a.seen)) {
            return out;
        }
        let site = self.asked.as_ref().is_some_and(|a| matches!(a.prompt.ask, Ask::Site { .. }));
        if answer == Answer::Always && !site {
            return out;
        }
        let Some(Asked { prompt, mut held, line, waiters, unasked, patience, expects, record, flow, .. }) = self.asked.take() else { return out };
        self.eval(pagescript::unmark(), &mut out);
        out.push(Effect::Redraw);
        let to = match &prompt.ask {
            Ask::Site { url, .. } => host(url),
            Ask::Submit { submit, .. } => host(&submit.action),
            // No site to go to.
            Ask::Password { .. } | Ask::Download { .. } | Ask::Files { .. } | Ask::Permission { .. } => None,
        };
        if answer == Answer::Deny {
            self.note(line, "not allowed");
            self.last = "you chose Don’t allow".into();
            self.now.clear();
            self.refused.extend(to.filter(|_| site));
            self.hushed |= unasked;
            self.outcome(prompt.id, DENIED);
            reply(&mut out, &waiters, DENIED);
            out.extend(held.no_download());
            return self.settle(out, now);
        }
        if let Act::Download { id, name } = held {
            // The page is free meanwhile: only who waits for the file does.
            self.note(line, "downloading");
            self.last = "you allowed the download".into();
            self.now.clear();
            // What it was to wait for was not there when it asked.
            self.recorded(record, expects.is_some());
            self.saving.push(Saving { id, name, prompt: prompt.id, line: Some(line), waiters });
            out.push(Effect::Download { id, go: true });
            return self.settle(out, now);
        }
        if answer == Answer::Always
            && let Some(to) = &to
        {
            self.shared.hosts.allow(to);
        }
        self.note(line, if answer == Answer::Always { "always allowed" } else { "allowed once" });
        let line = self.write(held.verb(), held.subject(), "now");
        self.now = held.doing();
        if let Act::Open { url, .. } = &mut held {
            self.anew(url);
        }
        let mut job = Job::new(held.clone(), waiters, now, patience, now + patience);
        job.prompt = Some(prompt.id);
        job.line = Some(line);
        job.expects = expects;
        (job.record, job.flow) = (record, flow);
        job.rest.loaded = self.state.loading;
        match &held {
            Act::Click { .. } | Act::Press { .. } | Act::Type { .. } => {
                job.allowed = match prompt.ask {
                    Ask::Submit { submit, .. } => Some(Allowed { sends: Some(submit.action), to }),
                    // Only the files are: what the click does is asked about
                    // as ever, once it is described again.
                    Ask::Files { host, .. } => {
                        if let Act::Click { files: Some(files), .. } = &mut job.act {
                            files.to = Some(host);
                        }
                        None
                    }
                    _ => Some(Allowed { sends: None, to }),
                };
                // The page went on while the person read: it is looked at once
                // more before the step lands. Until it does nothing is allowed.
                job.stage = Stage::Aim { until: now + AIMS };
                let aims = held.aim().is_some();
                self.job = Some(job);
                if !aims {
                    self.aimed(now, &mut out);
                }
            }
            Act::Open { url, .. } => {
                // Until the step ends, the site it goes to is allowed as well:
                // the person saw where it leads.
                self.once = to;
                let same = self.same_page(url);
                job.arrived = same;
                self.job = Some(job);
                self.coming = host(url);
                self.load(url, &mut out);
                if same {
                    self.settles(now);
                }
            }
            // Nothing else is ever asked about.
            _ => {}
        }
        self.settle(out, now)
    }

    /// The person answered what the page itself asks.
    fn permit(&mut self, answer: Answer, id: u32, read: impl Fn(Option<Instant>) -> bool, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        // A file is never for good.
        let may = |w: &mut Want| w.prompt.id == id && read(w.seen) && (answer != Answer::Always || w.what != Wanted::Send);
        let Some(want) = self.wants.pop_front_if(may) else { return out };
        let (host, what) = (want.host.clone(), want.what);
        if (what, answer) == (Wanted::Send, Answer::Once) {
            // Whoever waits does so for the file.
            let Ask::Download { name, .. } = want.prompt.ask else { return out };
            self.saving.push(Saving { id: want.id, name, prompt: want.prompt.id, line: None, waiters: want.waiters });
            out.push(Effect::Download { id: want.id, go: true });
        } else {
            self.told_want(want, answer, &mut out);
        }
        if answer == Answer::Deny {
            match what {
                Wanted::Use(kind) => self.unwanted.push((host.clone(), kind)),
                Wanted::Send => self.sent = MOST_FILES,
            }
        }
        // The same in line is not asked again: all the files of the page, and
        // for the rest what this host asked.
        if answer != Answer::Once {
            let same = |w: &Want| w.what == what && (what == Wanted::Send || w.host == host);
            let (same, others): (VecDeque<Want>, VecDeque<Want>) = std::mem::take(&mut self.wants).into_iter().partition(same);
            self.wants = others;
            for want in same {
                self.told_want(want, answer, &mut out);
            }
        }
        out.push(Effect::Redraw);
        self.settle(out, now)
    }

    /// `answer` is what becomes of `want`. A file that is allowed is not told
    /// here (see `permit`).
    fn told_want(&mut self, want: Want, answer: Answer, out: &mut Vec<Effect>) {
        let allow = answer != Answer::Deny;
        if let Some(line) = want.line {
            self.note(line, match answer {
                Answer::Deny => "not allowed",
                Answer::Once => "allowed once",
                Answer::Always => "always allowed",
            });
        }
        let text = match &want.prompt.ask {
            _ if !allow => DENIED.into(),
            Ask::Permission { what, .. } => format!("ok  the page may {what}"),
            _ => "ok".into(),
        };
        self.outcome(want.prompt.id, &text);
        reply(out, &want.waiters, &text);
        out.push(match want.what {
            Wanted::Use(kind) => Effect::Permit { id: want.id, host: want.host, kind, allow, keep: answer == Answer::Always },
            Wanted::Send => Effect::Download { id: want.id, go: allow },
        });
    }

    /// Asks whether the step under way, or the page by itself, may open `url`.
    pub(super) fn ask_site(&mut self, link: Option<(u32, String)>, url: String, out: &mut Vec<Effect>) {
        let from = host(self.here()).unwrap_or_default();
        let held = Act::Open { url: url.clone(), link: link.clone() };
        self.ask(Ask::Site { link, from, url }, Some(held), out);
    }

    /// `unasked`: no step of the agent led to it.
    pub(super) fn ask_download(&mut self, id: u64, name: String, host: String, unasked: bool, out: &mut Vec<Effect>) {
        let held = Act::Download { id, name: name.clone() };
        self.ask(Ask::Download { name, host, by_page: false }, Some(held), out);
        if let Some(asked) = &mut self.asked {
            asked.unasked = unasked;
        }
    }

    /// What an agent is told while the page waits in a dialog.
    pub(super) fn waits_in_dialog(&self) -> Option<String> {
        let text = self.dialog.as_ref()?;
        if self.theirs {
            return Some("the page shows a dialog that only the person can answer".into());
        }
        Some(format!("the page shows a dialog that only the person can answer: {}", quoted(text)))
    }

    /// Puts a prompt in place of the step under way: its command is told, and
    /// nothing runs until the person answers. `held`: what an allowed prompt
    /// does, when it is not that step itself.
    pub(super) fn ask(&mut self, ask: Ask, held: Option<Act>, out: &mut Vec<Effect>) {
        let gave = self.job.as_mut().and_then(|job| job.gave.take());
        let (record, flow) = self.job.as_mut().map(|job| (job.record.take(), job.flow.take())).unwrap_or_default();
        let (line, tickets, prior, act, patience, expects) = match self.job.take() {
            Some(job) => (job.line, job.tickets, job.prompt, Some(job.act), job.patience, job.expects),
            None => (None, Vec::new(), None, None, PATIENCE, None),
        };
        // The page asks while the step waits for something: that never came.
        let waited = held.is_some() && matches!(act, Some(Act::Until(_)));
        let record = record.filter(|_| !waited);
        let Some(held) = held.or(act) else { return };
        self.prompts += 1;
        let prompt = Prompt { id: self.prompts, ask };
        let mut text = needs_permission(&prompt);
        if waited {
            text.push_str(&format!("\n{NOT_DONE}"));
        }
        if let Some(gave) = gave {
            text.push_str(&format!("\nnote  {gave}"));
        }
        let (wants, next, marked) = match &prompt.ask {
            Ask::Site { link, url, .. } => {
                let wants = format!("open {}", host(url).unwrap_or_default());
                (wants.clone(), wants, link.as_ref().map(|l| l.0))
            }
            Ask::Submit { id, name, key: Some(key), .. } | Ask::Password { id, name, key: Some(key), .. } => {
                (format!("press {} in {}", key.name(), named(*id, name)), format!("press {}", key_in(*key, Some(*id))), Some(*id))
            }
            Ask::Submit { id, name, .. } => (format!("press {}", named(*id, name)), format!("press e{id}"), Some(*id)),
            Ask::Password { id, name, .. } => (format!("type into {}", named(*id, name)), format!("type into e{id}"), Some(*id)),
            Ask::Download { name, .. } => (format!("download {}", quoted(&tidy(name))), "download a file".into(), None),
            Ask::Files { id, at, files, host, .. } => {
                (gives(files, host), format!("give {} to {}", count(files.len(), "file"), tidy(host)), at.is_none().then_some(*id))
            }
            Ask::Permission { what, .. } => ((*what).to_string(), (*what).to_string(), None),
        };
        self.now = format!("{next}, if you allow it");
        let line = match line {
            Some(line) => {
                if let Some(l) = self.line(line) {
                    l.verb = Verb::Ask;
                    l.text = wants;
                    l.note = "waiting for you".into();
                }
                line
            }
            None => self.write(Verb::Ask, wants, "waiting for you"),
        };
        if let Some(id) = marked {
            self.eval(pagescript::mark(&[id], &format!("e{id} waits for your answer"), 0), out);
        }
        if let Some(id) = prior {
            self.outcome(id, &text);
        }
        reply(out, &tickets, &text);
        out.push(Effect::Redraw);
        // It hides what the page itself asks, which must be read again then.
        if let Some(want) = self.wants.front_mut() {
            want.seen = None;
        }
        self.asked = Some(Asked { prompt, held, line, waiters: Vec::new(), seen: None, patience, expects, unasked: false, record, flow });
    }

    /// `patience`: how long the one who waits does so, which the step waited
    /// for then has too.
    pub(super) fn wait(&mut self, ticket: u64, id: Option<u32>, patience: Duration, now: Instant, out: &mut Vec<Effect>) {
        let longer = |job: &mut Job| {
            job.patience = job.patience.max(patience);
            if patience > PATIENCE && !matches!(job.act, Act::HandBack) {
                job.until = job.until.max(now + patience);
            }
            job.tickets.push(ticket);
        };
        if let Some(id) = id {
            if let Some(asked) = self.asked.as_mut().filter(|a| a.prompt.id == id) {
                asked.patience = asked.patience.max(patience);
                asked.waiters.push(ticket);
            } else if let Some(job) = self.job.as_mut().filter(|job| job.prompt == Some(id)) {
                longer(job);
            } else if let Some(saving) = self.saving.iter_mut().find(|s| s.prompt == id) {
                saving.waiters.push(ticket);
            } else if let Some(want) = self.wants.iter_mut().find(|w| w.prompt.id == id) {
                want.waiters.push(ticket);
            } else {
                let known = self.outcomes.iter().find(|o| o.0 == id).map(|o| o.1.clone());
                reply(out, &[ticket], &known.unwrap_or_else(|| format!("error  there is no prompt p{id}")));
            }
            return;
        }
        if let Some(text) = self.needs_person() {
            reply(out, &[ticket], &text);
        } else if let Some(job) = self.job.as_mut().filter(|job| job.prompt.is_some() || matches!(job.act, Act::HandBack)) {
            longer(job);
            self.plain.push(ticket);
        } else if let Some(pause) = &mut self.pause {
            pause.waiters.push(ticket);
            self.plain.push(ticket);
        } else if self.resumed.is_none()
            && let Some(says) = self.waits_in_dialog()
        {
            reply(out, &[ticket], &format!("ok  {says}"));
        } else if self.resumed.is_none()
            && let Some(saving) = self.saving.iter_mut().rev().find(|s| s.line.is_some())
        {
            saving.waiters.push(ticket);
            self.plain.push(ticket);
        } else {
            let mut text = self.resumed.take().unwrap_or_else(|| "ok  nothing to wait for".into());
            self.tell(&mut text);
            reply(out, &[ticket], &text);
        }
    }

    /// What a `wait` that names no prompt is told at once while a prompt is
    /// open. Not while the person has the page, nor until the hand back
    /// is over: that is waited for then, and the prompt is theirs to see.
    pub(super) fn needs_person(&self) -> Option<String> {
        let theirs = self.pause.is_some() || matches!(self.driver, Driver::Paused(_));
        let unasked = self.asked.as_ref().is_none_or(|a| a.unasked);
        self.open_prompt().filter(|_| !theirs).map(|p| self.asks(p, unasked))
    }

    /// `needs_permission`, but not what the person's own page asks for.
    /// `unasked`: no step of the agent led to the prompt.
    pub(super) fn asks(&self, prompt: &Prompt, unasked: bool) -> String {
        if self.theirs && unasked {
            return format!("needs-permission p{}  the person’s page asks them something", prompt.id);
        }
        needs_permission(prompt)
    }

    /// Whether an address the agent may open failed to load, and says so in
    /// place of the page.
    pub(super) fn own_failure(&self) -> bool {
        matches!(&self.shown, Shown::Failed { url, .. } if host(url).is_some_and(|to| self.allowed(&to)))
    }

    /// Ends each `wait` that named no prompt once the page needs the person:
    /// a prompt opened, or a dialog. Whoever named a prompt waits on.
    pub(super) fn end_plain_waits(&mut self, out: &mut Vec<Effect>) {
        if self.plain.is_empty() {
            return;
        }
        let paused = self.pause.as_ref().map(|p| &p.waiters);
        let waiting: Vec<u64> = paused.into_iter().chain(self.job.as_ref().map(|j| &j.tickets)).chain(self.saving.iter().map(|s| &s.waiters)).flatten().copied().collect();
        self.plain.retain(|t| waiting.contains(t));
        let text = self.needs_person().or_else(|| self.waits_in_dialog().filter(|_| self.pause.is_none()).map(|says| format!("ok  {says}")));
        let Some(text) = text else { return };
        let plain = std::mem::take(&mut self.plain);
        for list in self.job.iter_mut().map(|j| &mut j.tickets).chain(self.saving.iter_mut().map(|s| &mut s.waiters)) {
            list.retain(|t| !plain.contains(t));
        }
        reply(out, &plain, &text);
    }
}
