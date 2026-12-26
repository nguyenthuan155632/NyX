//! The status bar: its items and how they give way as room runs out.

use super::*;

/// One thing in the status bar.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item {
    /// The NyX mark.
    Logo,
    /// A thin vertical line between groups.
    Rule,
    /// The git branch, in a solid chip behind a branch icon.
    Branch(String),
    /// The program in the foreground: a dot and its name, in its colour.
    Agent(String, Rgba),
    Text(String, Font, Rgba),
    /// Voice: it listens, or is about to start or end. Never cut or dropped.
    /// `room` is kept for the words being `said`, however many there are; 0
    /// in a small bar.
    Voice { listening: bool, said: String, room: f32 },
    /// A percentage, as "7d ▭ 4%": name, bar (when there is room), value.
    Gauge { name: String, value: String, pct: f32 },
    /// The button of voice's language, by its code.
    Language { code: String, short: bool },
}

/// An item and where it stands when room runs out.
#[derive(Clone, Debug)]
struct Entry {
    item: Item,
    /// Part of a program's segment: cut or dropped before NyX's own items.
    segment: bool,
    /// Stays in the narrow bar.
    narrow: bool,
}

const fn entry(item: Item, segment: bool, narrow: bool) -> Entry {
    Entry { item, segment, narrow }
}

impl Item {
    fn text(&self) -> Option<&str> {
        match self {
            Item::Branch(t) | Item::Text(t, ..) => Some(t),
            _ => None,
        }
    }

    fn set_text(&mut self, text: String) {
        if let Item::Branch(t) | Item::Text(t, ..) = self {
            *t = text;
        }
    }

    fn font(&self) -> Font {
        match self {
            Item::Logo => Font::UiBold,
            Item::Branch(_) => Font::MonoBold,
            Item::Text(_, font, _) => *font,
            _ => Font::Mono,
        }
    }

    /// Width of what is around the item's text.
    fn chrome(&self, s: f32) -> f32 {
        match self {
            Item::Branch(_) => (2.0 * BRANCH_PAD + BRANCH_ICON + BRANCH_ICON_GAP) * s,
            _ => 0.0,
        }
    }

    fn width(&self, ui: &mut Ui, bars: bool) -> f32 {
        let (s, size) = (ui.s, STATUS_SIZE * ui.s);
        match self {
            Item::Logo => ui.width(LOGO, Font::UiBold, LOGO_SIZE * s),
            Item::Rule => ui.hair,
            Item::Branch(t) => self.chrome(s) + ui.width(t, Font::MonoBold, size),
            Item::Agent(t, _) => (DOT + DOT_GAP) * s + ui.width(t, Font::Mono, size),
            Item::Text(t, font, _) => ui.width(t, *font, size),
            Item::Voice { room, .. } if *room > 0.0 => spoken_x(ui) + room,
            Item::Voice { listening, .. } => ui.width(voice_mark(*listening).0, Font::Mono, size),
            Item::Language { code, short } => ui.width(&language_text(code, *short), Font::Mono, size),
            Item::Gauge { name, value, .. } => {
                let mut w = ui.width(value, Font::Mono, size);
                if !name.is_empty() {
                    w += ui.width(name, Font::Mono, size) + GAUGE_GAP * s;
                }
                if bars {
                    w += (GAUGE_W + GAUGE_GAP) * s;
                }
                w
            }
        }
    }
}

/// Space before item `i` of `items`: tight around the rule between the mark
/// and the branch chip, the same everywhere else.
fn gap_before(items: &[Entry], i: usize, s: f32) -> f32 {
    match i {
        0 => 0.0,
        1 if items[0].item == Item::Logo => 12.0 * s,
        2 if items[0].item == Item::Logo && matches!(items[2].item, Item::Branch(_)) => 4.0 * s,
        _ => STATUS_GAP * s,
    }
}

fn total_width(ui: &mut Ui, items: &[Entry], bars: bool) -> f32 {
    let mut w = 0.0;
    for i in 0..items.len() {
        w += gap_before(items, i, ui.s) + items[i].item.width(ui, bars);
    }
    w
}

/// The groups in one row, with a rule between those that have anything.
fn join(groups: Vec<Vec<Entry>>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for group in groups.into_iter().filter(|g| !g.is_empty()) {
        if !out.is_empty() {
            let (segment, narrow) = (group[0].segment, group.iter().any(|e| e.narrow));
            out.push(entry(Item::Rule, segment, narrow));
        }
        out.extend(group);
    }
    out
}

