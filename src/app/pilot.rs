//! Pilot in a window: opening and closing it, the keys and presses it gets,
//! and where what it points at is now. The rules are in `crate::pilot`, and
//! `ui::pilotbar` draws it. How a draft gets to an agent is in `delivery`,
//! how that agent points back in `pointing`, and what is said in `voice`.

pub(super) mod delivery;
pub(super) mod pointing;
pub(super) mod voice;

use super::*;
use crate::pilot::{Edit, Heard, KeyUse, Keys, Lends, Picked, Pilot, Slot, Source, Stand, Target, key_use, lends, terminal};
use ui::pilotbar::{Chip, Outline, PilotView, Share};

/// ⇧⌘P, and what it gives the keys to.
impl App {
    /// Do what `action` says. When that gives the keys to something, Pilot
    /// lets it have them.
    pub(super) fn run(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, action: Action) {
        self.act(event_loop, wid, action);
        self.lend_keys(wid, lends(action));
    }

    fn lend_keys(&mut self, wid: WindowId, to: Lends) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let beside = win.beside_keys();
        let Some(pilot) = win.pilot.as_mut() else {
            return;
        };
        match to {
            Lends::Nothing => return,
            Lends::Beside if !beside => return,
            _ => pilot.set_keys(if beside { Keys::Beside } else { Keys::Pane }),
        }
        pilot.uncover();
        win.window.request_redraw();
        self.end_pilot_composition(wid);
    }

    /// What is composed in the instruction does not go on elsewhere.
    fn end_pilot_composition(&mut self, wid: WindowId) {
        if self.windows.get(&wid).and_then(|w| w.pilot.as_ref()).is_some_and(Pilot::composing) {
            self.end_composition(wid, None);
        }
    }

    /// ⇧⌘P, from anywhere in the window. False when `event` is another key.
    pub(super) fn pilot_shortcut(&mut self, wid: WindowId, event: &KeyEvent, mods: ModifiersState) -> bool {
        let shortcut = if mods.super_key() { input::shortcut_key(event, mods) } else { None };
        if shortcut.and_then(|key| char_action(&key, mods)) != Some(Action::TogglePilot) {
            return false;
        }
        if !event.repeat {
            self.toggle_pilot(wid);
        }
        true
    }

    /// Open Pilot, or close it. While something else has the keys it takes
    /// them first: the draft is not lost by asking for it. What lies over the
    /// panes closes, as they are what is pointed at. After a draft that is
    /// with an agent it begins another.
    pub(super) fn toggle_pilot(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        if win.taker(false) == held::Taker::Pilot {
            self.close_pilot(wid);
            return;
        }
        if win.pilot.is_some() && !win.picks() {
            self.close_pilot(wid);
        }
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        if win.tabs.iter().any(|t| t.rename.is_some()) {
            self.end_rename(wid, true);
        }
        self.drop_menus(wid);
        self.close_finder(wid);
        self.close_history(wid);
        // Composing goes to the pane or the instruction, not across.
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.glass_open = false;
            // The focus, and who else had the keys, stay as they are under
            // it: closing it gives them back.
            win.pilot.get_or_insert_with(Pilot::new).set_keys(Keys::Held);
            win.window.request_redraw();
        }
        self.update_link_hover(wid);
        self.pilot_icon(wid);
    }

    /// The draft goes, and the marks it made.
    pub(super) fn close_pilot(&mut self, wid: WindowId) {
        self.end_pilot_composition(wid);
        let Some(pilot) = self.windows.get_mut(&wid).and_then(|w| w.pilot.take()) else {
            return;
        };
        for target in pilot.into_targets() {
            self.forget_target(&target);
        }
        // Nobody hears what is being said to it.
        self.sync_voice();
        self.redraw(wid);
        self.update_link_hover(wid);
        self.pilot_icon(wid);
    }

    /// The pointer over a pane says whether a click picks, also while it
    /// rests.
    fn pilot_icon(&mut self, wid: WindowId) {
        if let Some(win) = self.windows.get_mut(&wid) {
            match (win.icon, win.picks()) {
                (CursorIcon::Text, true) if win.hover == Hit::None => set_icon(win, CursorIcon::Crosshair),
                (CursorIcon::Crosshair, false) => set_icon(win, CursorIcon::Text),
                _ => {}
            }
        }
    }

    fn forget_target(&self, target: &Target) {
        if let Some(pane) = self.panes.get(&target.pane()) {
            terminal::forget(&mut pane.term.lock().term, target);
        }
    }
}

