//! Two things at the same time for one agent: two texts, and two questions.

use super::*;

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn two_texts_at_once_do_not_become_one() {
    let (addr, paired) = paired("Hasty phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::new(session, id, "claude");
    desk.writes(&said(1));
    desk.tells("session_start");
    desk.state_is(State::Idle);
    let other = Session::connect(&addr, &paired.credentials(), "test", SECS(5)).unwrap();
    let (mut read, mut refused) = (String::new(), 0);
    for round in 0..5 {
        let words = ["first", "second"].map(|word| format!("{word} {round}"));
        let said = std::thread::scope(|scope| {
            let both = [(&desk.session, &words[0]), (&other, &words[1])].map(|(session, text)| scope.spawn(move || session.agent_reply(id, text, WAIT)));
            both.map(|one| one.join().unwrap())
        });
        println!("{said:?}");
        assert!(said.iter().any(Result::is_ok));
        for why in said.iter().filter_map(|said| said.as_ref().err()) {
            assert!(why.to_string().contains("on its way"), "{why}");
            refused += 1;
        }
        // Typed one after the other they are two, in either order.
        let sent: Vec<String> = words.iter().zip(&said).filter(|(_, said)| said.is_ok()).map(|(text, _)| format!("<esc>[200~{text}<esc>[201~<return>")).collect();
        std::thread::sleep(Duration::from_millis(200));
        let now = std::fs::read_to_string(home(&format!("log.{id}"))).unwrap();
        let new = now.strip_prefix(&read).unwrap();
        assert!(new == sent.concat() || new == sent.iter().rev().cloned().collect::<String>(), "{new}");
        read = now;
    }
    assert!(refused > 0, "they never met");
    desk.session.term_type(id, "\x04", WAIT).unwrap();
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

/// As two subagents ask. Claude Code ends the hook of the one that is answered in
/// the terminal, and says nothing of it.
#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn the_next_question_comes_when_the_first_was_answered_at_the_mac() {
    let (addr, paired) = paired("Patient phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::new(session, id, "claude");
    desk.writes(&said(1));
    desk.tells("session_start");
    desk.state_is(State::Idle);
    desk.opens_with(1);
    desk.runs("permission_request_bash", |_| {});
    let first = desk.asks();
    let next = desk.runs("permission_request_bash", |given| given["tool_input"]["command"] = json!("touch second.txt"));
    std::thread::sleep(SECS(1));
    assert_eq!(desk.view.ask.as_ref().map(|ask| ask.id()), Some(first.as_str()), "in their order");
    // The shell that runs the first hook has a name that no other process has.
    let script = home(&format!("run.{id}.1")).display().to_string();
    let shell = Command::new("pgrep").args(["-f", &format!("^sh {script}$")]).output().unwrap();
    let shell = String::from_utf8(shell.stdout).unwrap();
    assert_eq!(shell.lines().count(), 1, "{shell}");
    assert!(Command::new("pkill").args(["-KILL", "-P", shell.trim()]).status().unwrap().success());
    let began = Instant::now();
    desk.patience = SECS(20);
    let second = desk.asks();
    println!("the next one after {:?}", began.elapsed());
    assert!(second != first && matches!(&desk.view.ask, Some(AgentAsk::Permission(ask)) if ask.command.as_deref() == Some("touch second.txt")));
    desk.session.agent_approve(id, &second, WAIT).unwrap();
    assert_eq!(next.decides(), json!({ "behavior": "allow" }));
    desk.state_is(State::Working);
    desk.session.term_type(id, "\x04", WAIT).unwrap();
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
