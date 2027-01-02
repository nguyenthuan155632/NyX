//! The title bar: its chips, buttons and icons, the field of a tab being
//! renamed, and the watermark.

use std::borrow::Cow;

use super::*;

/// Draws the title bar; returns the first tab shown.
pub(super) fn title_bar(ui: &mut Ui, st: &UiState) -> usize {
    let s = ui.s;
    let bar = Rect::new(0.0, 0.0, st.width, TITLE_H * s);
    // A dark wash under the light veil, so what shows through the glass does
    // not crowd the tabs.
    quad(&mut ui.under, bar, 0.0, rgb(0x060912, 0.3));
    quad(&mut ui.under, bar, 0.0, white(0.045));
    quad(&mut ui.under, Rect::new(0.0, bar.h - ui.hair, st.width, ui.hair), 0.0, white(0.08));
    ui.hits.push((bar, Hit::TitleBar));
    let cy = bar.h / 2.0;

    // Right cluster from the right edge: menu, phone, glass, split, watermark, the
    // browser workers' chip while there are any, then the Files, History, Git,
    // Web and Pilot chips. Their words show only while all of them fit beside
    // the tabs, and go first, down to a letter each. Then the last four chips go, the
    // Pilot chip first, as soon as the tabs would show less beside them. In a
    // narrow window the ones that would reach the tabs' start are left out, from
    // the Files chip on; so are more of them while the tabs left would not even
    // show the active tab and "+N". The phone is beside the menu, so that it is
    // there in the narrowest window: it says whether phones can reach this Mac.
    let menu = Rect::new(st.width - 44.0 * s, cy - 15.0 * s, 30.0 * s, 30.0 * s);
    let phone = Rect { x: menu.x - 36.0 * s, ..menu };
    let glass = Rect { x: phone.x - 36.0 * s, ..menu };
    let split = Rect { x: glass.x - 36.0 * s, ..glass };
    let mark = Rect { x: split.x - 36.0 * s, ..glass };
    // Lit while what they show is there; `None` for one that does nothing.
    let of = [
        (Action::ToggleFinder, Hit::FinderButton, Some(st.finder.is_some())),
        (Action::ToggleHistory, Hit::HistoryButton, Some(st.history.is_some())),
        (Action::ToggleGit, Hit::GitButton, Some(st.git.is_some())),
        (Action::ToggleWebPanes, Hit::WebButton, st.web),
        (Action::TogglePilot, Hit::PilotToggle, Some(st.pilot.is_some())),
    ];
    let mut chips = |form: Form| {
        let mut next = Rect::new(mark.x, cy - 13.0 * s, 0.0, 26.0 * s);
        let workers = st.workers.map(|w| workers::Chip::new(ui, next, w, form == Form::Word));
        next = workers.as_ref().map_or(next, |chip| chip.rect);
        let chips = of.map(|(action, hit, lit)| {
            let chip = Chip::new(ui, next, action, hit, lit, form);
            next = chip.rect;
            chip
        });
        (workers, chips)
    };
    let (worded, lettered, plain) = (chips(Form::Word), chips(Form::Letter), chips(Form::Keys));
    // Those before the five chips.
    let first = 5 + usize::from(st.workers.is_some());
    let row = |(workers, chips): &(Option<workers::Chip>, [Chip; 5])| -> Vec<Rect> {
        [menu, phone, glass, split, mark].into_iter().chain(workers.iter().map(|c| c.rect)).chain(chips.iter().map(|c| c.rect)).collect()
    };
    let fits = |r: &Rect| r.x >= TABS_X * s;
    let tabs = tabbar::TabBar::new(ui, st);
    let room = |buttons: &[Rect]| buttons.iter().map(|r| r.x).fold(st.width, f32::min) - 14.0 * s - TABS_X * s;
    let buttons = row(&worded);
    let whole = tabs.plan(ui, room(&buttons));
    let base = tabs.plan(ui, room(&row(&plain)[..=first]));
    let words = buttons.iter().all(fits) && whole.same(&base) && !whole.crowded(st.tabs.len(), s);
    // The keys alone are for the Files chip where a letter would take from the
    // tabs. No other has room there, so no two are to be told apart by a sign.
    let short = row(&lettered);
    let letters = fits(&short[first]) && tabs.plan(ui, room(&short[..=first])).same(&base);
    let ((workers, chips), buttons) = match (words, letters) {
        (true, _) => (&worded, buttons),
        (_, true) => (&lettered, short),
        _ => (&plain, row(&plain)),
    };
    let mut shown = buttons.iter().take_while(|r| fits(r)).count();
    let mut plan = tabs.plan(ui, room(&buttons[..shown]));
    // The last four chips never take room from the tabs: they show only in
    // room the tabs leave, when they look the same without them.
    while shown > first + 1 && !plan.same(&base) {
        shown -= 1;
        plan = tabs.plan(ui, room(&buttons[..shown]));
    }
    while shown > 0 && plan.crowded(st.tabs.len(), s) {
        shown -= 1;
        plan = tabs.plan(ui, room(&buttons[..shown]));
    }
    // The Review chip comes and goes with the reviews, so nothing moves for
    // it: it is left of the others, in room the tabs leave. Without that one
    // of the last four goes for it, as it tells of something new. While findings
    // are open that is more than any shortcut says, and the Files chip goes for it
    // too.
    let mut review = None;
    if let Some(found) = st.review.filter(|_| shown > 0) {
        let lit = st.git.is_some_and(|g| g.section == crate::gitpanel::Section::Review);
        let least = shown.min(if found > 0 { first } else { first + 1 });
        // Beside letters it can be one too, and at last goes without its number.
        let forms = (least..=shown).rev().flat_map(|keep| [(keep, false, found), (keep, true, found)]).chain([(least, true, 0)]);
        for (keep, letter, found) in forms.filter(|form| !(words && form.1)) {
            let chip = Chip::review(ui, buttons[keep - 1], (found, letter), lit);
            // In the place of those that go for it, it takes nothing from the tabs.
            let inside = chip.rect.x >= buttons[shown - 1].x;
            if fits(&chip.rect) && (inside || tabs.plan(ui, room(&[chip.rect])).same(&plan)) {
                (review, shown) = (Some(chip), keep);
                break;
            }
        }
    }
    // So is the one of the Council, left of that. It outlasts some of the last
    // four as well while it waits for the person, unless Review is there.
    let mut council = None;
    if let Some(v) = st.council.filter(|_| shown > 0) {
        let need = v.head.needs_you;
        let least = if need && review.is_none() { shown.min(first + 1) } else { shown };
        let forms = (least..=shown).rev().flat_map(|keep| [2, 1, 0].map(|form| (keep, form)));
        for (keep, form) in forms.filter(|(_, form)| !(words && *form == 0)) {
            let next = review.as_ref().map_or(buttons[keep - 1], |chip| chip.rect);
            let chip = Chip::council(ui, next, form, (v.form != council::Form::Rest, need));
            let inside = chip.rect.x >= review.as_ref().map_or(buttons[shown - 1], |chip| chip.rect).x;
            if fits(&chip.rect) && (inside || tabs.plan(ui, room(&[chip.rect])).same(&plan)) {
                (council, shown) = (Some(chip), keep);
                break;
            }
        }
    }
    for chip in chips.iter().take(shown.saturating_sub(first)).chain(&review).chain(&council).rev() {
        chip.draw(ui);
    }
    if let Some(chip) = workers.as_ref().filter(|_| shown >= first) {
        chip.draw(ui);
    }
    if shown >= 5 {
        let c = icon_button(ui, mark, Hit::WatermarkButton, st.watermark);
        watermark_icon(ui, mark, c);
    }
    if shown >= 4 {
        let c = icon_button(ui, split, Hit::SplitButton, false);
        split_icon(&mut ui.under, split, s, c);
    }
    if shown >= 3 {
        let c = icon_button(ui, glass, Hit::GlassButton, st.glass.is_some());
        glass_icon(&mut ui.under, glass, s, c);
    }
    if shown >= 2 {
        let c = icon_button(ui, phone, Hit::PhoneButton, st.phone.is_some());
        phone_icon(&mut ui.under, phone, s, c);
    }
    if shown >= 1 {
        let c = icon_button(ui, menu, Hit::MenuButton, st.popup.is_some_and(|p| matches!(p.target, crate::popup::Kind::Commands { .. })));
        menu_icon(&mut ui.under, menu, s, c);
    }
    let side = Rect { x: SIDEBAR_X * s, ..glass };
    let c = icon_button(ui, side, Hit::SidebarButton, st.sidebar.is_some());
    sidebar::icon(&mut ui.under, side, s, c, st.sidebar.is_some());

    tabs.draw(ui, &plan, cy, TABS_X * s)
}