/// A segment's part with a percentage, as a gauge: "7d 4%" is the name
/// "7d" and the value "4%".
pub(super) fn gauge(part: &str) -> Option<Item> {
    let pct = percent(part)?;
    let end = part.find('%')?;
    let head = &part[..end];
    let start = head.len() - head.chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').count();
    let name = part[..start].trim().to_string();
    let value = format!("{}%{}", &part[start..end], &part[end + 1..]).trim().to_string();
    Some(Item::Gauge { name, value, pct })
}

/// A program's segment as groups: its texts, then its gauges. The first
/// part (its name) takes the accent. Text with right-to-left letters is
/// reordered when it is shaped, so parts placed by the width of the logical
/// text before them would land in the wrong place: such a segment is one
/// item, in one colour.
fn segment_groups(text: &str, accent: Rgba) -> [Vec<Entry>; 2] {
    if has_rtl(text) {
        let item = Item::Text(text.to_string(), Font::Mono, BAR_TEXT);
        return [vec![entry(item, true, true)], Vec::new()];
    }
    let (mut texts, mut gauges) = (Vec::new(), Vec::new());
    for (n, part) in text.split(SEGMENT_SEP).map(str::trim).filter(|p| !p.is_empty()).enumerate() {
        match gauge(part) {
            Some(g) => gauges.push(entry(g, true, true)),
            None => {
                let color = if n == 0 { accent } else { BAR_TEXT };
                texts.push(entry(Item::Text(part.to_string(), Font::Mono, color), true, n == 0));
            }
        }
    }
    [texts, gauges]
}

/// Makes `items` fit in `room` by cutting the texts `flexible` allows with
/// an ellipsis, the widest first. While that would leave one narrower than
/// `min`, the last item goes instead, if `droppable` allows; false if it
/// does not, with `items` as far as it got.
fn squeeze(
    ui: &mut Ui,
    items: &mut Vec<Entry>,
    room: f32,
    min: f32,
    flexible: fn(&Entry) -> bool,
    droppable: fn(&Entry) -> bool,
) -> bool {
    let size = STATUS_SIZE * ui.s;
    let cap = loop {
        while items.last().is_some_and(|e| e.item == Item::Rule) {
            items.pop();
        }
        if items.is_empty() {
            return true;
        }
        let mut fixed = total_width(ui, items, false);
        let mut texts = Vec::new();
        for e in items.iter().filter(|e| flexible(e)) {
            if let Some(t) = e.item.text() {
                let w = ui.width(t, e.item.font(), size);
                fixed -= w;
                texts.push(w);
            }
        }
        let cap = shrink_cap(&texts, room - fixed);
        let fits = if texts.is_empty() { fixed <= room + 0.5 } else { room - fixed >= 0.0 };
        if fits && (cap >= min || cap.is_infinite()) {
            break cap;
        }
        if !items.last().is_some_and(droppable) {
            return false;
        }
        items.pop();
    };
    for e in items.iter_mut().filter(|e| flexible(e)) {
        let font = e.item.font();
        if let Some(t) = e.item.text()
            && ui.width(t, font, size) > cap
        {
            let cut = ellipsize(ui, t, font, size, cap);
            e.item.set_text(cut);
        }
    }
    true
}

/// Where the bar is, at the bottom of the window.
pub(super) fn bar_rect(st: &UiState, s: f32) -> Rect {
    let margin = BAR_MARGIN * s;
    Rect::new(margin, st.height - (BAR_H + BAR_MARGIN) * s, (st.width - 2.0 * margin).max(0.0), BAR_H * s)
}

