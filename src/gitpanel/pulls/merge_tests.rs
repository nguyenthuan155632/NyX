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
    assert_eq!(p.view(1.0).screen.notice.map(|b| b.strong), Some("Auto-merge not on.".into()));
    // Not allowed by the repository: the merge button stays, off.
    let mut no = d;
    no.auto_merge.allowed = false;
    let p = page_of(&t, no);
    assert_eq!(merge_button(&p).2, pull::MERGE);
}

/// A draft's box has no merge button and no ⌘↩ merge: its one button is
/// Ready for review, the primary one, which asks first; neither ⌘↩ nor a
/// click on Merge merges it.
#[test]
fn a_draft_offers_ready_for_review_and_never_merges() {
    use crate::ui::git::ButtonKind;
    let t = Temp::new("merge-draft");
    let mut d = with_messages(mergeable(&t));
    d.summary.state = nyx_git::github::PrState::Draft;
    d.merge_state = MergeState::Draft;
    d.body_meta.can_update = true;
    let mut p = page_of(&t, d.clone());
    let Some(Dock::Merge(m)) = page(&p).dock else { panic!("{:?}", page(&p).dock) };
    assert_eq!((m.button.button.label.as_str(), m.button.button.kind, m.button.button.disabled, m.button.action), ("Ready for review", ButtonKind::Primary, false, pull::READY));
    assert!(m.methods.is_empty(), "no method to choose: {:?}", m.methods);
    assert!(m.open_label.is_none());
    // ⌘↩ and Merge do nothing; `m` then ⌘↩ neither, and the footer has no ⌘↩.
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_none() && waiting(&p).is_empty(), "{:?}", waiting(&p));
    p.click_action(pull::MERGE);
    assert!(p.dialog.is_none() && waiting(&p).is_empty());
    p.key(&Key::Char("m".into()), Mods::default());
    assert!(!p.view(1.0).screen.footer.iter().any(|h| h.keys.iter().any(|k| k == "⌘↩")), "{:?}", p.view(1.0).screen.footer);
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_none() && waiting(&p).is_empty());
    // Ready for review asks first.
    p.click_action(pull::READY);
    assert!(p.dialog.is_some(), "Ready for review asks first");
    assert!(waiting(&p).is_empty());
}

/// Blocked (a review required, no auto-merge): the merge button is there,
/// dim and without its keys; ⌘↩ and a click on it do nothing, and the open
/// box's footer offers no ⌘↩.
#[test]
fn a_blocked_pull_request_is_not_merged_by_key_or_click() {
    let t = Temp::new("merge-blocked");
    let mut d = with_messages(mergeable(&t));
    d.merge_state = MergeState::Blocked;
    d.mergeable = Mergeable::Mergeable;
    d.auto_merge = AutoMerge { allowed: false, enabled: None, can_enable: false, can_disable: false };
    let mut p = page_of(&t, d);
    let Some(Dock::Merge(m)) = page(&p).dock else { panic!("{:?}", page(&p).dock) };
    assert!(m.blocked, "the fixture is blocked");
    assert!(m.button.button.disabled && m.button.button.keys.is_none(), "{:?}", m.button.button);
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_none() && waiting(&p).is_empty());
    p.click_action(pull::MERGE);
    assert!(p.dialog.is_none() && waiting(&p).is_empty());
    p.key(&Key::Char("m".into()), Mods::default());
    assert!(!p.view(1.0).screen.footer.iter().any(|h| h.keys.iter().any(|k| k == "⌘↩")), "{:?}", p.view(1.0).screen.footer);
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_none() && waiting(&p).is_empty());
}
