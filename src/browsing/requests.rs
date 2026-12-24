use super::*;

impl Page {
    /// The page an agent drives asks for files, as question `id`. `host`: the
    /// one of the frame that asks. It gets those the person allowed with the
    /// step under way, once; `find` looks each up again (see `sendable`).
    pub fn files_asked(&mut self, id: u64, host: &str, many: bool, folders: bool, find: impl Fn(&Path) -> Result<PathBuf, String>, now: Instant) -> Vec<Effect> {
        const ASK: &str = "the page asked for a file, which only the person can choose, once they take over";
        let mut out = vec![Effect::Files { id, files: None }];
        let job = self.job.as_mut().filter(|job| job.leads());
        if let Some(job) = &job
            && job.gave.is_some()
        {
            // The step did what it was to do all the same.
            self.untold = Some("the page asked for files once more, and got none".into());
            return self.settle(out, now);
        }
        let Some((job, Files { paths, to })) = job.and_then(|job| job.files.take().map(|files| (job, files))) else {
            let again = if folders { "" } else { "; or click it again with --file PATH" };
            out.extend(self.refused("", &format!("{ASK}{again}"), now));
            return out;
        };
        let to = to.unwrap_or_default();
        let why = if folders {
            Some(ASK.to_string())
        } else if to.trim_matches(['[', ']']) != host.trim_matches(['[', ']']) {
            let asks = if host.is_empty() { "another site" } else { host };
            Some(format!("a page of {asks} inside this one asked for the file, which was for {to}, so it got none"))
        } else if !many && paths.len() > 1 {
            Some(format!("the page takes one file, so it got none of the {}", paths.len()))
        } else {
            paths.iter().find_map(|path| match find(path) {
                Ok(found) if found == *path => None,
                Ok(_) => Some(format!("{}: that is another file now, so the page got none", tidy(&path.to_string_lossy()))),
                Err(why) => Some(why),
            })
        };
        if let Some(why) = why {
            out.extend(self.refused("", &why, now));
            return out;
        }
        job.gave = Some(format!("gave {} to {to}", file_names(&paths)));
        // What the page does with them is the step's doing too, and only
        // begins now.
        job.rest.landed = job.rest.landed.map(|_| now);
        job.rest.runs = false;
        job.rest.quiets.clear();
        if job.stage == Stage::Expect {
            job.its = job.its.map(|_| now + LATE);
        } else if matches!(job.stage, Stage::Load { quiet: Some(_) } | Stage::Settle { .. } | Stage::Ago(_)) {
            self.watching = None;
            self.settles(now);
        }
        out[0] = Effect::Files { id, files: Some(paths) };
        self.settle(out, now)
    }

    /// Tells the person `why` in the status line; again is no news.
    pub(super) fn notify(&mut self, why: &str, out: &mut Vec<Effect>) {
        let why = tidy(why);
        if self.notice.as_deref() != Some(why.as_str()) {
            self.notice = Some(why);
            out.push(Effect::Redraw);
        }
    }

    /// The person clicked in the page, or pressed a key that does the same: a
    /// file it sends next is theirs, and so is a window it opens.
    pub fn touched(&mut self, now: Instant) {
        self.touched = Some(now);
        self.pressed = Some(now);
        self.window = None;
    }

    /// Whether what the page did at `at` is taken for the person's doing.
    pub(super) fn clicked(&self, at: Instant) -> bool {
        self.going || self.touched.is_some_and(|t| at.saturating_duration_since(t) <= CLICK)
    }

    /// The person's click had its effect.
    pub(super) fn unclick(&mut self) {
        self.touched = None;
        self.pressed = None;
        self.going = false;
    }

    /// Nothing loads any more. A load that ended with no page may have been
    /// a file, which is told next.
    pub(super) fn rests(&mut self, now: Instant) {
        self.state.loading = false;
        if std::mem::take(&mut self.going) {
            self.touched = Some(now);
        }
    }

    /// The person has the page of an agent from now on: what that one began
    /// is no click of theirs, nor is there a first file for free.
    pub(super) fn taken(&mut self, now: Instant) {
        self.unclick();
        self.may_print = false;
        self.sent = self.sent.max(1);
        self.untold = None;
        self.taken = Some(now);
    }

    /// Download `id` began at `at`. A click of the person is for the first
    /// that begins after it, however long the servers take.
    pub fn began(&mut self, id: u64, at: Instant) {
        if self.clicked(at) && self.taken.is_none_or(|t| at >= t) {
            self.unclick();
            if !self.driven_at(at) {
                self.clicks.push(id);
            }
        }
    }

    /// The person chose download `id` in the page's menu, however long that was
    /// open. While an agent drives they are asked as about any other.
    pub fn chose(&mut self, id: u64) {
        self.touched = None;
        self.pressed = None;
        if !matches!(self.driver, Driver::Agent(_)) {
            self.clicks.push(id);
        }
    }

