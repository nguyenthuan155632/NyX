//! The panel that pairs a phone: opens and closes it, does what is chosen in
//! it, and gathers what it shows. `crate::remote::panel` is its state and
//! `ui::phone` draws it.

use nyx_remote::{DeviceId, pairing_link};

use super::*;
use crate::remote::hands::ward;
use crate::remote::panel::{self, Code, Deed, Panel, Sights};
use crate::remote::qr::Qr;
use crate::sidebar_menu::Mods;
use crate::swarmlist::Press;

/// The QR code of the link it was made for last.
pub(super) type Drawn = Option<(String, Option<Arc<Qr>>)>;

/// How often the panel looks at the time.
const TICK: Duration = Duration::from_secs(1);

impl App {
    /// Opens the panel in window `wid`, which has the keys then, or closes it.
    pub(in crate::app) fn toggle_phone(&mut self, wid: WindowId) {
        if self.windows.get(&wid).is_some_and(|win| win.phone.open) {
            return self.close_phone(wid);
        }
        if self.is_by_a_phone(Instant::now()) {
            return self.say(ward::NOT_NOW.into());
        }
        // One thing over the panes at a time.
        self.close_finder(wid);
        self.close_history(wid);
        self.close_workers(wid);
        self.drop_menus(wid);
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        // The first time turns it on. Whoever turned it off does so again.
        if self.has_phones() && self.config.remote.enabled != Some(false) {
            let _ = self.turn_remote_on();
        }
        let Some(win) = self.windows.get_mut(&wid) else { return };
        win.glass_open = false;
        win.phone = Panel::open();
        self.remote.said = self.picture_news();
        self.see_way();
        self.sync_pairing(Instant::now());
        self.show_phones();
    }

    pub(in crate::app) fn close_phone(&mut self, wid: WindowId) {
        if let Some(win) = self.windows.get_mut(&wid).filter(|win| win.phone.open) {
            win.phone = Panel::default();
            win.window.request_redraw();
        }
    }

    /// Closes the browser workers or the phones, for something else over the
    /// panes.
    pub(in crate::app) fn close_lists(&mut self, wid: WindowId) {
        self.close_workers(wid);
        self.close_phone(wid);
    }

    /// What the panel of window `win` shows, while it is open.
    pub(in crate::app) fn phone_key(&self, win: &Win) -> Option<(Panel, Shown)> {
        win.phone.open.then(|| (win.phone, Shown { talk: self.talk_in(win), ..self.remote.shown.clone() }))
    }

    /// The pane of `win` that has the focus, when an agent is in it. One that is kept
    /// on the Mac shows without one too: else nobody could change that.
    fn talk_in(&self, win: &Win) -> Option<panel::Talk> {
        let pane = win.tabs.get(win.active)?.focus;
        let name = self.agents.of(pane).map(|known| match known.state.agent {
            nyx_agents::Agent::Claude => "Claude",
            nyx_agents::Agent::Codex => "Codex",
        });
        let kept = self.agents.is_kept(pane);
        (kept || name.is_some()).then_some(panel::Talk { pane, name, kept })
    }

    /// Something of what the panels show changed: they are drawn again.
    pub(super) fn show_phones(&mut self) {
        if !self.windows.values().any(|win| win.phone.open) {
            self.remote.shown = Shown::default();
            self.remote.tick = None;
            return;
        }
        self.remote.tick = Some(Instant::now() + TICK);
        let shown = self.phones_shown();
        if shown == self.remote.shown {
            return;
        }
        for win in self.windows.values_mut().filter(|win| win.phone.open) {
            win.phone.sees(&shown.phones);
            win.window.request_redraw();
        }
        self.remote.shown = shown;
    }

    fn phones_shown(&mut self) -> Shown {
        let (status, now) = (self.remote_status(), SystemTime::now());
        let (Some(running), Way::Open(hosts)) = (&self.remote.running, &self.remote.way) else {
            return Shown { status, said: self.remote.said.clone(), ..Shown::default() };
        };
        let port = running.server.port();
        // A code that lets nobody in is not shown.
        let paused = running.server.pairing_pauses().map(panel::paused);
        let code = running.server.pairing().filter(|_| paused.is_none()).map(|pairing| {
            let link = pairing_link(hosts, port, &pairing.code, &running.mac);
            if self.remote.qr.as_ref().is_none_or(|(of, _)| *of != link) {
                let qr = Qr::of(&link).map(Arc::new);
                self.remote.qr = Some((link, qr));
            }
            let qr = self.remote.qr.as_ref().and_then(|(_, qr)| qr.clone());
            Code { text: panel::spaced(&pairing.code), left: panel::left(pairing.expires, now), qr }
        });
        let offset = history::local_offset(crate::remote::unix(now));
        let looks = running.server.looks();
        let row = |phone: &nyx_remote::Device| {
            let row = panel::phone(phone, now, offset);
            // While it looks at something the person at the Mac is to know.
            let seen = self.looked_at_by(&looks, phone.id).filter(|_| phone.connected);
            let may = if self.remote.control.lets(phone.id) { " · may control this Mac" } else { "" };
            panel::Phone { seen: seen.unwrap_or(row.seen) + may, ..row }
        };
        let mut devices = running.server.devices();
        // One that looks at something shows, however many there are.
        devices.sort_by_key(|phone| !looks.iter().any(|(who, _)| *who == phone.id));
        let phones = devices.iter().map(row).collect();
        let sights = self.sights();
        Shown { status, code, paused, place: panel::place(hosts, port), phones, talk: None, sights, controls: self.remote.controls.clone(), said: self.remote.said.clone() }
    }

