//! The title bar: chips, tabs and the rename field.

use super::*;

/// `Fake`, counting the characters it is given.
struct Counting(usize);

impl Measure for Counting {
    fn text_width(&mut self, text: &str, font: Font, size: f32) -> f32 {
        self.0 += text.len();
        Fake.text_width(text, font, size)
    }
}

#[test]
fn a_field_measures_little_of_a_long_text() {
    // What is shown of `text` in a field 100 wide, where characters are
    // 6 wide, and how much was measured for it.
    let shown = |text: &str, caret: usize| {
        let mut m = Counting(0);
        let mut ui = Ui { s: 1.0, hair: 1.0, hover: Hit::None, m: &mut m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
        let edit = TabEdit { text: text.into(), caret, selected: true, preedit: None };
        tab_field(&mut ui, &edit, Rect::new(0.0, 0.0, 100.0, 28.0), 10.0);
        let caret = ui.caret.unwrap();
        let label = ui.under.iter().find_map(|p| if let Prim::Label(l) = p { Some(l.text.to_string()) } else { None }).unwrap();
        (label, caret.x, m.0)
    };
    assert_eq!((shown("abc", 3).0, shown("abc", 3).1), ("abc".into(), 5.0 + 18.0));
    // 88 of room: 14 characters before the caret.
    let long = format!("https://a.test/{}end", "é".repeat(50_000));
    let (text, x, measured) = shown(&long, long.len());
    assert_eq!((text, x), (format!("{}end", "é".repeat(11)), 5.0 + 84.0));
    assert!(measured < 40_000, "{measured}");
    let (text, x, measured) = shown(&long, 0);
    assert!(text.starts_with("https://a.test/") && text.chars().count() <= FIELD_CHARS && x == 5.0);
    assert!(measured < 40_000, "{measured}");
}

/// The ⇧⌘H chip sits left of ⌘P, and goes before any tab is narrowed.
#[test]
fn history_chip_shows_while_the_tabs_fit() {
    let (t, status) = (tabs(3), StatusInfo::default());
    let l = build(&state(2000.0, 1200.0, &t, &status), &mut Fake);
    let (hist, finder) = (rect_of(&l, Hit::HistoryButton), rect_of(&l, Hit::FinderButton));
    assert!(hist.x + hist.w <= finder.x);
    let (x, y) = center(hist);
    assert_eq!(l.hit(x, y), Hit::HistoryButton);
    let wide: Vec<Rect> = (0..3).map(|i| rect_of(&l, Hit::Tab(i))).collect();
    // Narrower windows: the chip is there only while the tabs are whole.
    for w in (400..2000).step_by(20) {
        let l = build(&state(w as f32, 1200.0, &t, &status), &mut Fake);
        if l.hits.iter().any(|(_, h)| *h == Hit::HistoryButton) {
            for (i, r) in wide.iter().enumerate() {
                assert_eq!(rect_of(&l, Hit::Tab(i)).w, r.w, "width {w}");
            }
        } else {
            assert!(l.hits.iter().any(|(_, h)| *h == Hit::FinderButton) || w < 880, "width {w}");
        }
    }
}

/// The Git chip sits left of ⇧⌘H, and goes before it: it shows only while
/// the tabs are whole beside it, ⇧⌘H outlasts it and ⌘P outlasts both.
#[test]
fn git_chip_goes_before_the_history_chip() {
    let (t, status) = (tabs(3), StatusInfo::default());
    let l = build(&state(2400.0, 1200.0, &t, &status), &mut Fake);
    let (git, hist) = (rect_of(&l, Hit::GitButton), rect_of(&l, Hit::HistoryButton));
    assert!(git.x + git.w <= hist.x);
    let (x, y) = center(git);
    assert_eq!(l.hit(x, y), Hit::GitButton);
    let wide: Vec<Rect> = (0..3).map(|i| rect_of(&l, Hit::Tab(i))).collect();
    let has = |l: &Layout, hit: Hit| l.hits.iter().any(|(_, h)| *h == hit);
    let (mut saw_hist_alone, mut saw_finder_alone) = (false, false);
    for w in (400..2400).step_by(10) {
        let l = build(&state(w as f32, 1200.0, &t, &status), &mut Fake);
        if has(&l, Hit::GitButton) {
            assert!(has(&l, Hit::HistoryButton), "width {w}");
            for (i, r) in wide.iter().enumerate() {
                assert_eq!(rect_of(&l, Hit::Tab(i)).w, r.w, "width {w}");
            }
        }
        if has(&l, Hit::HistoryButton) {
            assert!(has(&l, Hit::FinderButton), "width {w}");
        }
        saw_hist_alone |= has(&l, Hit::HistoryButton) && !has(&l, Hit::GitButton);
        saw_finder_alone |= has(&l, Hit::FinderButton) && !has(&l, Hit::HistoryButton);
    }
    assert!(saw_hist_alone && saw_finder_alone, "each chip goes at its own width");
    // Lit while the panel is open.
    let v = git::GitView { width: 1280.0, docked: 1280.0, ..git::GitView::default() };
    let mut st = state(3200.0, 1200.0, &t, &status);
    let closed = build(&st, &mut Fake);
    st.git = Some(&v);
    let open = build(&st, &mut Fake);
    let fill = |l: &Layout| {
        let r = rect_of(l, Hit::GitButton);
        l.under.iter().find_map(|p| if let Prim::Quad(q) = p && q.rect == r { Some(q.fill) } else { None }).unwrap()
    };
    assert_eq!(fill(&open), mint(0.16));
    assert_eq!(fill(&closed), white(0.08));
}

/// The Web and Pilot chips look as the Git chip does and sit left of it, and the
/// Pilot chip goes first. The phone is beside the menu, whose button is the last of
/// all to go: both are there in the smallest window.
#[test]
fn the_pilot_chip_goes_first_and_the_phone_and_the_menu_last() {
    let (t, status) = (tabs(3), StatusInfo::default());
    let order = [
        Hit::MenuButton,
        Hit::PhoneButton,
        Hit::GlassButton,
        Hit::SplitButton,
        Hit::WatermarkButton,
        Hit::FinderButton,
        Hit::HistoryButton,
        Hit::GitButton,
        Hit::WebButton,
        Hit::PilotToggle,
    ];
    let mut seen = std::collections::BTreeSet::new();
    for scale in [1.0, 2.0] {
        for w in 200..1400 {
            let mut st = state(w as f32 * scale, 600.0 * scale, &t, &status);
            st.scale = scale;
            let l = build(&st, &mut Fake);
            let has = |hit| l.hits.iter().any(|(_, h)| *h == hit);
            let shown = order.iter().take_while(|&&h| has(h)).count();
            assert_eq!(order.iter().filter(|&&h| has(h)).count(), shown, "{w}: one goes before those after it");
            assert!(shown > 1 || w < 360, "{w}: no menu, or no phone");
            for pair in order[..shown].windows(2) {
                let (a, b) = (rect_of(&l, pair[1]), rect_of(&l, pair[0]));
                assert!(a.x + a.w <= b.x && b.x + b.w <= st.width, "{w}: {pair:?}");
            }
            seen.insert(shown);
        }
    }
    assert!((1..=10).all(|n| seen.contains(&n)), "each at its own width: {seen:?}");
    let mut st = state(3200.0, 1200.0, &t, &status);
    let look = |st: &UiState, hit| {
        let l = build(st, &mut Fake);
        let r = rect_of(&l, hit);
        l.under.iter().find_map(|p| if let Prim::Quad(q) = p && q.rect == r { Some(q.fill) } else { None }).unwrap()
    };
    assert_eq!(look(&st, Hit::WebButton), look(&st, Hit::GitButton));
    st.web = Some(true);
    assert_eq!(look(&st, Hit::WebButton), mint(0.16));
    // Lit while Pilot is open in this window.
    assert_eq!(look(&st, Hit::PilotToggle), white(0.08));
    let pilot = pilotbar::PilotView::default();
    st.pilot = Some(&pilot);
    assert_eq!(look(&st, Hit::PilotToggle), mint(0.16));
    let phone = Default::default();
    st.phone = Some(&phone);
    assert_eq!(look(&st, Hit::PhoneButton), white(0.08));
    let l = build(&st, &mut Fake);
    let texts: Vec<&str> = labels(&l.under).iter().map(|l| l.text.as_str()).collect();
    for words in [["Pilot", "⇧⌘P"], ["Web", "⇧⌘L"], ["Git", "⇧⌘G"], ["History", "⇧⌘H"], ["Files", "⌘P"]] {
        assert!(texts.windows(2).any(|w| w == words), "{words:?}");
    }
}

/// The chips' words go before any of the chips does, all at once, and take
/// no room from the tabs; the keys stay with each chip, and a letter that tells
/// two of them apart. Only the last chip can be without it.
#[test]
fn the_words_of_the_chips_go_before_the_chips() {
    let (t, status) = (tabs(3), StatusInfo::default());
    let chips = [
        ("Files", "⌘P", Hit::FinderButton),
        ("History", "⇧⌘H", Hit::HistoryButton),
        ("Git", "⇧⌘G", Hit::GitButton),
        ("Web", "⇧⌘L", Hit::WebButton),
        ("Pilot", "⇧⌘P", Hit::PilotToggle),
    ];
    let short = |word: &'static str| &word[..1];
    let wide = build(&state(3200.0, 1200.0, &t, &status), &mut Fake);
    let (mut seen, mut alone) = (std::collections::BTreeSet::new(), false);
    for w in (400..3200).step_by(4) {
        let l = build(&state(w as f32, 1200.0, &t, &status), &mut Fake);
        let texts: Vec<&str> = labels(&l.under).iter().map(|l| l.text.as_str()).collect();
        let words = chips.iter().filter(|c| texts.contains(&c.0)).count();
        let shown = chips.iter().filter(|c| l.hits.iter().any(|(_, h)| *h == c.2)).count();
        for (_, keys, hit) in chips {
            assert_eq!(texts.contains(&keys), l.hits.iter().any(|(_, h)| *h == hit), "{w}: {keys}");
        }
        assert!(words == 0 || (words, shown) == (5, 5), "{w}: {words} words on {shown} chips");
        let letters = chips.iter().filter(|c| texts.windows(2).any(|t| t == [short(c.0), c.1])).count();
        assert!(words > 0 || letters == shown || (letters, shown) == (0, 1), "{w}: {letters} letters on {shown} chips");
        alone |= (words, letters, shown) == (0, 0, 1);
        if words > 0 {
            for i in 0..3 {
                assert_eq!(rect_of(&l, Hit::Tab(i)).w, rect_of(&wide, Hit::Tab(i)).w, "{w}");
            }
        }
        seen.insert((words, shown));
    }
    assert!(seen.contains(&(5, 5)) && seen.contains(&(0, 5)) && alone, "{seen:?}");
    let first: std::collections::BTreeSet<&str> = chips.iter().map(|c| short(c.0)).chain(["R"]).collect();
    assert_eq!(first.len(), 6, "no two are alike");
}

/// The Review chip is there while the repository has reviews, left of the
/// other chips. It comes without moving a tab or a button: in a narrow
/// window the last of the others goes for it, which is that of Pilot first and
/// at last that of the files, and never that of the browser workers.
#[test]
fn the_review_chip_moves_nothing() {
    let run = crate::swarm::RunView::sample(1, "checkout-suite", &[("login", crate::swarm::Stands::Running)]);
    let workers = WorkersView { counts: run.counts, paused: false, list: None };
    for workers in [None, Some(&workers)] {
        review_chip_moves_nothing(workers);
    }
}

fn review_chip_moves_nothing(workers: Option<&WorkersView>) {
    let (t, status) = (tabs(3), StatusInfo::default());
    let mut kept = vec![Hit::MenuButton, Hit::PhoneButton, Hit::GlassButton, Hit::SplitButton, Hit::WatermarkButton];
    kept.extend(workers.map(|_| Hit::SwarmButton));
    let others = [Hit::FinderButton, Hit::HistoryButton, Hit::GitButton, Hit::WebButton, Hit::PilotToggle];
    let mut seen = std::collections::BTreeSet::new();
    for w in (400..3200).step_by(4) {
        let mut st = state(w as f32, 1200.0, &t, &status);
        st.workers = workers;
        let without = build(&st, &mut Fake);
        assert!(without.hits.iter().all(|(_, h)| *h != Hit::ReviewButton));
        st.review = Some(12);
        let with = build(&st, &mut Fake);
        let at = |l: &Layout, hit| l.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r);
        for i in 0..3 {
            assert_eq!(at(&with, Hit::Tab(i)), at(&without, Hit::Tab(i)), "{w}: tab {i}");
        }
        for &hit in &kept {
            assert_eq!(at(&with, hit), at(&without, hit), "{w}: {hit:?}");
        }
        let has = |l: &Layout| others.iter().take_while(|&&h| at(l, h).is_some()).count();
        let gone = has(&without) - has(&with);
        for (i, &hit) in others.iter().enumerate() {
            assert_eq!(at(&with, hit), at(&without, hit).filter(|_| i < has(&with)), "{w}: {hit:?}");
        }
        let chip = at(&with, Hit::ReviewButton);
        assert!(gone == 0 || chip.is_some(), "{w}: {gone} chips went for nothing");
        if let Some(r) = chip {
            let next = others.iter().chain(&kept).filter_map(|&h| at(&with, h)).map(|r| r.x).fold(f32::MAX, f32::min);
            assert!(r.x + r.w <= next && r.x > 0.0, "{w}");
            let texts: Vec<&str> = labels(&with.under).iter().map(|l| l.text.as_str()).collect();
            let word = texts.windows(2).any(|t| t == ["Review", "12"]);
            assert!(word || texts.contains(&"R") && !texts.contains(&"Pilot"), "{w}: {texts:?}");
        }
        assert_eq!(chip.is_some(), has(&without) > 0, "{w}: it tells of something, and a shortcut does not");
        seen.insert((chip.is_some(), gone, at(&with, Hit::PilotToggle).is_some()));
        // With nothing open it does not go before the files.
        st.review = Some(0);
        assert_eq!(at(&build(&st, &mut Fake), Hit::FinderButton), at(&without, Hit::FinderButton), "{w}");
    }
    assert!(seen.contains(&(true, 0, true)) && seen.contains(&(true, 1, false)), "both chips show, or the one of the reviews: {seen:?}");
    // A review with nothing found yet has no number, and the chip is lit
    // while the panel is on the reviews.
    let mut st = state(3200.0, 1200.0, &t, &status);
    (st.workers, st.review) = (workers, Some(0));
    let fill = |st: &UiState| {
        let l = build(st, &mut Fake);
        assert!(labels(&l.under).iter().any(|l| l.text == "Review") && labels(&l.under).iter().all(|l| l.text != "0"));
        let r = rect_of(&l, Hit::ReviewButton);
        l.under.iter().find_map(|p| if let Prim::Quad(q) = p && q.rect == r { Some(q.fill) } else { None }).unwrap()
    };
    let v = git::GitView { width: 1280.0, docked: 1280.0, ..git::GitView::default() };
    let on = git::GitView { section: crate::gitpanel::Section::Review, ..v.clone() };
    assert_eq!(fill(&st), white(0.08));
    st.git = Some(&v);
    assert_eq!(fill(&st), white(0.08), "on another section");
    st.git = Some(&on);
    assert_eq!(fill(&st), mint(0.16));
}

