use super::mouse::{End, told};
use super::*;
use crate::pagescript::mouse as script;

impl Page {
    /// What the script with this tag waits for is so now. `idle`: nothing at
    /// all in the page changed since the last click or key.
    pub fn holds(&mut self, tag: u64, idle: bool, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.watching.is_some_and(|w| w.tag == tag) {
            self.met(idle, now, &mut out);
        }
        self.settle(out, now)
    }

    /// The page is as the step under way waits for it to be.
    pub(super) fn met(&mut self, idle: bool, now: Instant, out: &mut Vec<Effect>) {
        // The script told, and looks no more.
        self.watching = None;
        let real = self.free();
        let loads = &self.state.fetching.loads;
        let Some(job) = &mut self.job else { return };
        match (&job.act, job.stage) {
            (_, Stage::Aim { .. }) => self.aimed(now, out),
            // The whole page is meant, whoever started what it loads.
            (Act::Until(until), _) => {
                let busy = |l: &Load| l.ended.is_none_or(|at| now < at + REST);
                if *until != Until::Quiet || !loads.iter().any(busy) {
                    let text = until.met();
                    self.finish(text, out);
                }
            }
            (_, Stage::Settle { .. }) => {
                job.rest.quiets.push(now);
                let own = job.rest.own(loads);
                // A page at rest may only wait for its server, or not have
                // shown what it got: then it is watched on.
                if !own.open.is_empty() || own.ended.is_some_and(|at| now < at + SOON) {
                    return;
                }
                // It may still ask for something. What came is what it asked for.
                if job.rest.typed && !own.any && !job.came && job.rest.landed.is_some_and(|at| now < at + TYPED_ON) {
                    return;
                }
                let nothing = idle && !own.any && !job.came && job.gave.is_none() && job.focus.is_none() && job.from == self.state.url;
                if job.expects.is_some() {
                    return self.expects(now);
                }
                // What is drawn, turned on or typed into changes no element.
                // Nothing is known of what the person allowed.
                let tells = match &job.act {
                    Act::Click { at: Some(At { what: Some(_), .. }), .. } => false,
                    _ if job.inside => false,
                    _ if job.rest.typed => true,
                    Act::Hover(end) | Act::Drag { from: end, .. } => !end.bare(),
                    Act::Click { .. } | Act::Press { key: Key::Return | Key::Space, .. } => {
                        matches!(job.kind, Some(ElementKind::Button | ElementKind::Link | ElementKind::Other))
                    }
                    _ => false,
                };
                if nothing && tells {
                    let what = if job.rest.typed { "nothing else" } else { "nothing" };
                    // Only a real mouse shows what a style alone would.
                    let styles = if matches!(job.act, Act::Hover(_)) && !real { "; what the page shows by a style alone opens only in Chrome, with nyx web open --chrome" } else { "" };
                    job.rest.note = Some(format!("{what} on the page changed yet, and {} started no load{styles}", job.act.noun()));
                }
                self.loaded(now, out);
            }
            _ => self.loaded(now, out),
        }
    }

    /// The step under way did what it does, and its page is there: it is
    /// answered once that is at rest, or as the command expects it to be.
    pub(super) fn settles(&mut self, now: Instant) {
        let Some(job) = &mut self.job else { return };
        // What is there before the page went back is not what is meant. What is
        // to go may only come first.
        let there = job.came || !matches!(job.act, Act::Back | Act::Forward);
        let text = there && matches!(job.expects, Some(Until::Text(_)));
        // The document of a page may still come after the text (see `ready`).
        if !text || !job.came {
            job.rest.landed.get_or_insert(now);
        }
        if text {
            return self.expects(now);
        }
        job.rest.note = None;
        // Always enough to see a page at rest, as one that was about to go on
        // to another and did not.
        let least = (now + 2 * SOON).min(job.by.max(now));
        let cap = self.cap(now).max(least);
        if let Some(job) = &mut self.job {
            job.stage = Stage::Settle { cap };
            job.until = job.until.max(cap);
        }
    }

    /// The step under way landed: the page is to be as the command says.
    pub(super) fn expects(&mut self, now: Instant) {
        let Some(job) = &mut self.job else { return };
        if job.stage == Stage::Expect {
            return;
        }
        self.watching = None;
        job.stage = Stage::Expect;
        job.until = job.until.max(job.by);
        // Long after a step, what the page sends or opens is its own doing, as
        // it is after one that ended.
        job.its.get_or_insert(now + LATE);
    }

