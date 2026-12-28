//! Pointing at the elements of a page among the panes of a window, with a page
//! that answers what the test has it say: how real ones do is in
//! `webview::pilotshown`.

use serde_json::{Value, json};

use super::*;
use crate::browsing::{Engine, Profile};
use crate::pilot::web as rules;
use crate::pilot::web::tests::{button, seen};
use crate::ui::pilotbar::Layer;

/// Where the page of shell `n` shows: under its address row.
pub(in crate::app::pilot) fn band(n: usize) -> Rect {
    let r = area(n);
    Rect::new(r.x, r.y + 80.0, r.w, r.h - 80.0)
}

/// The part of the page that its first element has.
pub(in crate::app::pilot) const SPOT: [f32; 4] = [0.25, 0.25, 0.25, 0.125];

/// The same in the window, for shell `n`.
pub(in crate::app::pilot) fn spot(n: usize) -> Rect {
    let r = band(n);
    Rect::new(r.x + r.w / 4.0, r.y + r.h / 4.0, r.w / 4.0, r.h / 8.0)
}

impl Desk {
    /// Shell `n` is a web pane from now on, whose page `driver` drives.
    pub(in crate::app::pilot) fn browse(&mut self, n: usize, profile: Profile, driver: Option<u64>) {
        let mut web = Web::new((profile, Engine::WebKit), driver.map(|id| (id, "claude".into())), &Default::default());
        web.sees.area = Some(band(n));
        self.panes.get_mut(&self.ids[n]).unwrap().web = Some(web);
        self.load(n);
    }

    /// Shell `n` is the page of a session from now on, of a run that the program
    /// in shell `parent` started.
    pub(in crate::app::pilot) fn browse_apart(&mut self, n: usize, parent: usize) {
        let (mut swarm, now) = (crate::swarm::Swarm::default(), Instant::now());
        let (run, _) = swarm.start(self.ids[parent], "shop", Default::default(), now).unwrap();
        let (of, _) = swarm.create(run, "login", Default::default(), Ok(()), now).unwrap();
        let mut web = Web::of_session(of, Engine::WebKit, "claude".into(), Some(crate::webview::Apart::default()), &Default::default());
        web.sees.area = Some(band(n));
        self.panes.get_mut(&self.ids[n]).unwrap().web = Some(web);
        self.load(n);
    }

    pub(in crate::app::pilot) fn web(&mut self, n: usize) -> &mut Web {
        self.panes.get_mut(&self.ids[n]).unwrap().web.as_mut().unwrap()
    }

    /// Another document is in the page of shell `n`.
    pub(in crate::app::pilot) fn load(&mut self, n: usize) {
        self.web(n).page.committed(Instant::now());
    }

    /// The script in the page of shell `n` tells where its elements are.
    pub(in crate::app::pilot) fn sees(&mut self, n: usize, seq: u64, pins: &[(u64, &[[f32; 4]])]) {
        let web = self.web(n);
        let (document, doc) = (web.page.document(), format!("doc{}", web.page.document()));
        assert!(web.sees.hear(document, seen(&doc, seq, pins)));
    }

    /// A click on the page of shell `n`, where that finds `took`: a pick of
    /// element `took.pin`, the only one that is in there.
    pub(in crate::app::pilot) fn tap(&mut self, pilot: &mut Pilot, n: usize, took: Value) -> Picked {
        let r = spot(n);
        let place = Place::Pane(self.ids[n]);
        let Picked::Waits(Some(asked)) = pick(pilot, self.on(), place, (r.x + 5.0, r.y + 5.0)) else { panic!("a page is asked") };
        let Question::Web(question) = asked.what else { panic!("a page is asked") };
        let web = self.web(n);
        let (document, driver) = (web.page.document(), web.led_from());
        let seq = 1 + took["pin"].as_u64().unwrap();
        let pins: Vec<Value> = (1..seq).map(|pin| json!([pin, [SPOT]])).collect();
        let answer = json!({"now": {"doc": format!("doc{document}"), "seq": seq, "over": null, "pins": pins}, "took": took});
        let came = question.answer(Ok(answer.to_string()), &mut web.sees, document, driver);
        self.arrive(pilot, asked.ticket, came)
    }
}

