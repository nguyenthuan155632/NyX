//! Runs and sessions without an app: who may use which, and what closes with
//! what. Who goes on when is in `admission`, what comes of it in `outcomes`, and
//! what is told of that in `results`.

mod admission;
mod outcomes;
mod overview;
mod results;
mod reviewed;

use std::time::Duration;

use super::scenario::MOST_QUEUE;
use super::*;

const TERMINAL: u64 = 3;
const OTHER: u64 = 4;
const WEBKIT: Setup = Setup { engine: Engine::WebKit, storage: Storage::Profile, viewport: None };
const CHROME: Setup = Setup { engine: Engine::Chrome, ..WEBKIT };

/// A swarm with clocks that stand still until they are moved.
struct Bench {
    swarm: Swarm,
    now: Instant,
}

impl std::ops::Deref for Bench {
    type Target = Swarm;
    fn deref(&self) -> &Swarm {
        &self.swarm
    }
}

impl std::ops::DerefMut for Bench {
    fn deref_mut(&mut self) -> &mut Swarm {
        &mut self.swarm
    }
}

impl Bench {
    fn new() -> Bench {
        let mut swarm = Swarm::default();
        swarm.clock.set = Some(1_798_000_000_000);
        Bench { swarm, now: Instant::now() }
    }

    fn starts(&mut self, plan: Plan) -> (RunId, String) {
        self.starts_in(TERMINAL, plan)
    }

    fn starts_in(&mut self, terminal: u64, plan: Plan) -> (RunId, String) {
        self.swarm.start(terminal, "checkout-suite", plan, self.now).unwrap()
    }

    fn make(&mut self, run: RunId, name: &str, with: (Setup, Scenario), can: Result<(), String>) -> Result<(Member, String), String> {
        self.swarm.create(run, name, with, can, self.now)
    }

    fn adds(&mut self, run: RunId, name: &str) -> (SessionId, String) {
        let (member, handle) = self.make(run, name, (WEBKIT, Scenario::default()), Ok(())).unwrap();
        (member.session, handle)
    }

    /// One that comes after `others`.
    fn after(&mut self, run: RunId, name: &str, others: &[&str]) -> SessionId {
        let scenario = Scenario { after: others.iter().map(|n| n.to_string()).collect(), ..Scenario::default() };
        self.make(run, name, (WEBKIT, scenario), Ok(())).unwrap().0.session
    }

    fn ends(&mut self, session: SessionId, outcome: Outcome) -> bool {
        self.swarm.end(session, outcome, None, None, self.now)
    }

    fn asks(&mut self, session: SessionId) -> bool {
        self.swarm.asks(session, self.now) == Gate::Goes
    }

    fn sees(&self, run: RunId, look: impl Fn(u64) -> Option<Look>) -> (String, serde_json::Value) {
        both(&self.swarm.status(run, look, &Holds::default(), self.now))
    }

    fn passes_time(&mut self, seconds: u64) {
        self.now += Duration::from_secs(seconds);
        self.sleeps(seconds);
    }

    /// The Mac does, and only the clock of the day goes on.
    fn sleeps(&mut self, seconds: u64) {
        let clock = &mut self.swarm.clock.set;
        *clock = clock.map(|ms| ms + 1000 * seconds);
    }
}

fn both(reply: &Reply) -> (String, serde_json::Value) {
    (reply.print(false), serde_json::from_str(&reply.print(true)).unwrap())
}

fn closed(name: &str) -> Refused {
    Refused::Ended(name.into(), Outcome::Incomplete, None)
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
    let mut swarm = Bench::new();
    let ((a, first), (b, second)) = (swarm.starts(Plan::default()), swarm.starts(Plan::default()));
    assert_eq!((swarm.run(&first, TERMINAL), swarm.run(&second, TERMINAL)), (Ok(a), Ok(b)));
    // Two runs with a task of one name.
    let ((one, login), (two, again)) = (swarm.adds(a, "login"), swarm.adds(b, "login"));
    assert_ne!(login, again);
    assert_eq!((swarm.session(&login, TERMINAL), swarm.session(&again, TERMINAL)), (Ok(one), Ok(two)));
    assert_eq!(swarm.live(two).unwrap(), Member { run: b, parent: TERMINAL, session: two, task: "login".into(), attempt: 1 });
}

