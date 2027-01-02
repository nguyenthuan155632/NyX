//! Turns and notes.

use crate::act::Words;
use crate::decide::{Done, Work};
use crate::event::Body;
use crate::guard;
use crate::ids::{DecisionId, NoteId, SeatId, TurnId};
use crate::limits::{MAX_NOTE, MAX_TURN, TALK_RESTS};
use crate::refs::Ref;
use crate::refusal::{Code, no};
use crate::seat::SeatState;
use crate::state::{Mode, Phase};
use crate::turn::{Brings, Turn, TurnKind};

impl Work<'_> {
    fn turn_id(&self, about: Option<&DecisionId>) -> TurnId {
        let turns = &self.now.counts.turns;
        match about {
            Some(d) => TurnId(format!("{d}.{}", turns.get(d.as_str()).unwrap_or(&0) + 1)),
            None => TurnId(format!("m{}", turns.get("m").unwrap_or(&0) + 1)),
        }
    }

    pub fn say(&mut self, mut words: Words) -> Done {
        let goes_on = words.kind == TurnKind::GoOn;
        if goes_on && self.is_person() && words.about.is_none() && words.text.is_empty() {
            self.speak(words, false, false);
            return Ok(());
        }
        if goes_on && self.is_person() {
            // Any word of the person lets it go on.
            words.kind = TurnKind::Talk;
        }
        let goes_on = words.kind == TurnKind::GoOn;
        if goes_on {
            return no(Code::WrongUse, "Only the person lets a talk go on.");
        }
        guard::text("turn", &words.text, if self.is_person() { MAX_NOTE } else { MAX_TURN })?;
        self.cited(&words.cites)?;
        if let Some(re) = &words.re
            && self.s().turn(re).is_none()
        {
            return no(Code::Unknown, "There is no such turn to answer.");
        }
        if let Some(to) = words.to {
            let here = self.s().seat(to).is_some_and(|s| s.is_member());
            if !here || self.who.as_seat() == Some(to) {
                return no(Code::WrongUse, "Nobody else sits there.");
            }
        }
        if let Some(about) = &words.about {
            self.decision(about)?;
        }
        if self.is_person() {
            self.speak(words, false, false);
            return Ok(());
        }
        let seat = self.seat()?;
        let assigned = match &words.about {
            Some(d) => self.may_say(seat, d, &words)?,
            None => {
                self.may_talk(seat)?;
                false
            }
        };
        self.is_new_text(seat, &words)?;
        if let Some(d) = &words.about {
            self.take_up(d)?;
        }
        let last = self.s().turns.iter().rev().find(|t| t.by.as_seat() == Some(seat));
        let since = last.map_or(0, |t| t.at);
        let guided = self.s().advice(seat).any(|n| n.at > since);
        self.speak(words, guided, assigned);
        Ok(())
    }

    fn speak(&mut self, words: Words, guided: bool, assigned: bool) {
        let turn = Turn {
            id: self.turn_id(words.about.as_ref()),
            by: self.who.as_written(),
            kind: words.kind,
            about: words.about,
            to: words.to,
            re: words.re,
            text: words.text,
            cites: words.cites,
            brings: words.brings,
            idea: false,
            guided,
            assigned,
            at: 0,
            time: 0,
        };
        self.emit(Body::Said { turn });
    }

    /// Who is known by its own word only has no part in this, so it is not told
    /// of it.
    pub fn thinks_alone<T>(&self, instead: &str) -> Result<T, crate::Refusal> {
        if self.who.is_own_word() {
            return no(Code::NotYourTurn, "Nothing can be said here now. Try it again later.");
        }
        no(Code::Sealed, format!("You think alone now. {instead}"))
    }

    /// The open talk: nothing but words is asked for, and six turns after the
    /// last word of the person it rests.
    fn may_talk(&self, seat: SeatId) -> Done {
        let s = self.s();
        if s.mode == Mode::Blind {
            return no(Code::NotAllowed, "You work alone here. Nothing is said to the other.");
        }
        if s.is_sealed() {
            return self.thinks_alone("Use `propose` first.");
        }
        if s.phase == Phase::Forming {
            return no(Code::NotYourTurn, "Not all are here yet.");
        }
        if s.frozen {
            return no(Code::Frozen, "The talk is frozen by the person. Keep your words.");
        }
        if s.talk.since_person >= TALK_RESTS {
            return no(Code::Limit, "The talk rests until the person says something.");
        }
        self.has_the_turn(seat, s.talk.next)
    }

    fn has_the_turn(&self, seat: SeatId, next: Option<SeatId>) -> Done {
        // Who is gone has no turn to wait for.
        let waits = next.filter(|n| *n != seat).and_then(|n| self.s().seat(n));
        if waits.is_some_and(|s| s.is_present()) {
            return no(Code::NotYourTurn, "Someone else has the turn. Your inbox will say when.");
        }
        Ok(())
    }

    /// The talk about one decision. Gives back if the turn is an assigned one.
    fn may_say(
        &self,
        seat: SeatId,
        id: &DecisionId,
        words: &Words,
    ) -> Result<bool, crate::Refusal> {
        let s = self.s();
        if s.is_sealed() && s.phase == Phase::Alone {
            return self.thinks_alone("Use `propose` first.");
        }
        let topic = s.topic(id);
        if s.frozen || topic.frozen {
            return no(Code::Frozen, "This is frozen by the person. Keep your words for later.");
        }
        if topic.sides.contains(&seat) {
            return Ok(true);
        }
        if !topic.sides.is_empty() {
            return no(Code::NotYourTurn, "The other one speaks for your side first.");
        }
        if topic.ended.is_some() {
            return no(Code::Limit, "This talk has ended. The person decides how it goes on.");
        }
        self.has_the_turn(seat, topic.next)?;
        if topic.used.is_empty() {
            self.may_begin()?;
        }
        if topic.used.get(&seat).copied().unwrap_or(0) >= self.turns_in(id) {
            return no(Code::Limit, "You have no turn left on this point.");
        }
        self.brings_it(seat, id, words)?;
        Ok(false)
    }

    /// How many turns each has on a point: fewer where only one thing is to be
    /// found.
    pub fn turns_in(&self, id: &DecisionId) -> u32 {
        let s = self.s();
        let contract =
            s.phase == Phase::Building && s.decision(id).is_some_and(|d| d.is_contract());
        let most = s.budget.turns;
        if s.topic(id).third || contract { most.min(2) } else { most }
    }

    /// A turn on a point says what is new in it. The form is looked at, not the
    /// sense.
    fn brings_it(&self, seat: SeatId, id: &DecisionId, words: &Words) -> Done {
        let s = self.s();
        let turns: Vec<&Turn> = s.turns.iter().filter(|t| t.about.as_ref() == Some(id)).collect();
        let wrong = |say: &str| no(Code::WrongUse, format!("{say} Else it brings `nothing`."));
        match words.brings {
            Brings::Evidence => {
                let new = words.cites.iter().any(|c| {
                    matches!(c, Ref::Evidence(_)) && !turns.iter().any(|t| t.cites.contains(c))
                });
                if !new {
                    return wrong("Cite evidence that this talk did not have.");
                }
            }
            Brings::Claim => {
                if turns.iter().any(|t| guard::same_words(&t.text, &words.text)) {
                    return wrong("That claim was made already.");
                }
            }
            Brings::Stance => {
                let last = turns.iter().rev().find(|t| t.by.as_seat() == Some(seat));
                let since = last.map_or(0, |t| t.at);
                let moved = s.decision(id).is_some_and(|d| {
                    let mut mine = d.stances.iter().rev().filter(|x| x.seat == seat);
                    let now = mine.next();
                    let before = mine.next();
                    now.is_some_and(|n| n.at > since)
                        && now.map(|n| n.say.word()) != before.map(|b| b.say.word())
                });
                if !moved {
                    return wrong("Sign first with `stand`, so that your stance is another.");
                }
            }
            Brings::Answer => {
                let asked =
                    words.re.as_ref().and_then(|re| s.turn(re)).is_some_and(|t| {
                        t.kind == TurnKind::Question && t.by.as_seat() != Some(seat)
                    });
                if !asked {
                    return wrong("Name with `re` the question of someone else that it answers.");
                }
            }
            Brings::Narrower | Brings::Nothing => {}
        }
        Ok(())
    }

    fn is_new_text(&self, seat: SeatId, words: &Words) -> Done {
        if self.again {
            return Ok(());
        }
        let same = self.s().turns.iter().rev().find(|t| {
            t.about == words.about
                && t.by.as_seat() == Some(seat)
                && guard::same_words(&t.text, &words.text)
        });
        match same {
            Some(t) => no(
                Code::SameText,
                format!("You said just that in {}. Send `\"again\":true` if it is meant.", t.id),
            ),
            None => Ok(()),
        }
    }

    fn note(&mut self, seat: SeatId, asks: bool, text: Option<String>, about: Option<DecisionId>) {
        let id = NoteId(format!("w{}", self.now.counts.notes + 1));
        self.emit(Body::Noted { id, seat, asks, text, about });
    }

    pub fn ask(&mut self, text: String, about: Option<DecisionId>) -> Done {
        guard::text("question", &text, MAX_TURN)?;
        if let Some(about) = &about {
            self.decision(about)?;
        }
        self.note(self.seat()?, true, Some(text), about);
        Ok(())
    }

    /// Only to who is known: else the words could reach anyone.
    pub fn must_be_known(&self, seat: SeatId) -> Done {
        match self.s().seat(seat) {
            Some(s) if !s.is_member() => no(Code::NotMember, "Nobody sits there."),
            Some(s) if !s.sure.is_sure() => no(
                Code::NotSureWho,
                "NyX cannot tell if this is that agent. Nothing was sent, and your words stay.",
            ),
            Some(_) => Ok(()),
            None => no(Code::NotMember, "There is no such seat."),
        }
    }

    pub fn whisper(&mut self, to: SeatId, text: String, about: Option<DecisionId>) -> Done {
        guard::text("note", &text, MAX_NOTE)?;
        self.must_be_known(to)?;
        // One who comes after another gets nothing of what was said before.
        let between = |s: &crate::seat::Seat| !s.occupants.is_empty();
        if self.s().seat(to).is_some_and(|s| s.state == SeatState::Invited && between(s)) {
            return no(Code::NotMember, "Nobody sits there yet. Say it when it has joined.");
        }
        if let Some(about) = &about {
            self.decision(about)?;
        }
        self.note(to, false, Some(text), about);
        Ok(())
    }

    /// Words in the terminal of an agent are a whisper as well. NyX keeps only
    /// that there were some.
    pub fn typed(&mut self, seat: SeatId) -> Done {
        if self.s().seat(seat).is_some_and(|s| s.is_present()) {
            self.note(seat, false, None, None);
        }
        Ok(())
    }

    pub fn publish(&mut self, id: String, text: Option<String>) -> Done {
        if let Some(e) = self.s().evidence(&id.as_str().into()) {
            if !e.private {
                return no(Code::WrongUse, "All can read that already.");
            }
            self.emit(Body::Published { id, text: None });
            return Ok(());
        }
        let Some(note) = self.s().note(&id.as_str().into()) else {
            return no(Code::Unknown, "There is no such note.");
        };
        let whole = note.text.clone().unwrap_or_default();
        if whole.is_empty() {
            return no(Code::WrongUse, "NyX did not keep the words of that one.");
        }
        if text.as_ref().is_some_and(|t| t.trim().is_empty() || !whole.contains(t.as_str())) {
            return no(Code::WrongUse, "That is not a part of the note.");
        }
        self.emit(Body::Published { id, text });
        Ok(())
    }

    pub fn mark(&mut self, turn: TurnId, idea: bool) -> Done {
        if self.s().turn(&turn).is_none() {
            return no(Code::Unknown, "There is no such turn.");
        }
        self.emit(Body::Marked { turn, idea });
        Ok(())
    }

    pub fn freeze(&mut self, decision: Option<DecisionId>, on: bool) -> Done {
        if let Some(d) = &decision {
            self.decision(d)?;
        }
        let now = match &decision {
            Some(d) => self.s().topic(d).frozen,
            None => self.s().frozen,
        };
        if now == on {
            return no(Code::WrongUse, "It is so already.");
        }
        self.emit(Body::Frozen { decision, on });
        Ok(())
    }
}
