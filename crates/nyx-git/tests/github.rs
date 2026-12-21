//! Runs the GitHub part against a stand-in `gh`: a shell script that records
//! its arguments, stdin and folder and prints a canned answer. Nothing here
//! needs gh or the network; it checks what really reaches the program, how
//! its exit is read, and that a time-out kills it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use nyx_git::github::{CommentKind, GitHub, MergeMethod, MergeOptions, NewPullRequest, PrChange, PrFilter, PrSort, ReactionContent, ReviewEvent, ReviewTarget};
use nyx_git::{Error, Repo};

/// A temporary folder removed at the end of the test.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("nyx-git-gh-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir.canonicalize().unwrap())
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A stand-in gh in `t` that answers with `stdout`, `stderr` and `code`.
fn fake_gh(t: &Temp, stdout: &str, stderr: &str, code: i32, delay: Option<u32>) -> PathBuf {
    let dir = &t.0;
    std::fs::write(dir.join("response"), stdout).unwrap();
    std::fs::write(dir.join("error"), stderr).unwrap();
    let sleep = delay.map(|s| format!("sleep {s}\n")).unwrap_or_default();
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{d}/args'\npwd > '{d}/cwd'\ncat > '{d}/stdin'\n{sleep}cat '{d}/response'\ncat '{d}/error' >&2\nexit {code}\n",
        d = dir.display()
    );
    let path = dir.join("gh");
    std::fs::write(&path, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn recorded(t: &Temp, what: &str) -> String {
    std::fs::read_to_string(t.0.join(what)).unwrap_or_default()
}

fn handle(program: PathBuf) -> GitHub {
    let mut gh = GitHub::new("github.com", "nyx-term", "nyx").unwrap();
    gh.set_program(Some(program));
    gh
}

#[test]
fn user_text_reaches_github_only_through_stdin() {
    let t = Temp::new("stdin");
    let gh = handle(fake_gh(&t, r#"{"data":{"addComment":{"clientMutationId":null}}}"#, "", 0, None));
    let body = "@/etc/passwd\n-x --admin\n\nSecond paragraph with \"quotes\".";
    gh.comment("PR_kwDOAAAAAM4AAAGi", body).unwrap();
    assert_eq!(recorded(&t, "args"), "api\ngraphql\n--hostname\ngithub.com\n--input\n-\n");
    let sent: serde_json::Value = serde_json::from_str(&recorded(&t, "stdin")).unwrap();
    assert_eq!(sent["variables"]["input"]["body"], body);
    assert_eq!(sent["variables"]["input"]["subjectId"], "PR_kwDOAAAAAM4AAAGi");
    assert_eq!(recorded(&t, "cwd").trim(), "/", "without a working tree gh runs in /");
}

#[test]
fn answers_and_failures_are_read() {
    let t = Temp::new("answers");
    let counts = r#"{"data":{"open":{"issueCount":3},"mine":{"issueCount":1},"requested":{"issueCount":0},"draft":{"issueCount":1},"merged":{"issueCount":40}}}"#;
    let gh = handle(fake_gh(&t, counts, "", 0, None));
    let c = gh.pr_counts().unwrap();
    assert_eq!((c.get(PrFilter::Open), c.get(PrFilter::Merged)), (3, 40));

    let not_found = r#"{"data":{"repository":{"pullRequest":null}},"errors":[{"type":"NOT_FOUND","path":["repository","pullRequest"],"message":"Could not resolve to a PullRequest with the number of 9999."}]}"#;
    let gh = handle(fake_gh(&t, not_found, "gh: Could not resolve to a PullRequest with the number of 9999.\n", 1, None));
    assert!(matches!(gh.pull_request(9999), Err(Error::NotFound(_))));

    let gh = handle(fake_gh(&t, "", "To get started with GitHub CLI, please run:  gh auth login\n", 4, None));
    assert_eq!(gh.pr_counts(), Err(Error::NotSignedIn("Not signed in to github.com · run gh auth login".into())));

    let gh = handle(fake_gh(&t, "", "error connecting to api.github.com\ncheck your internet connection or https://githubstatus.com\n", 1, None));
    assert!(matches!(gh.pull_requests(PrFilter::Open, PrSort::Updated, None), Err(Error::Offline(_))));

    // A mutation that GitHub refuses fails even though data came back.
    let refused = r#"{"data":{"mergePullRequest":null},"errors":[{"type":"UNPROCESSABLE","message":"Pull Request is not mergeable"}]}"#;
    let gh = handle(fake_gh(&t, refused, "gh: Pull Request is not mergeable\n", 1, None));
    assert_eq!(gh.merge("PR_1", Some("REF_1"), &MergeOptions::new(MergeMethod::Squash)), Err(Error::Other("Pull Request is not mergeable".into())));
    let sent: serde_json::Value = serde_json::from_str(&recorded(&t, "stdin")).unwrap();
    assert_eq!(sent["variables"]["input"]["mergeMethod"], "SQUASH");
}

#[test]
fn a_review_is_submitted_as_it_was_shown() {
    let t = Temp::new("submit-shown");
    // GitHub now has another pending review than the one shown: it is
    // never read, let alone submitted.
    let gh = handle(fake_gh(&t, r#"{"data":{"node":{"reviews":{"nodes":[{"id":"PRR_new","body":""}]}},"submitPullRequestReview":{"pullRequestReview":{"state":"COMMENTED"}},"addPullRequestReview":{"pullRequestReview":{"state":"APPROVED"}}}}"#, "", 0, None));
    let shown = ReviewTarget { head: Some("a3f9c21"), pending: Some("PRR_1") };
    gh.submit_review_as_shown("PR_1", &shown, ReviewEvent::Comment, Some("Looks right")).unwrap();
    let sent: serde_json::Value = serde_json::from_str(&recorded(&t, "stdin")).unwrap();
    assert_eq!(sent["variables"], serde_json::json!({ "input": { "pullRequestReviewId": "PRR_1", "event": "COMMENT", "body": "Looks right" } }));
    assert!(sent["query"].as_str().unwrap().contains("submitPullRequestReview("));
    // None was shown: a review at once, on the head shown.
    gh.submit_review_as_shown("PR_1", &ReviewTarget { head: Some("a3f9c21"), pending: None }, ReviewEvent::Approve, Some(" ")).unwrap();
    let sent: serde_json::Value = serde_json::from_str(&recorded(&t, "stdin")).unwrap();
    assert_eq!(sent["variables"], serde_json::json!({ "input": { "pullRequestId": "PR_1", "commitOID": "a3f9c21", "event": "APPROVE" } }));
}

/// Edits, reactions, state changes, review requests, re-runs and logs reach
/// gh as built: user text only on stdin, the REST delete with its host,
/// the re-run and the log with the repository named.
#[test]
fn conversation_and_checks_actions_reach_gh() {
    let t = Temp::new("conversation");
    let gh = handle(fake_gh(&t, r#"{"data":{"x":{"clientMutationId":null},"createPullRequest":{"pullRequest":{"number":431,"url":"u"}}}}"#, "", 0, None));
    let body = "--body-file=/etc/passwd\n@x";
    gh.edit_comment(CommentKind::ReviewComment, "PRRC_1", body).unwrap();
    assert_eq!(recorded(&t, "args"), "api\ngraphql\n--hostname\ngithub.com\n--input\n-\n");
    let sent: serde_json::Value = serde_json::from_str(&recorded(&t, "stdin")).unwrap();
    assert_eq!(sent["variables"]["input"], serde_json::json!({ "pullRequestReviewCommentId": "PRRC_1", "body": body }));
    gh.react("IC_1", ReactionContent::Rocket, false).unwrap();
    let sent: serde_json::Value = serde_json::from_str(&recorded(&t, "stdin")).unwrap();
    assert!(sent["query"].as_str().unwrap().contains("removeReaction("));
    assert_eq!(sent["variables"]["input"], serde_json::json!({ "subjectId": "IC_1", "content": "ROCKET" }));
    gh.change_pull_request("PR_1", PrChange::Ready).unwrap();
    assert!(recorded(&t, "stdin").contains("markPullRequestReadyForReview("));
    let new = NewPullRequest { base: "main".into(), head: "feat/x".into(), title: "T".into(), body: String::new(), draft: false };
    assert_eq!(gh.create_pull_request("R_1", &new).unwrap(), 431);
    gh.remove_review_requests(418, &["kenji-m".into()], &[]).unwrap();
    assert_eq!(recorded(&t, "args"), "api\n--hostname\ngithub.com\n--method\nDELETE\nrepos/nyx-term/nyx/pulls/418/requested_reviewers\n--input\n-\n");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&recorded(&t, "stdin")).unwrap(), serde_json::json!({ "reviewers": ["kenji-m"], "team_reviewers": [] }));
    gh.rerun(42, true).unwrap();
    assert_eq!(recorded(&t, "args"), "run\nrerun\n42\n--repo\ngithub.com/nyx-term/nyx\n--failed\n");
    let (log, cut) = gh.job_log(7).unwrap();
    assert!(!cut && log.contains("createPullRequest"), "gh's output, as it printed it");
    assert_eq!(recorded(&t, "args"), "run\nview\n--job\n7\n--log-failed\n--repo\ngithub.com/nyx-term/nyx\n");
    // gh refusing: its reason.
    let t = Temp::new("rerun-refused");
    let gh = handle(fake_gh(&t, "", "HTTP 403: Must have admin rights to Repository.\n", 1, None));
    assert!(gh.rerun(42, false).is_err());
}

#[test]
fn a_slow_gh_is_killed() {
    let t = Temp::new("slow");
    let mut gh = handle(fake_gh(&t, "{}", "", 0, Some(30)));
    gh.set_timeouts(Duration::from_millis(300), Duration::from_millis(300));
    let start = Instant::now();
    assert_eq!(gh.pr_counts(), Err(Error::TimedOut));
    assert!(start.elapsed() < Duration::from_secs(10), "the sleeping child must not hold the pipes open");
}

#[test]
fn a_missing_gh_is_reported() {
    let mut gh = GitHub::new("github.com", "nyx-term", "nyx").unwrap();
    gh.set_program(None);
    assert_eq!(gh.auth(), Err(Error::GhMissing));
    gh.set_program(Some(PathBuf::from("/nonexistent/nyx-git/gh")));
    assert_eq!(gh.pr_counts(), Err(Error::GhMissing));
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").status().unwrap().success();
    assert!(ok, "git {args:?}");
}

#[test]
fn a_checkout_finds_its_repository_and_checks_out_there() {
    let t = Temp::new("checkout");
    let work = t.0.join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "--quiet"]);
    git(&work, &["remote", "add", "origin", "git@github.com:you-dev/nyx.git"]);
    git(&work, &["remote", "add", "upstream", "https://github.com/nyx-term/nyx.git"]);
    let repo = Repo::open(&work).unwrap();
    let mut gh = GitHub::for_repo(&repo).unwrap();
    assert_eq!(gh.name_with_owner(), "nyx-term/nyx", "upstream wins, as in gh");
    gh.set_program(Some(fake_gh(&t, "", "", 0, None)));
    gh.checkout(418).unwrap();
    assert_eq!(recorded(&t, "args"), "pr\ncheckout\n418\n--repo\ngithub.com/nyx-term/nyx\n");
    assert_eq!(Path::new(recorded(&t, "cwd").trim()), repo.root());

    let lonely = t.0.join("lonely");
    std::fs::create_dir_all(&lonely).unwrap();
    git(&lonely, &["init", "--quiet"]);
    assert!(matches!(GitHub::for_repo(&Repo::open(&lonely).unwrap()), Err(Error::NotFound(_))));
}