#[test]
fn a_name_or_a_wrong_secret_is_never_enough() {
    let mut swarm = Bench::new();
    let (a, first) = swarm.starts(Plan::default());
    let (b, second) = swarm.starts(Plan::default());
    let (_, login) = swarm.adds(a, "login");
    let (_, search) = swarm.adds(b, "search");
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
    let mut swarm = Bench::new();
    let (a, handle) = swarm.starts(Plan::default());
    let (_, login) = swarm.adds(a, "login");
    assert_eq!(swarm.run(&handle, OTHER), Err(Refused::WrongTerminal("run_1".into())));
    assert_eq!(swarm.session(&login, OTHER), Err(Refused::WrongTerminal("s_login".into())));
    // Which is told only to who has the secret.
    assert_eq!(swarm.session(&forged(&login), OTHER), Err(Refused::UnknownSession));
}

#[test]
fn a_task_that_is_tried_again_leaves_the_session_before_stale() {
    let mut swarm = Bench::new();
    let (a, _) = swarm.starts(Plan::default());
    let (first, old) = swarm.adds(a, "login");
    let taken = swarm.make(a, "login", (WEBKIT, Scenario::default()), Ok(())).unwrap_err();
    assert!(taken.contains("s_login already"), "{taken}");
    assert!(swarm.again(a, "login").unwrap_err().contains("still goes on"));
    assert!(swarm.again(a, "pay").unwrap_err().contains("no such task"));
    swarm.page_opened(first, 9);
    assert!(swarm.ends(first, Outcome::Incomplete));
    assert_eq!(swarm.live(first), Err(closed("s_login")));

    let (member, new) = swarm.make(a, "login", (CHROME, Scenario::default()), Ok(())).unwrap();
    assert_eq!((member.attempt, swarm.setup(member.session)), (2, Some(CHROME)));
    assert_eq!(swarm.live(first), Err(Refused::Stale("s_login".into())));
    assert_eq!(swarm.session(&old, TERMINAL), Ok(first), "it can still ask what became of a command");
    assert_eq!(swarm.session(&new, TERMINAL), Ok(member.session));
    assert_eq!(swarm.page(member.session), None, "it starts with no page");
    assert_eq!(swarm.task(a, "login").unwrap(), member);
}

#[test]
fn a_session_closes_with_its_page_and_the_others_go_on() {
    let mut swarm = Bench::new();
    let (a, _) = swarm.starts(Plan::default());
    let ((login, _), (search, _)) = (swarm.adds(a, "login"), swarm.adds(a, "search"));
    swarm.page_opened(login, 9);
    swarm.page_opened(search, 10);
    let now = swarm.now;
    swarm.pages_gone(vec![(1, None), (9, None)], now);
    let gone = "session closed: s_login has ended as cancelled (its page was closed)";
    assert_eq!(swarm.live(login).unwrap_err().to_string(), gone);
    assert_eq!((swarm.page(login), swarm.page(search)), (None, Some(10)));
    assert!(swarm.live(search).is_ok());
    assert_eq!(swarm.going(a), [search]);
    assert_eq!(swarm.task(a, "login").unwrap_err(), gone);
    assert_eq!(swarm.task(a, "pay").unwrap_err(), "no such task: run_1 has none called pay");
}

