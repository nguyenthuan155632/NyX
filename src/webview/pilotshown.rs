//! Pointing at the elements of a real page with Pilot, in both engines: that
//! the page knows nothing of it, what is taken and what never is, and that what
//! is drawn is on its element and in nothing an agent reads.
//! `cargo test -p nyx --test webkit -- --ignored pilot-web-` and
//! `cargo test -p nyx --bin nyx pilot_web_ -- --ignored`.
//!
//! With `NYX_PILOT_PICTURES` set to a folder it leaves pictures there, for
//! someone to look at.

use nyx_sight::Image;

use crate::pilot::payload::compose;
use crate::pilot::web::{LEFT as PAGE_LEFT, Question};
use crate::pilot::{Excerpt, Slot, Target, Withheld};
use crate::webview::testsite::{Request, Server, html};
use desk::{LEFT, OTHER, RIGHT, near};
pub use desk::{AREA, Desk, PAGE, PANE, Picks, Stage, TAG};
pub use scenarios::{Beside, JOINED};

mod desk;
mod fields;
mod others;
mod rests;
mod scenarios;
mod unseen;

type Scenario = fn(&mut dyn Picks);

pub const SCENARIOS: [(&str, Scenario); 19] = [
    ("pilot-web-press", press),
    ("pilot-web-kinds", kinds),
    ("pilot-web-secrets", secrets),
    ("pilot-web-fields", fields::fields),
    ("pilot-web-unseen", unseen::unseen),
    ("pilot-web-private", private),
    ("pilot-web-follows", follows),
    ("pilot-web-alike", alike),
    ("pilot-web-taken-over", taken_over),
    ("pilot-web-leaves", leaves),
    ("pilot-web-late", late),
    ("pilot-web-unread", unread),
    ("pilot-web-zoomed", zoomed),
    ("pilot-web-barriers", barriers),
    ("pilot-web-answers", answers),
    ("pilot-web-rests", rests::rests),
    ("pilot-web-moved", rests::moved),
    ("pilot-web-reused", others::reused),
    ("pilot-web-renamed", others::renamed),
];

/// Everything a page could notice of a mouse, written down where a script of
/// another world can read it. Nothing of that is text of the page.
const RECORDS: &str = "<script>
    const note = (e) => { const top = window.top.document.documentElement; top.dataset.log = (top.dataset.log ?? '') + e.type + ' '; };
    for (const kind of ('pointerdown pointerup pointermove pointerover pointercancel mousedown mouseup mousemove mouseover click auxclick dblclick contextmenu '
      + 'focus blur focusin focusout submit dragstart selectionchange selectstart input change toggle keydown touchstart beforeunload').split(' ')) {
      addEventListener(kind, note, true);
    }</script>
    <style>.at{position:absolute;margin:0;box-sizing:border-box}body{font:15px sans-serif}</style>";

