//! The commands of an agent, as a phone gets them.

use serde_json::json;

use super::agent_wire::requests;
use super::talk::Office;
use super::mac::{LONG, refused};
use crate::limits::{MAX_COMMAND_NAME, MAX_COMMAND_WORDS, MAX_COMMANDS};
use crate::{AgentCommand, AgentCommands, CommandOpens, CommandSource, Request};

fn command(name: &str, about: &str) -> AgentCommand {
    AgentCommand { name: name.into(), aliases: Vec::new(), about: Some(about.into()), args: None, source: CommandSource::Project, opens: None }
}

#[test]
fn commands_are_written_as_the_document_says() {
    requests(vec![(Request::AgentCommands { pane: 7 }, r#"{"id":4,"t":"agent_commands","pane":7}"#)]);
    let compact = AgentCommand { args: Some("[instructions]".into()), source: CommandSource::Builtin, ..command("/compact", "Free up context") };
    let usage = AgentCommand { about: None, aliases: vec!["/cost".into()], opens: Some(CommandOpens::Menu), source: CommandSource::Builtin, ..command("/usage", "") };
    let written = json!({"commands": [
        {"name": "/compact", "about": "Free up context", "args": "[instructions]", "source": "builtin"},
        {"name": "/usage", "aliases": ["/cost"], "source": "builtin", "opens": "menu"},
    ]});
    let all = AgentCommands { commands: vec![compact, usage] };
    assert_eq!(serde_json::to_value(&all).unwrap(), written);
    assert_eq!(serde_json::from_value::<AgentCommands>(written).unwrap(), all);
    let sources = [CommandSource::User, CommandSource::Project, CommandSource::Plugin, CommandSource::Skill];
    assert_eq!(serde_json::to_value(sources).unwrap(), json!(["user", "project", "plugin", "skill"]));
}

#[test]
fn a_phone_gets_the_commands_and_nothing_that_hides_in_them() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    assert_eq!(session.agent_commands(7, LONG).unwrap(), AgentCommands::default());
    let long = "é".repeat(MAX_COMMAND_WORDS + 1);
    let mut odd = command("/ok", "one\n two\u{202e}\u{1b}[31m\u{200b} three");
    (odd.args, odd.aliases) = (Some(" \u{202e}\n".into()), vec!["/fine".into(), "/a b".into(), "x".into()]);
    let bad = ["no", "/", "$", "", "$a b", "#a", "/a b", "/a\nrm", "/a\u{1b}[A", "/a\u{202e}b", &format!("/{}", "n".repeat(MAX_COMMAND_NAME))];
    let mut commands = vec![odd, command("/long", &long), command("$tidy-up", "Tidy")];
    commands.extend(bad.map(|name| command(name, "x")));
    *mac.talk.commands.lock().unwrap() = AgentCommands { commands };
    let got = session.agent_commands(7, LONG).unwrap().commands;
    let [ok, cut, skill] = &got[..] else { panic!("{got:?}") };
    assert_eq!((ok.about.as_deref(), &ok.args, &ok.aliases[..]), (Some("one two[31m three"), &None, &["/fine".to_owned()][..]));
    assert!(cut.about.as_ref().is_some_and(|about| about.chars().count() == MAX_COMMAND_WORDS && about.ends_with("é…")));
    assert_eq!((skill.name.as_str(), skill.about.as_deref()), ("$tidy-up", Some("Tidy")));

    let many = (0..MAX_COMMANDS + 9).map(|n| command(&format!("/c{n}"), &"é".repeat(MAX_COMMAND_WORDS))).collect();
    *mac.talk.commands.lock().unwrap() = AgentCommands { commands: many };
    assert_eq!(session.agent_commands(7, LONG).unwrap().commands.len(), MAX_COMMANDS);
    *mac.host.refusal.lock().unwrap() = Some("not now".into());
    assert_eq!(refused(session.agent_commands(7, LONG)), "not now");
}
