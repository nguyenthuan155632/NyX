//! How everything about the repositories is written. The names are those of
//! `Git.kt` and `Loaded.kt` in the app on the phone.

use super::agent_wire::{both, requests};
use super::bench::repo;
use crate::wire::{self, FromMac};
use crate::{
    ChangeKind, ChangedFile, CommitAnswer, CommitDone, DiffLine, DiscardKind, Event, FileDiff, GitDiscarded, GitRefusal, GitStatus, Hunk, LineKind, Loaded, Repo, Request, feature,
};

#[test]
fn a_repository_is_written_as_the_phone_reads_it() {
    both(repo("r1"), r#"{"id":"r1","name":"shop","folder":"~/shop","branch":"main"}"#);
    // The app has to be told that there is no branch.
    both(Repo { branch: None, agent: Some("claude".into()), ..repo("r1") }, r#"{"id":"r1","name":"shop","folder":"~/shop","branch":null,"agent":"claude"}"#);
}

fn status() -> GitStatus {
    let file = |path: &str, kind, staged, from: Option<&str>| ChangedFile { path: path.into(), kind, staged, added: 3, removed: 0, from: from.map(Into::into), discard: None };
    GitStatus { files: vec![file("a.rs", ChangeKind::Modified, false, None), file("b.rs", ChangeKind::Renamed, true, Some("c.rs"))] }
}

const STATUS: &str = r#"{"files":[{"path":"a.rs","kind":"Modified","staged":false,"added":3,"removed":0},{"path":"b.rs","kind":"Renamed","staged":true,"added":3,"removed":0,"from":"c.rs"}]}"#;

#[test]
fn a_status_and_its_push_are_written_as_the_phone_reads_them() {
    both(status(), STATUS);
    let kinds = vec![ChangeKind::Modified, ChangeKind::Added, ChangeKind::Deleted, ChangeKind::Renamed, ChangeKind::Untracked, ChangeKind::Conflicted];
    both(kinds, r#"["Modified","Added","Deleted","Renamed","Untracked","Conflicted"]"#);

    let ready = Loaded::Ready { value: status(), stale: false, read_at: Some(1_800_000_000) };
    let text = format!(r#"{{"t":"git_status","repo":"r1","status":{{"type":"ready","value":{STATUS},"readAt":1800000000}}}}"#);
    both(FromMac::GitStatus { repo: "r1".into(), status: ready.clone() }, &text);
    both(Event::GitStatus { repo: "r1".into(), status: ready }, &text);
    both(Loaded::<GitStatus>::Failed { message: "no".into() }, r#"{"type":"failed","message":"no"}"#);
    both(Loaded::<GitStatus>::Loading, r#"{"type":"loading"}"#);
    both(Loaded::Ready { value: 5, stale: true, read_at: None }, r#"{"type":"ready","value":5,"stale":true}"#);

    let text = r#"{"t":"git_repos","repos":[{"id":"r1","name":"shop","folder":"~/shop","branch":"main"}]}"#;
    both(FromMac::GitRepos { repos: vec![repo("r1")] }, text);
    both(Event::GitRepos { repos: vec![repo("r1")] }, text);
}

/// A Mac that says nothing of it does not discard the change.
#[test]
fn what_discarding_does_is_written_as_the_document_says() {
    let file = |kind, discard| ChangedFile { path: "a.rs".into(), kind, staged: false, added: 3, removed: 0, from: None, discard };
    both(file(ChangeKind::Modified, Some(DiscardKind::Restore)), r#"{"path":"a.rs","kind":"Modified","staged":false,"added":3,"removed":0,"discard":"restore"}"#);
    both(file(ChangeKind::Untracked, Some(DiscardKind::Remove)), r#"{"path":"a.rs","kind":"Untracked","staged":false,"added":3,"removed":0,"discard":"remove"}"#);
    both(file(ChangeKind::Conflicted, None), r#"{"path":"a.rs","kind":"Conflicted","staged":false,"added":3,"removed":0}"#);
    both(GitDiscarded { discarded: 4, undo: "1800000000-1a2b3c4d".into(), kept_until: 1_801_209_600 }, r#"{"discarded":4,"undo":"1800000000-1a2b3c4d","kept_until":1801209600}"#);
}

#[test]
fn a_diff_is_written_as_the_phone_reads_it() {
    let line = |kind, old, new, text: &str| DiffLine { kind, old, new, text: text.into() };
    let lines = vec![line(LineKind::Context, Some(1), Some(1), "a"), line(LineKind::Removed, Some(2), None, "b"), line(LineKind::Added, None, Some(2), "c")];
    let hunk = Hunk { old_start: 1, new_start: 1, section: Some("fn main()".into()), lines };
    both(
        FileDiff { path: "a.rs".into(), hunks: vec![hunk, Hunk::default()], truncated: true, binary: false },
        r#"{"path":"a.rs","hunks":[{"oldStart":1,"newStart":1,"section":"fn main()","lines":[
        {"kind":"Context","old":1,"new":1,"text":"a"},{"kind":"Removed","old":2,"new":null,"text":"b"},{"kind":"Added","old":null,"new":2,"text":"c"}]},
        {"oldStart":0,"newStart":0,"lines":[]}],"truncated":true}"#,
    );
    both(FileDiff { path: "a.png".into(), binary: true, ..FileDiff::default() }, r#"{"path":"a.png","hunks":[],"binary":true}"#);
}

/// The rest of each is what `CommitDone` and `GitRefusal` have in the app,
/// which passes over the `type`.
#[test]
fn what_came_of_a_commit_is_written_as_the_document_says() {
    both(
        CommitAnswer::Done(CommitDone { id: "4f2a91c".into(), summary: "Fix it".into(), files: 2 }),
        r#"{"type":"done","id":"4f2a91c","summary":"Fix it","files":2}"#,
    );
    let refusal = GitRefusal { what: "A hook refused.".into(), words: "lint: 1 error".into() };
    both(refusal.clone(), r#"{"what":"A hook refused.","words":"lint: 1 error"}"#);
    both(CommitAnswer::Refused(refusal), r#"{"type":"refused","what":"A hook refused.","words":"lint: 1 error"}"#);
}

#[test]
fn requests_about_repositories_are_written_as_the_document_says() {
    let (repo, paths) = (|| "r1".to_owned(), || vec!["a.rs".to_owned()]);
    let refusal = GitRefusal { what: "No.".into(), words: "lint".into() };
    requests(vec![
        (Request::GitRepos, r#"{"id":4,"t":"git_repos"}"#),
        (Request::GitStatus { repo: repo() }, r#"{"id":4,"t":"git_status","repo":"r1"}"#),
        (Request::GitRefresh { repo: repo() }, r#"{"id":4,"t":"git_refresh","repo":"r1"}"#),
        (Request::GitDiff { repo: repo(), path: "a.rs".into(), staged: true }, r#"{"id":4,"t":"git_diff","repo":"r1","path":"a.rs","staged":true}"#),
        (Request::GitStage { repo: repo(), paths: paths() }, r#"{"id":4,"t":"git_stage","repo":"r1","paths":["a.rs"]}"#),
        (Request::GitUnstage { repo: repo(), paths: paths() }, r#"{"id":4,"t":"git_unstage","repo":"r1","paths":["a.rs"]}"#),
        (Request::GitDiscard { repo: repo(), paths: paths() }, r#"{"id":4,"t":"git_discard","repo":"r1","paths":["a.rs"]}"#),
        (Request::GitUndoDiscard { repo: repo(), undo: "u1".into() }, r#"{"id":4,"t":"git_undo_discard","repo":"r1","undo":"u1"}"#),
        (Request::GitCommit { repo: repo(), message: "Fix".into() }, r#"{"id":4,"t":"git_commit","repo":"r1","message":"Fix"}"#),
        (Request::GitWriteMessage { repo: repo() }, r#"{"id":4,"t":"git_write_message","repo":"r1"}"#),
        (Request::GitAskToMend { repo: repo(), refusal }, r#"{"id":4,"t":"git_ask_to_mend","repo":"r1","refusal":{"what":"No.","words":"lint"}}"#),
        (Request::GitWatch { repo: None }, r#"{"id":4,"t":"git_watch"}"#),
        (Request::GitWatch { repo: Some(repo()) }, r#"{"id":4,"t":"git_watch","repo":"r1"}"#),
        (Request::GitUnwatch { repo: None }, r#"{"id":4,"t":"git_unwatch"}"#),
        (Request::GitUnwatch { repo: Some(repo()) }, r#"{"id":4,"t":"git_unwatch","repo":"r1"}"#),
    ]);
    let null = wire::read_call(br#"{"t":"git_watch","id":4,"repo":null}"#).unwrap().1;
    assert_eq!(null, Ok(Request::GitWatch { repo: None }));
    assert_eq!((feature::GIT, feature::GIT_DISCARD), ("git", "git_discard"));
}
