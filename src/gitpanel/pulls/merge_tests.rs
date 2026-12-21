//! The merge box as on GitHub: "Delete branch" ticked as the repository
//! prefers, the commit's message to edit, and auto-merge. Through the
//! panel, with the worker's answers given; nothing reaches GitHub.

use nyx_git::Error;
use nyx_git::github::{AutoMerge, MergeMessage, MergeMethod, MergeState, Mergeable, PullRequestDetail};

use super::super::github::{PULL_LANE, WRITE_LANE};
use super::super::pull::{self, merge_options};
use super::super::{Key, Mods, Panel};
use super::tests::{cmd, drop_tasks, give, mergeable, opened, page, waiting};
use crate::gitpanel::github::tests::Temp;
use crate::ui::git::pr::Dock;

fn with_messages(mut d: PullRequestDetail) -> PullRequestDetail {
    d.squash_message = MergeMessage { title: "Add fuzzy history palette (#418)".into(), body: "* Rank by directory\n* Tests".into() };
    d.merge_message = MergeMessage { title: "Merge pull request #418 from you-dev/feat/history-palette".into(), body: "Add fuzzy history palette".into() };
    d.delete_branch_on_merge = true;
    d.viewer_can_push = true;
    d
}

fn page_of(t: &Temp, d: PullRequestDetail) -> Panel {
    let mut p = opened(t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    drop_tasks(&mut p);
    p
}

fn merge_button(p: &Panel) -> (String, bool, u8) {
    let Some(Dock::Merge(m)) = page(p).dock else { panic!("{:?}", page(p).dock) };
    (m.button.button.label, m.button.button.disabled, m.button.action)
}

/// The dialog of a squash ticks "Delete … after the merge" as the
/// repository prefers and holds GitHub's message to edit; the merge goes
/// as the dialog was left.
#[test]
fn the_merge_dialog_deletes_the_branch_and_edits_the_message() {
    let t = Temp::new("merge-opts");
    let d = with_messages(mergeable(&t));
    let mut p = page_of(&t, d.clone());
    p.key(&Key::Enter, cmd());
    let dialog = p.dialog.clone().unwrap();
    assert_eq!(dialog.check, Some(("Delete feat/history-palette after the merge".to_string(), true)));
    let field = dialog.field.as_ref().unwrap();
    assert_eq!(field.0.text, "Add fuzzy history palette (#418)\n\n* Rank by directory\n* Tests");
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-merge")]);
    // What the job is given, as the dialog was left.
    let o = merge_options(MergeMethod::Squash, d.head_sha.clone(), true, "  Better title \n\nBody line\n", &d);
    assert_eq!((o.subject.as_deref(), o.body.as_deref(), o.delete_branch, o.expected_head.as_deref()), (Some("Better title"), Some("Body line"), true, Some(d.head_sha.as_str())));
    // Unticked, emptied: kept, GitHub's message; a rebase has none.
    let o = merge_options(MergeMethod::Squash, d.head_sha.clone(), false, "  \n", &d);
    assert_eq!((o.subject, o.body, o.delete_branch), (None, None, false));
    assert_eq!(merge_options(MergeMethod::Rebase, d.head_sha.clone(), true, "x", &d).subject, None);
    // A fork's branch, or no push access: no box to tick.
    let mut fork = d.clone();
    fork.head_ref_id = None;
    let mut p = page_of(&t, fork.clone());
    p.key(&Key::Enter, cmd());
    assert_eq!(p.dialog.as_ref().unwrap().check, None);
    assert!(!merge_options(MergeMethod::Squash, d.head_sha.clone(), true, "", &fork).delete_branch);
}

/// Blocked only by what is still to come, the box offers Enable auto-merge
/// (⌘↩ or a click), which asks and is pinned to the head shown; once on,
/// Disable auto-merge, which asks too.
#[test]
fn auto_merge_is_turned_on_and_off_after_asking() {
    let t = Temp::new("merge-auto");
    let mut d = with_messages(mergeable(&t));
    d.merge_state = MergeState::Blocked;
    d.mergeable = Mergeable::Mergeable;
    d.checks[0].state = nyx_git::github::CheckState::Pending;
    d.auto_merge = AutoMerge { allowed: true, enabled: None, can_enable: true, can_disable: false };
    let mut p = page_of(&t, d.clone());
    let (label, off, action) = merge_button(&p);
    if label != "Enable auto-merge" {
        // Not blocked by this fixture's state: nothing to offer.
        panic!("{label} {off} {action}");
    }
    assert!(!off && action == pull::AUTO);
    p.click_action(pull::AUTO);
    let tag = format!("auto:418:on:squash:{}", d.head_sha);
    assert_eq!(p.dialog.as_ref().map(|x| x.tag.clone()), Some(tag.clone()));
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none() && waiting(&p).is_empty(), "Return on Cancel cancels");
    p.key(&Key::Enter, cmd());
    assert_eq!(p.dialog.as_ref().map(|x| x.tag.clone()), Some(tag));
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-auto")]);
    assert_eq!(merge_button(&p).0, "Working…");
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-auto", Ok((418u32, Ok::<(), Error>(()))));
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
    drop_tasks(&mut p);
    // On: Disable asks, then turns it off.
    let mut on = d.clone();
    on.auto_merge = AutoMerge { allowed: true, enabled: Some(MergeMethod::Squash), can_enable: false, can_disable: true };
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, on)));
    let Some(Dock::Merge(m)) = page(&p).dock else { panic!() };
    assert_eq!(m.button.button.label, "Disable auto-merge");
    assert!(m.message.join(" ").starts_with("Auto-merge is on"), "{:?}", m.message);
    p.key(&Key::Enter, cmd());
    assert_eq!(p.dialog.as_ref().map(|x| x.tag.as_str()), Some("auto:418:off"));
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-auto")]);
    // New commits while asked: not turned on.
    let mut p = page_of(&t, d.clone());
    p.key(&Key::Enter, cmd());
    let mut pushed = d.clone();
    pushed.head_sha = "c0ffee0000000000000000000000000000000000".into();
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, pushed)));
    drop_tasks(&mut p);
    p.key(&Key::Enter, cmd());
    assert!(!waiting(&p).contains(&(WRITE_LANE, "pr-auto")));
    assert_eq!(p.view(1.0).screen.banner.map(|b| b.strong), Some("Auto-merge not on.".into()));
    // Not allowed by the repository: the merge button stays, off.
    let mut no = d;
    no.auto_merge.allowed = false;
    let p = page_of(&t, no);
    assert_eq!(merge_button(&p).2, pull::MERGE);
}
