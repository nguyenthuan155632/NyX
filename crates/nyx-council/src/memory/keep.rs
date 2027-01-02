//! What of a Council is kept: what the person approved, when it was landed or
//! the Council was closed. A plan that was given up is no knowledge, and no
//! private word goes there.

use std::collections::BTreeMap;

use crate::claim::ClaimKind;
use crate::council::Council;
use crate::decision::Decision;
use crate::guard::same_words;
use crate::ids::{BranchId, DecisionId, MemId, Millis};
use crate::memory::{MemState, Remembered, Short};
use crate::plan::Standing;
use crate::refs::Ref;
use crate::stance::{Say, Stance};
use crate::state::State;

pub const MAX_WORDS: usize = 12;
const MAX_FILES: usize = 40;

impl Council {
    /// The records of one branch, for the person to look at: single ones can be
    /// taken out. `words` is what the agents gave for each; `first` is the
    /// number of the next record. One that came from the memory and is as it
    /// was there is not made again.
    pub fn to_remember(
        &self,
        branch: &BranchId,
        words: &BTreeMap<DecisionId, Vec<String>>,
        first: u32,
        at: Millis,
    ) -> Vec<Remembered> {
        let Some(s) = self.state(branch) else { return Vec::new() };
        if s.landed.is_none() && !self.closed {
            return Vec::new();
        }
        let standing = Standing::of(self, s);
        let rows = s.decisions.iter().filter(|d| {
            s.is_in_plan(d)
                && !d.later
                && standing.is_good(d.id.as_str())
                && !s.kept.iter().any(|(k, _)| *k == d.id)
                && !is_from_memory(d)
        });
        rows.enumerate()
            .map(|(i, d)| {
                let n = first.saturating_add(i as u32);
                let words = words.get(&d.id).into_iter().flatten();
                let now = d.now();
                Remembered {
                    id: MemId(format!("m{n}")),
                    title: d.title.clone(),
                    wording: d.text().to_owned(),
                    why: why(s, d),
                    rejected: rejected(s, d),
                    stances: stances(s, d),
                    ruling: d.ruling.clone(),
                    evidence: evidence(s, d),
                    files: files(s, d),
                    words: words.take(MAX_WORDS).cloned().collect(),
                    reopen_if: d.wires.iter().map(|w| w.watch.clone()).collect(),
                    state: MemState::Stands,
                    from: (
                        self.id.clone(),
                        d.id.clone(),
                        now.map(|r| r.hash.clone()).unwrap_or_default(),
                    ),
                    at,
                }
            })
            .collect()
    }
}

fn is_from_memory(d: &Decision) -> bool {
    d.origin.as_deref().is_some_and(|o| crate::ids::is_numbered(o, "m")) && d.revisions.len() == 1
}

/// The reason of the claim it was made of, or of who ruled or agreed.
fn why(s: &State, d: &Decision) -> String {
    if let Some(why) = d.ruling.as_ref().and_then(|r| r.why.clone()) {
        return why;
    }
    let claims = d.claims.values().flatten().filter_map(|c| s.claim(c.as_str()));
    let own = claims.filter(|(_, c)| same_words(&c.text, d.text())).map(|(_, c)| c.why.clone());
    let signed =
        s.seats.iter().filter_map(|m| d.stance(m.id)).filter(|x| x.say.is_yes() && !x.guided);
    own.chain(signed.map(|x| x.why.clone())).find(|w| !w.is_empty()).unwrap_or_default()
}

fn rejected(s: &State, d: &Decision) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut add = |what: &str, why: &str| {
        if !what.is_empty() && !same_words(what, d.text()) && !out.iter().any(|(w, _)| w == what) {
            out.push((what.to_owned(), why.to_owned()));
        }
    };
    let against = |d: &Decision, hash: &crate::ids::Hash| {
        let no = |x: &&Stance| x.say.is_no() && x.revision == *hash && !x.guided;
        d.stances.iter().filter(no).map(|x| x.why.clone()).next().unwrap_or_default()
    };
    // What the others had claimed for this point.
    for (_, c) in d.claims.values().flatten().filter_map(|c| s.claim(c.as_str())) {
        add(&c.text, "");
    }
    // Alternatives that stood below one of these claims, or are about it.
    for (_, p) in s.envelopes.iter().flat_map(|e| e.proposals()) {
        let mut mine = false;
        for c in &p.claims {
            if s.held_back(&c.id).is_some() {
                continue;
            }
            if c.kind.is_point() {
                mine = d.claims.values().flatten().any(|id| *id == c.id);
            } else if c.kind == ClaimKind::Alternative {
                let about = c.about.as_ref().map(|a| same_words(a, &d.title));
                if about.unwrap_or(mine) {
                    add(&c.text, &c.why);
                }
            }
        }
    }
    for r in d.revisions.iter().rev().skip(1) {
        let why = against(d, &r.hash);
        // A wording that nobody spoke against was only put better later.
        if !why.is_empty() {
            add(&r.wording.text, &why);
        }
    }
    for old in s.decisions.iter().filter(|o| o.replaced_by.as_ref() == Some(&d.id)) {
        let why = old.now().map(|r| against(old, &r.hash)).unwrap_or_default();
        add(old.text(), &why);
    }
    for rival in &d.rivals {
        add(&rival.wording.text, "");
    }
    out
}

fn stances(s: &State, d: &Decision) -> Vec<(String, Say, Option<String>)> {
    let each = s.seats.iter().filter_map(|seat| Some((seat, d.stance(seat.id)?)));
    each.map(|(seat, x)| {
        let kept = match &x.say {
            // What was written after private advice may have some of it.
            _ if x.guided => None,
            Say::AgreeBut { concern } => Some(concern.text.clone()),
            Say::Object { .. } => Some(x.why.clone()).filter(|w| !w.is_empty()),
            _ => None,
        };
        let say = match &x.say {
            Say::AgreeBut { .. } if x.guided => Say::Agree,
            say => say.clone(),
        };
        (seat.agent.name().to_owned(), say, kept)
    })
    .collect()
}

fn evidence(s: &State, d: &Decision) -> Vec<Short> {
    let about = s.evidence.iter().filter(|e| !e.private && e.about.contains(&d.id));
    about
        .map(|e| Short {
            what: e.title.clone(),
            result: e.shows.clone(),
            command: e.command.clone(),
            commit: e.checks.as_ref().map(|c| c.commit.clone()),
        })
        .collect()
}

fn files(s: &State, d: &Decision) -> Vec<String> {
    let tasks = s.tasks.iter().filter(|t| t.grounds().any(|g| *g == d.id));
    let areas = tasks.flat_map(|t| t.area.iter().map(String::as_str));
    let claims = d.claims.values().flatten().filter_map(|c| s.claim(c.as_str()));
    let cited = claims.flat_map(|(_, c)| c.evidence.iter());
    let signed = d.stances.iter().flat_map(|x| x.because.iter());
    let cited = cited.chain(signed).filter_map(Ref::file);
    let mut out: Vec<String> = Vec::new();
    for file in d.files().chain(areas).chain(cited) {
        if out.len() < MAX_FILES && !out.iter().any(|f| f == file) {
            out.push(file.to_owned());
        }
    }
    out
}