fn page(r: &Request, port: u16) -> (String, String) {
    let body = match r.path.split('?').next().unwrap_or_default() {
        "/controls" => {
            r#"<button class=at id=count style="left:40px;top:40px;width:160px;height:40px" onclick="n.textContent = Number(n.textContent) + 1">Add <b id=bold>one</b></button>
            <p class=at id=n style="left:240px;top:50px">0</p>
            <a class=at id=link href="/next?token=abc" style="left:40px;top:110px">Read the terms</a>
            <form method=post action="/next"><input class=at id=who name=who aria-label="Your name" value="Ann Secret" style="left:40px;top:160px;width:200px;height:30px">
            <button class=at id=send style="left:260px;top:160px;height:30px">Send it</button></form>
            <label class=at id=label style="left:40px;top:220px"><input type=checkbox id=tick> Keep me <span id=words>signed in</span></label>
            <details class=at style="left:40px;top:270px"><summary id=more>More of it</summary>Folded words</details>
            <div class=at id=greedy style="left:40px;top:330px;width:200px;height:40px;background:#dde" onpointerdown="location = '/next'" onmousedown="location = '/next'">Takes all</div>
            <a class=at id=drag href="/next" draggable=true style="left:300px;top:330px;height:40px">Drag me</a>
            <iframe class=at id=in src="/inside" style="left:500px;top:40px;width:400px;height:300px;border:0"></iframe>"#
        }
        "/inside" => r#"<button class=at id=deep style="left:50px;top:60px;width:140px;height:40px" onclick="top.location = '/next'">Go deeper</button>"#,
        "/next" => "<h1>The next page</h1><button class=at id=count style=\"left:40px;top:140px\">Add one</button>",
        "/secrets" => {
            r#"<label class=at style="left:40px;top:40px">Password <input id=word type=password value=hunter2x style="width:200px;height:30px"></label>
            <input class=at id=shown type=text autocomplete=current-password aria-label="Shown password" value=hunter3x style="left:40px;top:100px;width:200px;height:30px">
            <input class=at id=dots aria-label=Code value=hunter4x style="left:40px;top:150px;width:200px;height:30px;-webkit-text-security:disc">
            <div class=at id=card style="left:40px;top:200px;width:300px;height:40px">Card <span style="-webkit-text-security:disc">hunter5x</span></div>
            <input class=at id=faint aria-label=Faint value=hunter6x style="left:40px;top:260px;width:200px;height:30px;opacity:0">
            <input class=at id=plain aria-label=City value=hunter7x style="left:40px;top:310px;width:200px;height:30px">
            <div class=at id=box style="left:40px;top:360px;width:400px;height:60px">Sum <input value=hunter8x style="width:80px"><span style="display:none">hunter9x</span>
            <span style="visibility:hidden">hunter10x</span><input type=hidden value=hunter11x><select><option>hunter12x</select></div>
            <label class=at style="left:500px;top:40px">PIN <span style="-webkit-text-security:disc">hunter13x</span><input id=pin style="width:200px;height:30px"></label>
            <p class=at id=by style="left:500px;top:90px">Card number <b style="-webkit-text-security:circle">hunter14x</b></p>
            <input class=at id=number aria-labelledby=by style="left:500px;top:120px;width:200px;height:30px">
            <input class=at id=key type=button value=hunter15x style="left:500px;top:170px;width:200px;height:30px;-webkit-text-security:square">
            <button class=at id=show style="left:500px;top:220px;width:300px;height:30px">Copy <i style="-webkit-text-security:disc">hunter16x</i></button>"#
        }
        "/moves" => {
            r#"<div style="height:3000px"></div><button class=at id=it style="left:300px;top:200px;width:160px;height:40px">Move me</button>
            <button class=at id=twin style="left:300px;top:300px;width:160px;height:40px">Move me</button>
            <div class=at id=roll style="left:560px;top:100px;width:300px;height:200px;overflow:auto"><div style="height:900px"><button id=inner style="margin:60px 20px">In a box</button></div></div>"#
        }
        "/alike" => {
            r#"<div id=all><button class=at id=one style="left:200px;top:150px;width:160px;height:40px;padding:4px 8px;border:1px solid rgb(200, 0, 0);border-radius:4px;background:rgb(255, 255, 255);font-size:14px">Buy now</button>
            <button class=at id=two style="left:500px;top:150px;width:180px;height:44px;padding:8px 16px;border:0;border-radius:12px;background:rgb(20, 90, 200);color:rgb(255, 255, 255);font-size:16px;font-weight:700">Buy now</button></div>"#
        }
        "/shut" => {
            return html(&format!(
                r#"{RECORDS}<p class=at id=text style="left:40px;top:40px;width:500px">These words can be selected by a person.</p>
                <iframe class=at id=far src="http://localhost:{port}/inside" style="left:40px;top:100px;width:300px;height:150px;border:0"></iframe>
                <canvas class=at id=canvas style="left:400px;top:100px;width:300px;height:150px;background:#eee"></canvas>
                <shut-box class=at id=shut style="left:40px;top:300px;width:300px;height:80px;display:block"></shut-box>
                <script>customElements.define('shut-box', class extends HTMLElement {{ connectedCallback() {{ this.attachShadow({{ mode: 'closed' }}).innerHTML = '<button>Inside</button>'; }} }});</script>"#
            ));
        }
        "/paper" => return ("200 OK\r\nContent-Type: application/pdf".into(), super::asagent::PDF.into()),
        _ => return ("404 Not Found".into(), String::new()),
    };
    html(&format!("{RECORDS}{body}"))
}