    /// The step begins to land now.
    pub(super) fn lands(&mut self, now: Instant) {
        let loaded = self.state.loading;
        if let Some(job) = &mut self.job {
            job.files = job.act.files().filter(|f| f.to.is_some()).cloned();
            job.rest = Rest { loaded, from: Some(now), ..Rest::default() };
            job.from.clone_from(&self.state.url);
        }
    }

    /// The step can land on its element: what that would do is asked first, or
    /// it lands, when the person allowed it.
    pub(super) fn aimed(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let Some(job) = &self.job else { return };
        if job.allowed.is_some() {
            return self.lands_allowed(now, out);
        }
        let tag = match job.act {
            Act::Press { key, id, .. } => {
                let tag = self.eval(pagescript::describe_key(id, key, self.next), out);
                self.numbering.push(tag);
                tag
            }
            Act::Click { id, at: Some(At { x, y, .. }), .. } => self.eval(pagescript::describe_again(id, x, y), out),
            Act::Click { id, .. } | Act::Type { id, .. } | Act::Hover(End { id: Some(id), .. }) => self.eval(pagescript::describe(id), out),
            Act::Drag { ref from, ref to } => {
                let script = script::describe_drag(from.told(), &told(to), self.next);
                self.numbers(script, out)
            }
            _ => return,
        };
        self.stage(Stage::Describe(tag), now);
    }

    /// What the person allowed lands now: from here on it may lead where they
    /// saw that it does.
    fn lands_allowed(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let Some(allowed) = self.job.as_mut().and_then(|job| job.allowed.take()) else { return };
        self.once = allowed.to;
        self.lands(now);
        let Some(job) = &mut self.job else { return };
        job.sends = allowed.sends;
        let act = job.act.clone();
        // Not described again: the script compares the form with what it said
        // when the person was asked.
        if let Act::Type { id, text, password, .. } = act {
            let tag = self.fill(id, &text, password, out);
            self.stage(Stage::Fill(tag), now);
        } else if let Some(script) = lands(&act) {
            let tag = self.press(script, out);
            self.stage(Stage::Press(tag), now);
        }
    }

    /// Until when the step under way waits for its page to come to rest, as
    /// far as is known by now: for as long as its loads get on, and then for
    /// what the page makes of them.
    fn cap(&self, now: Instant) -> Instant {
        let Some(job) = &self.job else { return now };
        let landed = job.rest.shows.or(job.rest.landed).unwrap_or(now);
        let own = job.rest.own(&self.state.fetching.loads);
        let each = if own.open.is_empty() {
            own.ended.map_or(landed, |at| at.max(landed)) + CHANGING
        } else {
            own.moved.map_or(landed, |at| at.max(landed)) + LOADS
        };
        // Not when the command would not wait for that.
        each.min(landed + IN_ALL).min(job.by.max(now))
    }

    /// The page took in what was typed, or a key that starts nothing. It may
    /// go somewhere all the same.
    pub(super) fn took(&mut self, now: Instant) {
        let Some(job) = &mut self.job else { return };
        if job.act.starts(job.kind) || job.expects.is_some() || job.came {
            return self.settles(now);
        }
        // Only a reply that shows the page has to wait for what comes of it.
        if job.act.types() && self.reads.iter().any(|(t, _)| job.tickets.contains(t)) {
            job.rest.typed = true;
            return self.settles(now);
        }
        job.rest.landed = Some(now);
        job.stage = Stage::Load { quiet: Some(now + FRAMES) };
    }

    /// Time is up for the page: it is asked when it last changed, to say so.
    fn gives_up(&mut self, now: Instant, out: &mut Vec<Effect>) {
        self.watching = None;
        let tag = self.eval(pagescript::end_wait(), out);
        if let Some(job) = &mut self.job {
            job.stage = Stage::Ago(tag);
            job.until = now + SAYS;
        }
    }

