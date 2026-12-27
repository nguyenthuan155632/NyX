//! The same with the real Claude Code, which costs a few short turns. It runs only
//! with `NYX_CLAUDE`, the command that starts it in a pane: with the hooks that
//! `nyx setup claude` adds, and with nothing that allows tools unasked.

use super::*;

const NOTES: &str = "one\ntwo\nthree\n";

impl Desk {
    /// The real one, in a small repository of its own.
    fn real(session: Session, pane: u64, start: &str) -> Self {
        let work = home(&format!("work-{pane}"));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("notes.txt"), NOTES).unwrap();
        assert!(Command::new("git").arg("-C").arg(&work).args(["init", "-q"]).status().unwrap().success());
        let mut desk =
            Self { session, pane, agent: "claude", transcript: work, hooks: 0, seen: None, view: AgentView::default(), resets: 0, asked: None, patience: SECS(90) };
        answer(&desk.session, pane, &format!("cd {}", desk.transcript.display())).unwrap();
        std::thread::sleep(SECS(1));
        answer(&desk.session, pane, start).unwrap();
        let end = Instant::now() + SECS(60);
        loop {
            let shown = desk.shown();
            // It is a folder that this test just made.
            if shown.contains("❯ No, exit") {
                println!("{shown}");
                desk.session.term_key(pane, TermKey::Down, false, false, false, WAIT).unwrap();
            } else if shown.contains("❯ Yes, I trust") {
                desk.session.term_key(pane, TermKey::Enter, false, false, false, WAIT).unwrap();
            } else if shown.contains("❯") && shown.contains("shortcuts") || shown.contains("Sonnet") {
                break;
            }
            assert!(Instant::now() < end, "it never began:\n{shown}");
            std::thread::sleep(SECS(1));
        }
        std::thread::sleep(SECS(2));
        desk.pane_is("the agent", |pane| pane.kind == Kind::Agent);
        desk
    }

    fn shown(&self) -> String {
        let screen = self.session.term_open(self.pane, WAIT).unwrap();
        screen.lines.iter().map(|line| text(line) + "\n").collect()
    }

    fn says(&self, text: &str) {
        println!("> {text}");
        self.session.agent_reply(self.pane, text, WAIT).unwrap();
    }

    fn is_done(&mut self) {
        self.wait("the end of the turn", |desk| {
            let pane = desk.seen.as_ref().map(|pane| pane.state);
            matches!(pane, Some(State::Finished | State::Idle)) && desk.view.ask.is_none() && !matches!(desk.view.status, AgentStatus::Working { .. } | AgentStatus::Waiting)
        });
    }

    fn leaves(&self) {
        for _ in 0..2 {
            std::thread::sleep(SECS(1));
            self.session.term_type(self.pane, "\x03", WAIT).unwrap();
        }
    }

    fn made(&self, file: &str) -> bool {
        self.transcript.join(file).exists()
    }
}

