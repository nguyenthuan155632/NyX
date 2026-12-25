use super::mouse::{End, goes, no_keys, told};
use super::*;
use crate::pagescript::mouse as script;
use crate::pagescript::mouse::{Goal, How};

impl Page {
    /// Ends every call: starts what waits in line if it can, and brings the
    /// guard and the status up to date. The guard goes first, before what it
    /// must stop.
    pub(super) fn settle(&mut self, mut out: Vec<Effect>, now: Instant) -> Vec<Effect> {
        self.late.take_if(|late| late.until.is_some_and(|at| at <= now));
        // It led back to the person's page, of which nothing is told.
        if self.theirs && self.job.as_ref().is_some_and(|job| job.stage == Stage::Expect && !matches!(job.act, Act::Open { .. })) {
            self.finish(NOT_YOURS.into(), &mut out);
        }
        while self.job.is_none() && !matches!(self.driver, Driver::Paused(_)) {
            // Of the step that ended: the next may wait for something else.
            self.watch(&mut out);
            // Allowed for the step that ended, not for the next.
            self.once = None;
            if let Some(url) = self.wanted.take()
                && self.asked.is_none()
            {
                self.ask_site(None, url, &mut out);
                if let Some(asked) = &mut self.asked {
                    asked.unasked = true;
                }
            }
            if self.asked.is_none()
                && let Some((id, name, from)) = self.offered.take()
            {
                self.ask_download(id, name, from, true, &mut out);
            }
            let Some((ticket, name, act, patience, by, expects)) = self.queue.pop_front() else { break };
            // Set only for the reading that comes right after its step.
            let told = self.result.take();
            if let Some(asked) = &self.asked {
                // The prompt is not about this step.
                let text = self.asks(&asked.prompt, asked.unasked);
                reply(&mut out, &[ticket], &told.map_or_else(|| format!("{text}\n{NOT_DONE}"), |told| with_page(&told, &text)));
            } else {
                self.result = told;
                self.start(ticket, name, act, (patience, by, expects), now, &mut out);
            }
        }
        if self.job.is_none() && self.queue.is_empty() {
            self.reads.clear();
        }
        self.looks_on(now, &mut out);
        self.unveils(&mut out);
        self.watch(&mut out);
        if self.job.is_none() {
            self.once = None;
        }
        self.end_plain_waits(&mut out);
        let held = self.dialog.is_some();
        if let Some(late) = &mut self.late {
            late.until = if held { None } else { late.until.or(Some(now + LATE)) };
        }
        if held && let Some(its) = self.job.as_mut().and_then(|job| job.its.as_mut()) {
            *its = now + LATE;
        }
        let guard = (matches!(self.driver, Driver::Agent(_)) && !self.free()).then(|| {
            let mut hosts: Vec<String> = LOOPBACK.iter().map(|h| h.to_string()).collect();
            for host in self.home.iter().chain(&self.once).cloned().chain(self.late_host()).chain(self.shared.hosts.list()) {
                if !hosts.contains(&host) {
                    hosts.push(host);
                }
            }
            hosts
        });
        // Never given twice: the view forgets it once a form went there.
        let form = self.job.as_ref().and_then(|job| job.sends.clone()).or(self.late.as_ref().and_then(|late| late.form.clone()));
        if form != self.form {
            self.form.clone_from(&form);
            out.insert(0, Effect::Form(form));
        }
        if guard != self.guard {
            self.guard.clone_from(&guard);
            out.insert(0, Effect::Guard(guard));
        }
        self.status = self.status_text();
        // One redraw is enough.
        if out.contains(&Effect::Redraw) {
            out.retain(|e| *e != Effect::Redraw);
            out.push(Effect::Redraw);
        }
        out
    }

