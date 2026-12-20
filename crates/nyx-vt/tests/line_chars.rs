//! The text of a logical line around a cell, as links and paths read it.
use nyx_vt::{Config, Point, Terminal};

fn text_at(term: &Terminal, p: Point) -> (String, usize, Vec<Point>) {
    let (chars, at) = term.line_chars(p).expect("line");
    (chars.iter().map(|c| c.0).collect(), at, chars.iter().map(|c| c.1).collect())
}

#[test]
fn wide_characters_map_both_halves_to_the_character() {
    let mut t = Terminal::new(20, 4, Config::default());
    t.advance("ab日本/x.rs".as_bytes());
    // 日 is cells 2-3, 本 cells 4-5, '/' cell 6.
    let (s, at, _) = text_at(&t, Point::new(0, 3));
    assert!(s.starts_with("ab日本/x.rs"));
    assert_eq!(at, 2, "second half of 日");
    let (_, at, _) = text_at(&t, Point::new(0, 6));
    assert_eq!(at, 4, "the slash after the two wide characters");
}

#[test]
fn a_line_wrapped_over_three_rows_is_read_whole() {
    let mut t = Terminal::new(5, 6, Config::default());
    t.advance(b"/aaaa/bbbbb/c.rs");
    let (s, at, points) = text_at(&t, Point::new(2, 1));
    assert_eq!(&s[..16], "/aaaa/bbbbb/c.rs");
    assert_eq!(at, 11);
    assert_eq!(points[15], Point::new(3, 0));
}

/// `café.txt` written decomposed, as names from HFS+ volumes, Finder and
/// many macOS tools come: the mark follows its letter, in the same cell.
#[test]
fn combining_marks_are_part_of_the_text() {
    let mut t = Terminal::new(20, 4, Config::default());
    t.advance("cafe\u{301}.txt x".as_bytes());
    let (s, at, points) = text_at(&t, Point::new(0, 4));
    assert!(s.starts_with("cafe\u{301}.txt x"), "{s:?}");
    assert_eq!(at, 5, "the dot, after the mark");
    assert_eq!((points[3], points[4], points[5]), (Point::new(0, 3), Point::new(0, 3), Point::new(0, 4)));
    let (_, at, _) = text_at(&t, Point::new(0, 3));
    assert_eq!(at, 3, "the letter, not its mark");
}

#[test]
fn rows_in_the_scrollback_while_scrolled() {
    let mut t = Terminal::new(10, 3, Config::default());
    t.advance(b"src/a.rs\r\n1\r\n2\r\n3\r\n4");
    // `src/a.rs` is now in the scrollback, two rows above the screen.
    let (s, at, _) = text_at(&t, Point::new(-2, 2));
    assert!(s.starts_with("src/a.rs"), "{s:?}");
    assert_eq!(at, 2);
}