fn open<'a>(rig: &'a mut dyn Picks, path: &str) -> (Server, Desk<'a>) {
    open_at(rig, page, path)
}

fn open_at<'a>(rig: &'a mut dyn Picks, page: fn(&Request, u16) -> (String, String), path: &str) -> (Server, Desk<'a>) {
    let server = Server::start(page);
    rig.place(PAGE.0, PAGE.1);
    rig.web(&["open", &server.url(path)], None);
    let mut desk = Desk::new(rig);
    desk.pass(300);
    // The page has the keys as Pilot opens: that is noted, and is no pick.
    desk.js("delete document.documentElement.dataset.log");
    (server, desk)
}

fn log(desk: &mut Desk) -> String {
    desk.js("document.documentElement.dataset.log ?? ''")
}

fn shared(targets: &[&Target]) -> String {
    compose("", Slot::ALL.into_iter().zip(targets.iter().copied())).text().into()
}

fn site(desk: &mut Desk) -> String {
    desk.js("location.origin")
}

/// A pick of a button is no click of it, with whatever button of the mouse and
/// wherever it is let go; and once Pilot is closed a click is one again.
fn press(rig: &mut dyn Picks) {
    let (_server, mut desk) = open(rig, "/controls");
    let target = desk.pick("#count");
    let origin = site(&mut desk);
    assert_eq!(target.label, format!("button “Add one” · {origin}"));
    assert_eq!(desk.js("n.textContent"), "0");
    assert_eq!(log(&mut desk), "", "the page notices nothing of a pick");
    // Dragged off it, and the other buttons.
    let (x, y) = desk.middle("#count");
    desk.drags(LEFT, (x, y), (x + 300.0, y + 200.0));
    for buttons in [RIGHT, OTHER] {
        desk.drags(buttons, (x, y), (x, y));
        desk.drags(buttons, (x, y), (x + 40.0, y));
    }
    assert_eq!((desk.js("n.textContent"), log(&mut desk)), ("0".into(), String::new()));
    assert_eq!(desk.js("document.activeElement === document.body && getSelection().isCollapsed"), "true");
    assert_eq!(desk.pilot.targets().count(), 1);
    desk.keep("press");
    // The draft was given: the marks may be there, and the page is as ever.
    desk.picks(false);
    desk.press(x, y);
    assert_eq!(desk.js("n.textContent"), "1");
    let after = log(&mut desk);
    for kind in ["pointerdown", "mousedown", "pointerup", "mouseup", "click"] {
        assert!(after.split(' ').any(|k| k == kind), "{kind}: {after}");
    }
    desk.moves(x + 5.0, y);
    desk.moves(x + 9.0, y + 3.0);
    assert!(log(&mut desk).matches("mousemove").count() > after.matches("mousemove").count(), "it sees the mouse again");
    desk.close();
    desk.press(x, y);
    assert_eq!(desk.js("n.textContent"), "2");
}

/// None of what does something when it is pressed does it.
fn kinds(rig: &mut dyn Picks) {
    let (server, mut desk) = open(rig, "/controls");
    let origin = site(&mut desk);
    for (name, label) in [
        ("#link", "link “Read the terms”"),
        ("#send", "button “Send it”"),
        ("#who", "textbox “Your name”"),
        ("#more", "summary “More of it”"),
        ("#greedy", "div “Takes all”"),
        ("#drag", "link “Drag me”"),
        // The words in it are a part of it.
        ("#bold", "button “Add one”"),
        ("#words", "label “Keep me signed in”"),
    ] {
        let target = desk.pick(name);
        assert_eq!(target.label, format!("{label} · {origin}"), "{name}");
        let (x, y) = desk.middle(name);
        desk.drags(LEFT, (x, y), (x + 30.0, y + 90.0));
        desk.pilot.remove(Slot::A);
        desk.settle();
    }
    // In a page inside this one.
    let [left, top, ..] = desk.at("#in", 1.0);
    let target = desk.pick_at("#deep", left + 120.0, top + 80.0);
    assert_eq!(target.label, format!("button “Go deeper” · {origin}"));
    assert!(near(desk.shown(Slot::A).unwrap(), [left + 50.0, top + 60.0, 140.0, 40.0], 1.0));
    // The ground of a page is nothing.
    desk.moves(950.0, 650.0);
    assert!(desk.under().is_none());
    desk.press(950.0, 650.0);
    assert_eq!((desk.pilot.targets().count(), desk.whys.len()), (1, 0));
    desk.pass(300);
    assert_eq!(log(&mut desk), "");
    assert_eq!(desk.js("location.pathname + tick.checked + document.querySelector('details').open"), "/controlsfalsefalse");
    assert_eq!((server.times("GET", "/next"), server.times("POST", "/next")), (0, 0));
    assert!(!desk.heard.contains("token=abc") && !desk.heard.contains("Ann Secret"));
}

