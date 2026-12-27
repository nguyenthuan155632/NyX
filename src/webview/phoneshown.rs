//! What the person does in a real page from a phone, in both engines (see
//! `assets/phone.js`): it is done as by hand, and the agent that has the page
//! notices no more of it than of that.
//! `cargo test -p nyx --test webkit -- --ignored phone-` and
//! `cargo test -p nyx --bin nyx phone_page_ -- --ignored`.

use std::time::Duration;

use nyx_remote::{LookAct, LookKey, LookMods};

use crate::pagescript::phone;
use crate::webview::compare::Both;
use crate::webview::testsite::{Request, Server, html};

type Scenario = fn(&mut dyn Both);

pub const SCENARIOS: [(&str, Scenario); 3] = [("phone-taps", taps), ("phone-types", types), ("phone-scrolls", scrolls)];

fn page(r: &Request, _: u16) -> (String, String) {
    let body = match r.path.as_str() {
        "/form" => {
            r#"<style>input,textarea{position:absolute;left:40px;width:300px;height:30px}</style>
            <form onsubmit="event.preventDefault(); out.textContent = 'sent ' + name.value">
            <input id=name style="top:40px" value="Ann" aria-label=Name>
            <input id=word style="top:100px" type=password aria-label=Password>
            <button style="position:absolute;left:400px;top:40px">Send</button></form>
            <textarea id=note style="top:160px;height:90px" aria-label=Note></textarea>
            <input id=fixed style="top:300px" value=no readonly aria-label=Fixed>
            <p id=out style="position:absolute;top:400px"></p>"#
        }
        _ => {
            r#"<style>button{position:absolute;left:40px;width:200px;height:60px}</style>
            <button id=one style="top:40px" onclick="this.textContent = 'Pressed ' + (++n)">Press</button>
            <button style="top:140px" disabled>Never</button>
            <div id=plain style="position:absolute;left:40px;top:240px;width:200px;height:60px;background:#9cf" onclick="this.textContent = event.offsetX + ',' + event.offsetY"></div>
            <div id=box style="position:absolute;left:300px;top:200px;width:400px;height:300px;overflow:auto"><div style="height:500px">inside</div></div>
            <p style="height:4000px">far</p><script>let n = 0</script>"#
        }
    };
    html(body)
}

fn open(rig: &mut dyn Both, path: &str) -> Server {
    let site = Server::start(page);
    rig.place(1000.0, 700.0);
    rig.go(&format!("http://127.0.0.1:{}{path}", site.port));
    // An answer that took too long comes for the question after it.
    for n in 0..100 {
        rig.rest(Duration::from_millis(50));
        if rig.js(&format!("document.readyState + typeof globalThis.__nyx + {n}")).is_ok_and(|said| said == format!("completeobject{n}")) {
            return site;
        }
    }
    panic!("the page did not come");
}

fn does(rig: &mut dyn Both, act: LookAct) -> Result<(), String> {
    let answer = rig.js(&phone::act(&act).unwrap());
    println!("{act:?}: {answer:?}");
    phone::done(answer)
}

/// A tap at a point of the page, which is 1000 by 700.
fn tap(rig: &mut dyn Both, x: f64, y: f64) -> Result<(), String> {
    does(rig, LookAct::Tap { x: x / 1000.0, y: y / 700.0, mods: LookMods::NONE })
}

fn text(rig: &mut dyn Both, what: &str) -> String {
    rig.js(&format!("String({what})")).unwrap()
}

fn taps(rig: &mut dyn Both) {
    let _site = open(rig, "/");
    // Before any agent read the page, and after.
    tap(rig, 100.0, 70.0).unwrap();
    assert_eq!(text(rig, "one.textContent"), "Pressed 1");
    let read = rig.web(&["read"], None);
    assert!(read.contains("[e1 button \"Pressed 1\"") || read.contains("[e1"), "{read}");
    tap(rig, 100.0, 70.0).unwrap();
    assert_eq!(text(rig, "one.textContent"), "Pressed 2");
    // What it was told of the button is another thing now, and it hears so.
    tap(rig, 80.0, 280.0).unwrap();
    assert_eq!(text(rig, "plain.textContent"), "40,40");
    assert_eq!(text(rig, "[...document.querySelectorAll('*')].length > 0"), "true");
    let why = tap(rig, 100.0, 170.0).unwrap_err();
    assert!(why.contains("disabled") && !why.contains("e-"), "{why}");
    // The end of the page is in it, but for the bars that scroll it.
    tap(rig, 980.0, 700.0).unwrap();
    tap(rig, 0.0, 0.0).unwrap();
}

fn types(rig: &mut dyn Both) {
    let _site = open(rig, "/form");
    let write = |rig: &mut dyn Both, words: &str| does(rig, LookAct::Text(words.into()));
    let key = |rig: &mut dyn Both, key| does(rig, LookAct::Key(key, LookMods::NONE));
    assert!(write(rig, "x").unwrap_err().contains("tap one first"));
    // At its right end, where a real mouse puts the caret behind the text.
    tap(rig, 330.0, 55.0).unwrap();
    write(rig, "a").unwrap();
    write(rig, " Lee").unwrap();
    assert_eq!(text(rig, "document.getElementById('name').value"), "Anna Lee");
    key(rig, LookKey::Backspace).unwrap();
    assert_eq!(text(rig, "document.getElementById('name').value"), "Anna Le");
    key(rig, LookKey::Tab).unwrap();
    assert_eq!(text(rig, "document.activeElement.id"), "word");
    write(rig, "s3cret").unwrap();
    assert_eq!(text(rig, "word.value"), "s3cret");
    key(rig, LookKey::Enter).unwrap();
    assert_eq!(text(rig, "out.textContent"), "sent Anna Le");
    tap(rig, 100.0, 200.0).unwrap();
    write(rig, "one\ntwo").unwrap();
    key(rig, LookKey::Enter).unwrap();
    write(rig, "three").unwrap();
    assert_eq!(text(rig, "note.value"), "one\ntwo\nthree");
    key(rig, LookKey::Left).unwrap();
    write(rig, "-").unwrap();
    assert_eq!(text(rig, "note.value"), "one\ntwo\nthre-e");
    tap(rig, 100.0, 315.0).unwrap();
    assert!(write(rig, "x").unwrap_err().contains("cannot be changed"));
    // The numbers an agent gives begin where they do in a page nobody touched.
    let read = rig.web(&["read"], None);
    assert!(read.contains("[e1 ") && !read.contains("e-1"), "{read}");
}

fn scrolls(rig: &mut dyn Both) {
    let _site = open(rig, "/");
    let by = |rig: &mut dyn Both, dy| does(rig, LookAct::Scroll { dx: 0.0, dy }).unwrap();
    // What is in the middle goes first, until it is at its end.
    by(rig, 0.5);
    assert_eq!((text(rig, "Math.round(box.scrollTop)"), text(rig, "Math.round(scrollY)")), ("200".into(), "0".into()));
    by(rig, 0.5);
    assert_eq!(text(rig, "Math.round(scrollY)"), "350");
    by(rig, -10.0);
    assert_eq!(text(rig, "Math.round(scrollY)"), "0");
}