/// A folded group does not hide the ⇧⌘H chip: one session active and
/// six files folded into their chip leave room for it.
#[test]
fn history_chip_shows_beside_a_folded_group() {
    let (t, status) = (grouped(1, 6, 0, false), StatusInfo::default());
    let l = build(&state(1870.0, 1200.0, &t, &status), &mut Fake);
    assert!(l.hits.iter().any(|(_, h)| *h == Hit::Group(Kind::File)), "the files fold");
    let hist = rect_of(&l, Hit::HistoryButton);
    assert!(hist.x + hist.w <= rect_of(&l, Hit::FinderButton).x);
}

#[test]
fn hover_moves_nothing_and_close_does_not_touch_title() {
    let mut t = tabs(3);
    t[1].title = "✳ Build log".into();
    let status = StatusInfo::default();
    let mut st = state(2000.0, 1200.0, &t, &status);
    let plain = build(&st, &mut Fake);
    for hover in [Hit::Tab(0), Hit::Tab(1), Hit::TabClose(1)] {
        st.hover = hover;
        let l = build(&st, &mut Fake);
        for i in 0..3 {
            assert_eq!(rect_of(&l, Hit::Tab(i)), rect_of(&plain, Hit::Tab(i)));
        }
        let i = match hover {
            Hit::Tab(i) | Hit::TabClose(i) => i,
            _ => unreachable!(),
        };
        let pill = rect_of(&l, Hit::Tab(i));
        let close = rect_of(&l, Hit::TabClose(i));
        assert!(close.x + close.w < pill.x + pill.w && close.x > pill.x);
        // The title ends at least 4px (scale 2) before the close button.
        let title = labels(&l.under)
            .into_iter()
            .find(|lb| lb.text == st.tabs[i].title)
            .unwrap();
        let end = title.x + Fake.text_width(&title.text, title.font, title.size);
        assert!(end + 8.0 <= close.x, "{end} vs {}", close.x);
        assert!(title.x >= pill.x + 26.0);
    }
}