    /// Whether the page, which wants to print, may: once for each click of the
    /// person, also for the one that led to it, and not while an agent drives.
    pub fn prints(&mut self, now: Instant) -> bool {
        if matches!(self.driver, Driver::Agent(_)) {
            self.may_print = false;
            return false;
        }
        if self.clicked(now) {
            self.unclick();
            self.may_print = false;
            return true;
        }
        std::mem::take(&mut self.may_print)
    }

    /// Whether what the page began at `at` is the doing of the agent that
    /// drives now.
    fn driven_at(&self, at: Instant) -> bool {
        matches!(self.driver, Driver::Agent(_)) && self.driven.is_none_or(|t| at >= t)
    }

    /// The page sends a file: download `id`, to be saved as `name`. While an
    /// agent drives, the person is asked first: the effects. `None`: it is
    /// saved, as the person clicked for it (see `began`), or it is the page's
    /// first.
    /// `foreign`: a frame of another site sends it. `began`: when it did, as
    /// a server can take its time.
    pub fn download(&mut self, id: u64, name: &str, from: &str, foreign: bool, began: Instant, now: Instant) -> Option<Vec<Effect>> {
        let clicked = self.clicks.contains(&id);
        self.clicks.retain(|&c| c != id);
        if !self.driven_at(began) {
            // None is free once an agent drives.
            let free = !foreign && !matches!(self.driver, Driver::Agent(_));
            return self.sends(id, name, from, clicked, free, now);
        }
        let mut out = Vec::new();
        if self.free() {
            self.saves(id, name, now, &mut out);
            return Some(self.settle(out, now));
        }
        // A file that a page sends once it is there is not what was opened.
        let leads = self.job.as_ref().is_some_and(|job| job.leads() && !(job.arrived && matches!(job.act, Act::Open { .. })));
        // One question at a time, and a page that keeps sending files does
        // not keep asking.
        if self.asked.is_some() || self.offered.is_some() || (!leads && self.hushed) {
            out.push(Effect::Download { id, go: false });
            let text = format!("download {}", quoted(name));
            if self.first_told(&text) {
                self.write(Verb::Ask, text, "stopped");
                out.push(Effect::Redraw);
            }
        } else if !leads && self.job.is_some() && !self.waits() {
            // The page's own doing: the step goes on.
            self.offered = Some((id, name.to_string(), from.to_string()));
        } else {
            self.ask_download(id, name.to_string(), from.to_string(), !leads, &mut out);
        }
        Some(self.settle(out, now))
    }

    /// The same where nobody is asked: a file the agent's step led to is saved,
    /// and that is the step's answer; one the page sends by itself is not.
    fn saves(&mut self, id: u64, name: &str, now: Instant, out: &mut Vec<Effect>) {
        let step = self.job.as_ref().is_some_and(|job| job.leads() && !(job.arrived && matches!(job.act, Act::Open { .. })));
        // One that was answered already may still bring its file.
        let late = self.job.is_none() && self.late.as_ref().is_some_and(|late| late.until.is_none_or(|at| at > now));
        out.push(Effect::Redraw);
        if !step && !late {
            out.push(Effect::Download { id, go: false });
            let text = format!("the page sent {} by itself, so it was not saved", quoted(name));
            if self.first_told(&text) {
                self.write(Verb::Ask, format!("download {}", quoted(name)), "stopped");
                self.news(text);
            }
            return;
        }
        self.prompts += 1;
        let number = self.prompts;
        let line = self.write(Verb::Ask, format!("download {}", quoted(name)), "downloading");
        self.saving.push(Saving { id, name: name.to_string(), prompt: number, line: Some(line), waiters: Vec::new() });
        out.push(Effect::Download { id, go: true });
        let text = format!("downloading {}; nyx web wait p{number} says where it is saved", quoted(name));
        // One that is to lead to something in the page still has to.
        let expects = self.job.as_ref().is_some_and(|job| job.expects.is_some() && !matches!(job.act, Act::Open { .. }));
        if step && !expects { self.finish(format!("ok  {text}"), out) } else { self.news(text) }
    }

    /// The agent hears of `text` with its next reply.
    fn news(&mut self, text: String) {
        if self.news.len() >= TOLD {
            self.news.pop_front();
        }
        self.news.push_back(text);
    }

