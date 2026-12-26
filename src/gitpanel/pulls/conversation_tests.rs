//! A pull request's conversation as the web page has it: mouse targets
//! for writing, replying and resolving, editing and deleting comments,
//! reactions, and the ⋯ menu's changes of state. Through the panel, with
//! the answers given as the worker would; nothing reaches GitHub.

use std::time::{Duration, Instant};

use nyx_git::Error;
use nyx_git::github::{PullRequestDetail, Reaction, ReactionContent, TimelineItem};

use super::super::github::{PULL_LANE, WRITE_LANE};
use super::super::list::Page;
use super::super::pull::{self, C_DELETE, C_EDIT, C_PICK, C_REACT, C_REPLY, C_RESOLVE, MENU_CODE};
use super::super::{Key, Mods, Panel};
use super::tests::{cmd, detail, drop_tasks, give, key, opened, page, pop_items, pop_reactions, waiting};
use crate::gitpanel::github::tests::Temp;
use crate::ui::git::pr::{Dock, ItemControl, PullKind, PullRow};

/// Every row of the page (the window tall enough for all of them).
fn rows(p: &mut Panel) -> Vec<PullRow> {
    p.set_window(1440.0, 20_000.0);
    let rows = page(p).rows.into_iter().map(|(_, r)| r).collect();
    p.set_window(1440.0, 900.0);
    rows
}

/// The code of the first control labelled `label` (a button's text or a
/// reaction's emoji) on the page.
fn control(p: &mut Panel, label: &str) -> Option<u32> {
    rows(p).into_iter().find_map(|r| match r.kind {
        // A reviewer's are on its row.
        PullKind::Field { controls, .. } if !controls.is_empty() => controls.into_iter().find_map(|c| match c {
            ItemControl::Button { button, hit } if button.label == label => Some(hit),
            _ => None,
        }),
        PullKind::Controls { left, right } => left.into_iter().chain(right).find_map(|c| match c {
            ItemControl::Button { button, hit } if button.label == label => Some(hit),
            ItemControl::Reaction { emoji, hit, .. } if emoji == label => Some(hit),
            // Add a reaction: the ☺ button.
            ItemControl::React { hit } if label == "☺" => Some(hit),
            _ => None,
        }),
        // A check's, a comment's and a thread's are on their rows.
        PullKind::Check { controls, .. } | PullKind::Event { controls, .. } | PullKind::Place { controls, .. } => controls.into_iter().find_map(|c| match c {
            ItemControl::Button { button, hit } if button.label == label => Some(hit),
            _ => None,
        }),
        _ => None,
    })
}

/// The reactions of the first controls row that has any: emoji, count,
/// the viewer's.
fn reactions(p: &mut Panel) -> Vec<(String, u32, bool)> {
    rows(p)
        .into_iter()
        .find_map(|r| match r.kind {
            PullKind::Controls { left, .. } => {
                let v: Vec<_> = left.into_iter().filter_map(|c| if let ItemControl::Reaction { emoji, count, mine, .. } = c { Some((emoji, count, mine)) } else { None }).collect();
                (!v.is_empty()).then_some(v)
            }
            _ => None,
        })
        .unwrap_or_default()
}

fn dock_title(p: &Panel) -> Option<String> {
    match page(p).dock {
        Some(Dock::Reply(r)) => Some(r.title),
        _ => None,
    }
}

/// #418 with the viewer allowed to edit, delete and react to the
/// description and the conversation's comment.
fn yours(t: &Temp) -> PullRequestDetail {
    let mut d = detail(t);
    d.body_meta.can_update = true;
    d.body_meta.can_react = true;
    d.viewer_can_triage = true;
    d.body_meta.reactions = vec![Reaction { content: ReactionContent::ThumbsUp, count: 2, viewer: true }];
    d.viewer_can_close = true;
    for item in &mut d.timeline {
        if let TimelineItem::Comment(c) = item {
            c.meta.can_update = true;
            c.meta.can_delete = true;
            c.meta.can_react = true;
            c.meta.edited = true;
        }
    }
    d
}

fn yours_page(t: &Temp) -> Panel {
    let mut p = opened(t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, yours(t))));
    drop_tasks(&mut p);
    p
}

/// "Write a comment", Reply… and Resolve conversation on a thread,
/// Unresolve on a resolved one, and the field's Send and Cancel: each a
/// click, as `r`, `x`, ⌘↩ and Esc are keys.
#[test]
fn the_conversation_has_mouse_targets() {
    let t = Temp::new("conv-mouse");
    let mut p = opened(&t);
    drop_tasks(&mut p);
    let all = rows(&mut p);
    assert!(all.iter().any(|r| matches!(&r.kind, PullKind::Note { buttons, .. } if buttons.iter().any(|b| b.action == pull::COMPOSE && b.button.label == "Write a comment"))));
    p.click_action(pull::COMPOSE);
    assert!(p.editing());
    assert_eq!(dock_title(&p).as_deref(), Some("Comment on #418"));
    let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
    assert_eq!(r.cancel.map(|c| (c.button.label, c.action)), Some(("Cancel".to_string(), pull::CANCEL)));
    for c in ["h", "i"] {
        key(&mut p, c);
    }
    // Cancel: the field goes, the merge box is back, the draft stays.
    p.click_action(pull::CANCEL);
    assert!(!p.editing());
    assert!(matches!(page(&p).dock, Some(Dock::Merge(_))));
    p.click_action(pull::COMPOSE);
    let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
    assert_eq!(r.field.area.lines, ["hi"]);
    p.click_action(pull::SEND);
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-comment")]);
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-comment", Ok((418u32, String::new(), Ok::<(), Error>(()))));
    drop_tasks(&mut p);

    // The open thread ends with Reply… and Resolve conversation.
    let reply = control(&mut p, "Reply…").expect("Reply…");
    assert_eq!(reply & 0xFF, C_REPLY);
    p.click_item(reply);
    assert_eq!(dock_title(&p).as_deref(), Some("Reply to Zoë Ångström on rank.rs"));
    p.click_action(pull::CANCEL);
    let resolve = control(&mut p, "Resolve conversation").expect("Resolve conversation");
    assert_eq!(resolve & 0xFF, C_RESOLVE);
    p.click_item(resolve);
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-resolve")]);
    // While on its way it says so, and a second click is nothing.
    assert!(control(&mut p, "Working…").is_some());
    drop_tasks(&mut p);
    p.click_item(resolve);
    assert!(waiting(&p).is_empty(), "{:?}", waiting(&p));
    // The resolved thread can be opened again (resolved at once: it folds,
    // its Unresolve on its row).
    give(&mut p, WRITE_LANE, "pr-resolve", Ok((418u32, "PRRT_kwDOAAAAAM5rank".to_string(), Ok::<(), Error>(()))));
    drop_tasks(&mut p);
    let unresolve = control(&mut p, "Unresolve").expect("Unresolve");
    p.click_item(unresolve);
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-resolve")]);
}

