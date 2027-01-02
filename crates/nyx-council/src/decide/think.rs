//! The special moves, evidence and experiments.

use std::collections::BTreeMap;

use crate::decide::tasks::MAX_FILES;
use crate::decide::{Done, Work};
use crate::envelope::{Asked, Opens};
use crate::event::Body;
use crate::evidence::{Evidence, Experiment, Outcome, Ran, Source, Would};
use crate::guard;
use crate::ids::{DecisionId, EvidenceId, ExperimentId, SeatId};
use crate::limits::{MAX_EVIDENCE, MAX_HEAD, MAX_LIST, MAX_NOTE, MAX_SHORT};
use crate::refusal::{Code, Refusal, no};
use crate::seat::Sure;
use crate::task::Check;

impl Work<'_> {
    /// Who has to answer for a point and can still be asked.
    fn askable(&self, id: &DecisionId) -> Result<Vec<SeatId>, Refusal> {
        let asked = self.s().asked_of(self.decision(id)?);
        let here = self.s().members();
        let asked: Vec<_> = asked.into_iter().filter(|s| here.contains(s)).collect();
        for seat in &asked {
            self.must_be_known(*seat)?;
        }
        Ok(asked)
    }

    fn two_sides(&self, id: &DecisionId) -> Result<Vec<SeatId>, Refusal> {
        let from = self.askable(id)?;
        if from.len() < 2 {
            return no(Code::WrongUse, "That takes two who talk about it.");
        }
        self.may_begin()?;
        Ok(from)
    }

    /// Each defends the side of the other, in one turn that all can read, and
    /// then says sealed what it thinks itself. A second time brings little.
    pub fn switch_sides(&mut self, id: DecisionId) -> Done {
        let from = self.two_sides(&id)?;
        if self.s().topic(&id).switched {
            return no(Code::Limit, "They changed sides on this point already. Once is enough.");
        }
        let question = "Defend the side of the other as well as you can, in one turn, and name \
                        its weakest spot. It is not taken for your opinion.";
        let each = BTreeMap::new();
        self.ask_for(Asked::Sides, Some(id), from, question.to_owned(), each, Opens::Person);
        Ok(())
    }

    pub fn third_idea(&mut self, id: DecisionId) -> Done {
        let from = self.two_sides(&id)?;
        let used = |e: &&crate::envelope::Envelope| {
            e.asks == Asked::Objection && e.about.as_ref() == Some(&id) && !e.dropped
        };
        if self.s().envelopes.iter().any(|e| used(&e)) {
            return no(Code::Limit, "They looked for a third idea on this point already.");
        }
        let question = "Name the one objection to the proposal of the other that you would not \
                        give up.";
        let each = BTreeMap::new();
        self.ask_for(Asked::Objection, Some(id), from, question.to_owned(), each, Opens::AllIn);
        Ok(())
    }

    pub fn want_evidence(&mut self, id: DecisionId) -> Done {
        if self.decision(&id)?.wants_evidence {
            return no(Code::WrongUse, "Evidence is asked for already.");
        }
        self.linked(id, |b| {
            if let Body::Linked { wants_evidence, .. } = b {
                *wants_evidence = Some(true);
            }
        });
        Ok(())
    }

    /// Someone tries to break the plan: each has another thing to look for.
    pub fn challenge(&mut self) -> Done {
        let s = self.s();
        if s.decisions.is_empty() {
            return no(Code::WrongUse, "There is no plan yet.");
        }
        if crate::moves::was_challenged(s) {
            return no(Code::Limit, "This plan was challenged already.");
        }
        let from = s.members();
        for seat in &from {
            self.must_be_known(*seat)?;
        }
        self.may_begin()?;
        let orders = [
            "Look for a real case in which this plan fails.",
            "Look for what everyone took for granted and nobody checked.",
        ];
        let each = from.iter().zip(orders.iter().cycle());
        let each = each.map(|(s, o)| (*s, (*o).to_owned())).collect();
        let question = "Try to break the plan. \"I found nothing\" is an answer, as good as \
                        another.";
        self.ask_for(Asked::Challenge, None, from, question.to_owned(), each, Opens::AllIn);
        Ok(())
    }

    pub fn attach(&mut self, mut e: Evidence) -> Done {
        guard::title(&e.title)?;
        guard::short("meaning", &e.shows, MAX_SHORT)?;
        guard::short("command", e.command.as_deref().unwrap_or(""), MAX_NOTE)?;
        if e.body.as_ref().is_some_and(|b| b.bytes > MAX_EVIDENCE as u64) {
            return no(Code::TooLarge, format!("Evidence has at most {MAX_EVIDENCE} bytes."));
        }
        // It is the name of a file.
        if e.body.as_ref().is_some_and(|b| !b.hash.is_form()) {
            return no(Code::WrongUse, "What is attached is named by its SHA-256.");
        }
        if e.about.len() > MAX_LIST {
            return no(Code::TooLarge, "It is about too many points.");
        }
        for d in &e.about {
            self.decision(d)?;
        }
        if e.from == Source::Person && !self.is_person() {
            return no(Code::NotAllowed, "What the person says comes from the person.");
        }
        if e.from == Source::File {
            guard::path(e.title.rsplit_once(':').map_or(e.title.as_str(), |t| t.0))?;
        }
        let by = self.who.as_seat();
        if let Some(repeats) = &e.repeats {
            self.cited(&[crate::refs::Ref::Evidence(repeats.clone())])?;
        }
        if e.private && (self.who.is_own_word() || by.is_none()) {
            return no(
                Code::NotSureWho,
                "NyX cannot keep that for you alone. Send it again so that all may read it.",
            );
        }
        if let Some(run) = &e.checks {
            let joined = self.s().joined.as_ref().is_some_and(|j| j.commit == run.commit);
            if !joined || e.private || self.who.is_own_word() {
                return no(Code::Unknown, "That is not the commit that was joined last.");
            }
            if run.files.len() > MAX_FILES {
                return no(Code::TooLarge, format!("Checks name at most {MAX_FILES} files."));
            }
            run.files.iter().try_for_each(|f| guard::path(f))?;
            if e.partial && run.passed {
                return no(Code::WrongUse, "Checks that were stopped half way did not pass.");
            }
        }
        if let Some((cut, _)) = e.head.char_indices().nth(MAX_HEAD) {
            e.head.truncate(cut);
        }
        e.id = EvidenceId(format!("e{}", self.now.counts.evidence + 1));
        (e.by, e.own_word, e.at) = (by, false, 0);
        let checks = e.checks.is_some();
        self.emit(Body::Attached { evidence: e });
        if checks && crate::work::fault(self.s()) == Some(crate::work::Fault::Asked) {
            let all = self.s().members();
            let question = "The checks of the joined tree failed. Whose task is it?";
            self.ask_by_rule(Asked::Whose, None, all, question);
        }
        Ok(())
    }

    pub fn draft(&mut self, mut x: Experiment) -> Done {
        self.decision(&x.about)?;
        self.may_begin()?;
        guard::text("hypothesis", &x.hypothesis, MAX_SHORT)?;
        guard::short("setup", &x.setup, MAX_NOTE)?;
        guard::text("`supports_if`", &x.supports_if, MAX_SHORT)?;
        guard::text("`refutes_if`", &x.refutes_if, MAX_SHORT)?;
        let command =
            Check { command: x.command.clone(), folder: String::new(), minutes: 0, threads: 0 };
        guard::check(&command)?;
        if x.collect.len() > MAX_LIST {
            return no(Code::TooLarge, "That is too much to collect.");
        }
        x.collect.iter().try_for_each(|c| guard::text("thing to collect", c, MAX_SHORT))?;
        if self.going_on().count() >= self.s().budget.experiments as usize {
            return no(Code::Limit, "No more experiments at the same time. End one first.");
        }
        x.id = ExperimentId(format!("x{}", self.now.counts.experiments + 1));
        x.signed.clear();
        x.results.clear();
        x.running = None;
        self.emit(Body::ExperimentDrafted { experiment: x });
        Ok(())
    }

    fn going_on(&self) -> impl Iterator<Item = &Experiment> {
        // What it is about can be decided without it: then it will not run.
        let s = self.s();
        let open = |x: &Experiment| {
            let d = s.decision(&x.about);
            d.is_some_and(|d| !d.later && s.is_in_plan(d) && !s.word(d).is_settled() || d.suggested)
        };
        s.experiments.iter().filter(move |x| x.running.is_some() || !x.is_over() && open(x))
    }

    fn experiment(&self, id: &ExperimentId) -> Result<&Experiment, Refusal> {
        let found = self.s().experiment(id);
        found.ok_or_else(|| Refusal::new(Code::Unknown, "There is no such experiment."))
    }

    pub fn sign_experiment(&mut self, id: &ExperimentId, would: Would) -> Done {
        let seat = self.seat()?;
        let x = self.experiment(id)?;
        if x.running.is_some() || !x.results.is_empty() {
            return no(Code::WrongUse, "It began already. What you would do is said before.");
        }
        if !self.s().asked_of(self.decision(&x.about)?).contains(&seat) {
            return no(Code::NotAllowed, "You are not asked about this point.");
        }
        guard::text("`if_supported`", &would.if_supported.text, MAX_SHORT)?;
        guard::text("`if_refuted`", &would.if_refuted.text, MAX_SHORT)?;
        self.emit(Body::ExperimentSigned { id: id.clone(), seat, would });
        Ok(())
    }

    pub fn begin_experiment(&mut self, id: &ExperimentId) -> Done {
        let seat = self.seat()?;
        let x = self.experiment(id)?;
        if x.running.is_some() {
            return no(Code::WrongUse, "It is running already.");
        }
        let asked = self.askable(&x.about)?;
        if !asked.iter().all(|s| x.signed.contains_key(s)) {
            return no(
                Code::Held,
                "Not all have signed it. Each says first what it would do with either result.",
            );
        }
        if x.results.get(&seat).is_some_and(|r| !r.partial) {
            return no(Code::WrongUse, "You ran it. The other one may repeat it.");
        }
        self.may_begin()?;
        let builds = x.limits.threads > 0;
        let mut running = self.s().experiments.iter().filter(|x| x.running.is_some());
        if running.clone().count() >= self.s().budget.experiments as usize
            || builds && running.any(|x| x.limits.threads > 0)
        {
            return no(Code::Limit, "Another experiment has to end first.");
        }
        self.emit(Body::ExperimentBegan { id: id.clone(), seat });
        Ok(())
    }

    pub fn end_experiment(&mut self, id: &ExperimentId, ran: Ran) -> Done {
        let seat = self.seat()?;
        let x = self.experiment(id)?;
        if x.running != Some(seat) {
            return no(Code::WrongUse, "You are not running it.");
        }
        let about = x.about.clone();
        match &ran.evidence {
            Some(e) if self.s().evidence(e).is_none_or(|e| e.private) => {
                return no(Code::Unknown, "There is no such evidence that all can read.");
            }
            None if !ran.partial => {
                return no(Code::WrongUse, "Attach what was printed first: `evidence add`.");
            }
            _ => {}
        }
        self.emit(Body::ExperimentEnded { id: id.clone(), seat, ran });
        // What was stopped half way settles nothing, and two results that are
        // not the same settle nothing.
        let outcome = self.experiment(id)?.outcome();
        let asked =
            self.s().envelopes.iter().any(|e| {
                e.asks == Asked::Opinion && e.about.as_ref() == Some(&about) && e.is_closed()
            });
        if outcome.is_some_and(|o| o != Outcome::Neither) && !asked {
            let here = self.s().members();
            let mut from = self.s().asked_of(self.decision(&about)?);
            from.retain(|s| {
                here.contains(s) && self.s().seat(*s).is_some_and(|s| s.sure != Sure::Typed)
            });
            if !from.is_empty() {
                let question = format!("{id} is over. Where do you stand now?");
                self.ask_by_rule(Asked::Opinion, Some(about), from, &question);
            }
        }
        Ok(())
    }
}