/// What a chip shows before its keys.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Word,
    /// The first of it. No two chips begin alike.
    Letter,
    Keys,
}

/// A chip of the title bar: a word, as far as there is room for it, and keys.
#[derive(Clone)]
struct Chip {
    rect: Rect,
    /// "" when it shows only the keys.
    word: &'static str,
    keys: Cow<'static, str>,
    /// Where the keys start, from the chip's left edge.
    keys_x: f32,
    hit: Hit,
    /// `None`: it does nothing now.
    lit: Option<bool>,
    /// It waits for the person.
    need: bool,
}

impl Chip {
    /// Left of `next`.
    fn new(ui: &mut Ui, next: Rect, action: Action, hit: Hit, lit: Option<bool>, form: Form) -> Chip {
        let word = chip_word(action);
        let word = match form {
            Form::Word => word,
            // Pilot has the P.
            Form::Letter => &word[..1],
            Form::Keys => "",
        };
        Chip::of(ui, next, (word, keys(action).into()), hit, lit)
    }

    /// The one of the reviews: how many findings are left, for its keys.
    fn review(ui: &mut Ui, next: Rect, (found, letter): (usize, bool), lit: bool) -> Chip {
        let count = if found == 0 { String::new() } else { found.to_string() };
        Chip::of(ui, next, (if letter { "R" } else { "Review" }, count.into()), Hit::ReviewButton, Some(lit))
    }

