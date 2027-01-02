mod agents;
mod chrome;
mod close;
mod council;
// Not all of it is asked for until the windows hold a Council.
#[allow(dead_code, unused_imports)]
#[path = "app/council/shown.rs"]
pub mod council_shown;
mod fields;
mod fnkey;
pub(crate) mod following;
mod keyboard;
mod links;
mod menus;
mod mouse;
mod native;
mod opening;
mod palettes;
mod pane;
mod pilot;
#[cfg(test)]
mod pilot_tests;
mod pointer;
mod remote;
mod previews;
mod ptyevents;
mod reviews;
mod running;
mod saving;
mod shortcuts;
mod sidepanels;
mod swarm;
#[cfg(test)]
mod swarm_over_tests;
#[cfg(test)]
mod swarm_tests;
#[cfg(test)]
mod swarm_turn_tests;
mod teardown;
#[cfg(test)]
mod teardown_tests;
mod voice;
mod web;
mod webasks;
mod webbeside;
mod webevents;
mod webkeys;
mod webopening;
mod win;
#[cfg(test)]
mod workspace_tests;

use super::*;

pub(crate) use close::*;
pub(crate) use council::{Council, takes as takes_councils};
pub(crate) use links::*;
use menus::*;
pub(crate) use native::*;
pub(crate) use palettes::*;
pub(crate) use pane::*;
pub(crate) use pilot::pages::PageAsk;
pub(crate) use pilot::sources::Came;
#[cfg(test)]
pub(crate) use pilot::{pointing::tests::scenarios::Panes as PanesOfPilot, sources::tests::{pictured, pictured_diff}};
pub(crate) use pointer::*;
pub(crate) use remote::Remote;
pub(crate) use saving::*;
pub(crate) use shortcuts::*;
pub(crate) use swarm::{Line, RunShares, Shots, Showing, SwarmKey};
#[cfg(test)]
pub(crate) use swarm::Queued;
use web::*;
use webbeside::*;
pub(crate) use win::*;

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        startup::mark_once("resumed");
        if self.gpu.is_none() {
            event_loop.set_allows_automatic_window_tabbing(false);
            let gpu = match self.early.as_mut() {
                Some(early) => early.gpu(),
                None => Gpu::new(event_loop.owned_display_handle()),
            };
            self.gpu = Some(gpu);
            self.early = None;
            startup::mark("gpu ready");
            unbind_menu_quit();
            let proxy = self.proxy.clone();
            fnkey::watch(move |key, at| {
                let _ = proxy.send_event(UserEvent::Fn(key, at));
            });
            // The menu's Quit, the Dock and logout ask through here too.
            let proxy = self.proxy.clone();
            event_loop.on_terminate_request(move || {
                let _ = proxy.send_event(UserEvent::Quit);
            });
        }
        if self.windows.is_empty() {
            let restored = self
                .restore
                .take()
                .is_some_and(|saved| self.restore_session(event_loop, saved));
            // A directory given on the command line opens on top of the
            // restored session, or instead of the usual first window.
            if !restored && self.pending_open.is_empty() {
                self.open_window(event_loop, None);
            }
            startup::mark_once("window opened");
        }
        for open in std::mem::take(&mut self.pending_open) {
            self.open_request(event_loop, open);
        }
        self.remote_ready();
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Pty(id, event) => self.pty_event(event_loop, id, event),
            UserEvent::Git(id, info) => self.git_result(id, info),
            UserEvent::Open(open) if self.gpu.is_none() => self.pending_open.push(open),
            UserEvent::Open(open) => self.open_request(event_loop, open),
            UserEvent::Segment(segment) => self.set_segment(segment),
            UserEvent::Tabs(reply) => {
                let _ = reply.try_send(Ok(instance::format_tabs(&self.tab_list())));
            }
            UserEvent::SelectTab(select, reply) => {
                let _ = reply.try_send(self.select_numbered_tab(select).map(|()| String::new()));
            }
            UserEvent::Quit => self.quit(event_loop),
            UserEvent::Paths => {
                let ids: Vec<WindowId> = self.windows.keys().copied().collect();
                if let Some(wid) = self.link_wait.as_ref().and_then(|w| self.panes.get(&w.pane)).map(|p| p.window) {
                    self.open_waiting_link(wid);
                }
                for wid in ids {
                    self.update_link_hover(wid);
                }
            }
            UserEvent::Finder(wid) => self.finder_found(wid),
            UserEvent::History(wid) => self.history_read(wid),
            UserEvent::Sidebar(wid) => {
                if let Some(win) = self.windows.get_mut(&wid)
                    && win.sidebar.poll()
                {
                    win.window.request_redraw();
                    // The entry being renamed, or the folder a new one goes
                    // in, is gone: so is the field, and the keys go back to
                    // the tree.
                    if win.sidebar.field_lost() && drop_field(win) {
                        self.update_ime_area(wid);
                        self.sync_ime(wid);
                    }
                }
            }
            UserEvent::GitPanel(wid) => {
                if let Some(win) = self.windows.get_mut(&wid)
                    && win.git.poll()
                {
                    win.window.request_redraw();
                    let changed = win.git.take_changed();
                    self.see_places(wid);
                    // The panel switched, made or checked out a branch,
                    // committed or pulled: the branch chips and titles of
                    // the panes in that repository are read again now,
                    // not at their shell's next prompt.
                    if let Some(root) = changed {
                        self.folder_worked(&root);
                        // The focused pane, which the panel follows, even
                        // when its directory is spelt another way.
                        let mut ids: Vec<u64> = self.panes.values().filter(|p| p.git.cwd.as_ref().is_some_and(|c| c.starts_with(&root))).map(|p| p.id).collect();
                        if let Some(id) = self.focused_pane(wid).filter(|id| !ids.contains(id)) {
                            ids.push(id);
                        }
                        for id in ids {
                            self.request_git(id, git::Ask::Now);
                        }
                    }
                    self.update_ime_area(wid);
                    self.sync_ime(wid);
                }
            }
            UserEvent::Files(wid, job, result) => self.files_done(wid, job, result),
            UserEvent::Preview => self.preview_events(),
            UserEvent::Browser => self.browser_events(),
            UserEvent::ChromeCleared(result) => self.say(result.map_or_else(|why| why, |()| "The Chrome profile is deleted".into())),
            UserEvent::Web(web, reply, asked) => {
                // Held up (a question of NyX's was open), its sender was
                // told that NyX is busy: it must not run after all.
                let answer = if web.is_result() || !instance::too_late(asked, Instant::now()) {
                    Ok(self.web_request(&web))
                } else {
                    self.swarm_too_late(&web);
                    Err(instance::BUSY.to_string())
                };
                let _ = reply.try_send(answer);
            }
            UserEvent::Review(message, reply, asked) => {
                let _ = reply.try_send(self.review_request(*message, asked));
            }
            UserEvent::Remote(event) => self.remote_event(event_loop, event),
            UserEvent::Agent(ask, reply) => {
                let answer = self.agent_request(&ask);
                self.council_told(&ask, answer, reply);
            }
            UserEvent::Council(event) => self.council_request(event),
            UserEvent::PilotAnswer(wid, ticket, came) => self.pilot_answer(wid, ticket, came),
            UserEvent::PilotAgents(wid, look, places) => self.agents_came(wid, look, &places),
            UserEvent::PilotWent(wid) => self.pilot_went(wid),
            UserEvent::Pilot(ask, reply, asked) => {
                let late = instance::too_late(asked, Instant::now());
                let _ = reply.try_send(if late { Err(instance::BUSY.into()) } else { self.pilot_request(&ask) });
            }
            UserEvent::PreviewPage(id, render, page) => self.preview_page(id, render, page),
            UserEvent::Voice(id, event) => self.voice_event(id, event),
            UserEvent::Fn(key, at) => self.fn_key(key, at),
            UserEvent::Images(id) => {
                let Some(pane) = self.panes.get(&id) else {
                    return;
                };
                let redraw = pane.term.lock().poll_images();
                if redraw {
                    self.screen_changed(id);
                }
                if redraw
                    && let Some(win) = self.windows.get(&pane.window)
                {
                    win.window.request_redraw();
                }
            }
        }
    }

    /// Wakes the loop for synchronized updates that are about to time out;
    /// otherwise it sleeps until the next event.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // A click in a page moves the focus before who has the keys is
        // looked at below.
        self.browser_events();
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        for win in self.windows.values_mut() {
            match win.sync_redraw {
                Some(at) if at <= now => {
                    win.sync_redraw = None;
                    win.window.request_redraw();
                }
                Some(at) => next = Some(next.map_or(at, |n| n.min(at))),
                None => {}
            }
            // A shown sidebar looks for changed directories now and then,
            // while its window has the focus.
            if win.focused && win.sidebar_px() > 0.0 {
                let mut at = *win.sidebar.refresh_at.get_or_insert(now + sidebar::REFRESH);
                if at <= now {
                    win.sidebar.refresh();
                    at = now + sidebar::REFRESH;
                    win.sidebar.refresh_at = Some(at);
                }
                next = Some(next.map_or(at, |n| n.min(at)));
            }
            // The pointer has rested on a button: its tip, unless something
            // lies over the panes or another window is in use.
            let (tip, at) = win.tips.poll(now);
            if tip && win.focused && !win.menu_open() && !win.glass_open && !win.list_open() && win.finder.is_none() && win.history.is_none() {
                win.window.request_redraw();
            } else if tip {
                win.tips.put_away();
            }
            if let Some(at) = at {
                next = Some(next.map_or(at, |n| n.min(at)));
            }
            // The Git panel's "fetched … ago" says something else.
            let (fire, at) = win.git.due(now);
            if fire {
                win.window.request_redraw();
            }
            if let Some(at) = at {
                next = Some(next.map_or(at, |n| n.min(at)));
            }
            // GitHub is read again now and then while the panel shows in
            // the focused window.
            // A read started shows ("refreshing…"): drawn now, not at the
            // next event.
            let rev = win.git.rev();
            if let Some(at) = win.git.github_due(now, win.focused) {
                next = Some(next.map_or(at, |n| n.min(at)));
            }
            if win.git.rev() != rev {
                win.window.request_redraw();
            }
            // A note of the sidebar goes after a while.
            if let Some((_, at)) = &win.sidebar.note {
                let at = *at;
                if at <= now {
                    win.sidebar.note = None;
                    win.window.request_redraw();
                } else {
                    next = Some(next.map_or(at, |n| n.min(at)));
                }
            }
        }
        // Pages whose time has come, before the keys and the session are
        // looked at: they can change both.
        if let Some(at) = self.web_time(now) {
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        // Fn is held, and may be to talk; or the last words are to come. Or an
        // agent's pointer moves, or a page does not answer.
        for at in [self.dictation_due(now), self.fn_due(now), self.voice_due(now), self.pilot_due(now), self.pages_due(now), self.remote_due(now), self.council_due(now)].into_iter().flatten() {
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        // Whatever moved the keys outside a window's own events (a pane
        // that ended, a reply from git) left the input method set for
        // what had them before.
        let wids: Vec<WindowId> = self.windows.keys().copied().collect();
        for wid in wids {
            self.sync_ime(wid);
        }
        match self.session_due {
            Some(at) if at <= now => self.save_session(),
            Some(at) => next = Some(next.map_or(at, |n| n.min(at))),
            None => {}
        }
        if self.closing_due.is_some_and(|at| at <= now) {
            self.drive_closing(event_loop);
        }
        if let Some(at) = self.closing_due {
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        // The files of the previews shown are looked at now and then.
        if let Some(at) = self.preview_look(now) {
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        for flash in [&mut self.glass_flash, &mut self.says.1] {
            match flash.poll(now) {
                status::FlashPoll::Expired => {
                    for win in self.windows.values() {
                        win.window.request_redraw();
                    }
                }
                status::FlashPoll::At(at) => next = Some(next.map_or(at, |n| n.min(at))),
                status::FlashPoll::Idle => {}
            }
        }
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    /// Quitting (also at logout or restart): keep the windows still open.
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.voice_session = None;
        self.end_remote();
        self.save_session();
        if !self.config.restore_session {
            // Of the sessions before that was turned off.
            self.clear_session();
        }
        self.end_downloads();
        self.stores.save_now(webstores::WAITS);
        webview::chrome::quit();
        self.leave_tailscale();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: WindowEvent) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // What has the keys may have changed: the input method follows.
        let keys = matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_) | WindowEvent::MouseInput { .. } | WindowEvent::Focused(_));
        match event {
            WindowEvent::CloseRequested => self.ask_close_window(event_loop, wid),
            WindowEvent::RedrawRequested => self.draw(wid),
            WindowEvent::KeyboardInput { event, .. } => self.keyboard(event_loop, wid, event),
            WindowEvent::Ime(ime) => self.ime(event_loop, wid, ime),
            WindowEvent::ModifiersChanged(mods) => {
                win.mods = mods.state();
                self.update_link_hover(wid);
            }
            WindowEvent::CursorMoved { position, .. } => self.cursor_moved(wid, position),
            WindowEvent::CursorLeft { .. } => self.cursor_left(wid),
            WindowEvent::MouseInput { state, button, .. } => {
                self.mouse_input(event_loop, wid, state, button)
            }
            WindowEvent::MouseWheel { delta, .. } => self.mouse_wheel(wid, delta),
            WindowEvent::Resized(_) => {
                // The event can be stale: the one for the size the window was
                // created with arrives after the resize that opening the
                // window asks for. Laying out for it would reflow the whole
                // scrollback twice (and signal the shell twice), so go by the
                // size the window has now.
                let size = win.window.inner_size();
                if let Some(gpu) = self.gpu.as_ref() {
                    win.surface.resize(gpu, size.width, size.height);
                }
                win.size = size;
                // Its button is somewhere else now.
                win.popup = None;
                win.reveal_active = true;
                win.note_windowed_frame();
                let rows = ui::finder_rows(size.height as f32, win.scale());
                if let Some(finder) = win.finder.as_mut() {
                    finder.reveal(rows);
                }
                if let Some(history) = win.history.as_mut() {
                    history.reveal(rows);
                }
                self.relayout(wid);
                self.update_ime_area(wid);
                self.redraw(wid);
                self.mark_session();
            }
            WindowEvent::Moved(_) => {
                win.note_windowed_frame();
                self.mark_session();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                // The pixel size changes with the scale, and the `Resized`
                // that follows comes after this layout: lay out at the new
                // size now, so panes get one resize, not one at the stale
                // size and another at the right one. `Resized` then finds
                // the grid unchanged.
                let size = win.window.inner_size();
                if let Some(gpu) = self.gpu.as_ref() {
                    win.surface.resize(gpu, size.width, size.height);
                }
                win.size = size;
                self.refresh_metrics(Some(wid));
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.fn_left();
                    let focus = self.focused_pane(wid);
                    self.end_composition(wid, focus);
                    self.end_drags(wid);
                    // An open menu closes when the app or window goes to
                    // the back, as a system menu does.
                    if let Some(win) = self.windows.get_mut(&wid) {
                        win.sidebar.menu = None;
                        win.popup = None;
                        win.drop_tip();
                    }
                }
                let Some(win) = self.windows.get_mut(&wid) else {
                    return;
                };
                win.focused = focused;
                // The Git panel's popovers stay (see `Panel::window_focus`).
                win.git.window_focus(focused);
                if focused {
                    win.focused_at = Instant::now();
                    // A window with the focus is in sight, whatever the last
                    // occlusion event said: its previews show again.
                    win.occluded = false;
                }
                win.window.request_redraw();
                if let Some(pane) = self.focused(wid) {
                    pane.focus_report(focused);
                    if focused {
                        self.request_git(pane.id, git::Ask::Now);
                    }
                }
                if focused {
                    self.fn_look();
                    if let Some(id) = self.focused_pane(wid) {
                        self.looked_at(wid, id);
                    }
                }
            }
            WindowEvent::Occluded(occluded) => {
                win.occluded = occluded;
                if !occluded {
                    win.window.request_redraw();
                } else {
                    self.sync_previews(wid);
                    self.sync_browsers(wid);
                }
            }
            _ => {}
        }
        if keys {
            self.sync_ime(wid);
        }
    }
}