#[test]
fn a_run_closes_with_its_sessions_and_no_other_does() {
    let mut swarm = Bench::new();
    let ((a, handle), (b, _)) = (swarm.starts(Plan::default()), swarm.starts(Plan::default()));
    let ((login, _), (search, _), (others, _)) = (swarm.adds(a, "login"), swarm.adds(a, "search"), swarm.adds(b, "login"));
    swarm.page_opened(login, 9);
    swarm.page_opened(others, 11);
    let now = swarm.now;
    swarm.close_run(a, now);
    assert_eq!(swarm.ended_pages(), (vec![9], vec![]), "one of them had no page yet");
    for session in [login, search] {
        assert_eq!(swarm.live(session), Err(Refused::RunClosed(a)));
    }
    assert_eq!((swarm.open_run(&handle, TERMINAL), swarm.run(&handle, TERMINAL)), (Err(Refused::RunClosed(a)), Ok(a)));
    assert!(swarm.make(a, "pay", (WEBKIT, Scenario::default()), Ok(())).unwrap_err().starts_with("run closed"));
    assert!(swarm.live(others).is_ok());
}

#[test]
fn the_runs_of_a_terminal_are_those_it_started_and_that_are_open() {
    let mut swarm = Bench::new();
    let ((a, _), (b, _)) = (swarm.starts(Plan::default()), swarm.starts(Plan::default()));
    let (c, _) = swarm.starts_in(OTHER, Plan::default());
    assert_eq!(swarm.runs_of(&[TERMINAL, 77]), [a, b]);
    let now = swarm.now;
    swarm.close_run(a, now);
    assert_eq!((swarm.runs_of(&[TERMINAL]), swarm.runs_of(&[OTHER])), (vec![b], vec![c]));
    assert!(swarm.pages_of(&[TERMINAL]).is_empty(), "no session of them has a page yet");
}

#[test]
fn what_a_terminal_and_a_run_may_have_is_bounded() {
    let mut swarm = Bench::new();
    let now = swarm.now;
    let runs: Vec<RunId> = (0..MOST_RUNS).map(|_| swarm.starts(Plan::default()).0).collect();
    assert!(swarm.start(TERMINAL, "more", Plan::default(), now).unwrap_err().contains("8 runs open"));
    assert!(swarm.start(OTHER, "more", Plan::default(), now).is_ok(), "another terminal has its own");
    swarm.close_run(runs[0], now);
    assert!(swarm.start(TERMINAL, "more", Plan::default(), now).is_ok());

    let a = runs[1];
    let queue = Plan::default().queue;
    for n in 0..queue {
        swarm.adds(a, &format!("t{n}"));
    }
    let full = swarm.make(a, "more", (WEBKIT, Scenario::default()), Ok(())).unwrap_err();
    assert!(full.starts_with("32 tasks of run_2 wait already"), "{full}");
    // One that has its slot does not wait.
    let first = swarm.task(a, "t0").unwrap().session;
    assert!(swarm.asks(first));
    swarm.adds(a, "more");
    for _ in queue + 1..MOST_MADE {
        let last = swarm.task(a, "t1").unwrap().session;
        swarm.ends(last, Outcome::Cancelled);
        swarm.adds(a, "t1");
    }
    let last = swarm.task(a, "t1").unwrap().session;
    swarm.ends(last, Outcome::Cancelled);
    assert!(swarm.make(a, "t1", (WEBKIT, Scenario::default()), Ok(())).unwrap_err().contains("made 256 sessions"));
    assert!(queue < MOST_QUEUE);
}

#[test]
fn old_closed_runs_are_forgotten_and_open_ones_never() {
    let mut swarm = Bench::new();
    let now = swarm.now;
    let (stays, _) = swarm.starts(Plan::default());
    let handles: Vec<String> = (0..REMEMBERED + 3)
        .map(|_| {
            let (id, handle) = swarm.starts(Plan::default());
            swarm.close_run(id, now);
            handle
        })
        .collect();
    swarm.starts(Plan::default());
    assert_eq!(swarm.run(&handles[0], TERMINAL), Err(Refused::UnknownRun));
    assert!(swarm.run(handles.last().unwrap(), TERMINAL).is_ok());
    swarm.adds(stays, "login");
}