/// Edit opens the field with the text as GitHub has it; ⌘↩ (or Save)
/// saves it. Delete asks, naming the comment; only ⌘⌫ or a click deletes.
/// Others' comments have neither.
#[test]
fn own_comments_are_edited_and_deleted() {
    let t = Temp::new("conv-edit");
    let mut p = opened(&t);
    drop_tasks(&mut p);
    assert_eq!(control(&mut p, "Edit"), None, "nothing is the viewer's to edit");
    assert_eq!(control(&mut p, "Delete"), None);
    let mut p = yours_page(&t);
    let comment = yours(&t)
        .timeline
        .into_iter()
        .find_map(|i| if let TimelineItem::Comment(c) = i { Some(c) } else { None })
        .unwrap();
    // The description's Edit comes first, then the comment's.
    let edits: Vec<u32> = rows(&mut p)
        .into_iter()
        .flat_map(|r| match r.kind {
            PullKind::Controls { right, .. } => right,
            // A comment's are on its head.
            PullKind::Event { controls, .. } => controls,
            _ => Vec::new(),
        })
        .filter_map(|c| match c {
            ItemControl::Button { button, hit } if button.label == "Edit" => Some(hit),
            _ => None,
        })
        .collect();
    assert_eq!(edits.len(), 2);
    assert!(edits.iter().all(|h| h & 0xFF == C_EDIT));
    p.click_item(edits[1]);
    assert_eq!(dock_title(&p).as_deref(), Some("Edit comment"));
    let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
    assert_eq!(r.field.area.lines.join("\n"), comment.body.trim_end());
    assert_eq!(r.field.button.as_ref().map(|b| b.button.label.as_str()), Some("Save"));
    // "edited" shows in its head, before its age.
    assert!(rows(&mut p).iter().any(|r| matches!(&r.kind, PullKind::Event { age, .. } if age.starts_with("edited · "))));
    key(&mut p, "!");
    p.key(&Key::Enter, Mods::default());
    assert!(waiting(&p).is_empty(), "Return is a new line");
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-edit")]);
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-edit", Ok((418u32, format!("edit:{}", comment.id), Ok::<(), Error>(()))));
    assert!(!p.editing() && dock_title(&p).is_none(), "saved: the field closes");
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
    drop_tasks(&mut p);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, yours(&t))));

    // Delete asks; Return on Cancel cancels.
    let delete = control(&mut p, "Delete").unwrap();
    assert_eq!(delete & 0xFF, C_DELETE);
    p.click_item(delete);
    let tag = format!("delete:418:issue:{}", comment.id);
    assert_eq!(p.dialog.as_ref().map(|d| d.tag.clone()), Some(tag.clone()));
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none() && waiting(&p).is_empty());
    // By keys: the comment selected, ⌫ asks, ⌘⌫ deletes.
    let before = rows(&mut p).iter().filter(|r| matches!(&r.kind, PullKind::Event { .. })).count();
    p.click_item(delete);
    p.key(&Key::Escape, Mods::default());
    p.key(&Key::Backspace, Mods::default());
    assert_eq!(p.dialog.as_ref().map(|d| d.tag.clone()), Some(tag));
    p.key(&Key::Backspace, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-delete")]);
    // Gone at once, before GitHub answers.
    let heads = |p: &mut Panel| rows(p).iter().filter(|r| matches!(&r.kind, PullKind::Event { .. })).count();
    assert_eq!(heads(&mut p), before - 1, "the box goes at once");
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-delete", Ok((418u32, comment.id.clone(), Err::<(), Error>(Error::Other("Resource not accessible by integration".into())))));
    let v = p.view(1.0).screen;
    assert_eq!(v.notice.map(|b| (b.strong, b.text)), Some(("Not deleted.".to_string(), "Resource not accessible by integration".to_string())));
    assert_eq!(heads(&mut p), before, "refused: it comes back");
    // `e` on the selected comment edits it too.
    p.key(&Key::Char("e".into()), Mods::default());
    assert_eq!(dock_title(&p).as_deref(), Some("Edit comment"));
}

/// Reactions show with their counts, lit where the viewer reacted; a click
/// toggles one at once (and once while it is on its way); ☺ or `+` opens
/// the picker, whose 1–8 react and Esc closes, the page staying.
#[test]
fn reactions_toggle_from_a_click_or_the_picker() {
    let t = Temp::new("conv-react");
    let mut p = yours_page(&t);
    assert_eq!(reactions(&mut p), [("👍".to_string(), 2, true)]);
    let thumbs = control(&mut p, "👍").unwrap();
    assert_eq!(thumbs & 0xFF, C_REACT);
    p.click_item(thumbs);
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-react")]);
    assert_eq!(reactions(&mut p), [("👍".to_string(), 1, false)], "taken back at once");
    drop_tasks(&mut p);
    p.click_item(thumbs);
    assert!(waiting(&p).is_empty(), "once while on its way");
    // GitHub refuses: as it was, and why.
    let pr_id = detail(&t).summary.id;
    give(&mut p, WRITE_LANE, "pr-react", Ok((418u32, pr_id.clone(), ReactionContent::ThumbsUp, Err::<(), Error>(Error::Other("locked".into())))));
    assert_eq!(reactions(&mut p), [("👍".to_string(), 2, true)]);
    // The page is read again after a refusal too (what GitHub has now).
    drop_tasks(&mut p);
    // The picker: ☺, then a digit.
    let pick = control(&mut p, "☺").unwrap();
    assert_eq!(pick & 0xFF, C_PICK);
    p.click_item(pick);
    // All eight, over the page by the ☺.
    let picker = pop_reactions(&p);
    assert_eq!(picker.len(), 8, "{picker:?}");
    assert_eq!(picker[2], ("😄".to_string(), "3".to_string()));
    key(&mut p, "3");
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-react")]);
    assert!(reactions(&mut p).contains(&("😄".to_string(), 1, true)));
    // Esc closes a picker, not the page.
    p.click_item(pick);
    p.key(&Key::Escape, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
    assert!(pop_reactions(&p).is_empty());
    // `+` on a comment the viewer may not react to says why.
    let mut p = opened(&t);
    drop_tasks(&mut p);
    for _ in 0..10 {
        key(&mut p, "k");
    }
    p.key(&Key::Home, Mods::default());
    key(&mut p, "j");
    key(&mut p, "+");
    assert_eq!(p.view(1.0).screen.notice.map(|b| b.strong), Some("No reaction.".into()));
}

/// The ⋯ menu: Edit title, Convert to draft and Close, each with its
/// key's place; Close asks first and goes only with ⌘↩ or a click, for
/// the state the dialog showed.
#[test]
fn the_menu_edits_the_title_and_closes_after_asking() {
    let t = Temp::new("conv-menu");
    let mut p = yours_page(&t);
    key(&mut p, ".");
    let entries = pop_items(&p);
    // The header has room for Checkout: not in the menu.
    assert_eq!(entries.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["Edit title", "Convert to draft", "Close pull request", "Show resolved threads"]);
    assert!(entries[0].1 && entries.iter().all(|e| e.2.is_none()));
    // j to Close; ↩ asks.
    key(&mut p, "j");
    key(&mut p, "j");
    p.key(&Key::Enter, Mods::default());
    assert_eq!(p.dialog.as_ref().map(|d| d.tag.as_str()), Some("state:418:close:open"));
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none() && waiting(&p).is_empty(), "Return on Cancel cancels");
    // A click on its entry asks too; ⌘↩ closes.
    key(&mut p, ".");
    p.click_item(MENU_CODE + 2);
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-state")]);
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-state", Ok((418u32, Ok::<(), Error>(()))));
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
    drop_tasks(&mut p);
    // Closed meanwhile (on GitHub): a dialog of the open one changes
    // nothing. (Closed here, the page says so at once.)
    let mut p = yours_page(&t);
    drop_tasks(&mut p);
    key(&mut p, ".");
    p.click_item(MENU_CODE + 2);
    let mut closed = yours(&t);
    closed.summary.state = nyx_git::github::PrState::Closed;
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, closed)));
    drop_tasks(&mut p);
    p.key(&Key::Enter, cmd());
    assert!(!waiting(&p).contains(&(WRITE_LANE, "pr-state")));
    assert_eq!(p.view(1.0).screen.notice.map(|b| b.strong), Some("Not changed.".into()));
    // The title: `t`, one line, ⌘↩ saves.
    let mut p = yours_page(&t);
    key(&mut p, "t");
    assert_eq!(dock_title(&p).as_deref(), Some("Edit the title of #418"));
    p.key(&Key::Enter, Mods::default());
    let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
    assert_eq!(r.field.area.lines, ["Add fuzzy history palette (⌃R) with per-directory ranking"], "Return adds no line");
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-edit")]);
    // Esc closes the menu, not the page; others may not close it.
    let mut p = opened(&t);
    drop_tasks(&mut p);
    key(&mut p, ".");
    p.key(&Key::Escape, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
    assert!(pop_items(&p).is_empty());
    key(&mut p, ".");
    let items = pop_items(&p);
    let off: Vec<Option<String>> = items.iter().map(|e| e.2.clone()).collect();
    // Every change is off; showing resolved threads is never off, and
    // the highlight starts on it, the first entry that is on.
    assert!(off[..off.len() - 1].iter().all(Option::is_some) && off[off.len() - 1..] == [None], "{off:?}");
    assert!(items.last().unwrap().1, "the first entry that is on is lit: {items:?}");
    p.click_item(MENU_CODE + 2);
    assert!(p.dialog.is_none());
    assert_eq!(p.view(1.0).screen.notice.map(|b| b.strong), Some("Not available.".into()));
}

