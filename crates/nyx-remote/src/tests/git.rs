//! A phone that has the repositories of the Mac.

use std::time::Duration;

use super::bench::{BROKEN, THINKS, Works, changed, repo};
use super::mac::{LONG, Mac, refused, times, until};
use super::shell::MOMENT;
use crate::limits::{MAX_DIFF_LINES, MAX_DISCARDS, MAX_ERRANDS, MAX_ERRANDS_IN_ALL, MAX_FILES, MAX_LINE, MAX_PATH, MAX_REPLY, MAX_REPOS, MAX_WATCHED, MAX_WORDS};
use crate::timing::Timing;
use crate::{
    CommitAnswer, CommitDone, DiffLine, Event, FileDiff, GitDiscarded, GitRefusal, GitStatus, Hunk, LineKind, Loaded, Repo, Request, Session, feature,
};

/// The status that `session` is told next.
fn told(session: &Session) -> (String, Result<GitStatus, String>) {
    match session.next_event(LONG) {
        Some(Event::GitStatus { repo, status: Loaded::Ready { value, stale: false, read_at: Some(_) } }) => (repo, Ok(value)),
        Some(Event::GitStatus { repo, status: Loaded::Failed { message } }) => (repo, Err(message)),
        other => panic!("no status but {other:?}"),
    }
}

fn paths(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn what_a_phone_asks_of_git_reaches_the_app() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    assert!(session.welcome().has(feature::GIT));
    assert_eq!(session.git_repos(LONG).unwrap(), [repo("r1")]);
    *mac.bench.status.lock().unwrap() = Ok(changed("a.rs"));
    assert_eq!(session.git_status("r1", LONG).unwrap(), changed("a.rs"));
    let diff = FileDiff { path: "a.rs".into(), hunks: vec![Hunk::default()], ..FileDiff::default() };
    *mac.bench.diff.lock().unwrap() = diff.clone();
    assert_eq!(session.git_diff("r1", "a.rs", true, LONG).unwrap(), diff);
    session.git_stage("r1", &paths(&["a.rs", "b c.rs"]), LONG).unwrap();
    session.git_unstage("r1", &paths(&["a.rs"]), LONG).unwrap();
    assert!(session.welcome().has(feature::GIT_DISCARD));
    let discarded = session.git_discard("r1", &paths(&["a.rs", "b c.rs"]), LONG).unwrap();
    assert_eq!(discarded, GitDiscarded { discarded: 2, undo: "u1".into(), kept_until: 1_800_000_000 });
    session.git_undo_discard("r1", "u1", LONG).unwrap();
    session.git_refresh("r1", LONG).unwrap();
    // What git says is an answer, not an error.
    let refusal = GitRefusal { what: "A hook refused.".into(), words: "lint: 1 error".into() };
    *mac.bench.commit.lock().unwrap() = CommitAnswer::Refused(refusal.clone());
    assert_eq!(session.git_commit("r1", "Fix\n\nit", LONG).unwrap(), CommitAnswer::Refused(refusal.clone()));
    session.git_ask_to_mend("r1", &refusal, LONG).unwrap();
    let done = CommitAnswer::Done(CommitDone { id: "4f2a91c".into(), summary: "Fix".into(), files: 1 });
    *mac.bench.commit.lock().unwrap() = done.clone();
    assert_eq!(session.git_commit("r1", "Fix", LONG).unwrap(), done);
    *mac.bench.message.lock().unwrap() = "Say it well".into();
    assert_eq!(session.git_write_message("r1", LONG).unwrap(), "Say it well");
    let expected = [
        "diff a.rs of r1 true",
        "stage [\"a.rs\", \"b c.rs\"] of r1",
        "unstage [\"a.rs\"] of r1",
        "discard [\"a.rs\", \"b c.rs\"] of r1",
        "undo u1 of r1",
        "refresh r1",
        "commit \"Fix\\n\\nit\" in r1",
        "mend \"A hook refused.\" \"lint: 1 error\" in r1",
        "commit \"Fix\" in r1",
        "write for r1",
    ];
    assert_eq!(*mac.host.done.lock().unwrap(), expected);

    *mac.host.refusal.lock().unwrap() = Some("not now".into());
    assert_eq!(refused(session.git_diff("r1", "a.rs", true, LONG)), "not now");
    assert_eq!(refused(session.git_stage("r1", &paths(&["a"]), LONG)), "not now");
    assert_eq!(refused(session.git_unstage("r1", &paths(&["a"]), LONG)), "not now");
    assert_eq!(refused(session.git_discard("r1", &paths(&["a"]), LONG)), "not now");
    assert_eq!(refused(session.git_undo_discard("r1", "u1", LONG)), "not now");
    assert_eq!(refused(session.git_refresh("r1", LONG)), "not now");
    assert_eq!(refused(session.git_commit("r1", "x", LONG)), "not now");
    assert_eq!(refused(session.git_write_message("r1", LONG)), "not now");
    assert_eq!(refused(session.git_ask_to_mend("r1", &refusal, LONG)), "not now");
}

