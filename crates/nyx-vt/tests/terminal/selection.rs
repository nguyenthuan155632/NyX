use super::*;

// ----- selection ----------------------------------------------------------

#[test]
fn selection_simple() {
    let mut t = term(20, 3);
    feed(&mut t, "hello world\r\nsecond line");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (0, 4, Side::Right)
        )
        .as_deref(),
        Some("hello")
    );
    // Reversed anchors.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 10, Side::Right),
            (0, 6, Side::Left)
        )
        .as_deref(),
        Some("world")
    );
    // Starting on the right half of a cell excludes it.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 4, Side::Right),
            (1, 5, Side::Left)
        )
        .as_deref(),
        Some(" world\nsecon")
    );
    // A click without movement selects nothing.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 3, Side::Left),
            (0, 3, Side::Left)
        ),
        None
    );
    let r = t.selection_range();
    assert_eq!(r, None);
    select(
        &mut t,
        SelectionKind::Simple,
        (0, 1, Side::Left),
        (1, 2, Side::Right),
    );
    let r = t.selection_range().unwrap();
    assert_eq!(
        (r.start, r.end, r.block),
        (Point::new(0, 1), Point::new(1, 2), false)
    );
    assert!(r.contains(Point::new(0, 19)));
    assert!(!r.contains(Point::new(1, 3)));
    t.clear_selection();
    assert!(!t.has_selection());
    assert_eq!(t.selection_to_string(), None);
}

#[test]
fn selection_semantic() {
    let mut t = term(30, 3);
    feed(&mut t, "foo bar,baz (qux) \u{4e2d}\u{6587}x end");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 5, Side::Left),
            (0, 5, Side::Left)
        )
        .as_deref(),
        Some("bar")
    );
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 9, Side::Left),
            (0, 9, Side::Left)
        )
        .as_deref(),
        Some("baz")
    );
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 14, Side::Left),
            (0, 14, Side::Left)
        )
        .as_deref(),
        Some("qux")
    );
    // Wide chars, clicked on the spacer.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 19, Side::Left),
            (0, 19, Side::Left)
        )
        .as_deref(),
        Some("\u{4e2d}\u{6587}x")
    );
    // Dragging extends by words.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 1, Side::Left),
            (0, 9, Side::Left)
        )
        .as_deref(),
        Some("foo bar,baz")
    );
    // On a separator, just that cell.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 7, Side::Left),
            (0, 7, Side::Left)
        )
        .as_deref(),
        Some(",")
    );

    let mut t = term_with(30, 3, |c| c.word_separators = "".into());
    feed(&mut t, "foo bar,baz (qux)");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 5, Side::Left),
            (0, 5, Side::Left)
        )
        .as_deref(),
        Some("bar,baz")
    );

    // Words continue across a soft wrap.
    let mut t = term(5, 3);
    feed(&mut t, "ab cdefgh ij");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (1, 0, Side::Left),
            (1, 0, Side::Left)
        )
        .as_deref(),
        Some("cdefgh")
    );
}

#[test]
fn selection_lines() {
    let mut t = term(5, 4);
    feed(&mut t, "abc\r\nabcdefgh\r\nxyz");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Lines,
            (0, 1, Side::Left),
            (0, 1, Side::Left)
        )
        .as_deref(),
        Some("abc")
    );
    // A soft-wrapped line is selected whole from either row.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Lines,
            (2, 0, Side::Left),
            (2, 0, Side::Left)
        )
        .as_deref(),
        Some("abcdefgh")
    );
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Lines,
            (1, 4, Side::Left),
            (3, 0, Side::Left)
        )
        .as_deref(),
        Some("abcdefgh\nxyz")
    );
    let r = t.selection_range().unwrap();
    assert_eq!((r.start, r.end), (Point::new(1, 0), Point::new(3, 4)));
}

