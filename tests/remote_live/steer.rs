//! What a phone says while the real Claude Code works: it is in the conversation at
//! once, waits there, and is there once when it was read or taken back.

use nyx_remote::Mime;

use super::*;

/// The prompts from the one that is `first`, with whether each waits.
fn prompts(desk: &Desk, first: &str) -> Vec<(String, bool)> {
    let all = desk.view.items.iter().filter_map(|item| if let AgentItem::Prompt { text, queued, .. } = item { Some((text.clone(), *queued)) } else { None });
    all.skip_while(|(text, _)| text != first).collect()
}

fn has(desk: &mut Desk, first: &str, then: &[(&str, bool)]) {
    let want: Vec<(String, bool)> = std::iter::once((first, false)).chain(then.iter().copied()).map(|(text, waits)| (text.into(), waits)).collect();
    println!("{then:?}");
    desk.wait(&format!("{want:?}"), |desk| prompts(desk, first) == want);
}

/// It runs a command for so long, and is let to.
fn runs(desk: &mut Desk, first: &str) {
    desk.says(first);
    desk.wait("the command", |desk| desk.view.ask.is_some() || desk.view.items.iter().skip_while(|item| !matches!(item, AgentItem::Prompt { text, .. } if text == first)).any(|item| matches!(item, AgentItem::Step(_))));
    if desk.view.ask.is_some() {
        let ask = desk.asks();
        desk.session.agent_approve(desk.pane, &ask, WAIT).unwrap();
        desk.wait("that it goes on", |desk| desk.view.ask.is_none());
    }
}

#[test]
#[ignore = "talks to the real Claude Code; see the top of the file"]
fn what_is_said_while_the_real_claude_works_is_shown_once() {
    let Ok(start) = std::env::var("NYX_CLAUDE") else { return println!("skipped: no NYX_CLAUDE") };
    let (addr, paired) = paired("Steering phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::real(session, id, &start);
    desk.opens();

    // Read within the turn, or right after it: the same for a phone.
    let first = "Run the shell command `sleep 9; echo one`, in the foreground, then say what it printed.";
    runs(&mut desk, first);
    desk.says("Also say the word mango.");
    has(&mut desk, first, &[("Also say the word mango.", true)]);
    desk.says("And the word plum.");
    has(&mut desk, first, &[("Also say the word mango.", true), ("And the word plum.", true)]);
    has(&mut desk, first, &[("Also say the word mango.", false), ("And the word plum.", false)]);
    desk.is_done();
    has(&mut desk, first, &[("Also say the word mango.", false), ("And the word plum.", false)]);

    // Taken back into the prompt at the Mac.
    let first = "Write 600 words about rivers. Use no tools.";
    desk.says(first);
    has(&mut desk, first, &[]);
    // What comes before it began with the answer goes into the same turn at once.
    std::thread::sleep(SECS(3));
    desk.says("Then say kiwi.");
    has(&mut desk, first, &[("Then say kiwi.", true)]);
    let resets = desk.resets;
    desk.session.term_key(id, TermKey::Up, false, false, false, WAIT).unwrap();
    has(&mut desk, first, &[]);
    assert_eq!(desk.resets, resets + 1);
    desk.session.term_type(id, " And pear.\r", WAIT).unwrap();
    has(&mut desk, first, &[("Then say kiwi. And pear.", true)]);

    // The turn is stopped, and it is the next prompt.
    desk.session.term_key(id, TermKey::Esc, false, false, false, WAIT).unwrap();
    has(&mut desk, first, &[("Then say kiwi. And pear.", false)]);
    desk.is_done();
    has(&mut desk, first, &[("Then say kiwi. And pear.", false)]);

    // Opened later it reads the same.
    let before = desk.view.items.clone();
    desk.opens();
    assert_eq!(desk.view.items, before);
    desk.leaves();
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

/// A second is said right after the first: with a slow hook for prompts, Claude Code notes
/// then only that something waits.
#[test]
#[ignore = "talks to the real Claude Code; see the top of the file"]
fn a_picture_a_file_and_a_command_wait_for_the_real_claude_too() {
    let Ok(start) = std::env::var("NYX_CLAUDE") else { return println!("skipped: no NYX_CLAUDE") };
    let (addr, paired) = paired("Steering phone with pictures");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::real(session, id, &start);
    std::fs::create_dir_all(desk.transcript.join(".claude/commands")).unwrap();
    std::fs::write(desk.transcript.join(".claude/commands/fruit.md"), "Say only this: $ARGUMENTS\n").unwrap();
    desk.opens();
    desk.says("/reload-skills");
    desk.wait("what it printed", |desk| matches!(desk.view.items.last(), Some(AgentItem::Message { .. })));

    let picture = desk.session.upload(&pictures::drawn(8), Mime::Png, Some("photo.png"), WAIT).unwrap().file;
    let file = files::sends(&desk.session, b"The code word is kiwi.\n", "Notes.txt").file;
    let first = "Write 900 words about lakes. Use no tools.";
    desk.says(first);
    desk.says("Begin with the word pear.");
    // Without such a hook it goes into the turn at once.
    desk.wait("the second", |desk| prompts(desk, first).get(1).is_some_and(|(text, _)| text == "Begin with the word pear."));
    println!("{:?}", prompts(&desk, first));
    std::thread::sleep(SECS(3));
    desk.session.agent_reply_with(id, "Which word is drawn?", &[picture], pictures::HANDS).unwrap();
    desk.session.agent_reply_with(id, "Which code word?", &[file], pictures::HANDS).unwrap();
    desk.says("/fruit plum");

    let last = |desk: &Desk| -> Vec<(String, bool, usize, usize)> {
        let all = desk.view.items.iter().filter_map(|item| if let AgentItem::Prompt { text, queued, pictures, files, .. } = item { Some((text.replace("[Image #1]", "").trim().into(), *queued, pictures.len(), files.len())) } else { None });
        // The hook holds up what is no command, so that can be noted first.
        let mut all: Vec<_> = all.skip_while(|(text, ..)| text != first).skip(2).collect();
        all.sort();
        all
    };
    let want = |waits: bool| vec![("/fruit plum".to_string(), waits, 0, 0), ("Which code word?".into(), waits, 0, 1), ("Which word is drawn?".into(), waits, usize::from(!waits), 0)];
    desk.wait("all three", |desk| last(desk) == want(true));
    println!("{:?}", last(&desk));
    desk.wait("that all are read", |desk| last(desk) == want(false));
    desk.is_done();
    desk.wait("the plum", |desk| matches!(desk.view.items.last(), Some(AgentItem::Message { markdown, .. }) if markdown.to_lowercase().contains("plum")));
    println!("{:?}", last(&desk));
    assert_eq!(last(&desk), want(false));
    desk.leaves();
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
