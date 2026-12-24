//! Voice typing: the key, the session, and where the words go.

use super::*;
use crate::voice::{Do, Here, MOVED, Mode, NOWHERE, Outcome, Spoken, joined};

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
        let what = self.voice.finish(self.here());
        self.do_voice(what);
        self.end_global();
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

    /// What takes spoken words in window `wid`: its terminal (`Below`) or a
    /// field of NyX. `None` for a page, a preview, lists and menus.
    pub(super) fn words_go(&self, wid: WindowId) -> Option<held::Taker> {
        use held::Taker;
        let win = self.windows.get(&wid)?;
        // The menu of languages is about voice: words go on under it.
        let languages = win.popup.as_ref().is_some_and(|p| p.target == popup::Kind::Languages);
        let taker = if languages { win.taker_under_popup(false) } else { win.taker(false) };
        let takes = match taker {
            Taker::Rename | Taker::SidebarField | Taker::Finder | Taker::History | Taker::Find => true,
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
                if mode != Mode::Free {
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
            Do::Stop => self.voice_session = None,
        }
        self.redraw_bars();
    }

    pub(super) fn voice_event(&mut self, id: u64, event: nyx_voice::Event) {
        let outcomes = self.voice.heard(id, event, self.here());
        if !self.voice.on() {
            self.voice_session = None;
        }
        self.voice_outcomes(outcomes);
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
                Outcome::Say(what) => {
                    self.global_note(&what);
                    self.say(what);
                }
                Outcome::Global { id, spoken, pane } => self.global_words(id, pane, spoken),
                Outcome::Spoken(Spoken::Off, _) => {
                    let what = self.voice.finish(self.here());
                    self.do_voice(what);
                }
                Outcome::Spoken(spoken, pane) => {
                    let command = spoken.is_command();
                    let here = self.here().pane;
                    let wid = self.windows.iter().find(|(_, w)| w.focused).map(|(&id, _)| id);
                    // Text in the wrong pane can be taken back, Return not.
                    if command && here.is_some() && here != pane {
                        self.say(MOVED.into());
                    } else if !wid.is_some_and(|wid| self.type_spoken(wid, spoken)) {
                        self.say(NOWHERE.into());
                    }
                }
            }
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
        if let Some(id) = self.focused_pane(wid) {
            self.type_in_terminal(id, spoken);
        }
        true
    }

    /// Types what was said in the terminal of pane `id`.
    pub(super) fn type_in_terminal(&mut self, id: u64, spoken: Spoken) {
        // Only the pane that has the keys is composed in.
        let wid = self.panes.get(&id).map(|p| p.window).filter(|&wid| self.focused_pane(wid) == Some(id));
        let word = wid.map(|wid| self.finish_composing(wid)).unwrap_or_default();
        match spoken {
            Spoken::Text(text) if !word.is_empty() => self.paste_in(id, &format!("{} ", joined(&word, &text))),
            Spoken::Text(text) => self.paste_in(id, &text),
            Spoken::Send => self.send_to_pane(id, b"\r".to_vec()),
            // Ctrl-U, as ⌘⌫ sends.
            Spoken::Clear => self.send_to_pane(id, b"\x15".to_vec()),
            Spoken::Nothing | Spoken::Off => {}
        }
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