    /// The one of the Council: 2 says that it is new, 1 is a word, 0 a letter.
    fn council(ui: &mut Ui, next: Rect, form: u8, (lit, need): (bool, bool)) -> Chip {
        let word = match form {
            2 => "Council preview",
            1 => chip_word(Action::ToggleCouncil),
            _ => "C",
        };
        let hit = Hit::Council(council::CouncilHit::Chip);
        Chip { need, ..Chip::of(ui, next, (word, keys(Action::ToggleCouncil).into()), hit, Some(lit)) }
    }

    fn of(ui: &mut Ui, next: Rect, (word, keys): (&'static str, Cow<'static, str>), hit: Hit, lit: Option<bool>) -> Chip {
        let s = ui.s;
        let keys_x = if word.is_empty() { 10.0 * s } else { 16.0 * s + ui.width(word, Font::UiMedium, CHIP_SIZE * s) };
        let after = if keys.is_empty() { 4.0 * s } else { ui.width(&keys, Font::UiMedium, CHIP_SIZE * s) + 10.0 * s };
        let w = keys_x + after;
        Chip { rect: Rect::new(next.x - 6.0 * s - w, next.y, w, next.h), word, keys, keys_x, hit, lit, need: false }
    }

    fn draw(&self, ui: &mut Ui) {
        let (s, r) = (ui.s, self.rect);
        let orange = council::colors::DARK.need;
        let (fill, color, keys) = match (self.lit, ui.hover == self.hit) {
            (_, hov) if self.need => ([orange[0], orange[1], orange[2], if hov { 0.24 } else { 0.18 }], orange, orange),
            (Some(true), hov) => (mint(if hov { 0.22 } else { 0.16 }), MINT, mint(0.7)),
            (Some(false), true) => (white(0.12), BRIGHT, CHIP),
            (Some(false), false) => (white(0.08), CHIP, MUTED),
            (None, _) => (white(0.04), white(0.3), white(0.3)),
        };
        let cy = r.y + r.h / 2.0;
        quad(&mut ui.under, r, 8.0 * s, fill);
        // Alone, the keys are what the chip says.
        let keys_color = if self.word.is_empty() { color } else { keys };
        if !self.word.is_empty() {
            label(&mut ui.under, r.x + 10.0 * s, cy, self.word, (Font::UiMedium, CHIP_SIZE * s, color), None);
        }
        if !self.keys.is_empty() {
            label(&mut ui.under, r.x + self.keys_x, cy, self.keys.as_ref(), (Font::UiMedium, CHIP_SIZE * s, keys_color), None);
        }
        ui.hits.push((r, self.hit));
    }
}