#[test]
fn a_page_is_pointed_at_in_its_band_and_drawn_over_there() {
    let mut desk = Desk::project("web-band", 2);
    desk.browse(1, Profile::Person, None);
    let mut pilot = Pilot::new();
    let place = Place::Pane(desk.ids[1]);
    // Its address row is no part of the page.
    let row = (area(1).x + 100.0, area(1).y + 20.0);
    assert_eq!((over(&pilot, desk.on(), place, row), pick(&mut pilot, desk.on(), place, row)), (None, Picked::Nothing));
    assert_eq!(desk.tap(&mut pilot, 1, button(1, "Sign in")), Picked::At(Slot::A));
    assert_eq!(pilot.target(Slot::A).unwrap().label, "button “Sign in” · https://app.example");
    let Look::Shown(outline) = look(desk.on(), pilot.target(Slot::A).unwrap(), Instant::now()) else { panic!("it shows") };
    assert_eq!((outline.rows, outline.pane, outline.on), (vec![spot(1)], band(1), Layer::Page(desk.ids[1])));
    // The same one again, and one that is like it.
    desk.tap(&mut pilot, 1, button(1, "Sign in"));
    assert_eq!(pilot.targets().count(), 1);
    assert_eq!(desk.tap(&mut pilot, 1, button(2, "Sign in")), Picked::At(Slot::B));
}

#[test]
fn a_page_in_a_tab_that_does_not_show_has_its_elements_still() {
    let mut desk = Desk::project("web-tab", 1);
    desk.browse(0, Profile::Person, None);
    let mut pilot = Pilot::new();
    desk.tap(&mut pilot, 0, button(1, "Sign in"));
    let rects = std::mem::take(&mut desk.rects);
    assert_eq!(desk.look(&pilot, Slot::A), Look::Away);
    desk.rects = rects;
    assert_eq!(desk.look(&pilot, Slot::A), Look::Shown(vec![spot(0)]));
    desk.sees(0, 9, &[(1, &[])]);
    assert_eq!(desk.look(&pilot, Slot::A), Look::Away);
}

#[test]
fn an_element_is_gone_with_its_document_its_pane_and_its_engine() {
    let mut desk = Desk::project("web-gone", 1);
    let mut pilot = Pilot::new();
    let gone = |desk: &Desk, pilot: &Pilot| desk.look(pilot, Slot::A) == Look::Gone;
    // Loaded again, also when the new one has an element of that number.
    desk.browse(0, Profile::Person, None);
    desk.tap(&mut pilot, 0, button(1, "Sign in"));
    assert!(!gone(&desk, &pilot));
    desk.load(0);
    assert!(gone(&desk, &pilot));
    desk.sees(0, 1, &[(1, &[SPOT])]);
    assert!(gone(&desk, &pilot));
    // Shown in the other engine: that is a pane of its own, with a page of
    // its own.
    let mut pilot = Pilot::new();
    desk.tap(&mut pilot, 0, button(3, "Sign in"));
    let id = desk.ids[0];
    let pane = desk.panes.remove(&id).unwrap();
    assert!(gone(&desk, &pilot));
    desk.panes.insert(id + 100, pane);
    assert!(gone(&desk, &pilot));
}

#[test]
fn an_answer_of_a_page_that_was_left_picks_nothing() {
    let mut desk = Desk::project("web-late", 1);
    desk.browse(0, Profile::Person, None);
    let mut pilot = Pilot::new();
    let r = spot(0);
    let Picked::Waits(Some(asked)) = pick(&mut pilot, desk.on(), Place::Pane(desk.ids[0]), (r.x, r.y)) else { panic!() };
    let Question::Web(question) = asked.what else { panic!() };
    desk.load(0);
    let answer = json!({"now": {"doc": "doc1", "seq": 1, "over": null, "pins": [[1, [SPOT]]]}, "took": button(1, "Pay")});
    let web = desk.web(0);
    let came = question.answer(Ok(answer.to_string()), &mut web.sees, web.page.document(), None);
    assert_eq!(came, Err(rules::LEFT));
    assert_eq!(desk.arrive(&mut pilot, asked.ticket, came), Picked::Cannot(rules::LEFT));
    assert!(pilot.targets().next().is_none() && !pilot.waits());
    // It took too long, and that was said: its answer is not waited for.
    assert!(!pilot.waits_for(asked.ticket));
}

