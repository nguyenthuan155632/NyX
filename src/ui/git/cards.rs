//! The blocks screens put in their lists (`Block`): the Overview's branch
//! card, a card's title line with its buttons, a multi-line text field,
//! a notice inside a card. Each is drawn whole in the rect its row gets,
//! from the design's sizes; buttons hit as `GitAction(action)`.

use super::widgets::{
    self, BORDER, ButtonSize, DIM, DIM_RAISED, MINT, SELECTED_BORDER, SURFACE_2, TEXT, TEXT_2, WINDOW, framed, quad, text, text_cut,
};
use super::{ActionView, Block, BlockView, ButtonView, ChipView, Hint, Icon, Span, Tone};
use crate::gitpanel::ROW_GAP;
use crate::gitpanel::textarea::TextAreaView;
use crate::scene::{Font, Prim, Rect, rgb};
use crate::ui::{Hit, Ui};

/// Padding inside a card, around rows put in it (`RowView::InCard`).
pub const CARD_PAD: f32 = 12.0;
/// The branch card's padding and the room between its lines.
pub const BRANCH_PAD: f32 = 14.0;
pub const BRANCH_GAP: f32 = 10.0;
/// A card's title line with its padding over it and the room under it.
pub const HEAD_H: f32 = 12.0 + 28.0 + 8.0;
/// A line of the text field.
pub const FIELD_LINE: f32 = 18.0;
/// Room left for the caret before an empty field's placeholder.
pub const CARET_ROOM: f32 = 4.0;

/// The card of the current branch: its name and chip, Pull and Push, how
/// far it is from its upstream, its base, and notes (an operation in
/// progress, why a button is off).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BranchCard {
    /// The branch, or the commit of a detached HEAD.
    pub name: String,
    /// "current", or "detached".
    pub chip: Option<ChipView>,
    pub buttons: Vec<ActionView>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    /// After the counts: the upstream's name, or why there is none.
    pub upstream: Vec<Span>,
    pub base: Option<String>,
    /// What GitHub says of the branch (its pull request, its checks), on
    /// the base's line. Empty until the panel reads GitHub.
    pub github: Vec<ChipView>,
    /// The screen's action that opens the pull request of the first of
    /// `github`: that chip takes a click.
    pub pr_action: Option<u8>,
    /// Lines under the rest: an icon in a tone and what to know.
    pub notes: Vec<(Icon, Tone, String)>,
}

impl BranchCard {
    pub fn height(&self) -> f32 {
        let mut h = 2.0 * BRANCH_PAD + 28.0 + BRANCH_GAP + 18.0;
        if self.base.is_some() || !self.github.is_empty() {
            h += BRANCH_GAP + 20.0;
        }
        h + self.notes.len() as f32 * (BRANCH_GAP + 18.0)
    }
}

/// A card's title line: the title, a dim line beside it, buttons right.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardHead {
    pub title: String,
    pub sub: String,
    pub buttons: Vec<ActionView>,
}

/// A multi-line text field with a button under it (the commit message and
/// Commit ⌘↩).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldView {
    pub area: TextAreaView,
    pub placeholder: String,
    pub focused: bool,
    /// Lines of room in the field.
    pub rows: usize,
    /// What a click on the field does.
    pub action: u8,
    /// The button under it, at the right.
    pub button: Option<ActionView>,
    /// Left of the button: why it is off, or the keys that work.
    pub note: Option<String>,
    pub hints: Vec<Hint>,
    /// Its text (and placeholder) in the mono font: a commit message. Else
    /// the interface font, as comments, descriptions and titles are.
    pub mono: bool,
}

impl FieldView {
    /// The field's height with its button line, as a block in a card.
    pub fn height(rows: usize) -> f32 {
        4.0 + rows.max(1) as f32 * FIELD_LINE + 14.0 + 8.0 + 28.0 + 10.0
    }
}

/// Draw block `b` in `r`.
pub(in crate::ui) fn block(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, b: &BlockView) {
    let s = ui.s;
    let mut inner = r;
    if let Some(part) = b.card {
        // The card goes over the gap under the row, but for its end.
        let gap = if part.bottom() { 0.0 } else { ROW_GAP * s };
        widgets::card_part(ui, out, Rect { h: r.h + gap, ..r }, part, 12.0 * s, SURFACE_2);
        inner = Rect::new(r.x + CARD_PAD * s, r.y, (r.w - 2.0 * CARD_PAD * s).max(0.0), r.h);
    }
    match &b.kind {
        Block::Space => {}
        Block::Branch(c) => branch(ui, out, r, c),
        Block::Head(h) => head(ui, out, inner, h),
        Block::Field(f) => field(ui, out, inner, f),
        Block::Notice(n) => {
            let hover = ui.hover;
            widgets::notice(ui, out, inner, n, hover);
        }
    }
}

