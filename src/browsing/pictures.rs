use super::*;
use crate::webpictures::From;
use crate::webview::browser::{NO_PICTURE, Taken};

/// Whether `act` is a picture of what is in view as it is drawn. It is taken
/// and written also of a page that cannot say how it stands, and of one that
/// came in place of the one it was asked of.
fn plain(act: &Act) -> bool {
    matches!(act, Act::Shot(_, order) if *order == Order::default())
}

impl Page {
    /// Takes the picture, now that it is known what is in it, or has the web
    /// view watch for a change.
    pub(super) fn shoot(&mut self, look: Result<Look, String>, now: Instant, out: &mut Vec<Effect>) {
        let document = self.document;
        let Some(job) = &mut self.job else { return };
        match look {
            Ok(look) => job.look = look,
            Err(_) if plain(&job.act) => {}
            Err(e) => return self.finish(no_answer(&e), out),
        }
        job.document = document;
        if matches!(job.act, Act::Until(_)) {
            let from = self.pictured.from(&job.look);
            match self.needs_bare().filter(|_| from.is_none()) {
                None => self.watches_view(from, now, out),
                Some(true) => self.takes_picture(now, out),
                Some(false) => {
                    let script = self.bare(pagescript::look(None));
                    let tag = self.eval(script, out);
                    self.stage(Stage::Look(tag), now);
                }
            }
            return;
        }
        self.takes_picture(now, out);
    }

    /// Has the web view watch for a change of what is in view since `from`.
    fn watches_view(&mut self, from: Option<From>, now: Instant, out: &mut Vec<Effect>) {
        let cover = self.covered_by();
        self.tag += 1;
        let tag = self.tag;
        let Some(job) = &mut self.job else { return };
        let wait = Wait { from, width: job.look.width, cover };
        job.stage = Stage::Moves(tag);
        job.until = job.by.max(now + ONE_LOOK);
        self.looks_on = Some(tag);
        out.push(Effect::Watch { tag, wait });
    }

    /// Asks the page what the picture that `order` tells will show.
    pub(super) fn looks_at(&mut self, Order { of, marks }: Order, now: Instant, out: &mut Vec<Effect>) {
        let next = marks.then_some(self.next);
        let script = match of {
            Of::Element(id) => pagescript::look_at(next, Some(id), false),
            _ => pagescript::look(next),
        };
        let script = self.bare(script);
        let tag = if marks { self.numbers(script, out) } else { self.eval(script, out) };
        self.stage(Stage::Look(tag), now);
    }

    fn takes_picture(&mut self, now: Instant, out: &mut Vec<Effect>) {
        self.tag += 1;
        out.push(Effect::Shot { tag: self.tag });
        self.stage(Stage::Shoot(self.tag), now);
    }

    /// The picture with this tag was taken: what was asked for is to be made of
    /// it, unless it is no longer wanted or may show the person's page.
    pub fn shot(&mut self, tag: u64, taken: Option<Taken>, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.job.as_ref().is_some_and(|job| job.stage == Stage::Shoot(tag)) {
            self.taken_picture(taken, now, &mut out);
        }
        self.settle(out, now)
    }

    fn taken_picture(&mut self, taken: Option<Taken>, now: Instant, out: &mut Vec<Effect>) {
        let Some(job) = &self.job else { return };
        if self.theirs {
            return self.finish(NOT_YOURS.into(), out);
        }
        let Some(taken) = taken else { return self.finish(no_answer(NO_PICTURE), out) };
        if matches!(job.act, Act::Until(_)) {
            let other = job.document != self.document;
            self.watches_view(Some(From::Taken(taken)), now, out);
            if let Some(job) = self.job.as_mut().filter(|_| other) {
                // That is a change already.
                job.moved = Some(Moved { parts: Vec::new(), most: true, known: nyx_sight::Image::default() });
            }
            return;
        }
        let task = match &job.act {
            act if job.document != self.document && !plain(act) => return self.finish(OTHER_PAGE.into(), out),
            Act::Shot(_, order) => {
                // One that has another picture gets all that is in view.
                let of = if self.other_picture(order.of).is_some() { Of::Small } else { order.of };
                Task::Picture(Order { of, ..*order }, order.marks.then(|| webmarks::marks(&job.look)))
            }
            Act::Recognise(_) => Task::Read(self.recognised.clone()),
            _ => return,
        };
        let (look, given) = (job.look.clone(), self.pictured.clone());
        let motion = self.job.as_mut().and_then(|job| job.motion.take());
        let work = Work { task, taken, look, given, motion };
        self.tag += 1;
        out.push(Effect::Make { tag: self.tag, work: Box::new(work) });
        self.stage(Stage::Make(self.tag), now);
    }

    /// The step under way gives the agent the page as `given` says.
    fn pictures(&mut self, given: Pictured) {
        let Some(&ticket) = self.job.as_ref().and_then(|job| job.tickets.first()) else { return };
        let number = self.shots.held;
        // What a wait saw is no picture it was given.
        if given.view != self.pictured.view {
            self.shots.go_on();
        }
        self.pictured_before = Some((ticket, std::mem::replace(&mut self.pictured, given), number));
    }