    pub(super) fn status_text(&self) -> String {
        if let Some(Job { act: Act::Click { href: Some(href), .. } | Act::Press { href: Some(href), .. }, stage: Stage::Press(_), .. }) = &self.job {
            return href.clone();
        }
        match &self.shown {
            Shown::Failed { url, failure } => match failure {
                Failure::HostNotFound => "Host not found".into(),
                Failure::Offline => "Offline".into(),
                Failure::Refused => match local_port(url) {
                    Some(port) => format!("Nothing on port {port}"),
                    None => "Connection refused".into(),
                },
                Failure::Certificate(_) => "Certificate error".into(),
                Failure::Other(_) => "Not loaded".into(),
            },
            _ if self.state.loading => "Loading".into(),
            Shown::Page => self.notice.clone().unwrap_or_else(|| "Loaded".into()),
            Shown::Blank => String::new(),
        }
    }

    /// Starts a command of the agent `name`, which drives from now on.
    /// It is waited for as long as the first of `most` and had better be
    /// answered by the second, or once the page is like the third.
    fn start(&mut self, ticket: u64, name: String, mut act: Act, most: (Duration, Instant, Option<Until>), now: Instant, out: &mut Vec<Effect>) {
        let (patience, by, expects) = most;
        if self.driver == Driver::Person {
            self.records.clear();
            self.theirs = self.shown != Shown::Blank;
            self.floor = None;
            self.driven = Some(now);
        }
        self.driver = Driver::Agent(name);
        self.resumed = None;
        self.notice = None;
        if !matches!(act, Act::Read(_) | Act::Show(_) | Act::Part(_) | Act::Until(_) | Act::Shot(..) | Act::Recognise(_) | Act::Point(_)) {
            self.late = None;
        }
        out.push(Effect::Redraw);
        if let Act::Open { url, .. } = &mut act {
            self.forget_text();
            self.calm();
            *url = address(url, &self.shared.search);
            self.anew(url);
        }
        let line = self.write(act.verb(), act.subject(), "now");
        self.now = act.doing();
        // Its stage is replaced below, by the one the act starts with.
        let mut job = Job::new(act.clone(), vec![ticket], now, patience, by);
        job.line = Some(line);
        job.told = self.result.take();
        job.expects = expects;
        job.rest.loaded = self.state.loading;
        self.job = Some(job);
        // One that failed to open for it can be tried again, and says why.
        let own = self.own_failure() && !matches!(act, Act::Back | Act::Forward);
        if self.theirs && !own && !matches!(act, Act::Open { .. }) {
            return self.finish(NOT_YOURS.into(), out);
        }
        if matches!(
            act,
            Act::Read(_) | Act::Show(_) | Act::Part(_) | Act::Until(_) | Act::Click { .. } | Act::Type { .. } | Act::Press { .. } | Act::Shot(..) | Act::Recognise(_) | Act::ClickAt { .. } | Act::Hover(_) | Act::Drag { .. } | Act::Scroll { .. } | Act::Point(_) | Act::Seek { .. }
        ) {
            // Who only looks sees that it did not.
            let acts = !matches!(act, Act::Read(_) | Act::Show(_) | Act::Part(_) | Act::Until(_) | Act::Shot(..) | Act::Recognise(_));
            let undone = |text: String| if acts { format!("{text}\n{NOT_DONE}") } else { text };
            // The page under an error page is not the one the agent asked for.
            match &self.shown {
                Shown::Failed { url, failure } => return self.finish(undone(failure_reply(url, failure)), out),
                Shown::Blank => return self.finish(undone("error  no page is open".into()), out),
                // An address was opened but never got here.
                Shown::Page if self.state.url.is_empty() => return self.finish(undone("error  no page is open".into()), out),
                Shown::Page => {}
            }
            if let Some(says) = self.waits_in_dialog() {
                return self.finish(undone(format!("error  {says}")), out);
            }
        }
        if let Act::Seek { order, .. } = act {
            if let Some(job) = &mut self.job {
                job.flow = Some(Box::new(Flowing { step: order.step, looks: order.looks, first: None, found: None, lacks: String::new() }));
            }
            return self.seek((now + SEEKS).min(by.max(now + SEEK)), now, out);
        }
        self.begins(act, by, now, out);
    }