/// Buttons right-aligned to `right`, centred on `cy`; where they start.
fn buttons(ui: &mut Ui, out: &mut Vec<Prim>, right: f32, cy: f32, bs: &[ActionView], min_x: f32) -> f32 {
    let s = ui.s;
    let mut x = right;
    for b in bs.iter().rev() {
        let w = widgets::button_width(ui, &b.button, ButtonSize::Regular);
        if x - w < min_x {
            break;
        }
        x -= w;
        let hit = Hit::GitAction(b.action);
        let hov = ui.hover == hit && !b.button.disabled;
        let rect = widgets::button(ui, out, x, cy, &b.button, ButtonSize::Regular, hov);
        // A button that is off takes no click.
        if !b.button.disabled {
            ui.hits.push((rect, hit));
        }
        x -= 8.0 * s;
    }
    x
}

fn branch(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, c: &BranchCard) {
    let s = ui.s;
    let card = Rect { h: c.height() * s, ..r };
    widgets::card(ui, out, card);
    let (x0, right) = (r.x + BRANCH_PAD * s, r.x + r.w - BRANCH_PAD * s);
    // Name, chip, then Pull and Push at the right.
    let mut cy = r.y + (BRANCH_PAD + 14.0) * s;
    let start = buttons(ui, out, right, cy, &c.buttons, x0 + 120.0 * s);
    widgets::icon(out, Icon::Branch, x0, cy - 8.0 * s, 16.0 * s, MINT);
    let mut x = x0 + 24.0 * s;
    let mut chip_w = c.chip.as_ref().map_or(0.0, |ch| widgets::chip_width(ui, ch) + 10.0 * s);
    // The name before the chip: whole, when leaving the chip out makes the
    // room it needs.
    let name_w = ui.width(&c.name, Font::MonoBold, 15.0 * s);
    let all = (start - 10.0 * s - x).max(0.0);
    let chip = c.chip.as_ref().filter(|_| name_w + chip_w <= all || name_w > all);
    if chip.is_none() {
        chip_w = 0.0;
    }
    let room = (all - chip_w).max(0.0);
    x += text_cut(ui, out, x, cy, &c.name, (Font::MonoBold, 15.0 * s, TEXT), room);
    if let Some(ch) = chip
        && x + 10.0 * s + chip_w - 10.0 * s <= start
    {
        widgets::chip(ui, out, x + 10.0 * s, cy, ch);
    }
    // Ahead, behind, the upstream.
    cy += (14.0 + BRANCH_GAP + 9.0) * s;
    let mut x = x0;
    let size = 13.0 * s;
    for (n, icon, tone, word) in [(c.ahead, Icon::ArrowUp, MINT, "ahead"), (c.behind, Icon::ArrowDown, widgets::AMBER, "behind")] {
        if let Some(n) = n {
            widgets::icon(out, icon, x, cy - 7.0 * s, 14.0 * s, tone);
            x += 18.0 * s;
            let t = format!("{n} {word}");
            text(out, x, cy, t.clone(), (Font::UiMedium, size, TEXT), None);
            x += ui.width(&t, Font::UiMedium, size) + 14.0 * s;
        }
    }
    for sp in &c.upstream {
        let (font, sz) = if sp.mono { (Font::Mono, 12.0 * s) } else { (Font::Ui, 12.0 * s) };
        let color = if sp.tone == Tone::Text { DIM_RAISED } else { widgets::tone(sp.tone) };
        if right - x <= 8.0 * s {
            break;
        }
        x += text_cut(ui, out, x, cy, &sp.text, (font, sz, color), right - x);
    }
    cy += 9.0 * s;
    // Base, and what GitHub says.
    if c.base.is_some() || !c.github.is_empty() {
        cy += (BRANCH_GAP + 10.0) * s;
        let mut x = x0;
        if let Some(b) = &c.base {
            x += text_cut(ui, out, x, cy, "Base", (Font::Ui, 12.0 * s, DIM_RAISED), right - x) + 8.0 * s;
            let chip = ChipView { text: b.clone(), mono: true, tone: Tone::Text2, ..ChipView::default() };
            if x + widgets::chip_width(ui, &chip) <= right {
                x = widgets::chip(ui, out, x, cy, &chip).x + widgets::chip_width(ui, &chip) + 8.0 * s;
            }
        }
        for (i, ch) in c.github.iter().enumerate() {
            let w = widgets::chip_width(ui, ch);
            if x + w > right {
                break;
            }
            // The pull request's chip is a link to its page: under the
            // pointer it lights up as a ghost button does.
            let link = c.pr_action.filter(|_| i == 0).map(Hit::GitAction);
            let on = link.is_some_and(|h| ui.hover == h);
            let at = if on {
                let hover = ChipView { style: crate::ui::git::ChipStyle::Selected, ..ch.clone() };
                widgets::chip(ui, out, x, cy, &hover)
            } else {
                widgets::chip(ui, out, x, cy, ch)
            };
            if let Some(h) = link {
                ui.hits.push((Rect::new(at.x, cy - 11.0 * s, w, 22.0 * s), h));
            }
            x = at.x + w + 8.0 * s;
        }
        cy += 10.0 * s;
    }
    for (icon, tone, t) in &c.notes {
        cy += (BRANCH_GAP + 9.0) * s;
        let color = widgets::tone(*tone);
        widgets::icon(out, *icon, x0, cy - 7.0 * s, 14.0 * s, color);
        let tc = if *tone == Tone::Dim { DIM_RAISED } else { TEXT_2 };
        text_cut(ui, out, x0 + 20.0 * s, cy, t, (Font::Ui, 12.0 * s, tc), right - x0 - 20.0 * s);
        cy += 9.0 * s;
    }
}

