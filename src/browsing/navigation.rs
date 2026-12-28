use super::*;

impl Page {
    /// A command from the agent `name`. Every command gets exactly one `Reply`
    /// with its ticket, now or from a later call. `timeout`: how long the
    /// agent said it waits for that.
    pub fn command(&mut self, ticket: u64, name: &str, command: Command, timeout: Option<Duration>, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        let patience = patience(timeout);
        match command {
            Command::Wait(id) => self.wait(ticket, id, patience, now, &mut out),
            Command::Status => {
                let mut text = self.where_it_is();
                if let Some(note) = self.not_done(now).filter(|_| matches!(text.split(' ').next(), Some("ok" | "loading"))) {
                    text.push_str(&format!("\nnote  {note}"));
                }
                self.tell(&mut text);
                text.push_str(&self.points_note());
                text.push_str(&self.engine_note());
                reply(&mut out, &[ticket], &text);
            }
            Command::Recorded(last, done) => {
                let text = if let Driver::Paused(_) = self.driver {
                    THEIRS.into()
                } else if self.theirs || self.driver == Driver::Person {
                    NOT_YOURS.into()
                } else {
                    let typed = self.typed();
                    let mut draft = webflow::draft(self.records.make_contiguous(), &typed, last, done.as_deref());
                    if let Ok(draft) = draft.as_mut()
                        && self.handled
                    {
                        draft.notes.push("the person had the page after the last step; what they did there is no step of it".into());
                    }
                    match draft.and_then(|draft| serde_json::to_string(&draft).map_err(|e| e.to_string())) {
                        Ok(json) if json.len() < REPLY => format!("ok\n{json}"),
                        Ok(_) => "error  these steps are too long to be saved".into(),
                        Err(why) => format!("error  {}", tidy(&why)),
                    }
                };
                reply(&mut out, &[ticket], &text);
            }
            command => {
                let (command, More { reads, until, files, dialogs, .. }) = command.first();
                if let Driver::Paused(_) = self.driver {
                    reply(&mut out, &[ticket], THEIRS);
                } else if let Some(dialogs) = dialogs.as_ref().filter(|_| !self.free()) {
                    reply(&mut out, &[ticket], &dialogs.not_here());
                } else if let Some(act) = Act::of(command).map(|act| act.with(files)) {
                    self.reads.extend(reads.map(|show| (ticket, show)));
                    let by = match act {
                        // The command line waits a little longer for these.
                        Act::Until(_) => now + timeout.unwrap_or(CHANGES).min(MOST_PATIENCE),
                        Act::Seek { ref order, .. } if order.step.does == Does::Wait => now + timeout.unwrap_or(CHANGES).min(MOST_PATIENCE),
                        _ if until.is_some() => now + timeout.unwrap_or(PATIENCE).clamp(ONE_LOOK, MOST_PATIENCE),
                        _ => now + timeout.unwrap_or(PATIENCE).min(MOST_PATIENCE).saturating_sub(IN_TIME),
                    };
                    self.queue.push_back((ticket, name.to_string(), act, (patience, by, until, dialogs)));
                }
            }
        }
        self.settle(out, now)
    }