#[test]
fn selection_block() {
    let mut t = term(5, 3);
    feed(&mut t, "abcde\r\nfghij\r\nklmno");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Block,
            (0, 1, Side::Left),
            (2, 3, Side::Right)
        )
        .as_deref(),
        Some("bcd\nghi\nlmn")
    );
    // Dragged right to left.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Block,
            (2, 3, Side::Right),
            (0, 1, Side::Left)
        )
        .as_deref(),
        Some("bcd\nghi\nlmn")
    );
    let r = t.selection_range().unwrap();
    assert!(r.block);
    assert!(r.contains(Point::new(1, 2)));
    assert!(!r.contains(Point::new(1, 0)));
}

#[test]
fn selection_survives_scrolling() {
    let mut t = term(10, 3);
    feed(&mut t, "aaa\r\nbbb\r\nccc");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (1, 0, Side::Left),
            (1, 2, Side::Right)
        )
        .as_deref(),
        Some("bbb")
    );
    feed(&mut t, "\r\nddd\r\neee");
    assert!(t.has_selection());
    assert_eq!(t.selection_to_string().as_deref(), Some("bbb"));
    let r = t.selection_range().unwrap();
    assert_eq!(r.start, Point::new(-1, 0));
    // Viewing history does not change it either.
    t.scroll_display(Scroll::Top);
    assert_eq!(t.selection_to_string().as_deref(), Some("bbb"));
    t.scroll_display(Scroll::Bottom);
    // Once its lines leave the scrollback it is gone.
    let mut t = term_with(10, 2, |c| c.scrollback = 1);
    feed(&mut t, "aaa\r\nbbb");
    select(
        &mut t,
        SelectionKind::Simple,
        (0, 0, Side::Left),
        (0, 2, Side::Right),
    );
    feed(&mut t, "\r\n");
    assert!(t.has_selection());
    feed(&mut t, "\r\n");
    assert!(!t.has_selection());
}

#[test]
fn selection_cleared_by_writes_over_it() {
    let mut t = term(10, 4);
    feed(&mut t, "aaa\r\nbbb\r\nccc");
    select(
        &mut t,
        SelectionKind::Simple,
        (1, 0, Side::Left),
        (1, 2, Side::Right),
    );
    // Writing elsewhere keeps it.
    feed(&mut t, "\x1b[3;5Hx\x1b[1;1H\x1b[K");
    assert!(t.has_selection());
    // Writing on its line clears it.
    feed(&mut t, "\x1b[2;8Hy");
    assert!(!t.has_selection());
    // So do erases and line edits.
    for edit in [
        "\x1b[2;1H\x1b[K",
        "\x1b[2;1H\x1b[X",
        "\x1b[2;1H\x1b[P",
        "\x1b[2;1H\x1b[@",
        "\x1b[2J",
        "\x1b[1;1H\x1b[M",
        "\x1b[1;1H\x1b[L",
    ] {
        let mut t = term(10, 4);
        feed(&mut t, "aaa\r\nbbb\r\nccc");
        select(
            &mut t,
            SelectionKind::Simple,
            (1, 0, Side::Left),
            (1, 2, Side::Right),
        );
        feed(&mut t, edit);
        assert!(!t.has_selection(), "{edit:?} keeps the selection");
    }
    // Resizing clears it.
    let mut t = term(10, 4);
    feed(&mut t, "aaa");
    select(
        &mut t,
        SelectionKind::Simple,
        (0, 0, Side::Left),
        (0, 2, Side::Right),
    );
    t.resize(12, 4);
    assert!(!t.has_selection());
}

