//! Runs and sessions without an app: who may use which, and what closes with
//! what.

use super::*;

const TERMINAL: u64 = 3;
const OTHER: u64 = 4;
const WEBKIT: Setup = Setup { engine: Engine::WebKit, storage: Storage::Isolated };
const CHROME: Setup = Setup { engine: Engine::Chrome, storage: Storage::Isolated };

fn run(swarm: &mut Swarm) -> (RunId, String) {
    swarm.start(TERMINAL, "checkout-suite", JOBS).unwrap()
}

fn session(swarm: &mut Swarm, run: RunId, name: &str) -> (SessionId, String) {
    let (member, handle) = swarm.create(run, name, WEBKIT, Ok(())).unwrap();
    (member.session, handle)
}

/// `handle` with one digit of its secret changed.
fn forged(handle: &str) -> String {
    let last = if handle.ends_with('0') { '1' } else { '0' };
    format!("{}{last}", &handle[..handle.len() - 1])
}

fn bare(handle: &str) -> &str {
    handle.rsplit_once('-').unwrap().0
}

#[test]
fn a_handle_names_its_own_run_or_session_and_no_other() {
    let mut swarm = Swarm::default();
    let ((a, first), (b, second)) = (run(&mut swarm), run(&mut swarm));
    assert_eq!((swarm.run(&first, TERMINAL), swarm.run(&second, TERMINAL)), (Ok(a), Ok(b)));
    // Two runs with a task of one name.
    let ((one, login), (two, again)) = (session(&mut swarm, a, "login"), session(&mut swarm, b, "login"));
    assert_ne!(login, again);
    assert_eq!((swarm.session(&login, TERMINAL), swarm.session(&again, TERMINAL)), (Ok(one), Ok(two)));
    assert_eq!(swarm.live(two).unwrap(), Member { run: b, session: two, task: "login".into(), attempt: 1 });
}

#[test]
fn a_name_or_a_wrong_secret_is_never_enough() {
    let mut swarm = Swarm::default();
    let (a, first) = run(&mut swarm);
    let (b, second) = run(&mut swarm);
    let (_, login) = session(&mut swarm, a, "login");
    let (_, search) = session(&mut swarm, b, "search");
    for bad in [bare(&first), "run_1", "1", "", &login] {
        assert_eq!(swarm.run(bad, TERMINAL), Err(Refused::NoRunHandle), "{bad}");
    }
    for bad in [bare(&login), "login", "s_login", "", &first] {
        assert_eq!(swarm.session(bad, TERMINAL), Err(Refused::NoSessionHandle), "{bad}");
    }
    let secret = |handle: &str| handle.rsplit_once('-').unwrap().1.to_string();
    for bad in [forged(&first), format!("run_1-{}", secret(&second)), format!("run_9-{}", secret(&first))] {
        assert_eq!(swarm.run(&bad, TERMINAL), Err(Refused::UnknownRun));
    }
    for bad in [forged(&login), format!("s_login-{}", secret(&search)), format!("s_login-{}", secret(&first)), format!("s_pay-{}", secret(&login))] {
        assert_eq!(swarm.session(&bad, TERMINAL), Err(Refused::UnknownSession));
    }
}

#[test]
fn a_handle_is_good_only_in_the_terminal_that_made_the_run() {
    let mut swarm = Swarm::default();
    let (a, handle) = run(&mut swarm);
    let (_, login) = session(&mut swarm, a, "login");
    assert_eq!(swarm.run(&handle, OTHER), Err(Refused::WrongTerminal("run_1".into())));
    assert_eq!(swarm.session(&login, OTHER), Err(Refused::WrongTerminal("s_login".into())));
    // Which is told only to who has the secret.
    assert_eq!(swarm.session(&forged(&login), OTHER), Err(Refused::UnknownSession));
}

#[test]
fn a_task_that_is_tried_again_leaves_the_session_before_stale() {
    let mut swarm = Swarm::default();
    let (a, _) = run(&mut swarm);
    let (first, old) = session(&mut swarm, a, "login");
    let taken = swarm.create(a, "login", WEBKIT, Ok(())).unwrap_err();
    assert!(taken.contains("s_login already"), "{taken}");
    swarm.page_opened(first, 9);
    assert_eq!(swarm.close_session(first), Some(9));
    assert_eq!(swarm.live(first), Err(Refused::SessionClosed("s_login".into())));

    let (member, new) = swarm.create(a, "login", CHROME, Ok(())).unwrap();
    assert_eq!((member.attempt, swarm.setup(member.session)), (2, Some(CHROME)));
    assert_eq!(swarm.live(first), Err(Refused::Stale("s_login".into())));
    assert_eq!(swarm.session(&old, TERMINAL), Ok(first), "it can still ask what became of a command");
    assert_eq!(swarm.session(&new, TERMINAL), Ok(member.session));
    assert_eq!(swarm.page(member.session), None, "it starts with no page");
    assert_eq!(swarm.task(a, "login").unwrap(), member);
}

