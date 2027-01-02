//! If something is what was done before, told from the events that came of it.
//! Where no event says it the two count as the same: a repeat that is refused
//! would be done twice under a new name.

use crate::act::{Do, Links, Point, Rev};
use crate::council::Council;
use crate::decision::Wording;
use crate::envelope::{Answer, Asked};
use crate::event::{Body, Event, Wants};
use crate::ids::{BranchId, DecisionId, Hash, PartId, Seq};
use crate::limits::MAX_TITLE;
use crate::past::Past;
use crate::plan::{Standing, left_out};
use crate::task::TaskState;
use crate::turn::TurnKind;

/// What was done under one name.
pub(crate) struct Then<'a> {
    pub council: &'a Council,
    pub branch: &'a BranchId,
    /// Of the first event.
    pub seq: Seq,
    pub events: &'a [&'a Event],
}

impl Then<'_> {
    pub fn was(&self, act: &Do) -> bool {
        self.any(|b| matches!(b, Body::Unsure { wants, .. } if waited(act, wants)))
            || self.talk(act).or_else(|| self.plan(act)).or_else(|| self.work(act)).unwrap_or_else(
                || self.whole(act).or_else(|| self.branches(act)).unwrap_or_else(|| self.seen(act)),
            )
    }

    fn any(&self, is: impl Fn(&Body) -> bool) -> bool {
        self.events.iter().any(|e| is(&e.body))
    }

    /// If `rev` names what was in force when this was done.
    fn meant(&self, id: &DecisionId, rev: &Rev, hash: Option<&Hash>) -> bool {
        let d = self.council.state(self.branch).and_then(|s| s.decision(id));
        let before = d.into_iter().flat_map(|d| d.revisions.iter().rev());
        let Some(now) = before.into_iter().find(|r| r.at < self.seq) else {
            return hash.is_none_or(|h| rev.hash.as_ref().is_none_or(|r| h.begins(r)));
        };
        rev.n.is_none_or(|n| n == now.n) && rev.hash.as_ref().is_none_or(|h| now.hash.begins(h))
    }

    fn talk(&self, act: &Do) -> Option<bool> {
        Some(match act {
            Do::Say(w) => self.any(|b| {
                let Body::Said { turn: t } = b else {
                    return false;
                };
                let kind = w.kind == t.kind || (w.kind == TurnKind::GoOn && !w.text.is_empty());
                kind && (&w.text, &w.about, w.to) == (&t.text, &t.about, t.to)
                    && (&w.re, &w.cites, w.brings) == (&t.re, &t.cites, t.brings)
            }),
            Do::Whisper { to, text, about } => self.any(|b| {
                matches!(b, Body::Noted { seat, text: Some(t), asks: false, about: a, .. }
                    if (to, text, about) == (seat, t, a))
            }),
            Do::Ask { text, about } => self.any(|b| {
                matches!(b, Body::Noted { text: Some(t), asks: true, about: a, .. }
                    if (text, about) == (t, a))
            }),
            // Of evidence all is published, whatever part was named.
            Do::Publish { id, text } => self.any(|b| {
                matches!(b, Body::Published { id: i, text: t }
                    if id == i && (text == t || id.starts_with('e')))
            }),
            Do::Mark { turn, idea } => self
                .any(|b| matches!(b, Body::Marked { turn: t, idea: i } if (turn, idea) == (t, i))),
            Do::Freeze { decision, on } => self.any(
                |b| matches!(b, Body::Frozen { decision: d, on: o } if (decision, on) == (d, o)),
            ),
            Do::Seal { envelope, answer } => self.any(|b| {
                matches!(b, Body::SealedUp { envelope: e, hash, .. }
                    if envelope == e && answer.as_ref().is_none_or(|a| a.hash() == *hash))
            }),
            Do::Reveal { envelope, hold_back } => {
                let held = hold_back.iter().filter(|(_, claims)| !claims.is_empty());
                let then = self.events.iter().filter_map(|e| match &e.body {
                    Body::HeldBack { seat, claims, .. } => Some((seat, claims)),
                    _ => None,
                });
                held.eq(then) && self.opened(envelope, false)
            }
            Do::GiveUp { envelope } => self.opened(envelope, true),
            Do::AskSealed { asks, about, question, from, opens } => self.any(|b| {
                let Body::AskedFor { asks: k, about: a, question: q, from: f, opens: o, .. } = b
                else {
                    return false;
                };
                let mut from = from.clone();
                from.sort();
                from.dedup();
                (asks, about, question, opens) == (k, a, q, o) && (from.is_empty() || from == *f)
            }),
            Do::SwitchSides { decision } => self.asked(Asked::Sides, Some(decision)),
            Do::ThirdIdea { decision } => self.asked(Asked::Objection, Some(decision)),
            Do::Challenge => self.asked(Asked::Challenge, None),
            Do::Judge { winner, why } => self.any(|b| {
                matches!(b, Body::SealedUp { answer: Some(a), .. }
                    if matches!(&**a, Answer::Judgement { winner: w, why: y }
                        if (winner, why) == (w, y)))
            }),
            _ => return None,
        })
    }

    fn opened(&self, id: &crate::ids::EnvelopeId, gone: bool) -> bool {
        self.any(|b| {
            matches!(b, Body::OpenedUp { envelope, dropped, .. }
                if envelope == id && *dropped == gone)
        })
    }

    fn asked(&self, what: Asked, of: Option<&DecisionId>) -> bool {
        self.any(|b| {
            matches!(b, Body::AskedFor { asks, about, .. } if *asks == what && about.as_ref() == of)
        })
    }

    fn plan(&self, act: &Do) -> Option<bool> {
        Some(match act {
            Do::Stand { decision, revision, signature: g } => self.any(|b| {
                let Body::Stood {
                    decision: d, revision: r, say, why, because, reason, confidence, ..
                } = b
                else {
                    return false;
                };
                (decision, &g.say, &g.why, &g.because) == (d, say, why, because)
                    && g.confidence == *confidence
                    && (g.reason.is_none() || g.reason == *reason)
                    && self.meant(d, revision, Some(r))
            }),
            Do::Reword { decision, revision, wording, title, parents, idea } => self.any(|b| {
                let Body::Reworded { decision: d, wording: w, title: t, parents: p, idea: i } = b
                else {
                    return false;
                };
                (decision, title, parents, idea) == (d, t, p, i)
                    && fits(wording, w)
                    && self.meant(d, revision, None)
            }),
            Do::ChangeContract { decision, wording, why } => {
                self.reopened(decision, why, &[])
                    && self.any(|b| {
                        matches!(b, Body::Reworded { decision: d, wording: w, .. }
                            if decision == d && fits(wording, w))
                    })
            }
            Do::Reopen { decision, why, refs } => self.reopened(decision, why, refs),
            Do::Rule { decision, revision, yes, why } => self.any(|b| {
                let Body::Ruled { decision: d, revision: r, yes: y, why: w, later: false } = b
                else {
                    return false;
                };
                let why = why.as_ref().filter(|w| !w.trim().is_empty());
                (decision, yes, why) == (d, y, w.as_ref())
                    && (r.0.is_empty() || self.meant(d, revision, Some(r)))
            }),
            Do::Later { decision } => {
                self.any(|b| matches!(b, Body::Ruled { decision: d, later: true, .. } if decision == d))
            }
            Do::Confirm { decision, revision } => self.any(|b| {
                let (Body::Confirmed { decision: d, revision: r }
                | Body::Ruled { decision: d, revision: r, yes: true, .. }) = b
                else {
                    return false;
                };
                decision == d && self.meant(d, revision, Some(r))
            }),
            Do::ReplaceBy { decision, by } => self.any(|b| {
                matches!(b, Body::ReplacedBy { decision: d, by: y } if (decision, by) == (d, y))
            }),
            Do::WantEvidence { decision } => self.any(|b| {
                matches!(b, Body::Linked { decision: d, wants_evidence: Some(true), .. }
                    if decision == d)
            }),
            Do::Link { decision, links } => self.linked(decision, links),
            Do::Add(p) => self.any(|b| added(p, b)),
            Do::Split { decision, into } => {
                let parts = self.events.iter().filter_map(|e| match &e.body {
                    Body::DecisionAdded { title, wording, .. } => Some((title, wording)),
                    _ => None,
                });
                into.iter().map(|p| (&p.title, &p.wording)).eq(parts)
                    && self.any(|b| matches!(b, Body::Split { decision: d, .. } if decision == d))
            }
            Do::Recollect { record, title, wording, keep } => {
                let title: String = title.chars().take(MAX_TITLE).collect();
                self.any(|b| {
                    matches!(b, Body::DecisionAdded { title: t, wording: w, origin, joined, .. }
                        if title == *t && w.as_ref() == Some(wording)
                            && origin.as_ref() == Some(&record.0) && joined.is_none() == *keep)
                })
            }
            Do::Approve { plan, without } => self.any(|b| {
                let Body::Approved { plan: p, parts, .. } = b else { return false };
                plan == p && self.left_out(without, parts.keys())
            }),
            Do::SetChecks { checks } => {
                self.any(|b| matches!(b, Body::ChecksSet { checks: c } if checks == c))
            }
            Do::NameTarget { name, tip, contains_base, files } => self.any(|b| {
                matches!(b, Body::TargetNamed { name: n, tip: t, contains_base: c, files: f }
                    if (name, tip, contains_base, files) == (n, t, c, f))
            }),
            _ => return None,
        })
    }

    fn reopened(&self, id: &DecisionId, because: &str, of: &[crate::refs::Ref]) -> bool {
        self.any(|b| {
            matches!(b, Body::Reopened { decision, why, refs }
                if decision == id && why == because && refs == of)
        })
    }

    /// Taking a suggestion up is an event of its own, and none if it was a
    /// point of the plan already.
    fn linked(&self, id: &DecisionId, links: &Links) -> bool {
        let taken = |b: &Body| matches!(b, Body::Linked { decision, suggested: Some(false), .. } if decision == id);
        let mut on = links.rests_on.clone();
        if let Some(on) = &mut on {
            on.sort();
            on.dedup();
        }
        let rest = Links { take_up: false, ..links.clone() };
        let linked = |b: &Body| {
            matches!(b, Body::Linked { decision, rests_on, circle, wires, concern, .. }
                if decision == id && !taken(b) && on == *rests_on
                    && (&rest.circle, &rest.wires, &rest.concern) == (circle, wires, concern))
        };
        (links.take_up || !self.any(taken))
            && if rest == Links::default() { self.any(taken) } else { self.any(linked) }
    }

    /// If leaving out `without` gives the parts that were approved.
    fn left_out<'p>(
        &self,
        without: &std::collections::BTreeSet<PartId>,
        mut parts: impl Iterator<Item = &'p PartId>,
    ) -> bool {
        let log = self.council.log();
        if !log.is_whole() {
            return parts.all(|p| !without.contains(p));
        }
        let then = Past::at(log, self.branch.clone(), self.seq.saturating_sub(1));
        let out = left_out(then.state(), without);
        let all = Standing::of(then.head(), then.state()).now.parts();
        all.keys().filter(|p| !out.contains(*p)).eq(parts)
    }

    fn work(&self, act: &Do) -> Option<bool> {
        Some(match act {
            Do::Attach(e) => self.any(|b| {
                let Body::Attached { evidence: then } = b else { return false };
                let mut e = e.clone();
                if e.head.starts_with(&then.head) {
                    e.head.clone_from(&then.head);
                }
                e.id.clone_from(&then.id);
                (e.by, e.own_word, e.at) = (then.by, then.own_word, then.at);
                e == *then
            }),
            Do::Draft(x) => self.any(|b| {
                let Body::ExperimentDrafted { experiment: then } = b else { return false };
                let mut x = x.clone();
                x.id.clone_from(&then.id);
                x.signed.clear();
                x.results.clear();
                x.running = None;
                x == *then
            }),
            Do::SignExperiment { id, would } => self.any(|b| {
                matches!(b, Body::ExperimentSigned { id: i, would: w, .. } if (id, would) == (i, w))
            }),
            Do::BeginExperiment { id } => {
                self.any(|b| matches!(b, Body::ExperimentBegan { id: i, .. } if id == i))
            }
            Do::EndExperiment { id, ran } => self.any(|b| {
                matches!(b, Body::ExperimentEnded { id: i, ran: r, .. } if (id, ran) == (i, r))
            }),
            Do::AddTask(t) => self.any(|b| {
                let Body::TaskAdded { task } = b else { return false };
                (&t.title, t.owner, &t.carries_out) == (&task.title, task.owner, &task.carries_out)
                    && (&t.needs, &t.area) == (&task.needs, &task.area)
                    && (&t.contracts, &t.done_when) == (&task.contracts, &task.done_when)
            }),
            Do::Take { task } => self.any(|b| match b {
                Body::AreaChanged { task: t, area: None, owner: Some(_) } => task == t,
                Body::TaskChanged { task: t, state: TaskState::Running, now, .. } => {
                    task == t && now.is_empty()
                }
                _ => false,
            }),
            Do::Progress { task, text } => self.any(|b| {
                matches!(b, Body::TaskChanged { task: t, state: TaskState::Running, now, .. }
                    if (task, text) == (t, now))
            }),
            Do::Done { task, files } => self.any(|b| {
                matches!(b, Body::TaskChanged { task: t, state: TaskState::Done, files: f, .. }
                    if (task, files) == (t, f))
            }),
            Do::Drop { task } => self.any(|b| {
                matches!(b, Body::TaskChanged { task: t, state: TaskState::Dropped, .. }
                    if task == t)
            }),
            // What of it was so already is in no event.
            Do::Area { task, area, owner } => self.any(|b| {
                matches!(b, Body::AreaChanged { task: t, area: a, owner: o }
                    if task == t && (a.is_none() || area == a) && (o.is_none() || owner == o))
            }),
            Do::ApproveCommit { task, parent, files, message } => self.any(|b| {
                matches!(b, Body::CommitApproved { approval: a }
                    if (task, parent, files, message) == (&a.task, &a.parent, &a.files, &a.message))
            }),
            Do::CommitBegin { task, parent, tree, .. } => self.any(|b| {
                matches!(b, Body::CommitBegan { task: t, parent: p, tree: r }
                    if (task, parent, tree) == (t, p, r))
            }),
            Do::CommitEnd { task, made, .. } => self.any(|b| {
                matches!(b, Body::CommitEnded { task: t, made: m, .. } if (task, made) == (t, m))
            }),
            Do::CommitSeen { task, made } => self.any(|b| {
                matches!(b, Body::CommitSeen { task: t, made: m } if (task, made) == (t, m))
            }),
            Do::Land(landing) => {
                self.any(|b| matches!(b, Body::LandBegan { landing: l } if landing == l))
            }
            Do::Landed { landing, .. } => {
                self.any(|b| matches!(b, Body::Landed { landing: l, .. } if landing == l))
            }
            _ => return None,
        })
    }

    fn whole(&self, act: &Do) -> Option<bool> {
        Some(match act {
            Do::Create(start) => {
                self.any(|b| matches!(b, Body::Created { start: s, .. } if start == &**s))
            }
            Do::Invite { seat, agent } => self.any(|b| {
                matches!(b, Body::Invited { seat: s, agent: a, .. }
                    if seat == s && agent.is_none_or(|agent| agent == *a))
            }),
            Do::Vouch { id, yes } => {
                self.any(|b| matches!(b, Body::Vouched { id: i, yes: y } if (id, yes) == (i, y)))
            }
            // Where nobody sat there is only another invitation.
            Do::Replace { seat, agent } => self.any(
                |b| matches!(b, Body::Invited { seat: s, agent: a, .. } if (seat, agent) == (s, a)),
            ),
            Do::Detach { seat } => self.any(|b| matches!(b, Body::Left { seat: s } if seat == s)),
            Do::Leave => self.any(|b| matches!(b, Body::Left { .. })),
            Do::Join { occupant, .. } => self.any(|b| {
                matches!(b, Body::JoinedIn { occupant: o, .. }
                    if (&occupant.session, occupant.agent) == (&o.session, o.agent))
            }),
            Do::Objective { text } => {
                self.any(|b| matches!(b, Body::ObjectiveChanged { text: t } if text == t))
            }
            Do::Mode { mode } => {
                self.any(|b| matches!(b, Body::ModeChanged { mode: m, .. } if mode == m))
            }
            Do::Policy { policy, budget } => self.any(|b| {
                matches!(b, Body::PolicyChanged { policy: p, budget: g }
                    if policy.is_none_or(|policy| policy == *p)
                        && budget.as_ref().is_none_or(|budget| budget == g))
            }),
            Do::Wakes { allowed, limit, seats } => self.any(|b| {
                matches!(b, Body::WakesSet { allowed: a, limit: l, seats: s }
                    if (allowed, limit, seats) == (a, l, s))
            }),
            Do::Pause => self.any(|b| matches!(b, Body::Paused { interrupted: false })),
            Do::Resume => self.any(|b| matches!(b, Body::Resumed {})),
            Do::Close { .. } => self.any(|b| matches!(b, Body::Closed {})),
            _ => return None,
        })
    }

    fn branches(&self, act: &Do) -> Option<bool> {
        Some(match act {
            Do::Fork { name, parent, at, from, who } => self.events.iter().any(|e| {
                let Body::Forked { fork } = &e.body else {
                    return false;
                };
                let now = e.seq.saturating_sub(1);
                (name, parent, from, who) == (&fork.name, &fork.parent, &fork.from, &fork.who)
                    && at.unwrap_or(now).min(now) == fork.at
            }),
            Do::Rest { branch, rests } => self.any(
                |b| matches!(b, Body::BranchRested { id, rests: r } if (branch, rests) == (id, r)),
            ),
            Do::Archive { branch, why, merged } => self.any(|b| {
                matches!(b, Body::BranchArchived { id, why: w, merged: m }
                    if (branch, why, merged) == (id, w, m))
            }),
            // What of `with` was here already is in no event.
            Do::TakeOver { from, decision, with } => {
                let mut taken = self.events.iter().filter_map(|e| match &e.body {
                    Body::TakenOver { from, decision, .. } => Some((from, decision)),
                    _ => None,
                });
                taken.clone().any(|t| t == (from, decision))
                    && taken.all(|(f, d)| f == from && (d == decision || with.contains(d)))
            }
            _ => return None,
        })
    }

    /// What NyX saw, and what was read: by the kind alone.
    fn seen(&self, act: &Do) -> bool {
        self.any(|b| {
            matches!(
                (act, b),
                (Do::Inbox { .. }, Body::Delivered { .. } | Body::Acknowledged { .. })
                    | (Do::Ack { .. }, Body::Acknowledged { .. })
                    | (Do::Recall { .. }, Body::Recalled { .. })
                    | (Do::Interrupt, Body::Paused { .. } | Body::Lost { .. })
                    | (Do::Ring { .. }, Body::Rung { .. })
                    | (Do::Lost { .. }, Body::Lost { .. })
                    | (Do::Returned { .. }, Body::Returned { .. })
                    | (Do::Anew { .. }, Body::Replaced { .. })
                    | (Do::Known { .. }, Body::SureChanged { .. })
                    | (Do::Typed { .. }, Body::Noted { .. })
                    | (Do::TargetMoved { .. }, Body::TargetMoved { .. })
                    | (Do::Stray { .. }, Body::Strayed { .. })
                    | (Do::Trip { .. }, Body::Tripped { .. })
                    | (Do::TreeMade { .. }, Body::TreeMade { .. })
                    | (Do::TreeRemoved { .. }, Body::TreeRemoved { .. })
                    | (Do::JoinBegin { .. }, Body::JoinBegan { .. })
                    | (Do::JoinEnd { .. }, Body::JoinEnded { .. })
                    | (Do::ReviewBegin { .. }, Body::ReviewBegan { .. })
                    | (Do::ReviewEnd { .. }, Body::ReviewEnded { .. })
                    | (Do::LandFailed { .. }, Body::LandFailed { .. })
                    | (Do::Kept { .. }, Body::Kept { .. })
            )
        })
    }
}

/// What waits for the person since then.
fn waited(act: &Do, wants: &Wants) -> bool {
    match (wants, act) {
        (Wants::Act(then), _) => then.what == *act,
        (Wants::Seal { envelope, hash }, Do::Seal { envelope: e, answer }) => {
            e == envelope && answer.as_ref().is_none_or(|a| a.hash() == *hash)
        }
        _ => false,
    }
}

/// What was not said stayed as it was.
fn fits(said: &Wording, then: &Wording) -> bool {
    said.text == then.text
        && (said.met.is_none() || said.met == then.met)
        && (said.contract.is_none() || said.contract == then.contract)
}

fn added(p: &Point, b: &Body) -> bool {
    let Body::DecisionAdded { title, wording, rests_on, parents, turn, .. } = b else {
        return false;
    };
    let rest = p.turns.iter().skip(1).map(|t| &t.0);
    (&p.title, &p.wording, &p.rests_on, p.turns.first())
        == (title, wording, rests_on, turn.as_ref())
        && p.parents.iter().chain(rest).eq(parents)
}
