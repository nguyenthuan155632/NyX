//! The lines between `---` at the start of a command's file, or of a skill's. That is
//! YAML, of which people write little here: a word and a text, in quotes or not, on one
//! line or on several. What is anything else is left out.

/// What the file says of the command. The rest of it is what the agent is told, and
/// no concern of anybody else.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Front {
    /// Codex calls a skill by this, and Claude Code by its folder.
    pub name: Option<String>,
    pub description: Option<String>,
    pub argument_hint: Option<String>,
    /// It is only for the agent, and not to be typed.
    pub hidden: bool,
}

impl Front {
    /// Of the file that begins with `text`. One whose lines do not end in `text` has none:
    /// what comes after them must not be taken for them.
    pub fn of(text: &str) -> Self {
        let mut front = Self::default();
        let Some(lines) = between(text) else { return front };
        let mut lines = lines.into_iter().peekable();
        while let Some(line) = lines.next() {
            let Some((key, first)) = line.split_once(':').filter(|(key, _)| !key.starts_with(char::is_whitespace)) else { continue };
            let mut parts = vec![first.trim()];
            while let Some(more) = lines.next_if(|line| line.is_empty() || line.starts_with([' ', '\t'])) {
                parts.push(more.trim());
            }
            let value = value(&parts);
            match key.trim() {
                "name" => front.name = value,
                "description" => front.description = value,
                "argument-hint" => front.argument_hint = value,
                "user-invocable" => front.hidden = value.is_some_and(|value| value.eq_ignore_ascii_case("false")),
                _ => {}
            }
        }
        front
    }
}

fn between(text: &str) -> Option<Vec<&str>> {
    let mut lines = text.trim_start_matches('\u{feff}').lines().map(str::trim_end);
    if lines.next()? != "---" {
        return None;
    }
    let mut front = Vec::new();
    for line in lines {
        if line == "---" {
            return Some(front);
        }
        front.push(line);
    }
    None
}

/// The text of `parts`, what stands after the word and in the lines that belong to it.
fn value(parts: &[&str]) -> Option<String> {
    let (first, rest) = parts.split_first()?;
    // `>` and `|`, with how the lines are joined: they are shown on one either way.
    let block = first.starts_with(['>', '|']) && first[1..].trim_start_matches(['+', '-', '1', '2', '3', '4', '5', '6', '7', '8', '9']).trim().is_empty();
    let text = if block { rest.join(" ") } else { parts.join(" ") };
    let text = text.trim();
    let text = match text.chars().next() {
        _ if block => text.into(),
        Some('"') => quoted(text)?,
        Some('\'') => text[1..].strip_suffix('\'')?.replace("''", "'"),
        _ => text.split_once(" #").map_or(text, |(text, _)| text.trim_end()).into(),
    };
    (!text.trim().is_empty()).then_some(text)
}

/// What is between double quotes. Of the characters written with a `\` only those are
/// read that people use.
fn quoted(text: &str) -> Option<String> {
    let (mut out, mut chars) = (String::new(), text[1..].chars());
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' | 't' | 'r' => out.push(' '),
                c @ ('"' | '\\' | '/') => out.push(c),
                c => out.extend(['\\', c]),
            },
            c => out.push(c),
        }
    }
}