#[test]
fn a_session_closes_with_its_page_and_the_others_go_on() {
    let mut swarm = Swarm::default();
    let (a, _) = run(&mut swarm);
    let ((login, _), (search, _)) = (session(&mut swarm, a, "login"), session(&mut swarm, a, "search"));
    swarm.page_opened(login, 9);
    swarm.page_opened(search, 10);
    swarm.pages_gone(&[1, 9]);
    assert_eq!(swarm.live(login), Err(Refused::SessionClosed("s_login".into())));
    assert_eq!((swarm.page(login), swarm.page(search)), (None, Some(10)));
    assert!(swarm.live(search).is_ok());
    assert_eq!(swarm.open_sessions(a), 1);
    assert_eq!(swarm.task(a, "login").unwrap_err(), "session closed: s_login takes no more commands");
    assert_eq!(swarm.task(a, "pay").unwrap_err(), "no such task: run_1 has none called pay");
}

#[test]
fn a_run_closes_with_its_sessions_and_no_other_does() {
    let mut swarm = Swarm::default();
    let ((a, handle), (b, _)) = (run(&mut swarm), run(&mut swarm));
    let ((login, _), (search, _), (others, _)) = (session(&mut swarm, a, "login"), session(&mut swarm, a, "search"), session(&mut swarm, b, "login"));
    swarm.page_opened(login, 9);
    swarm.page_opened(others, 11);
    assert_eq!(swarm.close_run(a), [9], "one of them had no page yet");
    for session in [login, search] {
        assert_eq!(swarm.live(session), Err(Refused::RunClosed(a)));
    }
    assert_eq!((swarm.open_run(&handle, TERMINAL), swarm.run(&handle, TERMINAL)), (Err(Refused::RunClosed(a)), Ok(a)));
    assert!(swarm.create(a, "pay", WEBKIT, Ok(())).unwrap_err().starts_with("run closed"));
    assert!(swarm.live(others).is_ok());
}

#[test]
fn the_runs_of_a_terminal_that_ended_close_and_those_of_others_do_not() {
    let mut swarm = Swarm::default();
    let ((a, _), (b, _)) = (run(&mut swarm), run(&mut swarm));
    let (c, _) = swarm.start(OTHER, "other", JOBS).unwrap();
    let sessions = [a, b, c].map(|r| session(&mut swarm, r, "login").0);
    for (session, pane) in sessions.into_iter().zip([9, 10, 11]) {
        swarm.page_opened(session, pane);
    }
    assert_eq!(swarm.terminals_ended(&[TERMINAL, 77]), [9, 10]);
    assert_eq!(sessions.map(|s| swarm.live(s).is_ok()), [false, false, true]);
    assert!(swarm.terminals_ended(&[TERMINAL]).is_empty(), "once");
}

#[test]
fn what_a_terminal_and_a_run_may_have_is_bounded() {
    let mut swarm = Swarm::default();
    let runs: Vec<RunId> = (0..MOST_RUNS).map(|_| run(&mut swarm).0).collect();
    assert!(swarm.start(TERMINAL, "more", JOBS).unwrap_err().contains("8 runs open"));
    assert!(swarm.start(OTHER, "more", JOBS).is_ok(), "another terminal has its own");
    let _ = swarm.close_run(runs[0]);
    assert!(swarm.start(TERMINAL, "more", JOBS).is_ok());

    let a = runs[1];
    for n in 0..MOST_OPEN {
        session(&mut swarm, a, &format!("t{n}"));
    }
    assert!(swarm.create(a, "more", WEBKIT, Ok(())).unwrap_err().contains("16 sessions open"));
    for _ in MOST_OPEN..MOST_MADE {
        let last = swarm.task(a, "t0").unwrap().session;
        let _ = swarm.close_session(last);
        session(&mut swarm, a, "t0");
    }
    let last = swarm.task(a, "t0").unwrap().session;
    let _ = swarm.close_session(last);
    assert!(swarm.create(a, "t0", WEBKIT, Ok(())).unwrap_err().contains("made 256 sessions"));
}

#[test]
fn old_closed_runs_are_forgotten_and_open_ones_never() {
    let mut swarm = Swarm::default();
    let (stays, _) = run(&mut swarm);
    let handles: Vec<String> = (0..REMEMBERED + 3)
        .map(|_| {
            let (id, handle) = run(&mut swarm);
            let _ = swarm.close_run(id);
            handle
        })
        .collect();
    run(&mut swarm);
    assert_eq!(swarm.run(&handles[0], TERMINAL), Err(Refused::UnknownRun));
    assert!(swarm.run(handles.last().unwrap(), TERMINAL).is_ok());
    assert!(swarm.create(stays, "login", WEBKIT, Ok(())).is_ok());
}