/// #418 with a failed GitHub Actions job the viewer may re-run.
fn failing(t: &Temp) -> PullRequestDetail {
    let mut d = yours(t);
    d.viewer_can_push = true;
    let c = &mut d.checks[0];
    c.state = nyx_git::github::CheckState::Failed;
    c.workflow = Some("CI".into());
    c.required = true;
    c.run = Some(nyx_git::github::ActionsRun { run_id: 42, job_id: 7 });
    d
}

/// A failed Actions job shows its workflow and "Required"; Log (`l`) reads
/// its failed steps into the page, cleaned; Re-run failed jobs (`u`) and
/// Re-run all jobs (⇧U) ask, run once with ⌘↩ and read the page again.
#[test]
fn a_failed_check_shows_its_log_and_runs_again() {
    let t = Temp::new("conv-checks");
    let mut p = opened(&t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, failing(&t))));
    drop_tasks(&mut p);
    let name = failing(&t).checks[0].name.clone();
    let check = rows(&mut p).into_iter().find_map(|r| if let PullKind::Check { name, note, .. } = r.kind { Some((name, note)) } else { None }).unwrap();
    assert_eq!(check.0, format!("CI / {name}"));
    let required = rows(&mut p).into_iter().find_map(|r| if let PullKind::Check { required, .. } = r.kind { Some(required) } else { None });
    assert_eq!(required, Some(true), "a Required pill, not a word in its note");
    assert!(!check.1.starts_with("Required"), "{}", check.1);
    let log = control(&mut p, "Log").expect("Log");
    assert_eq!(log & 0xFF, pull::C_LOG);
    p.click_item(log);
    assert_eq!(waiting(&p), [(super::super::github::FILES_LANE, "pr-log")]);
    drop_tasks(&mut p);
    let raw = "build\tRun tests\t2026-05-02T10:11:12.1234567Z \u{1b}[31merror\u{1b}[0m: test failed\u{7}\nbuild\tRun tests\t2026-05-02T10:11:13.0000000Z \u{1b}]8;;https://x\u{1b}\\link\u{1b}]8;;\u{1b}\\ \u{202e}txt";
    give(&mut p, super::super::github::FILES_LANE, "pr-log", Ok((418u32, 7u64, Ok::<(String, bool), Error>((raw.to_string(), false)))));
    let code: Vec<String> = rows(&mut p).into_iter().filter_map(|r| if let PullKind::Code { text, .. } = r.kind { Some(text) } else { None }).collect();
    assert!(code.starts_with(&["error: test failed".to_string(), "link txt".to_string()]), "{code:?}");
    // Hide log closes it; `l` on the check opens it again.
    let hide = control(&mut p, "Hide log").unwrap();
    p.click_item(hide);
    // No log lines (a thread's code lines have their numbers).
    assert!(rows(&mut p).iter().all(|r| !matches!(&r.kind, PullKind::Code { number, .. } if number.is_empty())));

    // Re-run failed jobs: asks, Return cancels, ⌘↩ runs once.
    let rerun = control(&mut p, "Re-run failed").unwrap();
    p.click_item(rerun);
    assert_eq!(p.dialog.as_ref().map(|d| d.tag.as_str()), Some("rerun:418:42:1"));
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none() && waiting(&p).is_empty());
    key(&mut p, "U");
    assert_eq!(p.dialog.as_ref().map(|d| d.tag.as_str()), Some("rerun:418:42:0"));
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-rerun")]);
    assert!(control(&mut p, "Re-running…").is_some());
    drop_tasks(&mut p);
    key(&mut p, "u");
    assert!(p.dialog.is_none(), "not while it is on its way");
    give(&mut p, WRITE_LANE, "pr-rerun", Ok((418u32, 42u64, Ok::<(), Error>(()))));
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
    // Without write access: off, and why.
    let mut p = opened(&t);
    let mut d = failing(&t);
    d.viewer_can_push = false;
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    drop_tasks(&mut p);
    let all = rows(&mut p);
    let off = all.iter().find_map(|r| match &r.kind {
        PullKind::Check { controls, .. } => controls.iter().find_map(|c| match c {
            ItemControl::Button { button, .. } if button.label == "Re-run failed" => Some(button.disabled),
            _ => None,
        }),
        _ => None,
    });
    assert_eq!(off, Some(true));
    // Why, once, in the card's header.
    let notes: Vec<&str> = all.iter().filter_map(|r| match &r.kind {
        PullKind::Heading { title, note } if title == "Checks" => Some(note.as_str()),
        _ => None,
    }).collect();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].ends_with(" · re-running takes write access"), "{notes:?}");
}

