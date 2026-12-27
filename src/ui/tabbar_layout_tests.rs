//! Property tests of the tab bar's trays: a text measurer whose
//! widths vary by character, widths from 360 to 2000 CSS px, scales 1 to
//! 3, 0 to 40 tabs of each group, odd titles, a rename field in either
//! tray, and web pages and badges beside them. The sweeps step through the widths; `NYX_FULL_SWEEP=1` (with
//! `--ignored`) runs every width.

use super::*;

/// Widths that vary by character and font, roughly like a real font:
/// narrow letters, wide letters, double-width CJK and emoji, proportional
/// interface fonts, monospace for the terminal font.
struct Varied;
impl Measure for Varied {
    fn text_width(&mut self, text: &str, font: Font, size: f32) -> f32 {
        let mono = matches!(font, Font::Mono | Font::MonoBold);
        let bold = matches!(font, Font::MonoBold | Font::UiBold);
        let w: f32 = text
            .chars()
            .map(|c| {
                let wide = (c as u32) >= 0x1100 && !('\u{0590}'..='\u{08FF}').contains(&c);
                if wide {
                    1.0
                } else if mono {
                    0.6
                } else {
                    match c {
                        'i' | 'l' | 'j' | '.' | ',' | '\'' | '|' | ' ' => 0.28,
                        'W' | 'M' | 'm' | 'w' | '@' => 0.92,
                        'A'..='Z' => 0.68,
                        _ => 0.55,
                    }
                }
            })
            .sum();
        w * size * if bold { 1.06 } else { 1.0 }
    }
}

use crate::scene::FakeMeasure as Fake6;

const TITLES: [&str; 8] = [
    "",
    "~/src/nyx",
    "a very long title that cannot possibly fit anywhere in the bar at all, really",
    "🚀🔥✨ emoji 🎉",
    "日本語のタイトル・とても長い名前です",
    "עברית שלום عربي مرحبا",
    "W",
    "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM",
];
const TAGS: [&str; 6] = ["RS", "MD", "·", "TSX", "JSON", "日本語"];

fn make(ns: usize, nf: usize, active: usize, variant: usize, rename: Option<usize>) -> Vec<TabInfo> {
    (0..ns + nf)
        .map(|i| {
            let file = i >= ns;
            TabInfo {
                title: TITLES[(i + variant) % TITLES.len()].to_string(),
                active: i == active,
                edit: (rename == Some(i)).then(|| TabEdit {
                    text: if variant.is_multiple_of(2) { "x".repeat(80) } else { String::new() },
                    caret: 0,
                    selected: false,
                    preedit: None,
                }),
                kind: if file { Kind::File } else { Kind::Session },
                failed: !file && i % 3 == 1,
                modified: file && i % 2 == 0,
                tag: if file { TAGS[(i + variant) % TAGS.len()].to_string() } else { String::new() },
                previewing: file && i % 4 == 3,
                badge: None,
            }
        })
        .collect()
}

/// `make`'s tabs, then `nw` web pages; with `badges`, two tabs of three
/// have one, of each sort in turn.
fn make_web(counts: (usize, usize, usize), active: usize, variant: usize, badges: bool) -> Vec<TabInfo> {
    let (ns, nf, nw) = counts;
    let mut t = make(ns, nf, active, variant, None);
    t.extend((ns + nf..ns + nf + nw).map(|i| TabInfo {
        title: TITLES[(i + variant) % TITLES.len()].to_string(),
        active: i == active,
        kind: Kind::Web,
        ..Default::default()
    }));
    if badges {
        for (i, tab) in t.iter_mut().enumerate() {
            tab.badge = match (i + variant) % 6 {
                0 => Some(Badge::Driving("claude".into())),
                1 => Some(Badge::NeedsYou),
                3 => Some(Badge::You),
                4 => Some(Badge::Driving("a-program-with-a-very-long-name".into())),
                _ => None,
            };
        }
    }
    t
}