/// Its keys.
impl App {
    pub(super) fn pilot_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(mods) = self.windows.get(&wid).map(|w| w.mods) else {
            return;
        };
        // ⌘S, ⌘W, ⌘F and ⌘G of an editor go on to it, as from any field, and
        // what is typed after them too.
        if let Some(bytes) = self.editor_takes(wid, event) {
            self.lend_keys(wid, Lends::Pane);
            self.send_to_editor(wid, bytes);
            return;
        }
        if self.pilot_text_key(event_loop, wid, event, mods) {
            return;
        }
        let action = if mods.super_key() { cmd_action(event, mods) } else { None };
        match key_use(&event.logical_key, mods, action, event.text.as_deref()) {
            KeyUse::Edit(edit) => self.edit_pilot(wid, edit),
            KeyUse::Paste => {
                let text = self.clipboard_text();
                self.edit_pilot(wid, Edit::Insert(text));
            }
            // All of it, while all of it shows.
            KeyUse::Copy if self.pilot(wid).is_some_and(|p| p.reviewed().is_some()) => self.copy_pilot(wid),
            KeyUse::Copy => {
                let text = self.pilot(wid).and_then(|p| p.draft().selection().map(String::from));
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    self.set_clipboard(text);
                }
            }
            KeyUse::Cancel => self.cancel_pilot(wid),
            // Held down, it does no more than pressed.
            KeyUse::Next if event.repeat => {}
            KeyUse::Next => self.pilot_next(wid),
            KeyUse::Scroll(by) => self.scroll_pilot(wid, by),
            KeyUse::Run(action) => self.run(event_loop, wid, action),
            KeyUse::Nothing => {}
        }
    }

    fn pilot(&mut self, wid: WindowId) -> Option<&mut Pilot> {
        self.windows.get_mut(&wid)?.pilot.as_mut()
    }

    fn edit_pilot(&mut self, wid: WindowId, edit: Edit) {
        if let Some(pilot) = self.pilot(wid) {
            pilot.edit(edit);
            self.redraw(wid);
        }
    }

    /// Esc: what is being said goes, else what lies over the panes, or the
    /// pick that waits for a slot, else Pilot does.
    fn cancel_pilot(&mut self, wid: WindowId) {
        if self.hush_pilot(wid) {
            return;
        }
        if self.pilot(wid).is_some_and(Pilot::uncover) {
            self.end_pilot_composition(wid);
            self.redraw(wid);
            return;
        }
        match self.pilot(wid).and_then(Pilot::back) {
            Some(third) => {
                self.forget_target(&third);
                self.redraw(wid);
            }
            None => self.close_pilot(wid),
        }
    }

    /// Text from an input method; false when it is not for the instruction.
    pub(super) fn pilot_ime(&mut self, wid: WindowId, ime: &Ime) -> bool {
        let Some(win) = self.windows.get_mut(&wid) else {
            return false;
        };
        let has = win.taker(false) == held::Taker::Pilot;
        let Some(pilot) = win.pilot.as_mut() else {
            return false;
        };
        // An input method that went away composes nowhere any more.
        if has || *ime == Ime::Disabled {
            if pilot.ime(ime) {
                win.window.request_redraw();
            }
            self.update_ime_area(wid);
        }
        has && *ime != Ime::Disabled
    }
}

