//! Pilot in a window: opening and closing it, the keys and presses it gets,
//! and where what it points at is now. The rules are in `crate::pilot`, and
//! `ui::pilotbar` draws it. What it can point at is in `sources`, how a page
//! is asked and drawn over in `pages`, how a draft gets to an agent in
//! `delivery`, how that agent points back in `pointing`, what is said in
//! `voice`, the mark on a finding of a review in `found`, and the draft that
//! asks for its repair in `repair`.

pub(super) mod delivery;
pub(super) mod found;
pub(super) mod pages;
pub(super) mod pointing;
pub(super) mod repair;
pub(super) mod sources;
pub(super) mod voice;

use super::*;
use crate::pilot::{Asked, Edit, Heard, KeyUse, Keys, Lends, Look, Part, Picked, Pilot, Place, Question, Slot, Source, Target, key_use, lends, terminal};
use sources::Surfaces;
use ui::pilotbar::{Chip, Layer, Outline, PilotView, Share};

/// ⇧⌘P, and what it gives the keys to.
impl App {
    /// Do what `action` says. When that gives the keys to something, Pilot
    /// lets it have them.
    pub(super) fn run(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, action: Action) {
        self.act(event_loop, wid, action);
        self.lend_keys(wid, lends(action));
    }

    pub(super) fn lend_keys(&mut self, wid: WindowId, to: Lends) {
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
        } else {
            self.open_pilot(wid);
        }
    }

    /// Pilot is open and has the keys, with the draft that is there unless that
    /// is with an agent. One that was closed on its way there is it again.
    fn open_pilot(&mut self, wid: WindowId) {
        if self.windows.get(&wid).is_some_and(|w| w.pilot.is_some() && !w.picks()) {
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
        self.close_workers(wid);
        // Composing goes to the pane or the instruction, not across.
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        let opens = self.windows.get(&wid).is_some_and(|w| w.pilot.is_none());
        if let Some(win) = self.windows.get_mut(&wid) {
            win.glass_open = false;
            // The focus, and who else had the keys, stay as they are under
            // it: closing it gives them back.
            let apart = &mut win.pilot_apart;
            win.pilot.get_or_insert_with(|| apart.take().unwrap_or_else(Pilot::new)).set_keys(Keys::Held);
            repair::make_again(&mut win.pilot, &win.git);
            win.window.request_redraw();
        }
        if opens {
            // Else its first frame would say that no agent runs.
            self.find_agents(wid, Instant::now());
        }
        self.update_link_hover(wid);
        self.pilot_icon(wid);
    }

    /// The draft goes, and the marks it made. While it is on its way to an agent
    /// it is only out of sight, until it is known what became of it (see
    /// `pilot_went`).
    pub(super) fn close_pilot(&mut self, wid: WindowId) {
        self.end_pilot_composition(wid);
        let Some(pilot) = self.windows.get_mut(&wid).and_then(|w| w.pilot.take()) else {
            return;
        };
        match self.windows.get_mut(&wid).filter(|_| pilot.goes()) {
            Some(win) => win.pilot_apart = Some(pilot),
            None => pilot.into_targets().for_each(|target| self.forget_target(wid, &target)),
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
                (CursorIcon::Default | CursorIcon::Pointer, true) if win.cursor_in && win.picks_in_diff(win.hovered(win.pos()), win.pos()) => set_icon(win, CursorIcon::Crosshair),
                (CursorIcon::Crosshair, false) if on_git(win.hovered(win.pos())) => set_icon(win, CursorIcon::Default),
                (CursorIcon::Crosshair, false) => {
                    let page = win.pane_at(win.pos().0, win.pos().1).and_then(|id| self.panes.get(&id)).is_some_and(|p| p.web.is_some());
                    set_icon(win, if page { CursorIcon::Default } else { CursorIcon::Text });
                }
                _ => {}
            }
        }
    }

    fn forget_target(&self, wid: WindowId, target: &Target) {
        if let Some(win) = self.windows.get(&wid) {
            sources::forget(win.surfaces(&self.panes), target);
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
                self.forget_target(wid, &third);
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
                Hit::Pilot | Hit::PilotChip(_) | Hit::PilotAround(_) | Hit::PilotRemove(_) | Hit::PilotRequest | Hit::PilotDropRequest => Some(true),
                _ => None,
            };
        }
        if let Some(place) = sources::takes(win.surfaces(&self.panes), hit, (x, y)) {
            if !self.pilot_pick(wid, place) && hit != Hit::Git {
                self.say(crate::pilot::diff::BUTTONS.into());
            }
            return Some(true);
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
                old.iter().for_each(|t| self.forget_target(wid, t));
            }
            Hit::PilotChip(slot) => {
                self.settle_pilot(wid);
                self.pilot(wid)?.change(slot);
            }
            Hit::PilotRequest => {
                self.settle_pilot(wid);
                self.pilot(wid)?.change(Part::Request);
            }
            Hit::PilotDropRequest => self.pilot(wid)?.drop_request(),
            Hit::PilotButton(button) => self.pilot_button(wid, button),
            Hit::PilotLine(at) => self.pilot(wid)?.put_caret(at),
            Hit::PilotRemove(slot) => {
                let old = self.pilot(wid)?.remove(slot);
                old.iter().for_each(|t| self.forget_target(wid, t));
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
        if let Some(pane) = target.place().pane().and_then(|id| self.panes.get(&id)) {
            terminal::turn_around(&mut pane.term.lock().term, target);
        }
    }

    /// A press on `place` picks what is under the pointer. The focus stays
    /// where it is: a program is told of a change of it. False when there is
    /// nothing.
    pub(super) fn pilot_pick(&mut self, wid: WindowId, place: Place) -> bool {
        let had = win_has(self.windows.get(&wid), held::Taker::Pilot);
        let Some(win) = self.windows.get_mut(&wid) else {
            return false;
        };
        let pos = win.pos();
        let Some((pilot, on)) = win.pointing(&self.panes) else {
            return false;
        };
        let picked = sources::pick(pilot, on, place, pos);
        let some = picked != Picked::Nothing;
        self.after_pick(wid, picked);
        if !had {
            let focus = self.focused_pane(wid);
            self.end_composition(wid, focus);
        }
        self.redraw(wid);
        some
    }

    /// What a pick leaves to do.
    fn after_pick(&mut self, wid: WindowId, picked: Picked) {
        match picked {
            Picked::Asks(Some(old)) => self.forget_target(wid, &old),
            Picked::Waits(Some(Asked { ticket, what: Question::Web(question) })) => self.ask_page(wid, ticket, question),
            Picked::Waits(Some(Asked { ticket, what })) => {
                let Some(win) = self.windows.get(&wid) else {
                    return;
                };
                let proxy = self.proxy.clone();
                let tell = move |came| drop(proxy.send_event(UserEvent::PilotAnswer(wid, ticket, came)));
                if !sources::ask(win.surfaces(&self.panes), what, tell) {
                    self.pilot_answer(wid, ticket, Err(crate::pilot::editor::MUTE));
                }
            }
            Picked::Cannot(why) => self.say(why.into()),
            _ => {}
        }
    }

    /// What was picked is known now, or why it is not. The draft it was
    /// picked for may be closed.
    pub(super) fn pilot_answer(&mut self, wid: WindowId, ticket: u64, came: sources::Came) {
        let (target, why) = match came {
            Ok(target) => (target.map(|target| *target), None),
            Err(why) => (None, Some(why)),
        };
        let Some(pilot) = self.pilot(wid) else {
            target.iter().for_each(|target| self.forget_target(wid, target));
            return;
        };
        // One that comes after all is not waited for any more.
        let asked = pilot.waits_for(ticket);
        let spare = pilot.arrive(ticket, target);
        if why.is_some() && asked {
            pilot.lost();
        }
        let counts = pilot.counts();
        spare.iter().for_each(|target| self.forget_target(wid, target));
        if let Some(why) = why.filter(|_| asked) {
            self.say(why.into());
        }
        self.redraw(wid);
        // Return was pressed before it was there.
        if counts {
            self.pilot_next(wid);
        }
    }

    /// The pointer moved, or left: what a click would pick is outlined.
    pub(super) fn pilot_hover(&mut self, wid: WindowId) {
        if self.windows.get(&wid).is_none_or(|w| w.pilot.is_none()) {
            return;
        }
        self.aim_at_pages(wid);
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
        sources::over(win.pilot.as_ref()?, win.surfaces(&self.panes), self.pilot_place(win)?, win.pos())
    }

    /// What a click in `win` would pick in now.
    pub(super) fn pilot_place(&self, win: &Win) -> Option<Place> {
        win.pilot.as_ref().filter(|p| p.picks())?;
        let (x, y) = win.pos();
        let covered = win.menu_open() || win.finder.is_some() || win.history.is_some() || win.workers.open || win.glass_open;
        if !win.cursor_in || covered || win.drag.is_some() || win.captured.pane.is_some() {
            return None;
        }
        let hit = win.hit(x, y);
        if let Some(place) = sources::takes(win.surfaces(&self.panes), hit, (x, y)) {
            return Some(place);
        }
        if hit != Hit::None || win.divider_at(x, y).is_some() {
            return None;
        }
        win.rects.iter().find(|(_, r)| r.contains(x, y)).map(|(id, _)| Place::Pane(*id))
    }

    /// What the strip of `win` shows, with what is pointed at where it is
    /// now.
    pub(super) fn pilot_view(&self, win: &Win) -> Option<PilotView> {
        let pilot = win.pilot.as_ref()?;
        let before = win.chrome.as_ref().and_then(|(key, _)| key.pilot.as_ref());
        let (on, now) = (win.surfaces(&self.panes), Instant::now());
        let waits = |third| if let Look::Shown(outline) = sources::look(on, third, now) { Some(outline) } else { None };
        let mut view = PilotView {
            draft: pilot.view(),
            mic: pilot.mic(),
            keys: win.taker(false) == held::Taker::Pilot && pilot.changing().is_none(),
            asks: pilot.third().is_some(),
            waits: pilot.third().and_then(waits),
            over: self.pilot_over(win),
            share: win.shares_of().and_then(|slot| Some(delivery::share(slot, pilot.target(slot)?))),
            panel: delivery::panel(pilot),
            goes: delivery::goes(pilot),
            request: pilot.request().map(|r| Chip { label: r.label().into(), lines: r.text().lines().count(), around: None, gone: false }),
            full: pilot.targets().next().is_some() || pilot.request().is_some() || !pilot.view().text.trim().is_empty(),
            ..PilotView::default()
        };
        place_targets(&mut view, pilot, on, before, now);
        pointing::show(&mut view, pilot, now);
        Some(view)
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
        Hit::Find | Hit::Sidebar | Hit::SidebarRow(_) | Hit::GitButton | Hit::ReviewButton => Lends::Beside,
        Hit::WebAddress(_) | Hit::WebExtra(..) | Hit::NewWebTab => Lends::Pane,
        _ => Lends::Nothing,
    }
}