    /// The step `act` begins, now that it may.
    fn begins(&mut self, act: Act, by: Instant, now: Instant, out: &mut Vec<Effect>) {
        let page = self.here().to_string();
        if let Some(job) = &mut self.job
            && !job.flow.as_ref().is_some_and(|f| f.looks)
        {
            job.record = act.record().map(Box::new);
            if let Some(record) = &mut job.record {
                let seconds = by.saturating_duration_since(job.start).as_secs().clamp(1, webflow::MOST_SECONDS);
                let kept = job.expects.as_ref().and_then(|until| until.kept(Some(seconds)));
                record.step.until = kept.or(record.step.until.take().map(|w| webflow::Wait { seconds: Some(seconds), ..w }));
                record.step.page = (record.step.does != Does::Open).then_some(page);
                if let Some(flow) = &job.flow {
                    (record.step.value, record.step.files) = (flow.step.value.clone(), flow.step.files.clone());
                }
            }
        }
        match act {
            Act::Open { url, .. } => {
                let Some(to) = host(&url) else {
                    return self.finish("error  only http and https addresses open here".into(), out);
                };
                if !std::mem::replace(&mut self.opened, true) {
                    self.home = Some(to.clone());
                }
                if !self.allowed(&to) {
                    return self.ask_site(None, url, out);
                }
                let same = self.same_page(&url);
                self.coming = Some(to);
                self.load(&url, out);
                if let Some(job) = &mut self.job {
                    job.arrived = same;
                }
                if same {
                    self.settles(now);
                }
            }
            Act::Click { .. } | Act::Type { .. } | Act::Press { .. } | Act::ClickAt { .. } | Act::Hover(_) | Act::Drag { .. } | Act::Scroll { .. } | Act::Point(_) if self.goes_on() => self.finish(GOES_ON.into(), out),
            Act::ClickAt { x, y, .. } | Act::Hover(End { id: None, at: Some(At { x, y, .. }), .. }) => {
                let tag = self.eval(pagescript::describe_at(x, y, self.next), out);
                self.numbering.push(tag);
                self.stage(Stage::Describe(tag), now);
            }
            Act::Scroll { way, screens, id } => {
                self.eval(pagescript::mark(id.as_slice(), &format!("Scroll {}", way.name()), LANDS.as_millis() as u32), out);
                // As a key that scrolls: the page can do something about it.
                out.push(Effect::Acts);
                // What the scroll before this one asked for is more of the
                // same list.
                let owed = match &self.after {
                    Some(after) => after.rest.own(&self.state.fetching.loads).open.iter().map(|l| l.id).collect(),
                    None => Vec::new(),
                };
                if let Some(job) = &mut self.job {
                    job.rest.owed = owed;
                }
                let tag = self.eval(pagescript::roll(id, way, screens), out);
                self.stage(Stage::Scroll(tag), now);
            }
            // The script for it is sent as this call ends.
            Act::Click { .. } | Act::Hover(_) | Act::Drag { .. } | Act::Type { .. } | Act::Press { id: Some(_), .. } => self.stage(Stage::Aim { until: (now + AIMS).min(by.max(now)) }, now),
            // What has the focus is where a person's key goes, seen or not.
            Act::Press { key, id, .. } => {
                let tag = self.eval(pagescript::describe_key(id, key, self.next), out);
                self.numbering.push(tag);
                self.stage(Stage::Describe(tag), now);
            }
            Act::Part(n) if self.reading.is_none() => {
                self.finish(format!("stale-ref  there is no part {n}: the page that is there was not read from its start yet; run nyx web read"), out);
            }
            Act::Part(n) if self.reading.as_ref().is_some_and(|r| n > r.parts()) => {
                let parts = self.reading.as_ref().map_or(0, Reading::parts);
                self.finish(format!("error  there is no part {n}: the page has {}", count(parts, "part")), out);
            }
            Act::Read(ref ids) if !ids.is_empty() => {
                self.eval(pagescript::mark(ids, &format!("Reading {}", list(ids)), 1500), out);
                let tag = self.eval(pagescript::read(ids), out);
                self.stage(Stage::Text(tag), now);
            }
            Act::Read(_) | Act::Show(_) | Act::Part(_) => {
                self.eval(pagescript::mark(&[], "Reading", LANDS.as_millis() as u32), out);
                let main = match act {
                    Act::Part(_) => self.reading.as_ref().is_some_and(|r| r.main),
                    act => matches!(act, Act::Show(Show::Main)),
                };
                let tag = if main { self.numbers(pagescript::snapshot_main(self.next), out) } else { self.number(out) };
                self.stage(Stage::Number(tag), now);
            }
            Act::Until(Until::Changed) => {
                let tag = self.eval(pagescript::look(None), out);
                self.stage(Stage::Look(tag), now);
            }
            // The script for it is sent as this call ends.
            Act::Until(_) => {
                self.stage(Stage::Watch, now);
                if let Some(job) = &mut self.job {
                    job.until = by.max(now + ONE_LOOK);
                }
            }
            Act::Back if self.covered() => {
                self.shown = Shown::Page;
                if self.job.as_ref().is_some_and(|job| job.expects.is_some()) { self.expects(now) } else { self.loaded(now, out) }
            }
            // Behind the agent's first page are the person's.
            Act::Back if !self.state.can_back || self.floor.is_some_and(|floor| self.state.behind <= floor) => self.finish("error  there is no page before this one".into(), out),
            Act::Forward if !self.state.can_forward => self.finish("error  there is no page after this one".into(), out),
            Act::Back | Act::Forward => {
                out.push(if matches!(act, Act::Back) { Effect::Back } else { Effect::Forward });
                self.settles(now);
            }
            Act::Reload if self.shown == Shown::Blank => self.finish("error  no page is open".into(), out),
            Act::Reload => self.load_again(out),
            Act::Point(point) => self.points(&point, now, out),
            Act::Shot(_, order) => self.looks_at(order, now, out),
            Act::Recognise(id) => {
                let script = self.bare(pagescript::look_at(None, id, true));
                let tag = self.eval(script, out);
                self.stage(Stage::Look(tag), now);
            }
            // Only `hand_back` starts the one, a prompt holds the other, and the
            // last became another step.
            Act::HandBack | Act::Download { .. } | Act::Seek { .. } => {}
        }
    }

