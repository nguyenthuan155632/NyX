//! The commands of Claude Code in its transcript (`/compact`, or one the person made),
//! which it writes in marks, and what one of its own printed. So are those of the shell
//! that the person typed after a `!`.

use serde_json::{Map, Value};

use super::Row;
use super::queue::{From, QueueNews};
use crate::commands::is_name;

const NAME: &str = "command-name";
const PRINTED: [&str; 4] = ["local-command-stdout", "local-command-stderr", "bash-stdout", "bash-stderr"];
const SHELL: &str = "bash-input";
const NO_SUCH: &str = "Unknown command: ";

/// The command in `text`, as the person typed it.
pub(super) fn typed(text: &str) -> Option<String> {
    let text = text.trim_start();
    if text.starts_with("<bash-input>") {
        return inside(text, SHELL).map(|command| format!("! {}", command.trim()));
    }
    if !text.starts_with("<command-name>") && !text.starts_with("<command-message>") {
        return None;
    }
    let name = inside(text, NAME)?.trim();
    let name = name.strip_prefix('/').unwrap_or(name);
    let args = inside(text, "command-args").unwrap_or_default().trim();
    is_name(name).then(|| format!("/{name} {args}").trim_end().to_string())
}

/// What a command printed in the terminal, when `text` is that and it is anything.
pub(super) fn printed(text: &str) -> Option<String> {
    let text = text.trim();
    let is = |mark: &&str| text.strip_prefix('<').and_then(|text| text.strip_prefix(*mark)).is_some_and(|text| text.starts_with('>'));
    let mark = PRINTED.into_iter().find(is)?;
    // Of the shell both are in one line.
    let both = match text.split_once("</bash-stdout><bash-stderr>") {
        Some((out, err)) if mark == "bash-stdout" => {
            let (out, err) = (out.strip_prefix("<bash-stdout>")?, err.strip_suffix("</bash-stderr>").unwrap_or(err));
            if out.is_empty() { err.to_string() } else { format!("{}\n{err}", out.trim_end_matches('\n')) }
        }
        _ => inside(text, mark)?.to_string(),
    };
    let plain = plain(&both);
    let lines: Vec<&str> = plain.lines().map(str::trim_end).collect();
    let said = lines.join("\n");
    let said = said.trim_matches('\n');
    match said.trim() {
        "" => None,
        one if !one.contains('\n') => Some(one.into()),
        // It is laid out for a terminal.
        _ => Some(format!("{0}\n{said}\n{0}", fence(said))),
    }
}

/// What a line of type `system` says: a command, what it printed, or that there is
/// none of that name. That is all there is of one that waited.
pub(super) fn of_system(id: &str, top: &Map<String, Value>) -> Vec<Row> {
    let text = |key: &str| top.get(key).and_then(Value::as_str);
    let (Some(kind), Some(text)) = (text("subtype"), text("content")) else { return Vec::new() };
    let message = |markdown| Row::Message { id: id.into(), markdown };
    let row = match kind {
        "local_command" => typed(text).map(|text| Row::Prompt { id: id.into(), text, pictures: Vec::new(), from: From::Unsaid, at: None }).or_else(|| printed(text).map(message)),
        "informational" => text.strip_prefix(NO_SUCH).map(|_| message(plain(text))),
        _ => None,
    };
    let ended = text.strip_prefix(NO_SUCH).map(|name| Row::Queue(QueueNews::Settled { text: name.trim().into() }));
    ended.filter(|_| row.is_some()).into_iter().chain(row).collect()
}

/// What stands between `<mark>` and the last `</mark>`: a person can write one too.
fn inside<'a>(text: &'a str, mark: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&*format!("<{mark}>"))?;
    let close = format!("</{mark}>");
    // Only what comes last is written by a person or a program.
    let (inside, _) = if mark == NAME { rest.split_once(&*close) } else { rest.rsplit_once(&*close) }?;
    Some(inside)
}

/// More `` ` `` than stand together in `text`, so that it ends where it should.
fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

