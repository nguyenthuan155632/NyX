//! Two requests about a real page, from the pick to the mark and all of it in
//! one go: `pilotshown` has each step by itself.
//! `cargo test -p nyx --test webkit -- --ignored pilot-scenario-` and
//! `cargo test -p nyx --bin nyx pilot_scenario_ -- --ignored`.
//!
//! What is real: the page and the engine that shows it, NyX's view over it
//! with the events AppKit would send that, the terminal the agent is in, the
//! `nyx pilot` it runs, and the socket. What is made up: the site, the window
//! the panes would be in, and the agent, which is `pilot::stand_in`.
//!
//! What the app does with the draft and with `nyx pilot` is up to `Beside`.
//! For Chrome that is the app's own code. The program that has WebKit has no
//! panes of the app's: a view of WebKit needs the main thread, which no test
//! of the app itself gets. There it is the same rules in the same order, over
//! a terminal of its own (see `webkit_test/beside.rs`).

use super::*;
use crate::pilot::{Edit, Next};
use crate::ui::pilotbar::{PilotView, Pointer};

/// What is beside the page: an agent in a terminal, and what asks NyX.
pub trait Beside {
    /// Return, a while after the last one.
    fn next(&mut self, page: &mut Desk) -> Next;
    /// Answers the next `nyx pilot` that the agent runs.
    fn answer(&mut self, page: &mut Desk) -> Result<(), &'static str>;
    /// What the window shows of it.
    fn view(&mut self, page: &mut Desk) -> PilotView;
    /// Comes back whenever something is due, until nothing is: how many times
    /// it is drawn meanwhile.
    fn rest(&mut self, page: &mut Desk) -> usize;
    /// Has the agent run `nyx pilot` with `words`.
    fn say(&mut self, words: &[&str]);
    /// What came of its first `count` commands.
    fn did(&mut self, count: usize) -> Vec<String>;
    /// All that it was sent.
    fn got(&self) -> String;
}

type Scenario = fn(&mut dyn Picks, &mut dyn Beside);

/// Each with what the agent says at the targets it is given.
pub const JOINED: [(&str, Scenario, &[&str]); 2] =
    [("pilot-scenario-button", button, &["This one moves"]), ("pilot-scenario-alike", a_like_b, &["Changes its looks", "Stays as it is"])];

const SHOP: &str = "/shop?token=tok-in-query#tok-in-fragment";

fn site(r: &Request, _port: u16) -> (String, String) {
    let body = match r.path.split('?').next().unwrap_or_default() {
        "/shop" => {
            r#"<p class=at style="left:40px;top:40px">Signed in as Ann Secret</p>
            <form method=post action="/next"><input type=hidden name=csrf value=tok-in-form>
            <input class=at type=password name=word value=hunter2x style="left:40px;top:80px;width:200px;height:30px">
            <button class=at id=buy type=button data-user="Ann Secret" onclick="n.textContent = Number(n.textContent) + 1" style="left:40px;top:140px;width:160px;height:40px"><b>Buy</b> now</button></form>
            <p class=at id=n style="left:240px;top:150px">0</p>"#
        }
        "/draft" => {
            r#"<p class=at id=n style="left:40px;top:40px">0</p>
            <button class=at id=one onclick="n.textContent = Number(n.textContent) + 1" style="left:200px;top:150px;width:160px;height:40px;padding:4px 8px;border:1px solid rgb(200, 0, 0);border-radius:4px;background:rgb(255, 255, 255);color:rgb(0, 0, 0);font-size:14px;font-weight:400">Save draft</button>
            <button class=at id=two onclick="n.textContent = Number(n.textContent) + 10" style="left:500px;top:150px;width:180px;height:44px;padding:8px 16px;border:0;border-radius:12px;background:rgb(20, 90, 200);color:rgb(255, 255, 255);font-size:16px;font-weight:700">Publish</button>"#
        }
        _ => return ("404 Not Found".into(), String::new()),
    };
    html(&format!("{RECORDS}{body}"))
}