#[test]
fn a_run_is_remembered_from_when_it_closed_and_not_from_when_it_began() {
    let mut swarm = Bench::new();
    let now = swarm.now;
    let (long, handle) = swarm.starts(Plan::default());
    let others: Vec<String> = (0..REMEMBERED)
        .map(|_| {
            let (id, other) = swarm.starts(Plan::default());
            swarm.close_run(id, now);
            other
        })
        .collect();
    swarm.close_run(long, now);
    // Again: that is no other time.
    swarm.close_run(long, now);
    swarm.starts(Plan::default());
    assert_eq!(swarm.run(&handle, TERMINAL), Ok(long), "it closed last");
    assert_eq!(swarm.run(&others[0], TERMINAL), Err(Refused::UnknownRun));
    assert!(others[1..].iter().all(|other| swarm.run(other, TERMINAL).is_ok()));
}

#[test]
fn only_what_makes_a_handle_prints_it() {
    let mut swarm = Bench::new();
    let (a, handle) = swarm.starts(Plan::default());
    let (text, json) = both(&Reply::started(a, &handle, "checkout-suite", &Plan::default()));
    assert_eq!(text, format!("ok  {handle}"));
    assert_eq!((json["ok"].as_bool(), json["run"].as_str(), json["handle"].as_str()), (Some(true), Some("run_1"), Some(handle.as_str())));

    let (login, secret) = swarm.adds(a, "login");
    let (text, json) = both(&swarm.created(login, &secret));
    assert_eq!(text, format!("ok  {secret}"));
    assert_eq!((json["session"].as_str(), json["attempt"].as_u64(), json["storage"].as_str()), (Some("s_login"), Some(1), Some("profile")));
    assert_eq!((json["ok"].as_bool(), json["state"].as_str()), (Some(true), Some("waiting")));

    swarm.asks(login);
    swarm.page_opened(login, 9);
    let look = |_| Some(Look { url: "http://127.0.0.1:8000/a".into(), driver: "agent", waiting: 1, ..Look::default() });
    let (member, now) = (swarm.member(login).unwrap(), swarm.now);
    let secrets = [&handle, &secret].map(|h| h.rsplit_once('-').unwrap().1.to_string());
    let mut others = vec![swarm.status(a, look, &Holds::default(), now), swarm.results(a, now), swarm.brief(login), Reply::cancelled(&member, 2), Reply::noted(&member)];
    others.push(Reply::error(swarm.session(&secret, OTHER).unwrap_err()));
    swarm.ends(login, Outcome::Failed);
    others.extend([swarm.ended(login, 1), swarm.results(a, now), swarm.too_late(login).unwrap(), Reply::run_closed(a, 1)]);
    for reply in others {
        for json in [false, true] {
            assert!(secrets.iter().all(|s| !reply.print(json).contains(s)), "{}", reply.print(json));
        }
    }
}