/// Status bar: a rounded bar floating over the bottom of the window. From
/// the left: the mark, facts about the focused pane (branch, foreground
/// program, last command, panes), then the segments programs set, their
/// percentages as gauges; readouts on the right. As room runs out the
/// gauges lose their bars, then long segment texts are cut and the last
/// dropped; when that is not enough the bar goes narrow: mark, branch and
/// each segment's name on the left, the percentages on the right. The
/// button of voice's language is last on the right: it is cut to its code
/// with the gauges' bars, goes before anything on the left is dropped, and in
/// the narrow bar it has only room to spare.
pub(super) fn status_bar(ui: &mut Ui, st: &UiState) {
    let s = ui.s;
    let bar = bar_rect(st, s);
    framed(&mut ui.under, bar, 10.0 * s, BAR_FILL, BAR_BORDER, ui.hair);
    let info = st.status;
    let cy = bar.y + bar.h / 2.0;

    // NyX's own words have the bar to themselves while they show.
    if let Some(says) = &info.says {
        let (x0, x1) = (bar.x + 14.0 * s, bar.x + bar.w - 16.0 * s);
        let mut items = vec![entry(Item::Logo, false, true), entry(Item::Text(says.clone(), Font::Mono, BAR_TEXT), true, true)];
        // But never hide that the microphone is on.
        if info.voice.as_ref().is_some_and(|v| v.listening) {
            items.insert(1, entry(Item::Voice { listening: true, said: String::new(), room: 0.0 }, false, true));
        }
        squeeze(ui, &mut items, x1 - x0, 0.0, |e| e.segment, |_| false);
        draw_left(ui, &items, x0, x1, cy, false);
        return;
    }

    let mut own = Vec::new();
    if let Some(b) = &info.branch {
        let text = if info.changed > 0 { format!("{b} ±{}", info.changed) } else { b.clone() };
        own.push(entry(Item::Branch(text), false, true));
    }
    if let Some(p) = &info.process {
        own.push(entry(Item::Agent(p.clone(), agent_color(p)), false, false));
    }
    if let Some((text, failed)) = &info.command {
        let color = if *failed { RED } else { BAR_MINT };
        own.push(entry(Item::Text(text.clone(), Font::Mono, color), false, false));
    }
    if info.pane_count > 1 {
        let text = format!("{} panes", info.pane_count);
        own.push(entry(Item::Text(text, Font::Mono, BAR_MUTED), false, false));
    }
    // Words that are typed in the terminal as they are said need none.
    let slot = if info.voice.as_ref().is_some_and(|v| v.bar) { spoken_room(ui, bar.w) } else { 0.0 };
    let voice = |v: &crate::voice::Shown| Item::Voice { listening: v.listening, said: v.partial.clone(), room: slot };
    let voice = info.voice.iter().map(|v| entry(voice(v), false, true)).collect();
    let mut groups = vec![vec![entry(Item::Logo, false, true)], voice, own];
    for (i, text) in info.segments.iter().enumerate() {
        groups.extend(segment_groups(text, SEGMENT_ACCENTS[i % SEGMENT_ACCENTS.len()]));
    }

    let mut readouts = Vec::new();
    if let Some((fill, blur)) = info.glass {
        for text in [format!("fill {:.0}%", fill * 100.0), format!("blur {blur:.0}px")] {
            readouts.push(entry(Item::Text(text, Font::Mono, BAR_MUTED), false, false));
        }
    }
    if info.cols > 0 && info.lines > 0 {
        let text = format!("{}×{}", info.cols, info.lines);
        readouts.push(entry(Item::Text(text, Font::Mono, BAR_MUTED), false, false));
    }
    let text = format!("{:.2} ms", info.frame_ms);
    readouts.push(entry(Item::Text(text, Font::Mono, BAR_MINT), false, false));
    if let Some(code) = &info.language {
        readouts.push(entry(Item::Language { code: code.clone(), short: false }, false, false));
    }

    // Inside the bar: the mark's own inset on the left, the last readout's
    // on the right, and at least a gap between the two sides.
    let (x0, x1) = (bar.x + 14.0 * s, bar.x + bar.w - 16.0 * s);
    let room = x1 - x0 - STATUS_GAP * s;
    let mut right_w = total_width(ui, &readouts, false);
    let (mut left, mut right, mut bars) = (join(groups.clone()), readouts, true);
    let min = MIN_SEGMENT * s;
    let is_gauge = |e: &Entry| matches!(e.item, Item::Gauge { .. });
    if total_width(ui, &left, true) + right_w > room {
        bars = false;
        if let Some(Entry { item: Item::Language { short, .. }, .. }) = right.last_mut() {
            *short = true;
            right_w = total_width(ui, &right, false);
        }
        // A percentage is not given up for the room it takes here: the
        // narrow bar keeps it.
        let cut: fn(&Entry) -> bool = |e| e.segment;
        let dropped: fn(&Entry) -> bool = |e| e.segment && !matches!(e.item, Item::Gauge { .. });
        let whole = left.clone();
        let mut fits = squeeze(ui, &mut left, room - right_w, min, cut, dropped);
        // The language button goes before anything on the left does.
        let mut language = None;
        if !fits || left.len() < whole.len() {
            language = right.pop_if(|e| matches!(e.item, Item::Language { .. }));
            if language.is_some() {
                left = whole;
                right_w = total_width(ui, &right, false);
                fits = squeeze(ui, &mut left, room - right_w, min, cut, dropped);
            }
        }
        if !fits {
            // Narrow: what must stay on the left, the percentages on the right.
            let kept = |g: Vec<Entry>| g.into_iter().filter(|e| e.narrow).collect::<Vec<_>>();
            let (gauges, rest): (Vec<Vec<Entry>>, Vec<Vec<Entry>>) =
                groups.into_iter().map(kept).partition(|g| g.iter().any(is_gauge));
            left = join(rest);
            right = gauges.into_iter().flatten().collect();
            right.extend(language);
            if total_width(ui, &left, false) + total_width(ui, &right, false) > room {
                right.pop_if(|e| matches!(e.item, Item::Language { .. }));
            }
            // The mark, and that of voice.
            let first = left.iter().position(is_voice).map_or(1, |i| i + 1);
            // The right side gives way first, from its left end, then the left.
            while !right.is_empty()
                && total_width(ui, &right, false) + total_width(ui, &left[..first], false) > room
            {
                right.remove(0);
            }
            let left_room = room - total_width(ui, &right, false);
            squeeze(ui, &mut left, left_room, min, |_| true, |e| !is_voice(e));
        }
    }

    let mut x = x1 - total_width(ui, &right, bars);
    if x >= x0 {
        for i in 0..right.len() {
            x += gap_before(&right, i, s);
            x += draw_item(ui, &right[i].item, x, cy, bars, x1);
        }
    }
    let limit = x1 - total_width(ui, &right, bars) - STATUS_GAP * s;
    draw_left(ui, &left, x0, limit, cy, bars);
    // In a small bar, what is being said has the room that is left, so that
    // nothing moves or goes for it as it grows.
    if let Some(voice) = info.voice.as_ref().filter(|v| v.bar && slot == 0.0 && v.listening && !v.partial.is_empty()) {
        let x = x0 + total_width(ui, &left, bars) + STATUS_GAP * s;
        let room = (limit - x).min(SPOKEN_MOST * bar.w);
        if room >= min {
            draw_spoken(ui, &voice.partial, (x, cy), room);
        }
    }
}

