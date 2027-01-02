use super::*;

/// Mouse.
impl App {
    pub(super) fn cursor_moved(&mut self, wid: WindowId, position: PhysicalPosition<f64>) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.cursor = position;
        win.cursor_in = true;
        let (x, y) = win.pos();
        if win.drag.is_some() {
            win.drop_tip();
            self.drag_to(wid, x, y);
            return;
        }
        let hit = win.hovered((x, y));
        win.tip_over(hit);
        if hit != win.hover {
            win.hover = hit;
            win.window.request_redraw();
        }
        if let Hit::MenuItem(i) = hit
            && let Some(popup) = win.popup.as_mut()
            && popup.highlight != i
        {
            popup.highlight = i;
            win.window.request_redraw();
        }
        // The menu's item under the pointer is the highlighted one.
        if let Hit::MenuItem(i) = hit
            && let Some(menu) = win.sidebar.menu.as_mut()
            && menu.highlight != i
        {
            menu.highlight = i;
            win.window.request_redraw();
        }
        let over_pane = win.pane_at(x, y);
        // The view over a page has the mouse there only while a click picks.
        let in_page = win.picks() && hit == Hit::None && over_pane.and_then(|id| self.panes.get(&id)?.web.as_ref()?.sees.area).is_some_and(|area| area.contains(x, y));
        // Around a page there is no text to select.
        let text = over_pane.filter(|id| self.panes.get(id).is_some_and(|p| p.web.is_none()));
        let icon = match (hit, win.divider_at(x, y), text) {
            (Hit::SidebarEdge, _, _) => CursorIcon::ColResize,
            (Hit::None, Some(d), _) if d.split == Split::Right => CursorIcon::ColResize,
            (Hit::None, Some(_), _) => CursorIcon::RowResize,
            // A click picks what is there.
            (Hit::None, None, Some(_)) if win.picks() => CursorIcon::Crosshair,
            (Hit::None, None, None) if in_page => CursorIcon::Crosshair,
            (Hit::Git, ..) if win.picks_in_diff(hit, (x, y)) => CursorIcon::Crosshair,
            (Hit::None, None, Some(_)) | (Hit::Rename | Hit::SidebarField | Hit::PilotField | Hit::PilotLine(_) | Hit::WebAddress(_), _, _) => CursorIcon::Text,
            (Hit::WebExtra(_, ui::webextras::Hit::FindField | ui::webextras::Hit::ListFilter | ui::webextras::Hit::DialogField), _, _) => CursorIcon::Text,
            (Hit::GitLink(_), _, _) => CursorIcon::Pointer,
            _ => CursorIcon::Default,
        };
        // While Cmd is held the hand over a link is managed below.
        if !(win.icon == CursorIcon::Pointer && win.mods.super_key()) {
            set_icon(win, icon);
        }
        self.update_link_hover(wid);
        self.pilot_hover(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if let Some(id) = crate::pilot::motion(win.picks(), hit, over_pane, win.captured.pane) {
            self.pane_motion(wid, id);
        }
    }

    /// The pointer is not over window `wid` any more.
    pub(super) fn cursor_left(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.cursor_in = false;
        win.tip_over(Hit::None);
        if win.hover != Hit::None {
            win.hover = Hit::None;
            win.window.request_redraw();
        }
        self.update_link_hover(wid);
        self.pilot_hover(wid);
    }

    /// Underline the link under the pointer while Cmd is held, and show the
    /// pointing hand over it.
    pub(super) fn update_link_hover(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let (x, y) = win.pos();
        let target = if win.mods.super_key()
            && win.cursor_in
            && win.drag.is_none()
            && win.captured.pane.is_none()
            && !win.picks()
            && win.hit(x, y) == Hit::None
        {
            win.pane_at(x, y)
        } else {
            None
        };
        if target.is_none() {
            self.paths.forget();
        }
        let mut found = false;
        let mut changed = false;
        for (id, _) in &win.rects {
            let Some(pane) = self.panes.get_mut(id) else {
                continue;
            };
            let link = if Some(*id) == target {
                let (col, row, _) = pane.mouse_cell(win.metrics, x, y);
                let point = pane.grid_point(col, row);
                let term = &pane.term.lock().term;
                openable_link(term, point).map(|l| (l.start, l.end)).or_else(|| {
                    let cwd = path_dir(&mut pane.blocks, &pane.pty, &pane.git, term, point)?;
                    paths::link_at(&mut self.paths, term, point, cwd.as_deref()).map(|(_, start, end)| (start, end))
                })
            } else {
                None
            };
            found |= link.is_some();
            if pane.hover_link != link {
                pane.hover_link = link;
                changed = true;
            }
        }
        if changed {
            win.window.request_redraw();
        }
        if found {
            set_icon(win, CursorIcon::Pointer);
        } else if win.icon == CursorIcon::Pointer && !matches!(win.hit(x, y), Hit::GitLink(_)) {
            let text = win.cursor_in && win.pane_at(x, y).is_some() && win.hit(x, y) == Hit::None;
            set_icon(win, if text { CursorIcon::Text } else { CursorIcon::Default });
        }
    }