    /// What a page says or asks in a dialog of `kind` while an agent drives
    /// one where nobody is asked: it is answered with Cancel at once, and the
    /// agent hears what it said. False when the person is to answer.
    pub fn dismisses(&mut self, kind: Dialog, says: &str) -> bool {
        if !self.free() || !matches!(self.driver, Driver::Agent(_)) || kind == Dialog::Leave {
            return false;
        }
        let says: String = tidy(says).chars().take(MOST_DIALOG).collect();
        self.write(Verb::Ask, quoted(&says), if kind == Dialog::Alert { "closed" } else { "answered Cancel" });
        if !self.theirs {
            self.news(match kind {
                Dialog::Alert => format!("the page said {}", quoted(&says)),
                _ => format!("the page asked {}, and was answered Cancel", quoted(&says)),
            });
        }
        true
    }

    /// The same for a file that no agent led to. `free`: it needs no click
    /// when it is the page's first.
    fn sends(&mut self, id: u64, name: &str, from: &str, clicked: bool, free: bool, now: Instant) -> Option<Vec<Effect>> {
        if clicked || (self.sent == 0 && free) {
            self.sent = self.sent.max(1);
            return None;
        }
        if self.free() {
            let mut out = vec![Effect::Download { id, go: false }];
            self.notify(&format!("The page sent {} by itself, so it was not saved", quoted(name)), &mut out);
            return Some(self.settle(out, now));
        }
        if self.sent >= MOST_FILES {
            let mut out = vec![Effect::Download { id, go: false }];
            if self.notice.as_deref() != Some(NO_MORE_FILES) {
                self.notice = Some(NO_MORE_FILES.into());
                out.push(Effect::Redraw);
            }
            return Some(self.settle(out, now));
        }
        self.sent += 1;
        self.prompts += 1;
        let prompt = Prompt { id: self.prompts, ask: Ask::Download { name: name.to_string(), host: from.to_string(), by_page: true } };
        self.wants.push_back(Want { id, what: Wanted::Send, prompt, host: from.to_string(), line: None, seen: None, waiters: Vec::new() });
        Some(self.settle(vec![Effect::Redraw], now))
    }

    /// Download `id` is over: where the file is, or why it is not.
    pub fn downloaded(&mut self, id: u64, result: Result<&Path, &str>, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        self.offered.take_if(|o| o.0 == id);
        self.clicks.retain(|&c| c != id);
        if let Some(want) = self.wants.iter().position(|w| w.id == id).and_then(|at| self.wants.remove(at)) {
            // It broke off before the person answered.
            let text = format!("error  the file was not downloaded: {}", tidy(result.err().unwrap_or_default()));
            self.outcome(want.prompt.id, &text);
            reply(&mut out, &want.waiters, &text);
            out.push(Effect::Redraw);
        }
        let over = if self.asked.as_ref().is_some_and(|a| matches!(a.held, Act::Download { id: d, .. } if d == id)) {
            // It broke off before the person answered.
            self.asked.take().map(|a| (a.held.did(false), a.prompt.id, Some(a.line), a.waiters))
        } else if let Some(at) = self.saving.iter().position(|s| s.id == id) {
            let s = self.saving.remove(at);
            Some((Act::Download { id, name: s.name }.did(result.is_ok()), s.prompt, s.line, s.waiters))
        } else {
            None
        };
        if let Some((did, prompt, line, waiters)) = over {
            let text = match result {
                Ok(path) => format!("ok  saved {}", path.display()),
                Err(why) => format!("error  the file was not downloaded: {}", tidy(why)),
            };
            if let Some(line) = line {
                self.note(line, if result.is_ok() { "saved" } else { "failed" });
                self.last = did;
            }
            if line.is_some() && self.job.is_none() && !matches!(self.driver, Driver::Paused(_)) {
                self.now.clear();
            }
            self.outcome(prompt, &text);
            reply(&mut out, &waiters, &text);
            out.push(Effect::Redraw);
        }
        self.settle(out, now)
    }

    /// The page of `host` asks to use `kind`, with the number `id`. The
    /// person is asked, whoever drives; an agent's step goes on meanwhile.
    pub fn permission(&mut self, id: u64, host: String, kind: Permission, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        let what = match kind {
            Permission::Camera => "use your camera",
            Permission::Microphone => "use your microphone",
            Permission::CameraAndMicrophone => "use your camera and microphone",
            Permission::Location => "know where you are",
            Permission::Notifications => "",
        };
        if self.free() {
            let why = if what.is_empty() { "show notifications" } else { what };
            out.push(Effect::Permit { id, host, kind, allow: false, keep: false });
            self.news(format!("the page wanted to {why}, which no page may here"));
            return self.settle(out, now);
        }
        // Nothing shows notifications, and nobody can judge a page without
        // a host.
        if what.is_empty() || host.is_empty() || self.wants.len() >= MOST_WANTS || self.unwanted.iter().any(|(h, k)| *h == host && *k == kind) {
            out.push(Effect::Permit { id, host, kind, allow: false, keep: false });
            return out;
        }
        self.prompts += 1;
        let prompt = Prompt { id: self.prompts, ask: Ask::Permission { host: host.clone(), what } };
        let line = matches!(self.driver, Driver::Agent(_)).then(|| self.write(Verb::Ask, what.to_string(), "waiting for you"));
        self.wants.push_back(Want { id, what: Wanted::Use(kind), prompt, host, line, seen: None, waiters: Vec::new() });
        out.push(Effect::Redraw);
        self.settle(out, now)
    }

