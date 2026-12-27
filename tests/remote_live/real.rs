//! The same with the real Claude Code, which costs a few short turns. It runs only
//! with `NYX_CLAUDE`, the command that starts it in a pane: with the hooks that
//! `nyx setup claude` adds, and with nothing that allows tools unasked.

use nyx_remote::{CommitAnswer, FindingStatus, ReviewState};

use super::*;

const NOTES: &str = "one\ntwo\nthree\n";

impl Desk {
    /// The real one, in a small repository of its own.
    pub(super) fn real(session: Session, pane: u64, start: &str) -> Self {
        let work = home(&format!("work-{pane}"));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("notes.txt"), NOTES).unwrap();
        assert!(Command::new("git").arg("-C").arg(&work).args(["init", "-q"]).status().unwrap().success());
        let mut desk =
            Self { session, pane, agent: "claude", transcript: work, hooks: 0, seen: None, view: AgentView::default(), subs: Default::default(), resets: 0, asked: None, patience: SECS(90) };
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

    pub(super) fn shown(&self) -> String {
        let screen = self.session.term_open(self.pane, WAIT).unwrap();
        screen.lines.iter().map(|line| text(line) + "\n").collect()
    }

    pub(super) fn says(&self, text: &str) {
        println!("> {text}");
        self.session.agent_reply(self.pane, text, WAIT).unwrap();
    }

    pub(super) fn is_done(&mut self) {
        self.wait("the end of the turn", |desk| {
            let pane = desk.seen.as_ref().map(|pane| pane.state);
            matches!(pane, Some(State::Finished | State::Idle)) && desk.view.ask.is_none() && !matches!(desk.view.status, AgentStatus::Working { .. } | AgentStatus::Waiting)
        });
    }