    /// Looks for the element of the step of a flow under way, or gives up once
    /// that took `until` then. A step without one only needs its page.
    pub(super) fn seek(&mut self, until: Instant, now: Instant, out: &mut Vec<Effect>) {
        let comes = self.state.leaving || (self.state.loading && !self.ready);
        let here = self.here().to_string();
        let Some(job) = &mut self.job else { return };
        let Some(flow) = &mut job.flow else { return };
        let there = !comes && flow.step.page.as_deref().is_none_or(|page| webflow::is_at(page, &here));
        if there && now < until {
            let Some(element) = flow.wants() else { return self.finds_it(None, now, out) };
            let script = pagescript::seek(self.next, element);
            let tag = self.numbers(script, out);
            return self.stage(Stage::Seek { tag: Some(tag), at: now, until }, now);
        }
        // One that loads is waited for as long as any.
        if now < until || (comes && now < job.by) {
            let until = if comes { until.max(now + 2 * SEEK) } else { until };
            job.stage = Stage::Seek { tag: None, at: now + SEEK, until };
            job.until = until + LOADS;
            return;
        }
        let text = if comes {
            format!("{NOTHING}the page is still loading")
        } else if !there {
            let place = flow.step.page.as_deref().map(webflow::told).unwrap_or_default();
            let (nothing, what) = if flow.looks { ("error  ", "the flow is to end on") } else { (NOTHING, "this step is for") };
            format!("{nothing}the page is {} at {}, and {what} {place}", self.name(), webflow::told(&here))
        } else {
            format!("{NOTHING}{}", flow.lacks)
        };
        self.finish(text, out);
    }