    /// What the page asked with the number `id` needs no answer any more.
    pub fn withdrawn(&mut self, id: u64) -> Vec<Effect> {
        let Some(at) = self.wants.iter().position(|w| w.id == id) else { return Vec::new() };
        let mut out = vec![Effect::Redraw];
        if let Some(want) = self.wants.remove(at) {
            if let Some(line) = want.line {
                self.note(line, "page left");
            }
            self.outcome(want.prompt.id, PAGE_WENT);
            reply(&mut out, &want.waiters, PAGE_WENT);
        }
        out
    }

    /// The page shows a dialog that says `text`, and runs nothing until the
    /// person answers; `None`: it goes on. A step under way ends with that,
    /// as the page cannot answer it.
    pub fn dialog(&mut self, text: Option<&str>, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        let text = text.map(|t| tidy(t).chars().take(MOST_DIALOG).collect::<String>());
        if text == self.dialog {
            return out;
        }
        self.dialog = text;
        out.push(Effect::Redraw);
        if let (Some(says), Some(job)) = (self.waits_in_dialog(), &self.job) {
            match (&job.act, job.stage) {
                (Act::HandBack, _) => self.handed(&mut out),
                (Act::Open { .. } | Act::Back | Act::Forward | Act::Reload, _) => self.finish(format!("loading  {says}"), &mut out),
                (_, Stage::Press(_) | Stage::Fill(_) | Stage::Load { .. } | Stage::Settle { .. } | Stage::Expect | Stage::Ago(_)) => {
                    // What it was to lead to is not known to be there.
                    let text = if job.expects.is_some() { format!("error  {says}\nnote  the step itself was done: {}", job.act.did(true)) } else { format!("ok  {says}") };
                    self.finish(text, &mut out);
                }
                (act, _) => {
                    let text = format!("error  {says}; {}", act.cut(false));
                    self.finish(text, &mut out);
                }
            }
        }
        self.settle(out, now)
    }

    /// The page wants a new window. While an agent drives it opens in this
    /// pane instead, asked first as any navigation. Else it is a tab, one for
    /// each click of the person: WebKit lets a page open any number from one.
    /// `asked`: the person clicked a link for a tab.
    pub fn new_window(&mut self, url: &str, asked: bool, now: Instant) -> Window {
        let made = made_by(url);
        // What a page made itself is only its own, and is gone with it: it
        // opens in place of the page, which going back shows again.
        let own = made.is_some() && made == made_by(self.here()).or_else(|| host(self.here()));
        if !matches!(self.driver, Driver::Agent(_)) {
            if is_blob(url) && !own {
                let mut out = Vec::new();
                self.notify(NOT_ITS_OWN, &mut out);
                return Window::Here(self.settle(out, now));
            }
            if host(url).is_none() && !own {
                // An empty window for a script to fill: nothing to show.
                return Window::Here(Vec::new());
            }
            // After a while it is from a click or a key NyX was not told of.
            if !asked && self.window.is_some_and(|at| now.saturating_duration_since(at) <= CLICK) {
                let mut out = Vec::new();
                self.notify(ONE_WINDOW, &mut out);
                return Window::Here(self.settle(out, now));
            }
            if own {
                self.window = Some(now);
                let mut out = Vec::new();
                self.show_made(url, &mut out);
                return Window::Here(self.settle(out, now));
            }
            let opener = Opener { clicked: asked || self.clicked(now), sent: self.sent };
            self.unclick();
            self.window = Some(now);
            return Window::Tab(opener);
        }
        if is_blob(url) {
            // One of a frame, or of a page the agent is not shown, is none of
            // the agent's.
            let opens = own && !self.theirs && self.asked.is_none() && made.is_some_and(|site| self.reachable(&site));
            let mut out = Vec::new();
            if opens {
                self.show_made(url, &mut out);
            }
            return Window::Here(self.settle(out, now));
        }
        if !self.may_open(url) {
            return Window::Here(self.blocked(url.to_string(), now));
        }
        let mut out = Vec::new();
        if self.asked.is_none() {
            self.load(url, &mut out);
        }
        Window::Here(self.settle(out, now))
    }

    /// Whether `url` may open without asking: for whoever drives now, the
    /// person or an agent.
    pub fn may_open(&self, url: &str) -> bool {
        !matches!(self.driver, Driver::Agent(_)) || host(url).is_some_and(|to| self.reachable(&to))
    }
}