    /// Address, title, loading, progress or history changed.
    pub fn changed(&mut self, state: State, now: Instant) -> Vec<Effect> {
        // Nothing shows that, and it is only asked for once a page is at rest.
        self.state.fetching.clone_from(&state.fetching);
        if state == self.state {
            return Vec::new();
        }
        let started = state.loading && !self.state.loading;
        let stopped = !state.loading && self.state.loading;
        // Another load can begin while the page still loads, and end so.
        let leaves = started || (state.leaving && !self.state.leaving);
        let stays = stopped || (!state.leaving && self.state.leaving);
        self.state = state;
        if started {
            self.shown = Shown::Page;
            self.going |= self.clicked(now);
        }
        if stopped {
            self.rests(now);
        }
        if let Some(job) = &mut self.job {
            match job.stage {
                Stage::Expect if !leaves || job.late => {}
                Stage::Load { .. } | Stage::Settle { .. } | Stage::Ago(_) | Stage::Expect if leaves => {
                    job.stage = Stage::Load { quiet: None };
                    job.rest.loaded = false;
                    job.until = now + job.patience;
                    job.error = None;
                }
                // Its end or its failure is told next; a load that was
                // stopped has neither.
                Stage::Load { quiet: None } if stays && !self.state.leaving => {
                    if matches!(job.act, Act::Open { .. }) && !job.arrived {
                        job.stage = Stage::Load { quiet: Some(now + QUIET) };
                    } else {
                        self.settles(now);
                    }
                }
                _ => {}
            }
        }
        self.settle(vec![Effect::Redraw], now)
    }

    /// What the page fetches changed: asked for when that matters.
    pub fn fetches(&mut self, fetching: Fetching) {
        self.state.fetching = fetching;
    }

    /// Which of the documents that were here is there: one that is loaded
    /// again, or gone back to, is another one.
    pub fn document(&self) -> u64 {
        self.document
    }

    /// The page of a load took the place of the one before.
    pub fn committed(&mut self, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        self.forget_text();
        self.shows_no_more("gone");
        self.document += 1;
        self.watching = None;
        self.after = None;
        if let Some(Job { stage: Stage::Seek { tag, at, .. }, .. }) = &mut self.job {
            // What was asked of the page before is not answered.
            (*tag, *at) = (None, now);
        }
        self.ready = false;
        let coming = self.coming.take();
        if matches!(self.driver, Driver::Agent(_)) && self.floor.is_some_and(|floor| self.state.behind < floor) {
            // The page itself went back to one of the person's.
            self.theirs = true;
            self.floor = None;
        } else if self.theirs && host(self.here()).is_some_and(|to| self.allowed(&to) || coming.as_deref() == Some(to.as_str())) {
            // Not when the person's own page went on by itself.
            self.theirs = false;
            self.floor = Some(self.state.behind);
        }
        // A page the person went to, or the last click led to after all, is
        // another one, which was refused nothing yet.
        let mut other = !matches!(self.driver, Driver::Agent(_)) || self.late.take().is_some();
        if let Some(job) = &mut self.job {
            if !job.arrived {
                // That was the page before the one being opened.
                job.aside = None;
            }
            job.arrived = !self.theirs;
            job.empty = None;
            if job.leads() {
                // The form was sent, or its page is gone.
                job.sends = None;
                // So is the one that was to get the files.
                job.files = None;
                other = true;
                job.came = !matches!(job.act, Act::Open { .. }) || !self.theirs;
                // Its own end is waited for, whatever the one before was at:
                // also when that one was being looked at.
                if job.came {
                    job.rest = Rest::default();
                }
                if job.came && matches!(job.stage, Stage::Load { .. } | Stage::Settle { .. } | Stage::Number(_) | Stage::Ago(_)) {
                    job.stage = Stage::Load { quiet: None };
                    job.until = now + job.patience;
                    job.error = None;
                    // What is expected can be there before the rest of it.
                    if !self.state.loading || matches!(job.expects, Some(Until::Text(_))) {
                        self.settles(now);
                    }
                }
            }
        }
        if self.theirs && self.waits() {
            // It is not looked at for the agent.
            self.finish(NOT_YOURS.into(), &mut out);
        }
        self.early = false;
        if other {
            self.calm();
        }
        self.wanted = None;
        self.notice = None;
        self.untold = None;
        self.unwanted.clear();
        // A page that goes on to another by itself does not start anew.
        if self.clicked(now) || matches!(self.driver, Driver::Agent(_)) {
            self.sent = 0;
        }
        self.may_print = self.clicked(now) && !matches!(self.driver, Driver::Agent(_));
        self.unclick();
        for want in std::mem::take(&mut self.wants) {
            self.outcome(want.prompt.id, PAGE_WENT);
            reply(&mut out, &want.waiters, PAGE_WENT);
            if want.what == Wanted::Send {
                out.push(Effect::Download { id: want.id, go: false });
            }
            out.push(Effect::Redraw);
        }
        // What was asked about is gone with its page.
        if self.asked.as_ref().is_some_and(|a| matches!(a.prompt.ask, Ask::Submit { .. } | Ask::Password { .. } | Ask::Files { .. }))
            && let Some(asked) = self.asked.take()
        {
            self.note(asked.line, "page left");
            self.last = asked.held.did(false);
            self.now.clear();
            self.outcome(asked.prompt.id, PAGE_WENT);
            reply(&mut out, &asked.waiters, PAGE_WENT);
            out.push(Effect::Redraw);
        }
        self.settle(out, now)
    }