    /// The page told what there is of the element that is looked for since
    /// `at`.
    pub(super) fn sought(&mut self, sought: Result<webfit::Sought, String>, (at, until): (Instant, Instant), now: Instant, out: &mut Vec<Effect>) {
        let Some(job) = &mut self.job else { return };
        let Some(flow) = job.flow.as_deref_mut() else { return };
        let Some(want) = flow.wants().cloned() else { return };
        let (want, Flowing { step, first, found, lacks, .. }) = (&want, flow);
        let (one, why) = match &sought {
            Ok(sought) => match webfit::choose(want, sought) {
                Ok(at) => (sought.found[at].number, String::new()),
                Err(not) => (None, not_it(want, &not, sought)),
            },
            Err(e) => (None, tidy(e)),
        };
        // One that was not there at first may be the first of several that
        // come: it has to be the only one a moment later as well.
        let sure = lacks.is_empty() || *found == one;
        *found = one;
        if let Some(id) = one.filter(|_| sure) {
            if step.to.is_none() || first.is_some() {
                return self.finds_it(Some(id), now, out);
            }
            // Now for what it is dragged to.
            (*first, *found, *lacks) = (Some(id), None, String::new());
            job.stage = Stage::Seek { tag: None, at: now, until: until.max(now + SEEK) };
            job.until = until + LOADS;
            return;
        }
        if !why.is_empty() {
            *lacks = why;
        }
        job.stage = Stage::Seek { tag: None, at: at.max(now) + SEEK, until };
        job.until = until + LOADS;
    }

    /// The step of a flow becomes the step it is, on element `id`.
    fn finds_it(&mut self, id: Option<u32>, now: Instant, out: &mut Vec<Effect>) {
        let Some(job) = &mut self.job else { return };
        let Act::Seek { order, files } = &job.act else { return };
        let (id, to) = match job.flow.as_ref().and_then(|flow| flow.first) {
            Some(first) => (Some(first), id),
            None => (id, None),
        };
        let Some(act) = Act::found(order, files, id, to) else {
            let text = format!("ok  {}", self.name());
            return self.finish(text, out);
        };
        job.act = act.clone();
        let (by, line) = (job.by, job.line);
        self.now = act.doing();
        if let Some(line) = line {
            self.rewrite(line, act.subject());
        }
        self.begins(act, by, now, out);
    }

    /// The step under way acts on what is `seen`. `inside`: in a page inside
    /// this one, where it cannot be found again.
    pub(super) fn seen_as(&mut self, seen: Option<&webfit::Seen>, inside: bool) {
        let Some(record) = self.job.as_mut().and_then(|job| job.record.as_mut()) else { return };
        let needs = !matches!(record.step.does, Does::Press | Does::Scroll) || seen.is_some();
        match kept(seen, inside) {
            Ok(element) => record.step.element = Some(element),
            Err(why) if needs => record.problem = Some(why),
            Err(_) => {}
        }
    }

    /// The same for what it is dragged to.
    fn seen_to(&mut self, to: &Target) {
        let Some(record) = self.job.as_mut().and_then(|job| job.record.as_mut()) else { return };
        match kept(to.seen.as_deref(), to.inside) {
            Ok(element) => record.step.to = Some(element),
            Err(why) => drop(record.problem.get_or_insert(format!("of what it is dragged to: {why}"))),
        }
    }

    /// Keeps `record`, a step that was done. `cut`: what it waited for did not
    /// come.
    pub(super) fn recorded(&mut self, record: Option<Box<Recorded>>, cut: bool) {
        let Some(mut record) = record.map(|r| *r).filter(|_| !self.theirs) else { return };
        if cut && record.step.does == Does::Wait {
            return;
        }
        if cut {
            record.step.until = None;
        }
        record.cut = cut;
        record.after_person = std::mem::take(&mut self.handled);
        record.step.leads = Some(self.here().to_string());
        if self.records.len() >= RECORDS {
            self.records.pop_front();
        }
        self.records.push_back(record);
        self.recorded += 1;
    }