#[test]
fn a_log_is_cleaned_and_kept_to_its_end() {
    let (lines, earlier) = pull::clean_log("a\tb\t2026-05-02T10:11:12.1234567Z one\ttwo\u{0}\u{1b}[2K\nplain");
    assert_eq!((lines, earlier), (vec!["one    two".to_string(), "plain".to_string()], 0));
    let long: String = (0..1000).map(|i| format!("j\ts\tline {i}\n")).collect();
    let (lines, earlier) = pull::clean_log(&long);
    assert_eq!((lines.len(), earlier, lines.last().map(String::as_str)), (400, 600, Some("line 999")));
}

/// Quote reply, on anyone's comment, the description and a thread's
/// comment: the composer of the pull request (or of the thread) opens with
/// the text quoted, after what a kept draft holds; `q` does the same on
/// the selected comment.
#[test]
fn quote_reply_quotes_into_the_right_composer() {
    let t = Temp::new("conv-quote");
    let mut p = opened(&t);
    drop_tasks(&mut p);
    let d = detail(&t);
    let quotes: Vec<u32> = rows(&mut p)
        .into_iter()
        .flat_map(|r| match r.kind {
            PullKind::Controls { right, .. } => right,
            // A comment's are on its head.
            PullKind::Event { controls, .. } => controls,
            _ => Vec::new(),
        })
        .filter_map(|c| match c {
            ItemControl::Button { button, hit } if button.label == "Quote reply" => Some(hit),
            _ => None,
        })
        .collect();
    assert!(quotes.len() >= 3, "{quotes:?}");
    assert!(quotes.iter().all(|h| h & 0xFF == pull::C_QUOTE));
    // The description, first.
    p.click_item(quotes[0]);
    assert_eq!(dock_title(&p).as_deref(), Some("Comment on #418"));
    let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
    let first = d.body.trim_end().lines().next().unwrap();
    // The field wraps: its rows, joined, are the line.
    assert!(r.field.area.lines.concat().starts_with(format!("> {first}").trim_end()), "{:?}", r.field.area.lines);
    // Typed after it, kept (Esc); another quote goes after the draft.
    for c in ["o", "k"] {
        key(&mut p, c);
    }
    p.key(&Key::Escape, Mods::default());
    p.click_item(quotes[1]);
    assert_eq!(dock_title(&p).as_deref(), Some("Comment on #418"));
    let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
    let text = r.field.area.lines.join("\n");
    assert!(text.contains("ok\n\n> "), "{text}");
    p.click_action(pull::CANCEL);
    // A thread's comment: that thread's composer.
    let mut titles = Vec::new();
    for &q in &quotes {
        p.click_item(q);
        titles.push(dock_title(&p).unwrap_or_default());
        p.click_action(pull::CANCEL);
    }
    assert!(titles.iter().any(|t| t == "Reply to Zoë Ångström on rank.rs"), "{titles:?}");
    // `q` on the selected comment.
    let mut p = opened(&t);
    drop_tasks(&mut p);
    key(&mut p, "j");
    key(&mut p, "q");
    assert_eq!(dock_title(&p).as_deref(), Some("Comment on #418"));
}

/// #418 with Kenji asked (not answered) and Zoë having approved, the
/// viewer allowed to change who reviews.
fn reviewed(t: &Temp) -> PullRequestDetail {
    use nyx_git::github::{Person, ReviewState};
    let mut d = yours(t);
    d.reviewers.truncate(2);
    d.reviewers[0].who = Person { login: "kenji-m".into(), name: Some("Kenji Mori".into()) };
    d.reviewers[0].handle = "kenji-m".into();
    d.reviewers[0].requested = true;
    d.reviewers[0].state = ReviewState::Pending;
    d.reviewers[0].team = false;
    d.reviewers[1].who = Person { login: "zoe-a".into(), name: Some("Zoë Ångström".into()) };
    d.reviewers[1].handle = "zoe-a".into();
    d.reviewers[1].requested = false;
    d.reviewers[1].state = ReviewState::Approved;
    d.suggested_reviewers = vec![Person { login: "ines-r".into(), name: Some("Inès Roy".into()) }, Person { login: "kenji-m".into(), name: None }];
    d
}

/// The reviewers are a list: one row each, one under the other with no room
/// between them, the first on the "Reviewers" label's row and all in the
/// value column; their controls are on their rows (shown while selected or
/// under the pointer), so selecting one moves nothing; Request a review
/// is close under the last.
#[test]
fn reviewers_stack_as_a_list() {
    use nyx_git::github::{Person, ReviewState};
    let t = Temp::new("conv-reviewer-rows");
    let mut p = opened(&t);
    let mut d = reviewed(&t);
    for (i, name) in ["hnguyendng", "quyen-gnt", "nguyenmy", "tung-d"].into_iter().enumerate() {
        let mut r = d.reviewers[0].clone();
        r.who = Person { login: name.into(), name: None };
        r.handle = name.into();
        r.state = if i == 0 { ReviewState::Commented } else { ReviewState::Pending };
        r.requested = i > 0;
        d.reviewers.push(r);
    }
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    drop_tasks(&mut p);
    let reviewers = |p: &mut Panel| -> Vec<(f32, PullRow)> {
        p.set_window(1440.0, 20_000.0);
        let v = page(p).rows.into_iter().filter(|(_, r)| matches!(&r.kind, PullKind::Field { items, .. } if matches!(items[..], [crate::ui::git::pr::FieldItem::Person { .. }]))).collect();
        p.set_window(1440.0, 900.0);
        v
    };
    let before = reviewers(&mut p);
    assert_eq!(before.len(), 6);
    assert!(matches!(&before[0].1.kind, PullKind::Field { label: Some(l), .. } if l == "Reviewers"));
    assert!(before[1..].iter().all(|(_, r)| matches!(&r.kind, PullKind::Field { label: None, .. })));
    assert!(before.iter().all(|(_, r)| !r.selected));
    for w in before.windows(2) {
        let pitch = w[1].0 - w[0].0;
        assert!(pitch <= w[0].1.height + 0.5, "reviewers {pitch} apart, the row {} tall", w[0].1.height);
    }
    // Every asked or answered reviewer has its control on its row.
    assert!(before.iter().all(|(_, r)| matches!(&r.kind, PullKind::Field { controls, .. } if controls.len() == 1)));
    // Request a review sits close under the list.
    let all: Vec<(f32, PullRow)> = {
        p.set_window(1440.0, 20_000.0);
        let v = page(&p).rows;
        p.set_window(1440.0, 900.0);
        v
    };
    let last = before.last().unwrap();
    let ask = all.iter().find(|(_, r)| matches!(&r.kind, PullKind::Controls { left, .. } if left.iter().any(|c| matches!(c, ItemControl::Button { button, .. } if button.label == "Request a review")))).expect("Request a review");
    assert!(ask.0 - (last.0 + last.1.height) <= 6.0, "Request a review {} under the list", ask.0 - (last.0 + last.1.height));
    // Selecting a reviewer shows it and moves no row.
    for _ in 0..40 {
        if reviewers(&mut p).iter().any(|(_, r)| r.selected) {
            break;
        }
        key(&mut p, "j");
    }
    let after = reviewers(&mut p);
    assert_eq!(after.iter().filter(|(_, r)| r.selected).count(), 1);
    assert_eq!(after.iter().map(|(y, _)| *y).collect::<Vec<_>>(), before.iter().map(|(y, _)| *y).collect::<Vec<_>>());
    let sel = after.iter().find(|(_, r)| r.selected).unwrap();
    assert!(matches!(&sel.1.kind, PullKind::Field { controls, .. } if !controls.is_empty()));
}