/// The pointer.
impl App {
    /// A left press on `hit` while Pilot is open: `Some(true)` when it was
    /// for the strip, `Some(false)` when it goes on to pick, `None` when it
    /// is for something else of NyX's.
    pub(super) fn pilot_click(&mut self, wid: WindowId, hit: Hit, (x, y): (f32, f32)) -> Option<bool> {
        let win = self.windows.get(&wid).filter(|w| w.pilot.is_some())?;
        if !win.picks() {
            // The draft is with an agent: it can only be put away.
            return match hit {
                Hit::PilotCancel => {
                    self.close_pilot(wid);
                    Some(true)
                }
                Hit::Pilot | Hit::PilotChip(_) | Hit::PilotAround(_) | Hit::PilotRemove(_) => Some(true),
                _ => None,
            };
        }
        match hit {
            Hit::None => return win.divider_at(x, y).is_none().then_some(false),
            Hit::Pilot => {}
            Hit::PilotField => {
                if self.pilot(wid)?.changing().is_some() {
                    self.settle_pilot(wid);
                    self.pilot(wid)?.uncover();
                }
            }
            Hit::PilotChip(slot) if self.pilot(wid)?.third().is_some() => {
                let old = self.pilot(wid)?.replace(slot);
                old.iter().for_each(|t| self.forget_target(t));
            }
            Hit::PilotChip(slot) => {
                self.settle_pilot(wid);
                self.pilot(wid)?.change(slot);
            }
            Hit::PilotButton(button) => self.pilot_button(wid, button),
            Hit::PilotLine(at) => self.pilot(wid)?.put_caret(at),
            Hit::PilotRemove(slot) => {
                let old = self.pilot(wid)?.remove(slot);
                old.iter().for_each(|t| self.forget_target(t));
            }
            Hit::PilotAround(slot) => self.turn_around(wid, slot),
            Hit::PilotTalk => self.press_talk(wid),
            Hit::PilotHush => {
                self.hush_pilot(wid);
                return Some(true);
            }
            Hit::PilotCancel => {
                self.cancel_pilot(wid);
                return Some(true);
            }
            _ => {
                let to = click_lends(hit);
                if to != Lends::Nothing {
                    self.end_pilot_composition(wid);
                    let pilot = self.pilot(wid)?;
                    pilot.uncover();
                    pilot.set_keys(if to == Lends::Beside { Keys::Beside } else { Keys::Pane });
                }
                return None;
            }
        }
        // It is used again: typing goes to it.
        if !win_has(self.windows.get(&wid), held::Taker::Pilot) {
            let focus = self.focused_pane(wid);
            self.end_composition(wid, focus);
        }
        self.pilot(wid)?.set_keys(Keys::Held);
        self.redraw(wid);
        Some(true)
    }

    fn turn_around(&mut self, wid: WindowId, slot: Slot) {
        self.settle_pilot(wid);
        let Some(target) = self.windows.get_mut(&wid).and_then(|w| w.pilot.as_mut()).and_then(|p| p.target_mut(slot)) else {
            return;
        };
        if let Some(pane) = self.panes.get(&target.pane()) {
            terminal::turn_around(&mut pane.term.lock().term, target);
        }
    }

    /// A press on pane `id` picks what is under the pointer. The focus stays
    /// where it is: a program is told of a change of it.
    pub(super) fn pilot_pick(&mut self, wid: WindowId, id: u64) {
        let had = win_has(self.windows.get(&wid), held::Taker::Pilot);
        let (Some(win), Some(pane)) = (self.windows.get_mut(&wid), self.panes.get(&id)) else {
            return;
        };
        let pos = win.pos();
        let Some(pilot) = win.pilot.as_mut() else {
            return;
        };
        if let Picked::Asks(Some(old)) = pick_in(pilot, pane, win.metrics, pos) {
            self.forget_target(&old);
        }
        if !had {
            let focus = self.focused_pane(wid);
            self.end_composition(wid, focus);
        }
        self.redraw(wid);
    }

    /// The pointer moved, or left: what a click would pick is outlined.
    pub(super) fn pilot_hover(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid).filter(|w| w.picks()) else {
            return;
        };
        let drawn = win.chrome.as_ref().and_then(|(key, _)| key.pilot.as_ref()).and_then(|p| p.over.as_ref());
        if self.pilot_over(win).as_ref() != drawn {
            win.window.request_redraw();
        }
    }
}

/// What it shows.
impl App {
    /// What a click would pick in `win` now.
    fn pilot_over(&self, win: &Win) -> Option<Outline> {
        let (id, area) = self.pilot_pane(win)?;
        over_in(win.pilot.as_ref()?, self.panes.get(&id)?, area, win.metrics, win.pos())
    }