fn head(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, h: &CardHead) {
    let s = ui.s;
    let cy = r.y + 26.0 * s;
    let x0 = r.x;
    // When the line beside the title would be cut (the narrow panel's
    // "nothing to co…"), the buttons leave out their keycaps, which the
    // footer and the shortcuts sheet still give.
    let keyless: Vec<ActionView>;
    let mut bs = h.buttons.as_slice();
    if !h.sub.is_empty() && h.buttons.iter().any(|b| b.button.keys.is_some()) {
        let room = |ui: &mut Ui, bs: &[ActionView]| {
            let bw = bs.iter().map(|b| widgets::button_width(ui, &b.button, ButtonSize::Regular) + 8.0 * s).sum::<f32>();
            r.w - bw - ui.width(&h.title, Font::UiBold, 14.0 * s) - 20.0 * s
        };
        let sub = ui.width(&h.sub, Font::Ui, 12.0 * s);
        keyless = h.buttons.iter().map(|b| ActionView { button: ButtonView { keys: None, ..b.button.clone() }, action: b.action }).collect();
        if room(ui, bs) < sub {
            bs = &keyless;
        }
    }
    let start = buttons(ui, out, r.x + r.w, cy, bs, x0 + 160.0 * s);
    let tw = text_cut(ui, out, x0, cy, &h.title, (Font::UiBold, 14.0 * s, TEXT), (start - x0).max(0.0));
    let x = x0 + tw + 10.0 * s;
    if start - 10.0 * s - x > 20.0 * s {
        text_cut(ui, out, x, cy, &h.sub, (Font::Ui, 12.0 * s, DIM_RAISED), start - 10.0 * s - x);
    }
}

fn field(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, f: &FieldView) {
    let s = ui.s;
    let rows = f.rows.max(1);
    let fr = Rect::new(r.x, r.y + 4.0 * s, r.w, (rows as f32 * FIELD_LINE + 14.0) * s);
    field_box(ui, out, fr, f, Hit::GitAction(f.action));
    // The button line.
    let cy = fr.y + fr.h + (8.0 + 14.0) * s;
    let mut start = r.x + r.w;
    if let Some(b) = &f.button {
        start = buttons(ui, out, r.x + r.w, cy, std::slice::from_ref(b), r.x) + 8.0 * s;
    }
    let mut x = r.x;
    if let Some(n) = &f.note {
        x += text_cut(ui, out, x, cy, n, (Font::Ui, 12.0 * s, DIM_RAISED), (start - 10.0 * s - x).max(0.0)) + 14.0 * s;
    }
    field_hints(ui, out, x, cy, start, &f.hints);
}

