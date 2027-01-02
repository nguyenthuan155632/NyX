//! Rows of the plan and tasks, out of sealed answers. NyX compares no texts:
//! it puts together what each said alone, by fixed rules.

use std::collections::{BTreeMap, BTreeSet};

use crate::claim::{Claim, ClaimKind};
use crate::decide::Work;
use crate::decision::{Joined, Wording};
use crate::envelope::{Answer, Asked, Envelope, Piece, Relation, Same};
use crate::event::Body;
use crate::ids::{ClaimId, EnvelopeId, SeatId, TaskId, TurnId};
use crate::task::{Task, TaskState};

/// What a group of claims is together, the worst of its pairs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Pair {
    Same,
    Part,
    Conflicts { mistaken: bool },
}

/// The table of the living plan. Who does not name a pair that the other names
/// has not seen that it is there, so what differs is asked first.
fn pair(one: Option<Same>, other: Option<Same>) -> Pair {
    match (one, other) {
        (Some(Same::Same), Some(Same::Same)) => Pair::Same,
        (Some(Same::Conflicts), Some(Same::Same)) | (Some(Same::Same), Some(Same::Conflicts)) => {
            Pair::Conflicts { mistaken: true }
        }
        (Some(Same::Conflicts), _) | (_, Some(Same::Conflicts)) => {
            Pair::Conflicts { mistaken: false }
        }
        _ => Pair::Part,
    }
}

struct Group {
    claims: Vec<ClaimId>,
    is: Option<Pair>,
    title: Option<String>,
}

/// Puts claims together that some map names as a pair.
fn groups(order: &[ClaimId], maps: &[(SeatId, &[Relation])]) -> Vec<Group> {
    let mut pairs: BTreeMap<(&ClaimId, &ClaimId), [Option<Same>; 2]> = BTreeMap::new();
    let mut titles: BTreeMap<&ClaimId, &String> = BTreeMap::new();
    for r in maps.iter().flat_map(|(_, map)| map.iter()) {
        if !order.contains(&r.mine) || !order.contains(&r.theirs) {
            continue;
        }
        let first = r.mine < r.theirs;
        let key = if first { (&r.mine, &r.theirs) } else { (&r.theirs, &r.mine) };
        pairs.entry(key).or_default()[usize::from(!first)] = Some(r.is);
        if let Some(title) = &r.title {
            titles.entry(key.0).or_insert(title);
        }
    }
    let mut of: BTreeMap<&ClaimId, usize> = order.iter().enumerate().map(|(i, c)| (c, i)).collect();
    for (one, other) in pairs.keys() {
        let (a, b) = (of[one], of[other]);
        of.values_mut().filter(|g| **g == a.max(b)).for_each(|g| *g = a.min(b));
    }
    let mut out = Vec::new();
    for (i, first) in order.iter().enumerate() {
        let claims: Vec<ClaimId> = order.iter().filter(|c| of[c] == i).cloned().collect();
        if claims.is_empty() {
            continue;
        }
        let mine = pairs.iter().filter(|(k, _)| of[k.0] == i);
        let is = mine.map(|(_, said)| pair(said[0], said[1])).max();
        let title = claims.iter().find_map(|c| titles.get(c)).map(|t| (*t).clone());
        debug_assert_eq!(claims.first(), Some(first));
        out.push(Group { claims, is, title });
    }
    out
}