    /// The step under way is answered though its page did not come to rest, or
    /// is not as the command expects it, with what is known of why. `ago`: when
    /// the page last changed.
    pub(super) fn unsettled(&mut self, ago: Option<Duration>, now: Instant, out: &mut Vec<Effect>) {
        // A page on its way is no page that changes.
        let loads = self.state.leaving || (self.state.loading && !self.ready);
        let Some(job) = &mut self.job else { return };
        let own = job.rest.own(&self.state.fetching.loads);
        let mut why = Vec::new();
        if !own.open.is_empty() {
            why.push(open_loads(&own.open, &format!("{} started", job.act.noun())));
        }
        if let Some(ago) = ago {
            why.push(format!("the page changed {} ms ago", ago.as_millis()));
        }
        let since = job.rest.landed.or(job.rest.from).unwrap_or(job.start);
        let after = now.saturating_duration_since(since);
        let Some(until) = &job.expects else {
            if why.is_empty() {
                why.push(if loads { "the page still loads" } else { "the page is still changing" }.into());
            }
            job.rest.note = Some(not_settled(after, &why));
            job.rest.changing = own.open.is_empty() && !loads;
            return self.loaded(now, out);
        };
        let mut text = until.missed(loads);
        if job.came || !matches!(job.act, Act::Open { .. } | Act::Back | Act::Forward | Act::Reload) {
            text.push_str(&format!("\nnote  the step itself was done: {}", job.act.did(true)));
        }
        if !why.is_empty() {
            text.push_str(&format!("\nnote  {}", not_settled(after, &why)));
        }
        self.finish(text, out);
    }

    /// Whether the step under way only waits for the page, or is over but for
    /// that.
    pub(super) fn waits(&self) -> bool {
        self.job.as_ref().is_some_and(|job| matches!(job.stage, Stage::Watch | Stage::Moves(_)) || (job.stage == Stage::Expect && job.late))
    }

    /// The script that watches the page that is there for the step under way,
    /// as wait `n`; `None` when it is not to be watched now. A page that is
    /// being left is not what is waited for, one that is not all there lacks
    /// nothing yet, and one that loads is not quiet.
    fn watches(&self, n: u64) -> Option<String> {
        let job = self.job.as_ref().filter(|_| !self.state.leaving)?;
        let loading = self.state.loading;
        match (&job.act, job.stage) {
            (Act::Until(until), Stage::Watch) => {
                let there = match until {
                    Until::Text(_) => true,
                    Until::Gone(_) => self.ready || !loading,
                    Until::Quiet => !loading,
                    Until::Changed => false,
                };
                there.then(|| until.script(n))
            }
            // The room the question took from the page may not be back yet, and
            // the point is another one until it is.
            (Act::Click { id, at: Some(At { x, y, size: Some(size), .. }), .. }, Stage::Aim { .. }) => Some(pagescript::aim_at(n, *id, (*x, *y), *size)),
            (Act::Drag { from, to }, Stage::Aim { .. }) => Some(script::aim_drag(n, from.told(), &told(to))),
            (act, Stage::Aim { .. }) => act.aim().map(|id| pagescript::aim(n, id, matches!(act, Act::Click { .. } | Act::Hover(_)))),
            (_, Stage::Expect) => {
                let until = job.expects.as_ref()?;
                (matches!(until, Until::Text(_)) || self.ready || !loading).then(|| until.script(n))
            }
            // Pictures may still load.
            (act, Stage::Settle { .. }) if !loading || self.ready || job.rest.loaded => {
                // An address opened may still lead on to another.
                let fresh = job.came && !matches!(act, Act::Open { .. }) && job.rest.quiets.is_empty();
                Some(pagescript::rest(n, SOON, fresh))
            }
            _ => None,
        }
    }

    /// Puts the script that waits in the page, or takes it out of it.
    pub(super) fn watch(&mut self, out: &mut Vec<Effect>) {
        let tag = self.tag + 1;
        match (self.watches(tag), self.watching) {
            (Some(script), None) => {
                self.watching = Some(Watching { tag, runs: false });
                self.eval(script, out);
            }
            (None, Some(_)) => {
                self.watching = None;
                self.eval(pagescript::end_wait(), out);
            }
            _ => {}
        }
    }