/// What a field holds is never told, not even to NyX.
fn secrets(rig: &mut dyn Picks) {
    let (_server, mut desk) = open(rig, "/secrets");
    for (name, label, why) in [
        ("#word", "textbox “Password”", Some(Withheld::Password)),
        ("#shown", "textbox “Shown password”", Some(Withheld::HiddenValue)),
        ("#dots", "textbox “Code”", Some(Withheld::HiddenValue)),
        ("#card", "div", Some(Withheld::HiddenValue)),
        ("#faint", "textbox “Faint”", Some(Withheld::HiddenValue)),
        ("#plain", "textbox “City”", None),
        ("#box", "div “Sum”", None),
        // What names it is beside it, and drawn as dots in part.
        ("#pin", "textbox “PIN”", None),
        ("#number", "textbox “Card number”", None),
        ("#key", "button", Some(Withheld::HiddenValue)),
        ("#show", "button", Some(Withheld::HiddenValue)),
    ] {
        // On its left edge: what is in the box is another element.
        let [x, y, _, h] = desk.at(name, 1.0);
        let target = desk.pick_at(name, x + 3.0, y + h / 2.0);
        assert!(target.label.starts_with(&format!("{label} · http://")), "{name}: {}", target.label);
        assert_eq!(target.excerpt.withheld, why, "{name}");
        let text = shared(&[&target]);
        assert!(!text.contains("hunter") && !format!("{target:?}").contains("hunter"), "{name}: {text}");
        if why.is_some() {
            assert!(text.lines().last().unwrap().starts_with("[not shared: "), "{name}: {text}");
        }
        desk.pilot.remove(Slot::A);
    }
    assert!(!desk.heard.contains("hunter"), "{}", desk.heard);
    assert_eq!(log(&mut desk), "");
}

/// Of a private page nothing leaves the page but where it is pointed at.
fn private(rig: &mut dyn Picks) {
    let (server, mut desk) = open(rig, "/controls");
    desk.private = true;
    let target = desk.pick("#link");
    assert_eq!((target.label.as_str(), &target.excerpt), ("part of a private page", &Excerpt::withheld(Withheld::PrivatePage)));
    let other = desk.pick("#count");
    assert_eq!(
        shared(&[&target, &other]),
        "Target A · web · part of a private page\n[not shared: a private page]\n\nTarget B · web · part of a private page\n[not shared: a private page]"
    );
    let heard = &desk.heard;
    for word in ["terms", "Add", "127.0.0.1", "link", "button", "padding"] {
        assert!(!heard.contains(word), "{word}: {heard}");
    }
    desk.is_on(Slot::A, "#link", 1.0);
    desk.is_on(Slot::B, "#count", 1.0);
    assert_eq!((log(&mut desk), server.times("GET", "/next")), (String::new(), 0));
}