impl Work<'_> {
    /// Claims that may become rows: those that are not held back, the older
    /// proposal first.
    fn claims_of(&self, e: &Envelope) -> Vec<(SeatId, Claim)> {
        let mut all: Vec<_> = e.proposals().collect();
        all.sort_by_key(|(seat, _)| (e.sealed.get(seat).map_or(0, |s| s.at), *seat));
        let free = |seat: &SeatId, c: &Claim| {
            !e.held_back.get(seat).is_some_and(|held| held.contains(&c.id))
        };
        let claims = all.into_iter().flat_map(|(seat, p)| p.claims.iter().map(move |c| (seat, c)));
        claims.filter(|(seat, c)| free(seat, c)).map(|(seat, c)| (seat, c.clone())).collect()
    }

    /// Joins the maps of all by the rules, and makes the rows.
    pub fn join_maps(&mut self, maps: &Envelope) {
        let last = self.s().envelopes.iter().rev();
        let Some(proposals) =
            last.into_iter().find(|e| e.asks == Asked::Proposal && e.is_open() && e.at < maps.at)
        else {
            return;
        };
        let claims = self.claims_of(&proposals.clone());
        let said: Vec<(SeatId, &[Relation])> = maps
            .answers
            .iter()
            .filter_map(|(seat, a)| match a {
                Answer::Map(map) => Some((*seat, map.as_slice())),
                _ => None,
            })
            .collect();
        self.make_rows(&claims, &said);
    }

    pub fn rows_of_one(&mut self, proposals: &Envelope) {
        let claims = self.claims_of(proposals);
        self.make_rows(&claims, &[]);
    }

    /// A proposal that came when the others were open adds what only it has.
    pub fn rows_of_late(&mut self, id: &EnvelopeId, seat: SeatId) {
        let Some(e) = self.s().envelope(id).cloned() else {
            return;
        };
        let mut claims = self.claims_of(&e);
        claims.retain(|c| c.0 == seat);
        self.make_rows(&claims, &[]);
    }

    fn make_rows(&mut self, claims: &[(SeatId, Claim)], maps: &[(SeatId, &[Relation])]) {
        let order: Vec<ClaimId> = claims.iter().map(|(_, c)| c.id.clone()).collect();
        for group in groups(&order, maps) {
            let mine: Vec<&(SeatId, Claim)> =
                claims.iter().filter(|(_, c)| group.claims.contains(&c.id)).collect();
            let Some((seat, oldest)) = mine.first().copied() else {
                continue;
            };
            // A risk or an alternative is a row only if another one named it.
            if mine.len() == 1 && !oldest.kind.is_point() {
                continue;
            }
            let joined = match group.is {
                None => Joined::Only(*seat),
                Some(Pair::Same) => Joined::Same,
                Some(Pair::Part) => Joined::Part,
                Some(Pair::Conflicts { mistaken }) => Joined::Disputed { mistaken },
            };
            // Who made the older claim writes the shared wording. Where they
            // mean the same, it has written it already.
            let asks = oldest.kind == ClaimKind::Question;
            let words = matches!(joined, Joined::Same | Joined::Only(_)) && !asks;
            let mut by_seat: BTreeMap<SeatId, Vec<ClaimId>> = BTreeMap::new();
            for (seat, claim) in &mine {
                by_seat.entry(*seat).or_default().push(claim.id.clone());
            }
            let title = group.title.or_else(|| mine.iter().find_map(|(_, c)| c.about.clone()));
            self.by_rule(Body::DecisionAdded {
                id: self.next_decision(false),
                title: title.unwrap_or_else(|| title_of(oldest)),
                wording: words.then(|| Wording::of(oldest.text.clone())),
                rests_on: Vec::new(),
                claims: by_seat,
                joined: Some(joined),
                parents: group.claims.iter().map(|c| c.0.clone()).collect(),
                turn: None::<TurnId>,
                origin: None,
                misses: Vec::new(),
                suggested: false,
            });
        }
    }

    /// Joins the cuts of all: who is given a piece by all has it, and for the
    /// rest the person says who does it.
    pub fn join_splits(&mut self, e: &Envelope) {
        let cuts: Vec<(SeatId, &Vec<Piece>)> = e
            .answers
            .iter()
            .filter_map(|(seat, a)| match a {
                Answer::Split(pieces) => Some((*seat, pieces)),
                _ => None,
            })
            .collect();
        // The same piece in several cuts: what it carries out is the same, or
        // what it is called.
        let same = |a: &Piece, b: &Piece| {
            let on = |p: &Piece| -> BTreeSet<String> {
                p.carries_out.iter().chain(&p.contracts).map(|d| d.0.clone()).collect()
            };
            let (one, other) = (on(a), on(b));
            (!one.is_empty() && one == other) || crate::guard::same_words(&a.title, &b.title)
        };
        let mut groups: Vec<Vec<(SeatId, &Piece)>> = Vec::new();
        for (seat, pieces) in &cuts {
            for piece in pieces.iter() {
                let fits = groups.iter_mut().find(|g| {
                    g.iter().all(|(s, _)| s != seat) && g.iter().any(|(_, p)| same(p, piece))
                });
                match fits {
                    Some(group) => group.push((*seat, piece)),
                    None => groups.push(vec![(*seat, piece)]),
                }
            }
        }
        let first = self.now.counts.tasks + 1;
        let id = |n: usize| TaskId(format!("t{}", first + n as u32));
        let named = |seat: SeatId, key: &str| {
            groups.iter().position(|g| g.iter().any(|(s, p)| *s == seat && p.key == key))
        };
        let mut tasks: Vec<Task> = Vec::new();
        for (n, group) in groups.iter().enumerate() {
            let (_, lead) = group[0];
            let owner = lead.owner.filter(|o| {
                group.len() == cuts.len() && group.iter().all(|(_, p)| p.owner == Some(*o))
            });
            let list = |of: fn(&Piece) -> &Vec<String>| {
                let mut all: Vec<String> = Vec::new();
                for text in group.iter().flat_map(|(_, p)| of(p)) {
                    if !all.contains(text) {
                        all.push(text.clone());
                    }
                }
                all
            };
            let mut on: BTreeSet<usize> = BTreeSet::new();
            for (seat, piece) in group {
                on.extend(piece.needs.iter().filter_map(|k| named(*seat, k)));
            }
            // Two cuts can want it the other way round. The first one counts.
            on.retain(|m| *m != n && !reaches(&tasks, *m, &id(n)));
            tasks.push(Task {
                id: id(n),
                title: lead.title.clone(),
                owner,
                carries_out: lead.carries_out.clone(),
                needs: on.into_iter().map(id).collect(),
                area: list(|p| &p.area),
                contracts: lead.contracts.clone(),
                done_when: list(|p| &p.done_when),
                state: if owner.is_some() { TaskState::Ready } else { TaskState::Open },
                ..Task::default()
            });
        }
        for task in tasks {
            self.by_rule(Body::TaskAdded { task });
        }
    }
}

