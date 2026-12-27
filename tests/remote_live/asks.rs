//! What a phone has an agent do in a repository: write the message of a commit,
//! mend one that was refused, review.

use nyx_remote::GitRefusal;

use super::*;

/// A repository with something staged, and its id once a phone lists it with
/// `agent`.
fn repository(desk: &mut Desk) -> String {
    let end = Instant::now() + WAIT;
    loop {
        let repos = desk.session.git_repos(WAIT).unwrap();
        if let Some(repo) = repos.iter().find(|repo| repo.name == "asks" && repo.agent.as_deref() == Some("claude")) {
            return repo.id.clone();
        }
        assert!(Instant::now() < end, "{repos:?}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

impl Desk {
    /// The last request that was typed into it and sent, once it has `part`.
    fn asked_for(&self, part: &str) -> String {
        let (log, end) = (home(&format!("log.{}", self.pane)), Instant::now() + SECS(3));
        loop {
            let read = std::fs::read_to_string(&log).unwrap();
            let last = read.rsplit("<esc>[200~").next().unwrap();
            if let Some(text) = last.strip_suffix("<esc>[201~<return>").filter(|text| text.contains(part)) {
                println!("--- it was asked:\n{text}\n---");
                return text.into();
            }
            assert!(Instant::now() < end, "{part:?} is not in {last:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn line(kind: &str, id: &str, text: &str) -> String {
    let content = if kind == "user" { json!(text) } else { json!([{ "type": "text", "text": text }]) };
    format!("{}\n", json!({ "type": kind, "uuid": id, "message": { "role": kind, "content": content } }))
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn an_agent_does_what_a_phone_asks_of_it_in_a_repository() {
    let dir = home("asks");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let made = "git init -q -b main && git config user.name Tester && git config user.email t@example.com && echo one > a.txt && git add . && git commit -qm First && echo two >> a.txt";
    assert!(Command::new("sh").arg("-c").arg(made).current_dir(&dir).status().unwrap().success());
    let (addr, paired) = paired("Asking phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    answer(&session, id, "cd ~/asks").unwrap();
    std::thread::sleep(SECS(1));
    let mut desk = Desk::new(session, id, "claude");
    desk.writes(&said(1));
    desk.tells("session_start");
    desk.state_is(State::Idle);
    let repo = repository(&mut desk);

    // Nothing is staged.
    let why = desk.session.git_write_message(&repo, WAIT).unwrap_err().to_string();
    assert!(why.contains("nothing is staged"), "{why}");
    desk.session.git_stage(&repo, &["a.txt".into()], WAIT).unwrap();

    // The message is what the agent answers. It is asked from another connection, as
    // that waits meanwhile.
    let other = Session::connect(&addr, &paired.credentials(), "test", SECS(5)).unwrap();
    let asking = { let repo = repo.clone(); std::thread::spawn(move || other.git_write_message(&repo, SECS(60))) };
    let text = desk.asked_for("git diff --cached");
    desk.tells("user_prompt_submit");
    desk.state_is(State::Working);
    // It is at work, so nothing else is asked of it.
    for why in [desk.session.git_write_message(&repo, WAIT).map(drop), desk.session.findings_ask_review(Some(id), None, WAIT)] {
        let why = why.unwrap_err().to_string();
        println!("{why}");
        assert!(why.contains("is at work"), "{why}");
    }
    desk.writes(&line("user", "p1", &text));
    desk.writes(&line("assistant", "a1", "I looked at it:\n\n```\nAdd a second line\n\nThe first was alone.\n```"));
    std::thread::sleep(SECS(1));
    assert!(!asking.is_finished(), "it may say more");
    desk.tells("stop");
    let began = Instant::now();
    assert_eq!(asking.join().unwrap().unwrap(), "Add a second line\n\nThe first was alone.");
    println!("the message came {:?} after the end", began.elapsed());
    desk.state_is(State::Finished);

    let refusal = GitRefusal { what: "A hook refused the commit.".into(), words: "lint: two lines".into() };
    desk.session.git_ask_to_mend(&repo, &refusal, WAIT).unwrap();
    let text = desk.asked_for("lint: two lines");
    assert!(text.contains("A hook refused the commit.") && text.contains("Do not commit"));
    desk.session.findings_ask_review(Some(id), Some("Look at the second line."), WAIT).unwrap();
    assert!(desk.asked_for("nyx review start").contains("Look at the second line."));

    // The person is asked something first.
    let hook = desk.runs("permission_request_bash", |_| {});
    desk.state_is(State::Waiting);
    for why in [desk.session.git_ask_to_mend(&repo, &refusal, WAIT), desk.session.findings_ask_review(Some(id), None, WAIT)] {
        let why = why.unwrap_err().to_string();
        assert!(why.contains("waits for an answer"), "{why}");
    }
    desk.session.term_type(id, "\x04", WAIT).unwrap();
    hook.printed();
    desk.state_is(State::Finished);
    let why = desk.session.findings_ask_review(Some(id), None, WAIT).unwrap_err().to_string();
    assert!(why.contains("no agent"), "a shell would run it: {why}");
    let why = desk.session.git_ask_to_mend(&repo, &refusal, WAIT).unwrap_err().to_string();
    assert!(why.contains("no agent runs in this repository"), "{why}");
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