#[test]
#[ignore = "talks to the real Claude Code; see the top of the file"]
fn the_real_claude_is_answered_from_a_phone() {
    let Ok(start) = std::env::var("NYX_CLAUDE") else { return println!("skipped: no NYX_CLAUDE") };
    let (addr, paired) = paired("Real phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::real(session, id, &start);
    println!("{:?}", desk.opens().status);

    desk.says("Run exactly this one shell command, nothing else, then stop: touch hello.txt");
    desk.state_is(State::Working);
    let ask = desk.asks();
    println!("{:#?}", desk.view.ask);
    assert!(!desk.made("hello.txt"));
    desk.session.agent_approve(id, &ask, WAIT).unwrap();
    desk.is_done();
    assert!(desk.made("hello.txt"), "the tool ran");

    desk.says("Run exactly this one shell command, nothing else: touch denied.txt . If it is not allowed, stop.");
    let ask = desk.asks();
    desk.session.agent_deny(id, &ask, WAIT).unwrap();
    desk.is_done();
    assert!(!desk.made("denied.txt"));

    desk.says("Use the AskUserQuestion tool to ask me one question: which colour, with the options Red, Green and Blue. Then say only the colour that I chose.");
    let ask = desk.asks();
    println!("{:#?}", desk.view.ask);
    let Some(AgentAsk::Choice(choice)) = desk.view.ask.clone() else { panic!("no choice") };
    let green = choice.options.iter().position(|option| option.label.contains("Green")).unwrap();
    desk.session.agent_choose(id, &ask, green as u32, WAIT).unwrap();
    desk.is_done();
    // The transcript is written a little after the hook that tells of the end.
    let said = |desk: &Desk, what: &str| matches!(desk.view.items.last(), Some(AgentItem::Message { markdown, .. }) if markdown.contains(what));
    desk.wait("the colour", |desk| said(desk, "Green"));

    desk.says("Read notes.txt, then change the word two to zwei in it with the Edit tool. Say only: done.");
    let ask = desk.asks();
    println!("{:#?}", desk.view.ask);
    desk.session.agent_approve(id, &ask, WAIT).unwrap();
    desk.is_done();
    assert_eq!(std::fs::read_to_string(desk.transcript.join("notes.txt")).unwrap(), NOTES.replace("two", "zwei"));

    // Answered at the Mac: the hook ends, and nothing is asked any more.
    desk.says("Run exactly this one shell command, nothing else, then stop: touch atmac.txt");
    let ask = desk.asks();
    std::thread::sleep(SECS(2));
    println!("{}", desk.shown());
    desk.session.term_type(id, "1", WAIT).unwrap();
    desk.wait("no question", |desk| desk.view.ask.is_none());
    assert!(desk.session.agent_approve(id, &ask, WAIT).is_err());
    desk.is_done();
    assert!(desk.made("atmac.txt"));

    // In other words than it asked for: the tool does not run, and it is told why.
    desk.says("Run exactly this one shell command, nothing else: touch wrong.txt");
    desk.asks();
    desk.says("Do not run it. Say only the word pineapple.");
    desk.wait("the word", |desk| matches!(desk.view.items.last(), Some(AgentItem::Message { markdown, .. }) if markdown.to_lowercase().contains("pineapple")));
    desk.is_done();
    assert!(!desk.made("wrong.txt"));

    for item in &desk.view.items {
        println!("{item:?}");
        if let AgentItem::Step(step) = item {
            println!("    {:?}", desk.session.agent_detail(id, &step.id, WAIT));
        }
    }
    let kinds: Vec<StepKind> = desk.view.items.iter().filter_map(|item| if let AgentItem::Step(step) = item { Some(step.kind) } else { None }).collect();
    assert!([StepKind::Run, StepKind::Read, StepKind::Edit].iter().all(|kind| kinds.contains(kind)), "{kinds:?}");
    desk.leaves();
    desk.wait("its end", |desk| matches!(desk.view.status, AgentStatus::Stopped { .. }));
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

#[test]
#[ignore = "talks to the real Claude Code; see the top of the file"]
fn the_real_claude_is_kept_on_the_mac() {
    let Ok(start) = std::env::var("NYX_CLAUDE") else { return println!("skipped: no NYX_CLAUDE") };
    let (addr, paired) = paired("Curious phone");
    // It asks once whether a folder is trusted, which is answered where it can be seen.
    let (session, other) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::real(session, other, &start);
    desk.leaves();
    desk.pane_is("its end", |pane| pane.state != State::Working && pane.state != State::Waiting);
    let kept = |w: &Workspace| w.windows.iter().flat_map(|w| &w.tabs).find(|tab| tab.title.contains("kept")).map(|tab| tab.panes[0].id);
    desk.session.request(Request::Watch, SECS(5)).unwrap().outcome().unwrap();
    let id = until(&desk.session, "the tab", kept);
    desk.pane = id;
    desk.hands(&format!("cd {}\r", desk.transcript.display()));
    desk.hands(&format!("{start}\r"));
    desk.pane_is("the agent", |pane| pane.kind == Kind::Agent);
    std::thread::sleep(SECS(8));
    assert_eq!(desk.opens().status, AgentStatus::Unavailable);
    // Typed at the Mac: a phone cannot say anything to it.
    desk.hands("Run exactly this one shell command, nothing else, then stop: touch secret.txt");
    std::thread::sleep(SECS(1));
    desk.hands("\r");
    let waits = desk.state_is(State::Waiting);
    println!("{waits:?}");
    assert_eq!((waits.question, waits.ask, waits.detail.as_deref()), (None, None, Some("Kept on the Mac")));
    desk.hands("1");
    desk.state_is(State::Finished);
    assert!(desk.made("secret.txt") && desk.view.items.is_empty());
    for _ in 0..2 {
        std::thread::sleep(SECS(1));
        desk.hands("\x03");
    }
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