/// Re-request review asks again at once (once while on its way); Remove
/// request asks first and goes with ⌘⌫; Request a review (⇧A) opens a
/// picker that takes typing, offers GitHub's suggestions and the people it
/// finds, and asks the selected one with ⌘↩ or a click.
#[test]
fn reviewers_are_asked_again_asked_and_let_go() {
    let t = Temp::new("conv-reviewers");
    let mut p = opened(&t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, reviewed(&t))));
    drop_tasks(&mut p);
    let again = control(&mut p, "Re-request review").expect("Re-request review");
    assert_eq!(again & 0xFF, pull::C_REREQUEST);
    p.click_item(again);
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-request")]);
    assert!(control(&mut p, "Requesting…").is_some());
    p.click_item(again);
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-request")], "once");
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-request", Ok((418u32, "zoe-a".to_string(), Ok::<(), Error>(()))));
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
    drop_tasks(&mut p);
    // Remove request: asks; Return cancels, ⌘⌫ removes.
    let remove = control(&mut p, "Remove request").expect("Remove request");
    p.click_item(remove);
    assert_eq!(p.dialog.as_ref().map(|d| d.tag.as_str()), Some("unrequest:418:kenji-m"));
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none() && waiting(&p).is_empty());
    p.click_item(remove);
    p.key(&Key::Backspace, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-request")]);
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-request", Ok((418u32, "kenji-m".to_string(), Err::<(), Error>(Error::Other("Reviews may only be requested from collaborators.".into())))));
    assert_eq!(p.view(1.0).screen.notice.map(|b| b.strong), Some("Reviewers not changed.".into()));
    drop_tasks(&mut p);
    // The picker: suggestions first (never someone already asked).
    p.key(&Key::Char("A".into()), Mods { shift: true, ..Mods::default() });
    assert!(p.editing());
    assert_eq!(waiting(&p), [(PULL_LANE, "pr-who")]);
    drop_tasks(&mut p);
    let entries = |p: &mut Panel| -> Vec<(String, bool)> { pop_items(p).into_iter().map(|e| (e.0, e.1)).collect() };
    assert_eq!(entries(&mut p), [("Inès Roy (ines-r)".to_string(), true)]);
    // Typed: what GitHub finds for it, `g` and `?` included as text.
    for c in ["g", "?"] {
        key(&mut p, c);
    }
    p.key(&Key::Backspace, Mods::default());
    p.key(&Key::Backspace, Mods::default());
    for c in ["m", "a"] {
        key(&mut p, c);
    }
    assert_eq!(waiting(&p).last(), Some(&(PULL_LANE, "pr-who")));
    drop_tasks(&mut p);
    let found = vec![nyx_git::github::Person { login: "mara-k".into(), name: Some("Mara Kim".into()) }, nyx_git::github::Person { login: "kenji-m".into(), name: None }];
    give(&mut p, PULL_LANE, "pr-who", Ok(("ma".to_string(), Ok::<_, Error>(found))));
    assert_eq!(entries(&mut p), [("Mara Kim (mara-k)".to_string(), true)]);
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-request")]);
    assert!(!p.editing(), "asked: the picker closes");
    // A click on an entry asks too; Esc closes the picker, not the page.
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-request", Ok((418u32, "mara-k".to_string(), Ok::<(), Error>(()))));
    drop_tasks(&mut p);
    let ask = rows(&mut p).into_iter().find_map(|r| match r.kind {
        PullKind::Controls { left, .. } => left.into_iter().find_map(|c| match c {
            ItemControl::Button { button, hit } if button.label == "Request a review" => Some(hit),
            _ => None,
        }),
        _ => None,
    });
    p.click_item(ask.expect("Request a review"));
    drop_tasks(&mut p);
    p.click_item(pull::PICK_CODE);
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-request")]);
    drop_tasks(&mut p);
    p.key(&Key::Char("A".into()), Mods { shift: true, ..Mods::default() });
    p.key(&Key::Escape, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
    assert!(!p.editing());
}

/// A resolved thread is folded, as GitHub folds it, but its comments are
/// one click, ↩, Space or `z` away; `z` (or the ⋯ menu) opens every one
/// and folds them again; a review whose threads are all resolved says it
/// has comments on the code.
#[test]
fn resolved_threads_fold_and_open() {
    let t = Temp::new("pr-resolved");
    let mut d = detail(&t);
    for th in &mut d.threads {
        th.resolved = true;
    }
    let comments: usize = d.threads.iter().map(|th| th.comments.len()).sum();
    let mut timeline_threads: Vec<_> = d.timeline.iter().filter_map(|i| if let TimelineItem::Thread(th) = i { Some(th.id.clone()) } else { None }).collect();
    timeline_threads.sort();
    for item in &mut d.timeline {
        if let TimelineItem::Thread(th) = item {
            th.resolved = true;
        }
    }
    let mut p = super::tests::listed(&t);
    super::tests::key(&mut p, "j");
    drop_tasks(&mut p);
    p.key(&Key::Enter, Mods::default());
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d.clone())));
    drop_tasks(&mut p);
    // Comments in a box: a thread's, or the conversation's own.
    let thread_comments = |p: &mut Panel| rows(p).into_iter().filter(|r| matches!(&r.kind, PullKind::Event { .. }) && r.group.is_some()).count();
    let folds = |p: &mut Panel| rows(p).into_iter().filter(|r| matches!(&r.kind, PullKind::Place { folded: true, .. })).count();
    assert!(!timeline_threads.is_empty());
    assert_eq!(folds(&mut p), timeline_threads.len(), "every resolved thread is folded");
    let folded_events = thread_comments(&mut p);
    // `z`: all open, every comment there; `z` again: folded.
    key(&mut p, "z");
    assert_eq!(folds(&mut p), 0);
    assert!(thread_comments(&mut p) >= folded_events + comments.min(1), "the comments show");
    assert!(control(&mut p, "Hide").is_some() && control(&mut p, "Unresolve").is_some() && control(&mut p, "Reply…").is_some());
    key(&mut p, "z");
    assert_eq!(folds(&mut p), timeline_threads.len());
    // One by its Show button, then by ↩ on it.
    let show = rows(&mut p)
        .into_iter()
        .find_map(|r| match r.kind {
            PullKind::Place { controls, folded: true, .. } => controls.into_iter().find_map(|c| match c {
                ItemControl::Button { button, hit } if button.label == "Show" => Some(hit),
                _ => None,
            }),
            _ => None,
        })
        .expect("Show");
    p.click_item(show);
    assert_eq!(folds(&mut p), timeline_threads.len() - 1);
    p.key(&Key::Enter, Mods::default());
    assert_eq!(folds(&mut p), timeline_threads.len(), "↩ on the opened thread folds it");
    p.key(&Key::Char(" ".into()), Mods::default());
    assert_eq!(folds(&mut p), timeline_threads.len() - 1, "Space opens it");
    // The ⋯ menu's entry does as `z`.
    let entries = pull::menu_labels_for_tests(&d, Some(true));
    assert!(entries.contains(&"Show resolved threads"), "{entries:?}");
    // The review the threads belong to says it has comments on the code.
    if let Some(r) = d.threads.iter().find_map(|th| th.review_id.clone()) {
        let said = pull::review_threads_line(&d, &r).unwrap();
        assert!(said.ends_with("all resolved (z shows them)"), "{said}");
        let shown = rows(&mut p).into_iter().any(|row| matches!(&row.kind, PullKind::Text { spans, .. } if spans.iter().any(|s| s.text == said)));
        assert!(shown, "{said} under the review");
    }
}