#[test]
fn only_what_makes_a_handle_prints_it() {
    let mut swarm = Swarm::default();
    let (a, handle) = run(&mut swarm);
    let started = Reply::started(a, &handle, "checkout-suite", JOBS);
    assert_eq!(started.print(false), format!("ok  {handle}"));
    let json: serde_json::Value = serde_json::from_str(&started.print(true)).unwrap();
    assert_eq!((json["ok"].as_bool(), json["run"].as_str(), json["handle"].as_str()), (Some(true), Some("run_1"), Some(handle.as_str())));

    let (member, login) = swarm.create(a, "login", WEBKIT, Ok(())).unwrap();
    let created = Reply::created(&member, &login, WEBKIT, &Ok(()));
    assert_eq!(created.print(false), format!("ok  {login}"));
    let json: serde_json::Value = serde_json::from_str(&created.print(true)).unwrap();
    assert_eq!((json["session"].as_str(), json["attempt"].as_u64(), json["storage"].as_str()), (Some("s_login"), Some(1), Some("isolated")));
    assert_eq!((json["ok"].as_bool(), json["state"].as_str()), (Some(true), Some("open")));

    swarm.page_opened(member.session, 9);
    let status = swarm.status(a, |_| Some(Look { url: "http://127.0.0.1:8000/a".into(), driver: "agent", waiting: 1 }));
    let secrets = [&handle, &login].map(|h| h.rsplit_once('-').unwrap().1.to_string());
    let others = [status, Reply::cancelled(&member, 2), Reply::closed(&member, 1), Reply::run_closed(a, 1), Reply::error(swarm.session(&login, OTHER).unwrap_err())];
    for reply in others {
        for json in [false, true] {
            assert!(secrets.iter().all(|s| !reply.print(json).contains(s)), "{}", reply.print(json));
        }
    }
}