fn state<'a>(w: f32, scale: f32, tabs: &'a [TabInfo], status: &'a StatusInfo) -> UiState<'a> {
    UiState {
        width: w,
        height: 700.0 * scale,
        scale,
        window_focused: true,
        tabs,
        status,
        panes: &[],
        finder: None,
        history: None,
        glass: None,
        find: None,
        workers: None,
        phone: None,
        controlled: None,
        watermark: true,
        sidebar: None,
        git: None,
        hover: Hit::None,
        tab_scroll: 0,
        reveal_active: true,
        recent: Default::default(),
        web: Some(false),
        review: None,
        popup: None,
        tip: None,
        pilot: None,
        found: None,
    }
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

fn labels(prims: &[Prim]) -> Vec<&Label> {
    prims
        .iter()
        .filter_map(|p| match p {
            Prim::Label(l) => Some(l),
            Prim::Quad(_) => None,
        })
        .collect()
}

fn strip_hit(h: &Hit) -> bool {
    matches!(h, Hit::Tab(_) | Hit::TabClose(_) | Hit::TabsMore(_) | Hit::Group(_) | Hit::NewTab | Hit::NewFile | Hit::NewWebTab | Hit::Rename)
}

/// Everything wrong with one layout of the tab bar; the active tab must
/// show when `reveal`.
fn problems(l: &Layout, t: &[TabInfo], scale: f32, width: f32, reveal: bool, m: &mut dyn Measure) -> Vec<String> {
    let mut bad = Vec::new();
    let start = TABS_X * scale;
    let limit = [Hit::PilotToggle, Hit::WebButton, Hit::GitButton, Hit::HistoryButton, Hit::FinderButton, Hit::WatermarkButton, Hit::SplitButton, Hit::GlassButton, Hit::PhoneButton, Hit::MenuButton]
        .into_iter()
        .find_map(|h| l.hits.iter().find(|(_, x)| *x == h).map(|(r, _)| r.x))
        .unwrap_or(width);
    let bar_h = TITLE_H * scale;
    let strip: Vec<(Rect, Hit)> = l.hits.iter().filter(|(_, h)| strip_hit(h)).copied().collect();
    for (r, h) in &strip {
        if ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) || r.w < 0.0 || r.h < 0.0 {
            bad.push(format!("{h:?} not a rect: {r:?}"));
        }
        if r.x < start - 0.01 || r.x + r.w > limit + 0.01 || r.y < -0.01 || r.y + r.h > bar_h + 0.01 {
            bad.push(format!("{h:?} outside the bar {start}..{limit}: {r:?}"));
        }
    }
    let tops: Vec<&(Rect, Hit)> = strip.iter().filter(|(_, h)| !matches!(h, Hit::TabClose(_) | Hit::Rename)).collect();
    for (i, a) in tops.iter().enumerate() {
        for b in &tops[i + 1..] {
            if overlap(&a.0, &b.0) {
                bad.push(format!("{:?} {:?} and {:?} {:?} overlap", a.1, a.0, b.1, b.0));
            }
        }
    }
    // A close button or field inside its tab.
    for (r, h) in &strip {
        if let Hit::TabClose(i) = h {
            match strip.iter().find(|(_, x)| *x == Hit::Tab(*i)) {
                Some((p, _)) if r.x >= p.x - 0.01 && r.x + r.w <= p.x + p.w + 0.01 => {}
                other => bad.push(format!("close {i} {r:?} not in its tab {other:?}")),
            }
        }
    }
    for p in l.under.iter().chain(&l.over) {
        if let Prim::Quad(q) = p
            && (![q.rect.x, q.rect.y, q.rect.w, q.rect.h].iter().all(|v| v.is_finite()) || q.rect.w < -0.01 || q.rect.h < -0.01)
        {
            bad.push(format!("bad quad {q:?}"));
        }
    }
    let shown: Vec<usize> = strip.iter().filter_map(|(_, h)| if let Hit::Tab(i) = h { Some(*i) } else { None }).collect();
    let mut uniq = shown.clone();
    uniq.sort();
    uniq.dedup();
    if uniq.len() != shown.len() {
        bad.push(format!("a tab drawn twice: {shown:?}"));
    }
    // The active tab shows, whole.
    if let Some(a) = t.iter().position(|x| x.active).filter(|_| reveal) {
        match strip.iter().find(|(_, h)| *h == Hit::Tab(a)) {
            None => bad.push("no active tab".into()),
            Some((r, _)) => {
                // Its dot or tag at least, and some title.
                if r.w < 30.0 * scale {
                    bad.push(format!("active tab squashed: {r:?}"));
                }
            }
        }
    }
    // "+N": its target is left out, and its N is what is left out of the
    // group it ends (or of all others when the active tab is alone).
    let mores: Vec<usize> = strip.iter().filter_map(|(_, h)| if let Hit::TabsMore(i) = h { Some(*i) } else { None }).collect();
    for &target in &mores {
        if shown.contains(&target) {
            bad.push(format!("+N selects tab {target}, already shown"));
        }
        if target >= t.len() {
            bad.push(format!("+N selects tab {target} of {}", t.len()));
        }
    }
    let more_labels: Vec<usize> = labels(&l.under)
        .iter()
        .filter(|lb| lb.y < bar_h && lb.text.starts_with('+') && lb.text.len() > 1)
        .filter_map(|lb| lb.text[1..].parse::<usize>().ok())
        .collect();
    if more_labels.len() != mores.len() {
        bad.push(format!("{} +N labels for {} +N hits", more_labels.len(), mores.len()));
    }
    // Each group's count label shows the group's size.
    let counts = Kind::ALL.map(|k| t.iter().filter(|x| x.kind == k).count());
    for lb in labels(&l.under) {
        if lb.y < bar_h
            && lb.font == Font::MonoBold
            && (lb.size - 11.0 * scale).abs() < 0.01
            && let Ok(n) = lb.text.parse::<usize>()
            && !counts.contains(&n)
        {
            bad.push(format!("count {n}, groups have {counts:?}"));
        }
    }
    // Reachable: shown, counted in a "+N", or behind a group's header/chip
    // with none of its tabs shown.
    let folded: usize = Kind::ALL
        .into_iter()
        .filter(|&k| strip.iter().any(|(_, h)| *h == Hit::Group(k)))
        .filter(|&k| !shown.iter().any(|i| t[*i].kind == k))
        .map(|k| t.iter().filter(|x| x.kind == k).count())
        .sum();
    let n = shown.len() + more_labels.iter().sum::<usize>() + folded;
    if n != t.len() {
        bad.push(format!("{n} of {} tabs reachable (shown {shown:?}, +N {more_labels:?}, folded {folded})", t.len()));
    }
    // Labels in the strip stay before the buttons.
    for lb in labels(&l.under) {
        if lb.y >= bar_h || lb.x < start || lb.x >= limit {
            continue;
        }
        let tw = m.text_width(&lb.text, lb.font, lb.size);
        let right = lb.x + lb.max_width.map_or(tw, |mw| mw.min(tw));
        if right > limit + 0.5 {
            bad.push(format!("label {:?} drawn to {right}, buttons at {limit}", lb.text));
        }
    }
    bad
}