/// The menu button's icon: three lines.
fn menu_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    for dy in [-4.5, 0.0, 4.5] {
        quad(out, Rect::new(cx - 7.0 * s, cy + (dy - 0.7) * s, 14.0 * s, 1.4 * s), 0.7 * s, c);
    }
}

fn icon_button(ui: &mut Ui, r: Rect, hit: Hit, active: bool) -> Rgba {
    ui.hits.push((r, hit));
    let hov = ui.hover == hit;
    if !active && !hov {
        return ICON;
    }
    quad(&mut ui.under, r, 8.0 * ui.s, white(if hov { 0.12 } else { 0.08 }));
    BRIGHT
}

/// The watermark button's icon: the mark's first letter in a rounded frame.
fn watermark_icon(ui: &mut Ui, r: Rect, c: Rgba) {
    let s = ui.s;
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let side = 14.0 * s;
    framed(&mut ui.under, Rect::new(cx - side / 2.0, cy - side / 2.0, side, side), 3.6 * s, NONE, c, 1.4 * s);
    let (letter, size) = (&LOGO[..1], 9.0 * s);
    let w = ui.width(letter, Font::UiBold, size);
    label(&mut ui.under, cx - w / 2.0, cy, letter, (Font::UiBold, size, c), None);
}

/// The NyX mark pressed into the background, in the middle of the area the
/// panes share. Drawn behind the cells, so text and coloured backgrounds
/// cover it.
pub(super) fn watermark(st: &UiState, s: f32) -> Option<Watermark> {
    let c = pane_area(st, s);
    // The design's 200px letters in a 1098 by 732 area; none in an area
    // too small to hold them.
    let size = (c.w * 0.182).min(c.h * 0.273).floor();
    if size < 28.0 * s {
        return None;
    }
    let (x, y) = ((c.x + c.w / 2.0).round(), (c.y + c.h / 2.0).round());
    Some(Watermark { x, y, text: LOGO, size })
}

/// The design's 16px "split right" icon: rounded frame with a vertical bar.
fn split_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    let (x, y) = (r.x + 7.0 * s, r.y + 7.0 * s);
    framed(out, Rect::new(x + 1.3 * s, y + 1.8 * s, 13.4 * s, 12.4 * s), 2.7 * s, NONE, c, 1.4 * s);
    quad(out, Rect::new(x + 7.8 * s, y + 2.5 * s, 1.4 * s, 11.0 * s), 0.0, c);
}

/// A phone, upright, with the bar at the foot of its screen.
fn phone_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    framed(out, Rect::new(cx - 4.7 * s, cy - 7.2 * s, 9.4 * s, 14.4 * s), 2.4 * s, NONE, c, 1.4 * s);
    quad(out, Rect::new(cx - 1.7 * s, cy + 3.6 * s, 3.4 * s, 1.4 * s), 0.7 * s, c);
}

/// The design's 16px glass icon: a ring with its right half filled.
fn glass_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let outer = 6.3 * s;
    framed(
        out,
        Rect::new(cx - outer, cy - outer, 2.0 * outer, 2.0 * outer),
        outer,
        NONE,
        c,
        1.4 * s,
    );
    // Quads cannot draw a half disc, so stack horizontal strips.
    const STRIPS: usize = 8;
    let rad = 5.6 * s;
    let step = 2.0 * rad / STRIPS as f32;
    for k in 0..STRIPS {
        let y0 = -rad + k as f32 * step;
        let mid = y0 + step / 2.0;
        let w = (rad * rad - mid * mid).max(0.0).sqrt();
        quad(out, Rect::new(cx, cy + y0, w, step), 0.0, c);
    }
}