/// If task number `from` needs `to`, at any depth, as far as they are made.
fn reaches(tasks: &[Task], from: usize, to: &TaskId) -> bool {
    let Some(from) = tasks.get(from) else {
        return false;
    };
    let (mut next, mut seen) = (vec![&from.id], BTreeSet::new());
    while let Some(id) = next.pop() {
        if id == to {
            return true;
        }
        if seen.insert(id) {
            next.extend(tasks.iter().filter(|t| t.id == *id).flat_map(|t| &t.needs));
        }
    }
    false
}

/// A title is never an answer, as that would decide. So where nobody said what
/// a claim is about, it only names the claim.
fn title_of(claim: &Claim) -> String {
    let kind = match claim.kind {
        ClaimKind::Solution => "Solution",
        ClaimKind::Assumption => "Assumption",
        ClaimKind::Risk => "Risk",
        ClaimKind::Alternative => "Alternative",
        ClaimKind::Need => "Need",
        ClaimKind::Question => {
            return claim
                .text
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(crate::limits::MAX_TITLE)
                .collect();
        }
    };
    format!("{kind} {}", claim.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relation(mine: &str, theirs: &str, is: Same) -> Relation {
        Relation { mine: mine.into(), theirs: theirs.into(), is, title: None }
    }

    #[test]
    fn two_maps_are_joined_by_the_table() {
        use Same::{Conflicts, Part, Same as Is};
        let cases = [
            (Some(Is), Some(Is), Pair::Same),
            (Some(Is), Some(Part), Pair::Part),
            (Some(Is), Some(Conflicts), Pair::Conflicts { mistaken: true }),
            (Some(Part), Some(Part), Pair::Part),
            (Some(Conflicts), Some(Conflicts), Pair::Conflicts { mistaken: false }),
            (Some(Conflicts), Some(Part), Pair::Conflicts { mistaken: false }),
            (Some(Conflicts), None, Pair::Conflicts { mistaken: false }),
            (Some(Is), None, Pair::Part),
        ];
        for (one, other, is) in cases {
            assert_eq!(pair(one, other), is, "{one:?} {other:?}");
            assert_eq!(pair(other, one), is, "{other:?} {one:?}");
        }
    }

    #[test]
    fn three_maps_make_one_row_of_three_claims() {
        let order: Vec<ClaimId> = ["a.1", "a.2", "b.1", "c.1"].map(Into::into).to_vec();
        let a = [relation("a.1", "b.1", Same::Same), relation("a.1", "c.1", Same::Same)];
        let b = [relation("b.1", "a.1", Same::Same), relation("b.1", "c.1", Same::Conflicts)];
        let c = [relation("c.1", "a.1", Same::Same), relation("c.1", "b.1", Same::Same)];
        let all = [(SeatId::A, &a[..]), (SeatId::B, &b[..]), (SeatId::nth(2).unwrap(), &c[..])];
        let groups = groups(&order, &all);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].claims, ["a.1".into(), "b.1".into(), "c.1".into()]);
        assert_eq!(groups[0].is, Some(Pair::Conflicts { mistaken: true }));
        assert_eq!((groups[1].claims.len(), groups[1].is), (1, None));
    }
}
