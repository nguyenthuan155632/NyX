//! Property tests of the tab bar's two trays: a text measurer whose
//! widths vary by character, widths from 360 to 2000 CSS px, scales 1 to
//! 3, 0 to 40 tabs of each group, odd titles, a rename field in either
//! tray. The sweeps step through the widths; `NYX_FULL_SWEEP=1` (with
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

struct Fake6;
impl Measure for Fake6 {
    fn text_width(&mut self, text: &str, _font: Font, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.6
    }
}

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
            }
        })
        .collect()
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
        watermark: true,
        sidebar: None,
        git: None,
        hover: Hit::None,
        tab_scroll: 0,
        reveal_active: true,
        recent: [None; 2],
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
    matches!(h, Hit::Tab(_) | Hit::TabClose(_) | Hit::TabsMore(_) | Hit::Group(_) | Hit::NewTab | Hit::NewFile | Hit::Rename)
}

/// Everything wrong with one layout of the tab bar; the active tab must
/// show when `reveal`.
fn problems(l: &Layout, t: &[TabInfo], scale: f32, width: f32, reveal: bool, m: &mut dyn Measure) -> Vec<String> {
    let mut bad = Vec::new();
    let start = TABS_X * scale;
    let limit = [Hit::GitButton, Hit::HistoryButton, Hit::FinderButton, Hit::WatermarkButton, Hit::SplitButton, Hit::GlassButton]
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
    let counts = [Kind::Session, Kind::File].map(|k| t.iter().filter(|x| x.kind == k).count());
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
    let folded: usize = [Kind::Session, Kind::File]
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
                        st.recent = [Some((variant * 3) % (ns + nf)), Some((variant * 5) % (ns + nf))];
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
            let mut st = state(1000.0, 2.0, &t, &status);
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
        let mut st = state(1000.0, 2.0, &t, &status);
        st.tab_scroll = if active == group[0] { group.len() - 1 } else { 0 };
        st.reveal_active = false;
        let shown = |l: &Layout| l.hits.iter().any(|(_, h)| *h == Hit::Tab(active));
        assert!(!shown(&build(&st, &mut Fake6)), "{ns}+{nf} active {active}");
        st.reveal_active = true;
        assert!(shown(&build(&st, &mut Fake6)), "{ns}+{nf} active {active}");
    }
}