#[test]
fn selection_text_rules() {
    // Soft wraps joined, hard newlines kept.
    let mut t = term(5, 4);
    feed(&mut t, "abcdefgh\r\nij");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (2, 4, Side::Right)
        )
        .as_deref(),
        Some("abcdefgh\nij")
    );
    // Trailing spaces trimmed on hard lines, kept inside text.
    let mut t = term(10, 3);
    feed(&mut t, "a  b   \r\nc");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (1, 9, Side::Right)
        )
        .as_deref(),
        Some("a  b\nc")
    );
    // A soft-wrapped row ending in spaces keeps them (they are text).
    let mut t = term(4, 3);
    feed(&mut t, "ab  cd");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (1, 3, Side::Right)
        )
        .as_deref(),
        Some("ab  cd")
    );
    // Wide chars once, combining marks kept.
    let mut t = term(10, 2);
    feed(&mut t, "\u{4e2d}\u{6587}e\u{301}!");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (0, 9, Side::Right)
        )
        .as_deref(),
        Some("\u{4e2d}\u{6587}e\u{301}!")
    );
    // A wide char wrapped to the next row leaves no space behind.
    let mut t = term(5, 2);
    feed(&mut t, "abcd\u{4e2d}");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (1, 4, Side::Right)
        )
        .as_deref(),
        Some("abcd\u{4e2d}")
    );
    // Tabs come back as tabs.
    let mut t = term(20, 2);
    feed(&mut t, "a\tb\t\tc");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (0, 19, Side::Right)
        )
        .as_deref(),
        Some("a\tb\t\tc")
    );
    // Blank lines between text stay.
    let mut t = term(5, 4);
    feed(&mut t, "a\r\n\r\n\r\nb");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (3, 4, Side::Right)
        )
        .as_deref(),
        Some("a\n\n\nb")
    );
    // Selection reaching into history.
    let mut t = term(5, 2);
    feed(&mut t, "1\r\n2\r\n3\r\n4");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Lines,
            (-2, 0, Side::Left),
            (1, 0, Side::Left)
        )
        .as_deref(),
        Some("1\n2\n3\n4")
    );
}

// ----- links --------------------------------------------------------------

#[test]
fn url_detection() {
    let mut t = term(60, 4);
    feed(
        &mut t,
        "see https://example.com/path. or (http://e.org/a_(b)) ok",
    );
    let l = t.link_at(Point::new(0, 10)).unwrap();
    assert_eq!(l.uri, "https://example.com/path");
    assert_eq!(
        (l.start, l.end, l.explicit),
        (Point::new(0, 4), Point::new(0, 27), false)
    );
    // The first and last character of the URL count, the trimmed dot not.
    assert!(t.link_at(Point::new(0, 4)).is_some());
    assert!(t.link_at(Point::new(0, 27)).is_some());
    assert!(t.link_at(Point::new(0, 28)).is_none());
    assert!(t.link_at(Point::new(0, 3)).is_none());
    let l = t.link_at(Point::new(0, 40)).unwrap();
    assert_eq!(l.uri, "http://e.org/a_(b)");
    assert_eq!(l.end, Point::new(0, 51));
    assert!(t.link_at(Point::new(0, 52)).is_none());
    // A scheme alone is not a link; neither is one glued to a word.
    feed(&mut t, "\r\nhttps:// xhttps://a.b mailto:me@x.y");
    assert!(t.link_at(Point::new(1, 2)).is_none());
    assert!(t.link_at(Point::new(1, 14)).is_none());
    assert_eq!(t.link_at(Point::new(1, 26)).unwrap().uri, "mailto:me@x.y");
    // Quotes and angle brackets end a URL.
    feed(&mut t, "\r\n<https://a.b/c>, \"http://q.r/s\"");
    assert_eq!(t.link_at(Point::new(2, 5)).unwrap().uri, "https://a.b/c");
    assert_eq!(t.link_at(Point::new(2, 22)).unwrap().uri, "http://q.r/s");
    // Out of range points.
    assert!(t.link_at(Point::new(100, 0)).is_none());
    assert!(t.link_at(Point::new(-100, 0)).is_none());
    assert!(t.link_at(Point::new(0, 1000)).is_none());
}