/// Whether some row of the page shows `text` (a body's line, a head).
fn shows(p: &mut Panel, text: &str) -> bool {
    rows(p).iter().any(|r| format!("{:?}", r.kind).contains(text))
}

/// The head of the box saying `text`: its tag (its age, or "Sending…" /
/// "Saving…") and whether it has controls.
fn head_of(p: &mut Panel, text: &str) -> Option<(String, bool)> {
    let all = rows(p);
    let at = all.iter().position(|r| format!("{:?}", r.kind).contains(text))?;
    all[..at].iter().rev().find_map(|r| match &r.kind {
        PullKind::Event { age, controls, .. } => Some((age.clone(), !controls.is_empty())),
        _ => None,
    })
}

/// Typed into the field that has the keys.
fn type_in(p: &mut Panel, text: &str) {
    for c in text.chars() {
        key(p, &c.to_string());
    }
}

/// A comment sent shows at once, before GitHub answers: the composer
/// closes, the new box is at the end of the conversation (a reply in its
/// thread) with "Sending…" in its head and no controls, and in view above
/// the bar. GitHub takes it: the box read back is the real one, in its
/// place. GitHub refuses it: the box goes, the text is back in the
/// composer, and a notice says why.
#[test]
fn a_comment_shows_as_sent_and_goes_back_if_refused() {
    let t = Temp::new("conv-optimistic");
    for refused in [false, true] {
        let mut p = yours_page(&t);
        p.click_action(pull::COMPOSE);
        type_in(&mut p, "Ship it after lunch");
        p.key(&Key::Enter, cmd());
        assert_eq!(waiting(&p), [(WRITE_LANE, "pr-comment")]);
        assert!(!p.editing() && dock_title(&p).is_none(), "the composer closes at once");
        assert_eq!(head_of(&mut p, "Ship it after lunch"), Some(("Sending…".to_string(), false)));
        // In view, whole, above the bar: the last rows shown are its own.
        let v = page(&p);
        let (y, last) = v.rows.last().cloned().unwrap();
        assert!(y + last.height <= v.room + 0.5, "{y} + {} in {}", last.height, v.room);
        assert!(v.rows.iter().any(|(_, r)| format!("{:?}", r.kind).contains("Ship it after lunch")));
        drop_tasks(&mut p);
        if refused {
            give(&mut p, WRITE_LANE, "pr-comment", Ok((418u32, String::new(), Err::<(), Error>(Error::Other("You can't comment at this time".into())))));
            assert!(!shows(&mut p, "Ship it after lunch"), "the box goes");
            assert_eq!(head_of(&mut p, "Ship it after lunch"), None, "no box left");
            assert_eq!(dock_title(&p).as_deref(), Some("Comment on #418"), "the composer is back");
            let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
            assert_eq!(r.field.area.lines.concat(), "Ship it after lunch");
            let n = p.view(1.0).screen.notice.expect("a notice");
            assert_eq!(n.strong, "Not sent.");
            assert!(n.text.contains("You can't comment at this time"), "{}", n.text);
        } else {
            give(&mut p, WRITE_LANE, "pr-comment", Ok((418u32, String::new(), Ok::<(), Error>(()))));
            // GitHub has it: no longer on its way, where it was.
            assert_eq!(head_of(&mut p, "Ship it after lunch").map(|h| h.0 != "Sending…"), Some(true));
            assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
            drop_tasks(&mut p);
            let mut d = yours(&t);
            let me = nyx_git::github::Person { login: d.viewer.clone(), name: None };
            d.timeline.push(TimelineItem::Comment(nyx_git::github::PrComment {
                id: "IC_new".into(),
                author: me,
                body: "Ship it after lunch".into(),
                created_at: crate::gitpanel::shared::epoch(std::time::SystemTime::now()),
                url: String::new(),
                bot: false,
                minimized: None,
                meta: nyx_git::github::CommentMeta { can_update: true, can_delete: true, can_react: true, edited: false, reactions: Vec::new() },
            }));
            give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
            let (age, controls) = head_of(&mut p, "Ship it after lunch").expect("the real one");
            assert!(age != "Sending…" && controls, "the real one: {age}");
            let n = rows(&mut p).iter().filter(|r| format!("{:?}", r.kind).contains("Ship it after lunch")).count();
            assert_eq!(n, 1, "once, not twice");
        }
    }
}

/// `j` through a page in a short window: each comment selected shows
/// whole, under the pinned strip (once there is one) and above the bar
/// pinned at the bottom, where it fits.
#[test]
fn a_selected_comment_shows_clear_of_the_strip_and_the_bar() {
    use crate::ui::git::pr::PIN_H;
    let t = Temp::new("conv-reveal");
    let mut p = yours_page(&t);
    p.set_window(1440.0, 560.0);
    let (mut seen, mut last) = (0, None);
    for _ in 0..40 {
        key(&mut p, "j");
        let v = page(&p);
        let sel: Vec<&(f32, PullRow)> = v.rows.iter().filter(|(_, r)| r.selected && r.group.is_some()).collect();
        // Only as a box is selected: a `j` that scrolls on through a tall
        // one moves the page under it.
        let group = sel.first().and_then(|(_, r)| r.group);
        if sel.is_empty() || group == last {
            continue;
        }
        last = group;
        let (a, b) = (sel.iter().map(|(y, _)| *y).fold(f32::MAX, f32::min), sel.iter().map(|(y, r)| y + r.height).fold(f32::MIN, f32::max));
        let top = if v.pinned.is_some() { PIN_H } else { 0.0 };
        if b - a <= v.room - PIN_H {
            seen += 1;
            assert!(a >= top - 0.5 && b <= v.room + 0.5, "the box {a}..{b} in {top}..{}", v.room);
        }
    }
    assert!(seen > 2, "comments were selected: {seen}");
}