    /// The document of the page that is there is complete, though pictures and
    /// the like may still load, which are not waited for. It is so `since`.
    pub fn ready(&mut self, since: Instant, now: Instant) -> Vec<Effect> {
        self.ready = true;
        self.watching.take_if(|w| !w.runs);
        if !self.state.leaving
            && let Some(job) = &mut self.job
            && job.came
            && matches!(job.stage, Stage::Load { .. } | Stage::Expect)
        {
            job.error = None;
            job.rest.landed.get_or_insert(since);
            if job.stage != Stage::Expect {
                self.settles(now);
            }
        }
        self.settle(Vec::new(), now)
    }

    /// The main frame finished loading.
    pub fn finished(&mut self, now: Instant) -> Vec<Effect> {
        let mut out = vec![Effect::Redraw];
        self.early = false;
        self.watching.take_if(|w| !w.runs);
        // The end of the page before the one being opened.
        if self.job.as_ref().is_some_and(|job| matches!((&job.act, job.stage), (Act::Open { .. }, Stage::Load { .. })) && !job.arrived) {
            return self.settle(out, now);
        }
        self.rests(now);
        self.shown = Shown::Page;
        // The end of the page from before the step, or of one that goes on to
        // another already, answers nothing.
        let leaving = self.state.leaving;
        if let Some(job) = self.job.as_mut().filter(|job| job.came && !leaving) {
            match job.stage {
                // Some pages go on to another by themselves at once, and many
                // are only made now.
                Stage::Load { .. } => {
                    job.error = None;
                    self.settles(now);
                }
                // The end of a load the click started before it was
                // answered: a moment tells.
                Stage::Press(tag) => {
                    job.press = Some(tag);
                    self.settles(now);
                }
                _ => {}
            }
        }
        if matches!(self.driver, Driver::Paused(_)) {
            // A new page knows nothing of the watch on the one before.
            self.eval(pagescript::watch(), &mut out);
            let url = self.state.url.clone();
            if let Some(pause) = &mut self.pause {
                pause.look = now + LOOK;
                if pause.url != url {
                    self.write(Verb::You, format!("opened {}", short(&url)), "");
                }
            }
        }
        self.settle(out, now)
    }

    /// The main frame could not load `url`.
    pub fn failed(&mut self, url: String, failure: Failure, now: Instant) -> Vec<Effect> {
        let mut out = vec![Effect::Redraw];
        self.rests(now);
        self.coming = None;
        let url = if url.is_empty() { self.url().to_string() } else { url };
        let text = failure_reply(&url, &failure);
        self.shown = Shown::Failed { url, failure };
        if self.job.as_ref().is_some_and(|job| !matches!(job.stage, Stage::Changes(_) | Stage::Shoot(_) | Stage::Make(_) | Stage::Again(_))) {
            self.finish(text, &mut out);
        }
        self.settle(out, now)
    }

    /// The person asked for the inspector: whether WebKit opens it. Said in
    /// the status line when it does not.
    pub fn inspected(&mut self, opens: bool) {
        if !opens {
            self.notice = Some(NO_INSPECTOR.into());
        } else if self.notice.as_deref() == Some(NO_INSPECTOR) {
            self.notice = None;
        }
        self.status = self.status_text();
    }