#[test]
fn a_status_that_is_watched_comes_now_and_when_it_changes() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    mac.becomes("r1", Ok(changed("a.rs")));
    assert_eq!((session.next_event(MOMENT), mac.bench.looked()), (None, 0), "nobody watches, so nobody asks");
    session.git_watch(Some("r1"), LONG).unwrap();
    let first = session.next_event(LONG);
    assert_eq!(first, Some(Event::GitStatus { repo: "r1".into(), status: Loaded::Ready { value: changed("a.rs"), stale: false, read_at: Some(1_800_000_000) } }));
    mac.becomes("r1", Ok(changed("b.rs")));
    assert_eq!(told(&session), ("r1".into(), Ok(changed("b.rs"))));

    // The same again is not sent, whenever it is read.
    let looked = mac.bench.looked();
    mac.clock.forward(60);
    mac.server.git_changed("r1");
    until("it is looked at", || mac.bench.looked() > looked);
    session.git_refresh("r1", LONG).unwrap();
    mac.server.git_changed("r2");
    assert_eq!(session.next_event(MOMENT), None);
    // But to who asks for it again.
    session.git_watch(Some("r1"), LONG).unwrap();
    assert_eq!(told(&session), ("r1".into(), Ok(changed("b.rs"))));

    mac.becomes("r1", Err("the disk is gone".into()));
    assert_eq!(told(&session), ("r1".into(), Err("the disk is gone".into())));
    mac.becomes("r1", Ok(changed("b.rs")));
    assert_eq!(told(&session), ("r1".into(), Ok(changed("b.rs"))));
    // A refresh finds what nobody said.
    *mac.bench.status.lock().unwrap() = Ok(changed("c.rs"));
    session.git_refresh("r1", LONG).unwrap();
    assert_eq!(told(&session), ("r1".into(), Ok(changed("c.rs"))));

    session.git_unwatch(Some("r1"), LONG).unwrap();
    session.git_unwatch(Some("r1"), LONG).unwrap();
    until("no look is under way", || {
        let looked = mac.bench.looked();
        std::thread::sleep(MOMENT);
        mac.bench.looked() == looked
    });
    let looked = mac.bench.looked();
    mac.becomes("r1", Ok(changed("d.rs")));
    assert_eq!((session.next_event(MOMENT), mac.bench.looked()), (None, looked));
}

#[test]
fn the_list_of_repositories_is_watched_by_itself() {
    let mac = Works::new();
    let (one, two) = (mac.session(&mac.pair("One")), mac.session(&mac.pair("Two")));
    let list = |ids: &[&str]| Some(Event::GitRepos { repos: ids.iter().map(|id| repo(id)).collect() });
    one.git_watch(None, LONG).unwrap();
    assert_eq!(one.next_event(LONG), list(&["r1"]));
    two.git_watch(Some("r1"), LONG).unwrap();
    assert_eq!(told(&two).0, "r1");
    let becomes = |repos| *mac.bench.repos.lock().unwrap() = repos;
    becomes(Ok(vec![repo("r1"), repo("r2")]));
    mac.server.git_repos_changed();
    assert_eq!(one.next_event(LONG), list(&["r1", "r2"]));
    // A repository that changed may have another branch in the list. When that
    // cannot be read, it is read again.
    becomes(Err("busy".into()));
    mac.server.git_changed("r1");
    assert_eq!(one.next_event(MOMENT), None);
    becomes(Ok(vec![Repo { branch: None, ..repo("r1") }]));
    assert_eq!(one.next_event(LONG), Some(Event::GitRepos { repos: vec![Repo { branch: None, ..repo("r1") }] }));
    assert_eq!(two.next_event(MOMENT), None);
    one.git_unwatch(None, LONG).unwrap();
    becomes(Ok(Vec::new()));
    mac.server.git_repos_changed();
    assert_eq!(one.next_event(MOMENT), None);
}

