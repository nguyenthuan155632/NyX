//! The repository followed, its reads and answers, and what leaves the
//! panel for the app.

use super::*;

/// Until data is wired a section waits, or says the directory is no
/// repository, and offers what to do about it.
#[test]
fn placeholders_wait_or_say_not_a_repository() {
    let mut p = Panel::default();
    p.toggle();
    for s in Section::ALL {
        p.go(s);
        assert!(matches!(p.view(1.0).screen.body, Body::Loading { .. }), "{s:?} before a directory is known");
    }
    let dir = std::env::temp_dir().join(format!("nyx-gitpanel-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    p.follow(Some(&dir), None);
    let v = p.view(1.0);
    let Body::Notice(n) = &v.screen.body else { panic!("{:?}", v.screen.body) };
    assert_eq!(n.title, "Not a Git repository");
    assert_eq!(n.actions.len(), 1, "git init; NyX has no open-folder action");
    assert_eq!(p.click_action(0), Outcome::Handled);
    assert_eq!(p.manual.waiting(), [("index", "init")]);
    assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled);
    assert_eq!(v.branch, None);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    p.roots.clear();
    p.env.repo.dir = None;
    // The reviews are in memory: they alone have nothing to wait for.
    p.go(Section::Branches);
    p.follow(Some(&dir.join("")), Some("main"));
    let v = p.view(1.0);
    assert!(matches!(v.screen.body, Body::Loading { .. }));
    assert_eq!((v.repo.as_str(), v.branch.as_deref()), (dir.file_name().unwrap().to_str().unwrap(), Some("main")));
    assert_eq!(p.key(&Key::Enter, CMD), Outcome::Unhandled, "in a repository ⌘↩ is not git init");
    let _ = std::fs::remove_dir_all(&dir);
}

/// ⌘↩ is `git init` in every section that says "Not a Git
/// repository", the pull requests' included.
#[test]
fn cmd_return_starts_a_repository_in_every_section() {
    let dir = std::env::temp_dir().join(format!("nyx-gitpanel-init-all-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for s in Section::ALL {
        let mut p = Panel::default();
        p.toggle();
        p.follow(Some(&dir), None);
        p.go(s);
        assert!(matches!(&p.view(1.0).screen.body, Body::Notice(v) if v.title == "Not a Git repository"), "{s:?}");
        assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled, "{s:?}");
        assert_eq!(p.manual.waiting(), [("index", "init")], "{s:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A directory that is not a repository is looked at again: after
/// `git init` in the shell the panel shows the repository at its next
/// read (back at the prompt, the window back), and after a `cd` away
/// and back.
#[test]
fn a_directory_becomes_a_repository() {
    let base = std::env::temp_dir().join(format!("nyx-gitpanel-init-{}", std::process::id()));
    let (dir, other) = (base.join("x"), base.join("y"));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let mut p = Panel::default();
    p.toggle();
    let not_one = |p: &Panel| matches!(&p.view(1.0).screen.body, Body::Notice(n) if n.title == "Not a Git repository");
    p.follow(Some(&dir), None);
    assert!(not_one(&p));
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    p.refresh();
    assert_eq!(p.env.repo.root.as_deref(), Some(dir.as_path()));
    assert!(!not_one(&p));
    assert!(p.manual.waiting().contains(&("index", "status")), "{:?}", p.manual.waiting());
    // `cd ../y`, `git init`, `cd ../x`, `cd ../y`.
    p.follow(Some(&other), None);
    assert!(not_one(&p));
    std::fs::create_dir_all(other.join(".git")).unwrap();
    p.follow(Some(&dir), None);
    p.follow(Some(&other), None);
    assert_eq!(p.env.repo.root.as_deref(), Some(other.as_path()));
    let _ = std::fs::remove_dir_all(&base);
}

/// A job that changes the repository (a switch, a commit, a pull) is
/// told once, with the root, so the window reads the panes' branch
/// again; reading the status is no change.
#[test]
fn a_change_to_the_repository_is_told_once() {
    let dir = std::env::temp_dir().join(format!("nyx-gitpanel-changed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let mut p = Panel::default();
    p.toggle();
    p.follow(Some(&dir), Some("main"));
    p.run_jobs();
    assert_eq!(p.take_changed(), None, "a status read changes nothing");
    assert!(p.hub.submit(Job::new(worker::INDEX, "switch", |_| Ok(())).changing(), To::Panel));
    p.run_jobs();
    assert_eq!(p.take_changed(), Some(dir.clone()));
    assert_eq!(p.take_changed(), None, "told once");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A GitHub read still out when the next is due gives the event loop
/// no deadline that has passed (it would wake over and over).
#[test]
fn a_late_github_read_gives_no_past_deadline() {
    let mut p = Panel::default();
    p.toggle();
    p.env.repo.root = Some(std::env::temp_dir());
    p.env.github = github::Store::new(None);
    p.env.github.set_ready(nyx_git::github::GitHub::new("github.com", "nyx-term", "nyx").unwrap(), "you-dev");
    let now = Instant::now();
    assert!(p.github_due(now, true).is_some_and(|at| at > now));
    assert!(p.env.github.busy(), "a read is out");
    let later = now + github::EVERY * 2;
    let at = p.github_due(later, true);
    assert!(at.is_none_or(|at| at > later), "{at:?} is past");
}

/// Only an https page on the repository's GitHub host or a subdomain
/// of it opens; a check's link to anything else does not.
#[test]
fn links_open_only_on_the_github_host() {
    let host = Some("github.com");
    for url in ["https://github.com/nyx-term/nyx/pull/412", "https://GitHub.com/x?y=1#z", "https://api.github.com/x", "https://github.com"] {
        assert!(link_opens(url, host), "{url}");
    }
    for url in [
        "http://github.com/x",
        "file:///Users/me/x.command",
        "-aCalculator",
        "x-man-page://ls",
        "https://evil.com/github.com",
        "https://github.com.evil.com/x",
        "https://evilgithub.com/x",
        "https://github.com@evil.com/x",
        "https://evil.com\\@github.com/",
        "https://.github.com/x",
        "https://github.com/x y",
        "https://github.com/x\n",
        "HTTPS://github.com/x",
    ] {
        assert!(!link_opens(url, host), "{url}");
    }
    assert!(link_opens("https://ghe.corp.example/o/r/pull/1", Some("ghe.corp.example")));
    assert!(!link_opens("https://github.com/o/r", Some("ghe.corp.example")));
    assert!(!link_opens("https://github.com/o/r", None), "no repository on GitHub, no link");
    // The panel's own host.
    let mut p = Panel::default();
    assert!(!p.may_open("https://github.com/nyx-term/nyx"));
    p.env.github = github::Store::new(None);
    p.env.github.set_ready(nyx_git::github::GitHub::new("github.com", "nyx-term", "nyx").unwrap(), "you-dev");
    assert!(p.may_open("https://github.com/nyx-term/nyx"));
    assert!(!p.may_open("https://ci.example.com/build/1"));
}

/// Text a screen types at a prompt or copies is one line without
/// control characters: no Return runs it, no escape sequence ends a
/// bracketed paste or reaches the terminal.
#[test]
fn prompt_and_clipboard_text_is_one_line() {
    let mut p = panel(3);
    assert_eq!(p.key(&ch("y"), NONE), Outcome::Copy("https://github.com/a]52;c;eA==2J".into()));
    assert_eq!(p.key(&ch("t"), NONE), Outcome::TypeAtPrompt("gh auth login[201~rm -rf ~".into()));
    assert!(!p.keys());
}

/// The Commits filter reads the log again whichever way its text
/// changes: keys, text an input method commits (with what it was
/// composing shown meanwhile), a paste; ↩ then gives the keys to the
/// narrowed list.
#[test]
fn the_commits_filter_narrows_the_real_log() {
    let dir = std::env::temp_dir().join(format!("nyx-gitpanel-filter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(&dir).args(["-c", "user.name=T", "-c", "user.email=t@x", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
        assert!(ok.status.success(), "{args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    git(&["init", "-q", "-b", "main"]);
    for i in 0..10 {
        let subject = if i == 4 { "Tune the f3 key".to_string() } else { format!("Change {i}") };
        git(&["commit", "-q", "--allow-empty", "-m", &subject]);
    }
    let rows = |p: &Panel| match &p.view(1.0).screen.body {
        Body::Commits(c) => (c.heights.len(), c.lanes > 0),
        _ => (0, false),
    };
    let mut p = Panel::default();
    p.set_window(1440.0, 900.0);
    p.toggle();
    p.follow(Some(&dir), Some("main"));
    p.run_jobs();
    p.go(Section::Commits);
    p.run_jobs();
    assert_eq!(rows(&p), (10, true), "with the graph");
    // A commit's diff has the keys (its page is over the list's), as
    // after ↩ on a row: the filter still reads the list.
    keys(&mut p, &[ch("j"), Key::Enter]);
    p.run_jobs();
    assert!(matches!(p.stacks[2].top().page, Page::Detail(_)), "{:?}", p.stacks[2].top().page);
    // Typed as keys.
    p.click_field(Field::Filter);
    keys(&mut p, &[ch("f"), ch("3")]);
    p.run_jobs();
    assert_eq!(rows(&p), (1, false), "keys, without the graph");
    assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
    p.run_jobs();
    assert_eq!((rows(&p), p.field), ((1, false), None));
    // Emptied, then through an input method: composing, then committed
    // text, then ↩.
    p.click_field(Field::Filter);
    p.key(&Key::Backspace, CMD);
    p.run_jobs();
    assert_eq!(rows(&p), (10, true));
    assert!(p.preedit("f".into()));
    assert!(p.preedit("f3".into()));
    p.run_jobs();
    assert_eq!(p.commit("f3"), Outcome::Handled);
    p.run_jobs();
    assert_eq!(rows(&p).0, 1, "committed text");
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert_eq!(rows(&p).0, 1);
    // Pasted.
    p.click_field(Field::Filter);
    p.key(&Key::Backspace, CMD);
    p.run_jobs();
    assert_eq!(p.key(&ch("v"), CMD), Outcome::Paste);
    p.paste("f3");
    p.run_jobs();
    assert_eq!(rows(&p).0, 1, "pasted");
    let _ = std::fs::remove_dir_all(&dir);
}