/// The text box of a field in `fr` (its lines, caret, selection and
/// composition), which a click on hits as `hit`.
pub(in crate::ui) fn field_box(ui: &mut Ui, out: &mut Vec<Prim>, fr: Rect, f: &FieldView, hit: Hit) {
    let (s, hair) = (ui.s, ui.hair);
    let rows = f.rows.max(1);
    framed(out, fr, 8.0 * s, WINDOW, if f.focused { SELECTED_BORDER } else { BORDER }, hair);
    ui.hits.push((fr, hit));
    let size = 12.5 * s;
    // One font for the text and its placeholder.
    let font = if f.mono { Font::Mono } else { Font::Ui };
    let (x0, room) = (fr.x + 10.0 * s, (fr.w - 20.0 * s).max(0.0));
    let line_cy = |k: usize| fr.y + 7.0 * s + (k as f32 + 0.5) * FIELD_LINE * s;
    let a = &f.area;
    let empty = a.lines.iter().all(String::is_empty) && a.preedit.is_none();
    if empty {
        // The caret at the text's origin, the placeholder past it, so the
        // caret never sits on its first letter.
        let inset = CARET_ROOM * s;
        text_cut(ui, out, x0 + inset, line_cy(0), &f.placeholder, (font, size, DIM), room - inset);
        if f.focused {
            caret(ui, out, x0, line_cy(0));
        }
    } else {
        for (k, line) in a.lines.iter().enumerate().take(rows) {
            let cy = line_cy(k);
            let caret_here = f.focused && a.caret.0 == k;
            // The caret's line drops characters at its start until the
            // caret shows; the others are cut at the end.
            let mut startb = 0;
            if caret_here {
                let at = a.caret.1.min(line.len());
                while startb < at && ui.width(&line[startb..at], font, size) > room - 2.0 * s {
                    startb = crate::tabs::next_boundary(line, startb).unwrap_or(at).min(at);
                }
            }
            let shown = &line[startb..];
            if a.all && f.focused && !shown.is_empty() {
                let w = ui.width(shown, font, size).min(room);
                quad(out, Rect::new(x0, cy - 8.0 * s, w, 16.0 * s), 2.0 * s, rgb(0x7FD6B0, 0.32));
            }
            if let Some((p0, p1)) = a.preedit.filter(|_| caret_here)
                && p0 >= startb
                && p1 <= line.len()
            {
                let xa = x0 + ui.width(&line[startb..p0], font, size);
                let xb = x0 + ui.width(&line[startb..p1], font, size);
                quad(out, Rect::new(xa, cy + 7.0 * s, (xb - xa).max(0.0), 1.0 * s), 0.0, TEXT);
            }
            text_cut(ui, out, x0, cy, shown, (font, size, TEXT), room);
            if caret_here {
                let at = a.caret.1.clamp(startb, line.len());
                let cx = x0 + ui.width(&line[startb..at], font, size).min(room);
                caret(ui, out, cx, cy);
            }
        }
    }
}

/// Key hints from `x`, up to `end`: those that do not fit are left out.
fn field_hints(ui: &mut Ui, out: &mut Vec<Prim>, mut x: f32, cy: f32, end: f32, hints: &[Hint]) {
    let s = ui.s;
    for h in hints {
        let w = widgets::keycaps_width(ui, &h.keys) + 6.0 * s + ui.width(&h.word, Font::Ui, 12.0 * s);
        if x + w > end - 10.0 * s {
            break;
        }
        x += widgets::keycaps(ui, out, x, cy, &h.keys, DIM_RAISED) + 6.0 * s;
        text(out, x, cy, h.word.clone(), (Font::Ui, 12.0 * s, DIM), None);
        x += ui.width(&h.word, Font::Ui, 12.0 * s) + 14.0 * s;
    }
}