#[test]
fn url_across_soft_wrap() {
    let mut t = term(20, 4);
    feed(&mut t, "xx https://example.com/abcdefghij end");
    assert!(t.row(0).unwrap().is_wrapped());
    let l = t.link_at(Point::new(1, 5)).unwrap();
    assert_eq!(l.uri, "https://example.com/abcdefghij");
    assert_eq!((l.start, l.end), (Point::new(0, 3), Point::new(1, 12)));
    assert_eq!(t.link_at(Point::new(0, 3)).unwrap(), l);
    // A hard line break ends it.
    let mut t = term(20, 4);
    feed(&mut t, "xx https://example.co\r\nm/abc");
    assert_eq!(
        t.link_at(Point::new(0, 5)).unwrap().uri,
        "https://example.co"
    );
    assert!(t.link_at(Point::new(1, 1)).is_none());
}

#[test]
fn explicit_hyperlinks_found() {
    let mut t = term(10, 3);
    feed(&mut t, "a\x1b]8;;http://x.y/\x07click here\x1b]8;;\x07 b");
    let l = t.link_at(Point::new(0, 3)).unwrap();
    assert_eq!(l.uri, "http://x.y/");
    assert!(l.explicit);
    assert_eq!((l.start, l.end), (Point::new(0, 1), Point::new(1, 0)));
    assert_eq!(t.link_at(Point::new(1, 0)).unwrap(), l);
    assert!(t.link_at(Point::new(0, 0)).is_none());
    assert!(t.link_at(Point::new(1, 2)).is_none());
    // Explicit links win over URLs in their text.
    let mut t = term(40, 2);
    feed(
        &mut t,
        "\x1b]8;;http://real/\x07https://shown.example\x1b]8;;\x07",
    );
    assert_eq!(t.link_at(Point::new(0, 5)).unwrap().uri, "http://real/");
    // Two adjacent links with different targets are separate.
    let mut t = term(20, 2);
    feed(&mut t, "\x1b]8;;a:1\x07aa\x1b]8;;a:2\x07bb\x1b]8;;\x07");
    let l = t.link_at(Point::new(0, 1)).unwrap();
    assert_eq!((l.uri.as_str(), l.end), ("a:1", Point::new(0, 1)));
    let l = t.link_at(Point::new(0, 2)).unwrap();
    assert_eq!((l.uri.as_str(), l.start), ("a:2", Point::new(0, 2)));
}

// ----- selection and links ----------------------------------------------------

#[test]
fn selection_across_a_soft_wrap_has_no_newline() {
    let mut t = term(10, 4);
    feed(&mut t, "0123456789abcde\r\n");
    t.start_selection(SelectionKind::Simple, Point::new(0, 0), Side::Left);
    t.update_selection(Point::new(1, 9), Side::Right);
    assert_eq!(t.selection_to_string().unwrap(), "0123456789abcde");
    // A row filled exactly, then CRLF, is a hard line end.
    let mut t = term(10, 4);
    feed(&mut t, "0123456789\r\nabc");
    t.start_selection(SelectionKind::Simple, Point::new(0, 0), Side::Left);
    t.update_selection(Point::new(1, 9), Side::Right);
    assert_eq!(t.selection_to_string().unwrap(), "0123456789\nabc");
}

#[test]
fn selection_follows_its_text_into_scrollback() {
    let mut t = term(10, 3);
    feed(&mut t, "hello\r\nworld\r\n");
    t.start_selection(SelectionKind::Simple, Point::new(0, 0), Side::Left);
    t.update_selection(Point::new(0, 4), Side::Right);
    feed(&mut t, "x\r\ny\r\nz\r\n");
    assert_eq!(t.selection_to_string().as_deref(), Some("hello"));
}

#[test]
fn detected_urls_keep_query_and_balanced_parens() {
    let mut t = term(40, 3);
    feed(&mut t, "see https://example.com/a?b=c&d=e now");
    let l = t.link_at(Point::new(0, 10)).unwrap();
    assert_eq!(l.uri, "https://example.com/a?b=c&d=e");
    // A markdown link: the closing paren of the link is not part of it.
    let mut t = term(60, 3);
    feed(&mut t, "[docs](https://en.wikipedia.org/wiki/Foo_(bar)).");
    let l = t.link_at(Point::new(0, 10)).unwrap();
    assert_eq!(l.uri, "https://en.wikipedia.org/wiki/Foo_(bar)");
}