    /// The work with this tag is done. `write` puts a picture in the file it is
    /// for, and says whether it could. Not called when it is no longer wanted
    /// or may show the person's page.
    pub fn made(&mut self, tag: u64, made: Made, mut write: impl FnMut(&Path, &[u8]) -> bool, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        let Some(job) = self.job.as_ref().filter(|job| job.stage == Stage::Make(tag)) else { return self.settle(out, now) };
        let (act, look, same) = (job.act.clone(), job.look.clone(), job.document == self.document);
        let made = match made {
            Made::More(motion, gap) if !self.theirs && same => {
                if let Some(job) = &mut self.job {
                    job.motion = Some(motion);
                }
                self.stage(Stage::Again(now + gap), now);
                return self.settle(out, now);
            }
            made => made,
        };
        let text = if self.theirs {
            NOT_YOURS.into()
        } else if !same && !plain(&act) {
            OTHER_PAGE.into()
        } else {
            match (made, &act) {
                (Made::Failed(why), _) => no_answer(&why),
                (Made::Text { lines, unknown }, Act::Recognise(id)) => recognised(&lines, &unknown, *id, look.part.as_ref().is_some_and(|p| p.cut)),
                (Made::Nothing { given, moves }, _) => {
                    self.pictures(given);
                    let but = if moves.is_empty() { "" } else { " but for that" };
                    format!("ok  nothing changed since picture {}{}\nnote  no file was written: what is in view looks as in the last picture of it{but}", self.shots.held, moves_note(&moves))
                }
                (Made::Pictures { list, why, given, moves }, Act::Shot(file, order)) => {
                    let failed = list.iter().enumerate().map(|(n, p)| (webpictures::file(file, n), p)).find(|(file, p)| !write(file, &p.png));
                    if let Some((file, _)) = failed {
                        format!("error  could not write {}", file.display())
                    } else {
                        let (other, since) = (self.other_picture(order.of), self.shots.held);
                        let why = other.as_deref().or(why);
                        // Of another page it says nothing of this one.
                        if same {
                            self.pictures(given);
                        }
                        let number = if matches!(order.of, Of::Changes(_)) && why.is_none() { format!(" since picture {since}, now picture {}", self.shots.held) } else { self.picture_number() };
                        given_note(file, *order, &list, why, &look, &number) + &moves_note(&moves)
                    }
                }
                _ => "error  the picture could not be made".into(),
            }
        };
        self.finish(text, &mut out);
        self.settle(out, now)
    }

    /// What is in view changed and came to rest, as the web view was to watch
    /// for with this tag.
    pub fn moved(&mut self, tag: u64, moved: Moved, now: Instant) -> Vec<Effect> {
        if self.looks_on == Some(tag) {
            self.looks_on = None;
            if let Some(job) = self.job.as_mut().filter(|job| job.stage == Stage::Moves(tag)) {
                job.moved = Some(moved);
            }
        }
        self.settle(Vec::new(), now)
    }

    /// A change that was waited for is told once the page it belongs to is
    /// there; what is watched for in vain is not watched any more.
    pub(super) fn looks_on(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let waits = self.job.as_ref().is_some_and(|job| matches!(job.stage, Stage::Moves(_)));
        if !waits && self.looks_on.take().is_some() {
            out.push(Effect::Unwatch);
        }
        if waits && !self.state.loading && !self.state.leaving && self.job.as_ref().is_some_and(|job| job.moved.is_some()) {
            let tag = self.numbers(pagescript::look(Some(self.next)), out);
            self.stage(Stage::Where(tag), now);
        }
    }

    /// Ends a wait for a change with where it is. `look`: what is there now.
    pub(super) fn moves(&mut self, look: Option<Look>, out: &mut Vec<Effect>) {
        let document = self.document;
        let Some(job) = &mut self.job else { return };
        let Some(moved) = job.moved.take() else { return };
        // Another page came meanwhile, or it was scrolled.
        let stands = job.document == document && look.as_ref().is_none_or(|look| Seat::of(look) == Seat::of(&job.look));
        let text = if moved.most || !stands {
            "ok  what is in view changed, most of it, and is at rest".to_string()
        } else {
            let things = look.as_ref().map_or(&[][..], |look| &look.things);
            let places: Vec<String> = moved.parts.iter().map(|part| place(part, things)).collect();
            format!("ok  what is in view changed and is at rest, {}\n{}", count(places.len(), "place"), places.join("\n"))
        };
        let seat = look.as_ref().and_then(Seat::of).filter(|_| stands);
        // Of a page that stands elsewhere now the next wait knows nothing.
        let waited = seat.map(|seat| (Arc::new(moved.known), seat));
        self.pictures(Pictured { view: self.pictured.view.clone(), waited });
        self.finish(text, out);
    }
}