    /// Whether the page an agent was told of before it was all there is on
    /// its way to another: nothing is to be done in it any more.
    fn goes_on(&self) -> bool {
        self.early && self.state.leaving
    }

    /// The step under way goes on with `stage`, given up when nothing comes
    /// of it `from` then on.
    pub(super) fn stage(&mut self, stage: Stage, from: Instant) {
        if let Some(job) = &mut self.job {
            job.stage = stage;
            job.until = from + job.patience;
        }
    }

    /// What acting on the element would do is known: ask the person, or act.
    pub(super) fn described(&mut self, mut target: Target, now: Instant, out: &mut Vec<Effect>) {
        if self.goes_on() {
            return self.finish(GOES_ON.into(), out);
        }
        let Some(job) = &mut self.job else { return };
        let label = tidy(&target.name);
        let line = job.line;
        (job.kind, job.on, job.inside) = (Some(target.kind), target.on, target.inside);
        if let Act::ClickAt { x, y, files, how } = &mut job.act {
            let Some(id) = target.id else { return self.finish("error  there is nothing to click there".into(), out) };
            // A click on that element from here on, with all that is asked of one.
            let at = Some(At { x: *x, y: *y, what: target.what.clone(), size: target.size });
            job.act = Act::Click { id, name: String::new(), href: None, at, files: files.take(), how: std::mem::take(how) };
        }
        // These follow no link and send no form, whatever they are done to.
        if matches!(&job.act, Act::Hover(_) | Act::Drag { .. }) || matches!(&job.act, Act::Click { how, .. } if how.right) {
            (target.href, target.submit) = (None, None);
        }
        if target.inside || target.to.as_ref().is_some_and(|to| to.inside) {
            out.push(Effect::ActsInside);
        }
        match &mut job.act {
            Act::Click { name, href, .. } => {
                name.clone_from(&label);
                href.clone_from(&target.href);
            }
            Act::Hover(end) => end.is(&target),
            Act::Drag { from, to } => {
                from.is(&target);
                if let (Goal::To(end), Some(target)) = (to, &target.to) {
                    end.is(target);
                }
            }
            Act::Type { name, password, .. } => {
                name.clone_from(&label);
                *password = target.password;
            }
            Act::Press { id, name, href, password, .. } => {
                *id = target.id;
                name.clone_from(&label);
                href.clone_from(&target.href);
                *password = target.password;
            }
            _ => return,
        }
        let act = job.act.clone();
        if let Some(line) = line {
            self.rewrite(line, act.subject());
        }
        self.now = act.doing();
        out.push(Effect::Redraw);
        if let Some(why) = self.job.as_ref().and_then(|job| job.flow.as_ref()).and_then(|flow| differs(&flow.step, &target)) {
            return self.finish(format!("{NOTHING}{why}"), out);
        }
        self.seen_as(target.seen.as_deref(), target.inside);
        if let Some(to) = &target.to {
            self.seen_to(to);
        }
        if let Some(record) = self.job.as_mut().and_then(|job| job.record.as_mut()) {
            record.step.submits = target.submit.as_ref().map(goes_to);
        }
        // A step of a flow that is to turn something on leaves it on.
        let wants = self.job.as_ref().and_then(|job| job.flow.as_ref()).and_then(|flow| flow.step.on);
        if let Some(on) = wants.filter(|_| wants == target.on) {
            let is = match (target.kind, on) {
                (ElementKind::Other, true) => "open",
                (ElementKind::Other, false) => "closed",
                (_, true) => "on",
                (_, false) => "off",
            };
            let Some(job) = &mut self.job else { return };
            job.noted = Some(format!("{} is {is} already, so it was not pressed", target.id.or(act.aim()).map_or(quoted(&label), |id| named(id, &label))));
            if let Some(record) = &mut job.record {
                record.step.on = wants;
            }
            if job.expects.is_some() {
                self.lands(now);
                return self.expects(now);
            }
            return self.finish(format!("ok  {}", self.name()), out);
        }
        match act {
            Act::Type { id, text, .. } => {
                if target.submit.is_some() {
                    return self.finish(format!("error  e{id} submits a form; click it instead"), out);
                }
                if target.password && !self.free() {
                    let host = host(self.here()).unwrap_or_default();
                    return self.ask(Ask::Password { id, name: label, key: None, chars: text.chars().count(), host }, None, out);
                }
                self.eval(pagescript::mark(&[id], &format!("Type e{id}"), LANDS.as_millis() as u32), out);
                self.lands(now);
                let tag = self.fill(id, &text, target.password, out);
                self.stage(Stage::Fill(tag), now);
            }
            Act::Hover(ref end) => self.lands_now(end.id.as_slice(), &format!("Hover {}", end.short()), &act, now, out),
            Act::Drag { ref from, ref to } => {
                let label = format!("Drag {} {}", from.short(), goes(to, End::short));
                self.eval(script::mark_drag(from.told(), &told(to), &label, LANDS.as_millis() as u32), out);
                self.lands_by_script(&act, now, out);
            }
            Act::Click { id, ref how, .. } if no_keys(id, &target, how).is_some() => {
                self.finish(no_keys(id, &target, how).unwrap_or_default(), out);
            }
            Act::Click { id, ref at, ref files, ref how, .. } => {
                if let Some(files) = files {
                    if let Some(to) = target.href.as_deref().and_then(host).filter(|to| !self.reachable(to)) {
                        return self.finish(format!("error  {} leads to {to}, which has to be opened without --file", clicks(id, at.as_ref())), out);
                    }
                    if self.free() {
                        let to = host(self.here());
                        if let Some(Job { act: Act::Click { files: Some(files), .. }, .. }) = &mut self.job {
                            files.to = to;
                        }
                    } else if files.to.is_none() {
                        if target.submit.is_some() {
                            // Asked about next: it may not be sent meanwhile.
                            out.push(Effect::Acts);
                        }
                        let host = host(self.here()).unwrap_or_default();
                        let at = at.as_ref().filter(|at| at.what.is_some()).map(|at| clicks(id, Some(at)));
                        return self.ask(Ask::Files { id, name: label, at, files: files.paths.clone(), host }, None, out);
                    }
                }
                // What the browser will not send needs nobody's word; a page that
                // sends it by itself still does (see `Page::kept`).
                if let Some(submit) = target.submit.filter(|_| !self.free() && !target.held) {
                    // The page may not send by itself what is asked about.
                    out.push(Effect::Acts);
                    return self.ask(Ask::Submit { id, name: label, key: None, submit }, None, out);
                }
                if let Some(href) = target.href
                    && host(&href).is_some_and(|to| !self.reachable(&to))
                {
                    return self.ask_site(Some((id, label)), href, out);
                }
                let verb = match how {
                    How { right: true, .. } => "Right-click",
                    How { double: true, .. } => "Double-click",
                    _ => "Click",
                };
                self.lands_now(&[id], &format!("{verb} {}{}", clicks(id, at.as_ref()), how.with()), &act, now, out);
            }
            Act::Press { key, id, .. } => {
                // The page itself holds no form, no password and no link.
                if let Some(id) = id.filter(|_| !self.free()) {
                    if let Some(submit) = target.submit.filter(|_| !target.held) {
                        out.push(Effect::Acts);
                        return self.ask(Ask::Submit { id, name: label, key: Some(key), submit }, None, out);
                    }
                    if target.password {
                        let host = host(self.here()).unwrap_or_default();
                        return self.ask(Ask::Password { id, name: label, key: Some(key), chars: 0, host }, None, out);
                    }
                    if let Some(href) = target.href
                        && host(&href).is_some_and(|to| !self.reachable(&to))
                    {
                        return self.ask_site(Some((id, label)), href, out);
                    }
                }
                self.lands_now(id.as_slice(), &format!("Press {}", key_in(key, id)), &act, now, out);
            }
            _ => {}
        }
    }