/// A reply shows in its thread at once, marked as on its way; refused, it
/// goes and the reply's composer is back with its text.
#[test]
fn a_reply_shows_in_its_thread_and_goes_back_if_refused() {
    let t = Temp::new("conv-optimistic-reply");
    let thread = yours(&t).timeline.iter().find_map(|i| if let TimelineItem::Thread(t) = i { (!t.resolved).then(|| t.id.clone()) } else { None }).unwrap();
    for refused in [false, true] {
        let mut p = yours_page(&t);
        let reply = control(&mut p, "Reply…").unwrap();
        p.click_item(reply);
        let title = dock_title(&p);
        type_in(&mut p, "Fixed in the next push");
        p.key(&Key::Enter, cmd());
        assert!(dock_title(&p).is_none(), "the composer closes at once");
        assert_eq!(head_of(&mut p, "Fixed in the next push"), Some(("Sending…".to_string(), false)));
        drop_tasks(&mut p);
        let r = if refused { Err(Error::Other("boom".into())) } else { Ok(()) };
        give(&mut p, WRITE_LANE, "pr-reply", Ok((418u32, thread.clone(), r)));
        if refused {
            assert_eq!(head_of(&mut p, "Fixed in the next push"), None);
            assert_eq!(dock_title(&p), title);
            assert_eq!(p.view(1.0).screen.notice.map(|n| n.strong), Some("Not sent.".into()));
        } else {
            assert!(shows(&mut p, "Fixed in the next push"));
            assert!(p.view(1.0).screen.notice.is_none());
        }
    }
}

/// An edit shows its new text at once, "Saving…" in its head; refused,
/// the old text is back and the edit's field opens again with the new.
/// A delete takes the box away at once; refused, it comes back.
#[test]
fn edits_and_deletes_show_at_once_and_go_back_if_refused() {
    let t = Temp::new("conv-optimistic-edit");
    let comment = yours(&t).timeline.into_iter().find_map(|i| if let TimelineItem::Comment(c) = i { Some(c) } else { None }).unwrap();
    let old: String = comment.body.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
    for refused in [false, true] {
        let mut p = yours_page(&t);
        let edit = rows(&mut p)
            .into_iter()
            .flat_map(|r| match r.kind {
                PullKind::Controls { right, .. } => right,
                PullKind::Event { controls, .. } => controls,
                _ => Vec::new(),
            })
            .filter_map(|c| match c {
                ItemControl::Button { button, hit } if button.label == "Edit" => Some(hit),
                _ => None,
            })
            .nth(1)
            .unwrap();
        p.click_item(edit);
        p.key(&Key::Char("a".into()), cmd());
        type_in(&mut p, "Zebra crossing");
        p.key(&Key::Enter, cmd());
        assert!(dock_title(&p).is_none(), "the field closes at once");
        assert!(!shows(&mut p, &old), "the old text goes at once");
        assert_eq!(head_of(&mut p, "Zebra crossing"), Some(("Saving…".to_string(), false)));
        drop_tasks(&mut p);
        let r = if refused { Err(Error::Other("boom".into())) } else { Ok(()) };
        give(&mut p, WRITE_LANE, "pr-edit", Ok((418u32, format!("edit:{}", comment.id), r)));
        if refused {
            assert!(shows(&mut p, &old), "the old text is back");
            assert_eq!(dock_title(&p).as_deref(), Some("Edit comment"));
            let Some(Dock::Reply(f)) = page(&p).dock else { panic!() };
            assert_eq!(f.field.area.lines.concat(), "Zebra crossing", "the field has the new text");
            assert_eq!(p.view(1.0).screen.notice.map(|n| n.strong), Some("Not saved.".into()));
        } else {
            assert!(shows(&mut p, "Zebra crossing"));
            assert_ne!(head_of(&mut p, "Zebra crossing").map(|h| h.0), Some("Saving…".to_string()));
        }
    }
    for refused in [false, true] {
        let mut p = yours_page(&t);
        assert!(shows(&mut p, &old));
        let delete = control(&mut p, "Delete").unwrap();
        p.click_item(delete);
        p.key(&Key::Backspace, cmd());
        assert_eq!(waiting(&p), [(WRITE_LANE, "pr-delete")]);
        assert!(!shows(&mut p, &old), "gone at once");
        drop_tasks(&mut p);
        let r = if refused { Err(Error::Other("boom".into())) } else { Ok(()) };
        give(&mut p, WRITE_LANE, "pr-delete", Ok((418u32, comment.id.clone(), r)));
        assert_eq!(shows(&mut p, &old), refused, "refused: back; else gone");
        if refused {
            assert_eq!(p.view(1.0).screen.notice.map(|n| n.strong), Some("Not deleted.".into()));
        }
    }
}

/// What is written shows on the page the moment GitHub says it took it,
/// before the page is read again, and stays over a read from before it:
/// a new comment, a reply in a thread, an edited comment (with "edited"),
/// a deleted one gone, a thread resolved.
#[test]
fn writes_show_on_the_page_at_once() {
    let t = Temp::new("conv-at-once");
    let mut p = yours_page(&t);
    // A new comment.
    p.click_action(pull::COMPOSE);
    for c in "Looks right to me".chars() {
        key(&mut p, &c.to_string());
    }
    p.key(&Key::Enter, cmd());
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-comment", Ok((418u32, String::new(), Ok::<(), Error>(()))));
    assert!(shows(&mut p, "Looks right to me"), "the new comment shows before the page is read again");
    // A read from before the write keeps it shown.
    drop_tasks(&mut p);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, yours(&t))));
    assert!(shows(&mut p, "Looks right to me"), "a read from before the write does not take it away");

    // An edit: the new text, at once.
    let mut p = yours_page(&t);
    let comment = yours(&t).timeline.into_iter().find_map(|i| if let TimelineItem::Comment(c) = i { Some(c) } else { None }).unwrap();
    // The description's Edit comes first, then the comment's.
    let edit = rows(&mut p)
        .into_iter()
        .flat_map(|r| match r.kind {
            PullKind::Controls { right, .. } => right,
            PullKind::Event { controls, .. } => controls,
            _ => Vec::new(),
        })
        .filter_map(|c| match c {
            ItemControl::Button { button, hit } if button.label == "Edit" => Some(hit),
            _ => None,
        })
        .nth(1)
        .unwrap();
    p.click_item(edit);
    for c in " Zebra".chars() {
        key(&mut p, &c.to_string());
    }
    p.key(&Key::Enter, cmd());
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-edit", Ok((418u32, format!("edit:{}", comment.id), Ok::<(), Error>(()))));
    assert!(shows(&mut p, "Zebra"), "the edited text shows at once");

    // A delete: gone at once.
    let mut p = yours_page(&t);
    let first_words: String = comment.body.split_whitespace().take(4).collect::<Vec<_>>().join(" ");
    assert!(shows(&mut p, &first_words), "{first_words}");
    let delete = control(&mut p, "Delete").unwrap();
    p.click_item(delete);
    p.key(&Key::Backspace, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-delete")]);
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-delete", Ok((418u32, comment.id.clone(), Ok::<(), Error>(()))));
    assert!(!shows(&mut p, &first_words), "the deleted comment is gone at once");

    // A reply in a thread, and the thread resolved.
    let mut p = yours_page(&t);
    let reply = control(&mut p, "Reply…").unwrap();
    p.click_item(reply);
    for c in "Fixed in the next push".chars() {
        key(&mut p, &c.to_string());
    }
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-reply")]);
    // The thread replied in: the open one.
    let thread = yours(&t).timeline.iter().find_map(|i| if let TimelineItem::Thread(t) = i { (!t.resolved).then(|| t.id.clone()) } else { None }).unwrap();
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-reply", Ok((418u32, thread.clone(), Ok::<(), Error>(()))));
    assert!(shows(&mut p, "Fixed in the next push"), "the reply shows in its thread at once");
    let resolve = control(&mut p, "Resolve conversation").unwrap();
    p.click_item(resolve);
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-resolve", Ok((418u32, thread, Ok::<(), Error>(()))));
    assert!(control(&mut p, "Unresolve").is_some(), "resolved at once");
}

