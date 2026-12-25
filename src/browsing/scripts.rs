use super::*;

impl Page {
    /// The page answered the script with this tag.
    pub fn evaluated(&mut self, tag: u64, result: Result<String, String>, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        let mut snapshot = None;
        if let Some(at) = self.numbering.iter().position(|&t| t == tag) {
            self.numbering.remove(at);
            let parsed = result.clone().and_then(|json| pagescript::parse_snapshot(&json));
            // Also when nobody wants the answer any more: these numbers are
            // on the page.
            let next = result.as_deref().ok().and_then(pagescript::parse_next);
            self.next = self.next.max(next.unwrap_or(0));
            snapshot = Some(parsed);
        }
        if let Some(pause) = self.pause.as_mut().filter(|p| p.asked.contains(&tag)) {
            pause.asked.retain(|&t| t != tag);
            pause.look = now + LOOK;
            if self.edited(result) {
                out.push(Effect::Redraw);
            }
            return self.settle(out, now);
        }
        if self.pointing.asked(tag) {
            self.pointed(tag, result, &mut out);
            return self.settle(out, now);
        }
        let Some(stage) = self.job.as_ref().map(|job| job.stage) else { return self.settle(out, now) };
        if let Some(job) = self.job.as_mut().filter(|job| job.press == Some(tag) || matches!(stage, Stage::Press(t) | Stage::Fill(t) if t == tag)) {
            job.noted = result.as_deref().ok().and_then(pagescript::parse_note);
        }
        match stage {
            Stage::Aim { .. } if self.watching.is_some_and(|w| w.tag == tag) => match result.and_then(|json| pagescript::parse_aimed(&json)) {
                Ok(Found::Yes(true)) => self.met(false, now, &mut out),
                Ok(Found::Yes(false)) => self.watching = Some(Watching { tag, runs: true }),
                Ok(Found::Stale) => self.stale(&mut out),
                Err(e) => self.finish(no_answer(&e), &mut out),
            },
            Stage::Seek { tag: Some(t), at, until } if t == tag => self.sought(result.and_then(|json| pagescript::parse_sought(&json)), (at, until), now, &mut out),
            Stage::Missed(t) if t == tag => match result.and_then(|json| pagescript::parse_done(&json)) {
                // It could just then.
                Ok(Found::Yes(())) => self.aimed(now, &mut out),
                Ok(Found::Stale) => self.stale(&mut out),
                Err(e) => self.finish(no_answer(&e), &mut out),
            },
            Stage::Ago(t) if t == tag => self.unsettled(result.ok().and_then(|json| pagescript::parse_ago(&json)), now, &mut out),
            Stage::Describe(t) if t == tag => match result.and_then(|json| pagescript::parse_target(&json)) {
                Ok(Found::Yes(target)) => self.described(target, now, &mut out),
                Ok(Found::Stale) => self.stale(&mut out),
                Err(e) => self.finish(no_answer(&e), &mut out),
            },
            Stage::Press(t) if t == tag => match result.map(|json| (pagescript::parse_done(&json), (pagescript::parse_focus(&json), pagescript::parse_on(&json)))) {
                Ok((Ok(Found::Yes(())), (focus, on))) => {
                    if let Some(job) = &mut self.job {
                        job.focus = focus;
                        // Only what it turned it to: a page may do so later.
                        let turned = on.filter(|_| on != job.on || job.kind == Some(ElementKind::Radio));
                        if let Some(record) = job.record.as_mut().filter(|r| r.step.element.is_some() && job.act.turns()) {
                            record.step.on = turned.or(record.step.on);
                        }
                    }
                    self.pressed(None, now);
                }
                Ok((Ok(Found::Stale), _)) => self.stale(&mut out),
                // Refused, with the reason.
                Ok((Err(e), _)) => self.finish(no_answer(&e), &mut out),
                // A page that is already leaving cannot answer.
                Err(e) => self.pressed(Some(e), now),
            },
            // The load ended first, and may have had nothing to do with it.
            Stage::Load { .. } | Stage::Settle { .. } | Stage::Expect if self.job.as_ref().is_some_and(|job| job.press == Some(tag)) => {
                if let Some(job) = &mut self.job {
                    job.press = None;
                }
                match result.map(|json| pagescript::parse_done(&json)) {
                    Ok(Ok(Found::Stale)) => self.stale(&mut out),
                    Ok(Err(e)) => self.finish(no_answer(&e), &mut out),
                    _ => {}
                }
            }
            Stage::Fill(t) if t == tag => match result.map(|json| pagescript::parse_done(&json)) {
                // It may be on its way to another page, as a click is.
                Ok(Ok(Found::Yes(()))) => self.pressed(None, now),
                Ok(Ok(Found::Stale)) => self.stale(&mut out),
                Ok(Err(e)) => self.finish(no_answer(&e), &mut out),
                Err(e) => self.pressed(Some(e), now),
            },
            // The page went back to the person's meanwhile: it may be that one's.
            Stage::Text(t) | Stage::Number(t) | Stage::Look(t) | Stage::Where(t) if t == tag && self.theirs => self.finish(NOT_YOURS.into(), &mut out),
            Stage::Text(t) if t == tag => match result.and_then(|json| pagescript::parse_read(&json)) {
                Ok(Found::Yes(text)) => self.finish(format!("ok\n{text}"), &mut out),
                Ok(Found::Stale) => self.stale(&mut out),
                Err(e) => self.finish(no_answer(&e), &mut out),
            },
            Stage::Number(t) if t == tag => match snapshot {
                Some(Ok(s)) => self.numbered(s, now, &mut out),
                Some(Err(e)) => self.unnumbered(&e, now, &mut out),
                None => {}
            },
            Stage::Changes(t) if t == tag => {
                self.edited(result);
                self.handed(&mut out);
            }
            Stage::Scroll(t) if t == tag => match result.and_then(|json| pagescript::parse_rolled(&json)) {
                // Once it stands it is to come to rest, as after a click: some
                // pages load more when they are scrolled (see `tick`).
                Ok(Found::Yes(rolled)) if rolled.ms > 0 => {
                    self.seen_as(rolled.seen.as_deref(), false);
                    let ms = Duration::from_millis(rolled.ms.into());
                    self.stage(Stage::Load { quiet: Some(now + ms) }, now);
                    if let Some(job) = &mut self.job {
                        job.rest.rolls = true;
                    }
                }
                // It was at the end already, where a page may be loading more.
                Ok(Found::Yes(rolled))
                    if matches!(rolled.edge, Some(Edge::Bottom | Edge::All)) && self.job.as_ref().is_some_and(|job| !job.rest.stands) =>
                {
                    self.seen_as(rolled.seen.as_deref(), false);
                    self.settles(now);
                }
                Ok(Found::Yes(rolled)) => {
                    // Of the answer after that nothing is known, nor needed.
                    if rolled.seen.is_some() {
                        self.seen_as(rolled.seen.as_deref(), false);
                    }
                    let mut edge = rolled.edge;
                    if matches!(edge, Some(Edge::Bottom | Edge::All))
                        && let Some(job) = &mut self.job
                    {
                        let own = job.rest.own(&self.state.fetching.loads);
                        let (more, got) = (!own.open.is_empty(), rolled.other && own.ended.is_some());
                        if more && job.rest.note.is_none() && job.expects.is_none() {
                            // It asked for more this very moment.
                            job.rest.stands = false;
                            self.settles(now);
                            return self.settle(out, now);
                        }
                        // Not the end of a list that still gets more, nor of one
                        // that got some just now: the next scroll tells.
                        edge = edge.filter(|_| !more && !got);
                    }
                    self.finish(format!("ok  {}{}", self.name(), edge_note(edge)), &mut out);
                }
                Ok(Found::Stale) => self.stale(&mut out),
                Err(e) => self.finish(no_answer(&e), &mut out),
            },
            // A picture is taken all the same of a page that cannot tell.
            Stage::Look(t) if t == tag => match result.and_then(|json| pagescript::parse_look(&json)) {
                Ok(Found::Yes(look)) => self.shoot(Ok(look), now, &mut out),
                Ok(Found::Stale) => self.stale(&mut out),
                Err(e) => self.shoot(Err(e), now, &mut out),
            },
            Stage::Where(t) if t == tag => {
                let look = result.and_then(|json| pagescript::parse_look(&json));
                self.moves(if let Ok(Found::Yes(look)) = look { Some(look) } else { None }, &mut out);
            }
            Stage::Watch | Stage::Expect if self.watching.is_some_and(|w| w.tag == tag) => match result.map(|json| pagescript::parse_holds(&json)) {
                Ok(Ok(true)) => self.met(false, now, &mut out),
                Ok(Ok(false)) => self.watching = Some(Watching { tag, runs: true }),
                Ok(Err(e)) if self.ready || !self.state.loading => self.finish(no_answer(&e), &mut out),
                // The page is not far enough for the script, or on its way
                // out: more is heard of it.
                Ok(Err(_)) | Err(_) => {}
            },
            Stage::Settle { cap } if self.watching.is_some_and(|w| w.tag == tag) => match result.and_then(|json| pagescript::parse_holds(&json)) {
                Ok(true) => self.met(false, now, &mut out),
                Ok(false) => {
                    self.watching = Some(Watching { tag, runs: true });
                    // It can be at work for a while with what the step did: only
                    // now it had the time to ask for more.
                    if let Some(job) = &mut self.job
                        && !std::mem::replace(&mut job.rest.runs, true)
                    {
                        job.rest.landed = Some(now);
                    }
                }
                // Nothing tells: a moment has to do.
                Err(_) => {
                    self.watching = None;
                    if let Some(job) = &mut self.job {
                        job.stage = Stage::Load { quiet: Some((now + SOON).min(cap)) };
                    }
                }
            },
            _ => {}
        }
        self.settle(out, now)
    }