    /// Shows on the page what is done to `ids`, and does it at once: the
    /// mark stays a moment so the person sees where it went.
    fn lands_now(&mut self, ids: &[u32], label: &str, act: &Act, now: Instant, out: &mut Vec<Effect>) {
        self.eval(pagescript::mark(ids, label, LANDS.as_millis() as u32), out);
        self.lands_by_script(act, now, out);
    }

    fn lands_by_script(&mut self, act: &Act, now: Instant, out: &mut Vec<Effect>) {
        let Some(script) = lands(act) else { return };
        self.lands(now);
        let tag = if matches!(act, Act::Hover(_)) {
            // Nothing is pressed, so the page may not do what a click allows it.
            out.push(Effect::Acts);
            self.eval(script, out)
        } else {
            self.press(script, out)
        };
        self.stage(Stage::Press(tag), now);
    }

    /// The click or the key landed: the page settles. What the page still
    /// loaded before it is not waited for, only a page it leads to.
    pub(super) fn pressed(&mut self, error: Option<String>, now: Instant) {
        let came = self.job.as_ref().is_some_and(|job| job.came);
        let waits = self.state.leaving || (came && self.state.loading && !self.ready);
        if let Some(job) = &mut self.job {
            job.error = error.filter(|_| !waits && !came);
        }
        self.stage(Stage::Load { quiet: None }, now);
        if !waits {
            self.took(now);
        }
    }

