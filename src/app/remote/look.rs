//! What a phone looks at (see `crate::remote::look`): what there is, what a
//! picture is made of, and what the person does to a page from the phone. That is
//! the person: an agent that has the page keeps it, as when they click in it on
//! the Mac.

use std::sync::mpsc::{SyncSender, sync_channel};

use nyx_remote::{LookAct, LookKind, LookNav, LookOffer, LookTarget};
use winit::monitor::MonitorHandle;
use winit::platform::macos::MonitorHandleExtMacOS;

use super::*;
use crate::pagescript::phone;
use crate::remote::host::{Reply, SEEING, TYPING, too_late};
use crate::agents::KEPT;
use crate::remote::look::{CODE_IN, CODE_ON, CODE_PRINTED, Coming, KEPT_IN, KEPT_ON, NOT_THERE, PAGES_OFF, PRIVATE, PRIVATE_IN, PRIVATE_ON, SCREEN_OFF, Sight, VIEW_ONLY};
use crate::webview::browser::Taken;

/// The tags of what is asked of a page for a phone start here, under those of
/// Pilot.
const TAG: u64 = 1 << 61;
/// Whoever asked has given up long ago.
const FORGOTTEN: Duration = Duration::from_secs(20);
const CLOSED: &str = "The page was closed";

/// What pages were asked for.
#[derive(Default)]
pub(super) struct Asks {
    last: u64,
    open: Vec<Ask>,
}

struct Ask {
    tag: u64,
    pane: u64,
    at: Instant,
    what: What,
}

enum What {
    Shot(SyncSender<Option<Taken>>),
    Act(Reply),
}

impl Asks {
    fn add(&mut self, pane: u64, what: What) -> u64 {
        let at = Instant::now();
        self.open.retain(|ask| at.saturating_duration_since(ask.at) < FORGOTTEN);
        self.last += 1;
        let tag = TAG + self.last;
        self.open.push(Ask { tag, pane, at, what });
        tag
    }

    fn take(&mut self, pane: u64, tag: u64) -> Option<What> {
        let at = self.open.iter().position(|ask| (ask.pane, ask.tag) == (pane, tag))?;
        Some(self.open.swap_remove(at).what)
    }

    /// The page of `pane` is closed, and answers nothing any more: whoever waits for it
    /// hears so now.
    fn closed(&mut self, pane: u64) {
        for ask in self.open.extract_if(.., |ask| ask.pane == pane) {
            match ask.what {
                What::Shot(send) => drop(send.try_send(None)),
                What::Act(reply) => drop(reply.try_send(Err(CLOSED.into()))),
            }
        }
    }
}

/// Whether a page answers for a phone with this tag.
pub(in crate::app) fn is_ours(tag: u64) -> bool {
    (TAG..pilot::pages::TAG).contains(&tag)
}

/// What macOS calls a screen, such as "Built-in Retina Display".
fn screen_name(screen: &MonitorHandle) -> Option<String> {
    use objc2::{msg_send_id, rc::Retained, runtime::AnyObject};
    let screen = screen.ns_screen()?.cast::<AnyObject>();
    // SAFETY: an NSScreen of now, on the main thread; its name is an NSString.
    let name: Retained<AnyObject> = unsafe { msg_send_id![screen, localizedName] };
    webview::ns_text(&name).filter(|name| !name.trim().is_empty())
}

/// The page of pane `id`, if a phone may see it.
fn page_of(panes: &HashMap<u64, Pane>, id: u64) -> Result<&Web, &'static str> {
    let web = panes.get(&id).ok_or(NOT_THERE)?.web.as_ref().ok_or("This pane shows no web page")?;
    if web.private() { Err(PRIVATE) } else { Ok(web) }
}

/// The page `web` in pane `id`, with its address where phones see the pages.
fn offer(id: u64, web: &Web, seen: bool) -> LookOffer {
    let url = seen.then(|| crate::remote::address::told(web.url())).flatten();
    LookOffer::Pane { id, title: web.title(), kind: "web".into(), url }
}

