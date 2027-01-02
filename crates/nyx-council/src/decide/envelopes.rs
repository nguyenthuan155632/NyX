//! Sealed answers: asked for, sealed, and opened.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::actor::Actor;
use crate::claim::Proposal;
use crate::decide::{Done, PerSeat, Work};
use crate::envelope::{Answer, Asked, Envelope, Knew, Opens, Piece, Relation};
use crate::event::{Body, name_claims};
use crate::guard;
use crate::ids::{ClaimId, DecisionId, EnvelopeId, SeatId};
use crate::inbox::{ItemState, What};
use crate::limits::{MAX_CLAIM, MAX_CLAIMS, MAX_LIST, MAX_NOTE, MAX_SHORT};
use crate::refusal::{Code, Refusal, no};
use crate::state::Phase;

/// Minutes after which a card is shown though one of them did not say that its
/// position is given fairly.
const FAIR: u64 = 10;

impl Work<'_> {
    pub fn ask_for(
        &mut self,
        asks: Asked,
        about: Option<DecisionId>,
        from: Vec<SeatId>,
        question: String,
        each: PerSeat<String>,
        opens: Opens,
    ) -> EnvelopeId {
        let id = EnvelopeId(format!("s{}", self.now.counts.envelopes + 1));
        let before = self.s().envelopes.iter();
        let round = before.filter(|e| e.asks == asks && e.about == about && e.is_open()).count();
        let round = round as u32;
        self.emit(Body::AskedFor {
            id: id.clone(),
            asks,
            about,
            from,
            opens,
            question,
            each,
            round,
        });
        id
    }

    /// The same by rule.
    pub fn ask_by_rule(
        &mut self,
        asks: Asked,
        about: Option<DecisionId>,
        from: Vec<SeatId>,
        question: &str,
    ) {
        let who = std::mem::replace(&mut self.who, Actor::Nyx);
        self.ask_for(asks, about, from, question.to_owned(), BTreeMap::new(), Opens::AllIn);
        self.who = who;
    }

    pub fn ask_sealed(
        &mut self,
        asks: Asked,
        about: Option<DecisionId>,
        question: String,
        from: Vec<SeatId>,
        opens: Opens,
    ) -> Done {
        let free =
            [Asked::Proposal, Asked::Opinion, Asked::Reconsider, Asked::Split, Asked::Review];
        if !free.contains(&asks) {
            return no(Code::WrongUse, "That is asked by NyX when it is time for it.");
        }
        guard::short("question", &question, MAX_NOTE)?;
        if let Some(d) = &about {
            self.decision(d)?;
        }
        if asks == Asked::Reconsider && about.is_none() {
            return no(Code::WrongUse, "Name the point that is to be thought over.");
        }
        if asks == Asked::Opinion && about.is_none() {
            guard::text("question", &question, MAX_NOTE)?;
        }
        let mut from = if from.is_empty() { self.s().members() } else { from };
        from.sort();
        from.dedup();
        for seat in &from {
            self.must_be_known(*seat)?;
        }
        if from.is_empty() {
            return no(Code::WrongUse, "Nobody is there to be asked.");
        }
        self.may_begin()?;
        let same = |e: &&Envelope| e.asks == asks && e.about == about && e.is_closed();
        if self.s().envelopes.iter().any(|e| same(&e)) {
            return no(Code::WrongUse, "That is asked already, and not answered yet.");
        }
        self.ask_for(asks, about, from, question, BTreeMap::new(), opens);
        Ok(())
    }

    /// An envelope that `seat` was asked to answer. Others are not told that
    /// there is one.
    fn asked_here(&self, id: &EnvelopeId, seat: SeatId) -> Result<&Envelope, Refusal> {
        let found = self.s().envelope(id).filter(|e| e.from.contains(&seat) && !e.dropped);
        found.ok_or_else(|| {
            Refusal::new(Code::Unknown, "Nothing is asked of you under this name. Look at `inbox`.")
        })
    }

    pub fn seal(&mut self, id: &EnvelopeId, answer: Option<Answer>) -> Done {
        let seat = self.seat()?;
        let envelope = self.asked_here(id, seat)?;
        if envelope.asks == Asked::Sides {
            return no(Code::WrongUse, "That is said in a turn that all can read: `say`.");
        }
        let late = envelope.is_open();
        if late && (envelope.asks != Asked::Proposal || envelope.answers.contains_key(&seat)) {
            return no(Code::WrongUse, "This is open already. Say it in a turn, with `say`.");
        }
        let Some(mut answer) = answer else {
            let Some(before) = envelope.earlier.get(&seat).cloned() else {
                return no(Code::WrongUse, "Nothing of yours waits to be confirmed here.");
            };
            self.emit(Body::SealedUp {
                envelope: id.clone(),
                seat: Some(seat),
                hash: before.hash,
                knew: before.knew,
                answer: None,
            });
            return Ok(());
        };
        if !answer.fits(envelope.asks) {
            return no(Code::WrongUse, "That is not the kind of answer that was asked for.");
        }
        self.check_answer(seat, &answer)?;
        let hash = answer.hash();
        let mut knew = self.knew(seat, self.asked_here(id, seat)?);
        knew.late = late;
        self.now.hold(answer.clone());
        self.emit(Body::SealedUp {
            envelope: id.clone(),
            seat: Some(seat),
            hash,
            knew,
            answer: None,
        });
        if late {
            // The others are open, so there is nothing to wait for.
            self.name_answer(seat, &mut answer);
            self.emit(Body::OpenedUp {
                envelope: id.clone(),
                missing: Vec::new(),
                answers: BTreeMap::from([(seat, answer)]),
                late: true,
                dropped: false,
            });
            self.rows_of_late(id, seat);
        }
        Ok(())
    }

    fn knew(&self, seat: SeatId, envelope: &Envelope) -> Knew {
        let s = self.s();
        let got = |turn: &crate::turn::Turn| {
            let inbox = s.inbox.get(&seat);
            let items = inbox.map(|i| i.items.as_slice()).unwrap_or_default();
            let item = items.iter().find(|i| i.what == What::Turn(turn.id.clone()));
            turn.by.as_seat() == Some(seat)
                || item.is_none_or(|i| i.state.max(i.typed) != ItemState::Available)
        };
        let here = s.turns.iter().filter(|t| envelope.about.is_none() || t.about == envelope.about);
        let same = s.envelopes.iter().filter(|e| {
            e.id != envelope.id
                && e.asks == envelope.asks
                && e.about == envelope.about
                && e.is_open()
        });
        Knew {
            session: s.seat(seat).and_then(|s| s.occupant()).map(|o| o.knew).unwrap_or_default(),
            turns: here.filter(|t| got(t)).count() as u32,
            rounds: same.count() as u32,
            advice: s.advice(seat).next().is_some(),
            late: false,
        }
    }

    fn check_answer(&self, seat: SeatId, answer: &Answer) -> Done {
        match answer {
            Answer::Proposal(p) => self.check_proposal(p),
            Answer::Map(all) => self.check_map(seat, all),
            Answer::Split(pieces) => self.check_split(pieces),
            Answer::Opinion { choice, why, say, because, .. } => {
                guard::text("choice", choice, MAX_SHORT)?;
                guard::short("reason", why, MAX_NOTE)?;
                if let Some(concern) = say.as_ref().and_then(|s| s.concern()) {
                    guard::text("concern", &concern.text, MAX_SHORT)?;
                }
                self.cited(because)
            }
            Answer::Reconsider { same, why } => {
                if !same {
                    return guard::text("reason", why, MAX_NOTE);
                }
                guard::short("reason", why, MAX_NOTE)
            }
            Answer::Review { text } | Answer::Objection { text } => {
                guard::text("text", text, MAX_NOTE)
            }
            Answer::Position { text, evidence, would_change_if, if_wrong } => {
                guard::text("position", text, MAX_SHORT)?;
                guard::short("condition", would_change_if, MAX_SHORT)?;
                guard::short("price", if_wrong, MAX_SHORT)?;
                evidence.as_ref().map_or(Ok(()), |e| self.cited(std::slice::from_ref(e)))
            }
            Answer::Fair { fair, why } => {
                if !fair {
                    return guard::text("reason", why, MAX_SHORT);
                }
                guard::short("reason", why, MAX_SHORT)
            }
            Answer::Whose { task, why } => {
                self.task(task)?;
                guard::short("reason", why, MAX_SHORT)
            }
            Answer::Found { text } => guard::short("text", text.as_deref().unwrap_or(""), MAX_NOTE),
            Answer::Judgement { .. } => no(Code::NeedsPerson, "Only the person judges that."),
        }
    }

    fn check_proposal(&self, p: &Proposal) -> Done {
        let now = self.s().objective_n();
        if p.objective != 0 && p.objective != now {
            let text = self.s().objective().map(|o| o.text.clone());
            return Err(Refusal::new(
                Code::StaleRevision,
                "The objective is another one now. Read it, then propose again.",
            )
            .now(json!({ "objective": now, "text": text })));
        }
        if p.claims.is_empty() || p.claims.len() > MAX_CLAIMS {
            return no(Code::TooLarge, format!("A proposal has 1 to {MAX_CLAIMS} claims."));
        }
        guard::short("summary", &p.summary, MAX_SHORT)?;
        for text in p.validate.iter().chain(&p.questions) {
            guard::text("line", text, MAX_SHORT)?;
        }
        if p.validate.len() + p.questions.len() > MAX_LIST {
            return no(Code::TooLarge, "These are too many lines beside the claims.");
        }
        for claim in &p.claims {
            guard::text("claim", &claim.text, MAX_CLAIM)?;
            guard::short("reason of a claim", &claim.why, MAX_SHORT)?;
            guard::short("condition", claim.would_change_if.as_deref().unwrap_or(""), MAX_SHORT)?;
            if let Some(about) = &claim.about {
                guard::title(about)?;
            }
            if let Some(effort) = &claim.effort {
                guard::short("reason of the effort", &effort.why, MAX_SHORT)?;
            }
            self.cited(&claim.evidence)?;
        }
        Ok(())
    }

    fn check_map(&self, seat: SeatId, all: &[Relation]) -> Done {
        if all.len() > MAX_CLAIMS * MAX_LIST {
            return no(Code::TooLarge, "That is too long for a map.");
        }
        let held = |id: &ClaimId| {
            self.s().envelopes.iter().any(|e| e.held_back.values().any(|h| h.contains(id)))
        };
        let mut seen = BTreeSet::new();
        for r in all {
            let mine = self.s().claim(r.mine.as_str()).is_some_and(|c| c.0 == seat);
            let theirs = self.s().claim(r.theirs.as_str()).is_some_and(|c| c.0 != seat);
            if !mine || !theirs || held(&r.theirs) {
                return no(
                    Code::WrongUse,
                    "A line of the map names one claim of yours and one of another, as in \
                     {\"mine\":\"b.1\",\"theirs\":\"a.2\",\"is\":\"same\"}.",
                );
            }
            if !seen.insert((&r.mine, &r.theirs)) {
                return no(Code::WrongUse, "The same two claims are in the map twice.");
            }
            if let Some(title) = &r.title {
                guard::title(title)?;
            }
        }
        Ok(())
    }

    fn check_split(&self, pieces: &[Piece]) -> Done {
        if pieces.is_empty() || pieces.len() > MAX_LIST {
            return no(Code::WrongUse, format!("The work is cut into 1 to {MAX_LIST} pieces."));
        }
        let keys: BTreeSet<&str> = pieces.iter().map(|p| p.key.as_str()).collect();
        if keys.len() != pieces.len() || keys.contains("") {
            return no(Code::WrongUse, "Each piece has a key of its own.");
        }
        for p in pieces {
            guard::short("key", &p.key, 40)?;
            guard::title(&p.title)?;
            guard::short("reason", &p.why, MAX_SHORT)?;
            if p.area.len() + p.done_when.len() + p.needs.len() > 2 * MAX_LIST {
                return no(Code::TooLarge, "This piece has too many lines.");
            }
            p.area.iter().try_for_each(|a| guard::path(a))?;
            p.done_when
                .iter()
                .try_for_each(|d| guard::text("sign that it is done", d, MAX_SHORT))?;
            for d in p.carries_out.iter().chain(&p.contracts) {
                self.decision(d)?;
            }
            if p.needs.iter().any(|n| !keys.contains(n.as_str()) || *n == p.key) {
                return no(Code::WrongUse, "`needs` names the key of another piece.");
            }
            if p.owner.is_some_and(|o| !self.s().seat(o).is_some_and(|s| s.is_member())) {
                return no(Code::WrongUse, "Nobody sits where this piece is given to.");
            }
        }
        Ok(())
    }

    /// Gives the claims of a proposal their names, going on behind those that
    /// this seat made before.
    fn name_answer(&self, seat: SeatId, answer: &mut Answer) {
        if let Answer::Proposal(p) = answer {
            let all = self.s().envelopes.iter();
            let before = all.filter_map(|e| match e.answers.get(&seat) {
                Some(Answer::Proposal(p)) => Some(p.claims.len()),
                _ => None,
            });
            name_claims(seat, before.sum(), &mut p.claims);
        }
    }

    /// Opens an envelope with what is in it.
    pub fn open(&mut self, id: &EnvelopeId, hold_back: &PerSeat<Vec<ClaimId>>) -> Done {
        let Some(envelope) = self.s().envelope(id).cloned() else {
            return Ok(());
        };
        let mut answers = BTreeMap::new();
        for (seat, sealed) in &envelope.sealed {
            if let Some(answer) = self.now.kept_apart.get(&sealed.hash) {
                let mut answer = answer.clone();
                self.name_answer(*seat, &mut answer);
                answers.insert(*seat, answer);
            }
        }
        for (seat, claims) in hold_back {
            let there = match answers.get(seat) {
                Some(Answer::Proposal(p)) => {
                    claims.iter().all(|c| p.claims.iter().any(|x| x.id == *c))
                }
                _ => claims.is_empty(),
            };
            if !there {
                return no(Code::Unknown, "A claim that is to be held back is not in there.");
            }
        }
        // First what is held back: at no moment all of it is to be read.
        for (seat, claims) in hold_back.iter().filter(|(_, c)| !c.is_empty()) {
            self.emit(Body::HeldBack { envelope: id.clone(), seat: *seat, claims: claims.clone() });
        }
        let missing = envelope.from.iter().filter(|s| !answers.contains_key(s)).copied().collect();
        let body =
            Body::OpenedUp { envelope: id.clone(), missing, answers, late: false, dropped: false };
        self.emit(body);
        self.opened(id);
        Ok(())
    }

    pub fn reveal(&mut self, id: &EnvelopeId, hold_back: PerSeat<Vec<ClaimId>>) -> Done {
        let Some(envelope) = self.s().envelope(id).filter(|e| e.is_closed()) else {
            return no(Code::Unknown, "Nothing closed has this name. It may be open already.");
        };
        if !self.is_person() {
            let fair = matches!(envelope.asks, Asked::Fair | Asked::Position);
            if !fair
                || self.now.is_lost(envelope)
                || self.at.saturating_sub(envelope.time) < FAIR * 60_000
            {
                return no(Code::NeedsPerson, "Only the person opens this.");
            }
        } else if envelope.sealed.is_empty() {
            return no(Code::WrongUse, "Nobody has answered yet.");
        }
        if envelope.asks == Asked::Sides {
            return no(Code::WrongUse, "There is nothing in it: they say it in turns.");
        }
        let claims = envelope.asks == Asked::Proposal;
        if !claims && !hold_back.is_empty() {
            return no(Code::WrongUse, "Only claims of a proposal can be held back.");
        }
        self.open(id, &hold_back)
    }

    pub fn give_up(&mut self, id: &EnvelopeId) -> Done {
        if !self.s().envelope(id).is_some_and(|e| e.is_closed()) {
            return no(Code::Unknown, "Nothing closed has this name.");
        }
        self.emit(Body::OpenedUp {
            envelope: id.clone(),
            missing: Vec::new(),
            answers: BTreeMap::new(),
            late: false,
            dropped: true,
        });
        Ok(())
    }

    /// Everyone does the whole of it, and nobody hears of the other.
    pub fn begin_blind(&mut self) {
        let asked = self.s().waiting(Asked::Review).is_some();
        if asked || self.s().members().is_empty() || self.s().phase == Phase::Forming {
            return;
        }
        let from = self.s().members();
        let question = "Do the whole of it by yourself, in your own folder. When it is done, say \
                        in a few sentences what there is and how it was tested.";
        self.ask_by_rule(Asked::Review, None, from, question);
        if self.s().phase != Phase::Alone {
            self.by_rule(Body::PhaseBegan { to: Phase::Alone });
        }
    }

    /// Which result is better. The first judgement is kept from before the
    /// names are known; another one later stands beside it.
    pub fn judge(&mut self, winner: String, why: String) -> Done {
        guard::short("reason", &why, MAX_NOTE)?;
        let Some(blind) = self.s().blind.clone() else {
            return no(Code::WrongUse, "There is no blind comparison here.");
        };
        let fits =
            winner == "both" || winner == "neither" || blind.letters.values().any(|l| *l == winner);
        if !fits {
            return no(Code::WrongUse, "Name one of the letters, `both` or `neither`.");
        }
        let done = self.s().envelopes.iter().any(|e| e.asks == Asked::Review && e.is_open());
        if !done {
            return no(Code::WrongUse, "The results are not there yet.");
        }
        let id = match self.s().waiting(Asked::Judgement) {
            Some(e) => e.id.clone(),
            None => self.ask_for(
                Asked::Judgement,
                None,
                Vec::new(),
                String::new(),
                BTreeMap::new(),
                Opens::Person,
            ),
        };
        let answer = Answer::Judgement { winner, why };
        self.emit(Body::SealedUp {
            envelope: id.clone(),
            seat: None,
            hash: answer.hash(),
            knew: Knew::default(),
            answer: Some(Box::new(answer)),
        });
        self.emit(Body::OpenedUp {
            envelope: id,
            missing: Vec::new(),
            answers: BTreeMap::new(),
            late: false,
            dropped: false,
        });
        Ok(())
    }
}