/// `text` without what tells a terminal how to show it.
fn plain(text: &str) -> String {
    let (mut out, mut chars) = (String::with_capacity(text.len()), text.chars().peekable());
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => drop(chars.find(|c| ('@'..='~').contains(c))),
                // A title or a link: up to a bell, or an escape and the `\` after it.
                Some(']') if chars.find(|c| matches!(c, '\u{7}' | '\u{1b}')) == Some('\u{1b}') => drop(chars.next_if_eq(&'\\')),
                _ => {}
            },
            '\n' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::hook::Agent;
    use crate::transcript::{Conversation, Item, Line};

    #[test]
    fn a_command_reads_as_it_was_typed() {
        let is = |text: &str| typed(text).unwrap_or_default();
        assert_eq!(is("<command-message>team:hello</command-message>\n<command-name>/team:hello</command-name>"), "/team:hello");
        assert_eq!(is("<command-name>/add-dir</command-name>\n   <command-message>add-dir</command-message>\n   <command-args>./a b\nc</command-args>"), "/add-dir ./a b\nc");
        assert_eq!(is("<command-name>/x</command-name><command-args>a </command-args> b</command-args>"), "/x a </command-args> b");
        for no in ["<command-name>/a b</command-name>", "<command-name></command-name>", "<command-name>/x", "say <command-name>/x</command-name>", "<command-message>x</command-message>"] {
            assert_eq!(typed(no), None, "{no}");
        }
    }

    #[test]
    fn what_a_command_printed_is_plain_text() {
        let is = |text: &str| printed(&format!("<local-command-stdout>{text}</local-command-stdout>"));
        assert_eq!(is("\u{1b}[2mCompacted\u{1b}[22m \u{1b}]8;;http://x\u{1b}\\here\u{1b}]8;;\u{7}!").as_deref(), Some("Compacted here!"));
        assert_eq!(is(" \u{1b}[1mUsage\u{1b}[22m  \n  ``` 4%\n").as_deref(), Some("````\n Usage\n  ``` 4%\n````"));
        assert_eq!((is(""), is(" \u{1b}[0m\n "), printed("<local-command-caveat>x</local-command-caveat>")), (None, None, None));
        assert_eq!(printed("<local-command-stderr>no</local-command-stderr>").as_deref(), Some("no"));
        // A command of the shell.
        assert_eq!(typed("<bash-input>ls -a</bash-input>").as_deref(), Some("! ls -a"));
        let shell = |out: &str, err: &str| printed(&format!("<bash-stdout>{out}</bash-stdout><bash-stderr>{err}</bash-stderr>"));
        assert_eq!((shell("a.rs", ""), shell("", "no such file"), shell("", "")), (Some("a.rs".into()), Some("no such file".into()), None));
        assert_eq!(shell("a.rs\n", "one\n").as_deref(), Some("```\na.rs\none\n```"));
        assert!(["\u{1b}", "\u{1b}[", "\u{1b}]8", "\u{1b}[31"].iter().all(|cut| is(cut).is_none()));
    }

    /// As Claude Code 2.1.358 writes them.
    #[test]
    fn the_conversation_has_the_commands_and_the_summary_apart() {
        let user = |id: &str, content: &str| json!({"type": "user", "uuid": id, "message": {"role": "user", "content": content}});
        let system = |id: &str, kind: &str, content: &str| json!({"type": "system", "subtype": kind, "uuid": id, "content": content, "isMeta": false});
        let mut summary = user("s", "This session is being continued from a previous conversation");
        summary["isCompactSummary"] = true.into();
        let mut told = user("m", "Say only this: mango");
        told["isMeta"] = true.into();
        let lines = [
            user("a", "<command-message>say</command-message>\n<command-name>/say</command-name>\n<command-args>mango</command-args>"),
            told,
            system("b", "local_command", "<command-name>/context</command-name>\n<command-message>context</command-message>\n<command-args></command-args>"),
            system("c", "local_command", "<local-command-stdout>\u{1b}[1m9%\u{1b}[22m</local-command-stdout>"),
            system("d", "informational", "Unknown command: /zzz"),
            system("e", "informational", "Something else"),
            system("f", "compact_boundary", "Conversation compacted"),
            summary,
            user("g", "<command-name>/compact</command-name>\n<command-message>compact</command-message>\n<command-args></command-args>"),
            user("h", "<local-command-stdout>\u{1b}[2mCompacted\u{1b}[22m</local-command-stdout>"),
            user("i", "<local-command-stdout></local-command-stdout>"),
        ];
        let mut all = Conversation::new(Agent::Claude);
        lines.iter().for_each(|line| drop(all.feed(&Line { offset: 0, text: line.to_string() })));
        let told: Vec<String> = all.items().iter().map(|item| match item {
            Item::Prompt { id, text, .. } => format!("{id}> {text}"),
            Item::Message { id, markdown } => format!("{id}: {markdown}"),
            Item::Step(step) => step.title.clone(),
            note => crate::transcript::notice_tests::noted(note),
        }).collect();
        assert_eq!(told, ["a> /say mango", "b> /context", "c: 9%", "d: Unknown command: /zzz", "Info e: Something else | -", "Compacted f: Conversation compacted | -", "Summary s: - | This session is being continued from a previous conversation", "g> /compact", "h: Compacted"]);
    }
}