/// Whether the Phone panel shows the `code` for another phone in one of `windows`, each
/// with whether the panel is open there, or in `only` that one: whoever has one phone
/// would have as many as they like.
fn code_shows<W: PartialEq>(code: bool, mut windows: impl Iterator<Item = (W, bool)>, only: Option<W>) -> bool {
    code && windows.any(|(window, open)| open && only.as_ref().is_none_or(|only| *only == window))
}

/// Whether the code that is `good` now is the one that the command `printed`: the terminal
/// has it still when the command was stopped, and the panel in another window keeps it good.
fn is_printed(printed: Option<&str>, good: Option<&str>) -> bool {
    good.is_some() && printed == good
}

/// Refuses what shows `panes` when one of them is not for phones: its title at least
/// would be seen. With what is said for a private page, and for a pane that is `kept`.
fn all_seen<'a>(panes: impl Iterator<Item = &'a Pane>, kept: impl Fn(u64) -> bool, why: [&'static str; 2]) -> Result<(), &'static str> {
    let mut whys = panes.filter_map(|pane| match pane.web.as_ref().is_some_and(Web::private) {
        true => Some(why[0]),
        false => kept(pane.id).then_some(why[1]),
    });
    whys.next().map_or(Ok(()), Err)
}

impl App {
    /// The window with this number, if phones may see it.
    fn allowed_window(&self, number: u64) -> Result<WindowId, &'static str> {
        if !self.config.remote.show_pages {
            return Err(PAGES_OFF);
        }
        let is = |win: &&Win| listed_number(&win.window).is_some_and(|of| of as u64 == number);
        let wid = self.windows.values().find(is).ok_or(NOT_THERE)?.window.id();
        self.no_code(Some(wid), CODE_IN)?;
        // Its title is in the tabs too, also while another tab shows.
        all_seen(self.panes.values().filter(|pane| pane.window == wid), |id| self.agents.is_kept(id), [PRIVATE_IN, KEPT_IN])?;
        Ok(wid)
    }

    /// The screen with this number of macOS's, if phones may see it.
    fn allowed_screen(&self, event_loop: &ActiveEventLoop, id: u64) -> Result<MonitorHandle, &'static str> {
        if !self.config.remote.show_screen {
            return Err(SCREEN_OFF);
        }
        let screen = event_loop.available_monitors().find(|screen| u64::from(screen.native_id()) == id).ok_or("This screen is not connected any more")?;
        self.no_code(None, CODE_ON)?;
        all_seen(self.panes.values(), |id| self.agents.is_kept(id), [PRIVATE_ON, KEPT_ON])?;
        Ok(screen)
    }

    /// Refuses with `why` what the panel shows a code in. The command prints one in a
    /// terminal, and nobody knows in which.
    fn no_code(&self, only: Option<WindowId>, why: &'static str) -> Result<(), &'static str> {
        let waits = self.remote.ticket.as_ref().is_some_and(|ticket| ticket.ends(Instant::now()).is_some());
        let good = self.remote.running.as_ref().filter(|running| running.pairing).and_then(|running| running.server.pairing());
        if waits || is_printed(self.remote.printed.as_deref(), good.as_ref().map(|pairing| &*pairing.code)) {
            return Err(CODE_PRINTED);
        }
        let windows = self.windows.values().map(|win| (win.window.id(), win.phone.open));
        if code_shows(self.remote.shown.code.is_some(), windows, only) { Err(why) } else { Ok(()) }
    }

    /// Whether phones may still see `target`, of which a picture was just taken: that took
    /// its time, in which the person may have opened something private.
    pub(super) fn still_seen(&self, event_loop: &ActiveEventLoop, target: LookTarget) -> Result<(), String> {
        match target.kind {
            LookKind::Pane if !self.config.remote.show_pages => Err(PAGES_OFF),
            LookKind::Pane if self.agents.is_kept(target.id) => Err(KEPT),
            LookKind::Pane => page_of(&self.panes, target.id).map(drop),
            LookKind::Window => self.allowed_window(target.id).map(drop),
            LookKind::Screen => self.allowed_screen(event_loop, target.id).map(drop),
        }
        .map_err(String::from)
    }

    /// The pages, the windows and the screens. A private page is none of them, and
    /// neither is one that is kept on the Mac.
    pub(super) fn look_offers(&self, event_loop: &ActiveEventLoop) -> Vec<LookOffer> {
        let mut windows: Vec<(i64, &Win)> = self.windows.values().filter_map(|win| Some((listed_number(&win.window)?, win))).collect();
        windows.sort_by_key(|(id, _)| *id);
        let panes = windows.iter().flat_map(|(_, win)| &win.tabs).flat_map(|tab| tab.tree.ids());
        let panes = panes.filter(|&id| !self.agents.is_kept(id));
        let mut offers: Vec<LookOffer> = panes.filter_map(|id| Some(offer(id, page_of(&self.panes, id).ok()?, self.config.remote.show_pages))).collect();
        offers.extend(windows.iter().map(|(id, win)| {
            let title = win.tabs.get(win.active).map(|tab| self.title_told(tab)).unwrap_or_default();
            LookOffer::Window { id: *id as u64, title }
        }));
        offers.extend(event_loop.available_monitors().enumerate().map(|(at, screen)| {
            let name = screen_name(&screen).unwrap_or_else(|| format!("Screen {}", at + 1));
            LookOffer::Screen { id: screen.native_id().into(), name, width: screen.size().width, height: screen.size().height }
        }));
        offers
    }

    /// What a picture of `target` is made of, or why there is none. The rest is
    /// done on another thread.
    pub(super) fn look_for_phone(&mut self, event_loop: &ActiveEventLoop, target: LookTarget, asked: Instant) -> Result<Sight, String> {
        if too_late(asked, SEEING, Instant::now()) {
            return Err(instance::BUSY.into());
        }
        match target.kind {
            LookKind::Pane => {
                self.page_for_phone(target.id)?;
                let size = self.browsers.get(&target.id).ok_or(NOT_THERE)?.size();
                Ok(Sight::Page { size, picture: self.picture_coming(target.id) })
            }
            LookKind::Window => self.window_for_phone(target.id),
            LookKind::Screen => {
                let screen = self.allowed_screen(event_loop, target.id)?;
                Ok(Sight::Screen { id: screen.native_id(), width: screen.size().width, height: screen.size().height })
            }
        }
    }

    /// Sees that phones may see page `id`, and that it is there to be seen.
    fn page_for_phone(&mut self, id: u64) -> Result<(), String> {
        if !self.config.remote.show_pages {
            return Err(PAGES_OFF.into());
        }
        if self.agents.is_kept(id) {
            return Err(KEPT.into());
        }
        page_of(&self.panes, id)?;
        if !self.browsers.contains_key(&id)
            && let Some(wid) = self.panes.get(&id).map(|pane| pane.window)
        {
            self.wake_page(wid, id);
        }
        match self.web(id).map(|web| web.page.view().shown.clone()) {
            Some(browsing::Shown::Page) if self.browsers.contains_key(&id) => Ok(()),
            Some(browsing::Shown::Failed { .. }) => Err("This page could not be loaded: reload it".into()),
            _ => Err("Nothing is open in this pane yet".into()),
        }
    }

    /// Page `id` was not in sight since NyX started, so it was not loaded.
    fn wake_page(&mut self, wid: WindowId, id: u64) {
        if let Some(web) = self.web_mut(id) {
            web.later = false;
        }
        self.send_waiting(id);
        // It gets the size that it has in its tab, and is out of sight again.
        let content = self.windows.get(&wid).and_then(|win| content_view(&win.window));
        if let (Some(frame), Some(content)) = (self.web_frame(id), content)
            && let Some(browser) = self.browsers.get(&id)
            && !browser.visible()
        {
            browser.place(&content, Some(frame));
            browser.place(&content, None);
        }
        self.redraw(wid);
    }

    fn picture_coming(&mut self, id: u64) -> Coming {
        let (send, coming) = sync_channel(1);
        if let Some(browser) = self.browsers.get(&id) {
            browser.shot(self.remote.asks.add(id, What::Shot(send)));
        }
        coming
    }

    fn window_for_phone(&mut self, number: u64) -> Result<Sight, String> {
        let wid = self.allowed_window(number)?;
        let shown: Vec<u64> = self.windows.get(&wid).ok_or(NOT_THERE)?.rects.iter().map(|(id, _)| *id).collect();
        self.update_chrome(wid);
        let clear = self.theme.bg.map(|v| f32::from(v) / 255.0);
        let drawn = self.with_scene(wid, |surface, gpu, scene| {
            // What is behind the glass is not of NyX.
            scene.clear = [clear[0], clear[1], clear[2], 1.0];
            surface.read_back(gpu, scene)
        });
        let drawn = drawn.ok_or("NyX could not draw this window")?;
        let mut pages = Vec::new();
        for id in shown {
            if self.browsers.get(&id).is_some_and(|page| page.visible()) {
                if let Some((place, _)) = self.web_area(id) {
                    pages.push((place, self.picture_coming(id)));
                }
            } else if let Some(place) = self.preview_area(wid, id)
                && let Some(preview) = self.views.get(&id)
            {
                let (send, coming) = sync_channel(1);
                preview.web.picture(move |taken| drop(send.try_send(taken)));
                pages.push((place, coming));
            }
        }
        Ok(Sight::Window { drawn, pages })
    }

    /// Does `act` in what the phone looks at. Whoever waits for `reply` hears when
    /// the page is done with it.
    pub(super) fn act_for_phone(&mut self, target: LookTarget, act: &LookAct, asked: Instant, reply: Reply) {
        let begun = if too_late(asked, TYPING, Instant::now()) { Err(instance::BUSY.into()) } else { self.act_in_page(target, act, &reply) };
        if let Err(why) = begun {
            let _ = reply.try_send(Err(why));
        }
    }

    fn act_in_page(&mut self, target: LookTarget, act: &LookAct, reply: &Reply) -> Result<(), String> {
        let id = target.id;
        if target.kind != LookKind::Pane {
            return Err(VIEW_ONLY.into());
        }
        let there = self.page_for_phone(id);
        if let LookAct::Nav(nav) = act {
            // One that did not load can be loaded again.
            let failed = self.config.remote.show_pages && page_of(&self.panes, id).is_ok_and(|web| matches!(web.page.view().shown, browsing::Shown::Failed { .. }));
            if !failed {
                there?;
            }
            let driven = self.web(id).is_some_and(|web| matches!(web.page.view().driver, browsing::Driver::Agent(_)));
            self.on_page(id, |page, _| match nav {
                LookNav::Back => page.back(),
                LookNav::Forward => page.forward(),
                LookNav::Reload => page.reload(),
            });
            // That took the page from its agent, and a phone has no button that gives
            // it back: the agent would wait for somebody at the Mac.
            if driven {
                self.on_page(id, browsing::Page::hand_back);
            }
            let _ = reply.try_send(Ok(()));
            self.phone_had(id);
            self.page_looks_different(id);
            return Ok(());
        }
        there?;
        let script = phone::act(act).ok_or("a page does not do that")?;
        if !matches!(act, LookAct::Scroll { .. })
            && let Some(web) = self.web_mut(id)
        {
            web.page.touched(Instant::now());
        }
        let tag = self.remote.asks.add(id, What::Act(reply.clone()));
        self.browsers.get(&id).ok_or(NOT_THERE)?.eval(tag, &script, true);
        Ok(())
    }

    /// The page of pane `id` did what it was asked to, or did not.
    pub(in crate::app) fn page_did(&mut self, id: u64, tag: u64, answer: Result<String, String>) {
        if let Some(What::Act(reply)) = self.remote.asks.take(id, tag) {
            let _ = reply.try_send(phone::done(answer));
            self.phone_had(id);
            self.page_looks_different(id);
        }
    }

    /// Pane `id` was closed.
    pub(in crate::app) fn page_closed(&mut self, id: u64) {
        self.remote.asks.closed(id);
    }

    /// A phone had to do with the page of pane `id`, which may be out of sight here:
    /// it is looked at now and for a while, as it may be called something else.
    fn phone_had(&mut self, id: u64) {
        if let Some(web) = self.web_mut(id) {
            web.phoned = Some(Instant::now());
        }
        self.look_at_page(id);
    }

    /// The picture of the page of pane `id` that a phone waits for.
    pub(in crate::app) fn page_drawn(&mut self, id: u64, tag: u64, taken: Option<Taken>) {
        // Dropped without a word it is one that is not to be seen.
        if let Some(What::Shot(send)) = self.remote.asks.take(id, tag)
            && page_of(&self.panes, id).is_ok()
            && self.config.remote.show_pages
            && !self.agents.is_kept(id)
        {
            let _ = send.try_send(taken);
            self.phone_had(id);
        }
    }

    /// The page of pane `id` shows something else: a phone that looks at it, or at
    /// its window, need not wait.
    pub(in crate::app) fn page_looks_different(&self, id: u64) {
        let Some(running) = &self.remote.running else { return };
        running.server.look_changed(LookTarget::pane(id));
        let window = self.panes.get(&id).and_then(|pane| self.windows.get(&pane.window)).and_then(|win| listed_number(&win.window));
        if let Some(number) = window {
            running.server.look_changed(LookTarget::window(number as u64));
        }
    }

    /// What each phone looks at now, as the panel says it.
    pub(super) fn looked_at_by(&self, looks: &[(nyx_remote::DeviceId, LookTarget)], phone: nyx_remote::DeviceId) -> Option<String> {
        let named = |target: &LookTarget| match target.kind {
            LookKind::Pane => page_of(&self.panes, target.id).map_or("a page".into(), |web| format!("the page “{}”", web.title())),
            LookKind::Window => "a window of NyX".into(),
            LookKind::Screen => {
                let screens = self.windows.values().next().map(|win| win.window.available_monitors().collect::<Vec<_>>()).unwrap_or_default();
                let screen = screens.iter().find(|screen| u64::from(screen.native_id()) == target.id);
                screen.and_then(screen_name).map_or("a screen".into(), |name| format!("the whole screen {name}"))
            }
        };
        let seen: Vec<String> = looks.iter().filter(|(who, _)| *who == phone).map(|(_, target)| named(target)).collect();
        (!seen.is_empty()).then(|| format!("Is looking at {}", seen.join(" and ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::teardown_tests::Held;
    use browsing::Profile;

    #[test]
    fn a_picture_with_the_code_for_another_phone_is_not_taken() {
        let windows = |open: bool| [(1, false), (2, open)].into_iter();
        assert!(code_shows(true, windows(true), Some(2)) && code_shows(true, windows(true), None), "the window that has it, and every screen");
        assert!(!code_shows(true, windows(true), Some(1)), "another window");
        assert!(!code_shows(true, windows(false), None), "the panel is closed");
        assert!(!code_shows(false, windows(true), None), "no code is good now");
        assert!(is_printed(Some("ABCD"), Some("ABCD")), "the command was stopped, and the panel is open");
        assert!([(Some("ABCD"), Some("EFGH")), (Some("ABCD"), None), (None, Some("EFGH")), (None, None)].iter().all(|(printed, good)| !is_printed(*printed, *good)));
    }

    #[test]
    fn a_private_page_is_seen_by_no_phone_and_nothing_that_shows_it_is() {
        let mut held = Held::new();
        let terminal = held.terminal();
        let (own, agents) = (held.page(Profile::Person, None), held.page(Profile::Agent, Some(terminal)));
        assert!(page_of(&held.panes, own).is_ok() && page_of(&held.panes, agents).is_ok());
        assert_eq!(page_of(&held.panes, terminal).err(), Some("This pane shows no web page"));
        assert_eq!(page_of(&held.panes, 999).err(), Some(NOT_THERE));
        let seen = |held: &Held, kept: u64| all_seen(held.panes.values(), |id| id == kept, [PRIVATE_IN, KEPT_IN]);
        assert_eq!((seen(&held, 0), seen(&held, terminal)), (Ok(()), Err(KEPT_IN)));
        let private = held.page(Profile::Private, None);
        assert_eq!(page_of(&held.panes, private).err(), Some(PRIVATE));
        assert_eq!(seen(&held, 0), Err(PRIVATE_IN));
    }

    #[test]
    fn a_phone_is_told_where_a_page_is_and_no_secret_of_its_address() {
        let mut held = Held::new();
        let page = held.page(Profile::Person, None);
        let mut told = |url: &str, seen: bool| {
            held.web(page).asked = url.into();
            let LookOffer::Pane { url, .. } = offer(page, held.web(page), seen) else { panic!("no page") };
            url
        };
        assert_eq!(told("https://me:pass@Shop.example:8443/reset/9f8a7b?token=abc#key=def", true).as_deref(), Some("https://shop.example:8443"));
        assert_eq!(told("https://100.200.1.1/a", true).as_deref(), Some("https://100.200.1.1"));
        assert_eq!(told("http://localhost:3000/cart/7?code=1", true).as_deref(), Some("http://localhost:3000/cart/7"));
        for near in ["http://192.168.1.4/a", "http://100.101.102.103:5173/a", "http://[::1]:3000/a", "http://studio.local/a", "http://nas/a", "https://shop.test/a"] {
            assert_eq!(told(&format!("{near}#/reset/abc"), true).as_deref(), Some(near));
        }
        for other in ["", "about:blank", "file:///Users/me/a.html", "data:text/html,secret"] {
            assert_eq!(told(other, true), None, "{other}");
        }
        for far in ["http://8.8.8.8/a", "https://localhost.example/a", "http://[2606:4700::1111]/a", "http://0x7f.1/a"] {
            assert_eq!(told(far, true).as_deref(), far.strip_suffix("/a"));
        }
        assert_eq!(told("https://shop.test/", false), None, "phones do not see the pages");
    }

    #[test]
    fn a_page_answers_once_and_only_for_its_own() {
        let mut asks = Asks::default();
        let (send, coming) = sync_channel(1);
        let tag = asks.add(7, What::Shot(send));
        assert!(is_ours(tag) && !is_ours(3) && !is_ours(pilot::pages::TAG));
        assert!(asks.take(8, tag).is_none() && asks.take(7, tag + 1).is_none());
        assert!(asks.take(7, tag).is_some() && asks.take(7, tag).is_none());
        assert!(coming.recv().is_err(), "dropped, nothing comes");
    }

    #[test]
    fn whoever_waits_for_a_page_that_closes_hears_it_at_once() {
        let mut asks = Asks::default();
        let ((send, coming), (reply, done), (other, waits)) = (sync_channel(1), sync_channel(1), sync_channel(1));
        asks.add(7, What::Shot(send));
        asks.add(7, What::Act(reply));
        asks.add(8, What::Act(other));
        asks.closed(7);
        assert_eq!(done.try_recv(), Ok(Err(CLOSED.into())));
        assert!(matches!(coming.try_recv(), Ok(None)), "no picture, which is not to say that it is private");
        assert!(waits.try_recv().is_err() && asks.open.len() == 1);
    }

    #[test]
    fn what_no_page_answered_is_forgotten() {
        let mut asks = Asks::default();
        let (reply, _keep) = sync_channel(1);
        asks.add(7, What::Act(reply.clone()));
        asks.open[0].at -= FORGOTTEN;
        asks.add(7, What::Act(reply));
        assert_eq!(asks.open.len(), 1);
    }
}
