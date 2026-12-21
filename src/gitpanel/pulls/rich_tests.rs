//! Bodies on a pull request's page as GitHub renders them: their links and
//! folds are stops (Tab, ⇧Tab, a click), a fold opens and shuts in place,
//! a link to a comment of the page selects it, and `#123` goes to GitHub.
//! Through the panel, with the answers given as the worker would.

use nyx_git::github::TimelineItem;

use super::super::github::PULL_LANE;
use super::super::github::tests::{Temp, parsed};
use super::super::{Key, Mods, Outcome, Panel};
use super::tests::{drop_tasks, give, key, listed, page};
use crate::ui::git::pr::{PullKind, PullRow};

/// The page of pr-bots.json (bots' comments, a Copilot review with its
/// folds, a thread) at `width` points of window.
fn bots(t: &Temp, width: f32, hide: bool) -> Panel {
    let mut p = listed(t);
    key(&mut p, "j");
    drop_tasks(&mut p);
    assert_eq!(p.key(&Key::Enter, Mods::default()), Outcome::Handled);
    let mut d = parsed("pr-bots.json", |gh| gh.pull_request(418).unwrap());
    if hide {
        let c = d.timeline.iter_mut().find_map(|i| if let TimelineItem::Comment(c) = i { Some(c) } else { None }).unwrap();
        c.body = "Hidden **words** here.".into();
        c.minimized = Some("spam".into());
    }
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    p.set_window(width, 900.0);
    p
}

/// Every row of the page, the window tall enough for all of them.
fn rows(p: &mut Panel, width: f32) -> Vec<PullRow> {
    p.set_window(width, 40_000.0);
    let rows = page(p).rows.into_iter().map(|(_, r)| r).collect();
    p.set_window(width, 900.0);
    rows
}

fn text(r: &PullRow) -> String {
    match &r.kind {
        PullKind::Rich { line, .. } => line.text(),
        PullKind::Text { spans, .. } | PullKind::Event { text: spans, .. } => spans.iter().map(|s| s.text.as_str()).collect(),
        _ => String::new(),
    }
}