fn configs() -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    for ns in [0usize, 1, 2, 3, 7, 15, 40] {
        for nf in [0usize, 1, 2, 5, 15, 40] {
            if ns + nf > 0 {
                v.push((ns, nf));
            }
        }
    }
    v
}

fn actives(ns: usize, nf: usize) -> Vec<usize> {
    let n = ns + nf;
    let mut v = vec![0, n - 1, ns.min(n - 1), ns.saturating_sub(1), n / 2];
    v.sort();
    v.dedup();
    v
}

/// The property sweep, every `step` px of width.
fn sweep(m: &mut dyn Measure, step: usize) -> Vec<String> {
    let status = StatusInfo::default();
    let mut bad = Vec::new();
    let mut variant = 0;
    for scale in [1.0f32, 2.0, 3.0] {
        for &(ns, nf) in &configs() {
            for active in actives(ns, nf) {
                for rename in [None, Some(active), Some(if active == 0 { ns + nf - 1 } else { 0 })] {
                    // Only the active tab is renamed in the app; others too
                    // to see the layout copes.
                    variant += 1;
                    let t = make(ns, nf, active, variant, rename);
                    // Every other layout as after a scroll over the tabs.
                    let reveal = variant.is_multiple_of(2);
                    for w in std::iter::once(360).chain((360 + variant % step..=2000).step_by(step)) {
                        let width = w as f32 * scale;
                        let mut st = state(width, scale, &t, &status);
                        st.tab_scroll = (variant * 7) % (ns + nf);
                        st.reveal_active = reveal;
                        st.recent = [Some((variant * 3) % (ns + nf)), Some((variant * 5) % (ns + nf)), None];
                        let l = build(&st, m);
                        for p in problems(&l, &t, scale, width, reveal, m) {
                            bad.push(format!("scale {scale} width {w} {ns}+{nf} active {active} rename {rename:?} variant {variant}: {p}"));
                        }
                        // Pure: the same input lays out the same.
                        let again = build(&st, m);
                        if again.hits != l.hits {
                            bad.push(format!("scale {scale} width {w} {ns}+{nf}: not the same twice"));
                        }
                    }
                }
            }
        }
    }
    bad
}

