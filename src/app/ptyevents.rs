use nyx_edit::pointing::{DOOR_VAR, Door};

use super::*;

/// Terminal events, commands and keyboard.
impl App {
    pub(super) fn clipboard_text(&mut self) -> String {
        let Some(clipboard) = self.clipboard.as_mut() else {
            return String::new();
        };
        clipboard.get_text().unwrap_or_default()
    }

    /// Paste `text` into the focused pane of `wid`, as ⌘V does: bracketed
    /// when its program asked for it, at the bottom of its screen.
    pub(super) fn paste(&mut self, wid: WindowId, text: &str) {
        if let Some(pane) = self.focused(wid).filter(|p| p.web.is_none())
            && !text.is_empty()
        {
            let mode = {
                let mut guard = pane.term.lock();
                let term = &mut guard.term;
                term.scroll_display(Scroll::Bottom);
                term.clear_selection();
                term.mode()
            };
            pane.type_in(input::paste(text, mode));
            self.redraw(wid);
        }
    }

    pub(super) fn set_clipboard(&mut self, text: String) {
        if let Some(clipboard) = self.clipboard.as_mut()
            && let Err(err) = clipboard.set_text(text)
        {
            eprintln!("nyx: clipboard: {err}");
        }
    }

    pub(super) fn pty_event(&mut self, event_loop: &ActiveEventLoop, id: u64, event: nyx_pty::Event) {
        match event {
            // Sent after the last of the child's output was parsed.
            nyx_pty::Event::Exit(status) => {
                // A web pane does not need its program: the page stays.
                if self.panes.get(&id).is_some_and(|p| p.web.is_some()) {
                    return;
                }
                let pane = match self.panes.get_mut(&id) {
                    Some(pane) => Some(pane),
                    None => self.prespawned.as_mut().filter(|p| p.id == id),
                };
                // An editor quit cleanly closes its tab however soon.
                let clean = status.is_some_and(|s| s.success());
                match pane {
                    Some(pane) if !pane.ended && pane.started.elapsed() < EARLY_EXIT && !(pane.editor.is_some() && clean) => {
                        end_pane(pane, &exit_notice(status));
                        let wid = pane.window;
                        self.redraw(wid);
                        self.terminal_ended(id);
                        self.remote_changed();
                        self.screen_ended(id);
                    }
                    _ => self.close_pane(event_loop, id),
                }
                self.drive_closing(event_loop);
            }
            nyx_pty::Event::Wakeup => {
                self.screen_changed(id);
                self.pane_output(id);
                if self.closing.as_ref().is_some_and(|c| c.current() == Some(id)) {
                    self.drive_closing(event_loop);
                }
            }
        }
    }

