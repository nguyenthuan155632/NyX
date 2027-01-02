//! What the `SKILL.md` of a skill of Codex says of it, and whether Codex takes it: it leaves
//! out one whose lines between `---` are no YAML, or have something else than a text for what
//! it reads. The rules are those of `skills/src/parser.rs` in its sources for 0.180.0.

use std::collections::HashMap;

use yaml_rust::parser::{Event, Parser};
use yaml_rust::scanner::TScalarStyle;

/// Longest name that Codex takes, without that of a plugin before it. There is no such end to
/// a description.
const NAME: usize = 64;

#[derive(Debug, PartialEq, Eq)]
pub struct Front {
    pub name: String,
    pub description: String,
}

impl Front {
    /// Of the file that begins with `text`, in the folder `called`. `None` when Codex has no
    /// such skill.
    pub fn of(text: &str, called: &str) -> Option<Self> {
        let front = between(text)?;
        let fields = Fields::read(&front).or_else(|| Fields::read(&mended(&front)?))?;
        let line = |text: Option<String>| text.map(|text| on_one_line(&text)).filter(|text| !text.is_empty());
        let name = line(fields.name).unwrap_or_else(|| on_one_line(called));
        (name.chars().count() <= NAME).then_some(Self { name, description: line(fields.description)? })
    }
}

fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn between(text: &str) -> Option<String> {
    let mut lines = text.lines();
    lines.next().filter(|line| line.trim() == "---")?;
    let mut front = Vec::new();
    for line in lines {
        if line.trim() == "---" {
            return Some(front.join("\n"));
        }
        front.push(line);
    }
    None
}

/// `front` with quotes around what people write without them, such as `Use when: always`.
/// `None` when there is nothing to mend.
fn mended(front: &str) -> Option<String> {
    let mut block: Option<usize> = None;
    let (mut lines, mut changed) = (Vec::new(), false);
    for line in front.lines() {
        let indent = line.chars().take_while(|c| *c == ' ').count();
        // The lines of a `|` or `>` are a text already.
        if block.is_some_and(|block| line.trim().is_empty() || indent > block) {
            lines.push(line.to_string());
            continue;
        }
        block = None;
        let with_quotes = line.split_once(':').filter(|(key, value)| !key.trim().is_empty() && value.chars().next().is_none_or(char::is_whitespace)).and_then(|(key, value)| {
            let start = value.trim_start();
            let (text, remark) = start.split_at(remark(start));
            match text.chars().next()? {
                '|' | '>' => block = Some(indent),
                '\'' | '"' => {}
                first if has_colon(text) || (matches!(first, '[' | '{' | '@' | '`') && events(text).is_none()) => {
                    let space = &value[..value.len() - start.len()];
                    return Some(format!("{key}:{space}'{}'{remark}", text.replace('\'', "''")));
                }
                _ => {}
            }
            None
        });
        changed |= with_quotes.is_some();
        lines.push(with_quotes.unwrap_or_else(|| line.to_string()));
    }
    changed.then(|| lines.join("\n"))
}

/// Where the text of `value` ends, and the space before its `# remark` begins.
fn remark(value: &str) -> usize {
    let begins = value.char_indices().find(|(at, c)| *c == '#' && value[..*at].chars().next_back().is_none_or(char::is_whitespace));
    value[..begins.map_or(value.len(), |(at, _)| at)].trim_end().len()
}

fn has_colon(text: &str) -> bool {
    text.char_indices().any(|(at, c)| c == ':' && text[at + 1..].starts_with(char::is_whitespace))
}

/// What the one document in `text` consists of. `None` when it is no YAML.
fn events(text: &str) -> Option<Vec<Event>> {
    if text.contains(|c: char| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{85}')) {
        return None;
    }
    let (mut parser, mut events) = (Parser::new(text.chars()), Vec::new());
    loop {
        match parser.next().ok()?.0 {
            Event::StreamStart | Event::DocumentStart if events.is_empty() => {}
            // Of a second document.
            Event::DocumentStart => return None,
            Event::DocumentEnd => {}
            Event::StreamEnd => return Some(events),
            event => events.push(event),
        }
    }
}

