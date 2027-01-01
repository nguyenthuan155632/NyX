//! Voice typing: the key, the session, and where the words go.

use super::*;
use crate::voice::live::{Live, retyped};
use crate::voice::{Do, Here, MOVED, Mode, NOWHERE, Outcome, Spoken, To, goes, interpret, joined, one_line};

impl App {
    /// ⇧⌘M, from anywhere in the window: a field that is open stays, as the
    /// words can go there. False when `event` is another key.
    pub(super) fn voice_key(&mut self, event: &KeyEvent, mods: ModifiersState) -> bool {
        if !is_voice_key(event, mods) {
            return false;
        }
        if !event.repeat {
            self.toggle_voice();
        }
        true
    }

    /// ⇧⌘M, or the menu.
    pub(super) fn toggle_voice(&mut self) {
        if self.toggle_dictation() {
            return;
        }
        let what = self.voice.toggle(self.here());
        self.do_voice(what);
    }

    /// Voice expects the language of `code` from its next session on, also
    /// after a restart; "" has it found out. Hands-free voice starts anew
    /// with it; a hold of Fn that is on ends as it began.
    pub(super) fn speak(&mut self, code: &str) {
        let language = Some(code).filter(|c| !c.is_empty()).map(String::from);
        let changed = language != self.config.voice.language;
        self.config.voice.language = language;
        // Also when it is the same: it may not have been saved before.
        let saved = config::save_voice_language(code);
        if changed && self.voice.hands_free() {
            self.toggle_voice();
            self.toggle_voice();
        }
        if let Err(err) = saved {
            eprintln!("nyx: cannot save the language of voice: {err}");
            if !changed {
                return;
            }
            self.say("Voice has that language until NyX quits: the config file was not changed".into());
        }
        self.redraw_bars();
    }

    /// Before a question of NyX's: until it is answered nothing of voice is
    /// handled, so the microphone goes off, and what was said belongs to the
    /// pane that has the keys now.
    pub(super) fn end_voice(&mut self) {
        self.fn_left();
        self.end_dictation();
        let what = self.voice.finish(self.here());
        self.do_voice(what);
    }

    /// Now, and the pane that spoken words go to, if they go to one.
    pub(super) fn here(&self) -> Here {
        let wid = self.windows.iter().find(|(_, w)| w.focused).map(|(&id, _)| id);
        Here { now: Instant::now(), pane: wid.filter(|&wid| self.words_go(wid) == Some(held::Taker::Below)).and_then(|wid| self.focused_pane(wid)) }
    }

    /// Whether anything would take what is said now.
    pub(super) fn takes_words(&self) -> bool {
        self.windows.iter().any(|(&wid, w)| w.focused && self.words_go(wid).is_some())
    }

    /// The status bar of window `wid` shows what is being said: it goes into
    /// a field of NyX. A terminal has it typed as it is said.
    pub(super) fn words_in_bar(&self, wid: WindowId) -> bool {
        self.words_go(wid).is_some_and(|taker| taker != held::Taker::Below)
    }

    /// What takes spoken words in window `wid`: its terminal (`Below`), a
    /// field of NyX or the draft of Pilot, which has a way of its own (see
    /// `app::pilot::voice`). `None` for a page, a preview, lists and menus.
    pub(super) fn words_go(&self, wid: WindowId) -> Option<held::Taker> {
        use held::Taker;
        let win = self.windows.get(&wid)?;
        // The menu of languages is about voice: words go on under it.
        let languages = win.popup.as_ref().is_some_and(|p| p.target == popup::Kind::Languages);
        let taker = if languages { win.taker_under_popup(false) } else { win.taker(false) };
        let takes = match taker {
            Taker::Rename | Taker::SidebarField | Taker::Finder | Taker::History | Taker::Find | Taker::Pilot => true,
            Taker::Git => win.git.editing(),
            Taker::Below => self.focused(wid).is_some_and(|p| p.web.is_none() && p.preview.is_none() && !p.ended),
            _ => false,
        };
        takes.then_some(taker)
    }

    pub(super) fn do_voice(&mut self, what: Do) {
        match what {
            Do::Nothing => return,
            Do::Start(id, mode) => {
                // What NyX said before would hide that it listens.
                self.says.1 = Default::default();
                let proxy = self.proxy.clone();
                let mut options = self.config.voice.options();
                if mode == Mode::Held {
                    // Letting go ends the piece, which is sooner than a pause.
                    options.segments = nyx_voice::Segments::Commit;
                }
                self.voice_session = Some(nyx_voice::Session::start(options, nyx_voice::Key::find, move |event| {
                    // Nothing shows how loud it is, and that comes ten times
                    // a second.
                    if !matches!(event, nyx_voice::Event::Level(_)) {
                        let _ = proxy.send_event(UserEvent::Voice(id, event));
                    }
                }));
            }
            // It runs on by itself until its last words are here.
            Do::Finish => {
                if let Some(session) = self.voice_session.take() {
                    session.finish();
                }
            }
            Do::Stop => {
                self.voice_session = None;
                // Nothing was meant to be said. A draft that was taken back took
                // the words with it, and then there is nothing to delete.
                self.pilots_went();
                self.retype("");
                self.voice_live = None;
            }
        }
        self.redraw_bars();
    }