/// What is pointed at is followed, hides with its element and ends with it.
fn follows(rig: &mut dyn Picks) {
    let (_server, mut desk) = open(rig, "/moves");
    desk.pick("#it");
    // While a click picks, the page is scrolled as ever.
    desk.wheel(60);
    desk.until("the page is scrolled", |desk| desk.shown(Slot::A).is_some_and(|at| at[1] < 199.0));
    desk.pass(500);
    desk.is_on(Slot::A, "#it", 1.0);
    desk.js("scrollTo({ top: 0, behavior: 'instant' })");
    desk.settle();
    let [x, y] = [900.0, 650.0];
    desk.moves(x, y);
    desk.is_on(Slot::A, "#it", 1.0);
    assert!(desk.drawing().is_around(desk.shown(Slot::A).unwrap()));
    let (_, refs) = desk.give();
    assert!(desk.points(&refs[0], "Watch this"));
    let before = desk.shown(Slot::A).unwrap();
    // It moves by itself.
    desk.js("it.style.cssText += ';left:120px;top:420px'");
    desk.until("it is followed", |desk| desk.shown(Slot::A).is_some_and(|at| at[1] > 400.0));
    desk.is_on(Slot::A, "#it", 1.0);
    desk.settle();
    let (now, drawn) = (desk.shown(Slot::A).unwrap(), desk.drawing());
    assert!(drawn.is_around(now) && drawn.ink(before) == 0);
    desk.keep("follows");
    // The page is scrolled under it, and then away.
    desk.js("scrollTo({ top: 200, behavior: 'instant' })");
    desk.until("it is followed", |desk| desk.shown(Slot::A).is_some_and(|at| at[1] < 230.0));
    desk.is_on(Slot::A, "#it", 1.0);
    desk.js("scrollTo({ top: 1500, behavior: 'instant' })");
    desk.until("it is away", |desk| desk.shown(Slot::A).is_none());
    desk.settle();
    assert!(desk.drawing().is_empty() && !desk.is_gone(Slot::A), "nothing is drawn elsewhere instead");
    assert!(desk.points(&refs[0], "Still there"), "and it can be pointed at");
    assert_eq!(desk.js("scrollY"), "1500", "which does not scroll the page");
    desk.js("scrollTo({ top: 0, behavior: 'instant' })");
    desk.until("it is back", |desk| desk.shown(Slot::A).is_some());
    // Hidden, and shown again; then taken out, with one like it beside it.
    for (style, shows) in [("none", false), ("", true)] {
        desk.js(&format!("it.style.display = '{style}'"));
        desk.until("it hides and shows", |desk| desk.shown(Slot::A).is_some() == shows);
    }
    desk.js("it.remove()");
    desk.until("it is gone", |desk| desk.is_gone(Slot::A));
    desk.settle();
    assert!(desk.drawing().is_empty());
    assert!(!desk.points(&refs[0], "Too late"));
    desk.js("document.body.append(Object.assign(twin.cloneNode(true), { id: 'it' }))");
    desk.settle();
    assert!(desk.is_gone(Slot::A), "another one like it is not it");
}

/// Two that are called the same are two, and are told apart by their looks.
fn alike(rig: &mut dyn Picks) {
    let (_server, mut desk) = open(rig, "/alike");
    let one = desk.pick("#one");
    assert!(!shared(&[&one]).contains("Computed"), "nothing to compare it with");
    let two = desk.pick("#two");
    assert_eq!((one.label.as_str(), &one.excerpt.text), (two.label.as_str(), &two.excerpt.text));
    assert_ne!(one.source, two.source);
    let origin = site(&mut desk);
    let part = |slot: &str, styles: [&str; 8]| {
        let names = ["size", "padding", "border", "border-radius", "color", "background", "font-size", "font-weight"];
        let lines: String = names.iter().zip(styles).map(|(name, value)| format!("\n> {name}: {value}")).collect();
        format!("Target {slot} · web · button “Buy now” · {origin}\n> Buy now\nComputed styles:{lines}")
    };
    let color = desk.js("getComputedStyle(one).color");
    let a = part("A", ["160px × 40px", "4px 8px", "1px solid rgb(200, 0, 0)", "4px", &color, "rgb(255, 255, 255)", "14px", "400"]);
    let b = part("B", ["180px × 44px", "8px 16px", "none", "12px", "rgb(255, 255, 255)", "rgb(20, 90, 200)", "16px", "700"]);
    assert_eq!(shared(&[&one, &two]), format!("{a}\n\n{b}"));
    let (text, refs) = desk.give();
    assert!(text.contains(&a) && refs.len() == 2);
    for (reference, words) in refs.iter().zip(["The first", "The second"]) {
        assert!(desk.points(reference, words));
    }
    desk.is_on(Slot::A, "#one", 1.0);
    desk.is_on(Slot::B, "#two", 1.0);
    let drawn = desk.drawing();
    assert!([Slot::A, Slot::B].into_iter().all(|slot| drawn.is_around(desk.shown(slot).unwrap())));
    desk.keep("alike");
    // They change places, in the page and in its order.
    desk.js("[one.style.left, two.style.left] = [two.style.left, one.style.left]");
    desk.js("all.append(one)");
    desk.until("they are followed", |desk| desk.shown(Slot::A).is_some_and(|at| at[0] > 450.0));
    desk.settle();
    desk.is_on(Slot::A, "#one", 1.0);
    desk.is_on(Slot::B, "#two", 1.0);
}