    /// New output was parsed: redraw, and act on what the terminal reported.
    fn pane_output(&mut self, id: u64) {
        let Some(pane) = self.panes.get(&id) else {
            return;
        };
        startup::mark_once("first shell output");
        let wid = pane.window;
        // Collecting an empty drain does not allocate.
        let (events, editing): (Vec<nyx_vt::Event>, bool) = {
            let mut guard = pane.term.lock();
            let editing = input::editor_mode(guard.term.mode());
            (guard.term.drain_events().collect(), editing)
        };
        let unknown_cwd = pane.cwd.is_none();
        if pane.editing != editing {
            if let Some(pane) = self.panes.get_mut(&id) {
                pane.editing = editing;
                // An editor started or left: what was known is not about it.
                forget_editor(pane);
            }
            if !editing {
                self.editor_said(id, "");
            }
            self.tab_title_changed(id);
        }
        self.owner_spoke(id);
        let mut hover = false;
        if let Some(win) = self.windows.get(&wid)
            && win.rects.iter().any(|(p, _)| *p == id)
        {
            win.window.request_redraw();
            // The text under the pointer may have changed: underline the
            // link there now, only while Cmd is held.
            hover = win.mods.super_key();
        }
        if hover {
            self.update_link_hover(wid);
        }
        // New text: search it again at the next frame.
        if let Some(find) = self.windows.get_mut(&wid).and_then(|w| w.find.as_mut())
            && find.pane == id
        {
            find.stale = true;
        }
        let last_finish = events.iter().rposition(|e| matches!(e, nyx_vt::Event::CommandFinished { .. }));
        if self.focused_pane(wid) == Some(id) {
            self.request_git(id, if last_finish.is_some() { git::Ask::Now } else { git::Ask::Output });
        }
        // A prompt (OSC 133) or a directory report (OSC 7) may follow a
        // `cd`: read the directory now rather than wait for the lookup.
        let mut read_cwd = unknown_cwd;
        let failed = self.panes.get(&id).map(|p| p.commands.failed());
        for (i, event) in events.into_iter().enumerate() {
            match event {
                nyx_vt::Event::CwdChanged(_) => read_cwd = true,
                nyx_vt::Event::Title(title) => self.set_pane_title(id, Some(title)),
                nyx_vt::Event::ResetTitle => self.set_pane_title(id, None),
                nyx_vt::Event::ClipboardStore { text, .. } => self.set_clipboard(text),
                nyx_vt::Event::Bell => {
                    // Bounce the Dock icon once, only when nobody is looking.
                    if let Some(win) = self.windows.get(&wid)
                        && !win.focused
                    {
                        win.window
                            .request_user_attention(Some(UserAttentionType::Informational));
                    }
                }
                nyx_vt::Event::CommandStarted { abs_row } => {
                    if let Some(pane) = self.panes.get_mut(&id) {
                        pane.commands.started(Instant::now());
                        pane.kept = Default::default();
                        forget_editor(pane);
                        let finished = last_finish.is_some_and(|f| f > i);
                        let cwd = pane.pty.shell_cwd();
                        // With `ssh` in front, a command of the shell over
                        // there: inside the remote block.
                        let remote = pane.pty.live_shell_pid().is_some_and(git::foreground_remote);
                        if remote {
                            pane.blocks.saw_remote();
                        }
                        paths::command_started(&mut pane.blocks, &pane.term.lock().term, cwd, abs_row, finished);
                        if remote {
                            pane.blocks.saw_remote();
                        }
                    }
                    self.remote_command(id, true);
                }
                nyx_vt::Event::CommandFinished { exit } => {
                    if let Some(pane) = self.panes.get_mut(&id) {
                        pane.commands.finished(exit, Instant::now());
                        pane.kept = Default::default();
                        forget_editor(pane);
                        let remote = pane.pty.live_shell_pid().is_some_and(git::foreground_remote);
                        pane.blocks.ended(remote);
                        pane.segments.command_finished();
                        if std::mem::take(&mut pane.title_by_job) {
                            self.tab_title_changed(id);
                        }
                    }
                    self.remote_command(id, false);
                    read_cwd = true;
                    // Back at the prompt: what the command did shows in the
                    // Git panel.
                    if self.focused_pane(wid) == Some(id)
                        && let Some(win) = self.windows.get_mut(&wid)
                    {
                        win.git.refresh();
                    }
                }
                nyx_vt::Event::ProgramStatus(text) => self.agent_wrote(id, text),
                nyx_vt::Event::UserVar { name, value } if name == session::MODIFIED_VAR => {
                    // As for the file: only NyX's own editor says it has
                    // unsaved changes; any program may clear it.
                    if !session::edit_var_taken(&value, editing, editing && !value.is_empty() && self.own_editor(id)) {
                        continue;
                    }
                    if let Some(pane) = self.panes.get_mut(&id)
                        && pane.modified != !value.is_empty()
                    {
                        pane.modified = !value.is_empty();
                        // Saved: a preview shows what was saved.
                        if !pane.modified && pane.preview.is_some() {
                            self.render_preview(id);
                        }
                        // So does git.
                        if value.is_empty() && self.focused_pane(wid) == Some(id) {
                            self.request_git(id, git::Ask::Now);
                        }
                        self.redraw(wid);
                    }
                }
                nyx_vt::Event::UserVar { name, value } if name == session::FILE_VAR || name == session::POS_VAR => {
                    // Only NyX's own editor says which file to open at the
                    // next start; any program may clear it.
                    if !session::edit_var_taken(&value, editing, editing && !value.is_empty() && self.own_editor(id)) {
                        continue;
                    }
                    if let Some(pane) = self.panes.get_mut(&id) {
                        if name == session::FILE_VAR {
                            pane.edit_file = Some(PathBuf::from(value)).filter(|f| f.is_absolute());
                            pane.edit_pos = None;
                        } else {
                            pane.edit_pos = session::parse_pos(&value);
                        }
                        self.mark_session();
                    }
                }
                nyx_vt::Event::UserVar { name, value } if name == nyx_edit::reviewed::VAR => {
                    if session::edit_var_taken(&value, editing, editing && !value.is_empty() && self.own_editor(id)) {
                        self.editor_said(id, &value);
                    }
                }
                nyx_vt::Event::UserVar { name, value } if name == DOOR_VAR => {
                    // As for the file: no other program is asked for text.
                    if session::edit_var_taken(&value, editing, editing && !value.is_empty() && self.own_editor(id))
                        && let Some(pane) = self.panes.get_mut(&id)
                    {
                        pane.edit_door = Door::parse(&value);
                    }
                }
                nyx_vt::Event::UserVar { name, value } if name == closing::ASKING_VAR => {
                    if let Some(pane) = self.panes.get_mut(&id) {
                        pane.asking = editing && !value.is_empty();
                    }
                }
                nyx_vt::Event::UserVar { name, value } => {
                    if let Some(key) = name.strip_prefix(status::PREFIX) {
                        self.agent_shows(id, key, &value);
                    }
                    if let Some(pane) = self.panes.get_mut(&id) {
                        let running = pane.commands.running();
                        pane.segments.set_var(&name, &value, running);
                    }
                }
                nyx_vt::Event::ClipboardLoad {
                    clipboard,
                    terminator,
                } => {
                    let text = self.clipboard_text();
                    if let Some(pane) = self.panes.get(&id) {
                        let mut term = pane.term.lock();
                        term.term.clipboard_reply(clipboard, &text, terminator);
                        term.flush_replies();
                    }
                }
                // The redraw requested above covers the end of a
                // synchronized update and colour changes.
                _ => {}
            }
        }
        // A command failed or started in a tab's focused pane: its dot
        // changes colour, in the background too.
        if self.panes.get(&id).map(|p| p.commands.failed()) != failed
            && self.windows.get(&wid).is_some_and(|w| w.tabs.iter().any(|t| t.focus == id))
        {
            self.redraw(wid);
        }
        if read_cwd {
            self.refresh_cwd(id);
        }
    }