    /// The pane a click in `win` would pick in now, and where it is.
    fn pilot_pane(&self, win: &Win) -> Option<(u64, Rect)> {
        win.pilot.as_ref().filter(|p| p.picks())?;
        let (x, y) = win.pos();
        let covered = win.menu_open() || win.finder.is_some() || win.history.is_some() || win.glass_open;
        if !win.cursor_in || covered || win.drag.is_some() || win.captured.pane.is_some() || win.hit(x, y) != Hit::None || win.divider_at(x, y).is_some() {
            return None;
        }
        win.rects.iter().find(|(_, r)| r.contains(x, y)).copied()
    }

    /// What the strip of `win` shows, with what is pointed at where it is
    /// now.
    pub(super) fn pilot_view(&self, win: &Win) -> Option<PilotView> {
        let pilot = win.pilot.as_ref()?;
        let before = win.chrome.as_ref().and_then(|(key, _)| key.pilot.as_ref());
        let now = Instant::now();
        let mut view = PilotView {
            draft: pilot.view(),
            mic: pilot.mic(),
            keys: win.taker(false) == held::Taker::Pilot && pilot.changing().is_none(),
            asks: pilot.third().is_some(),
            waits: pilot.third().and_then(|third| Some(Outline { slot: None, ..self.outline_of(win, third, Slot::A).1? })),
            over: self.pilot_over(win),
            share: win.shares_of().and_then(|slot| Some(delivery::share(slot, pilot.target(slot)?))),
            panel: delivery::panel(pilot),
            goes: delivery::goes(pilot),
            full: pilot.targets().next().is_some() || !pilot.view().text.trim().is_empty(),
            ..PilotView::default()
        };
        place_targets(&mut view, pilot, &self.panes, &win.rects, win.metrics, before, now);
        pointing::show(&mut view, pilot, now);
        Some(view)
    }

    /// `look_in` for a target that is in any pane, shown in `win` or not.
    fn outline_of(&self, win: &Win, target: &Target, slot: Slot) -> (bool, Option<Outline>) {
        let area = win.rects.iter().find(|(id, _)| *id == target.pane()).map(|(_, r)| *r);
        look_in(self.panes.get(&target.pane()), target, slot, area, win.metrics)
    }
}

impl Win {
    /// The target whose text is shown: its chip is under the pointer.
    fn shares_of(&self) -> Option<Slot> {
        let (Hit::PilotChip(slot) | Hit::PilotAround(slot)) = self.hover else {
            return None;
        };
        self.pilot.as_ref().filter(|p| !p.covers())?.target(slot).map(|_| slot)
    }

    pub(super) fn shares(&self) -> bool {
        self.shares_of().is_some()
    }
}

fn win_has(win: Option<&Win>, taker: held::Taker) -> bool {
    win.is_some_and(|w| w.taker(false) == taker)
}

/// What a click on `hit` gives the keys to: a panel beside the panes, or a
/// field of a page. Tabs and buttons that only show something leave them to
/// Pilot, and what a button runs says so itself (see `App::run`).
pub(super) fn click_lends(hit: Hit) -> Lends {
    match hit {
        hit if on_git(hit) => Lends::Beside,
        Hit::Find | Hit::Sidebar | Hit::SidebarRow(_) | Hit::GitButton => Lends::Beside,
        Hit::WebAddress(_) | Hit::WebExtra(..) | Hit::NewWebTab => Lends::Pane,
        _ => Lends::Nothing,
    }
}

/// Whether the text of the terminal in `pane` is what the pane shows.
fn shows_text(pane: &Pane) -> bool {
    pane.web.is_none() && pane.preview.is_none()
}

/// The cell of `term`, which `pane` shows, at `pos` in pixels. As
/// `Pane::grid_point`, but with the terminal held from here to the pick: no
/// output comes between them and moves the lines.
fn point_in(pane: &Pane, term: &nyx_vt::Terminal, metrics: CellMetrics, (x, y): (f32, f32)) -> Point {
    let (col, row, _) = pane.mouse_cell(metrics, x, y);
    let (col, row) = (col.min(term.cols().saturating_sub(1)), row.min(term.lines().saturating_sub(1)));
    Point::new(row as i32 - term.display_offset() as i32, col)
}

