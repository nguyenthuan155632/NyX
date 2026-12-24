//! The section on real repositories, through the panel.

use super::*;

/// Create, rename, check out (refused over local changes), delete
/// merged and unmerged branches, delete one with its remote branch,
/// and push one without an upstream, all through the panel's jobs, in
/// a folder of their own with a bare repository as origin.
#[test]
fn real_branches_through_the_panel() {
    let top = std::env::temp_dir().join(format!("nyx-branches-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    std::fs::create_dir_all(&top).unwrap();
    let top = top.canonicalize().unwrap();
    let (origin, work) = (top.join("origin.git"), top.join("work"));
    std::fs::create_dir_all(&work).unwrap();
    git(&top, &["init", "--quiet", "--bare", origin.to_str().unwrap()]);
    git(&origin, &["config", "core.hooksPath", origin.join("no-hooks").to_str().unwrap()]);
    git(&work, &["init", "--quiet"]);
    git(&work, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    quiet(&work);
    commit(&work, "a.txt", "one\n", "First");
    git(&work, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&work, &["push", "--quiet", "-u", "origin", "main"]);
    git(&work, &["branch", "merged"]);
    git(&work, &["switch", "--quiet", "-c", "topic"]);
    commit(&work, "b.txt", "b\n", "Topic work");
    git(&work, &["switch", "--quiet", "-c", "shared", "main"]);
    commit(&work, "c.txt", "c\n", "Shared work");
    git(&work, &["push", "--quiet", "-u", "origin", "shared"]);
    git(&work, &["switch", "--quiet", "-c", "other", "main"]);
    commit(&work, "a.txt", "two\n", "Other a");
    git(&work, &["switch", "--quiet", "main"]);

    let mut p = Panel::default();
    p.set_window(1440.0, 900.0);
    p.toggle();
    p.follow(Some(&work), None);
    p.go(Section::Branches);
    p.run_jobs();
    let all = names(&p);
    for n in ["main", "merged", "topic", "shared", "other", "origin/main", "origin/shared"] {
        assert!(all.contains(&n.to_string()), "{n} in {all:?}");
    }
    assert_eq!(all[0], "main", "the current branch first");
    let is = |p: &Panel, n: &str| names(p).contains(&n.to_string());

    // New branch from main, checked out once made.
    select(&mut p, &local_id("main"));
    p.key(&ch("n"), NONE);
    p.commit("feat/new");
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert_eq!(current(&p).as_deref(), Some("feat/new"));
    assert!(!p.editing());
    // Back to main with ↩.
    select(&mut p, &local_id("main"));
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert_eq!(current(&p).as_deref(), Some("main"));

    // Rename: the selection follows the new name.
    select(&mut p, &local_id("topic"));
    p.key(&ch("r"), NONE);
    p.commit("topic2");
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert!(is(&p, "topic2") && !is(&p, "topic"));
    assert_eq!(selected_id(&p), Some(local_id("topic2")));

    // Checkout over local changes git would overwrite: refused, said,
    // and the change is still there.
    std::fs::write(work.join("a.txt"), "local change\n").unwrap();
    p.refresh();
    p.run_jobs();
    select(&mut p, &local_id("other"));
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    let b = view(&p).banner.expect("why it was not checked out");
    assert_eq!(b.strong, "Not checked out.");
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "local change\n");
    assert_eq!(current(&p).as_deref(), Some("main"));
    git(&work, &["checkout", "--quiet", "--", "a.txt"]);

    // A merged branch: nothing lost, said so; Return does not delete.
    select(&mut p, &local_id("merged"));
    p.key(&Key::Backspace, NONE);
    p.run_jobs();
    let d = p.view(1.0).dialog.expect("the delete dialog");
    assert_eq!(d.text.iter().map(|s| s.text.as_str()).collect::<String>(), "It is merged into main: deleting it loses no commit.");
    p.key(&Key::Tab, NONE);
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert!(is(&p, "merged"));
    p.key(&Key::Backspace, CMD);
    p.run_jobs();
    assert!(!is(&p, "merged"));
    assert!(selected_id(&p).is_some_and(|id| id != local_id("merged")), "on a neighbour");

    // An unmerged branch: the commit it loses is said, and it goes.
    select(&mut p, &local_id("topic2"));
    p.key(&Key::Backspace, NONE);
    p.run_jobs();
    let d = p.view(1.0).dialog.expect("the delete dialog");
    assert_eq!(d.text.iter().map(|s| s.text.as_str()).collect::<String>(), "1 commit on this branch is not on any other branch. Deleting it loses that commit.");
    assert_eq!(d.check, None, "no upstream, no box");
    p.key(&Key::Backspace, CMD);
    p.run_jobs();
    assert!(!is(&p, "topic2"));

    // With its upstream: the box deletes origin/shared too.
    select(&mut p, &local_id("shared"));
    p.key(&Key::Backspace, NONE);
    p.run_jobs();
    let d = p.view(1.0).dialog.expect("the delete dialog");
    assert_eq!(d.check, Some(("Also delete origin/shared".into(), false)));
    assert!(d.text.iter().any(|s| s.text.contains("Deleting origin/shared as well loses 1 commit.")));
    p.key(&Key::Tab, Mods { shift: true, ..NONE });
    p.key(&ch(" "), NONE);
    p.key(&Key::Backspace, CMD);
    p.run_jobs();
    assert!(!is(&p, "shared") && !is(&p, "origin/shared"));
    assert!(!git(&origin, &["branch", "--list"]).contains("shared"), "gone from origin");

    // A branch without an upstream: Push sets it.
    select(&mut p, &local_id("feat/new"));
    assert_eq!(row_named_all(&p, "feat/new").sync, SyncCell::Text("—".into(), Tone::Dim));
    p.key(&ch("p"), NONE);
    p.run_jobs();
    assert_eq!(view(&p).banner, None);
    assert_eq!(row_named_all(&p, "feat/new").sync, SyncCell::Counts(0, 0));
    assert!(git(&origin, &["branch", "--list"]).contains("feat/new"));
    let _ = std::fs::remove_dir_all(&top);
}

/// ⌫ on one branch, then on another before the first is counted: the
/// first answer opens nothing, the second asks about its own branch
/// with its own counts, and ⌘⌫ deletes it. The same for ⌥⌘P.
#[test]
fn an_answer_for_an_earlier_request_is_dropped() {
    let mut p = panel();
    select(&mut p, &local_id("main"));
    p.key(&Key::Backspace, NONE);
    select(&mut p, &local_id("perf/glyph-atlas-batching"));
    p.key(&Key::Backspace, NONE);
    clear(&p);
    deliver(&mut p, READ, "unique", Ok(unique("main", 0, 0)));
    assert!(p.view(1.0).dialog.is_none(), "main's count opens no dialog about another branch");
    deliver(&mut p, READ, "unique", Ok(unique("perf/glyph-atlas-batching", 3, 3)));
    let d = p.view(1.0).dialog.expect("the delete dialog");
    assert_eq!(d.title.iter().map(|s| s.text.as_str()).collect::<String>(), "Delete perf/glyph-atlas-batching?");
    assert!(d.text[0].text.starts_with("3 commits"), "{:?}", d.text);
    p.key(&Key::Backspace, CMD);
    assert_eq!(waiting(&p), [("index", "delete")], "the confirm deletes");
    // A failed count for an earlier branch says nothing either.
    let mut p = panel();
    select(&mut p, &local_id("main"));
    p.key(&Key::Backspace, NONE);
    let failed: (String, Result<UniqueCommits, Error>) = ("fix/csv-columns".into(), Err(Error::Other("x".into())));
    deliver(&mut p, READ, "unique", Ok(Box::new(failed)));
    assert!(view(&p).banner.is_none());
    // ⌥⌘P on main, then on another: main's answer is dropped.
    let mut p = panel();
    select(&mut p, &local_id("main"));
    p.key(&ch("p"), ALT_CMD);
    select(&mut p, &local_id("fix/csv-columns"));
    p.key(&ch("p"), ALT_CMD);
    deliver(&mut p, READ, "remote_only", Ok(force_answer("main", Vec::new())));
    assert!(p.view(1.0).dialog.is_none());
    deliver(&mut p, READ, "remote_only", Ok(force_answer("fix/csv-columns", Vec::new())));
    let d = p.view(1.0).dialog.expect("the force push dialog");
    assert_eq!(d.title.iter().map(|s| s.text.as_str()).collect::<String>(), "Force push fix/csv-columns?");
    // A push refused for another reason than missing commits: a
    // banner with git's words, no force push offered.
    let mut p = panel();
    select(&mut p, &local_id("main"));
    p.key(&ch("p"), NONE);
    clear(&p);
    deliver(&mut p, REMOTE, "push", Err(Error::Refused("protected branch hook declined".into())));
    assert!(!waiting(&p).contains(&("read", "remote_only")) && p.view(1.0).dialog.is_none());
    let b = view(&p).banner.expect("why");
    assert_eq!((b.strong.as_str(), b.text.as_str()), ("Push failed.", "protected branch hook declined"));
    // Why the bar waits is said in words.
    let mut p = panel();
    p.env.git.running.insert(REMOTE, "delete_remote");
    p.key(&ch("p"), NONE);
    assert!(line_text(&p).contains("Wait for the remote branch to be deleted"), "{}", line_text(&p));
}

/// A branch whose upstream is another local branch: its delete dialog
/// offers no remote branch (it once offered origin's `main`), Push
/// writes a branch of its own name on origin and leaves the local
/// upstream where it was, and the force push dialog names that.
#[test]
fn a_local_upstream_is_no_remote_branch() {
    let (top, origin, work) = real_repo("local-up");
    git(&origin, &["branch", "develop", "main"]);
    git(&work, &["fetch", "--quiet", "origin"]);
    git(&work, &["branch", "--track", "feat", "main"]);
    git(&work, &["branch", "--track", "dev", "main"]);
    git(&work, &["switch", "--quiet", "feat"]);
    commit(&work, "b.txt", "b\n", "Feat work");
    git(&work, &["switch", "--quiet", "main"]);
    let mut p = real_panel(&work);
    let main_before = sha(&work, "main");

    // Delete: no box, and origin keeps its main.
    select(&mut p, &local_id("feat"));
    p.key(&Key::Backspace, NONE);
    p.run_jobs();
    assert_eq!(p.view(1.0).dialog.expect("the delete dialog").check, None, "no remote branch to offer");
    p.key(&Key::Escape, NONE);

    // Push: origin/feat made, local main where it was.
    p.key(&ch("p"), NONE);
    p.run_jobs();
    assert_eq!(view(&p).banner, None);
    assert_eq!(sha(&work, "main"), main_before, "a push never moves a local branch");
    assert_eq!(sha(&origin, "feat"), sha(&work, "feat"));
    assert_eq!(sha(&origin, "main"), main_before);
    assert_eq!(git(&work, &["config", "branch.feat.merge"]).trim(), "refs/heads/main", "the local upstream stays");

    // ⌥⌘P: the dialog names origin/feat.
    p.key(&ch("p"), ALT_CMD);
    p.run_jobs();
    let (title, text) = dialog_words(&p);
    assert_eq!(title, "Force push feat?");
    assert!(text.starts_with("origin/feat has no commits"), "{text}");
    p.key(&Key::Escape, NONE);

    // The box deletes exactly the upstream's remote and branch: a
    // local `mine` tracking origin's `develop`.
    git(&work, &["branch", "--track", "mine", "origin/develop"]);
    p.refresh();
    p.run_jobs();
    select(&mut p, &local_id("mine"));
    p.key(&Key::Backspace, NONE);
    p.run_jobs();
    assert_eq!(p.view(1.0).dialog.unwrap().check, Some(("Also delete origin/develop".into(), false)));
    p.key(&Key::Tab, Mods { shift: true, ..NONE });
    p.key(&ch(" "), NONE);
    p.key(&Key::Backspace, CMD);
    p.run_jobs();
    let left = git(&origin, &["branch", "--list"]);
    assert!(!left.contains("develop") && left.contains("main") && left.contains("feat"), "{left}");
    let _ = std::fs::remove_dir_all(&top);
}

/// A branch with no upstream while origin has a branch of its name
/// with a commit it lacks: the refused push's dialog lists that commit
/// (it once said nothing would be lost), and confirming force pushes
/// the branch it named although the selection moved.
#[test]
fn a_force_push_without_upstream_says_what_it_removes() {
    let (top, origin, work) = real_repo("no-up");
    // Someone else's commit on origin's fix.
    let other = top.join("other");
    git(&top, &["clone", "--quiet", origin.to_str().unwrap(), other.to_str().unwrap()]);
    quiet(&other);
    git(&other, &["switch", "--quiet", "-c", "fix"]);
    commit(&other, "o.txt", "theirs\n", "Their fix");
    git(&other, &["push", "--quiet", "origin", "fix"]);
    git(&work, &["fetch", "--quiet", "origin"]);
    git(&work, &["switch", "--quiet", "--no-track", "-c", "fix", "main"]);
    commit(&work, "m.txt", "mine\n", "My fix");
    let theirs = sha(&origin, "fix");
    let mut p = real_panel(&work);

    select(&mut p, &local_id("fix"));
    p.key(&ch("p"), NONE);
    p.run_jobs();
    assert_eq!(view(&p).banner, None, "refused for missing commits: asked, not a failure");
    let (title, text) = dialog_words(&p);
    assert_eq!(title, "Force push fix?");
    assert!(text.starts_with("origin/fix has 1 commit you don’t have: ") && text.contains(&theirs[..7]) && text.contains("Panel Test"), "{text}");
    assert_eq!(sha(&origin, "fix"), theirs, "nothing pushed yet");
    // The selection moves; the confirm still pushes fix, with lease.
    select(&mut p, &local_id("main"));
    p.key(&ch("p"), ALT_CMD);
    p.run_jobs();
    assert_eq!(view(&p).banner, None);
    assert_eq!(sha(&origin, "fix"), sha(&work, "fix"));
    let _ = std::fs::remove_dir_all(&top);
}

/// The branch named in the force push dialog is gone when it is
/// confirmed: said, and nothing pushed.
#[test]
fn a_force_push_of_a_branch_gone_pushes_nothing() {
    let (top, origin, work) = real_repo("gone");
    git(&work, &["branch", "doomed"]);
    let mut p = real_panel(&work);
    select(&mut p, &local_id("doomed"));
    p.key(&ch("p"), ALT_CMD);
    p.run_jobs();
    assert_eq!(dialog_words(&p).0, "Force push doomed?");
    git(&work, &["branch", "-D", "doomed"]);
    p.key(&ch("p"), ALT_CMD);
    p.run_jobs();
    let b = view(&p).banner.expect("why nothing was pushed");
    assert_eq!((b.strong.as_str(), b.text.as_str()), ("Push failed.", "doomed no longer exists: nothing was pushed."));
    assert!(b.action.is_none(), "no Retry");
    assert!(!git(&origin, &["branch", "--list"]).contains("doomed"));
    let _ = std::fs::remove_dir_all(&top);
}

/// ↩ twice and Create twice while the first waits behind other work
/// on the lane: each runs once, so no false failure follows a success.
#[test]
fn checkout_and_create_run_once() {
    let (top, origin, work) = real_repo("once");
    git(&origin, &["branch", "remote-only", "main"]);
    git(&work, &["fetch", "--quiet", "origin"]);
    git(&work, &["branch", "side"]);
    let mut p = real_panel(&work);
    // A status read on the lane first, so what follows waits.
    select(&mut p, &remote_id("origin", "remote-only"));
    p.refresh();
    p.key(&Key::Enter, NONE);
    p.key(&Key::Enter, NONE);
    assert_eq!(bar_buttons(&p)[0], ("Checking out…".into(), true));
    p.run_jobs();
    assert_eq!(view(&p).banner, None, "the checkout ran once");
    assert_eq!(current(&p).as_deref(), Some("remote-only"));
    // Create, twice, behind a status read.
    select(&mut p, &local_id("main"));
    p.refresh();
    p.key(&ch("n"), NONE);
    p.commit("feat/once");
    p.key(&Key::Enter, NONE);
    assert_eq!(bar_buttons(&p)[0], ("Creating…".into(), true));
    p.key(&Key::Enter, NONE);
    p.key(&Key::Escape, NONE);
    assert!(p.editing(), "the field waits for its answer");
    p.run_jobs();
    assert_eq!(view(&p).banner, None, "the branch was made once");
    assert_eq!(current(&p).as_deref(), Some("feat/once"));
    assert_eq!(sha(&work, "feat/once"), sha(&work, "main"), "made from main");
    assert!(!p.editing());
    let _ = std::fs::remove_dir_all(&top);
}