    fn drag_to(&mut self, wid: WindowId, x: f32, y: f32) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let fraction = |track: Rect| ((x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0);
        let lerp = |range: &std::ops::RangeInclusive<f32>, t: f32| {
            range.start() + t * (range.end() - range.start())
        };
        let layout = win.chrome.as_ref().map(|(_, l)| l);
        match &win.drag {
            Some(Drag::Fill) => {
                if let Some(layout) = layout {
                    // Whole percents, as shown and saved.
                    let fill = (lerp(&FILL_RANGE, fraction(layout.fill_track)) * 100.0).round();
                    self.set_glass(fill / 100.0, self.glass.blur);
                }
            }
            Some(Drag::Blur) => {
                if let Some(layout) = layout {
                    let blur = lerp(&BLUR_RANGE, fraction(layout.blur_track)).round();
                    self.set_glass(self.glass.fill, blur);
                }
            }
            Some(Drag::Divider {
                tab,
                panes,
                divider,
            }) => {
                // The divider's path only means something in the tree it was
                // taken from, and its area while the same panes show: another
                // tab, or a pane gone, added or hidden, ends the drag.
                let same = *tab == win.active && win.tabs.get(*tab).is_some_and(|t| t.showing() == *panes);
                if !same {
                    win.drag = None;
                    return;
                }
                let ratio = divider.ratio_at(x, y, PANE_GAP);
                win.tabs[*tab].tree.set_ratio(&divider.path, ratio);
                self.mark_session();
                self.relayout(wid);
                self.redraw(wid);
            }
            // It is only held.
            Some(Drag::Talk) => {}
            Some(Drag::Sidebar) => {
                let s = win.scale();
                let width = sidebar::clamp_width(x / s, (win.size.width as f32 - win.git_px()) / s).round();
                if width != win.sidebar.width {
                    win.sidebar.width = width;
                    self.mark_session();
                    self.relayout(wid);
                    self.redraw(wid);
                }
            }
            None => {}
        }
    }