#[test]
fn what_cannot_be_read_is_not_watched() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    mac.becomes("r1", Err("there is no such repository".into()));
    assert_eq!(refused(session.git_watch(Some("r1"), LONG)), "there is no such repository");
    mac.becomes("r1", Ok(changed("a.rs")));
    assert_eq!(session.next_event(MOMENT), None);
    for i in 0..MAX_WATCHED {
        session.git_watch(Some(&format!("r{i}")), LONG).unwrap();
        told(&session).1.unwrap();
    }
    assert!(refused(session.git_watch(None, LONG)).contains("32 things"));
    session.git_unwatch(Some("r3"), LONG).unwrap();
    session.git_watch(None, LONG).unwrap();
}

#[test]
fn many_changes_ask_the_app_a_few_times_and_the_last_always_arrives() {
    let mac = Works::with(Timing { gap: Duration::from_millis(50), ..times() });
    let session = mac.session(&mac.pair("Phone"));
    session.git_watch(Some("r1"), LONG).unwrap();
    let started = std::time::Instant::now();
    for i in 0..2000 {
        mac.becomes("r1", Ok(changed(&i.to_string())));
    }
    while told(&session).1 != Ok(changed("1999")) {}
    let most = started.elapsed().as_millis() / 50 + 3;
    assert!((mac.bench.looked() as u128) <= most, "{} times, at most {most}", mac.bench.looked());
    // A bug of the app that one repository finds is told, and no more.
    mac.becomes(BROKEN, Ok(GitStatus::default()));
    session.git_watch(Some(BROKEN), LONG).unwrap();
    assert_eq!(told(&session), (BROKEN.into(), Ok(GitStatus::default())));
    mac.becomes(BROKEN, Ok(changed("x")));
    assert_eq!(told(&session), (BROKEN.into(), Err("NyX could not read it".into())));
    mac.server.git_changed("r1");
    assert_eq!(told(&session), ("r1".into(), Ok(changed("x"))));
}

/// A hook, or an agent that thinks.
#[test]
fn what_takes_long_holds_up_nothing_else() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    session.git_watch(Some("r1"), LONG).unwrap();
    told(&session).1.unwrap();
    let long = |i| if i % 2 == 0 { session.git_commit("r1", "x", LONG).map(drop) } else { session.git_write_message("r1", LONG).map(drop) };
    let long = &long;
    std::thread::scope(|scope| {
        let hold = mac.bench.hold.lock().unwrap();
        let under_way: Vec<_> = (0..MAX_ERRANDS).map(|i| scope.spawn(move || long(i))).collect();
        until("all have begun", || mac.host.done.lock().unwrap().len() == MAX_ERRANDS);
        let error = refused(session.git_refresh("r1", LONG));
        assert!(error.contains("busy with 4"), "{error}");
        assert!(session.request(Request::Ping, LONG).unwrap().ok);
        mac.becomes("r1", Ok(changed("a.rs")));
        assert_eq!(told(&session).1, Ok(changed("a.rs")));
        drop(hold);
        assert!(under_way.into_iter().all(|one| one.join().unwrap().is_ok()));
    });
    until("there is room again", || session.git_commit("r1", "x", LONG).is_ok());
}

#[test]
fn what_a_phone_waited_for_ends_with_its_connection() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| session.git_write_message(THINKS, LONG));
        until("the agent thinks", || mac.host.done.lock().unwrap().len() == 1);
        std::thread::sleep(MOMENT);
        assert_eq!(mac.host.done.lock().unwrap().len(), 1, "the phone is there");
        session.close();
        assert!(waits.join().unwrap().is_err());
    });
    until("nobody waits for it", || mac.host.done.lock().unwrap().last().is_some_and(|done| done == "nobody waits"));
}