    /// The second has to come soon after the first.
    pub(super) fn leaves(&self) {
        for _ in 0..2 {
            std::thread::sleep(Duration::from_millis(400));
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
    // It was told as the words of the person, and is shown as such.
    let items = &desk.view.items;
    assert!(items.iter().any(|item| matches!(item, AgentItem::Prompt { text, .. } if text == "Do not run it. Say only the word pineapple.")), "{items:?}");
    let titles: Vec<&str> = items.iter().filter_map(|item| if let AgentItem::Step(step) = item { Some(&*step.title) } else { None }).collect();
    assert!(["Ran touch hello.txt", "Denied touch denied.txt", "Denied touch wrong.txt"].iter().all(|title| titles.contains(title)), "{titles:?}");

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

impl Desk {
    /// Allows what the agent asks for until `done`, each tool as a person would.
    fn allows_until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let (end, mut allowed) = (Instant::now() + SECS(240), Vec::new());
        while !done(self) {
            assert!(Instant::now() < end, "{what} never came:\n{}", self.shown());
            self.hears(what);
            if let Some(AgentAsk::Permission(ask)) = self.view.ask.clone().filter(|ask| matches!(ask, AgentAsk::Permission(ask) if !allowed.contains(&ask.id))) {
                println!("allowed: {:?} {:?}", ask.question, ask.command);
                let _ = self.session.agent_approve(self.pane, &ask.id, WAIT);
                allowed.push(ask.id);
            }
        }
    }

    /// The agent has read the last request and is done with it.
    fn does(&mut self, what: &str) {
        self.state_is(State::Working);
        self.allows_until(what, |desk| matches!(desk.seen.as_ref().map(|pane| pane.state), Some(State::Finished | State::Idle)) && desk.view.ask.is_none());
        // Its last words are in the transcript a little after the hook.
        let end = Instant::now() + SECS(1);
        while Instant::now() < end {
            self.hears(what);
        }
        if let Some(AgentItem::Message { markdown, .. }) = self.view.items.iter().rev().find(|item| matches!(item, AgentItem::Message { .. })) {
            println!("< {markdown}");
        }
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git").arg("-C").arg(&self.transcript).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    }
}

const SHOP: &str = "def total(prices):\n    return sum(prices)\n";
/// With two bugs for a review to find, and a word that the hook refuses.
const CHANGED: &str = "def total(prices):\n    # FIXME name the currency\n    return sum(prices)\n\n\ndef mean(prices):\n    return total(prices) / len(prices)\n\n\ndef last(prices):\n    return prices[len(prices)]\n";
const HOOK: &str = "#!/bin/sh\nif git diff --cached | grep -q '^+.*FIXME'; then echo 'lint: shop.py: FIXME comments are not allowed, remove them' >&2; exit 1; fi\n";

#[test]
#[ignore = "talks to the real Claude Code; see the top of the file"]
fn the_real_claude_does_what_a_phone_asks_of_it_in_a_repository() {
    use std::os::unix::fs::PermissionsExt;

    let Ok(start) = std::env::var("NYX_CLAUDE") else { return println!("skipped: no NYX_CLAUDE") };
    let (addr, paired) = paired("Working phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::real(session, id, &start);
    desk.opens();
    let write = |desk: &Desk, text: &str| std::fs::write(desk.transcript.join("shop.py"), text).unwrap();
    write(&desk, SHOP);
    for args in [&["config", "user.name", "Tester"][..], &["config", "user.email", "t@example.com"], &["add", "."], &["commit", "-qm", "Add up the prices"]] {
        desk.git(args);
    }
    let first = desk.git(&["rev-parse", "HEAD"]);
    write(&desk, CHANGED);
    let hook = desk.transcript.join(".git/hooks/pre-commit");
    std::fs::write(&hook, HOOK).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let name = format!("work-{id}");
    let repo = desk.session.git_repos(WAIT).unwrap().into_iter().find(|repo| repo.name == name && repo.agent.is_some()).unwrap().id;
    desk.session.git_stage(&repo, &["shop.py".into()], WAIT).unwrap();

    // The message, asked for on another connection, as that waits.
    let other = Session::connect(&addr, &paired.credentials(), "test", SECS(5)).unwrap();
    let asking = { let repo = repo.clone(); std::thread::spawn(move || other.git_write_message(&repo, SECS(240))) };
    desk.allows_until("the message", |_| asking.is_finished());
    let message = asking.join().unwrap().unwrap_or_else(|why| panic!("{why}: {:#?}\n{:#?}\n{}", desk.seen, desk.view, desk.shown()));
    println!("the message: {message:?}");
    assert!(!message.contains("```") && message.lines().next().is_some_and(|line| (5..90).contains(&line.len())), "{message}");
    assert_eq!(desk.git(&["rev-parse", "HEAD"]), first, "it does not commit");
    assert!(!message.to_lowercase().contains("co-authored-by"), "no other message has that");
    desk.state_is(State::Finished);

    // The hook refuses it, and the agent mends that and no more.
    let CommitAnswer::Refused(refusal) = desk.session.git_commit(&repo, &message, WAIT).unwrap() else { panic!("it was done") };
    desk.session.git_ask_to_mend(&repo, &refusal, WAIT).unwrap();
    desk.does("the repair");
    let mended = std::fs::read_to_string(desk.transcript.join("shop.py")).unwrap();
    println!("{mended}");
    assert!(!mended.contains("FIXME") && mended.contains("prices[len(prices)]"));
    assert_eq!(desk.git(&["rev-parse", "HEAD"]), first, "it does not commit");
    assert_eq!(desk.git(&["diff", "--name-only"]), "", "it is staged, for the commit to have it");

    // A review of that, in the Git panel.
    let reviews = |desk: &Desk| desk.session.findings_reviews(WAIT).unwrap().into_iter().filter(|review| review.repo.as_deref() == Some(&repo)).collect::<Vec<_>>();
    desk.session.findings_ask_review(Some(id), Some("Only shop.py, and only what is plainly wrong."), WAIT).unwrap();
    desk.does("the review");
    let [review] = &reviews(&desk)[..] else { panic!("{:?}", reviews(&desk)) };
    println!("{review:#?}");
    let found = review.findings.iter().find(|finding| finding.path == "shop.py").expect("a finding");
    assert!(desk.session.findings_lines(&found.id, WAIT).is_ok());
    assert_eq!(std::fs::read_to_string(desk.transcript.join("shop.py")).unwrap(), mended, "it changes nothing");

    // Its lines are others now, and it is asked to look again.
    write(&desk, &mended.replace("prices[len(prices)]", "prices[-1]").replace("/ len(prices)", "/ max(len(prices), 1)"));
    let end = Instant::now() + SECS(20);
    while !reviews(&desk)[0].findings.iter().any(|finding| finding.stale) {
        assert!(Instant::now() < end, "nothing is stale");
        std::thread::sleep(SECS(1));
        let _ = desk.session.findings_refresh(WAIT);
    }
    let stale = reviews(&desk)[0].findings.iter().find(|finding| finding.stale).unwrap().id.clone();
    desk.session.findings_review_again(&stale, WAIT).unwrap();
    desk.does("the second look");
    println!("{:#?}", reviews(&desk));
    let again = reviews(&desk)[0].findings.iter().find(|finding| finding.id == stale).unwrap().clone();
    assert_ne!(again.status, FindingStatus::Open, "it was mended");

    // One that it began and did not finish.
    desk.says("Run exactly this one shell command, nothing else, then stop: nyx review start --title Unfinished --agent claude");
    desk.does("the start");
    let open = reviews(&desk).into_iter().find(|review| review.title == "Unfinished").unwrap();
    println!("{open:#?}");
    desk.session.findings_continue_review(&open.id, WAIT).unwrap();
    desk.does("the rest");
    println!("{:#?}", reviews(&desk));
    let done = reviews(&desk).into_iter().find(|review| review.id == open.id).unwrap();
    assert_eq!((open.state, done.state), (ReviewState::Running, ReviewState::Finished), "it is finished");
    desk.leaves();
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
    desk.opens();
    desk.leaves();
    desk.wait("its end", |desk| matches!(desk.view.status, AgentStatus::Stopped { .. }));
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
        std::thread::sleep(Duration::from_millis(400));
        desk.hands("\x03");
    }
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