/// The page of `path`, with Pilot open over it.
fn visit<'a>(rig: &'a mut dyn Picks, path: &str) -> (Server, Desk<'a>, String) {
    let (server, mut desk) = open_at(rig, site, path);
    let origin = super::site(&mut desk);
    (server, desk, origin)
}

/// Return twice: the text that was shown, of which each reference reads `p_…`,
/// and the same as it went into the agent's prompt.
fn given(desk: &mut Desk, beside: &mut dyn Beside) -> (String, String) {
    assert_eq!(beside.next(desk), Next::Review);
    let text = desk.pilot.reviewed().unwrap().text().text().to_string();
    assert_eq!(beside.next(desk), Next::Given);
    desk.picks(false);
    let hidden = |line: &str| match line.split_once("nyx pilot point p_") {
        Some((says, rest)) => format!("{says}nyx pilot point p_…{}", rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric())),
        None => line.into(),
    };
    (text.lines().map(hidden).collect::<Vec<_>>().join("\n"), text)
}

/// The marks: at which target, on which layer, and what is said there.
fn marks(view: &PilotView) -> Vec<(Slot, &str)> {
    assert!(view.ghosts.iter().all(|ghost| ghost.on == crate::ui::pilotbar::Layer::Page(desk::PANE)));
    view.ghosts.iter().map(|ghost| (ghost.slot, ghost.words.as_str())).collect()
}

/// “Move this button to the right.”: the button counts its clicks, and is not
/// clicked by being picked, given or pointed back at; a click of the person
/// after that is one.
fn button(rig: &mut dyn Picks, beside: &mut dyn Beside) {
    let (server, mut desk, origin) = visit(rig, SHOP);
    let target = desk.pick("#buy");
    assert_eq!(target.label, format!("button “Buy now” · {origin}"));
    assert_eq!((desk.js("n.textContent"), log(&mut desk)), ("0".into(), String::new()), "no handler ran");
    desk.pilot.edit(Edit::Insert("Move this button to the right.".into()));

    // What is shown is what goes: the element, and nothing of the page beside
    // it, of its address or of what the page keeps in it.
    let (shown, text) = given(&mut desk, beside);
    assert_eq!(
        shown,
        format!(
            "Move this button to the right.\n\nTarget A · web · button “Buy now” · {origin}\n> Buy now\n\
             To highlight A while explaining, run nyx pilot point p_… \"short label\""
        )
    );
    for secret in ["tok-in", "Ann Secret", "hunter2x", "/shop"] {
        assert!(!text.contains(secret), "{secret}: {text}");
    }
    assert!(!desk.heard.contains("tok-in") && !desk.heard.contains("hunter2x"), "{}", desk.heard);

    // The agent does what that says, and its mark is on the button.
    assert_eq!(beside.answer(&mut desk), Ok(()));
    assert_eq!(beside.did(1), ["0 ok"]);
    assert_eq!(beside.got(), format!("\u{1b}[200~{text}\u{1b}[201~"), "once, and no Return");
    assert_eq!(beside.rest(&mut desk), 0);
    desk.settle();
    let view = beside.view(&mut desk);
    assert_eq!(marks(&view), [(Slot::A, "This one moves")]);
    assert_eq!(view.ghosts, desk.view().ghosts, "what is drawn over the page is what the window shows");
    desk.is_on(Slot::A, "#buy", 1.0);
    assert!(desk.drawing().is_around(desk.shown(Slot::A).unwrap()));
    desk.keep("scenario-button");
    assert_eq!((desk.js("n.textContent"), log(&mut desk)), ("0".into(), String::new()), "and none of that is in the page");

    // The page has the mouse again.
    let (x, y) = desk.middle("#buy");
    desk.press(x, y);
    assert_eq!(desk.js("n.textContent"), "1");
    assert!(log(&mut desk).split(' ').any(|kind| kind == "click"));
    assert_eq!(marks(&beside.view(&mut desk)).len(), 1);

    // It takes its mark away.
    let reference = text.split_whitespace().find(|word| word.starts_with("p_")).unwrap();
    beside.say(&["clear", reference]);
    assert_eq!(beside.answer(&mut desk), Ok(()));
    assert_eq!(beside.did(2)[1], "0 ok");
    desk.settle();
    assert!(marks(&beside.view(&mut desk)).is_empty());
    assert_eq!(server.times("POST", "/next"), 0);
}