    /// The page settled after a step.
    pub(super) fn loaded(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let Some(job) = &mut self.job else { return };
        if let Some(e) = job.error.take() {
            return self.finish(no_answer(&e), out);
        }
        if matches!(job.act, Act::Type { .. }) {
            return self.finish("ok".into(), out);
        }
        // It led back to the person's page.
        if self.theirs && !matches!(job.act, Act::Open { .. }) {
            return self.finish(NOT_YOURS.into(), out);
        }
        if matches!(job.act, Act::Open { link: None, .. }) {
            let tag = self.number(out);
            return self.stage(Stage::Number(tag), now);
        }
        // Where it got is asked last: the page may have grown meanwhile.
        if matches!(job.act, Act::Scroll { .. }) {
            job.rest.stands = true;
            let tag = self.eval(pagescript::rolled(), out);
            return self.stage(Stage::Scroll(tag), now);
        }
        let clicked = job.act.pressed();
        let gave = job.gave.as_ref().map(|gave| format!(", {gave}")).unwrap_or_default();
        // On another page something else has it.
        let focus = job.focus.take().filter(|_| !job.arrived);
        if let (Act::Back | Act::Forward, Some(line)) = (&job.act, job.line) {
            let text = short(&self.state.url).to_string();
            self.rewrite(line, text);
        }
        let focus = focus.map(|(id, name)| format!(", the focus is on {}", named(id, &tidy(&name))));
        self.finish(format!("ok  {}{clicked}{gave}{}", self.name(), focus.unwrap_or_default()), out);
    }
}

impl Flowing {
    /// The element that is looked for now.
    fn wants(&self) -> Option<&webfit::Element> {
        if self.first.is_some() { self.step.to.as_ref() } else { self.step.element.as_ref() }
    }
}

/// What is `seen` as a flow keeps it, or why it cannot be found again.
fn kept(seen: Option<&webfit::Seen>, inside: bool) -> Result<webfit::Element, String> {
    match seen.map(webfit::Element::of) {
        Some(Err(why)) => Err(why),
        _ if inside => Err("it is in a page inside this one".into()),
        Some(Ok(element)) => Ok(element),
        None => Err("it is no element with a reference".into()),
    }
}