/// Who drives the page is another matter: a pick takes it from nobody, and what
/// is pinned stays when the person takes it over and hands it back.
fn taken_over(rig: &mut dyn Picks) {
    let (_server, mut desk) = open(rig, "/controls");
    desk.driver = Some(5);
    let target = desk.pick("#count");
    assert_eq!(target.origin(), Some(5));
    assert!(desk.rig.web(&["status"], None).contains("claude drives"), "the agent drives on");
    let (_, refs) = desk.give();
    assert!(desk.points(&refs[0], "Look here"));
    desk.rig.by_hand(true);
    desk.driver = None;
    desk.settle();
    desk.is_on(Slot::A, "#count", 1.0);
    assert!(desk.points(&refs[0], "Look again") && !desk.drawing().is_empty());
    assert!(!desk.rig.web(&["status"], None).contains("claude drives"), "pointing gives the page to nobody");
    desk.rig.by_hand(false);
    desk.driver = Some(5);
    desk.settle();
    desk.is_on(Slot::A, "#count", 1.0);
    assert!(desk.points(&refs[0], "And again"));
    assert!(desk.rig.web(&["status"], None).contains("claude drives"));
    assert_eq!(log(&mut desk), "");
}

/// What was pinned ends with its document, however that is left, and is not
/// found again in one that looks the same.
fn leaves(rig: &mut dyn Picks) {
    let (server, mut desk) = open(rig, "/controls");
    // A page that only says that it is left stays.
    desk.pick("#count");
    desk.js("dispatchEvent(new Event('pagehide')) + document.dispatchEvent(new Event('pagehide', { bubbles: true }))");
    desk.moves(900.0, 650.0);
    assert!(!desk.is_gone(Slot::A));
    desk.is_on(Slot::A, "#count", 1.0);
    desk.pilot.remove(Slot::A);
    desk.settle();
    for way in ["reload", "navigate", "back"] {
        let (from, to) = if way == "back" { ("/next", "/controls") } else { ("/controls", if way == "reload" { "/controls" } else { "/next" }) };
        assert_eq!(desk.js("location.pathname"), from, "{way}");
        desk.pick("#count");
        let (_, refs) = desk.give();
        assert!(desk.points(&refs[0], "Here"));
        let said = match way {
            "reload" => desk.rig.web(&["reload"], None),
            "navigate" => desk.rig.web(&["open", &server.url("/next")], None),
            _ => desk.rig.web(&["back"], None),
        };
        assert!(said.starts_with("ok"), "{said}");
        desk.settle();
        assert_eq!(desk.js("location.pathname"), to, "{way}");
        assert!(desk.is_gone(Slot::A) && desk.drawing().is_empty(), "{way}");
        assert!(!desk.points(&refs[0], "Too late"), "{way}");
        // A new request, on what is there now.
        desk.close();
        desk.open();
        desk.settle();
    }
}