    /// The page was not loaded again, for the reason `why` (it would send a
    /// form once more), or a form of it was not sent, and it is still there:
    /// only the command that wanted it is told, or the person.
    pub fn kept(&mut self, why: &str, now: Instant) -> Vec<Effect> {
        let mut out = vec![Effect::Redraw];
        self.rests(now);
        self.notice = Some(tidy(why));
        let leads = self.job.as_ref().is_some_and(Job::leads);
        if leads {
            self.finish(no_answer(why), &mut out);
        }
        // The person's own is told each time.
        if self.first_told(&tidy(why)) || leads || !matches!(self.driver, Driver::Agent(_)) {
            self.write(Verb::Ask, tidy(why), "stopped");
        }
        self.settle(out, now)
    }

    /// The person was asked whether to leave the page, and stays: the load
    /// they or the page began is over, and nothing came of it.
    pub fn stayed(&mut self, now: Instant) -> Vec<Effect> {
        self.state.loading = false;
        // No file comes of it either (see `rests`).
        self.going = false;
        self.settle(vec![Effect::Redraw], now)
    }

    /// The page was not left, as the person had said it is to ask no more and
    /// stays: a link they click does nothing, so the status line says why.
    pub fn held(&mut self, now: Instant) -> Vec<Effect> {
        let told = self.notice.as_deref() == Some(HELD);
        self.notice = Some(HELD.into());
        self.settle(if told { Vec::new() } else { vec![Effect::Redraw] }, now)
    }

    /// The guard stopped a navigation the page started.
    pub fn blocked(&mut self, url: String, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        if !matches!(self.driver, Driver::Agent(_)) || self.asked.is_some() {
            return out;
        }
        let leads = self.job.as_ref().is_some_and(Job::leads);
        let Some(to) = host(&url) else {
            if leads {
                self.finish(format!("error  the page tried to open {}, which is no web page", tidy(&url)), &mut out);
            }
            return self.settle(out, now);
        };
        if self.allowed(&to) {
            // Allowed since the web view last heard of it.
            if let Some(job) = &mut self.job
                && job.leads()
                && matches!(job.stage, Stage::Load { .. } | Stage::Settle { .. } | Stage::Press(_) | Stage::Expect | Stage::Ago(_))
            {
                job.stage = Stage::Load { quiet: None };
                job.until = now + job.patience;
            }
            self.load(&url, &mut out);
            return self.settle(out, now);
        }
        // What the agent did leads where the person said no: it is told. A
        // page opened is there all the same.
        if leads && self.refused.contains(&to) && self.job.as_ref().is_some_and(|job| !matches!(job.act, Act::Open { .. })) {
            self.finish(format!("denied  the person chose Don’t allow for {to}"), &mut out);
            return self.settle(out, now);
        }
        // A page that keeps trying does not keep asking.
        if self.refused.contains(&to) || (!leads && self.hushed) {
            return out;
        }
        if !leads && self.job.is_some() && !self.waits() {
            // The page's own doing: the step goes on, and is not blamed. One
            // that only waits ends with the question.
            self.wanted = Some(url);
            return out;
        }
        let link = match self.job.as_ref().map(|job| &job.act) {
            Some(Act::Click { id, name, .. } | Act::Press { id: Some(id), name, .. }) => Some((*id, name.clone())),
            Some(Act::Open { link, .. }) => link.clone(),
            _ => None,
        };
        self.ask_site(link, url, &mut out);
        if let Some(asked) = &mut self.asked {
            asked.unasked = !leads;
        }
        self.settle(out, now)
    }