/// More characters than any field shows: no more of a text is measured, as a
/// page can give itself an address of any length.
pub(super) const FIELD_CHARS: usize = 1024;

/// Where the text of a field starts to show, `before` being what is before
/// the caret: characters are dropped from the front until the caret fits in
/// `max`.
fn field_start(ui: &mut Ui, before: &str, (font, size): (Font, f32), max: f32) -> usize {
    let far = before.char_indices().rev().nth(FIELD_CHARS - 1).map_or(0, |(i, _)| i);
    if far == 0 && ui.width(before, font, size) <= max {
        return 0;
    }
    let starts: Vec<usize> = before[far..].char_indices().map(|(i, _)| far + i).collect();
    let drop = starts.partition_point(|&i| ui.width(&before[i..], font, size) > max);
    starts.get(drop).copied().unwrap_or(before.len())
}

/// The text field of a tab being renamed, in `field`: the text from where
/// the caret stays in view, the selection or the composition marked, the
/// caret.
pub(super) fn tab_field(ui: &mut Ui, e: &TabEdit, field: Rect, size: f32) {
    let s = ui.s;
    framed(&mut ui.under, field, 6.0 * s, rgb(0x0B0F19, 0.55), mint(0.55), ui.hair);
    ui.hits.push((field, Hit::Rename));
    let (x0, room) = (field.x + 5.0 * s, (field.w - 10.0 * s).max(0.0));
    let cy = field.y + field.h / 2.0;
    let caret = e.caret.min(e.text.len());
    let start = field_start(ui, &e.text[..caret], (Font::UiMedium, size), room - 2.0 * s);
    // An address can be far longer than what a field shows of it.
    let end = e.text[start..].char_indices().nth(FIELD_CHARS).map_or(e.text.len(), |(i, _)| start + i).max(caret);
    let shown = &e.text[start..end];
    let x_of = |ui: &mut Ui, at: usize| x0 + ui.width(&e.text[start..at.max(start)], Font::UiMedium, size).min(room);
    if e.selected && !shown.is_empty() {
        let w = ui.width(shown, Font::UiMedium, size).min(room);
        quad(&mut ui.under, Rect::new(x0 - 1.0 * s, cy - 8.0 * s, w + 2.0 * s, 16.0 * s), 3.0 * s, mint(0.32));
    }
    if let Some((a, b)) = e.preedit.filter(|&(a, b)| a <= b && b <= e.text.len()) {
        let (xa, xb) = (x_of(ui, a), x_of(ui, b));
        quad(&mut ui.under, Rect::new(xa, cy + 7.0 * s, (xb - xa).max(0.0), 1.0 * s), 0.0, BRIGHT);
    }
    label(&mut ui.under, x0, cy, shown, (Font::UiMedium, size, BRIGHT), Some(room));
    let cx = x_of(ui, caret);
    let caret = Rect::new(cx, cy - 8.0 * s, 1.5 * s, 16.0 * s);
    quad(&mut ui.under, caret, 0.0, MINT);
    ui.caret = Some(caret);
}

/// An 8px "×" made of two diagonal strokes, centred in `r`.
pub(super) fn close_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    // Quads are axis-aligned, so step small squares along both diagonals.
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (half, dot) = (3.5 * s, 1.4 * s);
    const STEPS: usize = 9;
    for k in 0..STEPS {
        let t = -half + 2.0 * half * k as f32 / (STEPS - 1) as f32;
        for (x, y) in [(cx + t, cy + t), (cx + t, cy - t)] {
            let d = Rect::new(x - dot / 2.0, y - dot / 2.0, dot, dot);
            quad(out, d, dot / 2.0, c);
        }
    }
}