/// Such as a commit with a slow hook, of a phone that comes back again and again.
#[test]
fn what_goes_on_without_its_phone_is_counted() {
    let mac = Works::new();
    let phone = mac.pair("Phone");
    let hold = mac.bench.hold.lock().unwrap();
    let begun = || mac.host.done.lock().unwrap().len();
    for round in 1..=MAX_ERRANDS_IN_ALL / MAX_ERRANDS {
        let session = mac.session(&phone);
        std::thread::scope(|scope| {
            let under_way: Vec<_> = (0..MAX_ERRANDS).map(|_| scope.spawn(|| session.git_commit("r1", "x", LONG))).collect();
            until("all have begun", || begun() == round * MAX_ERRANDS);
            session.close();
            assert!(under_way.into_iter().all(|one| one.join().unwrap().is_err()));
        });
    }
    let session = mac.session(&phone);
    let error = refused(session.git_commit("r1", "x", LONG));
    assert!(error.contains("asked for before"), "{error}");
    assert_eq!(begun(), MAX_ERRANDS_IN_ALL);
    drop(hold);
    until("there is room again", || session.git_commit("r1", "x", LONG).is_ok());
}

#[test]
fn a_panic_while_it_takes_long_is_a_reply_too() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    assert_eq!(refused(session.git_commit(BROKEN, "x", LONG)), "something went wrong in NyX");
    assert!(session.request(Request::Ping, LONG).unwrap().ok);
}

#[test]
fn what_is_too_much_from_a_phone_never_reaches_git() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    let long = "x".repeat(MAX_PATH + 1);
    let words = |what: usize, words: usize| GitRefusal { what: "x".repeat(what), words: "x".repeat(words) };
    let refusals = [
        refused(session.git_status(&long, LONG)),
        refused(session.git_watch(Some(&long), LONG)),
        refused(session.git_refresh(&long, LONG)),
        refused(session.git_diff("r1", &long, true, LONG)),
        refused(session.git_stage("r1", std::slice::from_ref(&long), LONG)),
        refused(session.git_discard("r1", std::slice::from_ref(&long), LONG)),
        refused(session.git_undo_discard("r1", &long, LONG)),
        refused(session.git_commit("r1", &"x".repeat(MAX_REPLY + 1), LONG)),
        refused(session.git_write_message(&long, LONG)),
        refused(session.git_ask_to_mend("r1", &words(MAX_LINE + 1, 1), LONG)),
        refused(session.git_ask_to_mend("r1", &words(1, MAX_WORDS + 1), LONG)),
    ];
    assert!(refusals.iter().all(|why| why.contains("too long")), "{refusals:?}");
    assert!(refused(session.git_stage("r1", &[], LONG)).contains("from 1 to"));
    assert!(refused(session.git_unstage("r1", &vec!["a".into(); MAX_FILES + 1], LONG)).contains("from 1 to"));
    assert!(refused(session.git_discard("r1", &[], LONG)).contains("from 1 to 1000"));
    assert!(refused(session.git_discard("r1", &vec!["a".into(); MAX_DISCARDS + 1], LONG)).contains("from 1 to 1000"));
    assert_eq!((mac.host.done.lock().unwrap().len(), mac.bench.looked()), (0, 0));
    session.git_ask_to_mend("r1", &words(MAX_LINE, MAX_WORDS), LONG).unwrap();
}