/// What Codex reads. `short-description` is in `metadata`, and is only looked at for what is
/// wrong with it.
#[derive(Default)]
struct Fields {
    name: Option<String>,
    description: Option<String>,
}

/// The events of a document, and where the next one is.
struct Nodes {
    events: Vec<Event>,
    anchors: HashMap<usize, usize>,
    at: usize,
}

impl Fields {
    fn read(front: &str) -> Option<Self> {
        let events = events(front)?;
        let anchor = |(at, event): (usize, &Event)| match event {
            Event::Scalar(_, _, id, _) | Event::SequenceStart(id) | Event::MappingStart(id) if *id > 0 => Some((*id, at)),
            _ => None,
        };
        let anchors = events.iter().enumerate().filter_map(anchor).collect();
        let (mut fields, mut nodes) = (Self::default(), Nodes { events, anchors, at: 0 });
        nodes.table(&["name", "description", "metadata"], &mut |nodes, key| {
            match key {
                "name" => fields.name = nodes.text()?,
                "description" => fields.description = nodes.text()?,
                _ => nodes.table(&["short-description"], &mut |nodes, _| nodes.text().map(|_| ()))?,
            }
            Some(())
        })?;
        Some(fields)
    }
}

/// Each is `None` when there is something else, which Codex does not take.
impl Nodes {
    fn next(&mut self) -> Option<&Event> {
        self.at += 1;
        self.events.get(self.at - 1)
    }

    /// Does `then` where the next node is, also when that is the name of another one.
    fn there<T>(&mut self, then: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let Event::Alias(id) = self.events.get(self.at)? else { return then(self) };
        let after = self.at + 1;
        self.at = *self.anchors.get(id)?;
        let found = then(self);
        self.at = after;
        found
    }

    /// The next node as a text, and no text when it is empty.
    fn text(&mut self) -> Option<Option<String>> {
        self.there(|nodes| match nodes.next()? {
            Event::Scalar(text, TScalarStyle::Plain, ..) if matches!(&**text, "" | "~" | "null" | "Null" | "NULL") => Some(None),
            Event::Scalar(text, ..) => Some(Some(text.clone())),
            _ => None,
        })
    }

    /// The next node as a table: `take` has to take what there is for each of `known`, which
    /// are there once. What else is in it may be anything.
    fn table(&mut self, known: &[&str], take: &mut dyn FnMut(&mut Self, &str) -> Option<()>) -> Option<()> {
        self.there(|nodes| {
            match nodes.next()? {
                Event::MappingStart(_) => {}
                Event::Scalar(text, TScalarStyle::Plain, ..) if matches!(&**text, "" | "~") => return Some(()),
                _ => return None,
            }
            let mut seen = Vec::new();
            while !matches!(nodes.events.get(nodes.at)?, Event::MappingEnd) {
                let key = nodes.there(|nodes| if let Event::Scalar(key, ..) = nodes.next()? { Some(key.clone()) } else { None })?;
                match known.iter().find(|known| **known == key) {
                    Some(key) if seen.contains(key) => return None,
                    Some(key) => {
                        seen.push(*key);
                        take(nodes, key)?;
                    }
                    None => nodes.skip()?,
                }
            }
            nodes.at += 1;
            Some(())
        })
    }

    fn skip(&mut self) -> Option<()> {
        let mut deep = 0usize;
        loop {
            match self.next()? {
                Event::SequenceStart(_) | Event::MappingStart(_) => deep += 1,
                Event::SequenceEnd | Event::MappingEnd => deep = deep.checked_sub(1)?,
                _ => {}
            }
            if deep == 0 {
                return Some(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_takes_the_skill_of_the_council() {
        let front = Front::of(include_str!("../../../../skills/nyx-council/SKILL.md"), "nyx-council").unwrap();
        assert_eq!(front.name, "nyx-council");
        assert!(front.description.contains("the tool `council`") && front.description.ends_with("and why."), "{}", front.description);
    }
}