#[test]
fn who_drives_the_page_is_not_what_is_pointed_at() {
    let mut desk = Desk::project("web-driver", 2);
    let agent = desk.ids[0];
    desk.browse(1, Profile::Agent, Some(agent));
    let mut pilot = Pilot::new();
    desk.tap(&mut pilot, 1, button(1, "Sign in"));
    assert_eq!(pilot.target(Slot::A).unwrap().origin(), Some(agent));
    // The person takes over, and hands back.
    for driver in [None, Some(agent)] {
        desk.web(1).owner = driver;
        follow_in(&mut pilot, desk.on(), Instant::now());
        assert_eq!(pilot.target(Slot::A).unwrap().origin(), driver);
        assert_eq!(desk.look(&pilot, Slot::A), Look::Shown(vec![spot(1)]));
    }
}

#[test]
fn a_private_page_gives_its_place_and_nothing_else() {
    let mut desk = Desk::project("web-private", 1);
    desk.browse(0, Profile::Private, None);
    let mut pilot = Pilot::new();
    assert_eq!(desk.tap(&mut pilot, 0, button(1, "My secret")), Picked::At(Slot::A));
    assert_eq!(desk.look(&pilot, Slot::A), Look::Shown(vec![spot(0)]));
    assert_eq!(pilot.payload().text(), "Target A · web · part of a private page\n[not shared: a private page]");
}

/// Its agent reads it anyway, so its text is shared as that of other pages is.
#[test]
fn the_page_of_a_session_is_pointed_at_for_the_agent_that_planned_its_run() {
    let mut desk = Desk::project("web-session", 3);
    desk.browse_apart(2, 1);
    assert!(desk.web(2).owner.is_none() && !desk.web(2).kept());
    let mut pilot = Pilot::new();
    assert_eq!(desk.tap(&mut pilot, 2, button(1, "Sign in")), Picked::At(Slot::A));
    assert_eq!(pilot.payload().text(), "Target A · web · button “Sign in” · https://app.example\n> Sign in");
    assert_eq!(pilot.target(Slot::A).unwrap().origin(), Some(desk.ids[1]));
    // Another worker has the same page, with the same element in it.
    desk.browse_apart(0, 1);
    desk.sees(0, 1, &[(1, &[SPOT])]);
    let Look::Shown(outline) = look(desk.on(), pilot.target(Slot::A).unwrap(), Instant::now()) else { panic!("it shows") };
    assert_eq!((outline.rows, outline.on), (vec![spot(2)], Layer::Page(desk.ids[2])));
    // The page is the person's now: no run has a say in it.
    desk.web(2).leaves_run();
    follow_in(&mut pilot, desk.on(), Instant::now());
    assert_eq!(pilot.target(Slot::A).unwrap().origin(), None);
    assert_eq!(desk.look(&pilot, Slot::A), Look::Shown(vec![spot(2)]));
}

#[test]
fn holding_fn_over_an_element_picks_it_first() {
    let mut desk = Desk::project("web-voice", 1);
    desk.browse(0, Profile::Person, None);
    let (r, place) = (spot(0), Place::Pane(desk.ids[0]));
    let (pos, mut pilot) = ((r.x + 5.0, r.y + 5.0), Pilot::new());
    let lock = |desk: &Desk, pilot: &mut Pilot| crate::app::pilot::voice::lock_in(pilot, desk.on(), place, pos);
    // Not before the page said that there is something.
    assert_eq!(lock(&desk, &mut pilot), None);
    let web = desk.web(0);
    web.sees.aim(Some((0.26, 0.26)));
    let under = crate::pagescript::pilot::Over { rows: vec![SPOT], pin: None };
    web.sees.hear(web.page.document(), crate::pagescript::pilot::Seen { over: Some(under), ..seen("doc1", 1, &[]) });
    assert_eq!(over(&pilot, desk.on(), place, pos).unwrap().rows, [r]);
    let Some(Picked::Waits(Some(asked))) = lock(&desk, &mut pilot) else { panic!("the page is asked") };
    assert!(matches!(asked.what, Question::Web(_)) && pilot.waits_for(asked.ticket));
    // Held on, and once there is one, nothing more is picked.
    assert_eq!(lock(&desk, &mut pilot), None);
}