#[test]
fn a_status_says_what_each_session_is_at() {
    let mut swarm = Swarm::default();
    let (a, _) = swarm.start(TERMINAL, "checkout-suite", 3).unwrap();
    let see = |swarm: &Swarm| {
        let look = |pane| (pane == 9).then(|| Look { url: "http://127.0.0.1:8000/a".into(), driver: "person", waiting: 2 });
        let reply = swarm.status(a, look);
        (reply.print(false), serde_json::from_str::<serde_json::Value>(&reply.print(true)).unwrap())
    };
    assert_eq!(see(&swarm).0, "ok  run_1 “checkout-suite” is open, 0 of 0 sessions open, 3 at a time");
    let (login, _) = session(&mut swarm, a, "login");
    let (search, _) = session(&mut swarm, a, "search");
    let _ = swarm.close_session(search);
    session(&mut swarm, a, "search");
    let (pay, _) = session(&mut swarm, a, "pay");
    let _ = swarm.close_session(pay);
    swarm.page_opened(login, 9);
    let (text, json) = see(&swarm);
    assert_eq!(
        text,
        "ok  run_1 “checkout-suite” is open, 2 of 3 sessions open, 3 at a time\n\
         s_login  open  WebKit  http://127.0.0.1:8000/a  the person has it  2 waiting\n\
         s_search  open  WebKit  attempt 2  no page yet\n\
         s_pay  closed  WebKit"
    );
    let rows = json["sessions"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!((rows[0]["waiting"].as_u64(), rows[1]["attempt"].as_u64(), rows[2]["state"].as_str()), (Some(2), Some(2), Some("closed")));
    assert!(rows[1]["url"].is_null());
}

#[test]
fn an_error_is_one_in_both_forms() {
    let reply = Reply::error(Refused::UnknownSession);
    assert_eq!(reply.print(false), "error  unknown session: none has this handle");
    assert_eq!(reply.print(true), r#"{"ok":false,"error":"unknown session: none has this handle"}"#);
}

#[test]
fn a_session_that_cannot_have_what_it_asks_for_is_blocked_and_says_why() {
    let mut swarm = Swarm::default();
    let (a, _) = run(&mut swarm);
    let why = "Google Chrome is not installed";
    let (member, handle) = swarm.create(a, "login", CHROME, Err(why.into())).unwrap();
    let refused = swarm.live(member.session).unwrap_err();
    assert_eq!(refused.to_string(), "session blocked: s_login has no page, as Google Chrome is not installed");
    assert_eq!(swarm.session(&handle, TERMINAL), Ok(member.session), "its handle is good");
    assert_eq!(swarm.open_sessions(a), 0, "it takes no room");
    let status = swarm.status(a, |_| None);
    assert!(status.print(false).ends_with("\ns_login  blocked  Chrome  Google Chrome is not installed"), "{}", status.print(false));
    let json: serde_json::Value = serde_json::from_str(&status.print(true)).unwrap();
    assert_eq!((json["sessions"][0]["state"].as_str(), json["sessions"][0]["why"].as_str()), (Some("blocked"), Some(why)));

    // Who only reads the first word, or `ok`, does not go on with it.
    let created = Reply::created(&member, &handle, CHROME, &Err(why.into()));
    assert!(created.print(false).starts_with(&format!("blocked  {handle}\nnote  {why}\n")), "{}", created.print(false));
    let json: serde_json::Value = serde_json::from_str(&created.print(true)).unwrap();
    assert_eq!((json["ok"].as_bool(), json["state"].as_str(), json["error"].as_str()), (Some(false), Some("blocked"), Some(why)));
    assert_eq!(json["handle"].as_str(), Some(handle.as_str()));

    // Made again it works, with no need to close it first.
    let (again, _) = swarm.create(a, "login", WEBKIT, Ok(())).unwrap();
    assert_eq!(again.attempt, 2);
    assert!(swarm.live(again.session).is_ok());
    assert_eq!(swarm.live(member.session), Err(Refused::Stale("s_login".into())));
}

#[test]
fn a_blocked_session_can_be_closed_and_closes_with_its_run() {
    let mut swarm = Swarm::default();
    let (a, _) = run(&mut swarm);
    let (first, _) = swarm.create(a, "login", CHROME, Err("no".into())).unwrap();
    let (second, _) = swarm.create(a, "search", CHROME, Err("no".into())).unwrap();
    assert_eq!(swarm.task(a, "login").unwrap(), first);
    assert_eq!(swarm.close_session(first.session), None);
    assert_eq!(swarm.live(first.session), Err(Refused::SessionClosed("s_login".into())));
    assert!(swarm.close_run(a).is_empty());
    assert_eq!((swarm.live(second.session), swarm.is_open(a)), (Err(Refused::RunClosed(a)), false));
}

#[test]
fn a_session_with_a_shared_login_says_so() {
    let mut swarm = Swarm::default();
    let (a, _) = run(&mut swarm);
    let setup = Setup { storage: Storage::SharedAuth, ..WEBKIT };
    let (member, handle) = swarm.create(a, "login", setup, Ok(())).unwrap();
    assert_eq!(swarm.setup(member.session), Some(setup));
    let status = swarm.status(a, |_| None);
    assert!(status.print(false).ends_with("\ns_login  open  WebKit  shared auth  no page yet"), "{}", status.print(false));
    for reply in [status, Reply::created(&member, &handle, setup, &Ok(()))] {
        assert!(reply.print(true).contains(r#""storage":"shared-auth""#), "{}", reply.print(true));
    }
}

#[test]
fn the_engines_say_what_they_can_do_and_why_not() {
    let able = |engine, ready: Result<(), &str>, apart: Result<(), &str>| Able { engine, ready: ready.map_err(String::from), apart: apart.map_err(String::from) };
    let both = [able(Engine::WebKit, Ok(()), Ok(())), able(Engine::Chrome, Err("Chrome is not installed"), Ok(()))];
    let reply = Reply::engines(&both, Engine::WebKit);
    assert_eq!(
        reply.print(false),
        "ok  1 of 2 engines can be used for sessions\n\
         WebKit  available, with isolated sessions and shared auth  used without --engine\n\
         Chrome  not available: Chrome is not installed"
    );
    let json: serde_json::Value = serde_json::from_str(&reply.print(true)).unwrap();
    let rows = json["engines"].as_array().unwrap();
    assert_eq!((rows[0]["available"].as_bool(), rows[0]["isolated"].as_bool(), rows[0]["shared_auth"].as_bool()), (Some(true), Some(true), Some(true)));
    assert_eq!((rows[1]["available"].as_bool(), rows[1]["isolated"].as_bool(), rows[1]["why"].as_str()), (Some(false), Some(false), Some("Chrome is not installed")));
    // It runs, but would not keep one apart from another.
    let one = able(Engine::Chrome, Ok(()), Err("it is too old"));
    assert_eq!(one.can(), Err("it is too old".into()));
    let json: serde_json::Value = serde_json::from_str(&Reply::engines(&[one], Engine::Chrome).print(true)).unwrap();
    assert_eq!((json["engines"][0]["available"].as_bool(), json["engines"][0]["isolated"].as_bool()), (Some(true), Some(false)));
}