    /// The web view refused where the page wanted to go, for the reason
    /// `why`: an address of another app, a form nobody allowed; or a file it
    /// asked for. `url`: where it was to go. The person is told in the status
    /// line; mail and phone links they clicked open in their app.
    pub fn refused(&mut self, url: &str, why: &str, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        if !matches!(self.driver, Driver::Agent(_)) {
            if for_another_app(url) && self.pressed.is_some_and(|at| now.saturating_duration_since(at) <= CLICK) {
                self.unclick();
                return vec![Effect::OpenSystem(url.to_string())];
            }
            self.notify(why, &mut out);
            return self.settle(out, now);
        }
        let mut leads = self.job.as_ref().is_some_and(Job::leads);
        let mut aside = false;
        if let Some(job) = self.job.as_mut().filter(|job| matches!(job.act, Act::Open { .. })) {
            // An address opened sends no form and leads to no other app: it is
            // the page's own doing, and the page is there.
            leads = false;
            aside = true;
            job.aside.get_or_insert_with(|| tidy(why));
        }
        if leads {
            self.finish(no_answer(why), &mut out);
        } else {
            // The page's own doing, or a step that ended. The log tells of it
            // once, but the agent may not have heard of it from the page before.
            if !aside && !self.theirs {
                self.untold = Some(tidy(why));
            }
            if self.first_told(&tidy(why)) {
                self.write(Verb::Ask, tidy(why), "stopped");
                out.push(Effect::Redraw);
            }
        }
        self.settle(out, now)
    }

    /// The person's own navigation: an address typed. It takes the page over
    /// from an agent that drives it, as do the buttons below.
    pub fn go(&mut self, text: &str) -> Vec<Effect> {
        let url = address(text, &self.shared.search);
        self.editing = None;
        self.steer(|page, out| page.load(&url, out))
    }

    /// The page at `url` of an earlier run of NyX. What a page made is not
    /// there any more, but the pages before it are.
    pub fn resume(&mut self, url: &str) -> Vec<Effect> {
        if is_blob(url) { self.steer(|page, out| page.load(url, out)) } else { self.go(url) }
    }

    /// The first address of a tab that a page opened.
    pub fn go_from(&mut self, url: &str, opener: Opener) -> Vec<Effect> {
        let out = self.go(url);
        self.touched = self.touched.filter(|_| opener.clicked);
        self.sent = opener.sent;
        out
    }

    /// The back button.
    pub fn back(&mut self) -> Vec<Effect> {
        self.steer(|page, out| {
            if page.covered() {
                page.shown = Shown::Page;
            } else {
                out.push(Effect::Back);
            }
        })
    }

    /// The forward button.
    pub fn forward(&mut self) -> Vec<Effect> {
        self.steer(|_, out| out.push(Effect::Forward))
    }

    /// The reload button, and the button of an error page.
    pub fn reload(&mut self) -> Vec<Effect> {
        self.steer(Page::load_again)
    }

    /// Stops the load under way; whoever drives goes on driving.
    pub fn stop(&mut self) -> Vec<Effect> {
        vec![Effect::Stop, Effect::Redraw]
    }

    /// Opens the page in the system's browser.
    pub fn open_system(&self) -> Vec<Effect> {
        match host(self.url()) {
            Some(_) => vec![Effect::OpenSystem(self.url().to_string())],
            None => Vec::new(),
        }
    }

    /// The person starts editing the address, all of it selected.
    pub fn edit(&mut self) {
        self.editing = Some(Rename::new(self.url(), true).holding(MOST_ADDRESS));
    }

    /// The address being edited: what is typed or pasted into it is cut at
    /// what an address holds.
    pub fn edit_field(&mut self) -> Option<&mut Rename> {
        self.editing.as_mut()
    }

    /// Leaves the address as it was.
    pub fn edit_cancel(&mut self) {
        self.editing = None;
    }

    /// Goes to the address typed; nothing typed leaves the page as it is.
    pub fn edit_commit(&mut self) -> Vec<Effect> {
        match self.editing.take() {
            Some(field) if !field.text.trim().is_empty() => self.go(&field.text),
            _ => vec![Effect::Redraw],
        }
    }

