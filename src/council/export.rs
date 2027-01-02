//! One Markdown file of what a Council came to, for the repository: the objective, the
//! decisions with their reasons, the evidence in short and what stayed a concern. There is
//! no talk in it and no path of this Mac, and no name of a model unless it is asked for.

use std::fmt::Write;

use nyx_council::{Council, Decision, Say, SeatId, Visible};

/// The name of the file, from the objective.
pub fn name(council: &Council) -> String {
    let objective = council.main().objective().map(|objective| objective.text.as_str()).unwrap_or_default();
    let mut name = String::new();
    for c in objective.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            name.push(c);
        } else if !name.ends_with('-') && !name.is_empty() {
            name.push('-');
        }
        if name.len() >= 60 {
            break;
        }
    }
    let name = name.trim_matches('-');
    format!("{}.md", if name.is_empty() { council.id.as_str() } else { name })
}

/// One line, without what would be a heading or a list of its own.
fn line(text: &str) -> String {
    hide(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Takes the folders of this Mac out of a text.
fn hide(text: &str) -> String {
    text.split_inclusive(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '(' | ')' | ',' | ';' | '=' | ':'))
        .map(|word| {
            let end = word.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '(' | ')' | ',' | ';' | '=' | ':'));
            let local = ["/Users/", "/private/", "/var/", "/tmp/", "/home/", "/Volumes/", "~/"].iter().any(|root| end.starts_with(root));
            match end.trim_end_matches('/').rsplit('/').next().filter(|_| local) {
                Some(last) => format!("…/{last}{}", &word[end.len()..]),
                None => word.to_string(),
            }
        })
        .collect()
}

pub fn markdown(council: &Council, seen: &Visible<'_>, names: bool) -> String {
    let who = |seat: SeatId| if names { seen.name(seat) } else { format!("participant {seat}") };
    let mut out = String::new();
    let objective = seen.objective().map(|objective| objective.text.as_str()).unwrap_or_default();
    let _ = writeln!(out, "# {}\n", line(objective));
    let approval = seen.standing();
    let state = match (&approval.approval, approval.is_valid()) {
        (None, _) => "The plan was not approved.",
        (Some(_), true) => "The plan is approved as it stands here.",
        (Some(_), false) => "A plan was approved, and something of it changed since.",
    };
    let _ = writeln!(out, "{state}\n");
    let rows: Vec<&Decision> = seen.decisions().iter().filter(|d| seen.is_in_plan(d)).collect();
    let (settled, open): (Vec<_>, Vec<_>) = rows.into_iter().partition(|d| seen.word(d).is_settled());
    section(&mut out, "Decisions", &settled, seen, &who);
    section(&mut out, "Still open", &open, seen, &who);
    let mut concerns = String::new();
    for d in seen.decisions() {
        for stance in seen.seats().iter().filter_map(|seat| d.stance(seat.id)) {
            if let Some(concern) = stance.say.concern() {
                let _ = writeln!(concerns, "- {}: {} ({})", d.id, line(&seen.text(&concern.text)), who(stance.seat));
            }
        }
    }
    if !concerns.is_empty() {
        let _ = writeln!(out, "## Concerns\n\n{concerns}");
    }
    let mut evidence = String::new();
    for e in seen.evidence().filter(|e| !e.private) {
        let about: Vec<&str> = e.about.iter().map(|d| d.as_str()).collect();
        let about = if about.is_empty() { String::new() } else { format!(" (for {})", about.join(", ")) };
        let _ = writeln!(evidence, "- {}: {}{about}. {}", e.id, line(&seen.text(&e.title)), line(&seen.text(&e.shows)));
    }
    if !evidence.is_empty() {
        let _ = writeln!(out, "## Evidence\n\n{evidence}");
    }
    let _ = writeln!(out, "Exported from Council `{}`.", council.id);
    out
}

fn section(out: &mut String, title: &str, rows: &[&Decision], seen: &Visible<'_>, who: &dyn Fn(SeatId) -> String) {
    if rows.is_empty() {
        return;
    }
    let _ = writeln!(out, "## {title}\n");
    for d in rows {
        let _ = writeln!(out, "### {} {}\n\n{}\n", d.id, line(&seen.text(&d.title)), hide(&seen.text(d.text())));
        if let Some(ruling) = d.ruling.as_ref().filter(|ruling| d.now().is_some_and(|now| now.hash == ruling.revision)) {
            let why = ruling.why.as_deref().map(|why| format!(": {}", line(why))).unwrap_or_default();
            let _ = writeln!(out, "- Decided by the person, {}{why}", if ruling.yes { "yes" } else { "no" });
        }
        for stance in seen.seats().iter().filter_map(|seat| d.stance(seat.id)) {
            let said = match &stance.say {
                Say::Agree | Say::AgreeBut { .. } => "For it",
                Say::Object { .. } => "Against it",
                Say::Abstain => "No view",
            };
            let why = if stance.why.trim().is_empty() { String::new() } else { format!(": {}", line(&seen.text(&stance.why))) };
            let _ = writeln!(out, "- {said}, {}{why}", who(stance.seat));
        }
        out.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_folder_of_this_mac_gets_into_the_file() {
        assert_eq!(hide("see `/Users/x/work/nyx/src/a.rs:12`, and src/b.rs"), "see `…/a.rs:12`, and src/b.rs");
        assert_eq!(hide("cd ~/work/ && ls"), "cd …/work && ls");
        assert_eq!(hide("either /or not; 1/2"), "either /or not; 1/2");
    }
}