    pub(super) fn mouse_input(
        &mut self,
        event_loop: &ActiveEventLoop,
        wid: WindowId,
        state: ElementState,
        button: MouseButton,
    ) {
        // Hit-test what is shown now: rows read since the last frame may
        // have moved under the pointer.
        if state == ElementState::Pressed {
            self.update_chrome(wid);
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let pressed = state == ElementState::Pressed;
        let (x, y) = win.pos();
        if pressed {
            win.drop_tip();
        }
        // A press anywhere but in the field ends a rename and keeps the
        // name; the click then goes where it would, on the tabs as they
        // are with that name.
        if pressed && win.tabs.iter().any(|t| t.rename.is_some()) && win.hit(x, y) != Hit::Rename {
            self.end_rename(wid, true);
            self.update_chrome(wid);
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // The sidebar's field: a press elsewhere only drops what was typed
        // (a name is made only with Return). It goes no further: the rows
        // under it move as the field's row goes.
        if pressed && win.sidebar.edit.is_some() && win.hit(x, y) != Hit::SidebarField {
            self.cancel_field(wid);
            self.update_chrome(wid);
            return;
        }
        if pressed && self.menu_press(event_loop, wid, button) {
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // A click on the note at the bottom of the sidebar puts it away.
        if pressed && win.hit(x, y) == Hit::SidebarNote {
            win.sidebar.note = None;
            win.window.request_redraw();
            return;
        }
        // A press of a button already held means its release was lost: end
        // the drag it began, in the pane that had it or on a divider or
        // slider, before this press goes anywhere (the chrome included).
        if pressed && let Some(code) = button_code(button) {
            let lost_drag = if code == 0 { win.drag.take() } else { None };
            let dropped = win.captured.start_over(code);
            if let Some(drag) = lost_drag
                && matches!(drag, Drag::Fill | Drag::Blur)
            {
                self.save_glass();
            }
            if let Some(id) = dropped {
                self.end_pane_drag(id);
            }
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if button == MouseButton::Left {
            if !pressed && let Some(drag) = win.drag.take() {
                // The hover was not followed during the drag.
                win.refresh_hover();
                if matches!(drag, Drag::Fill | Drag::Blur) {
                    self.save_glass();
                }
                return;
            }
            if pressed {
                let hit = win.hit(x, y);
                if self.chrome_click(event_loop, wid, hit, x, y) {
                    return;
                }
            }
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // Middle click on a directory of the sidebar opens a shell there.
        if button == MouseButton::Middle
            && pressed
            && let Hit::SidebarRow(row) = win.hit(x, y)
        {
            self.sidebar_shell(wid, row);
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // Middle click closes a tab, as in browsers.
        if button == MouseButton::Middle
            && pressed
            && let Hit::Tab(index) | Hit::TabClose(index) = win.hit(x, y)
        {
            self.ask_close_tab(event_loop, wid, index);
            return;
        }
        let Some(code) = button_code(button) else {
            return;
        };
        let target = if pressed {
            let (hit, under) = (win.hit(x, y), win.pane_at(x, y));
            match crate::pilot::press(win.picks(), hit, under, code, &mut win.captured) {
                crate::pilot::Press::Nowhere => return,
                crate::pilot::Press::Pick(id) => {
                    self.pilot_pick(wid, crate::pilot::Place::Pane(id));
                    return;
                }
                crate::pilot::Press::Pane(id) => Some(id),
            }
        } else {
            // A release goes only to the pane its press went to: a press the
            // tabs, finder, popover, search field or a divider took has its
            // release swallowed here, so the pane under the pointer never
            // gets an unpaired release.
            win.captured.release(code)
        };
        let Some(id) = target else {
            return;
        };
        if pressed {
            self.focus_pane(wid, id);
        }
        // Around a preview (its chip's band, the padding) or a web page a
        // click only focuses the pane.
        if self.panes.get(&id).is_some_and(|p| p.preview.is_some() || p.web.is_some()) {
            if pressed {
                self.cancel_address(id);
            }
            return;
        }
        self.pane_button(wid, id, pressed, button);
    }

    /// Handle a left press on the chrome; false when it belongs to a pane.
    fn chrome_click(
        &mut self,
        event_loop: &ActiveEventLoop,
        wid: WindowId,
        hit: Hit,
        x: f32,
        y: f32,
    ) -> bool {
        let Some(win) = self.windows.get_mut(&wid) else {
            return true;
        };
        // A click outside an open finder or popover only closes it.
        if win.finder.is_some() && !matches!(hit, Hit::FinderItem(_) | Hit::Finder | Hit::FinderMode(_) | Hit::FinderOption(_)) {
            self.close_finder(wid);
            return true;
        }
        if win.history.is_some() && !matches!(hit, Hit::HistoryItem(_) | Hit::History) {
            self.close_history(wid);
            return true;
        }
        if win.workers.open && !matches!(hit, Hit::Swarm | Hit::SwarmRow(_) | Hit::SwarmDo(_) | Hit::SwarmButton) {
            self.close_workers(wid);
            return true;
        }
        if win.phone.open && !matches!(hit, Hit::Phone | Hit::PhoneDo(_) | Hit::PhoneButton) {
            self.close_phone(wid);
            return true;
        }
        if win.glass_open
            && !matches!(
                hit,
                Hit::Glass | Hit::FillSlider | Hit::BlurSlider | Hit::GlassButton
            )
        {
            win.glass_open = false;
            win.window.request_redraw();
            return true;
        }
        // Pilot's strip, and what is picked, leave the keys of all else as
        // they are.
        if let Some(taken) = self.pilot_click(wid, hit, (x, y)) {
            return taken;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return true;
        };
        // A click anywhere else gives the keys back to the pane.
        // The menu says who has them, and may give them back itself; closing
        // Pilot gives them back to who had them.
        if win.sidebar.focused && !matches!(hit, Hit::MenuButton | Hit::PilotToggle | Hit::VoiceLanguage | Hit::Sidebar | Hit::SidebarRow(_) | Hit::SidebarEdge | Hit::SidebarField) {
            win.sidebar.focused = false;
            win.window.request_redraw();
        }
        if win.git.focused && !on_git(hit) && !matches!(hit, Hit::GitButton | Hit::ReviewButton | Hit::MenuButton | Hit::PilotToggle | Hit::VoiceLanguage) {
            win.window.request_redraw();
            let sidebar = matches!(hit, Hit::Sidebar | Hit::SidebarRow(_) | Hit::SidebarEdge | Hit::SidebarField);
            self.git_lets_go(wid, !sidebar);
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return true;
        };
        if on_git(hit) {
            self.git_click(event_loop, wid, hit);
            return true;
        }
        match hit {
            Hit::None => match win.divider_at(x, y) {
                Some(divider) => {
                    let panes = win.tabs.get(win.active).map(Tab::showing).unwrap_or_default();
                    win.drag = Some(Drag::Divider {
                        tab: win.active,
                        panes,
                        divider,
                    });
                }
                None => return false,
            },
            Hit::PreviewChip(index) => {
                if let Some(&(id, _)) = win.rects.get(index) {
                    self.focus_pane(wid, id);
                    self.toggle_preview(id);
                }
            }
            Hit::TitleBar => {
                let now = Instant::now();
                if win
                    .last_title_click
                    .take()
                    .is_some_and(|at| now - at < MULTI_CLICK)
                {
                    win.window.set_maximized(!win.window.is_maximized());
                } else {
                    win.last_title_click = Some(now);
                    let _ = win.window.drag_window();
                }
            }
            Hit::Tab(index) => {
                // The second click of a double click renames the tab the
                // first one selected.
                let now = Instant::now();
                let again = win
                    .last_tab_click
                    .take()
                    .is_some_and(|(at, i)| i == index && now - at < MULTI_CLICK);
                if !again {
                    win.last_tab_click = Some((now, index));
                }
                self.select_tab(wid, index);
                if again {
                    self.start_rename(wid);
                }
            }
            Hit::TabsMore(index) => self.select_tab(wid, index),
            Hit::Group(kind) => match self.windows.get(&wid).and_then(|w| self.recent_tab(w, kind)) {
                Some(index) => self.select_tab(wid, index),
                // No tab in the group: what its "+" does.
                None => match kind {
                    groups::Kind::Session => self.run(event_loop, wid, Action::NewTab),
                    groups::Kind::File => self.run(event_loop, wid, Action::ToggleFinder),
                    // A group without web pages does not show.
                    groups::Kind::Web => {}
                },
            },
            Hit::TabClose(index) => self.ask_close_tab(event_loop, wid, index),
            Hit::NewTab => self.run(event_loop, wid, Action::NewTab),
            Hit::NewFile => self.run(event_loop, wid, Action::ToggleFinder),
            Hit::NewWebTab => {
                self.open_web_tab(wid, PERSONS, None, true);
            }
            Hit::FinderButton => self.run(event_loop, wid, Action::ToggleFinder),
            Hit::HistoryButton => self.run(event_loop, wid, Action::ToggleHistory),
            Hit::SplitButton => self.run(event_loop, wid, Action::SplitRight),
            Hit::WatermarkButton => self.run(event_loop, wid, Action::ToggleWatermark),
            Hit::GlassButton => self.run(event_loop, wid, Action::ToggleGlass),
            Hit::FinderItem(row) => self.open_found(wid, row),
            Hit::HistoryItem(row) => self.pick_history(wid, row),
            Hit::FinderMode(text) => {
                if let Some(finder) = win.finder.as_mut() {
                    finder.set_mode(if text { finder::Mode::Text } else { finder::Mode::Files });
                    win.window.request_redraw();
                }
            }
            Hit::FinderOption(k) => {
                if let Some(finder) = win.finder.as_mut() {
                    finder.toggle(|o| finder_option(o, k));
                    win.window.request_redraw();
                }
            }
            Hit::FillSlider | Hit::BlurSlider => {
                win.drag = Some(if hit == Hit::FillSlider {
                    Drag::Fill
                } else {
                    Drag::Blur
                });
                self.drag_to(wid, x, y);
            }
            Hit::SidebarButton => self.run(event_loop, wid, Action::ToggleSidebar),
            Hit::Sidebar => {
                let focus = self.focused_pane(wid);
                self.end_composition(wid, focus);
                if let Some(win) = self.windows.get_mut(&wid) {
                    win.sidebar.focused = true;
                    win.window.request_redraw();
                }
            }
            Hit::SidebarRow(row) => self.sidebar_click(wid, row),
            Hit::SidebarEdge => win.drag = Some(Drag::Sidebar),
            Hit::GitButton => self.toggle_git(wid),
            Hit::ReviewButton => self.toggle_review(wid),
            Hit::WebButton => self.run(event_loop, wid, Action::ToggleWebPanes),
            Hit::SwarmButton => self.run(event_loop, wid, Action::ToggleSwarm),
            Hit::SwarmRow(lit) => self.workers_click(wid, lit),
            Hit::SwarmDo(deed) => self.swarm_deed(wid, deed),
            Hit::PhoneButton => self.run(event_loop, wid, Action::TogglePhone),
            Hit::PhoneDo(deed) => self.phone_deed(wid, deed),
            // Lit, it closes Pilot, also while something else has the keys.
            Hit::PilotToggle => self.choose(event_loop, wid, Action::TogglePilot),
            Hit::MenuButton | Hit::VoiceLanguage | Hit::WebEngine(_) => self.open_popup(wid, hit),
            Hit::Pilot | Hit::PilotField | Hit::PilotChip(_) | Hit::PilotAround(_) | Hit::PilotRemove(_) | Hit::PilotRequest | Hit::PilotDropRequest | Hit::PilotCancel | Hit::PilotTalk | Hit::PilotHush | Hit::PilotButton(_) | Hit::PilotLine(_) => {}
            // For the window that has one: `CouncilView::act_of`.
            Hit::Council(_) => {}
            Hit::Finder | Hit::History | Hit::Swarm | Hit::Phone | Hit::Glass | Hit::Find | Hit::Rename | Hit::SidebarField | Hit::SidebarNote | Hit::Menu | Hit::MenuItem(_) => {}
            Hit::Git
            | Hit::GitSection(_)
            | Hit::GitHelp
            | Hit::GitExpand
            | Hit::GitFetch
            | Hit::GitField(_)
            | Hit::GitRow(_)
            | Hit::GitRowAction(..)
            | Hit::GitAction(_)
            | Hit::GitItem(_)
            | Hit::GitLink(_)
            | Hit::GitDialog(_)
            | Hit::GitSheet
            | Hit::GitScrim
            | Hit::GitPopover
            | Hit::GitMore => {}
            Hit::WebBack(i)
            | Hit::WebForward(i)
            | Hit::WebReload(i)
            | Hit::WebAddress(i)
            | Hit::WebSystem(i)
            | Hit::WebClose(i)
            | Hit::WebTakeOver(i)
            | Hit::WebHandBack(i)
            | Hit::WebDeny(i)
            | Hit::WebOnce(i)
            | Hit::WebAlways(i)
            | Hit::WebExtra(i, _)
            | Hit::WebRetry(i) => {
                if let Some(&(id, _)) = win.rects.get(i) {
                    self.web_click(event_loop, wid, id, hit);
                }
            }
        }
        true
    }

    fn pane_motion(&mut self, wid: WindowId, id: u64) {
        let (Some(win), Some(pane)) = (self.windows.get(&wid), self.panes.get_mut(&id)) else {
            return;
        };
        let (x, y) = win.pos();
        let (col, row, side) = pane.mouse_cell(win.metrics, x, y);
        let mode = pane.mode();
        // A drag goes where its press went (the program, or a selection),
        // whatever Shift does meanwhile; with no button held, Shift decides.
        let to_app = match (pane.mouse_buttons.first(), pane.selecting) {
            (Some(_), _) => true,
            (None, true) => false,
            (None, false) => !shift_selects(mode, win.mods),
        };
        if to_app && mode.intersects(TermMode::MOUSE_MODE) {
            // Pixel reports (1016) move with every pixel, cell reports
            // with every cell.
            if !mode.contains(TermMode::SGR_PIXELS_MOUSE) && pane.last_report_cell == Some((col, row)) {
                return;
            }
            pane.last_report_cell = Some((col, row));
            let button = match pane.mouse_buttons.first() {
                Some(b) if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) => b,
                None if mode.contains(TermMode::MOUSE_MOTION) => 3,
                _ => return,
            };
            pane.report(button + 32, true, (col, row), (x, y), win.mods);
        } else if pane.selecting {
            let point = pane.grid_point(col, row);
            pane.term.lock().term.update_selection(point, side);
            win.window.request_redraw();
        }
    }

    /// End the drag in pane `id` whose releases will not come: its
    /// selection stops following the pointer, a pending link click is
    /// dropped, and the program is told each button it got the press of is
    /// released, so it does not take hovering for a drag.
    fn end_pane_drag(&mut self, id: u64) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        pane.selecting = false;
        pane.link_click = false;
        let mut buttons = std::mem::take(&mut pane.mouse_buttons);
        let Some(win) = self.windows.get(&pane.window) else {
            return;
        };
        if buttons.is_empty() || !pane.mode().intersects(TermMode::MOUSE_MODE) {
            return;
        }
        let (x, y) = win.pos();
        let (col, row, _) = pane.mouse_cell(win.metrics, x, y);
        pane.last_report_cell = Some((col, row));
        while let Some(code) = buttons.first() {
            buttons.remove(code);
            pane.report(code, false, (col, row), (x, y), win.mods);
        }
    }

    /// The window lost focus: releases of buttons held now may never come
    /// (a system gesture or screenshot took the pointer mid-drag), so end
    /// every drag in it. A release that still comes later finds nothing
    /// held and is dropped.
    pub(super) fn end_drags(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let drag = win.drag.take();
        let dropped = win.captured.drop_all();
        win.refresh_hover();
        if matches!(drag, Some(Drag::Fill | Drag::Blur)) {
            self.save_glass();
        }
        if let Some(id) = dropped {
            self.end_pane_drag(id);
        }
    }

    fn pane_button(&mut self, wid: WindowId, id: u64, pressed: bool, button: MouseButton) {
        let (Some(win), Some(pane)) = (self.windows.get(&wid), self.panes.get_mut(&id)) else {
            return;
        };
        let Some(code) = button_code(button) else {
            return;
        };
        let (x, y) = win.pos();
        let (col, row, side) = pane.mouse_cell(win.metrics, x, y);
        // Cmd+click opens a link, also when the program wants the mouse
        // (the mouse protocols cannot report Cmd anyway); the program never
        // gets the click.
        if code == 0 && pressed && win.mods.super_key() {
            pane.link_click = true;
            let point = pane.grid_point(col, row);
            let abs = (pane.term.lock().term.abs_line(point.line), point.col);
            let now = Instant::now();
            // The second press of a double-click on what it opened.
            if pane.link_opened.is_some_and(|(at, p)| p == abs && now - at < MULTI_CLICK) {
                return;
            }
            let link = openable_link(&pane.term.lock().term, point);
            if let Some(link) = link {
                pane.link_opened = Some((now, abs));
                self.follow_link(wid, &link.uri);
                return;
            }
            // Else a file or directory named in the text.
            self.link_wait = Some(LinkWait { pane: id, abs: abs.0, col: abs.1, at: now });
            self.open_waiting_link(wid);
            return;
        }
        if code == 0 && !pressed && std::mem::take(&mut pane.link_click) {
            return;
        }
        let mode = pane.mode();
        if !pressed {
            // A release goes where its press went, whatever Shift does
            // meanwhile: to the program if it got this button's press. A
            // left release ends the selection drag either way.
            let to_app = pane.mouse_buttons.remove(code);
            if code == 0 {
                pane.selecting = false;
            }
            if to_app && mode.intersects(TermMode::MOUSE_MODE) {
                pane.last_report_cell = Some((col, row));
                pane.report(code, false, (col, row), (x, y), win.mods);
            }
            return;
        }
        if mode.intersects(TermMode::MOUSE_MODE) && !shift_selects(mode, win.mods) {
            pane.mouse_buttons.insert(code);
            pane.last_report_cell = Some((col, row));
            pane.report(code, true, (col, row), (x, y), win.mods);
            return;
        }
        if code != 0 {
            return;
        }

        let point = pane.grid_point(col, row);
        if win.mods.super_key() {
            // Cmd+click away from a link does nothing.
            return;
        }
        if win.mods.shift_key() {
            // Shift+click extends the selection to the click: the end
            // farther from it stays put. A word or line selection goes on
            // by characters from its edge.
            let mut guard = pane.term.lock();
            let term = &mut guard.term;
            if let Some(range) = term.selection_range() {
                let (anchor, anchor_side) = if extend_keeps_start(range.start, range.end, point, term.cols()) {
                    (range.start, Side::Left)
                } else {
                    (range.end, Side::Right)
                };
                let kind = if range.block { SelectionKind::Block } else { SelectionKind::Simple };
                term.start_selection(kind, anchor, anchor_side);
                term.update_selection(point, side);
                drop(guard);
                pane.last_click = None;
                pane.selecting = true;
                win.window.request_redraw();
                return;
            }
        }

        let now = Instant::now();
        let count = match pane.last_click {
            Some((at, p, n)) if p == point && now - at < MULTI_CLICK => n % 3 + 1,
            _ => 1,
        };
        pane.last_click = Some((now, point, count));
        let kind = match count {
            1 => SelectionKind::Simple,
            2 => SelectionKind::Semantic,
            _ => SelectionKind::Lines,
        };
        pane.term.lock().term.start_selection(kind, point, side);
        pane.selecting = true;
        win.window.request_redraw();
    }

    pub(super) fn mouse_wheel(&mut self, wid: WindowId, delta: MouseScrollDelta) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let (x, y) = win.pos();
        let hit = win.hit(x, y);
        win.drop_tip();
        // A menu is modal: nothing behind it scrolls. It scrolls itself
        // when the window is too short for it.
        if win.menu_open() {
            if matches!(hit, Hit::Menu | Hit::MenuItem(_)) {
                let s = win.window.scale_factor() as f32;
                let height = ui::menu_area(win.size.width as f32, win.size.height as f32, s).h / s;
                let scrolled = match (&mut win.popup, &mut win.sidebar.menu) {
                    (Some(popup), _) => scroll_menu(popup, delta, s, height),
                    (_, Some(menu)) => scroll_menu(menu, delta, s, height),
                    _ => false,
                };
                if scrolled {
                    win.window.request_redraw();
                }
            }
            return;
        }
        if matches!(hit, Hit::Pilot | Hit::PilotLine(_)) && self.pilot_wheel(wid, delta) {
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if let Some(finder) = win.finder.as_mut() {
            // The finder is modal: the wheel scrolls its list or nothing.
            if matches!(hit, Hit::Finder | Hit::FinderItem(_)) {
                let rows = ui::finder_rows(win.size.height as f32, win.window.scale_factor() as f32);
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        finder.scroll_px = 0.0;
                        -y.round() as i32
                    }
                    MouseScrollDelta::PixelDelta(p) => {
                        let row = ui::finder_row_height(win.window.scale_factor() as f32) as f64;
                        wheel_steps(&mut finder.scroll_px, -p.y, row)
                    }
                };
                let before = finder.scroll;
                finder.scroll_by(lines, rows);
                if finder.scroll != before {
                    win.window.request_redraw();
                }
            }
            return;
        }
        if let Some(history) = win.history.as_mut() {
            // Modal too.
            if matches!(hit, Hit::History | Hit::HistoryItem(_)) {
                let rows = ui::finder_rows(win.size.height as f32, win.window.scale_factor() as f32);
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        history.scroll_px = 0.0;
                        -y.round() as i32
                    }
                    MouseScrollDelta::PixelDelta(p) => {
                        let row = ui::finder_row_height(win.window.scale_factor() as f32) as f64;
                        wheel_steps(&mut history.scroll_px, -p.y, row)
                    }
                };
                let before = history.scroll;
                history.scroll_by(lines, rows);
                if history.scroll != before {
                    win.window.request_redraw();
                }
            }
            return;
        }
        if win.phone.open {
            // All of it shows.
            return;
        }
        if win.workers.open {
            // Modal too.
            if matches!(hit, Hit::Swarm | Hit::SwarmRow(_) | Hit::SwarmDo(_)) {
                self.workers_wheel(wid, delta);
            }
            return;
        }
        if on_git(hit) {
            let points = match delta {
                MouseScrollDelta::LineDelta(_, y) => -y * gitpanel::WHEEL_LINE,
                MouseScrollDelta::PixelDelta(p) => -p.y as f32 / win.scale(),
            };
            let from_right = (win.size.width as f32 - x) / win.scale();
            win.git.scroll_at(points, from_right);
            win.window.request_redraw();
            return;
        }
        if matches!(hit, Hit::Sidebar | Hit::SidebarRow(_) | Hit::SidebarEdge | Hit::SidebarField) {
            let s = win.scale();
            let rows = ui::sidebar_rows(win.size.height as f32, s);
            let Some(tree) = win.sidebar.tree_mut() else {
                return;
            };
            let lines = match delta {
                MouseScrollDelta::LineDelta(_, y) => {
                    tree.scroll_px = 0.0;
                    -(y * 3.0).round() as isize
                }
                MouseScrollDelta::PixelDelta(p) => {
                    let row = ui::sidebar_row_height(s) as f64;
                    wheel_steps(&mut tree.scroll_px, -p.y, row) as isize
                }
            };
            let before = tree.first;
            tree.scroll_by(lines, rows);
            if tree.first != before {
                win.window.request_redraw();
            }
            return;
        }
        if matches!(hit, Hit::Tab(_) | Hit::TabClose(_) | Hit::TabsMore(_)) {
            // Either wheel axis scrolls a tab strip that does not fit.
            let tabs = match delta {
                MouseScrollDelta::LineDelta(dx, dy) => {
                    win.tab_scroll_px = 0.0;
                    let d = if dx.abs() > dy.abs() { -dx } else { -dy };
                    d.signum() as i32 * (d.abs() > 0.0) as i32
                }
                MouseScrollDelta::PixelDelta(p) => {
                    let d = if p.x.abs() > p.y.abs() { -p.x } else { -p.y };
                    wheel_steps(&mut win.tab_scroll_px, d, 40.0 * win.window.scale_factor())
                }
            };
            if tabs != 0 {
                self.scroll_tabs(wid, tabs);
            }
            return;
        }
        if let Some(id) = win.pane_at(x, y)
            && matches!(hit, Hit::None | Hit::WebExtra(..))
            && self.panes.get(&id).and_then(|p| p.web.as_ref()).is_some_and(|w| w.tools.list.is_some())
        {
            let points = match delta {
                MouseScrollDelta::LineDelta(_, y) => -y * gitpanel::WHEEL_LINE,
                MouseScrollDelta::PixelDelta(p) => -p.y as f32 / win.scale(),
            };
            self.scroll_web_list(id, points);
            return;
        }
        if hit != Hit::None {
            return;
        }
        let Some(pane) = win.pane_at(x, y).and_then(|id| self.panes.get_mut(&id)) else {
            return;
        };
        // Around a preview (its chip's band, the padding) or a web page the
        // wheel does nothing: the program under it is not shown.
        if pane.preview.is_some() || pane.web.is_some() {
            return;
        }
        let delta = if win.mods.shift_key() { shift_wheel(delta) } else { delta };
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => {
                pane.scroll_px = 0.0;
                (y * 3.0).round() as i32
            }
            // A trackpad: a line per cell height of travel, the swipe's
            // momentum included (macOS sends it as more of these).
            MouseScrollDelta::PixelDelta(p) => wheel_steps(&mut pane.scroll_px, p.y, win.metrics.cell_h as f64),
        };
        if lines == 0 {
            return;
        }
        let count = lines.unsigned_abs() as usize;
        let mode = pane.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !win.mods.shift_key() {
            let (col, row, _) = pane.mouse_cell(win.metrics, x, y);
            let button = if lines > 0 { 64 } else { 65 };
            pane.report_n(button, true, count, (col, row), (x, y), win.mods);
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            let prefix = if mode.contains(TermMode::APP_CURSOR) {
                "\x1bO"
            } else {
                "\x1b["
            };
            let arrow = if lines > 0 { 'A' } else { 'B' };
            pane.write(format!("{prefix}{arrow}").repeat(count).into_bytes());
        } else {
            pane.term.lock().term.scroll_display(Scroll::Delta(lines));
            win.window.request_redraw();
            // Other text is under the pointer now.
            self.update_link_hover(wid);
        }
    }
}
