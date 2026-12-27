//! The commands of an agent: which there are, and that one from a phone is run.

use nyx_remote::{AgentCommand, CommandOpens, CommandSource};

use super::*;

const ASK: &str = "---\ndescription: Answers in few words\nargument-hint: <question>\n---\nIn at most five words, answer: $ARGUMENTS\n";

/// A project with a command in `folder`.
fn with_a_command(folder: &std::path::Path) {
    std::fs::create_dir_all(folder.join(".claude/commands/team")).unwrap();
    std::fs::write(folder.join(".claude/commands/team/ask.md"), ASK).unwrap();
}

fn offered(desk: &Desk) -> Vec<AgentCommand> {
    desk.session.agent_commands(desk.pane, WAIT).unwrap().commands
}

fn named<'a>(commands: &'a [AgentCommand], name: &str) -> &'a AgentCommand {
    commands.iter().find(|command| command.name == name).unwrap_or_else(|| panic!("no {name}"))
}

fn is_the_one(commands: &[AgentCommand]) {
    let ask = named(commands, "/team:ask");
    assert_eq!((ask.about.as_deref(), ask.args.as_deref(), ask.source), (Some("Answers in few words"), Some("<question>"), CommandSource::Project));
    assert_eq!(named(commands, "/model").opens, Some(CommandOpens::Menu));
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_phone_sends_a_command_to_an_agent() {
    let (addr, paired) = paired("Commanding phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let refused = session.agent_commands(id, WAIT).unwrap_err().to_string();
    assert!(refused.contains("no agent in this pane"), "{refused}");
    let work = home(&format!("commands-{id}"));
    with_a_command(&work);
    answer(&session, id, &format!("cd {}", work.display())).unwrap();
    std::thread::sleep(SECS(1));
    let mut desk = Desk::new(session, id, "claude");
    desk.writes(&said(1));
    desk.tells("session_start");
    desk.opens_with(1);
    let commands = offered(&desk);
    println!("{} commands", commands.len());
    is_the_one(&commands);
    assert!(!format!("{commands:?}").contains("In at most"), "nothing of what it tells the agent");

    // A part of a name would run another.
    let why = desk.session.agent_reply(id, "/compac", WAIT).unwrap_err().to_string();
    println!("{why}");
    assert!(why.contains("send the whole name"));
    // And after a `/` alone it would run the first.
    let replies = [desk.session.agent_reply(id, "/ ", WAIT), desk.session.agent_reply_with(id, "/", &["none".into()], WAIT)];
    for why in replies.map(|reply| reply.unwrap_err().to_string()).into_iter().chain(answer(&desk.session, id, "/").err()) {
        println!("{why}");
        assert!(why.contains("no command in /"));
    }
    desk.has_read("");
    desk.session.agent_reply(id, " /compact", WAIT).unwrap();
    let mut read = "<esc>[200~/compact<esc>[201~<return>".to_string();
    desk.has_read(&read);
    // The name goes before the rest, which is long.
    let long = "word ".repeat(100) + "end";
    desk.session.agent_reply(id, &format!("/team:ask {long}"), WAIT).unwrap();
    read += &format!("<esc>[200~/team:ask <esc>[201~<esc>[200~{long}<esc>[201~<return>");
    desk.has_read(&read);
    // And no other text is in two parts.
    desk.session.agent_reply(id, &long, WAIT).unwrap();
    read += &format!("<esc>[200~{long}<esc>[201~<return>");
    desk.has_read(&read);
    // An answer is no command, whatever it begins with.
    let hook = desk.runs("permission_request_question", |_| {});
    desk.asks();
    desk.session.agent_reply(id, "/compac", WAIT).unwrap();
    assert_eq!(hook.decides()["updatedInput"]["answers"], json!({ "Which color do you want?": "/compac" }));
    desk.hands("\x04");
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

#[test]
#[ignore = "talks to the real Claude Code; see the top of the file"]
fn the_real_claude_runs_a_command_from_a_phone() {
    let Ok(start) = std::env::var("NYX_CLAUDE") else { return println!("skipped: no NYX_CLAUDE") };
    let (addr, paired) = paired("Real commanding phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::real(session, id, &start);
    with_a_command(&desk.transcript);
    desk.opens();
    let said = |desk: &Desk, what: &str| matches!(desk.view.items.last(), Some(AgentItem::Message { markdown, .. }) if markdown.to_lowercase().contains(what));
    desk.says("/reload-skills");
    desk.wait("what it printed", |desk| said(desk, "reloaded"));
    is_the_one(&offered(&desk));

    let long = format!("/team:ask {}Which fruit is yellow, long and curved?", "Do not mind this filler. ".repeat(50));
    for (asked, answer) in [("/team:ask What is the capital of France?", "paris"), (&*long, "banana"), ("/team:ask Which number\ncomes after\nthree?", "four")] {
        desk.says(asked);
        desk.wait(answer, |desk| said(desk, answer));
        desk.is_done();
        let prompts: Vec<&str> = desk.view.items.iter().filter_map(|item| if let AgentItem::Prompt { text, .. } = item { Some(&**text) } else { None }).collect();
        assert_eq!(prompts.last(), Some(&asked), "as it was sent, so it was a command");
    }
    let why = desk.session.agent_reply(id, "/hel", WAIT).unwrap_err().to_string();
    assert!(why.contains("/help"), "{why}");
    desk.says("/zzz");
    desk.wait("that there is none", |desk| said(desk, "unknown command: /zzz"));
    // A menu is for the terminal.
    desk.says("/config");
    std::thread::sleep(SECS(2));
    println!("{}", desk.shown());
    desk.session.term_key(id, TermKey::Esc, false, false, false, WAIT).unwrap();
    std::thread::sleep(SECS(1));
    desk.leaves();
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
