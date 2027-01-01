//! Files read one after another, which are one step.

use super::super::{Item, Outcome, Step, StepKind, limits, refusal};
use super::{Conversation, Update, named, settle};
use crate::text::{capped, file_name, one_line};

/// One file of a step that reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Member {
    pub call: String,
    pub file: String,
    pub pending: bool,
    pub failed: bool,
    pub refused: bool,
    /// Of the first file of a step: the person said something before it, which is shown
    /// elsewhere. So it is no part of the step before it.
    pub apart: bool,
}

/// An item that became a part of an older one: older lines were put in front, or what stood
/// between the two was taken back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    /// Its id, and where it was among the items that were there.
    pub id: String,
    pub at: usize,
    /// The id of the one that it is a part of now.
    pub into: String,
    /// The id of the one that came after it.
    pub next: Option<String>,
}

impl Conversation {
    /// A step starts, or is there whole. One that reads a file joins the step
    /// before it when that reads too, whatever was noted between the two.
    pub(super) fn call(&mut self, mut step: Step, file: Option<String>) -> Update {
        if self.calls.contains_key(&step.id) {
            // The same line twice, as when a file is read again from its start.
            return Update::Changed(self.calls[&step.id]);
        }
        let mut refused = false;
        if let Some((mut outcome, place)) = self.orphans.remove(&step.id) {
            if outcome.detail {
                self.places.insert(step.id.clone(), place);
            }
            refused = outcome.refused;
            let source = self.source(&step.id, step.kind == StepKind::Read);
            let pictures = named(std::mem::take(&mut outcome.pictures), source, file.as_deref());
            settle(&mut step, Outcome { pictures, ..outcome }, place);
        }
        let Some(file) = file.filter(|_| step.kind == StepKind::Read) else {
            self.calls.insert(step.id.clone(), self.items.len());
            return self.add(Item::Step(step));
        };
        let member = Member { call: step.id.clone(), file, pending: step.pending, failed: step.failed, refused, apart: false };
        let last = self.items.iter().rposition(|item| !item.is_note());
        if let Some(last) = last
            && let (Item::Step(before), Some(members)) = (&mut self.items[last], self.reads.get_mut(&last))
        {
            before.pictures.append(&mut step.pictures);
            members.push(member);
            self.calls.insert(step.id, last);
            self.read_again(last);
            return Update::Changed(last);
        }
        self.calls.insert(step.id.clone(), self.items.len());
        self.reads.insert(self.items.len(), vec![member]);
        let update = self.add(Item::Step(step));
        self.read_again(self.items.len() - 1);
        update
    }

    /// Joins the files that this one read first to those that the one right `before` read
    /// last, where the two meet. This one has an item less then.
    pub(super) fn join_reads(&mut self, before: &mut Conversation) -> Option<Joined> {
        let at = self.items.iter().position(|item| !item.is_note()).filter(|at| self.joins(*at))?;
        let last = before.items.iter().rposition(|item| !item.is_note()).filter(|last| before.reads.contains_key(last))?;
        let mut members = self.reads.remove(&at)?;
        before.calls.extend(members.iter().map(|member| (member.call.clone(), last)));
        before.reads.entry(last).or_default().append(&mut members);
        self.calls.retain(|_, is| *is != at);
        let gone = self.forget_place(at);
        let into = before.items[last].id().to_string();
        let id = gone.id().to_string();
        if let (Item::Step(mut gone), Item::Step(step)) = (gone, &mut before.items[last]) {
            step.pictures.append(&mut gone.pictures);
        }
        before.read_again(last);
        let next = self.items.get(at).map(|item| item.id().to_string());
        Some(Joined { id, at, into, next })
    }

    /// Whether the step at `at` reads, and goes on with one right before it that does.
    fn joins(&self, at: usize) -> bool {
        self.reads.get(&at).and_then(|members| members.first()).is_some_and(|first| !first.apart)
    }

    /// Joins the steps that read on both sides of `at`, where something was taken out. Gives
    /// the place of the one that is gone, and of the one that it is a part of; which these
    /// are is kept for [`Conversation::take_joined`].
    pub(super) fn join_over(&mut self, at: usize) -> Option<(usize, usize)> {
        let next = (at..self.items.len()).find(|&next| !self.items[next].is_note()).filter(|next| self.joins(*next))?;
        let last = self.items[..at].iter().rposition(|item| !item.is_note()).filter(|last| self.reads.contains_key(last))?;
        let mut members = self.reads.remove(&next)?;
        for member in &members {
            self.calls.insert(member.call.clone(), last);
        }
        self.reads.entry(last).or_default().append(&mut members);
        let gone = self.forget_place(next);
        let after = self.items.get(next).map(|item| item.id().to_string());
        self.joined.push(Joined { id: gone.id().to_string(), at: next, into: self.items[last].id().to_string(), next: after });
        if let (Item::Step(mut gone), Item::Step(step)) = (gone, &mut self.items[last]) {
            step.pictures.append(&mut gone.pictures);
        }
        self.read_again(last);
        Some((next, last))
    }

    /// Takes the prompt `id` out of the lines right `before`: it is shown where it was taken
    /// up, later. Files read before and after it stay two steps, as they are where the
    /// lines came one by one.
    pub(super) fn parted_by(&mut self, id: &str, before: &mut Conversation) {
        let Some(at) = before.place_of(id) else { return };
        before.forget_place(at);
        let after = (at..before.items.len()).find(|&after| !before.items[after].is_note());
        let (of, next) = match after {
            Some(_) => (before, after),
            None => {
                let first = self.items.iter().position(|item| !item.is_note());
                (self, first)
            }
        };
        if let Some(first) = next.and_then(|at| of.reads.get_mut(&at)).and_then(|members| members.first_mut()) {
            first.apart = true;
        }
    }

    /// Says anew what the step at `at` read.
    pub(super) fn read_again(&mut self, at: usize) {
        let (Some(Item::Step(step)), Some(members)) = (self.items.get_mut(at), self.reads.get(&at)) else {
            return;
        };
        let names: Vec<&str> = members.iter().map(|member| file_name(&member.file)).collect();
        step.title = match names.as_slice() {
            [one] => one_line(&format!("Read {one}"), limits::TITLE),
            many => format!("Read {} files", many.len()),
        };
        let refused = members.iter().all(|member| member.refused);
        if refused {
            step.title = refusal::settled(&step.title, true);
        }
        step.result = refused.then(|| refusal::result(step.kind));
        step.note = (names.len() > 1).then(|| capped(&names.join(", "), limits::NOTE));
        step.pending = members.iter().any(|member| member.pending);
        step.failed = members.iter().any(|member| member.failed);
    }
}
