//! A repository and a review of it, on a phone.

use nyx_remote::{ChangeKind, CommitAnswer, DiscardKind, Finding, FindingStatus, GitStatus, LineKind, Loaded, LookKind, LookOffer, LookTarget, Review};

use super::*;

const WAIT: Duration = Duration::from_secs(8);

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().into()
}

/// A repository with a commit, and a new tab in it.
fn in_a_repository(addr: &str, paired: &Paired, name: &str) -> (Session, u64, std::path::PathBuf, String) {
    let dir = home(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    for (key, value) in [("user.name", "Tester"), ("user.email", "tester@example.com")] {
        git(&dir, &["config", key, value]);
    }
    std::fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "First"]);
    let (session, pane) = in_a_new_tab(addr, paired);
    answer(&session, pane, &format!("cd ~/{name}")).unwrap();
    let end = Instant::now() + WAIT;
    let repo = loop {
        if let Some(repo) = session.git_repos(WAIT).unwrap().into_iter().find(|repo| repo.name == name) {
            break repo;
        }
        assert!(Instant::now() < end, "the repository is not listed");
        std::thread::sleep(Duration::from_millis(100));
    };
    println!("{repo:?}");
    // The home folder of a test can be behind a link, and is not `~` then.
    assert!(repo.folder.ends_with(&format!("/{name}")));
    assert_eq!((repo.branch.as_deref(), repo.agent.as_deref()), (Some("main"), None));
    (session, pane, dir, repo.id)
}

/// The status that is sent once `is` holds for it.
fn status(session: &Session, what: &str, is: impl Fn(&GitStatus) -> bool) -> GitStatus {
    let (began, mut last) = (Instant::now(), None);
    while began.elapsed() < WAIT {
        if let Some(Event::GitStatus { status: Loaded::Ready { value, .. }, .. }) = session.next_event(SECS(1)) {
            if is(&value) {
                println!("{what}: after {:?}", began.elapsed());
                return value;
            }
            last = Some(value);
        }
    }
    panic!("{what} never came: {last:?}");
}

/// Only in the repository that it makes. With `NYX_SHOTS` it keeps pictures of the
/// window, for a look at the Git panel when that is open.
#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn changes_are_discarded_and_had_back() {
    let (addr, paired) = paired("Live discarding test");
    let (session, _, dir, repo) = in_a_repository(&addr, &paired, "discarded");
    assert!(session.welcome().has(feature::GIT_DISCARD));
    session.git_watch(Some(&repo), WAIT).unwrap();
    status(&session, "nothing changed", |status| status.files.is_empty());
    std::fs::write(dir.join("a.txt"), "staged\n").unwrap();
    git(&dir, &["add", "a.txt"]);
    std::fs::write(dir.join("a.txt"), "edited\r\n").unwrap();
    std::fs::create_dir_all(dir.join("new")).unwrap();
    std::fs::write(dir.join("new/b c.txt"), "new\n").unwrap();
    session.git_refresh(&repo, WAIT).unwrap();
    let before = status(&session, "changed", |status| status.files.len() == 3);
    println!("{before:?}");
    let does: Vec<_> = before.files.iter().map(|file| (file.path.as_str(), file.staged, file.discard)).collect();
    assert_eq!(does, [("a.txt", true, None), ("a.txt", false, Some(DiscardKind::Restore)), ("new/b c.txt", false, Some(DiscardKind::Remove))]);
    seen(&session, "changed");

    let paths = ["a.txt".to_string(), "new/b c.txt".to_string()];
    let done = session.git_discard(&repo, &paths, WAIT).unwrap();
    println!("{done:?}");
    assert_eq!(done.discarded, 2);
    let after = status(&session, "discarded", |status| status.files.len() == 1);
    assert!(after.files[0].staged && after.files[0].discard.is_none());
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "staged\n");
    assert!(!dir.join("new").exists());
    let why = session.git_discard(&repo, &paths[..1], WAIT).unwrap_err().to_string();
    assert!(why.contains("a.txt is staged: unstage it first"), "{why}");

    session.git_undo_discard(&repo, &done.undo, WAIT).unwrap();
    assert_eq!(status(&session, "had back", |status| status.files.len() == 3), before);
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "edited\r\n");
    assert_eq!(std::fs::read_to_string(dir.join("new/b c.txt")).unwrap(), "new\n");

    // Newer work is not written over.
    let done = session.git_discard(&repo, &paths, WAIT).unwrap();
    std::fs::write(dir.join("a.txt"), "newer\n").unwrap();
    let why = session.git_undo_discard(&repo, &done.undo, WAIT).unwrap_err().to_string();
    println!("{why}");
    assert!(why.contains("a.txt changed after it was discarded, so nothing was put back"), "{why}");
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "newer\n");
    assert!(!dir.join("new").exists(), "nothing of it");
}