#[test]
fn long_titles_get_an_ellipsis() {
    let mut t = tabs(4);
    t[2].title = "a very long title that cannot possibly fit in a narrow window".into();
    let status = StatusInfo::default();
    // Wide enough for the tabs at their natural width, the long title
    // still cut.
    let l = build(&state(2000.0, 800.0, &t, &status), &mut Fake);
    let cut = labels(&l.under).into_iter().find(|lb| lb.text.starts_with("a very")).unwrap();
    assert!(cut.text.ends_with('…'));
    assert!(Fake.text_width(&cut.text, cut.font, cut.size) <= cut.max_width.unwrap() + 0.5);
    // Combining marks stay with their letter.
    let mut ui = Ui {
        s: 1.0,
        hair: 1.0,
        hover: Hit::None,
        m: &mut Fake,
        under: Vec::new(),
        over: Vec::new(),
        hits: Vec::new(),
        caret: None,
    };
    let text = "e\u{301}e\u{301}e\u{301}e\u{301}";
    let out = ellipsize(&mut ui, text, Font::Ui, 10.0, 6.0 * 3.0);
    assert_eq!(out, "e\u{301}…");
    assert_eq!(ellipsize(&mut ui, "abc", Font::Ui, 10.0, 18.0), "abc");
    assert_eq!(ellipsize(&mut ui, "abcdef", Font::Ui, 10.0, 1.0), "…");
}