    pub(super) fn panel_due(&mut self, now: Instant) -> Option<Instant> {
        if self.remote.tick? <= now {
            self.show_phones();
        }
        self.remote.tick
    }

    /// Unpairs a phone, which is cut off at once.
    pub(super) fn remove_phone(&mut self, id: DeviceId) -> Result<(), String> {
        let Some(running) = &self.remote.running else { return Err(instance::QUITTING.into()) };
        // Before all else: it may have the mouse in its hand.
        if self.remote.control.forget(id) {
            eprintln!("nyx: phones may not control this Mac any more: the last one was removed");
        }
        match running.server.remove(&id) {
            Ok(true) => Ok(()),
            Ok(false) => Err("this phone is not paired any more".into()),
            Err(error) => Err(format!("the phone is cut off, but is paired again after the next start of NyX: {error}")),
        }
    }

    fn sights(&self) -> Sights {
        let remote = &self.config.remote;
        Sights { pages: remote.show_pages, screen: remote.show_screen, pictures: remote.take_pictures, control: self.remote.control.on() }
    }

    /// It holds from the next picture on, and after the next start.
    fn let_phones(&mut self, sights: Sights) {
        self.config.remote.take_pictures = sights.pictures;
        self.config.remote.show_pages = sights.pages;
        self.config.remote.show_screen = sights.screen;
        // A phone controls only what it sees.
        if !sights.screen {
            self.stop_control();
        }
        if let Err(why) = config::save_shown(sights.pages, sights.screen, sights.pictures) {
            self.remote.said = Some(format!("This is so until NyX starts again: {why}"));
        }
    }

    /// Does `deed`, chosen in the panel of window `wid`.
    pub(in crate::app) fn phone_deed(&mut self, wid: WindowId, deed: Deed) {
        if deed.is_for_the_mac() && self.is_by_a_phone(Instant::now()) {
            self.remote.said = Some(ward::NOT_NOW.into());
            return self.show_phones();
        }
        let asks = match deed {
            Deed::Remove(id) => Some(id),
            _ => None,
        };
        if let Some(win) = self.windows.get_mut(&wid) {
            win.phone.asks = asks;
        }
        match deed {
            Deed::TurnOn => {
                self.remote.failed = None;
                // Why it did not work is what the panel shows then.
                let _ = self.turn_remote_on();
            }
            Deed::TurnOff => self.turn_remote_off(),
            Deed::Confirm(id) => {
                let name = self.remote.shown.phones.iter().find(|phone| phone.id == id).map(|phone| phone.name.clone());
                self.remote.said = Some(match self.remove_phone(id) {
                    Ok(()) => format!("Removed {}", name.unwrap_or_default()),
                    Err(why) => why,
                });
            }
            Deed::CopyLink => {
                if let (Some((link, _)), Some(_), Status::On) = (self.remote.qr.clone(), &self.remote.shown.code, self.remote_status()) {
                    self.set_clipboard(link);
                    self.remote.said = Some("Copied the link. It pairs a phone for as long as the code is good.".into());
                }
            }
            Deed::Hide(pane) => self.keep_agent(pane, true),
            Deed::Show(pane) => self.keep_agent(pane, false),
            Deed::Pages(pages) => self.let_phones(Sights { pages, ..self.sights() }),
            Deed::Screen(screen) => self.let_phones(Sights { screen, ..self.sights() }),
            Deed::Pictures(pictures) => self.let_phones(Sights { pictures, ..self.sights() }),
            Deed::Control(on) => self.let_control(on),
            Deed::Remove(_) | Deed::Keep => {}
        }
        self.sync_pairing(Instant::now());
        self.show_phones();
        self.redraw(wid);
    }

    /// A key while the panel has them. Other ⌘ shortcuts close it and do what
    /// they do without it.
    pub(in crate::app) fn phone_keys(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(win) = self.windows.get_mut(&wid) else { return };
        let mods = win.mods;
        let held = Mods { cmd: mods.super_key(), shift: mods.shift_key(), alt: mods.alt_key(), ctrl: mods.control_key() };
        let press = match &event.logical_key {
            Key::Named(NamedKey::Escape) if win.phone.asks.is_some() => {
                win.phone.asks = None;
                return self.redraw(wid);
            }
            Key::Named(NamedKey::Escape) => return self.close_phone(wid),
            Key::Named(key @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) => {
                win.phone.step(&self.remote.shown.phones, if *key == NamedKey::ArrowUp { -1 } else { 1 });
                return self.redraw(wid);
            }
            Key::Named(NamedKey::Enter) => Press::Enter,
            Key::Named(NamedKey::Backspace) => Press::Backspace,
            Key::Named(_) => return,
            _ => {
                if held.cmd
                    && let Some(action) = cmd_action(event, mods)
                {
                    if action == Action::Copy {
                        return self.phone_deed(wid, Deed::CopyLink);
                    }
                    if action != Action::TogglePhone {
                        self.close_phone(wid);
                    }
                    self.run(event_loop, wid, action);
                }
                return;
            }
        };
        let deed = win.phone.deed(&self.remote.shown.status, press, held);
        // Held down it is done once.
        if let Some(deed) = deed.filter(|_| !event.repeat) {
            self.phone_deed(wid, deed);
        }
    }
}