fn is_voice(e: &Entry) -> bool {
    matches!(e.item, Item::Voice { .. })
}

/// Draws `items` from `x` on, those that fit before `limit`.
fn draw_left(ui: &mut Ui, items: &[Entry], mut x: f32, limit: f32, cy: f32, bars: bool) {
    for i in 0..items.len() {
        x += gap_before(items, i, ui.s);
        let w = items[i].item.width(ui, bars);
        if x + w > limit + 0.5 {
            break;
        }
        x += draw_item(ui, &items[i].item, x, cy, bars, limit);
    }
}

/// Draws `item` with its left edge at `x`, centred on `cy`; returns its width.
fn draw_item(ui: &mut Ui, item: &Item, x: f32, cy: f32, bars: bool, limit: f32) -> f32 {
    let (s, size) = (ui.s, STATUS_SIZE * ui.s);
    let w = item.width(ui, bars);
    let max = Some(limit - x);
    match item {
        Item::Logo => {
            // Pressed into the bar: dark letters, a dark edge above and a
            // lit one below.
            let style = |color| (Font::UiBold, LOGO_SIZE * s, color);
            label(&mut ui.under, x, cy - ui.hair, LOGO, style(rgb(0x000000, 0.6)), max);
            label(&mut ui.under, x, cy + ui.hair, LOGO, style(white(0.18)), max);
            label(&mut ui.under, x, cy, LOGO, style(rgb(0x15171D, 1.0)), max);
        }
        Item::Rule => {
            let h = 16.0 * s;
            quad(&mut ui.under, Rect::new(x, cy - h / 2.0, ui.hair, h), 0.0, BAR_RULE);
        }
        Item::Branch(text) => {
            let h = 26.0 * s;
            quad(&mut ui.under, Rect::new(x, cy - h / 2.0, w, h), 7.0 * s, BAR_MINT);
            let ix = x + BRANCH_PAD * s;
            branch_icon(&mut ui.under, ix, cy - BRANCH_ICON * s / 2.0, s, BAR_INK);
            let tx = ix + (BRANCH_ICON + BRANCH_ICON_GAP) * s;
            label(&mut ui.under, tx, cy, text.as_str(), (Font::MonoBold, size, BAR_INK), max);
        }
        Item::Agent(text, color) => {
            let d = DOT * s;
            quad(&mut ui.under, Rect::new(x, cy - d / 2.0, d, d), d / 2.0, *color);
            let tx = x + (DOT + DOT_GAP) * s;
            label(&mut ui.under, tx, cy, text.as_str(), (Font::Mono, size, *color), max);
        }
        Item::Text(text, font, color) => {
            label(&mut ui.under, x, cy, text.as_str(), (*font, size, *color), max);
        }
        Item::Voice { listening, said, room } => {
            let (text, color) = voice_mark(*listening);
            label(&mut ui.under, x, cy, text, (Font::Mono, size, color), max);
            if *room > 0.0 && !said.is_empty() {
                let x = x + spoken_x(ui);
                draw_spoken(ui, said, (x, cy), *room);
            }
        }
        Item::Language { code, short } => draw_language(ui, language_text(code, *short), (x, cy), w),
        Item::Gauge { name, value, pct } => {
            let color = if *pct >= GAUGE_HOT { ORANGE } else { BAR_MINT };
            let mut gx = x;
            if !name.is_empty() {
                label(&mut ui.under, gx, cy, name.as_str(), (Font::Mono, size, BAR_MUTED), max);
                gx += ui.width(name, Font::Mono, size) + GAUGE_GAP * s;
            }
            if bars {
                let (gw, gh) = (GAUGE_W * s, 6.0 * s);
                let track = Rect::new(gx, cy - gh / 2.0, gw, gh);
                quad(&mut ui.under, track, gh / 2.0, BAR_TRACK);
                // Never so short that the rounded ends eat it.
                let filled = (gw * pct.clamp(0.0, 100.0) / 100.0).max(3.0 * s).min(gw);
                quad(&mut ui.under, Rect { w: filled, ..track }, gh / 2.0, color);
                gx += gw + GAUGE_GAP * s;
            }
            label(&mut ui.under, gx, cy, value.as_str(), (Font::Mono, size, color), max);
        }
    }
    w
}

