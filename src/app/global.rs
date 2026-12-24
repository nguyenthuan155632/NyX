//! Talking to NyX from any app: the hot key, the pane that gets the words,
//! and the floating panel. What they do is in `voice::global`.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send, msg_send_id};

use super::hotkey::{self, HotKey, TAKEN};
use super::hud::Hud;
use super::*;
use crate::voice::hold::Talk;
use crate::voice::{Do, Spoken, global};

/// All of it that lasts. Dropped, the keys are macOS's again and the panel
/// is gone.
#[derive(Default)]
pub(crate) struct Global {
    state: global::Global,
    /// `None` too when it is turned off, or the keys could not be had.
    key: Option<HotKey>,
    hud: Hud,
    /// `Pane::inputs` right after the words a tap could send were typed.
    inputs: u64,
    awake: Option<Awake>,
}

/// While it lives macOS does not slow NyX down for being in the back: its
/// timers would come late.
struct Awake(Retained<AnyObject>);

/// `NSActivityUserInitiatedAllowingIdleSystemSleep`.
const USER_INITIATED: u64 = 0x00FF_FFFF & !(1 << 20);

fn process() -> Retained<AnyObject> {
    // SAFETY: a class property that is always there.
    unsafe { msg_send_id![class!(NSProcessInfo), processInfo] }
}

impl Awake {
    fn new() -> Awake {
        let why = webview::nsstring("Voice typing");
        // SAFETY: the documented types; it gives a token to end it with.
        Awake(unsafe { msg_send_id![&process(), beginActivityWithOptions: USER_INITIATED, reason: &*why] })
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: the token `new` got, once.
        let _: () = unsafe { msg_send![&process(), endActivity: &*self.0] };
    }
}

impl App {
    /// Has macOS tell of the keys from now on, once NyX runs.
    pub(super) fn watch_hotkey(&mut self) {
        let Some(combo) = self.config.voice.global.filter(|_| self.global.key.is_none()) else {
            return;
        };
        let proxy = self.proxy.clone();
        let tell = move |down, at| {
            let _ = proxy.send_event(UserEvent::HotKey(down, at));
        };
        match HotKey::register(combo, tell) {
            Ok(key) => self.global.key = Some(key),
            Err(status) => {
                eprintln!("nyx: cannot register {combo}: error {status}");
                let why = if status == TAKEN { "another app has" } else { "macOS does not take" };
                self.say(format!("Voice: {why} {combo}; choose other keys as global in [voice] of the config"));
            }
        }
    }

    /// The keys went down or up, `at` that time.
    pub(super) fn hotkey(&mut self, down: bool, at: Instant) {
        if down {
            self.fn_chord(at);
            if let Some(talk) = self.global.state.press(at) {
                self.end_global_talk(talk);
            }
        } else {
            let up = self.global.state.release(at, &self.voice);
            if let Some(talk) = up.talk {
                self.end_global_talk(talk);
            }
            self.see_touched();
            if let Some(from) = up.tap
                && let Some(pane) = self.global.state.tap(from, &self.voice)
            {
                self.global_words(0, pane, Spoken::Send);
            }
        }
        self.show_global(Instant::now());
    }

    /// Whether the person did something in the pane since the words a tap
    /// could send were typed there, or is composing a word in it.
    fn see_touched(&mut self) {
        let Some(id) = self.global.state.unsent() else {
            return;
        };
        if self.panes.get(&id).is_none_or(|p| p.inputs.get() != self.global.inputs || !p.preedit.is_empty()) {
            self.global.state.touched(id);
        }
    }

    fn end_global_talk(&mut self, talk: Talk) {
        let what = self.voice.let_go_global(talk, self.here());
        self.do_voice(what);
    }

    /// Voice starts once the keys have been held long enough. When to look
    /// again, while they are held.
    pub(super) fn hotkey_due(&mut self, now: Instant) -> Option<Instant> {
        if self.global.state.is_up() {
            return None;
        }
        // The microphone must not stay on should a release get lost.
        if let Some(combo) = self.config.voice.global
            && self.global.state.lost(hotkey::key_down(combo), fnkey::flags() & combo.flags() != 0)
        {
            self.hotkey(false, now);
            return None;
        }
        let (talk, at) = self.global.state.hold_due(now);
        if talk {
            self.talk_globally(now);
        }
        at
    }

    fn talk_globally(&mut self, now: Instant) {
        self.global.hud.anew();
        if self.voice.on() {
            return self.global.state.refuse(global::BUSY, now);
        }
        let Some((pane, place)) = self.global_pane() else {
            return self.global.state.refuse(global::NO_TERMINAL, now);
        };
        let what = self.voice.hold_global(pane);
        if let Do::Start(id, _) = what {
            self.global.state.begin(id, &place);
        }
        self.do_voice(what);
    }

    /// The terminal pane that has the keys in the window used last, or would
    /// were NyX in front, and the name of its tab.
    fn global_pane(&self) -> Option<(u64, String)> {
        let (&wid, win) = self.windows.iter().max_by_key(|(_, w)| w.recency())?;
        if self.words_go(wid) != Some(held::Taker::Below) {
            return None;
        }
        let tab = win.tabs.get(win.active)?;
        Some((tab.focus, self.listed_title(tab)))
    }

    /// Types what was said to `pane` in session `id`, or presses its keys.
    pub(super) fn global_words(&mut self, id: u64, pane: u64, spoken: Spoken) {
        let now = Instant::now();
        if !self.panes.get(&pane).is_some_and(|p| p.web.is_none() && p.preview.is_none() && !p.ended) {
            self.global.state.note(global::GONE, now);
            return self.say(format!("Voice: {}", global::GONE));
        }
        self.type_in_terminal(pane, spoken.clone());
        self.global.inputs = self.panes.get(&pane).map_or(0, |p| p.inputs.get());
        match spoken {
            Spoken::Text(words) => self.global.state.typed((id, pane), &words, &self.voice, now),
            Spoken::Send => self.global.state.sent(id, now),
            Spoken::Clear => self.global.state.cleared(id, now),
            Spoken::Nothing | Spoken::Off => {}
        }
    }

    /// The status bar says `what` about voice: so does the panel, if it is
    /// there.
    pub(super) fn global_note(&mut self, what: &str) {
        self.global.state.note(what, Instant::now());
    }

    /// The hold ends and the panel goes at once: NyX is about to ask
    /// something.
    pub(super) fn end_global(&mut self) {
        self.global.state.end();
        self.show_global(Instant::now());
    }

    /// Shows how things are. When to look again: never while the panel is
    /// hidden.
    pub(super) fn show_global(&mut self, now: Instant) -> Option<Instant> {
        self.see_touched();
        let global = &mut self.global;
        let at = global.state.follow(&self.voice, now);
        let view = self.config.voice.global.and_then(|combo| global.state.view(combo));
        if view.is_none() && global.state.is_up() {
            global.awake = None;
        } else if global.awake.is_none() {
            global.awake = Some(Awake::new());
        }
        global.hud.show(view);
        at
    }
}