#[test]
fn a_status_says_what_each_task_is_at() {
    let mut swarm = Bench::new();
    let (a, _) = swarm.starts(Plan { jobs: 3, ..Plan::default() });
    assert_eq!(swarm.sees(a, |_| None).0, "ok  run_1 “checkout-suite” is open: no tasks yet, 3 at a time");
    let ((login, _), (search, _), (pay, _), (more, _)) = (swarm.adds(a, "login"), swarm.adds(a, "search"), swarm.adds(a, "pay"), swarm.adds(a, "more"));
    for (session, page) in [(login, 9), (search, 10), (pay, 11)] {
        assert!(swarm.asks(session));
        swarm.page_opened(session, page);
    }
    let step = |text: &str| Report::Step(text.into());
    swarm.takes(login, &step("Add an item"), None).unwrap();
    swarm.takes(login, &step("Place the order"), None).unwrap();
    swarm.passes_time(2);
    swarm.ends(pay, Outcome::Failed);
    let (pay, _) = swarm.adds(a, "pay");
    assert!(!swarm.asks(more) || swarm.live(more).is_ok());
    let look = |pane| {
        let look = Look { url: format!("http://127.0.0.1:8000/{pane}"), driver: "agent", ..Look::default() };
        match pane {
            9 => Some(Look { driver: "person", waiting: 2, ..look }),
            10 => Some(Look { asks: true, ..look }),
            _ => None,
        }
    };
    let (text, json) = swarm.sees(a, look);
    assert_eq!(
        text,
        "ok  run_1 “checkout-suite” is open: 1 paused, 1 awaiting-input, 1 waiting, 1 running, 3 at a time\n\
         s_login  paused  WebKit  2.0 s  “Place the order”  http://127.0.0.1:8000/9  2 waiting\n\
         s_search  awaiting-input  WebKit  2.0 s  http://127.0.0.1:8000/10\n\
         s_pay  waiting  WebKit  attempt 2  it asked for no page yet\n\
         s_more  running  WebKit  0.0 s"
    );
    let rows = json["sessions"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!((rows[0]["waiting"].as_u64(), rows[2]["attempt"].as_u64(), rows[1]["state"].as_str()), (Some(2), Some(2), Some("awaiting-input")));
    assert_eq!((rows[0]["step"].as_str(), rows[0]["elapsed_ms"].as_u64(), json["counts"]["paused"].as_u64()), (Some("Place the order"), Some(2000), Some(1)));
    assert!(rows[3]["url"].is_null());
    // What it is at is no question once it has ended.
    swarm.ends(login, Outcome::TimedOut);
    assert!(swarm.sees(a, look).0.contains("s_login  timed-out  WebKit"));
    assert!(swarm.live(pay).is_ok());
}

#[test]
fn an_error_is_one_in_both_forms() {
    let reply = Reply::error(Refused::UnknownSession);
    assert_eq!(reply.print(false), "error  unknown session: none has this handle");
    assert_eq!(reply.print(true), r#"{"ok":false,"error":"unknown session: none has this handle"}"#);
}

#[test]
fn a_session_that_cannot_have_what_it_asks_for_is_blocked_and_says_why() {
    let mut swarm = Bench::new();
    let (a, _) = swarm.starts(Plan::default());
    let why = "Google Chrome is not installed";
    let (member, handle) = swarm.make(a, "login", (CHROME, Scenario::default()), Err(why.into())).unwrap();
    let refused = swarm.live(member.session).unwrap_err();
    assert_eq!(refused.to_string(), "session blocked: s_login takes no commands, as Google Chrome is not installed");
    assert_eq!(swarm.session(&handle, TERMINAL), Ok(member.session), "its handle is good");
    assert!(swarm.going(a).is_empty(), "it takes no room");
    let (text, json) = swarm.sees(a, |_| None);
    assert!(text.ends_with("\ns_login  blocked  Chrome  Google Chrome is not installed"), "{text}");
    assert_eq!((json["sessions"][0]["state"].as_str(), json["sessions"][0]["why"].as_str()), (Some("blocked"), Some(why)));

    // Who only reads the first word, or `ok`, does not go on with it.
    let (text, json) = both(&swarm.created(member.session, &handle));
    assert!(text.starts_with(&format!("blocked  {handle}\nnote  {why}\n")) && text.ends_with("or without --engine if that is why"), "{text}");
    assert_eq!((json["ok"].as_bool(), json["state"].as_str(), json["error"].as_str()), (Some(false), Some("blocked"), Some(why)));
    assert_eq!(json["handle"].as_str(), Some(handle.as_str()));

    // Made again it works, with no need to close it first.
    let (again, _) = swarm.make(a, "login", (WEBKIT, Scenario::default()), Ok(())).unwrap();
    assert_eq!(again.attempt, 2);
    assert!(swarm.live(again.session).is_ok());
    assert_eq!(swarm.live(member.session), Err(Refused::Stale("s_login".into())));
}

#[test]
fn a_session_says_whose_logins_it_has() {
    assert_eq!(Setup::default().storage, Storage::Profile);
    for (storage, line, word) in [(Storage::Profile, "", "profile"), (Storage::Isolated, "  isolated", "isolated"), (Storage::SharedAuth, "  shared auth", "shared-auth")] {
        let mut swarm = Bench::new();
        let (a, _) = swarm.starts(Plan::default());
        let setup = Setup { storage, ..WEBKIT };
        let (member, handle) = swarm.make(a, "login", (setup, Scenario::default()), Ok(())).unwrap();
        assert_eq!(swarm.setup(member.session), Some(setup));
        let (text, json) = swarm.sees(a, |_| None);
        assert!(text.ends_with(&format!("\ns_login  waiting  WebKit{line}  it asked for no page yet")), "{text}");
        assert_eq!(json["sessions"][0]["storage"].as_str(), Some(word));
        assert_eq!(both(&swarm.created(member.session, &handle)).1["storage"].as_str(), Some(word));
        let results: serde_json::Value = serde_json::from_str(&swarm.results(a, swarm.now).print(true)).unwrap();
        assert_eq!(results[0]["storage"].as_str(), Some(word));
    }
}

#[test]
fn the_engines_say_what_they_can_do_and_why_not() {
    let able = |engine, ready: Result<(), &str>, apart: Result<(), &str>| Able { engine, ready: ready.map_err(String::from), apart: apart.map_err(String::from) };
    let both = [able(Engine::WebKit, Ok(()), Ok(())), able(Engine::Chrome, Err("Chrome is not installed"), Ok(()))];
    let reply = Reply::engines(&both);
    assert_eq!(
        reply.print(false),
        "ok  1 of 2 engines can be used for sessions\n\
         WebKit  available, with the profile, isolated or with shared auth  used without --engine\n\
         Chrome  not available: Chrome is not installed"
    );
    let json: serde_json::Value = serde_json::from_str(&reply.print(true)).unwrap();
    let rows = json["engines"].as_array().unwrap();
    assert_eq!((rows[0]["profile"].as_bool(), rows[1]["profile"].as_bool()), (Some(true), Some(false)));
    assert_eq!((rows[0]["available"].as_bool(), rows[0]["isolated"].as_bool(), rows[0]["shared_auth"].as_bool()), (Some(true), Some(true), Some(true)));
    assert_eq!((rows[1]["available"].as_bool(), rows[1]["isolated"].as_bool(), rows[1]["why"].as_str()), (Some(false), Some(false), Some("Chrome is not installed")));
    // It runs, but would not keep one apart from another: one that does not ask
    // for that can use it.
    let one = able(Engine::Chrome, Ok(()), Err("it is too old"));
    assert_eq!([Storage::Profile, Storage::Isolated, Storage::SharedAuth].map(|storage| one.can(storage).is_ok()), [true, false, false]);
    assert_eq!(one.can(Storage::Isolated), Err("it is too old".into()));
    let reply = Reply::engines(&[one]);
    assert_eq!(reply.print(false), "ok  1 of 1 engines can be used for sessions\nChrome  available, with the profile only: it is too old");
    let json: serde_json::Value = serde_json::from_str(&reply.print(true)).unwrap();
    assert_eq!((json["engines"][0]["profile"].as_bool(), json["engines"][0]["why"].as_str()), (Some(true), Some("it is too old")));
    assert_eq!((json["engines"][0]["available"].as_bool(), json["engines"][0]["isolated"].as_bool()), (Some(true), Some(false)));
    assert_eq!(json["default"].as_str(), Some("webkit"), "also where that is not among them");
}

#[test]
fn a_task_is_tried_again_in_the_engine_it_had() {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan::default());
    for (name, setup) in [("login", WEBKIT), ("print", CHROME)] {
        let session = swarm.make(run, name, (setup, Scenario::default()), Ok(())).unwrap().0.session;
        swarm.ends(session, Outcome::Failed);
        assert_eq!(swarm.again(run, name).unwrap().0, setup, "{name}");
    }
}
