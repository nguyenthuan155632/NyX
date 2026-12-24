use super::*;

// ----- damage -------------------------------------------------------------

#[test]
fn damage_tracking() {
    let mut t = term(10, 5);
    assert_eq!(damaged_rows(&t), None, "everything is new");
    t.reset_damage();
    assert_eq!(damaged_rows(&t), Some(vec![0]), "the cursor row");
    feed(&mut t, "\x1b[3;1H");
    assert_eq!(
        damaged_rows(&t),
        Some(vec![0, 2]),
        "old and new cursor rows"
    );
    t.reset_damage();
    feed(&mut t, "x\x1b[5;1Hy\x1b[4;1H");
    assert_eq!(damaged_rows(&t), Some(vec![2, 3, 4]));
    t.reset_damage();
    assert_eq!(damaged_rows(&t), Some(vec![3]));
    // Scrolling damages everything.
    feed(&mut t, "\x1b[5;1H\n");
    assert_eq!(damaged_rows(&t), None);
    t.reset_damage();
    feed(&mut t, "\x1b[2J");
    assert_eq!(damaged_rows(&t), None);
    t.reset_damage();
    t.mark_fully_damaged();
    assert_eq!(damaged_rows(&t), None);
    t.reset_damage();
    t.scroll_display(Scroll::Delta(1));
    assert_eq!(damaged_rows(&t), None);
    t.reset_damage();
    // Scrolled back by 1: screen line y is drawn at viewport row y + 1.
    // The previous cursor row (screen line 4) is below the viewport now.
    feed(&mut t, "\x1b[2;1Hz");
    assert_eq!(damaged_rows(&t), Some(vec![2]));
    t.reset_damage();
    t.resize(12, 5);
    assert_eq!(damaged_rows(&t), None);
    t.reset_damage();
    feed(&mut t, "\x1b]4;1;#000000\x07");
    assert_eq!(damaged_rows(&t), None, "colour changes redraw everything");
}

// ----- synchronized output --------------------------------------------------

#[test]
fn synchronized_output() {
    let mut t = term_with(10, 3, |c| c.sync_timeout = Duration::from_millis(500));
    let now = std::time::Instant::now();
    assert!(!t.sync_pending(now));
    assert_eq!(t.sync_deadline(), None);
    feed(&mut t, "\x1b[?2026h");
    assert!(t.mode().contains(TermMode::SYNC_UPDATE));
    assert_eq!(ask(&mut t, "\x1b[?2026$p"), "\x1b[?2026;1$y");
    let deadline = t.sync_deadline().unwrap();
    assert!(t.sync_pending(deadline - Duration::from_millis(1)));
    feed(&mut t, "text\x1b[?2026l");
    assert_eq!(events(&mut t), vec![Event::SyncEnded]);
    assert!(!t.sync_pending(deadline - Duration::from_millis(1)));
    assert_eq!(t.sync_deadline(), None);
    assert!(!t.mode().contains(TermMode::SYNC_UPDATE));
    assert_eq!(ask(&mut t, "\x1b[?2026$p"), "\x1b[?2026;2$y");
    // Ending again does nothing.
    feed(&mut t, "\x1b[?2026l");
    assert!(events(&mut t).is_empty());

    // Timing out.
    feed(&mut t, "\x1b[?2026h");
    let deadline = t.sync_deadline().unwrap();
    let start = deadline - Duration::from_millis(500);
    assert!(t.sync_pending(start));
    assert!(events(&mut t).is_empty());
    assert!(!t.sync_pending(deadline));
    assert_eq!(events(&mut t), vec![Event::SyncEnded]);
    assert!(!t.mode().contains(TermMode::SYNC_UPDATE));
    assert!(!t.sync_pending(deadline + Duration::from_secs(1)));
    assert!(events(&mut t).is_empty());
    // RIS ends it too.
    feed(&mut t, "\x1b[?2026h\x1bc");
    assert_eq!(t.sync_deadline(), None);
}