    pub(super) fn voice_event(&mut self, id: u64, event: nyx_voice::Event) {
        self.pilots_went();
        let Some(mut event) = self.heard_by_draft(id, event) else {
            return;
        };
        let here = self.here();
        match &event {
            nyx_voice::Event::Partial(text) => self.type_live(id, &one_line(text), here.pane),
            nyx_voice::Event::Committed(text) if self.voice_live.as_ref().is_some_and(|l| l.id == id) => {
                // What is typed of the piece becomes what it is in the end;
                // of a command nothing stays.
                let spoken = interpret(text);
                let typed = matches!(spoken, Spoken::Text(_));
                self.retype(if let Spoken::Text(text) = &spoken { text } else { "" });
                self.voice_live = None;
                if typed {
                    // The words are there: only the piece ends.
                    event = nyx_voice::Event::Committed(String::new());
                }
            }
            _ => {}
        }
        let outcomes = self.voice.heard(id, event, here);
        if !self.voice.on() && !self.dictating() {
            self.voice_session = None;
        }
        // Of a session that is over nothing comes to change them.
        if self.voice_live.as_ref().is_some_and(|l| !self.voice.listens_to(l.id) && !self.voice.owes(l.id)) {
            self.voice_live = None;
        }
        self.voice_outcomes(outcomes);
    }

    /// Session `id` hears `text` so far of the piece being said: it is typed
    /// in the terminal `pane` that has the keys, in place of what was typed
    /// of the piece before. Not while an older session owes its last words,
    /// which go before these: then they are typed when the piece ends.
    fn type_live(&mut self, id: u64, text: &str, pane: Option<u64>) {
        if self.voice_live.as_ref().is_some_and(|l| l.id != id) {
            self.voice_live = None;
        }
        if !self.voice.listens_to(id) {
            return;
        }
        if self.voice_live.is_none() {
            let (Some(pane), false, false) = (pane, text.is_empty(), self.voice.owes_any()) else {
                return;
            };
            // A word still being composed was typed before what is said.
            if let Some(wid) = self.windows.iter().find(|(_, w)| w.focused).map(|(&id, _)| id) {
                let word = self.finish_composing(wid);
                if !word.is_empty() && !word.ends_with(char::is_whitespace) {
                    self.send_to_editor(wid, b" ".to_vec());
                }
            }
            self.voice_live = Some(Live { id, pane, typed: String::new() });
        }
        self.retype(text);
    }

    /// Changes what is typed of the piece being said to `to`.
    fn retype(&mut self, to: &str) {
        let Some(live) = self.voice_live.as_mut() else {
            return;
        };
        let bytes = retyped(&live.typed, to);
        live.typed = to.to_string();
        if bytes.is_empty() {
            return;
        }
        let Some(pane) = self.panes.get(&live.pane).filter(|p| p.web.is_none() && p.preview.is_none() && !p.ended) else {
            return;
        };
        // Not once the draft of Pilot has the keys: as in `type_there`.
        if self.here().pane == Some(pane.id) {
            let mut guard = pane.term.lock();
            guard.term.scroll_display(Scroll::Bottom);
            guard.term.clear_selection();
        }
        pane.type_in(bytes);
        self.redraw_bars();
    }

    /// Words that waited too long for those before them. When to look again,
    /// while a session ends.
    pub(super) fn voice_due(&mut self, now: Instant) -> Option<Instant> {
        let (outcomes, at) = self.voice.due(now);
        self.voice_outcomes(outcomes);
        at
    }

    fn voice_outcomes(&mut self, outcomes: Vec<Outcome>) {
        for outcome in outcomes {
            match outcome {
                Outcome::Redraw => self.redraw_bars(),
                Outcome::Say(what) => self.say(what),
                Outcome::Spoken(Spoken::Off, _) => {
                    let what = self.voice.finish(self.here());
                    self.do_voice(what);
                }
                Outcome::Spoken(spoken, pane) => {
                    let wid = self.windows.iter().find(|(_, w)| w.focused).map(|(&id, _)| id);
                    let draft = wid.is_some_and(|wid| self.words_go(wid) == Some(held::Taker::Pilot));
                    let typed = match (goes(&spoken, pane, self.here().pane, draft), wid) {
                        (To::Moved, _) => {
                            self.say(MOVED.into());
                            continue;
                        }
                        (To::Keys, Some(wid)) => self.type_spoken(wid, spoken),
                        (To::Before(Some(pane)), _) => self.type_there(pane, spoken),
                        (To::Before(None), Some(wid)) => self.type_under_pilot(wid, &spoken),
                        (_, None) => false,
                    };
                    if !typed {
                        self.say(NOWHERE.into());
                    }
                }
            }
        }
    }