    /// Read the directory of pane `id`'s shell now, for the tab title.
    fn refresh_cwd(&mut self, id: u64) {
        let Some(pane) = self.panes.get(&id).filter(|p| !p.ended) else {
            return;
        };
        let cwd = pane.pty.shell_cwd();
        self.set_cwd(id, cwd);
    }

    /// The directory of pane `id`'s shell is `cwd` (if known).
    fn set_cwd(&mut self, id: u64, cwd: Option<PathBuf>) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        if cwd.is_none() || pane.cwd == cwd {
            return;
        }
        pane.cwd = cwd;
        self.repos_changed();
        self.tab_title_changed(id);
    }

    /// Something a tab title is made of changed in pane `id`: when the pane
    /// names its tab, redraw the tab strip and update the window title.
    fn tab_title_changed(&mut self, id: u64) {
        self.remote_changed();
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        if let Some(win) = self.windows.get(&wid)
            && win.tabs.iter().any(|t| t.focus == id)
        {
            win.window.request_redraw();
            self.sync_title(wid);
        }
    }

    /// A segment from `nyx segment`: applied as if the pane had written the
    /// user variable itself. Unknown panes (closed since) are ignored.
    pub(super) fn set_segment(&mut self, segment: instance::Segment) {
        let id = segment.pane;
        self.agent_shows(id, &segment.key, &segment.text);
        let pane = match self.panes.get_mut(&id) {
            Some(pane) => pane,
            // The early shell, before it joins a window.
            None => match self.prespawned.as_mut() {
                Some(pane) if pane.id == id => pane,
                _ => return,
            },
        };
        let (wid, running) = (pane.window, pane.commands.running());
        let name = format!("{}{}", status::PREFIX, segment.key);
        // The status bar has the focused pane's. Another pane's shows once
        // that pane has the focus, which is drawn anyway.
        if pane.segments.set_var(&name, &segment.text, running) && self.focused_pane(wid) == Some(id) {
            self.redraw(wid);
        }
    }

    fn set_pane_title(&mut self, id: u64, title: Option<String>) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        // A title set while a job runs (vim, ssh) names the tab while that
        // job runs; one the shell sets at its prompt does not.
        let by_job = title.is_some() && !pane.ended && pane.pty.live_shell_pid().and_then(git::foreground_job).is_some();
        if pane.title == title && pane.title_by_job == by_job {
            return;
        }
        pane.title = title;
        pane.title_by_job = by_job;
        self.tab_title_changed(id);
    }

    pub(super) fn git_result(&mut self, id: u64, info: GitInfo) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        // Output that came while this request was out may have changed
        // the directory or the job after the worker looked: ask once more.
        if let Some(ask) = pane.git_requests.done() {
            self.send_git(id, ask);
        }
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        // The paths in what a program on another machine prints are not
        // here; a sighting from before the last command started is old news.
        if let Some(at) = info.remote_at {
            pane.blocks.saw_remote_at(at);
        }
        let same = pane.git == info;
        // A file that was changed before can have other lines now.
        self.pane_worked(id);
        let Some(pane) = self.panes.get_mut(&id).filter(|_| !same) else {
            return;
        };
        // A `cd`: worth saving, and found without polling.
        let moved = pane.git.cwd != info.cwd;
        // The job that set the title has ended.
        let job_ended = info.process.is_none() && std::mem::take(&mut pane.title_by_job);
        let cwd = info.cwd.clone();
        let files_changed = pane.git.files != info.files;
        pane.git = info;
        self.remote_changed();
        let Some(pane) = self.panes.get(&id) else { return };
        let wid = pane.window;
        if moved {
            self.mark_session();
        }
        self.set_cwd(id, cwd);
        if job_ended {
            self.tab_title_changed(id);
        }
        if self.focused_pane(wid) == Some(id) {
            // Files came or went, likely: the sidebar looks at once, and the
            // Git panel reads the status again.
            if files_changed && let Some(win) = self.windows.get_mut(&wid) {
                win.sidebar.refresh_at = Some(Instant::now());
                win.git.refresh();
            }
            self.redraw(wid);
        }
    }
}