/// Picks what is at `pos` in `pane`.
pub(super) fn pick_in(pilot: &mut Pilot, pane: &Pane, metrics: CellMetrics, pos: (f32, f32)) -> Picked {
    if !shows_text(pane) {
        return Picked::Nothing;
    }
    let mut guard = pane.term.lock();
    let at = point_in(pane, &guard.term, metrics, pos);
    pilot.pick(pane.id, &mut guard.term, at)
}

/// What a click at `pos` in `pane` would pick, unless it is picked already.
pub(super) fn over_in(pilot: &Pilot, pane: &Pane, area: Rect, metrics: CellMetrics, pos: (f32, f32)) -> Option<Outline> {
    if !shows_text(pane) {
        return None;
    }
    let guard = pane.term.lock();
    let at = point_in(pane, &guard.term, metrics, pos);
    let found = terminal::find(&guard.term, at)?;
    if pilot.targets().map(|(_, t)| t).chain(pilot.third()).any(|t| terminal::is_on(&guard.term, pane.id, t, &found)) {
        return None;
    }
    outline(pane, area, metrics, &terminal::shown(&guard.term, &found), None)
}

/// Puts the targets of `pilot` in `view` where they are now: their chips, and
/// the outlines of those that show in one of `rects`. `before` is what was
/// shown last.
pub(super) fn place_targets(view: &mut PilotView, pilot: &Pilot, panes: &HashMap<u64, Pane>, rects: &[(u64, Rect)], metrics: CellMetrics, before: Option<&PilotView>, now: Instant) {
    for (slot, target) in pilot.targets() {
        let pane = panes.get(&target.pane());
        let area = rects.iter().find(|(id, _)| *id == target.pane()).map(|(_, r)| *r);
        let last = before.filter(|_| stands_in(pane, target, now) == Stand::Changing).and_then(|v| {
            // Its pane keeps its last frame, and what is drawn on it stays too.
            let chip = v.chips[slot.index()].as_ref().filter(|c| c.label == target.label)?;
            Some((chip.gone, v.outlines.iter().find(|o| o.slot == Some(slot) && Some(o.pane) == area).cloned()))
        });
        let (gone, outline) = last.unwrap_or_else(|| look_in(pane, target, slot, area, metrics));
        view.outlines.extend(outline);
        view.chips[slot.index()] = Some(Chip { label: target.label.clone(), lines: target.excerpt.lines(), around: target.around(), gone });
    }
}

/// What has become of `target` in `pane`. Each kind of source has its own way
/// to tell, as it has to say where it is (`look_in`).
pub(super) fn stands_in(pane: Option<&Pane>, target: &Target, now: Instant) -> Stand {
    let Some(pane) = pane else {
        return Stand::Gone;
    };
    let Source::Terminal(anchor) = &target.source;
    terminal::stands(&pane.term.lock().term, anchor, now)
}

/// Whether `target` is gone from `pane`, and its outline while it is in
/// view; `area` is where the pane shows, when it does.
pub(super) fn look_in(pane: Option<&Pane>, target: &Target, slot: Slot, area: Option<Rect>, metrics: CellMetrics) -> (bool, Option<Outline>) {
    let Some(pane) = pane else {
        return (true, None);
    };
    let Source::Terminal(anchor) = &target.source;
    match terminal::look(&pane.term.lock().term, anchor) {
        terminal::Look::Shown(spans) => (false, area.filter(|_| shows_text(pane)).and_then(|area| outline(pane, area, metrics, &spans, Some(slot)))),
        terminal::Look::Away => (false, None),
        terminal::Look::Gone => (true, None),
    }
}

fn outline(pane: &Pane, area: Rect, m: CellMetrics, spans: &[terminal::Span], slot: Option<Slot>) -> Option<Outline> {
    let cells = |s: &terminal::Span| {
        Rect::new(pane.rect.x + s.from as f32 * m.cell_w, pane.rect.y + s.row as f32 * m.cell_h, (s.to + 1 - s.from) as f32 * m.cell_w, m.cell_h)
    };
    (!spans.is_empty()).then(|| Outline { slot, rows: spans.iter().map(cells).collect(), pane: area })
}