    /// Types what was said to the terminal `id` there, though the draft of Pilot
    /// has the keys since. What the pane shows stays in place: something in it
    /// may be pointed at. False when it is not there any more.
    fn type_there(&mut self, id: u64, spoken: Spoken) -> bool {
        let Some(pane) = self.panes.get(&id).filter(|p| p.web.is_none() && p.preview.is_none() && !p.ended) else {
            return false;
        };
        let bytes = match spoken {
            Spoken::Text(text) => input::paste(&text, pane.term.lock().term.mode()),
            Spoken::Send => b"\r".to_vec(),
            Spoken::Clear => b"\x15".to_vec(),
            Spoken::Nothing | Spoken::Off => return true,
        };
        pane.type_in(bytes);
        self.redraw(pane.window);
        true
    }

    /// The same for the field of NyX that has the keys without Pilot.
    fn type_under_pilot(&mut self, wid: WindowId, spoken: &Spoken) -> bool {
        let taker = self.windows.get(&wid).map(Win::taker_under_pilot);
        match (taker, spoken) {
            (Some(taker @ (held::Taker::Git | held::Taker::Find)), Spoken::Text(text)) => self.type_in_field(wid, taker, text),
            _ => false,
        }
    }

    /// A draft went in the prompt of pane `id`: nothing that was said to that
    /// before is typed after it, or sends it.
    pub(super) fn end_words_to(&mut self, id: u64) {
        let here = self.here();
        if self.voice.talks_to(id, here.pane) {
            let what = self.voice.finish(here);
            self.do_voice(what);
        }
        self.voice.forget(id);
        if self.voice_live.as_ref().is_some_and(|live| live.pane == id) {
            self.voice_live = None;
        }
    }

    /// Types what was said where the keys of window `wid` go; false when
    /// that takes none of it.
    fn type_spoken(&mut self, wid: WindowId, spoken: Spoken) -> bool {
        let Some(taker) = self.words_go(wid) else {
            return false;
        };
        if taker != held::Taker::Below {
            // A command is for a terminal: here Return could open or rename.
            let Spoken::Text(text) = spoken else {
                return false;
            };
            return self.type_in_field(wid, taker, &text);
        }
        let word = self.finish_composing(wid);
        match spoken {
            Spoken::Text(text) if !word.is_empty() => self.paste(wid, &format!("{} ", joined(&word, &text))),
            Spoken::Text(text) => self.paste(wid, &text),
            Spoken::Send => self.send_to_editor(wid, b"\r".to_vec()),
            // Ctrl-U, as ⌘⌫ sends.
            Spoken::Clear => self.send_to_editor(wid, b"\x15".to_vec()),
            Spoken::Nothing | Spoken::Off => {}
        }
        true
    }

    /// Types the word an input method is still composing in the terminal of
    /// window `wid`: it was typed before what was said. Gives the word.
    fn finish_composing(&mut self, wid: WindowId) -> String {
        let word = self.focused(wid).map(|p| p.preedit.clone()).unwrap_or_default();
        if !word.is_empty() {
            self.end_composition(wid, self.focused_pane(wid));
            self.send_to_editor(wid, word.clone().into_bytes());
        }
        word
    }

    /// Adds `text` to the field of NyX that has the keys, as a paste does.
    fn type_in_field(&mut self, wid: WindowId, taker: held::Taker, text: &str) -> bool {
        use held::Taker;
        let Some(win) = self.windows.get_mut(&wid) else {
            return false;
        };
        match taker {
            Taker::Rename => {
                let Some(rename) = win.tabs.iter_mut().find_map(|t| t.rename.as_mut()) else {
                    return false;
                };
                // What is selected is replaced.
                let before = if rename.all { "" } else { &rename.text[..rename.cursor] };
                let text = joined(before, text);
                rename.insert(&text);
            }
            Taker::SidebarField => {
                let Some(field) = win.sidebar.edit.as_mut() else {
                    return false;
                };
                let text = joined(&field.text[..field.cursor.min(field.anchor)], text);
                field.insert(&text);
            }
            Taker::Finder => {
                let Some(finder) = win.finder.as_mut() else {
                    return false;
                };
                let text = joined(&finder.query, text);
                finder.push(&text);
            }
            Taker::History => {
                let Some(history) = win.history.as_mut() else {
                    return false;
                };
                let text = joined(&history.query, text);
                history.push(&text);
            }
            Taker::Find => {
                let Some(find) = win.find.as_mut() else {
                    return false;
                };
                let text = joined(&find.query, text);
                find.push(&text);
            }
            Taker::Git if win.git.editing() => {
                win.git.speak(text);
            }
            // Lists and menus take letters as commands.
            _ => return false,
        }
        win.window.request_redraw();
        self.update_ime_area(wid);
        true
    }

    fn redraw_bars(&self) {
        for win in self.windows.values() {
            win.window.request_redraw();
        }
    }
}

fn is_voice_key(event: &KeyEvent, mods: ModifiersState) -> bool {
    mods.super_key() && input::shortcut_key(event, mods).and_then(|key| char_action(&key, mods)) == Some(Action::ToggleVoice)
}