    /// The tag of `script`, sent to the page.
    pub(super) fn eval(&mut self, script: String, out: &mut Vec<Effect>) -> u64 {
        self.tag += 1;
        out.push(Effect::Eval { tag: self.tag, script, gesture: false });
        self.tag
    }

    /// The tag of `script`, a click or a key (see `lands`), sent to the page:
    /// one like the person's, or a link to a new window would do nothing.
    pub(super) fn press(&mut self, script: String, out: &mut Vec<Effect>) -> u64 {
        self.tag += 1;
        out.push(Effect::Acts);
        out.push(Effect::Eval { tag: self.tag, script, gesture: true });
        self.tag
    }

    /// The tag of typing `text` into element `id`, sent to the page.
    pub(super) fn fill(&mut self, id: u32, text: &str, password: bool, out: &mut Vec<Effect>) -> u64 {
        out.push(Effect::Acts);
        // `true` and the like are no words of anybody's.
        let words = !matches!(self.job.as_ref().and_then(|job| job.kind), Some(ElementKind::Check | ElementKind::Radio));
        if words && !self.typed.iter().any(|(was, secret, _)| was == text && *secret == password) {
            if self.typed.len() >= TYPED {
                self.typed.pop_front();
            }
            self.typed.push_back((text.to_string(), password, self.recorded));
        }
        self.eval(pagescript::fill(id, text, password), out)
    }