/// The git branch pictogram, 14 design pixels square with its top-left
/// corner at (`x`, `y`): a trunk between two commits, and a third commit
/// joined to it from the side.
fn branch_icon(out: &mut Vec<Prim>, x: f32, y: f32, s: f32, c: Rgba) {
    // Drawn on a 24 unit grid, like the design's.
    let u = BRANCH_ICON * s / 24.0;
    let (line, d) = (2.4 * u, 7.4 * u);
    let at = |cx: f32, cy: f32, w: f32, h: f32| Rect::new(x + cx * u - w / 2.0, y + cy * u - h / 2.0, w, h);
    for (cx, cy) in [(6.0, 5.0), (6.0, 19.0), (18.0, 8.0)] {
        framed(out, at(cx, cy, d, d), d / 2.0, NONE, c, line);
    }
    quad(out, at(6.0, 12.0, line, 9.0 * u), 0.0, c);
    quad(out, at(18.0, 12.75, line, 4.5 * u), 0.0, c);
    quad(out, at(12.0, 15.0, 12.0 * u + line, line), line / 2.0, c);
}

/// Colour of the foreground program's dot and name: a coding agent wears
/// its own (orange for claude, teal for codex), other programs blue.
pub(super) fn agent_color(process: &str) -> Rgba {
    match process {
        "claude" => rgb(0xF2A184, 1.0),
        "codex" => rgb(0x4FD1B0, 1.0),
        _ => BLUE,
    }
}

/// Whether `text` has right-to-left letters (Hebrew, Arabic, Syriac, Thaana,
/// N'Ko and the like) or explicit right-to-left marks.
pub(super) fn has_rtl(text: &str) -> bool {
    !text.is_ascii()
        && text.chars().any(|c| {
            matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF
                | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF | 0x200F | 0x202B | 0x202E | 0x2067)
        })
}

/// Separator between the parts of a program's status segment.
const SEGMENT_SEP: &str = " · ";
/// Colour of the name of the first, second, ... program segment.
pub(super) const SEGMENT_ACCENTS: [Rgba; 4] = [rgb(0xF0C674, 1.0), BLUE, VIOLET, BAR_MINT];

/// The number before a `%` in `part`, as in "ctx 51%" or "5h 6.5%".
pub(super) fn percent(part: &str) -> Option<f32> {
    let head = &part[..part.find('%')?];
    let start = head
        .rfind(|c: char| !c.is_ascii_digit() && c != '.')
        .map_or(0, |i| i + head[i..].chars().next().map_or(1, char::len_utf8));
    head[start..].parse().ok()
}