/// ⌃R and ↻ read the page again from GitHub; the button says so while it
/// reads, and not after the answer.
#[test]
fn a_reread_says_so_until_it_is_answered() {
    let t = Temp::new("conv-reread");
    let refresh = |p: &mut Panel| {
        rows(p).into_iter().find_map(|r| match r.kind {
            PullKind::Top { buttons, .. } => buttons.into_iter().find(|b| b.action == pull::REFRESH).map(|b| (b.button.label, b.button.disabled)),
            _ => None,
        })
    };
    for how in ["⌃R", "click"] {
        let mut p = yours_page(&t);
        assert_eq!(refresh(&mut p), Some(("↻".to_string(), false)), "{how}");
        if how == "⌃R" {
            p.key(&Key::Char("r".into()), Mods { ctrl: true, ..Mods::default() });
        } else {
            p.click_action(pull::REFRESH);
        }
        assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")), "{how}: {:?}", waiting(&p));
        assert_eq!(refresh(&mut p), Some(("↻".to_string(), true)), "{how}: dim, as wide as before");
        drop_tasks(&mut p);
        give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, yours(&t))));
        assert_eq!(refresh(&mut p), Some(("↻".to_string(), false)), "{how}: not after the answer");
    }
}

/// ⇧A on a repository where the viewer may not triage says so, as a
/// notice over the page; where they may, the picker opens.
#[test]
fn asking_for_a_review_without_access_says_why() {
    let t = Temp::new("conv-ask-access");
    let mut p = opened(&t);
    drop_tasks(&mut p);
    p.key(&Key::Char("A".into()), Mods { shift: true, ..Mods::default() });
    let v = p.view(1.0).screen;
    assert_eq!(v.notice.map(|b| b.strong), Some("You can't request reviews on this repository.".into()));
    assert!(v.banner.is_none(), "a notice over the page: nothing moves");
    let mut p = yours_page(&t);
    p.key(&Key::Char("A".into()), Mods { shift: true, ..Mods::default() });
    assert!(p.view(1.0).screen.notice.is_none());
    assert!(p.view(1.0).screen.popover.is_some(), "the picker opens");
}

/// The refusal goes by itself after `NOTICE_FOR`, with no key, in a
/// window with the focus or not: `Panel::due` (asked in every window)
/// gives the event loop its end as a deadline, and clears it then.
#[test]
fn a_refusal_goes_by_itself_in_any_window() {
    let t = Temp::new("conv-ask-expire");
    let mut p = opened(&t);
    drop_tasks(&mut p);
    let now = Instant::now();
    p.key(&Key::Char("A".into()), Mods { shift: true, ..Mods::default() });
    assert!(p.view(1.0).screen.notice.is_some());
    // The window is at the back: the reads wait, the notice's end does not.
    assert_eq!(p.github_due(now, false), None);
    let (fired, next) = p.due(now);
    assert!(!fired);
    let at = next.expect("the notice's end is a deadline");
    assert!(at > now && at <= Instant::now() + crate::gitpanel::NOTICE_FOR, "{:?}", at - now);
    assert!(p.view(1.0).screen.notice.is_some(), "not before its time");
    let (fired, next) = p.due(at + Duration::from_millis(5));
    assert!(fired, "it went: draw again");
    assert!(next.is_none_or(|n| n > at + Duration::from_millis(5)));
    assert!(p.view(1.0).screen.notice.is_none());
}

/// The event loop's deadline is the soonest one still ahead: a passed one
/// neither wakes it at once nor hides a later one.
#[test]
fn the_next_wake_up_is_the_soonest_ahead() {
    use crate::gitpanel::soonest;
    let now = Instant::now();
    let (past, soon, later) = (now - Duration::from_secs(1), now + Duration::from_secs(3), now + Duration::from_secs(16));
    assert_eq!(soonest(now, [Some(past), Some(later), Some(soon)]), Some(soon));
    assert_eq!(soonest(now, [Some(past), None]), None);
    assert_eq!(soonest(now, [Some(now)]), None, "due now is not ahead");
    assert_eq!(soonest(now, [None, Some(later)]), Some(later));
}

/// A picker closed by a click elsewhere leaves nothing for Esc to close:
/// the next Esc leaves the page, as on a page with nothing open.
#[test]
fn esc_after_a_click_closed_the_picker_leaves_the_page() {
    let t = Temp::new("conv-esc");
    let mut p = yours_page(&t);
    let smiley = control(&mut p, "☺").unwrap();
    assert_eq!(smiley & 0xFF, C_PICK);
    p.click_item(smiley);
    assert!(p.view(1.0).screen.popover.is_some());
    // A click on the page, off the picker.
    p.press(crate::ui::Hit::Git, std::time::Instant::now());
    assert!(p.view(1.0).screen.popover.is_none());
    p.key(&Key::Escape, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::List, "one Esc leaves the page");
}

/// The shortcuts sheet on a pull request's page lists the page's keys
/// before the list's; Space says it opens a fold or link it is on.
#[test]
fn the_sheet_lists_the_page_first() {
    let t = Temp::new("conv-sheet");
    let mut p = yours_page(&t);
    p.key(&Key::Char("?".into()), Mods::default());
    let titles: Vec<String> = p.view(1.0).sheet.map(|s| s.groups.into_iter().map(|g| g.title).collect()).unwrap_or_default();
    let at = |t: &str| titles.iter().position(|x| x == t).unwrap_or_else(|| panic!("no {t} in {titles:?}"));
    assert_eq!(at("Pull request"), 0, "{titles:?}");
    assert!(at("Pull request") < at("Pull requests"), "{titles:?}");
    let rows = pull::shortcuts();
    let space: Vec<&String> = rows.iter().filter(|(k, _)| k.iter().any(|k| k == "Space")).map(|(_, w)| w).collect();
    assert_eq!(space, ["Page down  (on a fold or a link: open it)"], "Space once: {space:?}");
}