fn summary(bad: &[String]) -> String {
    if std::env::var("DUMP").is_ok() { eprintln!("{}", bad.join("\n")); }
    format!("{} problems, e.g.\n{}", bad.len(), bad.iter().step_by((bad.len() / 25).max(1)).take(25).cloned().collect::<Vec<_>>().join("\n"))
}

/// The sweeps' step: every width with `NYX_FULL_SWEEP` set, else a
/// sample (each layout starts at a different offset, so the sample covers
/// different widths).
fn step(sample: usize) -> usize {
    if std::env::var_os("NYX_FULL_SWEEP").is_some() { 1 } else { sample }
}

#[test]
fn trays_hold_with_varied_text_widths() {
    let bad = sweep(&mut Varied, step(157));
    assert!(bad.is_empty(), "{}", summary(&bad));
}

#[test]
fn trays_hold_with_the_plain_measure_at_scale_3_and_many_tabs() {
    let bad = sweep(&mut Fake6, step(211));
    assert!(bad.is_empty(), "{}", summary(&bad));
}

/// Every width, both measurers, and the widening test at scale 2 too: a
/// few minutes in a debug build.
#[test]
#[ignore = "slow; run with NYX_FULL_SWEEP=1 and --ignored"]
fn trays_hold_at_every_width() {
    let mut bad = sweep(&mut Varied, step(7));
    bad.extend(sweep(&mut Fake6, step(11)));
    bad.extend(fewer_tabs_with_more_room(&[1.0, 2.0]));
    assert!(bad.is_empty(), "{}", summary(&bad));
}

/// More room never shows fewer tabs: widening the window a pixel at a
/// time, the number of tabs shown never drops (it would flicker while the
/// window is resized).
#[test]
fn more_room_never_shows_fewer_tabs() {
    let bad = fewer_tabs_with_more_room(&[1.0]);
    assert!(bad.is_empty(), "{}", summary(&bad));
}

/// Each pixel of widening that shows fewer tabs, at the scales given.
fn fewer_tabs_with_more_room(scales: &[f32]) -> Vec<String> {
    let status = StatusInfo::default();
    let mut bad = Vec::new();
    for &scale in scales {
        for &(ns, nf) in &[(3usize, 5usize), (7, 2), (15, 15), (2, 40), (40, 1), (1, 1), (0, 9)] {
            for active in actives(ns, nf) {
                let t = make(ns, nf, active, 1, None);
                let mut last: Option<(usize, usize)> = None;
                for w in 360..=2000 {
                    let st = state(w as f32 * scale, scale, &t, &status);
                    let l = build(&st, &mut Varied);
                    let shown = l.hits.iter().filter(|(_, h)| matches!(h, Hit::Tab(_))).count();
                    if let Some((pw, ps)) = last
                        && shown < ps
                    {
                        bad.push(format!("scale {scale} {ns}+{nf} active {active}: {ps} tabs at {pw}px, {shown} at {w}px"));
                    }
                    last = Some((w, shown));
                }
            }
        }
    }
    bad
}

