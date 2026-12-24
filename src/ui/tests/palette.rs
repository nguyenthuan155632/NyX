//! The file finder and the command history.

use super::*;

/// Every label of the finder stays inside its panel, at any width and
/// scale: the footer's count, the root, the rows, the header.
#[test]
fn finder_labels_stay_in_the_panel() {
    let (t, status) = (tabs(1), StatusInfo::default());
    let mut bad = Vec::new();
    for scale in [1.0f32, 2.0, 3.0] {
        for w in (400..=2400).step_by(100) {
            let w = w as f32 * scale / 2.0;
            for text in [false, true] {
                let mut f = if text { text_view("needle", 3, 0, 0) } else { finder_view("ab", items(3), 0, 0) };
                f.found = 5000;
                f.files = 12_345;
                f.found_capped = true;
                f.searching = true;
                f.scanning = true;
                f.total = 412_345;
                f.matched = 412_345;
                f.root = "~/src/some/very/long/project/path/that/goes/on".into();
                let mut st = state(w, 1400.0 * scale / 2.0, &t, &status);
                st.scale = scale;
                st.finder = Some(&f);
                let l = build(&st, &mut Fake);
                let panel = rect_of(&l, Hit::Finder);
                let mut fake = Fake;
                for lb in labels(&l.over) {
                    if lb.y < panel.y || lb.y > panel.y + panel.h {
                        continue;
                    }
                    let width = fake.text_width(&lb.text, lb.font, lb.size).min(lb.max_width.unwrap_or(f32::INFINITY));
                    if lb.x < panel.x - 0.5 || lb.x + width > panel.x + panel.w + 0.5 {
                        bad.push(format!("scale {scale} width {w} text {text}: {:?} at {:.0}..{:.0}", lb.text, lb.x, lb.x + width));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} labels outside the panel, e.g.\n{}", bad.len(), bad[..bad.len().min(8)].join("\n"));
}

fn history_view(n: usize, selected: usize) -> HistoryView {
    let ages = ["now", "5m", "3h", "2d", "12 Dec", "29 Feb 2024"];
    HistoryView {
        query: "git st".into(),
        source: "~/.config/some/long/place/for/the/history/.zsh_history".into(),
        items: (0..n)
            .map(|i| {
                let long = "git status --short && cargo test --workspace -- --nocapture ↵ echo done".repeat(1 + i % 2);
                let command = if i % 3 == 0 { "git status".to_string() } else { long };
                HistoryItem { hits: vec![0, 1, 2, 4, 5], command, age: ages[i % ages.len()].to_string() }
            })
            .collect(),
        first: 0,
        selected,
        matched: 12_345,
        total: 1_234_567,
        loading: false,
        note: None,
    }
}

/// Every label of the history palette stays inside its panel, at any
/// width and scale: the commands, their ages, the footer.
#[test]
fn history_labels_stay_in_the_panel() {
    let (t, status) = (tabs(1), StatusInfo::default());
    let mut bad = Vec::new();
    for scale in [1.0f32, 2.0, 3.0] {
        for w in (400..=2400).step_by(100) {
            let w = w as f32 * scale / 2.0;
            for case in 0..3 {
                let mut h = history_view(if case == 2 { 0 } else { 6 }, 1);
                if case == 1 {
                    h.query.clear();
                }
                if case == 2 {
                    h.note = Some("No history at ~/.local/share/fish/fish_history".into());
                }
                let mut st = state(w, 1400.0 * scale / 2.0, &t, &status);
                st.scale = scale;
                st.history = Some(&h);
                let l = build(&st, &mut Fake);
                let panel = rect_of(&l, Hit::History);
                let mut fake = Fake;
                for lb in labels(&l.over) {
                    if lb.y < panel.y || lb.y > panel.y + panel.h {
                        continue;
                    }
                    let width = fake.text_width(&lb.text, lb.font, lb.size).min(lb.max_width.unwrap_or(f32::INFINITY));
                    if lb.x < panel.x - 0.5 || lb.x + width > panel.x + panel.w + 0.5 {
                        bad.push(format!("scale {scale} width {w} case {case}: {:?} at {:.0}..{:.0}", lb.text, lb.x, lb.x + width));
                    }
                }
                if case == 0 {
                    // Rows are hit where they are drawn, and long
                    // commands end in an ellipsis.
                    let (x, y) = center(rect_of(&l, Hit::HistoryItem(1)));
                    assert_eq!(l.hit(x, y), Hit::HistoryItem(1));
                    assert!(labels(&l.over).iter().any(|lb| lb.text.ends_with('…')), "scale {scale} width {w}");
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} labels outside the panel, e.g.\n{}", bad.len(), bad[..bad.len().min(8)].join("\n"));
}

#[test]
fn history_counts() {
    let mut h = history_view(1, 0);
    assert_eq!(history_count(&h), "12,345 of 1,234,567 commands");
    h.query.clear();
    assert_eq!(history_count(&h), "1,234,567 commands");
    h.total = 1;
    assert_eq!(history_count(&h), "1 command");
    h.loading = true;
    assert_eq!(history_count(&h), "reading…");
}

#[test]
fn finder_rows_fit_short_windows() {
    assert_eq!(finder_rows(1400.0, 2.0), FINDER_ROWS);
    let short = finder_rows(700.0, 2.0);
    assert!((1..FINDER_ROWS).contains(&short));
    assert_eq!(finder_rows(10.0, 2.0), 1);
    // The panel shows exactly that many rows.
    let (t, status) = (tabs(1), StatusInfo::default());
    let f = finder_view("", items(10), 0, 0);
    let mut st = state(1600.0, 700.0, &t, &status);
    st.finder = Some(&f);
    let l = build(&st, &mut Fake);
    let n = l.hits.iter().filter(|(_, h)| matches!(h, Hit::FinderItem(_))).count();
    assert_eq!(n, short);
    let panel = rect_of(&l, Hit::Finder);
    assert!(panel.y + panel.h <= content_rect(1600.0, 700.0, 2.0).y + content_rect(1600.0, 700.0, 2.0).h);
}

#[test]
fn hits_finder_items() {
    let (t, status) = (tabs(1), StatusInfo::default());
    let f = finder_view("fi", items(FINDER_ROWS), 2, 3);
    let mut st = state(2000.0, 1400.0, &t, &status);
    st.finder = Some(&f);
    let l = build(&st, &mut Fake);
    for i in 2..2 + FINDER_ROWS {
        let (x, y) = center(rect_of(&l, Hit::FinderItem(i)));
        assert_eq!(l.hit(x, y), Hit::FinderItem(i));
    }
    assert!(
        !l.hits.iter().any(|(_, h)| *h == Hit::FinderItem(1) || *h == Hit::FinderItem(2 + FINDER_ROWS))
    );
    let panel = rect_of(&l, Hit::Finder);
    assert_eq!(l.hit(panel.x + 4.0, panel.y + 4.0), Hit::Finder);
}

#[test]
fn finder_shows_names_dirs_root_and_count() {
    let (t, status) = (tabs(1), StatusInfo::default());
    let f = finder_view("f", items(2), 0, 0);
    let mut st = state(2000.0, 1400.0, &t, &status);
    st.finder = Some(&f);
    let l = build(&st, &mut Fake);
    let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
    // file0.rs with bytes 0, 1 and 4 matched is four runs.
    assert!(texts.contains(&"fi") && texts.contains(&"le") && texts.contains(&"0") && texts.contains(&".rs"), "{texts:?}");
    assert!(texts.contains(&"."), "{texts:?}");
    assert!(texts.contains(&"file1.rs") && texts.contains(&"s") && texts.contains(&"rc/ui"), "{texts:?}");
    assert!(texts.contains(&"~/src/nyx") && texts.contains(&"2 / 40,312"), "{texts:?}");
    // The runs of a name sit side by side.
    let runs: Vec<&Label> = labels(&l.over).into_iter().filter(|lb| ["fi", "le", "0", ".rs"].contains(&lb.text.as_str())).collect();
    assert_eq!(runs.len(), 4);
    assert!(runs.windows(2).all(|w| w[0].x < w[1].x && w[0].y == w[1].y));
    // Still listing, and the empty states.
    for (scanning, total, text) in [(true, 0, "Looking for files…"), (false, 0, "No files here"), (true, 12, "No matching files")] {
        let mut f = finder_view("", Vec::new(), 0, 0);
        f.matched = 0;
        f.scanning = scanning;
        f.total = total;
        let mut st = state(2000.0, 1400.0, &t, &status);
        st.finder = Some(&f);
        let l = build(&st, &mut Fake);
        let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
        assert!(texts.contains(&text), "{texts:?}");
        assert_eq!(texts.iter().any(|t| t.ends_with("scanning…")), scanning, "{texts:?}");
    }
}

#[test]
fn finder_text_mode_rows_tabs_and_toggles() {
    let (t, status) = (tabs(1), StatusInfo::default());
    let mut f = text_view("needle", FINDER_ROWS, 2, 3);
    f.options = [true, false, true];
    let mut st = state(2000.0, 1400.0, &t, &status);
    st.finder = Some(&f);
    let l = build(&st, &mut Fake);
    let all = labels(&l.over);
    let texts: Vec<&str> = all.iter().map(|lb| lb.text.as_str()).collect();
    // Path, line number, the line in runs with the matches lit.
    assert!(texts.contains(&"src/file2.rs") && texts.contains(&"27"), "{texts:?}");
    for run in ["let ", "needle", " = find(", ");"] {
        assert!(texts.contains(&run), "{run} {texts:?}");
    }
    let row = rect_of(&l, Hit::FinderItem(2));
    let lit: Vec<&&Label> = all.iter().filter(|lb| lb.text == "needle" && row.contains(lb.x + 1.0, lb.y)).collect();
    assert_eq!(lit.len(), 2);
    assert!(lit.iter().all(|lb| lb.color == MINT));
    let plain = all.iter().find(|lb| lb.text == "let " && row.contains(lb.x + 1.0, lb.y)).unwrap();
    assert!(plain.color != MINT && plain.x < lit[0].x && lit[0].x < lit[1].x);
    // Rows hit like file rows.
    for i in 2..2 + FINDER_ROWS {
        let (x, y) = center(rect_of(&l, Hit::FinderItem(i)));
        assert_eq!(l.hit(x, y), Hit::FinderItem(i));
    }
    // Footer: counts. Header: both tabs and the three toggles, inside
    // the panel and clickable; the on ones lit.
    assert!(texts.contains(&"1,204 matches in 31 files"), "{texts:?}");
    assert!(texts.contains(&"Files") && texts.contains(&"Text"));
    let panel = rect_of(&l, Hit::Finder);
    for h in [Hit::FinderMode(false), Hit::FinderMode(true), Hit::FinderOption(0), Hit::FinderOption(1), Hit::FinderOption(2)] {
        let r = rect_of(&l, h);
        assert!(r.x >= panel.x && r.x + r.w <= panel.x + panel.w, "{h:?}");
        let (x, y) = center(r);
        assert_eq!(l.hit(x, y), h);
    }
    let color = |text: &str| all.iter().find(|lb| lb.text == text).unwrap().color;
    assert_eq!(color("Aa"), MINT);
    assert_eq!(color(".*"), MINT);
    assert_ne!(color("ab"), MINT);
    assert_eq!(color("Text"), BRIGHT);
    assert_eq!(color("Files"), MUTED);
    // Files mode: the tabs, no toggles.
    let files = finder_view("x", items(2), 0, 0);
    st.finder = Some(&files);
    let l = build(&st, &mut Fake);
    assert!(l.hits.iter().any(|(_, h)| *h == Hit::FinderMode(true)));
    assert!(!l.hits.iter().any(|(_, h)| matches!(h, Hit::FinderOption(_))));
}

#[test]
fn finder_text_mode_footer_and_empty_states() {
    let (t, status) = (tabs(1), StatusInfo::default());
    let texts_of = |f: &FinderView| -> Vec<String> {
        let mut st = state(2000.0, 1400.0, &t, &status);
        st.finder = Some(f);
        let l = build(&st, &mut Fake);
        labels(&l.over).into_iter().map(|lb| lb.text.clone()).collect()
    };
    let mut f = text_view("needle", 3, 0, 0);
    f.found = 5000;
    f.files = 312;
    f.found_capped = true;
    assert!(texts_of(&f).contains(&"5,000+ matches in 312 files".into()));
    f.found_capped = false;
    f.found = 1;
    f.files = 1;
    f.searching = true;
    assert!(texts_of(&f).contains(&"1 match in 1 file · searching…".into()));
    // Empty states.
    for (query, searching, text) in [("n", false, "Type two characters or more to search the files"), ("needle", true, "Searching…"), ("needle", false, "No matches")] {
        let mut f = text_view(query, 0, 0, 0);
        f.found = 0;
        f.files = 0;
        f.searching = searching;
        assert!(texts_of(&f).contains(&text.into()), "{text}");
    }
    // A bad pattern: its error, in red, instead of counts.
    let mut f = text_view("(", 0, 0, 0);
    f.error = Some("unclosed group".into());
    let mut st = state(2000.0, 1400.0, &t, &status);
    st.finder = Some(&f);
    let l = build(&st, &mut Fake);
    let err = labels(&l.over).into_iter().find(|lb| lb.text == "unclosed group").expect("error shown");
    assert_eq!(err.color, RED);
    assert!(!labels(&l.over).iter().any(|lb| lb.text.contains("matches")));
}

#[test]
fn recent_files_are_marked() {
    let (t, status) = (tabs(1), StatusInfo::default());
    let mut list = items(3);
    list[0].recent = true;
    let f = finder_view("", list, 0, 0);
    let mut st = state(2000.0, 1400.0, &t, &status);
    st.finder = Some(&f);
    let l = build(&st, &mut Fake);
    let marks: Vec<&Label> = labels(&l.over).into_iter().filter(|lb| lb.text == "recent").collect();
    assert_eq!(marks.len(), 1);
    let row = rect_of(&l, Hit::FinderItem(0));
    assert!(row.contains(marks[0].x, marks[0].y));
}

#[test]
fn thousands_separators() {
    assert_eq!(thousands(0), "0");
    assert_eq!(thousands(999), "999");
    assert_eq!(thousands(1000), "1,000");
    assert_eq!(thousands(40312), "40,312");
    assert_eq!(thousands(1234567), "1,234,567");
}