    /// Time passed: pages that settled, loads that take too long.
    pub fn tick(&mut self, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.dialog.is_none()
            && let Some(job) = self.job.as_mut().filter(|job| job.stage == Stage::Expect)
            && job.its.is_some_and(|at| at <= now)
        {
            job.its = None;
            job.late = true;
            job.sends = None;
            self.once = None;
        }
        if let Some(job) = &self.job {
            let (stage, late) = (job.stage, job.until <= now);
            match stage {
                _ if job.gives_up().is_some_and(|at| at <= now) => self.gives_up(now, &mut out),
                Stage::Aim { until } if until <= now => {
                    self.watching = None;
                    let tag = self.eval(pagescript::missed(), &mut out);
                    self.stage(Stage::Missed(tag), now);
                }
                Stage::Seek { tag: None, at, until } if at <= now => self.seek(until, now, &mut out),
                // It may stand elsewhere by now.
                Stage::Again(at) if at <= now => {
                    if let Act::Shot(_, order) = job.act {
                        self.looks_at(order, now, &mut out);
                    }
                }
                Stage::Ago(_) if late => self.unsettled(None, now, &mut out),
                Stage::Load { quiet: Some(at) } if at <= now => {
                    if matches!(job.act, Act::Open { .. }) && !job.arrived {
                        // Stopped, or answered with nothing to show: what is
                        // there is the page before.
                        self.coming = None;
                        self.finish("error  the page did not load".into(), &mut out);
                    } else if self.job.as_mut().is_some_and(|job| std::mem::take(&mut job.rest.rolls)) {
                        self.settles(now);
                    } else if self.job.as_ref().is_some_and(|job| job.expects.is_some()) {
                        self.expects(now);
                    } else {
                        self.loaded(now, &mut out);
                    }
                }
                Stage::Changes(_) if late => self.handed(&mut out),
                Stage::Watch if late => {
                    if let Act::Until(until) = &job.act {
                        let open: Vec<&Load> = self.state.fetching.loads.iter().filter(|l| *until == Until::Quiet && l.ended.is_none()).collect();
                        let mut text = until.missed(self.watches(0).is_none() || !open.is_empty());
                        if !open.is_empty() {
                            text.push_str(&format!("\nnote  {}", open_loads(&open, "of the page")));
                        }
                        self.finish(text, &mut out);
                    }
                }
                Stage::Moves(_) if late => {
                    // It did, though not all of the page is there.
                    if job.moved.is_some() {
                        self.moves(None, &mut out);
                    } else {
                        self.finish(Until::Changed.missed(self.state.loading), &mut out);
                    }
                }
                Stage::Settle { cap } if cap <= now => {
                    // What it waits for may have come nearer since.
                    let cap = self.cap(now);
                    if cap <= now {
                        self.gives_up(now, &mut out);
                    } else if let Some(job) = &mut self.job {
                        job.stage = Stage::Settle { cap };
                        job.until = job.until.max(cap);
                    }
                }
                Stage::Load { .. } if late => self.finish(format!("loading  still loading after {} s", job.patience.as_secs()), &mut out),
                _ if late => {
                    // It may be held by the mouse still.
                    if matches!((&job.act, stage), (Act::Drag { .. }, Stage::Press(_))) {
                        self.stops(&mut out);
                    }
                    self.finish("error  the page did not answer".into(), &mut out);
                }
                _ => {}
            }
        }
        if self.looks().is_some_and(|at| at <= now) {
            let tag = self.changes(&mut out);
            // Asking ends the watch.
            self.eval(pagescript::watch(), &mut out);
            if let Some(pause) = &mut self.pause {
                pause.asked.push(tag);
            }
        }
        self.settle(out, now)
    }

    /// When `tick` next has something to do.
    pub fn wake(&self) -> Option<Instant> {
        let job = self.job.as_ref().map(|job| {
            let at = match job.stage {
                Stage::Load { quiet: Some(at) } | Stage::Settle { cap: at } | Stage::Aim { until: at } | Stage::Seek { tag: None, at, .. } | Stage::Again(at) => at.min(job.until),
                Stage::Expect if self.dialog.is_none() => job.its.map_or(job.until, |at| at.min(job.until)),
                _ => job.until,
            };
            job.gives_up().map_or(at, |by| at.min(by))
        });
        job.into_iter().chain(self.looks()).chain(self.late.as_ref().and_then(|l| l.until)).min()
    }
}
