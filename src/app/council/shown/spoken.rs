//! The view as a list of what is there, in the order it is read: for an
//! accessibility tree, and for `nyx council read`.

use crate::ui::council::{Approved, Button, CouncilAct, CouncilView, FieldView, StanceView};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Heading,
    Text,
    Alert,
    Button,
    Field,
    /// A row of the plan.
    Row,
    /// Something that was said.
    Turn,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spoken {
    pub role: Role,
    pub name: String,
    /// "disputed, needs you, selected".
    pub state: String,
    pub act: Option<CouncilAct>,
}

fn of(role: Role, name: impl Into<String>, state: impl Into<String>) -> Spoken {
    Spoken { role, name: name.into(), state: state.into(), act: None }
}

fn button(b: &Button) -> Spoken {
    Spoken { act: (!b.off).then(|| b.act.clone()), ..of(Role::Button, &b.text, if b.off { "not now" } else { "" }) }
}

fn field(f: &FieldView) -> Spoken {
    let act = CouncilAct::Write(f.id, None);
    let name = f.receivers.iter().find(|r| r.2 == f.to).map_or_else(|| f.hint.clone(), |r| format!("{}: {}", r.0, f.hint));
    Spoken { act: Some(act), ..of(Role::Field, name, &f.edit.text) }
}

impl CouncilView {
    /// What is there, with its role, name and state. Signs are words here.
    pub fn spoken(&self) -> Vec<Spoken> {
        let mut out = vec![of(Role::Heading, "Council", &self.head.line)];
        for n in &self.notices {
            out.push(of(Role::Alert, &n.text, n.sentence.clone().unwrap_or_default()));
            out.extend(n.buttons.iter().map(button));
        }
        if let Some(n) = &self.needs {
            out.push(of(Role::Alert, &n.text, if n.urgent { "needs you" } else { "" }));
            out.extend(n.buttons.iter().map(button));
        }
        for n in 0..self.lanes.len() {
            let l = &self.lanes[n];
            let now = l.now.as_ref().map_or_else(String::new, |now| format!(", {now}"));
            out.push(of(Role::Text, &l.name, format!("{}{now}", l.state)));
        }
        for r in &self.rows {
            // The first word is the sign, for those who see it.
            let mut state = r.words.split_once(' ').map_or("", |(_, words)| words).to_owned();
            let extra = [
                (r.needs_you, "needs you"),
                (r.approved == Approved::Yes, "approved"),
                (r.approved == Approved::Changed, "changed since the approval"),
                (r.approved == Approved::Waits, "waits for an approval"),
                (r.selected, "selected"),
            ];
            for (_, words) in extra.iter().filter(|(is, _)| *is) {
                state.push_str(", ");
                state.push_str(words);
            }
            let act = if r.folded > 0 { CouncilAct::Unfold } else { CouncilAct::Select(r.id.clone()) };
            out.push(Spoken { act: Some(act), ..of(Role::Row, &r.title, state) });
        }
        if let Some(t) = &self.topic {
            out.push(of(Role::Heading, &t.title, t.words.split_once(' ').map_or("", |(_, words)| words)));
            out.extend(t.warns.iter().map(|w| of(Role::Alert, w, "")));
            out.extend(t.wording.iter().map(|w| of(Role::Text, w, "")));
            out.extend(t.stances.iter().map(|s: &StanceView| of(Role::Text, format!("{} {}", self.who(s.lane).0, s.words), s.why.clone().unwrap_or_default())));
            out.extend(t.buttons.iter().map(button));
        }
        for t in &self.talk.turns {
            let who = match t.by {
                crate::ui::council::By::Lane(n) => self.who(n).0.to_owned(),
                crate::ui::council::By::You => "You".into(),
                crate::ui::council::By::Whisper(n) => format!("You, to {} only", self.who(n).0),
                crate::ui::council::By::Asks(n) => format!("{}, to you only", self.who(n).0),
                crate::ui::council::By::Nyx => "NyX".into(),
            };
            out.push(Spoken { act: Some(CouncilAct::SelectTurn(t.id.clone())), ..of(Role::Turn, who, &t.text) });
        }
        out.extend(self.field.iter().map(field));
        out
    }
}