/// “Make button A like button B, and keep what it does.”: the text says which
/// is which and what tells them apart, and the agent points at one after the
/// other.
fn a_like_b(rig: &mut dyn Picks, beside: &mut dyn Beside) {
    let (_server, mut desk, origin) = visit(rig, "/draft");
    desk.pick("#one");
    desk.pick("#two");
    desk.pilot.edit(Edit::Insert("Làm nút A giống nút B, giữ nguyên hành vi.".into()));
    let (shown, _) = given(&mut desk, beside);
    let part = |slot: &str, name: &str, styles: [&str; 8]| {
        let names = ["size", "padding", "border", "border-radius", "color", "background", "font-size", "font-weight"];
        let lines: String = names.iter().zip(styles).map(|(name, value)| format!("\n> {name}: {value}")).collect();
        format!(
            "Target {slot} · web · button “{name}” · {origin}\n> {name}\nComputed styles:{lines}\n\
             To highlight {slot} while explaining, run nyx pilot point p_… \"short label\""
        )
    };
    let a = part("A", "Save draft", ["160px × 40px", "4px 8px", "1px solid rgb(200, 0, 0)", "4px", "rgb(0, 0, 0)", "rgb(255, 255, 255)", "14px", "400"]);
    let b = part("B", "Publish", ["180px × 44px", "8px 16px", "none", "12px", "rgb(255, 255, 255)", "rgb(20, 90, 200)", "16px", "700"]);
    assert_eq!(shown, format!("Làm nút A giống nút B, giữ nguyên hành vi.\n\n{a}\n\n{b}"));

    // First A, and the pointer is there at once: it comes from nowhere.
    assert_eq!(beside.answer(&mut desk), Ok(()));
    let view = beside.view(&mut desk);
    assert_eq!((marks(&view), view.pointer), (vec![(Slot::A, "Changes its looks")], Some(Pointer { at: Slot::A, from: None })));
    assert_eq!(beside.rest(&mut desk), 0);
    // Then B: it goes there from A, and rests.
    assert_eq!(beside.answer(&mut desk), Ok(()));
    let view = beside.view(&mut desk);
    assert_eq!(view.pointer, Some(Pointer { at: Slot::B, from: Some((Slot::A, 0.0)) }));
    assert!(beside.rest(&mut desk) > 10, "it is seen to move");
    let view = beside.view(&mut desk);
    assert_eq!(view.pointer, Some(Pointer { at: Slot::B, from: None }));
    assert_eq!(marks(&view), [(Slot::A, "Changes its looks"), (Slot::B, "Stays as it is")]);
    assert_eq!(beside.did(2), ["0 ok", "0 ok"]);

    // Each is on its own element, and both are as they were.
    desk.settle();
    desk.is_on(Slot::A, "#one", 1.0);
    desk.is_on(Slot::B, "#two", 1.0);
    let drawn = desk.drawing();
    assert!(Slot::ALL.into_iter().all(|slot| drawn.is_around(desk.shown(slot).unwrap())));
    desk.keep("scenario-alike");
    assert_eq!((desk.js("n.textContent"), log(&mut desk)), ("0".into(), String::new()));
    let (x, y) = desk.middle("#two");
    desk.press(x, y);
    assert_eq!(desk.js("n.textContent"), "10");
}