/// A page that is left while it is asked answers for nothing.
fn late(rig: &mut dyn Picks) {
    let (server, mut desk) = open(rig, "/controls");
    let (x, y) = desk.middle("#count");
    desk.pick("#link");
    let before = desk.sees.known().unwrap();
    // The question is on its way, and the page is another one when it comes.
    let document = desk.rig.document();
    desk.pilot.remove(Slot::A);
    let question: Question = desk.question(x, y);
    desk.rig.web(&["open", &server.url("/next")], None);
    desk.settle();
    assert_ne!(desk.rig.document(), document);
    let answer = Ok(r#"{"now":{"doc":"x","seq":9,"over":null,"pins":[[1,[[0,0,1,1]]]]},"took":{"pin":1,"role":"button","name":"Old"}}"#.into());
    let now = desk.rig.document();
    assert_eq!(question.answer(answer, &mut desk.sees, now, None), Err(PAGE_LEFT));
    // And a late word of the script in it.
    let after = desk.sees.known();
    assert!(!desk.sees.hear(now, crate::pagescript::pilot::Seen { seq: 99_999, ..before }));
    assert_eq!(desk.sees.known(), after);
    // The new one is there to be picked.
    desk.pick("#count");
}

/// No agent reads or sees anything of it, and nothing waits for it or takes it
/// for a change.
fn unread(rig: &mut dyn Picks) {
    let (_server, mut desk) = open(rig, "/controls");
    let file = |desk: &mut Desk, name: &str| desk.rig.file(name).to_str().unwrap().to_string();
    let load = |file: &str| {
        let mut image = Image::default();
        image.decode(&std::fs::read(file).unwrap()).unwrap();
        image
    };
    let plain = desk.rig.web(&["read"], None);
    let (first, second, changes) = (file(&mut desk, "first.png"), file(&mut desk, "second.png"), file(&mut desk, "changes.png"));
    desk.rig.web(&["shot", &first], None);
    let nodes = desk.js("document.querySelectorAll('*').length + ' ' + document.documentElement.outerHTML.length");
    desk.pick("#count");
    desk.pick("#send");
    let (_, refs) = desk.give();
    assert!(desk.points(&refs[0], "Zebra") && desk.points(&refs[1], "Giraffe"));
    assert!(!desk.drawing().is_empty());
    let body = |said: &str| said.split_once('\n').map(|(_, rest)| rest.to_string());
    let read = desk.rig.web(&["read"], None);
    assert_eq!(body(&read), body(&plain));
    assert!(!read.contains("Zebra") && !read.contains("Claude"));
    assert!(desk.rig.web(&["read", "--changes"], None).starts_with("ok  no changes"));
    let said = desk.rig.web(&["shot", "--changes", &changes], None);
    assert!(said.starts_with("ok  nothing changed since picture"), "{said}");
    desk.rig.web(&["shot", &second], None);
    assert!(load(&first) == load(&second), "the pictures are the same");
    assert_eq!(desk.js("document.querySelectorAll('*').length + ' ' + document.documentElement.outerHTML.length"), nodes);
    // What `nyx web point` draws is in the page, and still is.
    let id = read.split('[').find_map(|m| m.split_once(" Send it]").map(|(id, _)| id.to_string())).expect("a button");
    assert!(desk.rig.web(&["point", &id, "Beside it"], None).starts_with("ok"));
    desk.settle();
    desk.is_on(Slot::A, "#count", 1.0);
    desk.is_on(Slot::B, "#send", 1.0);
    desk.keep("beside-point");
}

/// It is on its element at any zoom and wherever the page is scrolled to.
fn zoomed(rig: &mut dyn Picks) {
    let (_server, mut desk) = open(rig, "/moves");
    for (zoom, down) in [(1.0, 0), (1.5, 0), (1.5, 140), (0.75, 60), (2.0, 160)] {
        let what = format!("zoom {zoom}, {down} down");
        desk.rig.zoom(zoom);
        desk.pass(400);
        desk.js(&format!("scrollTo({{ top: {down}, behavior: 'instant' }})"));
        desk.settle();
        let [x, y, w, h] = desk.at("#it", zoom);
        desk.pick_at(&what, x + w / 2.0, y + h / 2.0);
        desk.moves(PAGE.0 - 10.0, PAGE.1 - 10.0);
        desk.is_on(Slot::A, "#it", zoom);
        assert!(near(desk.shown(Slot::A).unwrap(), [x, y, 160.0 * zoom, 40.0 * zoom], 1.0), "{what}");
        assert!(desk.drawing().is_around([x, y, w, h]), "{what}");
        desk.keep(&format!("zoomed-{zoom}-{down}"));
        desk.pilot.remove(Slot::A);
        desk.settle();
    }
    // In something that scrolls by itself, of which a part shows.
    desk.rig.zoom(1.0);
    desk.pass(400);
    desk.js("scrollTo({ top: 0, behavior: 'instant' })");
    desk.settle();
    desk.pick("#inner");
    desk.js("roll.scrollTop = 70");
    desk.until("a part of it shows", |desk| desk.shown(Slot::A).is_some_and(|at| at[1] < 101.0));
    let ([_, top, ..], shown) = (desk.at("#inner", 1.0), desk.shown(Slot::A).unwrap());
    assert!(top < 99.0 && (shown[1] - 100.0).abs() < 1.0, "it is cut where that ends: {top} {shown:?}");
    desk.js("roll.scrollTop = 300");
    desk.until("it is away", |desk| desk.shown(Slot::A).is_none());
}

/// Where a script cannot look nothing is made up, and what the person selected
/// can be pointed at.
fn barriers(rig: &mut dyn Picks) {
    let (server, mut desk) = open(rig, "/shut");
    desk.pass(500);
    let mut whys = Vec::new();
    for name in ["#far", "#canvas", "#shut"] {
        let (x, y) = desk.middle(name);
        whys.push(desk.refused(x, y));
    }
    assert!(whys[0].contains("another site") && whys[1].contains("drawing") && whys[2].contains("closed"), "{whys:?}");
    // The person selected some of the text: that is there to be pointed at.
    desk.js("getSelection().setBaseAndExtent(text.firstChild, 6, text.firstChild, 27)");
    desk.settle();
    let (x, y) = desk.middle("#far");
    assert!(desk.refused(x, y).contains("click the text you selected"));
    let before = log(&mut desk);
    let [left, top, _, h] = desk.at("#text", 1.0);
    let target = desk.pick_at("the selection", left + 90.0, top + h / 2.0);
    let origin = site(&mut desk);
    assert_eq!(target.label, format!("selected text “words can be selected” · {origin}"));
    assert_eq!(target.excerpt.text, "words can be selected");
    let shown = desk.shown(Slot::A).unwrap();
    assert!(shown[0] > left + 20.0 && shown[2] > 100.0 && shown[2] < 200.0, "{shown:?}");
    desk.keep("selection");
    // It stays, also when nothing is selected any more; and goes with its text.
    assert_eq!((desk.js("String(getSelection())"), log(&mut desk)), ("words can be selected".into(), before));
    desk.js("getSelection().removeAllRanges()");
    desk.settle();
    assert_eq!(desk.shown(Slot::A), Some(shown));
    desk.js("text.firstChild.data = 'Other words that are here in their place now.'");
    desk.until("its text is gone", |desk| desk.is_gone(Slot::A));
    desk.close();
    // A page that is no page.
    let open = server.url("/paper");
    desk.rig.go(&open);
    desk.pass(2500);
    desk.open();
    let why = desk.refused(400.0, 200.0);
    assert!(why.contains("PDF"), "{why}");
}

/// An agent that was given it points back, and that is all it can do.
fn answers(rig: &mut dyn Picks) {
    let (server, mut desk) = open(rig, "/controls");
    desk.pick("#send");
    let (text, refs) = desk.give();
    assert!(text.contains(&format!("run nyx pilot point {} ", refs[0].as_str())), "{text}");
    assert!(desk.view().ghosts.is_empty());
    let before = desk.drawing().ink([0.0, 0.0, PAGE.0, PAGE.1]);
    assert!(desk.points(&refs[0], "Press this one"));
    let view = desk.view();
    assert_eq!((view.ghosts.len(), view.ghosts[0].words.as_str()), (1, "Press this one"));
    desk.is_on(Slot::A, "#send", 1.0);
    assert!(desk.drawing().ink([0.0, 0.0, PAGE.0, PAGE.1]) > before + 1000, "its words and the arrow");
    desk.keep("answers");
    assert_eq!((log(&mut desk), desk.js("scrollY"), server.times("POST", "/next")), (String::new(), "0".into(), 0));
    // The page has the mouse while the mark is there.
    let (x, y) = desk.middle("#count");
    desk.press(x, y);
    assert_eq!(desk.js("n.textContent"), "1");
    assert_eq!(desk.view().ghosts.len(), 1);
}