/// The number of the first link or fold whose run says `what`.
fn stop(p: &mut Panel, width: f32, what: &str) -> u32 {
    rows(p, width)
        .iter()
        .find_map(|r| match &r.kind {
            PullKind::Rich { line, .. } => line.runs().find(|run| run.stop.is_some() && run.text.contains(what)).and_then(|run| run.stop),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no stop says {what}"))
}

/// The link or fold drawn as selected, and the row selected.
fn focus(p: &mut Panel, width: f32) -> (Option<u32>, Option<String>) {
    let all = rows(p, width);
    let f = all.iter().find_map(|r| match &r.kind {
        PullKind::Rich { focus: Some(f), .. } => Some(*f),
        _ => None,
    });
    (f, all.iter().find(|r| r.selected).map(text))
}

#[test]
fn a_link_to_a_thread_of_the_page_selects_it() {
    let t = Temp::new("rich-anchor");
    for width in [520.0, 640.0] {
        let mut p = bots(&t, width, false);
        let at = stop(&mut p, width, "Preserve");
        assert_eq!(p.click_link(at), Outcome::Handled, "not opened on GitHub");
        let all = rows(&mut p, width);
        let sel = all.iter().position(|r| r.selected).expect("a row selected");
        // The thread's comment, its body just under it.
        assert!(all[sel..].iter().take(6).any(|r| text(r).contains("string collect")), "{:?}", all[sel..].iter().take(6).map(text).collect::<Vec<_>>());
    }
}

#[test]
fn folds_open_and_shut_in_place_and_keep_the_selection() {
    let t = Temp::new("rich-fold");
    for width in [520.0, 640.0] {
        let mut p = bots(&t, width, false);
        let before = rows(&mut p, width).len();
        let fold = stop(&mut p, width, "What changed in this PR");
        assert_eq!(p.click_link(fold), Outcome::Handled);
        let open = rows(&mut p, width);
        assert!(open.len() > before, "the fold opened: {} rows, then {}", before, open.len());
        assert!(open.iter().any(|r| text(r).contains("Hex-encodes control characters")));
        let (f, sel) = focus(&mut p, width);
        assert!(f.is_some(), "the fold stays selected");
        assert!(sel.is_some_and(|s| s.contains("copilot")), "its review is selected");
        // Return shuts it again: the stop it is on, not the entry.
        assert_eq!(p.key(&Key::Enter, Mods::default()), Outcome::Handled);
        assert_eq!(rows(&mut p, width).len(), before);
        assert!(focus(&mut p, width).0.is_some());
        // Space opens it again.
        key(&mut p, " ");
        assert_eq!(rows(&mut p, width).len(), open.len());
        // j moves on to the next entry, leaving the fold.
        key(&mut p, "j");
        assert_eq!(focus(&mut p, width).0, None);
    }
}

#[test]
fn tab_walks_the_links_and_y_copies_one() {
    let t = Temp::new("rich-tab");
    let width = 640.0;
    let mut p = bots(&t, width, false);
    let preserve = stop(&mut p, width, "Preserve");
    let mut seen = Vec::new();
    for _ in 0..200 {
        assert_eq!(p.key(&Key::Tab, Mods::default()), Outcome::Handled);
        let (f, _) = focus(&mut p, width);
        let Some(f) = f else { break };
        if seen.last() == Some(&f) {
            break;
        }
        seen.push(f);
        if f == preserve {
            let Outcome::Copy(url) = key(&mut p, "y") else { panic!("y copies the link") };
            assert_eq!(url, "https://github.com/microsoft/vscode/pull/354424#discussion_r4995304641");
        }
    }
    assert!(seen.windows(2).all(|w| w[0] < w[1]), "reading order: {seen:?}");
    assert!(seen.contains(&preserve), "{seen:?}");
    // ⇧Tab goes back.
    let last = *seen.last().unwrap();
    assert_eq!(p.key(&Key::Tab, Mods { shift: true, ..Mods::default() }), Outcome::Handled);
    assert!(focus(&mut p, width).0.is_some_and(|f| f < last));
}

#[test]
fn a_reference_not_in_the_lists_opens_on_github() {
    let t = Temp::new("rich-ref");
    let width = 640.0;
    let mut p = bots(&t, width, false);
    // Open the fold the reference is in, then follow it.
    let fold = stop(&mut p, width, "What changed in this PR");
    p.click_link(fold);
    let at = stop(&mut p, width, "#354423");
    assert_eq!(p.click_link(at), Outcome::OpenUrl("https://github.com/microsoft/vscode/issues/354423".into()));
}

#[test]
fn a_hidden_comment_shows_and_hides() {
    let t = Temp::new("rich-hidden");
    let width = 640.0;
    let mut p = bots(&t, width, true);
    assert!(rows(&mut p, width).iter().any(|r| text(r) == "Hidden on GitHub as spam. Show"));
    assert!(!rows(&mut p, width).iter().any(|r| text(r).contains("Hidden words here")));
    let show = stop(&mut p, width, "Show");
    assert_eq!(p.click_link(show), Outcome::Handled);
    let all = rows(&mut p, width);
    assert!(all.iter().any(|r| text(r) == "Hidden on GitHub as spam. Hide"));
    assert!(all.iter().any(|r| text(r).contains("words")), "{:?}", all.iter().map(text).collect::<Vec<_>>());
}

/// No line of a body is wider than its column, at the panel's widths.
#[test]
fn bodies_fit_the_page() {
    let t = Temp::new("rich-fit");
    for width in [520.0, 640.0, 1440.0] {
        let mut p = bots(&t, width, false);
        for r in rows(&mut p, width) {
            if let PullKind::Rich { line, .. } = &r.kind {
                for c in &line.cells {
                    assert!(r.indent + c.x + c.w <= width, "{} wide at {width}: {:?}", r.indent + c.x + c.w, line.text());
                }
            }
        }
    }
}