/// `ns` sessions then `nf` files; the active one is session `active`
/// counted from 0, or file `active - ns`.
fn grouped(ns: usize, nf: usize, active: usize, long: bool) -> Vec<TabInfo> {
    (0..ns + nf)
        .map(|i| {
            let file = i >= ns;
            let title = match (file, long) {
                (false, false) => format!("~/src/s{i}"),
                (false, true) => format!("~/workspaces/project-{i}/a/long/path · nvim"),
                (true, false) => format!("f{i}.rs"),
                (true, true) => format!("a_rather_long_file_name_{i}.md"),
            };
            TabInfo {
                title,
                active: i == active,
                kind: if file { Kind::File } else { Kind::Session },
                tag: if file { "RS".into() } else { String::new() },
                failed: !file && i % 3 == 1,
                modified: file && i % 2 == 0,
                ..Default::default()
            }
        })
        .collect()
}

fn tab_hits(l: &Layout) -> Vec<(usize, Rect)> {
    l.hits.iter().filter_map(|(r, h)| if let Hit::Tab(i) = h { Some((*i, *r)) } else { None }).collect()
}

/// Tabs a title bar accounts for: those shown, those counted in a
/// "+N", and those in a folded chip (a group with a chip or header
/// and no tab shown).
fn reachable(l: &Layout, t: &[TabInfo]) -> usize {
    let shown = tab_hits(l);
    let more: usize = labels(&l.under)
        .iter()
        .filter(|lb| lb.y < TITLE_H * 4.0 && lb.text.starts_with('+') && lb.text.len() > 1)
        .filter_map(|lb| lb.text[1..].parse::<usize>().ok())
        .sum();
    let folded: usize = [Kind::Session, Kind::File]
        .into_iter()
        .filter(|&k| l.hits.iter().any(|(_, h)| *h == Hit::Group(k)))
        .filter(|&k| !shown.iter().any(|(i, _)| t[*i].kind == k))
        .map(|k| t.iter().filter(|x| x.kind == k).count())
        .sum();
    shown.len() + more + folded
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// Both trays at any width and scale, with 0, 1 or many files, the
/// active tab in either group, a rename open or not: nothing in the
/// tab bar overlaps or reaches the buttons on the right, and from the
/// smallest window on the active tab shows whole and every tab can be
/// got to.
#[test]
fn tab_strip_stays_left_of_the_buttons() {
    let status = StatusInfo::default();
    let mut bad = Vec::new();
    let configs: [(usize, usize); 9] = [(1, 0), (2, 0), (5, 0), (0, 1), (1, 1), (2, 5), (5, 2), (12, 12), (0, 6)];
    for scale in [1.0f32, 2.0] {
        for w in (200..=900).step_by(10) {
            for &(ns, nf) in &configs {
                for active in [ns.saturating_sub(1), ns + nf - 1, ns] {
                    if active >= ns + nf {
                        continue;
                    }
                    for (long, rename, hover) in [(false, false, Hit::None), (true, false, Hit::Tab(active)), (false, true, Hit::TabClose(0)), (true, true, Hit::Group(Kind::Session))] {
                        let mut t = grouped(ns, nf, active, long);
                        if rename {
                            t[active].edit = Some(TabEdit { text: "x".repeat(60), caret: 60, selected: false, preedit: None });
                        }
                        let mut st = state(w as f32 * scale, 600.0 * scale, &t, &status);
                        st.scale = scale;
                        st.hover = hover;
                        st.tab_scroll = ns / 2;
                        let l = build(&st, &mut Fake);
                        let what = format!("scale {scale} width {w}: {ns}+{nf} tabs, active {active}, long {long}, rename {rename}");
                        let chip = [Hit::HistoryButton, Hit::FinderButton, Hit::WatermarkButton, Hit::SplitButton, Hit::GlassButton, Hit::MenuButton]
                            .into_iter()
                            .find_map(|h| l.hits.iter().find(|(_, x)| *x == h).map(|(r, _)| *r))
                            .unwrap_or(Rect::new(st.width, 0.0, 0.0, 0.0));
                        let start = TABS_X * scale;
                        let strip: Vec<&(Rect, Hit)> = l
                            .hits
                            .iter()
                            .filter(|(_, h)| matches!(h, Hit::Tab(_) | Hit::TabClose(_) | Hit::TabsMore(_) | Hit::Group(_) | Hit::NewTab | Hit::NewFile | Hit::Rename))
                            .collect();
                        for (r, h) in &strip {
                            if r.x < start - 0.01 || r.x + r.w > chip.x + 0.01 {
                                bad.push(format!("{what}: {h:?} at {r:?}, room {start}..{}", chip.x));
                            }
                        }
                        // Tabs, close buttons and fields sit inside their tab; the
                        // rest never share pixels.
                        let tops: Vec<&&(Rect, Hit)> = strip.iter().filter(|(_, h)| !matches!(h, Hit::TabClose(_) | Hit::Rename)).collect();
                        for (i, a) in tops.iter().enumerate() {
                            for b in &tops[i + 1..] {
                                if overlap(&a.0, &b.0) {
                                    bad.push(format!("{what}: {:?} and {:?} overlap", a.1, b.1));
                                }
                            }
                        }
                        // Everything drawn in the bar from the tabs' start stops
                        // before the buttons.
                        for p in &l.under {
                            let (x, right, y) = match p {
                                Prim::Quad(q) => (q.rect.x, q.rect.x + q.rect.w, q.rect.y),
                                Prim::Label(lb) => {
                                    let tw = Fake.text_width(&lb.text, lb.font, lb.size);
                                    (lb.x, lb.x + lb.max_width.map_or(tw, |m| m.min(tw)), lb.y)
                                }
                            };
                            if y < TITLE_H * scale && x >= start && x < chip.x && right > chip.x + 0.01 {
                                bad.push(format!("{what}: drawn to {right}, buttons at {}: {p:?}", chip.x));
                            }
                        }
                        if w >= 360 {
                            match tab_hits(&l).into_iter().find(|(i, _)| *i == active) {
                                Some((_, r)) => {
                                    let min = if rename { 0.0 } else { 30.0 * scale };
                                    if r.w < min || r.x < start || r.x + r.w > chip.x {
                                        bad.push(format!("{what}: active tab cut, {r:?}"));
                                    }
                                }
                                None => bad.push(format!("{what}: no active tab")),
                            }
                            let n = reachable(&l, &t);
                            if n != t.len() {
                                bad.push(format!("{what}: {n} of {} tabs reachable", t.len()));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} problems, e.g.\n{}", bad.len(), bad[..bad.len().min(10)].join("\n"));
    // A wide window shows the whole title.
    let t = tabs(1);
    let l = build(&state(1600.0, 800.0, &t, &status), &mut Fake);
    assert!(labels(&l.under).iter().any(|lb| lb.text == t[0].title));
}

#[test]
fn a_tab_being_renamed_holds_a_field() {
    let status = StatusInfo::default();
    let mut t = tabs(3);
    t[0].edit = Some(TabEdit { text: "api".into(), caret: 3, selected: true, preedit: None });
    let l = build(&state(1400.0, 800.0, &t, &status), &mut Fake);
    let pill = rect_of(&l, Hit::Tab(0));
    let field = rect_of(&l, Hit::Rename);
    assert!(field.x >= pill.x && field.x + field.w <= pill.x + pill.w, "{field:?} in {pill:?}");
    assert!(field.y >= pill.y && field.y + field.h <= pill.y + pill.h);
    assert!(field.w >= FIELD_MIN * 2.0, "a usable width: {field:?}");
    // The field is above the pill, so a click in it is the field's; no
    // close button while renaming.
    assert_eq!(l.hit(field.x + 2.0, field.y + 2.0), Hit::Rename);
    assert!(!l.hits.iter().any(|(_, h)| *h == Hit::TabClose(0)));
    assert!(l.hits.iter().any(|(_, h)| *h == Hit::TabClose(1)));
    let caret = l.caret.expect("a caret");
    assert!(caret.x > field.x && caret.x + caret.w < field.x + field.w);
    assert!(labels(&l.under).iter().any(|lb| lb.text == "api"));

    // A long text scrolls: the caret at its end stays in the field, and
    // the text drawn is cut at the front.
    let long = "a long name that is wider than the field can ever show".to_string();
    t[0].edit = Some(TabEdit { caret: long.len(), text: long.clone(), selected: false, preedit: None });
    let l = build(&state(1400.0, 800.0, &t, &status), &mut Fake);
    let field = rect_of(&l, Hit::Rename);
    let pill = rect_of(&l, Hit::Tab(0));
    assert!(field.x + field.w <= pill.x + pill.w);
    let caret = l.caret.unwrap();
    assert!(caret.x + caret.w <= field.x + field.w, "{caret:?} in {field:?}");
    let text = labels(&l.under).into_iter().find(|lb| long.ends_with(lb.text.as_str()) && lb.text.len() > 5).unwrap();
    assert!(text.text.len() < long.len());
    // Caret at the start: the text starts at its beginning.
    t[0].edit = Some(TabEdit { caret: 0, text: long.clone(), selected: false, preedit: None });
    let l = build(&state(1400.0, 800.0, &t, &status), &mut Fake);
    assert!(labels(&l.under).iter().any(|lb| lb.text == long));
    let field = rect_of(&l, Hit::Rename);
    assert!(l.caret.unwrap().x < field.x + 8.0 * 2.0);
    // No field, no caret.
    let l = build(&state(1400.0, 800.0, &tabs(3), &status), &mut Fake);
    assert!(l.caret.is_none());
}

/// The group not in use folds into a chip once both do not fit; the
/// active group's tabs then end in "+N", which selects one left out.
#[test]
fn the_group_not_in_use_folds() {
    let status = StatusInfo::default();
    let kinds_shown = |l: &Layout, t: &[TabInfo]| -> [bool; 2] {
        let shown = tab_hits(l);
        [Kind::Session, Kind::File].map(|k| shown.iter().any(|(i, _)| t[*i].kind == k))
    };
    // Wide: both trays, each with its header and "+".
    let t = grouped(2, 3, 4, false);
    let l = build(&state(3000.0, 800.0, &t, &status), &mut Fake);
    assert_eq!(kinds_shown(&l, &t), [true, true]);
    assert_eq!(tab_hits(&l).len(), 5);
    for h in [Hit::NewTab, Hit::NewFile, Hit::Group(Kind::Session), Hit::Group(Kind::File)] {
        assert!(l.hits.iter().any(|(_, x)| *x == h), "{h:?}");
    }
    assert!(rect_of(&l, Hit::NewTab).x < rect_of(&l, Hit::Tab(2)).x, "sessions, then files");
    // Narrower, working in a file: the sessions fold, without their "+".
    let l = build(&state(1644.0, 800.0, &t, &status), &mut Fake);
    assert_eq!(kinds_shown(&l, &t), [false, true]);
    assert!(l.hits.iter().any(|(_, x)| *x == Hit::Group(Kind::Session)));
    assert!(!l.hits.iter().any(|(_, x)| *x == Hit::NewTab));
    assert!(l.hits.iter().any(|(_, x)| *x == Hit::NewFile));
    // The chip shows the sessions' last tab.
    let mut st = state(1644.0, 800.0, &t, &status);
    st.recent = [Some(0), Some(4), None];
    let l = build(&st, &mut Fake);
    assert!(labels(&l.under).iter().any(|lb| lb.text == t[0].title));
    st.recent = [Some(1), Some(4), None];
    let l = build(&st, &mut Fake);
    assert!(labels(&l.under).iter().any(|lb| lb.text == t[1].title));
    // Working in a terminal: the files fold.
    let t = grouped(2, 3, 1, false);
    let l = build(&state(1644.0, 800.0, &t, &status), &mut Fake);
    assert_eq!(kinds_shown(&l, &t), [true, false]);
    assert!(l.hits.iter().any(|(_, x)| *x == Hit::NewTab));
    assert!(!l.hits.iter().any(|(_, x)| *x == Hit::NewFile));
    assert!(l.hits.iter().any(|(_, x)| *x == Hit::Group(Kind::File)));
    // No files: no files tray, divider or "+".
    let t = grouped(3, 0, 0, false);
    let l = build(&state(3000.0, 800.0, &t, &status), &mut Fake);
    assert!(!l.hits.iter().any(|(_, x)| matches!(x, Hit::NewFile | Hit::Group(Kind::File))));
    assert!(l.hits.iter().any(|(_, x)| *x == Hit::Group(Kind::Session)));

    // What folds depends on the tabs, the active one and the width, not
    // on the titles: a title growing never folds or unfolds a group
    // (tab widths do not follow their titles).
    for w in (700..=3000).step_by(25) {
        let short = grouped(3, 4, 5, false);
        let long = grouped(3, 4, 5, true);
        let a = build(&state(w as f32, 800.0, &short, &status), &mut Fake);
        let b = build(&state(w as f32, 800.0, &long, &status), &mut Fake);
        assert_eq!(kinds_shown(&a, &short), kinds_shown(&b, &long), "width {w}");
    }
}

#[test]
fn every_tab_is_reachable() {
    let status = StatusInfo::default();
    let t = grouped(12, 0, 9, false);
    let mut st = state(1300.0, 800.0, &t, &status);
    st.tab_scroll = 0;
    let l = build(&st, &mut Fake);
    let shown: Vec<usize> = tab_hits(&l).iter().map(|t| t.0).collect();
    assert!(shown.len() < 12 && shown.contains(&9), "{shown:?}");
    assert_eq!(l.tab_scroll, shown[0]);
    assert_eq!(reachable(&l, &t), 12);
    // "+N" selects a tab left out.
    let more = l.hits.iter().find_map(|(_, h)| if let Hit::TabsMore(i) = h { Some(*i) } else { None }).unwrap();
    assert!(!shown.contains(&more));
    let finder_btn = rect_of(&l, Hit::FinderButton);
    for (r, h) in &l.hits {
        if matches!(h, Hit::Tab(_) | Hit::TabClose(_) | Hit::NewTab | Hit::TabsMore(_)) {
            assert!(r.x + r.w <= finder_btn.x, "{h:?}");
        }
    }
    // Scrolled to the start: tab 0 shows while the active one still
    // does; scrolled too far, clamped so the active one shows.
    let t = grouped(12, 0, 1, false);
    let mut st = state(1300.0, 800.0, &t, &status);
    let l = build(&st, &mut Fake);
    assert!(tab_hits(&l).iter().any(|x| x.0 == 0) && tab_hits(&l).iter().any(|x| x.0 == 1));
    st.tab_scroll = 11;
    let l = build(&st, &mut Fake);
    assert!(l.tab_scroll <= 1 && tab_hits(&l).iter().any(|x| x.0 == 1));
    // A few tabs fit without "+N".
    let t = tabs(3);
    let l = build(&state(1300.0, 800.0, &t, &status), &mut Fake);
    assert!(!l.hits.iter().any(|(_, h)| matches!(h, Hit::TabsMore(_))));
}

/// A session's dot turns orange when its last command failed; a file
/// shows its type tag, and a dot for unsaved changes where its close
/// button goes until the pointer is over it.
#[test]
fn dots_and_tags() {
    let status = StatusInfo::default();
    let quads = |l: &Layout, color: Rgba| -> usize {
        l.under.iter().filter(|p| matches!(p, Prim::Quad(q) if q.fill == color && q.rect.y < TITLE_H * 2.0)).count()
    };
    let mut t = grouped(2, 2, 0, false);
    t[0].failed = false;
    t[1].failed = true;
    t[2].modified = true;
    t[3].modified = false;
    t[2].tag = "MD".into();
    let mut st = state(3000.0, 800.0, &t, &status);
    let l = build(&st, &mut Fake);
    assert_eq!(quads(&l, tabbar::tag_color("XX")), 1, "one unsaved dot");
    assert!(quads(&l, ORANGE) >= 1);
    let md = labels(&l.under).into_iter().find(|lb| lb.text == "MD").unwrap();
    assert_eq!(md.color, tabbar::tag_color("MD"));
    assert_ne!(tabbar::tag_color("MD"), tabbar::tag_color("RB"));
    // Hovered, the close button takes the dot's place.
    st.hover = Hit::Tab(2);
    let l = build(&st, &mut Fake);
    assert_eq!(quads(&l, tabbar::tag_color("XX")), 0);
    // Not failing any more: mint.
    t[1].failed = false;
    let l = build(&state(3000.0, 800.0, &t, &status), &mut Fake);
    assert_eq!(quads(&l, ORANGE), 0);
}

/// While a phone can control the Mac, every window says so and stops it with a click,
/// however narrow it is and however many tabs it has.
#[test]
fn the_badge_of_a_phone_that_controls_the_mac_is_always_there() {
    let status = StatusInfo::default();
    let stop = Hit::PhoneDo(crate::remote::panel::Deed::Control(false));
    let mut seen = std::collections::BTreeSet::new();
    for n in [1, 3, 30] {
        let t = tabs(n);
        for w in (300..3200).step_by(20) {
            let mut st = state(w as f32, 1200.0, &t, &status);
            assert!(build(&st, &mut Fake).hits.iter().all(|(_, hit)| *hit != stop));
            st.controlled = Some("Nothing Phone can control this Mac");
            let l = build(&st, &mut Fake);
            let at = |hit| l.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r);
            let (badge, phone, menu) = (at(stop).unwrap(), at(Hit::PhoneButton).unwrap(), at(Hit::MenuButton).unwrap());
            assert!(badge.x > 0.0 && badge.x + badge.w <= phone.x && phone.x + phone.w <= menu.x + 1.0 && menu.x + menu.w <= w as f32, "{w}: {badge:?}");
            for (r, hit) in l.hits.iter().filter(|(_, hit)| matches!(hit, Hit::Tab(_))) {
                assert!(r.x + r.w <= badge.x + 1.0, "{w} {n}: {hit:?} is under the badge");
            }
            let text = labels(&l.under).iter().map(|l| l.text.clone()).find(|text| text.contains("Stop")).unwrap();
            seen.insert(text);
        }
    }
    let all: Vec<_> = seen.iter().map(String::as_str).collect();
    assert!(all.contains(&"Stop") && all.contains(&"Nothing Phone can control this Mac · Stop ⌃⌥⌘."), "{all:?}");
}