/// Puts the targets of `pilot` in `view` where they are now: their chips, and
/// the outlines of those that show. `before` is what was shown last.
pub(super) fn place_targets(view: &mut PilotView, pilot: &Pilot, on: Surfaces, before: Option<&PilotView>, now: Instant) {
    for (slot, target) in pilot.targets() {
        let (gone, outline) = match sources::look(on, target, now) {
            Look::Shown(outline) => (false, Some(Outline { slot: Some(slot), ..outline })),
            Look::Away => (false, None),
            Look::Gone => (true, None),
            // What it is in keeps its last frame, and what is drawn on that
            // stays too.
            Look::Changing => before.and_then(|v| last_place(v, slot, target)).unwrap_or_default(),
        };
        view.outlines.extend(outline);
        view.chips[slot.index()] = Some(Chip { label: target.short(), lines: target.excerpt.lines(), around: target.around(), gone });
    }
}

/// Whether `target` was gone from `view`, and its outline there.
fn last_place(view: &PilotView, slot: Slot, target: &Target) -> Option<(bool, Option<Outline>)> {
    let chip = view.chips[slot.index()].as_ref().filter(|c| c.label == target.short())?;
    Some((chip.gone, view.outlines.iter().find(|o| o.slot == Some(slot)).cloned()))
}