/// The tabs' hits and drawing do not depend on what the pointer is over:
/// hovering a tab, a header, a chip or "+N" moves nothing.
#[test]
fn hover_moves_nothing_in_the_trays() {
    let status = StatusInfo::default();
    let mut bad = Vec::new();
    for &(ns, nf) in &[(3usize, 5usize), (15, 15), (2, 40)] {
        for active in actives(ns, nf) {
            let t = make(ns, nf, active, 2, None);
            for w in (360..=2000).step_by(37) {
                let st = state(w as f32 * 2.0, 2.0, &t, &status);
                let plain = build(&st, &mut Varied);
                for &(_, h) in plain.hits.iter().filter(|(_, h)| strip_hit(h)) {
                    let mut hst = state(w as f32 * 2.0, 2.0, &t, &status);
                    hst.hover = h;
                    let l = build(&hst, &mut Varied);
                    let a: Vec<_> = plain.hits.iter().filter(|(_, h)| strip_hit(h)).collect();
                    let b: Vec<_> = l.hits.iter().filter(|(_, h)| strip_hit(h) && !matches!(h, Hit::TabClose(_))).collect();
                    let a: Vec<_> = a.into_iter().filter(|(_, h)| !matches!(h, Hit::TabClose(_))).collect();
                    if a != b {
                        bad.push(format!("{ns}+{nf} active {active} width {w}: hovering {h:?} moves the tabs"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", summary(&bad));
}

/// The smallest window (360 CSS px, `MIN_WINDOW`) with the active tab a
/// file whose type tag has four letters (JSON, YAML, TOML, HTML): every
/// other tab can still be got to, by "+N" or a chip. The docs: "at last
/// only the active tab shows, with +N for all the rest; the buttons on the
/// right go only after that."
#[test]
fn the_smallest_window_keeps_plus_n_for_a_json_file() {
    let status = StatusInfo::default();
    let mut bad = Vec::new();
    for scale in [1.0f32, 2.0] {
        for tag in ["RS", "JSON", "YAML", "日本語"] {
            let mut t = make(15, 5, 15, 0, None);
            t[15].tag = tag.into();
            t[15].title = "package.json".into();
            for w in 360..400 {
                let st = state(w as f32 * scale, scale, &t, &status);
                let l = build(&st, &mut Varied);
                if !l.hits.iter().any(|(_, h)| matches!(h, Hit::TabsMore(_) | Hit::Group(_))) {
                    bad.push(format!("scale {scale} tag {tag} width {w}: only the active tab, no +N"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", summary(&bad));
}

/// Scrolling over the tabs (as `App::scroll_tabs` then the layout do: the
/// layout's `tab_scroll` kept, plus one a wheel step, counted in the
/// active group, and the active tab no longer revealed) reaches every tab
/// of the active group, past the active one; revealing it again brings it
/// back.
#[test]
fn the_wheel_scrolls_past_the_active_tab() {
    let status = StatusInfo::default();
    for (ns, nf, active) in [(40usize, 0usize, 0usize), (40, 0, 39), (2, 30, 2), (30, 3, 29), (3, 30, 32)] {
        let t = make(ns, nf, active, 1, None);
        let group: Vec<usize> = (0..ns + nf).filter(|&i| (i < ns) == (active < ns)).collect();
        let mut scroll = 0usize;
        let mut reveal = true;
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..2 * group.len() {
            let mut st = state(1144.0, 2.0, &t, &status);
            st.tab_scroll = scroll;
            st.reveal_active = reveal;
            let l = build(&st, &mut Fake6);
            for (_, h) in &l.hits {
                if let Hit::Tab(i) = h {
                    seen.insert(*i);
                }
            }
            assert!(l.tab_scroll < group.len(), "{ns}+{nf}: scroll {} counted in the group", l.tab_scroll);
            // One tab further, toward the end when the active tab is the
            // first of its group, else toward the start.
            let d = if active == group[0] { 1 } else { -1 };
            scroll = (l.tab_scroll as i64 + d).clamp(0, group.len() as i64 - 1) as usize;
            reveal = false;
        }
        let missing: Vec<usize> = group.iter().copied().filter(|i| !seen.contains(i)).collect();
        assert!(missing.is_empty(), "{ns}+{nf} active {active}: scrolling never shows tabs {missing:?}");
        // Scrolled away: the active tab is out of view until revealed.
        let mut st = state(1144.0, 2.0, &t, &status);
        st.tab_scroll = if active == group[0] { group.len() - 1 } else { 0 };
        st.reveal_active = false;
        let shown = |l: &Layout| l.hits.iter().any(|(_, h)| *h == Hit::Tab(active));
        assert!(!shown(&build(&st, &mut Fake6)), "{ns}+{nf} active {active}");
        st.reveal_active = true;
        assert!(shown(&build(&st, &mut Fake6)), "{ns}+{nf} active {active}");
    }
}

/// Tabs of each group, some groups empty.
const TRIPLES: [(usize, usize, usize); 9] =
    [(1, 0, 1), (0, 0, 1), (0, 3, 2), (2, 2, 2), (1, 5, 1), (7, 2, 3), (3, 0, 12), (15, 15, 15), (2, 1, 40)];

/// Three groups at many widths, the active tab in each of them, with
/// badges and without: nothing overlaps or leaves the bar, and every tab
/// can be got to.
#[test]
fn three_trays_hold_at_many_widths() {
    let status = StatusInfo::default();
    let mut bad = Vec::new();
    let mut variant = 0;
    for scale in [1.0f32, 2.0] {
        for counts @ (ns, nf, nw) in TRIPLES {
            let n = ns + nf + nw;
            let mut at = vec![0, ns.min(n - 1), ns + nf, n - 1];
            at.dedup();
            for active in at {
                for badges in [false, true] {
                    variant += 1;
                    let t = make_web(counts, active, variant, badges);
                    let reveal = variant % 3 != 0;
                    for w in (360 + variant % 31..=2400).step_by(31) {
                        let width = w as f32 * scale;
                        let mut st = state(width, scale, &t, &status);
                        st.tab_scroll = (variant * 7) % n;
                        st.reveal_active = reveal;
                        st.recent = [Some(0), None, Some(n - 1)];
                        let l = build(&st, &mut Varied);
                        for p in problems(&l, &t, scale, width, reveal, &mut Varied) {
                            bad.push(format!("scale {scale} width {w} {counts:?} active {active} badges {badges}: {p}"));
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", summary(&bad));
}

/// As `more_room_never_shows_fewer_tabs`, with web pages.
#[test]
fn more_room_never_shows_fewer_tabs_of_three_groups() {
    let status = StatusInfo::default();
    for counts @ (ns, nf, nw) in [(2usize, 2usize, 2usize), (7, 2, 3), (1, 0, 9), (15, 15, 15)] {
        for active in [0, ns + nf, ns + nf + nw - 1] {
            let t = make_web(counts, active, 1, false);
            let mut last = 0;
            for w in 360..=2400 {
                let l = build(&state(w as f32, 1.0, &t, &status), &mut Varied);
                let shown = l.hits.iter().filter(|(_, h)| matches!(h, Hit::Tab(_))).count();
                assert!(shown >= last, "{counts:?} active {active}: {last} tabs, then {shown} at {w}px");
                last = shown;
            }
        }
    }
}

fn rect_of(l: &Layout, hit: Hit) -> Option<Rect> {
    l.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r)
}

/// The web pages' tray is last and has its own "+"; it folds like the
/// others, and without web pages nothing of it shows.
#[test]
fn web_pages_have_the_last_tray() {
    let status = StatusInfo::default();
    let t = make_web((1, 1, 2), 0, 1, false);
    let l = build(&state(2000.0, 1.0, &t, &status), &mut Varied);
    let x = |h| rect_of(&l, h).unwrap_or_else(|| panic!("no {h:?}")).x;
    let order = [
        Hit::Group(Kind::Session),
        Hit::Tab(0),
        Hit::NewTab,
        Hit::Group(Kind::File),
        Hit::Tab(1),
        Hit::NewFile,
        Hit::Group(Kind::Web),
        Hit::Tab(2),
        Hit::Tab(3),
        Hit::NewWebTab,
    ];
    assert!(order.map(x).is_sorted(), "{:?}", order.map(x));

    // Narrower: the groups without the active tab fold, their "+" gone.
    let l = build(&state(900.0, 1.0, &t, &status), &mut Varied);
    assert!(rect_of(&l, Hit::Tab(0)).is_some() && rect_of(&l, Hit::NewTab).is_some());
    for h in [Hit::Group(Kind::File), Hit::Group(Kind::Web)] {
        assert!(rect_of(&l, h).is_some(), "{h:?}");
    }
    for h in [Hit::Tab(1), Hit::Tab(2), Hit::Tab(3), Hit::NewFile, Hit::NewWebTab] {
        assert!(rect_of(&l, h).is_none(), "{h:?}");
    }

    // No web pages, at any width: no tray, chip or "+" of theirs. No
    // files: the web pages come right after the sessions.
    let t = make_web((3, 3, 0), 0, 1, false);
    for w in (360..=2000).step_by(10) {
        let l = build(&state(w as f32, 1.0, &t, &status), &mut Varied);
        assert!(rect_of(&l, Hit::NewWebTab).or(rect_of(&l, Hit::Group(Kind::Web))).is_none(), "width {w}");
    }
    let t = make_web((1, 0, 1), 1, 1, false);
    let l = build(&state(2000.0, 1.0, &t, &status), &mut Varied);
    assert!(rect_of(&l, Hit::Group(Kind::File)).or(rect_of(&l, Hit::NewFile)).is_none());
    assert!(rect_of(&l, Hit::NewWebTab).is_some());
}

/// A badge makes its tab wider, stands whole inside it after the title,
/// and stays when the title is cut.
#[test]
fn a_badge_outlasts_the_title() {
    let status = StatusInfo::default();
    for kind in Kind::ALL {
        for (badge, text) in [
            (Badge::Driving("claude".into()), "claude"),
            (Badge::NeedsYou, "Needs you"),
            (Badge::Failed, "Failed"),
            (Badge::You, "You"),
            (Badge::Private, "Private"),
        ] {
            let title = "a title that is much too long for it";
            let mut t: Vec<TabInfo> = (0..4)
                .map(|i| TabInfo { title: title.into(), active: i == 0, kind, ..Default::default() })
                .collect();
            let plain = rect_of(&build(&state(2400.0, 1.0, &t, &status), &mut Varied), Hit::Tab(0)).unwrap();
            t[0].badge = Some(badge);
            let wide = rect_of(&build(&state(2400.0, 1.0, &t, &status), &mut Varied), Hit::Tab(0)).unwrap();
            assert!(wide.w > plain.w + Varied.text_width(text, Font::Mono, 10.0), "{kind:?} {text}");
            let mut narrowest = wide.w;
            for w in 600..=2400 {
                let what = format!("{kind:?} {text} width {w}");
                let l = build(&state(w as f32, 1.0, &t, &status), &mut Varied);
                let tab = rect_of(&l, Hit::Tab(0)).expect("the active tab");
                let close = rect_of(&l, Hit::TabClose(0)).expect("its close button");
                narrowest = narrowest.min(tab.w);
                let all = labels(&l.under);
                let b = all.iter().find(|lb| lb.text == text).unwrap_or_else(|| panic!("{what}: no badge"));
                let name = all.iter().find(|lb| lb.x >= tab.x && lb.text.starts_with("a t")).unwrap_or_else(|| panic!("{what}: no title"));
                assert!(name.text.ends_with('…'), "{what}");
                assert!(name.x + Varied.text_width(&name.text, name.font, name.size) < b.x, "{what}");
                assert!(b.x + Varied.text_width(text, b.font, b.size) < close.x, "{what}");
            }
            assert!(narrowest < wide.w, "{kind:?} {text}: the title gave way");
            // While the tab is renamed its field takes the badge's place.
            t[0].edit = Some(TabEdit::default());
            let l = build(&state(2400.0, 1.0, &t, &status), &mut Varied);
            assert!(!labels(&l.under).iter().any(|lb| lb.text == text), "{kind:?} {text}");
        }
    }
}

/// A tab waiting for the person is never out of sight without a word: its
/// own badge shows, or an orange dot on the chip or the "+N" that hides it.
/// The dot takes no room.
#[test]
fn a_hidden_tab_that_needs_you_leaves_a_dot() {
    let status = StatusInfo::default();
    let (mut on_chip, mut on_more, mut alone) = (0, 0, 0);
    for scale in [1.0f32, 2.0] {
        for (counts, active, waiting) in [((2, 2, 3), 0, 5), ((2, 2, 3), 0, 6), ((9, 0, 2), 1, 8), ((1, 1, 14), 2, 15), ((1, 1, 14), 15, 3)] {
            let plain = make_web(counts, active, 1, false);
            let mut t = plain.clone();
            t[waiting].badge = Some(Badge::NeedsYou);
            let kind = Hit::Group(t[waiting].kind);
            for w in (360..=2400).step_by(7) {
                let what = format!("scale {scale} {counts:?} active {active} waiting {waiting} width {w}");
                let l = build(&state(w as f32 * scale, scale, &t, &status), &mut Varied);
                let without = build(&state(w as f32 * scale, scale, &plain, &status), &mut Varied);
                let dots = |l: &Layout| -> Vec<Rect> {
                    let dot = |q: &Quad| (q.rect.w - 6.0 * scale).abs() < 0.01 && q.rect.h == q.rect.w && q.fill == ORANGE;
                    let quads = l.under.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q) } else { None });
                    quads.filter(|q| q.rect.y < TITLE_H * scale && dot(q)).map(|q| q.rect).collect()
                };
                assert!(dots(&without).is_empty(), "{what}: nothing waits");
                let found = dots(&l);
                if rect_of(&l, Hit::Tab(waiting)).is_some() {
                    assert!(found.is_empty(), "{what}: the tab has its badge");
                    continue;
                }
                let [dot] = found[..] else { panic!("{what}: {} dots", found.len()) };
                let more = l.hits.iter().find(|(_, h)| matches!(h, Hit::TabsMore(_))).map(|(r, _)| *r);
                let inside = |r: Rect| dot.x >= r.x && dot.x + dot.w <= r.x + r.w && dot.y >= r.y && dot.y + dot.h <= r.y + r.h;
                if t[waiting].kind != t[active].kind
                    && let Some(chip) = rect_of(&l, kind)
                {
                    assert!(inside(chip), "{what}: {dot:?} not on {chip:?}");
                    on_chip += 1;
                    if l.hits.len() == without.hits.len() {
                        assert_eq!(l.hits, without.hits, "{what}: the dot moved something");
                    }
                } else {
                    let more = more.unwrap_or_else(|| panic!("{what}: nothing to put the dot on"));
                    assert!(inside(more), "{what}: {dot:?} not on {more:?}");
                    on_more += 1;
                    alone += usize::from(rect_of(&l, Hit::Group(Kind::Session)).is_none());
                }
            }
        }
    }
    assert!(on_chip > 0 && on_more > 0 && alone > 0, "{on_chip} {on_more} {alone}");
}