    /// All that was typed, by its place among the steps that are recorded.
    pub(super) fn typed(&self) -> Vec<Typed> {
        let gone = self.recorded - self.records.len() as u64;
        self.typed.iter().map(|(value, secret, at)| Typed { value: value.clone(), secret: *secret, at: at.checked_sub(gone).map(|at| at as usize) }).collect()
    }

    /// Asks the page for its elements, numbered on from this pane's last.
    /// The agent has yet to be given the text of the page that is there. The
    /// numbers go on: one of the page before is none of this one.
    pub(super) fn forget_text(&mut self) {
        self.reading = None;
        self.known = None;
        self.before = None;
        self.pictured = Pictured::default();
        self.pictured_before = None;
        self.recognised = webocr::Known::default();
    }

    /// The reply to `ticket` was never taken: what it said is not known.
    pub fn unheard(&mut self, ticket: u64) -> Vec<Effect> {
        if let Some((_, known, number)) = self.before.take_if(|before| before.0 == ticket) {
            self.known = known;
            self.texts.held = number;
        }
        if let Some((_, pictured, number)) = self.pictured_before.take_if(|before| before.0 == ticket) {
            self.pictured = pictured;
            self.shots.held = number;
        }
        Vec::new()
    }

    /// The step under way, which reads the page, gives `given` of its text
    /// `now`.
    pub(super) fn knows(&mut self, now: &str, given: &[Given], gives: Gives) {
        let Some(&ticket) = self.job.as_ref().and_then(|job| job.tickets.first()) else { return };
        let before = self.known.clone();
        if gives == Gives::Anew {
            self.known = None;
        }
        let start = gives != Gives::Part;
        match &mut self.known {
            Some(known) => known.learn(now, given, start),
            None if start => self.known = Some(Known::new(now, given)),
            // Some lines are not the text of the page.
            None => {}
        }
        let number = self.texts.held;
        // What it holds already is no other text for being given again.
        if self.known != before {
            self.texts.go_on();
        }
        self.before = Some((ticket, before, number));
    }

    pub(super) fn number(&mut self, out: &mut Vec<Effect>) -> u64 {
        self.numbers(pagescript::snapshot(self.next), out)
    }

    /// Runs `script`, which gives numbers to elements.
    pub(super) fn numbers(&mut self, script: String, out: &mut Vec<Effect>) -> u64 {
        let tag = self.eval(script, out);
        self.numbering.push(tag);
        tag
    }

    /// Asks the page what the person edited; it may number what they did.
    pub(super) fn changes(&mut self, out: &mut Vec<Effect>) -> u64 {
        let tag = self.eval(pagescript::changes(), out);
        self.numbering.push(tag);
        tag
    }
}