#[test]
fn what_is_too_much_for_a_phone_is_cut() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    let mut repos = vec![repo("r"); MAX_REPOS + 5];
    repos.insert(0, repo(&"x".repeat(MAX_PATH + 1)));
    *mac.bench.repos.lock().unwrap() = Ok(repos);
    assert_eq!(session.git_repos(LONG).unwrap(), vec![repo("r"); MAX_REPOS]);
    let files = |count: usize, path: &str| GitStatus { files: vec![changed(path).files.remove(0); count] };
    *mac.bench.status.lock().unwrap() = Ok(files(MAX_FILES + 5, "a"));
    assert_eq!(session.git_status("r1", LONG).unwrap(), files(MAX_FILES, "a"));
    let deep = "\u{1b}".repeat(MAX_PATH);
    *mac.bench.status.lock().unwrap() = Ok(files(MAX_FILES, &deep));
    assert!((50..100).contains(&session.git_status("r1", LONG).unwrap().files.len()));

    let line = |text: &str| DiffLine { kind: LineKind::Context, old: Some(1), new: Some(1), text: text.into() };
    let diff = |hunks: Vec<Vec<DiffLine>>| {
        let hunks = hunks.into_iter().map(|lines| Hunk { lines, ..Hunk::default() }).collect();
        *mac.bench.diff.lock().unwrap() = FileDiff { path: "a".into(), hunks, ..FileDiff::default() };
        let diff = session.git_diff("r1", "a", false, LONG).unwrap();
        (diff.hunks.iter().map(|hunk| hunk.lines.len()).collect::<Vec<_>>(), diff.truncated)
    };
    let x = |count| vec![line("x"); count];
    assert_eq!(diff(vec![x(3), x(MAX_DIFF_LINES - 3)]), (vec![3, MAX_DIFF_LINES - 3], false));
    assert_eq!(diff(vec![x(3), x(MAX_DIFF_LINES), x(1)]), (vec![3, MAX_DIFF_LINES - 3], true));
    assert_eq!(diff(vec![x(MAX_DIFF_LINES), x(1)]), (vec![MAX_DIFF_LINES], true));
    assert_eq!(diff(vec![vec![line(&"x".repeat(MAX_LINE + 1))]]), (vec![1], true));
    let (left, truncated) = diff(vec![x(1), vec![line(&"\u{1b}".repeat(MAX_LINE)); 100], x(1)]);
    assert!(truncated && left.len() == 2 && (30..50).contains(&left[1]), "{left:?}");

    let words = format!("{}the end", "word\n".repeat(MAX_WORDS));
    *mac.bench.commit.lock().unwrap() = CommitAnswer::Refused(GitRefusal { what: "No.".into(), words });
    let CommitAnswer::Refused(refusal) = session.git_commit("r1", "x", LONG).unwrap() else { panic!("done") };
    assert!(refusal.words.starts_with("…\nword\n") && refusal.words.ends_with("the end") && refusal.words.len() <= MAX_WORDS);
    // And so it can be handed on as it is.
    session.git_ask_to_mend("r1", &refusal, LONG).unwrap();
    *mac.bench.message.lock().unwrap() = "x".repeat(MAX_REPLY + 1);
    let message = session.git_write_message("r1", LONG).unwrap();
    assert!(message.len() == MAX_REPLY && message.ends_with('…'));
}

#[test]
fn an_app_without_repositories_says_that_it_has_none() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    assert!(session.welcome().features.is_empty());
    let no = "this NyX does not show repositories";
    assert_eq!(refused(session.git_repos(LONG)), no);
    assert_eq!(refused(session.git_status("r1", LONG)), no);
    assert_eq!(refused(session.git_refresh("r1", LONG)), no);
    assert_eq!(refused(session.git_diff("r1", "a", true, LONG)), no);
    assert_eq!(refused(session.git_stage("r1", &paths(&["a"]), LONG)), no);
    assert_eq!(refused(session.git_unstage("r1", &paths(&["a"]), LONG)), no);
    assert_eq!(refused(session.git_discard("r1", &paths(&["a"]), LONG)), no);
    assert_eq!(refused(session.git_undo_discard("r1", "u1", LONG)), no);
    assert_eq!(refused(session.git_commit("r1", "x", LONG)), no);
    assert_eq!(refused(session.git_write_message("r1", LONG)), no);
    assert_eq!(refused(session.git_ask_to_mend("r1", &GitRefusal::default(), LONG)), no);
    assert_eq!(refused(session.git_watch(None, LONG)), no);
    assert_eq!(refused(session.git_watch(Some("r1"), LONG)), no);
    mac.server.git_changed("r1");
    mac.server.git_repos_changed();
    assert_eq!(session.next_event(MOMENT), None);
}