fn caret(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32) {
    let s = ui.s;
    let c = Rect::new(x, cy - 8.0 * s, 1.5 * s, 16.0 * s);
    quad(out, c, 0.0, MINT);
    ui.caret = Some(c);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::git::{ButtonKind, ButtonView, CardPart};

    use crate::scene::FakeMeasure as Fake;

    fn ui(m: &mut Fake) -> Ui<'_> {
        Ui { s: 2.0, hair: 2.0, hover: Hit::None, m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None }
    }

    fn bounds(out: &[Prim]) -> (f32, f32) {
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for p in out {
            let (a, b) = match p {
                Prim::Quad(q) => (q.rect.y, q.rect.y + q.rect.h),
                Prim::Label(l) => (l.y - l.size / 2.0, l.y + l.size / 2.0),
            };
            lo = lo.min(a);
            hi = hi.max(b);
        }
        (lo, hi)
    }

    fn button(label: &str, action: u8) -> ActionView {
        ActionView { button: ButtonView { label: label.into(), kind: ButtonKind::Default, icon: None, keys: Some("p".into()), disabled: false }, action }
    }

    /// Each block stays in the rows its height gives it, and its buttons
    /// hit as their actions.
    #[test]
    fn blocks_stay_in_their_rows() {
        let card = BranchCard {
            name: "feat/history-palette".into(),
            chip: Some(ChipView { text: "current".into(), ..ChipView::default() }),
            buttons: vec![button("Pull", 1), button("Push", 2)],
            ahead: Some(2),
            behind: Some(1),
            upstream: vec![Span::mono("origin/feat/history-palette")],
            base: Some("main".into()),
            notes: vec![(Icon::Warning, Tone::Amber, "A merge is in progress".into())],
            ..BranchCard::default()
        };
        let head = CardHead { title: "Working tree".into(), sub: "2 staged".into(), buttons: vec![button("Stage all", 3)] };
        let field = FieldView { rows: 3, action: 5, button: Some(button("Commit", 6)), note: Some("Nothing staged".into()), ..FieldView::default() };
        for (kind, h, card) in [
            (Block::Branch(card.clone()), card.height(), None),
            (Block::Head(head), HEAD_H, Some(CardPart::Top)),
            (Block::Field(field), FieldView::height(3), Some(CardPart::Middle)),
        ] {
            let mut m = Fake;
            let mut u = ui(&mut m);
            let mut out = Vec::new();
            let r = Rect::new(0.0, 100.0, 1100.0, h * 2.0);
            block(&mut u, &mut out, r, &BlockView { height: h, card, kind: kind.clone() });
            let (lo, hi) = bounds(&out);
            let gap = if card.is_some() { ROW_GAP * 2.0 } else { 0.0 };
            assert!(lo >= r.y - 0.01 && hi <= r.y + r.h + gap + 0.01, "{kind:?}: {lo}..{hi} in {r:?}");
            assert!(u.hits.iter().any(|(_, h)| matches!(h, Hit::GitAction(_))));
        }
    }

    /// In the narrow panel the working tree's line is not cut: the
    /// buttons give up their keycaps first.
    #[test]
    fn a_tight_subtitle_is_given_the_room() {
        let mut m = Fake;
        let mut u = ui(&mut m);
        let commit = |keys: &str, action| ActionView { button: ButtonView { label: "Commit…".into(), kind: ButtonKind::Primary, icon: Some(Icon::Commit), keys: Some(keys.into()), disabled: false }, action };
        let head = CardHead { title: "Working tree".into(), sub: "nothing to commit".into(), buttons: vec![ActionView { button: ButtonView { label: "Stage all".into(), kind: ButtonKind::Ghost, icon: None, keys: Some("⇧S".into()), disabled: true }, action: 3 }, commit("c", 4)] };
        let texts = |u: &mut Ui, w: f32| {
            let mut out = Vec::new();
            block(u, &mut out, Rect::new(0.0, 0.0, w * 2.0, HEAD_H * 2.0), &BlockView { height: HEAD_H, card: None, kind: Block::Head(head.clone()) });
            out.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l.text.clone()) } else { None }).collect::<Vec<_>>()
        };
        // Never the line cut while the keycaps stay; wide enough, both are
        // whole; a little narrower, the line is kept whole without them.
        let (mut both, mut keyless) = (false, false);
        for w in (300..900).step_by(4) {
            let t = texts(&mut u, w as f32);
            let whole = t.contains(&"nothing to commit".to_string());
            let keys = t.contains(&"c".to_string());
            assert!(whole || !keys, "{w}: {t:?}");
            assert!(t.contains(&"Commit…".to_string()), "{w}: {t:?}");
            both |= whole && keys;
            keyless |= whole && !keys;
        }
        assert!(both && keyless);
    }
}