/// A picture of each window, in the folder `NYX_SHOTS`.
fn seen(session: &Session, name: &str) {
    let Some(folder) = std::env::var_os("NYX_SHOTS").map(std::path::PathBuf::from) else { return };
    std::thread::sleep(SECS(2));
    for (i, offer) in session.look_targets(WAIT).unwrap().into_iter().enumerate() {
        let LookOffer::Window { id, .. } = offer else { continue };
        let shot = session.look_shot(LookTarget { kind: LookKind::Window, id }, 2400, WAIT).unwrap();
        std::fs::write(folder.join(format!("{name}-{i}.jpg")), &shot.data).unwrap();
    }
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_repository_is_read_staged_and_committed() {
    let (addr, paired) = paired("Git phone");
    let (session, pane, dir, repo) = in_a_repository(&addr, &paired, "shop");
    session.git_watch(Some(&repo), WAIT).unwrap();
    status(&session, "nothing changed", |status| status.files.is_empty());

    // Changed in the terminal: it is sent by itself.
    answer(&session, pane, "echo four >> a.txt; echo new > new.txt").unwrap();
    let changed = status(&session, "two files", |status| status.files.len() == 2);
    println!("{changed:?}");
    assert_eq!((changed.files[0].path.as_str(), changed.files[0].kind, changed.files[0].added), ("a.txt", ChangeKind::Modified, 1));
    let diff = session.git_diff(&repo, "a.txt", false, WAIT).unwrap();
    println!("{diff:?}");
    assert_eq!(diff.hunks[0].lines.last().map(|line| (line.kind, line.new, line.text.as_str())), Some((LineKind::Added, Some(4), "four")));

    session.git_stage(&repo, &["a.txt".into(), "new.txt".into()], WAIT).unwrap();
    status(&session, "both staged", |status| status.files.iter().all(|file| file.staged));
    session.git_unstage(&repo, &["new.txt".into()], WAIT).unwrap();
    status(&session, "one staged", |status| status.files.iter().filter(|file| file.staged).count() == 1);

    // A hook that does not let it through.
    let hook = dir.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\necho 'lint: a.txt has four lines'\nexit 1\n").unwrap();
    assert!(Command::new("chmod").arg("+x").arg(&hook).status().unwrap().success());
    let refused = session.git_commit(&repo, "Say four", WAIT).unwrap();
    println!("{refused:?}");
    let CommitAnswer::Refused(refusal) = refused else { panic!("it was done") };
    assert_eq!((refusal.what.as_str(), refusal.words.as_str()), ("A hook refused the commit.", "lint: a.txt has four lines"));
    for why in [session.git_ask_to_mend(&repo, &refusal, WAIT), session.git_write_message(&repo, WAIT).map(drop)] {
        assert!(why.unwrap_err().to_string().contains("no agent runs in this repository"));
    }
    std::fs::remove_file(&hook).unwrap();

    let CommitAnswer::Done(done) = session.git_commit(&repo, "Say four\n\nAs asked.", WAIT).unwrap() else { panic!("it was refused") };
    println!("{done:?}");
    assert_eq!((done.summary.as_str(), done.files), ("Say four", 1));
    assert!(git(&dir, &["rev-parse", "HEAD"]).starts_with(&done.id));
    status(&session, "one file left", |status| status.files.len() == 1);
    let CommitAnswer::Refused(refusal) = session.git_commit(&repo, "Again", WAIT).unwrap() else { panic!("nothing was staged") };
    assert_eq!(refusal.what, "Nothing is staged.");

    // Without a name git is not to guess one.
    git(&dir, &["config", "--unset", "user.email"]);
    git(&dir, &["config", "user.useConfigOnly", "true"]);
    session.git_stage(&repo, &["new.txt".into()], WAIT).unwrap();
    let CommitAnswer::Refused(refusal) = session.git_commit(&repo, "Whose", WAIT).unwrap() else { panic!("it was done") };
    println!("{refusal:?}");
    assert_eq!(refusal.what, "Git does not know your name and email on this Mac.");

    assert!(session.git_status("0123456789abcdef", WAIT).is_err() && session.git_status("/", WAIT).is_err());
    answer(&session, pane, "cd ~").unwrap();
    std::thread::sleep(SECS(1));
    assert!(session.git_status(&repo, WAIT).is_err(), "it is open in no tab any more");
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

/// The first finding of the newest review that is sent once `is` holds for it.
fn finding(session: &Session, what: &str, is: impl Fn(&Review, &Finding) -> bool) -> (Review, Finding) {
    let (began, mut last) = (Instant::now(), None);
    while began.elapsed() < WAIT {
        if let Some(Event::Findings { reviews: Loaded::Ready { value, .. }, .. }) = session.next_event(SECS(1)) {
            if let Some(review) = value.first()
                && let Some(finding) = review.findings.first().filter(|finding| is(review, finding))
            {
                println!("{what}: after {:?}", began.elapsed());
                return (review.clone(), finding.clone());
            }
            last = Some(value);
        }
    }
    panic!("{what} never came: {last:?}");
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_review_is_read_answered_and_sent_to_an_agent() {
    let source = home("agent.c");
    std::fs::write(&source, AGENT).unwrap();
    assert!(Command::new("cc").arg("-o").arg(home("claude")).arg(&source).status().unwrap().success());
    let (addr, paired) = paired("Review phone");
    let (session, pane, dir, repo) = in_a_repository(&addr, &paired, "reviewed");
    std::fs::write(dir.join("a.txt"), "one\nTWO\nthree\n").unwrap();
    let json = r#"{"version":1,"id":"loud","sequence":1,"severity":"high","category":"correctness","confidence":"reproduced","title":"It is loud","impact":"Everybody hears it.","evidence":"TWO is in capitals.","locations":[{"kind":"diff","path":"a.txt","side":"new","start":2,"end":2}]}"#;
    std::fs::write(home("finding.json"), json).unwrap();
    session.findings_watch(WAIT).unwrap();
    let nyx = std::env::var("NYX_LIVE").unwrap();
    // Not the one of a run before this, which NyX still has.
    let title = format!("Loudness-{}", std::process::id());
    answer(&session, pane, &format!("r=$('{nyx}' review start --title {title} --agent reader); '{nyx}' review add $r --json ~/finding.json")).unwrap();
    let (review, found) = finding(&session, "the finding", |review, _| review.title == title);
    println!("{review:#?}");
    assert_eq!((review.repo.as_deref(), review.reviewers.as_slice(), review.subject.as_str()), (Some(repo.as_str()), &["reader".to_string()][..], "working tree"));
    assert_eq!((found.path.as_str(), found.start, found.status, found.stale), ("a.txt", 2, FindingStatus::Open, false));
    let id = found.id.as_str();
    let lines = session.findings_lines(id, WAIT).unwrap();
    println!("{lines:?}");
    assert!(!lines.stale && lines.hunk.lines.iter().any(|line| line.new == Some(2) && line.text == "TWO"));

    session.findings_acknowledge(id, WAIT).unwrap();
    finding(&session, "acknowledged", |_, finding| finding.status == FindingStatus::Acknowledged);
    session.findings_dismiss(id, WAIT).unwrap();
    finding(&session, "dismissed", |_, finding| finding.status == FindingStatus::Dismissed);
    session.findings_reopen(id, WAIT).unwrap();
    finding(&session, "open again", |_, finding| finding.status == FindingStatus::Open);

    let text = session.findings_repair_text(&[id.into()], WAIT).unwrap();
    println!("{text}");
    assert!(text.contains("It is loud") && text.contains("TWO"));

    // It goes to an agent, and to nothing else.
    let ask = |pane| session.findings_ask_repair(&[id.into()], pane, Some("Gently, please."), WAIT);
    assert!(ask(None).is_err(), "NyX starts no agent");
    assert!(ask(Some(pane)).is_err(), "a shell would run it");
    answer(&session, pane, "~/claude ~/repair.txt").unwrap();
    let end = Instant::now() + WAIT;
    let target = loop {
        if let Some(target) = session.findings_agents(WAIT).unwrap().into_iter().find(|target| target.pane == Some(pane)) {
            break target;
        }
        assert!(Instant::now() < end, "the agent is no target");
        std::thread::sleep(Duration::from_millis(200));
    };
    println!("{target:?}");
    assert_eq!((target.name.as_str(), target.note.as_str()), ("claude", "In reviewed, started a review"));
    std::thread::sleep(SECS(1));
    ask(Some(pane)).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let read = std::fs::read_to_string(home("repair.txt")).unwrap().replace('|', "");
    assert!(read.starts_with("<esc>[200~Gently, please.\n\n") && read.ends_with("<esc>[201~<return>"), "{read}");
    assert_eq!(read.trim_start_matches("<esc>[200~Gently, please.\n\n").trim_end_matches("<esc>[201~<return>").trim_end(), text.trim_end());

    // It goes on with its own review, which is not finished, and looks at a finding again.
    let asked = |what: &str| {
        std::thread::sleep(Duration::from_millis(500));
        let read = std::fs::read_to_string(home("repair.txt")).unwrap().replace('|', "");
        let last = read.rsplit("<esc>[200~").next().unwrap().to_string();
        println!("--- it was asked:\n{last}\n---");
        assert!(last.contains(what) && last.ends_with("<esc>[201~<return>"), "{last}");
    };
    session.findings_continue_review(&review.id, WAIT).unwrap();
    asked("nyx review finish");
    session.findings_review_again(id, WAIT).unwrap();
    asked("loud resolved");

    // The agent ends, and the lines are changed.
    answer(&session, pane, "bye").unwrap();
    std::thread::sleep(SECS(1));
    answer(&session, pane, "printf 'one\\nTwo\\nthree\\n' > a.txt").unwrap();
    finding(&session, "stale", |_, finding| finding.stale);
    let then = session.findings_lines(id, WAIT).unwrap();
    let now = session.findings_lines_now(id, WAIT).unwrap();
    println!("{then:?}\n{now:?}");
    assert!(then.stale && then.hunk.lines.iter().any(|line| line.text == "TWO"));
    assert!(now.hunk.lines.iter().any(|line| line.text == "Two"));
    for refused in [session.findings_repair_diff(id, WAIT).map(drop), session.findings_review_again(id, WAIT), session.findings_continue_review(&review.id, WAIT), session.findings_ask_review(Some(pane), None, WAIT), session.findings_ask_review(None, None, WAIT)] {
        println!("{}", refused.unwrap_err());
    }
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