    /// The address shown: the one that failed while its error page shows.
    pub(super) fn url(&self) -> &str {
        match &self.shown {
            Shown::Failed { url, .. } => url,
            _ => &self.state.url,
        }
    }

    /// Whether an error page stands over a page that is still there: going
    /// back is showing it again. The empty page WebKit leaves in place of
    /// one it would not load is none.
    pub(super) fn covered(&self) -> bool {
        let there = !self.state.url.is_empty() && self.state.url != "about:blank";
        matches!(&self.shown, Shown::Failed { url, .. } if there && self.state.url != *url)
    }

    /// The address of the page that is there, also while another loads.
    pub(super) fn here(&self) -> &str {
        if self.state.shown.is_empty() { &self.state.url } else { &self.state.shown }
    }

    /// The agent goes to another page: what this one asked for is forgotten.
    pub(super) fn calm(&mut self) {
        self.refused.clear();
        self.hushed = false;
        self.wanted = None;
        self.told.clear();
    }

    /// Whether the log is to tell of `what` the page was refused: once.
    pub(super) fn first_told(&mut self, what: &str) -> bool {
        self.told.len() < TOLD && self.told.insert(what.to_string())
    }

    /// Whether `url` is a part of the page that is there: going to it loads
    /// nothing.
    pub(super) fn same_page(&self, url: &str) -> bool {
        let page = |u: &str| u.split('#').next().unwrap_or_default().to_string();
        // Not the address on its way: that one is still to load.
        url.contains('#') && page(url) == page(self.here())
    }

    /// An agent's page is to load anew, not to be a part of the person's.
    pub(super) fn anew(&self, url: &mut String) {
        if self.theirs && self.same_page(url) {
            url.truncate(url.find('#').unwrap_or(url.len()));
        }
    }

    /// Runs `act` for the person, who has the page from then on.
    fn steer(&mut self, act: impl FnOnce(&mut Page, &mut Vec<Effect>)) -> Vec<Effect> {
        let now = Instant::now();
        let mut out = self.take_over(now);
        self.touched(now);
        // That was not in the page.
        self.pressed = None;
        // The start of another load is not told while one is under way.
        self.going = self.state.loading;
        act(self, &mut out);
        out.push(Effect::Redraw);
        self.settle(out, now)
    }

    pub(super) fn load(&mut self, url: &str, out: &mut Vec<Effect>) {
        self.shown = Shown::Page;
        self.notice = None;
        out.push(Effect::Load(url.to_string()));
        out.push(Effect::Redraw);
    }

    /// Shows what the page made itself in place of it.
    pub(super) fn show_made(&mut self, url: &str, out: &mut Vec<Effect>) {
        self.shown = Shown::Page;
        self.notice = None;
        out.extend([Effect::Made(url.to_string()), Effect::Redraw]);
    }

    /// Loads the page again. One that failed never became the web view's.
    pub(super) fn load_again(&mut self, out: &mut Vec<Effect>) {
        self.notice = None;
        match &self.shown {
            Shown::Failed { url, .. } => {
                let url = url.clone();
                self.load(&url, out);
            }
            _ => out.push(Effect::Reload),
        }
    }

    /// Whether an agent may open `to` without the person being asked.
    pub(super) fn allowed(&self, to: &str) -> bool {
        self.free() || LOOPBACK.contains(&to) || self.home.as_deref() == Some(to) || self.once.as_deref() == Some(to) || self.late_host().as_deref() == Some(to) || self.shared.hosts.contains(to)
    }

    /// Where the form goes that may still be sent though its click ended.
    pub(super) fn late_host(&self) -> Option<String> {
        host(self.late.as_ref()?.form.as_deref()?)
    }

    /// The same for a navigation of the page, which may stay on its site.
    pub(super) fn reachable(&self, to: &str) -> bool {
        self.allowed(to) || host(self.here()).as_deref() == Some(to)
    }
}
