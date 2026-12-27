//! More of the same: several panes of one Chrome, the windows their pages
//! open, frames, fields that do not tell their selection, and addresses of
//! other programs.

use super::*;
use crate::webpictures::{Cover, Wait};
use nyx_sight::Moved;

/// A frame with a field, a list and its own notes of what it is told, which it
/// also sends up. Its script looks for NyX's.
const PART: &str = r#"<style>body{margin:0}*{font:14px monospace}</style>
    <input id=f value="word" style="position:absolute;left:10px;top:10px;width:180px;height:20px;padding:0;border:0">
    <select id=s style="position:absolute;left:10px;top:50px;width:100px;height:20px"><option>one<option>two<option>three</select>
    <a href="mailto:a@example.invalid" id=m style="position:absolute;left:10px;top:90px;cursor:crosshair">mail</a><script>
    const say = (what) => top.postMessage(NAME + ' ' + what, '*');
    f.oninput = () => say('field ' + f.value);
    s.onchange = () => say('list ' + s.value);
    addEventListener('paste', (e) => say('pasted ' + e.clipboardData.getData('text/plain')));
    addEventListener('copy', () => say('copies'));
    setTimeout(() => say('sees ' + typeof __nyxView + ' ' + typeof __nyxTells + ' ' + typeof __nyx), 50);
    </script>"#;

pub fn answer(path: &str, port: u16) -> Option<(String, String)> {
    let part = |name: &str| html(&PART.replace("NAME", &format!("'{name}'")));
    let mail = "mailto:a@example.invalid";
    Some(match path {
        "/fields" => html(r#"<style>input{display:block}</style><input id=email type=email value="a@b.test"><input id=number type=number value=12><input id=text value=words><input id=secret type=password value=hidden><input id=fixed value=fixed readonly>"#),
        // A name cut in the middle of a letter of two parts.
        "/names" => html(&format!("<select id=s style='position:absolute;left:10px;top:10px;width:200px;height:20px'><option>{}😀 end<option>two</select>", "a".repeat(199))),
        "/ad" => html("<script>const i = new Image(); i.onload = i.onerror = () => document.title = 'asked'; i.src = 'http://ad.doubleclick.net/ad.png'</script>"),
        "/ads" => html("<iframe src='http://other.test/ad'></iframe>"),
        "/part-same" => part("same"),
        "/part-deep" => part("deep"),
        // The other site, with a frame of the first in it.
        "/part-other" => {
            let (head, body) = part("other");
            (head, format!(r#"{body}<iframe src="http://127.0.0.1:{port}/part-deep" style="position:absolute;left:20px;top:120px;width:300px;height:120px;border:2px solid"></iframe>"#))
        }
        "/deep" => html(&format!(
            r#"<style>body{{margin:0}}iframe{{position:absolute;border:3px solid;width:400px}}</style><input id=own style="position:absolute;left:500px;top:10px"><pre id=log style="position:absolute;left:500px;top:40px"></pre>
            <iframe id=a src="/part-same" style="left:50px;top:20px;height:140px"></iframe>
            <iframe id=b src="http://localhost:{port}/part-other" style="left:50px;top:200px;height:300px"></iframe>
            <script>addEventListener('message', (e) => log.textContent += e.data + '\n'); addEventListener('paste', (e) => log.textContent += 'top pasted\n')</script>"#
        )),
        "/opens" => html(&format!(
            r#"<button onclick="for (let i = 0; i < 1; i++) window.open('/second?' + i)">one</button>
            <button onclick="const w = window.open('/second?gone'); w.close()">gone at once</button>
            <button onclick="setTimeout(() => {{ const w = window.open(window.URL.createObjectURL(new Blob(['made']))); document.title = 'blocked ' + (w === null) }}, 0)">by a script</button>
            <iframe src="http://localhost:{port}/links" width=600 height=400></iframe>
            <script>if (location.search) for (let i = 0; i < 3; i++) window.open('/second?blocked' + i)</script>"#
        )),
        // Each way to an address of another program that needs no link.
        "/mail-src" => html(&format!("<iframe src='{mail}'></iframe>")),
        "/mail-script" => html(&format!("<script>setTimeout(() => location.href = '{mail}', 100)</script>")),
        "/mail-frame" => html(&format!("<iframe src='http://localhost:{port}/mail-script'></iframe>")),
        "/mail-click" => html(&format!("<body style='height:90vh'><script>onpointerdown = () => {{ location.href = '{mail}' }}; onclick = () => {{ window.open('{mail}'); const w = window.open('about:blank'); setTimeout(() => w.location = '{mail}', 30) }}</script>")),
        "/mail-press" => html(&format!("<iframe style='width:400px;height:400px' src='http://localhost:{port}/mail-top'></iframe>")),
        "/mail-top" => html(&format!("<body style='height:90vh'><input autofocus><script>onpointerdown = () => {{ top.location.href = '{mail}' }}; onkeydown = () => {{ for (let i = 0; i < 20; i++) setTimeout(() => top.location.href = '{mail}?' + i, i) }}</script>")),
        _ => return None,
    })
}

impl Rig {
    fn press(&mut self, x: f64, y: f64, clicks: u32) {
        self.send(Msg::Input(Input::Move { x, y, held: Button::None, mods: Mods::default() }));
        for clicks in 1..=clicks {
            self.send(Msg::Input(Input::Press { x, y, button: Button::Left, clicks, mods: Mods::default() }));
            self.send(Msg::Input(Input::Release { x, y, button: Button::Left, clicks, mods: Mods::default() }));
        }
        self.pass(250);
    }

    fn copies(&mut self, cut: bool) -> Option<String> {
        self.copied.clear();
        self.send(Msg::Copy { cut });
        self.until(Duration::from_millis(1200), |rig| rig.copied.pop())
    }

    fn pastes(&mut self, text: &str) {
        self.send(Msg::Paste(text.into()));
        self.pass(400);
    }

    /// The notes of `/deep`, from now on.
    fn notes(&mut self) -> String {
        self.eval("(() => { const all = log.textContent; log.textContent = ''; return all; })()")
    }
}

/// Another pane of the same Chrome.
fn beside(rig: &Rig) -> Rig {
    beside_in(rig, None)
}

/// The same, with its page in `context`.
pub(super) fn beside_in(rig: &Rig, context: Option<Arc<Context>>) -> Rig {
    let mut other = Rig::within(Folder::new(), rig.engine.clone(), context);
    other.guest = true;
    other
}

/// How many pages Chrome has, but for its own and those of nobody.
fn pages(rig: &Rig) -> usize {
    let all = rig.engine.connection().unwrap().call(None, "Target.getTargets", json!({}), Duration::from_secs(5)).unwrap();
    all["targetInfos"].as_array().unwrap().iter().filter(|t| t["type"] == "page" && t["url"] != "about:blank").count()
}

#[test]
#[ignore = "needs a browser"]
fn a_new_pane_is_no_window_of_the_page_that_opened_one_last() {
    let server = Server::start(site);
    let mut one = Rig::new();
    one.web(&["open", &server.url("/links")]);
    starts(&one.click("new window"), "ok");
    one.web(&["open", &server.url("/links")]);
    let mut two = beside(&one);
    starts(&two.web(&["open", &server.url("/home")]), "ok");
    has(&two.web(&["read"]), "Please sign in");
    one.pass(3300);
    assert_eq!(one.eval("location.pathname"), "/links", "it got no window");
    assert!(!one.web(&["status"]).contains("empty window"));
    has(&two.web(&["read"]), "Please sign in");
}

#[test]
#[ignore = "needs a browser"]
fn panes_and_windows_that_open_at_once_do_not_get_mixed_up() {
    let server = Server::start(site);
    let mut one = Rig::new();
    one.web(&["open", &server.url("/opens")]);
    for round in 0..4 {
        one.web(&["open", &server.url("/opens")]);
        let at = one.reference("one");
        let mut new = [beside(&one), beside(&one), beside(&one)];
        // All at once: three panes begin, and a window opens.
        for rig in &new {
            rig.send(Msg::Load { url: server.url("/home"), made: false });
        }
        starts(&one.web(&["click", &at]), "ok");
        one.pass(300);
        assert_eq!(one.eval("location.href.split('/').pop()"), "second?0", "round {round}");
        for rig in &mut new {
            assert_eq!(rig.until(Duration::from_secs(5), |rig| (lock(&rig.tab.state).shown.ends_with("/home")).then_some(())), Some(()), "round {round}");
            assert_eq!(rig.eval("location.pathname"), "/home");
        }
        assert_eq!(pages(&one), 4);
        drop(new);
        one.pass(200);
    }
}

#[test]
#[ignore = "needs a browser"]
fn a_window_goes_where_it_was_to_go_whatever_was_blocked_before() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    // Three that Chrome blocked, and one it opens.
    rig.web(&["open", &server.url("/opens?blocks")]);
    rig.pass(300);
    starts(&rig.click("one"), "ok");
    rig.pass(300);
    assert_eq!(rig.eval("location.href.split('/').pop()"), "second?0");
    // One that a script made, blocked: the next is not taken for it.
    rig.web(&["open", &server.url("/opens")]);
    rig.eval("document.querySelectorAll('button')[2].click(); ''");
    rig.pass(300);
    assert_eq!(rig.eval("document.title"), "blocked true");
    starts(&rig.click("one"), "ok");
    rig.pass(300);
    assert_eq!(rig.eval("location.href.split('/').pop()"), "second?0");
    assert_eq!(pages(&rig), 1);
}

#[test]
#[ignore = "needs a browser"]
fn a_window_closed_at_once_or_of_a_frame_is_dealt_with_too() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/opens")]);
    rig.click("gone at once");
    rig.pass(3400);
    let said = rig.web(&["status"]);
    assert!(!said.contains("empty window"), "{said}");
    assert_eq!(pages(&rig), 1);
    rig.web(&["open", &server.url("/opens")]);
    starts(&rig.click("one"), "ok");
    // The "new window" of the frame of another site.
    rig.web(&["open", &server.url("/opens")]);
    rig.pass(400);
    let at = rig.eval("(({ x, y }) => `${x},${y}`)(document.querySelector('iframe').getBoundingClientRect())");
    let (x, y) = at.split_once(',').map(|(x, y)| (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())).unwrap();
    let effects = rig.page.take_over(Instant::now());
    rig.effects(effects);
    let mut opened = None;
    // The links are on lines of their own; the last line has the windows.
    for (dx, dy) in [(40.0, 118.0), (430.0, 118.0), (60.0, 140.0), (60.0, 118.0), (330.0, 118.0)] {
        for down in [true, false] {
            let (x, y, button, clicks, mods) = (x + dx, y + dy, Button::Left, 1, Mods::default());
            rig.send(Msg::Input(if down { Input::Press { x, y, button, clicks, mods } } else { Input::Release { x, y, button, clicks, mods } }));
        }
        let by = Instant::now() + Duration::from_millis(500);
        while Instant::now() < by && opened.is_none() {
            if let Ok(Told::Event(Event::NewTab { url, .. })) = rig.told.recv_timeout(Duration::from_millis(20)) {
                opened = Some(url);
            }
        }
        if opened.is_some() {
            break;
        }
    }
    assert_eq!(opened, Some(format!("http://localhost:{}/second", server.port)));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(pages(&rig), 1);
}

#[test]
#[ignore = "needs a browser"]
fn a_page_that_is_closed_can_be_loaded_again() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/second")]);
    let all = rig.engine.connection().unwrap().call(None, "Target.getTargets", json!({}), Duration::from_secs(5)).unwrap();
    let target = all["targetInfos"].as_array().unwrap().iter().find(|t| t["url"].as_str().unwrap().ends_with("/second")).unwrap()["targetId"].clone();
    rig.engine.connection().unwrap().call(None, "Target.closeTarget", json!({"targetId": target}), Duration::from_secs(5)).unwrap();
    rig.pass(500);
    assert!(*lock(&rig.tab.dead));
    starts(&rig.web(&["reload"]), "ok");
    has(&rig.web(&["read"]), "The second page");
}

#[test]
#[ignore = "needs a browser"]
fn fields_that_do_not_tell_their_selection_are_cut_and_pasted_in_too() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/fields")]);
    let mut had = Vec::new();
    for (id, more) in [("text", "more"), ("email", "c@d.test"), ("number", "34"), ("secret", "new"), ("fixed", "x")] {
        rig.eval(&format!("{id}.focus(); {id}.select(); ''"));
        let copied = rig.copies(false);
        let cut = rig.copies(true);
        let left = rig.eval(&format!("{id}.value"));
        rig.pastes(more);
        had.push((id, copied, cut, left, rig.eval(&format!("{id}.value"))));
    }
    let row = |id, had: Option<&str>, left: &str, now: &str| (id, had.map(String::from), had.map(String::from), left.to_string(), now.to_string());
    assert_eq!(
        had,
        [
            row("text", Some("words"), "", "more"),
            row("email", Some("a@b.test"), "", "c@d.test"),
            row("number", Some("12"), "", "34"),
            // What a password field has never goes out.
            row("secret", None, "hidden", "new"),
            row("fixed", Some("fixed"), "fixed", "fixed"),
        ]
    );
}

/// Where the frames of `/deep` begin, with the name each has.
const FRAMES: [(&str, f64, f64); 3] = [("same", 53.0, 23.0), ("other", 53.0, 203.0), ("deep", 75.0, 325.0)];

#[test]
#[ignore = "needs a browser"]
fn frames_of_any_site_copy_cut_and_paste_and_the_others_hear_nothing() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/deep")]);
    rig.pass(600);
    let said = rig.notes();
    for (name, ..) in FRAMES {
        has(&said, &format!("{name} sees undefined undefined undefined"));
    }
    for (name, x, y) in FRAMES {
        rig.carets.clear();
        rig.press(x + 40.0, y + 20.0, 3);
        assert_eq!(rig.copies(false).as_deref(), Some("word"), "{name}");
        assert_eq!(rig.copies(true).as_deref(), Some("word"), "{name}");
        rig.pastes("dán vào");
        let said = rig.notes();
        assert_eq!(said, format!("{name} copies\n{name} field \n{name} pasted dán vào\n{name} field dán vào\n"));
        assert_eq!(rig.carets.last(), Some(&[x + 10.0, y + 10.0, 180.0, 20.0]), "{name}: where an input method writes");
    }
    // Back in the page's own field.
    rig.press(520.0, 20.0, 1);
    rig.pastes("own");
    assert_eq!(rig.notes(), "top pasted\n");
    assert_eq!(rig.eval("own.value"), "own");
}

#[test]
#[ignore = "needs a browser"]
fn lists_and_shapes_of_frames_are_where_they_are_seen() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/deep")]);
    rig.pass(600);
    rig.notes();
    for zoom in [1.0, 2.0] {
        rig.send(Msg::Zoom(zoom));
        rig.pass(400);
        for (name, x, y) in FRAMES {
            if zoom > 1.0 && name == "deep" {
                continue;
            }
            rig.lists.clear();
            rig.press((x + 30.0) * zoom, (y + 60.0) * zoom, 1);
            let list = rig.until(Duration::from_secs(1), |rig| rig.lists.pop()).unwrap_or_else(|| panic!("no list of {name}"));
            assert_eq!((list.at, list.rows.len()), ([(x + 10.0) * zoom, (y + 70.0) * zoom], 3), "{name}");
            rig.send(Msg::Choose(if zoom > 1.0 { 2 } else { 1 }));
            rig.pass(250);
            assert_eq!(rig.notes(), format!("{name} list {}\n", if zoom > 1.0 { "three" } else { "two" }));
        }
    }
    rig.send(Msg::Zoom(1.0));
    rig.pass(300);
    // In, out and in again: the shape is told each time.
    for (name, x, y) in FRAMES {
        for _ in 0..2 {
            for (x, y, shape) in [(x + 20.0, y + 98.0, "crosshair"), (520.0, 20.0, "text")] {
                rig.shapes.clear();
                for step in 0..3 {
                    rig.send(Msg::Input(Input::Move { x: x + f64::from(step), y, held: Button::None, mods: Mods::default() }));
                    rig.pass(60);
                }
                assert_eq!(rig.shapes.last().map(String::as_str), Some(shape), "{name}");
            }
        }
    }
}

#[test]
#[ignore = "needs a browser"]
fn a_wait_for_a_change_begins_at_once_on_a_page_that_is_seen_and_still() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/where")]);
    rig.tab.live.visible(true);
    rig.pass(1500);
    for round in 0..4 {
        rig.pass(130);
        rig.tab.live.watch(Some((77, Wait { from: None, width: 1000.0, cover: Cover::default() })));
        std::thread::sleep(Duration::from_millis(100));
        rig.send(Msg::Eval { tag: 1, script: format!("box.style.background = 'rgb(0, {}, 200)'; ''", 60 * round), gesture: false });
        let by = Instant::now() + Duration::from_secs(3);
        let mut moved = None;
        while Instant::now() < by && moved.is_none() {
            if let Ok(Told::Event(Event::Moved { tag: 77, moved: what, .. })) = rig.told.recv_timeout(Duration::from_millis(20)) {
                moved = Some(what);
            }
        }
        let moved: Moved = moved.unwrap_or_else(|| panic!("round {round}: nothing was told of the change"));
        assert!(!moved.parts.is_empty(), "round {round}");
    }
}

/// A page that is only waited for is looked at 8 times a second, and at the full
/// pace for as long as it is seen, also when that begins or ends in the middle
/// of a wait. What it comes to rest in is told all the same.
#[test]
#[ignore = "needs a browser"]
fn a_page_that_is_not_seen_is_looked_at_seldom_and_loses_no_change() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/where")]);
    // Something small turns all the time.
    rig.eval("field.remove(); const ring = document.body.appendChild(document.createElement('div')); ring.style = 'position:absolute;left:20px;top:20px;width:24px;height:24px;border:3px solid #ddd;border-top-color:#000;border-radius:50%'; let turn = 0; setInterval(() => ring.style.transform = `rotate(${turn += 17}deg)`, 30); ''");
    assert_eq!(rig.tab.live.stats().came, 0, "nobody looks");
    let came = |rig: &mut Rig, time: u64| {
        let before = rig.tab.live.stats().came;
        rig.pass(time);
        rig.tab.live.stats().came - before
    };
    for round in 0..3 {
        rig.tab.live.watch(Some((77, Wait { from: None, width: 1000.0, cover: Cover::default() })));
        rig.pass(700);
        let seldom = came(&mut rig, 1500);
        assert!((8..=15).contains(&seldom), "round {round}: {seldom}");
        rig.tab.live.visible(true);
        let often = came(&mut rig, 500);
        assert!(often >= 10, "round {round}: {often} once it is seen");
        rig.tab.live.visible(false);
        rig.pass(150);
        let seldom = came(&mut rig, 1500);
        assert!((8..=15).contains(&seldom), "round {round}: {seldom} once it is hidden");

        // It changes at every drawing for a while, and stops anywhere.
        while rig.told.try_recv().is_ok() {}
        let blue = 90 + 50 * round as u8;
        let script = format!("{{ const end = performance.now() + 200 + {round} * 37; (function f() {{ const on = performance.now() < end; box.style.background = on ? `rgb(${{Math.random() * 255}}, 200, 0)` : 'rgb(0, 0, {blue})'; if (on) requestAnimationFrame(f); }})(); }} ''");
        rig.send(Msg::Eval { tag: 1, script, gesture: false });
        let by = Instant::now() + Duration::from_secs(4);
        let mut moved = None;
        while Instant::now() < by && moved.is_none() {
            if let Ok(Told::Event(Event::Moved { tag: 77, moved: what, .. })) = rig.told.recv_timeout(Duration::from_millis(20)) {
                moved = Some(what);
            }
        }
        let moved: Moved = moved.unwrap_or_else(|| panic!("round {round}: nothing was told of the change"));
        let at = (220 * moved.known.width as usize + 330) * 3;
        let dot = &moved.known.rgb[at..at + 3];
        assert!(dot[0] < 12 && dot[1] < 12 && dot[2].abs_diff(blue) < 12, "round {round}: {dot:?}, not {blue}");
    }
}

#[test]
#[ignore = "needs a browser"]
fn a_list_with_a_name_cut_short_is_shown() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/names")]);
    rig.press(50.0, 20.0, 1);
    let list = rig.until(Duration::from_secs(1), |rig| rig.lists.pop()).expect("a list");
    assert_eq!((list.rows[0].name.chars().count(), list.rows[1].name.as_str()), (200, "two"));
}

#[test]
#[ignore = "needs a browser"]
fn ads_do_not_load_in_a_frame_of_another_site_either() {
    let server = Server::start(site);
    let folder = Folder::new();
    let mut engine = Engine::new(folder.0.join("chrome"));
    // Every host is the server here: nothing goes out.
    let chrome = nyx_sight::find_browser().unwrap();
    engine.program = Some(program(&folder, &format!("exec '{}' '--host-resolver-rules=MAP * 127.0.0.1:{}' \"$@\"", chrome.display(), server.port)));
    let mut rig = Rig::with(folder, engine);
    for (on, times) in [(false, 1), (true, 1)] {
        rig.send(Msg::Ads(on));
        rig.web(&["open", &server.url(if on { "/ads?again" } else { "/ads" })]);
        rig.pass(700);
        assert_eq!(server.times("GET", "/ad.png"), times, "ads blocked: {on}");
    }
}

fn program(folder: &Folder, does: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let program = folder.0.join("program");
    std::fs::write(&program, format!("#!/bin/sh\n{does}\n")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    program
}

/// A Chrome that can start no program: the system refuses it.
fn alone(folder: &Folder) -> PathBuf {
    let chrome = nyx_sight::find_browser().unwrap();
    let rules = r#"(version 1)(allow default)(deny lsopen)(deny appleevent-send)(deny mach-lookup (global-name "com.apple.lsd.open"))"#;
    program(folder, &format!("exec /usr/bin/sandbox-exec -p '{rules}' '{}' --no-sandbox \"$@\"", chrome.display()))
}

/// How often Chrome handed an address to another program.
fn handed(rig: &Rig) -> u64 {
    let told = rig.engine.connection().unwrap().call(None, "Browser.getHistograms", json!({"query": "ExternalProtocol.BlockState"}), Duration::from_secs(5)).unwrap();
    let of = |h: &Value| h["buckets"].as_array().unwrap().iter().filter(|b| b["low"] == 1).map(|b| b["count"].as_u64().unwrap()).sum::<u64>();
    told["histograms"].as_array().unwrap().iter().map(of).sum()
}

#[test]
#[ignore = "needs a browser"]
fn no_page_opens_mail_or_another_program() {
    [None, Some(Arc::default())].into_iter().for_each(opens_no_program);
}

fn opens_no_program(context: Option<Arc<Context>>) {
    let server = Server::start(site);
    let folder = Folder::new();
    let mut engine = Engine::new(folder.0.join("chrome"));
    engine.program = Some(alone(&folder));
    let mut rig = Rig::within(folder, engine, context);
    let mut counts = Vec::new();
    for path in ["/mail-src", "/mail-script", "/mail-frame", "/mail-click", "/mail-press"] {
        rig.send(Msg::Load { url: server.url(path), made: false });
        rig.pass_all(900);
        for _ in 0..3 {
            for down in [true, false] {
                let (x, y, button, clicks, mods) = (100.0, 100.0, Button::Left, 1, Mods::default());
                rig.send(Msg::Input(if down { Input::Press { x, y, button, clicks, mods } } else { Input::Release { x, y, button, clicks, mods } }));
            }
            rig.pass_all(200);
            let key = KeyPress { key: "a".into(), code: "KeyA", number: 65, text: "a".into(), ..KeyPress::default() };
            rig.send(Msg::Input(Input::Key(key.clone())));
            rig.send(Msg::Input(Input::KeyUp(key)));
            rig.pass_all(200);
        }
        counts.push((path, handed(&rig)));
    }
    assert!(counts.iter().all(|(_, n)| *n == 0), "handed to another program so far: {counts:?}");
}

impl Rig {
    /// Lets what comes go by, whatever it is.
    fn pass_all(&mut self, ms: u64) {
        let by = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < by {
            let _ = self.told.recv_timeout(Duration::from_millis(20));
        }
    }
}

/// How many pages Chrome has, all counted.
fn all_pages(rig: &Rig) -> usize {
    let all = rig.engine.connection().unwrap().call(None, "Target.getTargets", json!({}), Duration::from_secs(5)).unwrap();
    all["targetInfos"].as_array().unwrap().iter().filter(|t| t["type"] == "page").count()
}

/// Chrome's name for the page at `path`.
pub(super) fn target(rig: &Rig, path: &str) -> String {
    let all = rig.engine.connection().unwrap().call(None, "Target.getTargets", json!({}), Duration::from_secs(5)).unwrap();
    let found = all["targetInfos"].as_array().unwrap().iter().find(|t| t["type"] == "page" && t["url"].as_str().unwrap().ends_with(path)).unwrap_or_else(|| panic!("no {path} in {all}"));
    found["targetId"].as_str().unwrap().into()
}

fn closes(rig: &Rig, target: &str) {
    rig.engine.connection().unwrap().call(None, "Target.closeTarget", json!({"targetId": target}), Duration::from_secs(5)).unwrap();
}

#[test]
#[ignore = "needs a browser"]
fn the_windows_of_a_page_go_with_it() {
    let server = Server::start(site);
    let mut one = Rig::new();
    one.web(&["open", &server.url("/home")]);
    let before = all_pages(&one);
    for (closed, context) in [(false, None), (true, None), (false, Some(Arc::default())), (true, Some(Arc::default()))] {
        let mut two = beside_in(&one, context);
        two.web(&["open", &server.url("/links")]);
        // It does not say where it goes, and is waited for.
        two.click("empty window");
        assert_eq!(all_pages(&one), before + 2, "a page and its window");
        if closed {
            closes(&one, &target(&one, "/links"));
            two.pass(300);
        } else {
            drop(two);
            one.pass(300);
        }
        assert_eq!(all_pages(&one), before, "{closed}");
    }
    // One that is told of when the page is gone already.
    let mut two = beside(&one);
    two.web(&["open", &server.url("/second")]);
    let three = beside(&one);
    three.send(Msg::Window { of: "gone".into(), target: target(&one, "/second"), session: "none".into(), url: String::new() });
    one.pass(300);
    assert_eq!(all_pages(&one), before);
}

#[test]
#[ignore = "needs a browser"]
fn a_download_nobody_waits_for_leaves_no_file() {
    let server = Server::start(site);
    let mut one = Rig::new();
    one.web(&["open", &server.url("/home")]);
    let left = |rig: &Rig| std::fs::read_dir(rig.folder.0.join("chrome/downloads")).unwrap().count();
    for (closed, context) in [(false, None), (true, None), (false, Some(Arc::default())), (true, Some(Arc::default()))] {
        let mut two = beside_in(&one, context);
        two.web(&["open", &server.url("/files")]);
        two.send(Msg::Eval { tag: 1, script: "document.querySelector('a').click(); ''".into(), gesture: true });
        // The person is asked where it goes, and does not say.
        let asked = std::iter::from_fn(|| two.told.recv_timeout(Duration::from_secs(5)).ok()).any(|told| matches!(told, Told::Event(Event::DownloadAsked { .. })));
        assert!(asked);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(left(&one), 1);
        if closed {
            closes(&one, &target(&one, "/files"));
        } else {
            two.send(Msg::End);
        }
        {
            let why = std::iter::from_fn(|| two.told.recv_timeout(Duration::from_secs(5)).ok()).find_map(|told| if let Told::Event(Event::DownloadFailed { why, .. }) = told { Some(why) } else { None });
            assert_eq!(why.as_deref(), Some(FROM_GONE));
        }
        one.pass(300);
        assert_eq!(left(&one), 0, "{closed}");
    }
}

#[test]
#[ignore = "needs a browser"]
fn what_a_frame_that_is_gone_asked_for_is_waited_for_no_more() {
    let server = Server::start(|r, port| match r.path.as_str() {
        "/" => html(&format!("<iframe src='http://localhost:{port}/asks'></iframe><button onclick=\"document.querySelector('iframe').remove()\">Away</button>")),
        "/asks" => html("<script>fetch('/slow')</script>"),
        _ => {
            std::thread::sleep(Duration::from_secs(6));
            html("late")
        }
    });
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/")]);
    rig.until(Duration::from_secs(5), |_| (server.times("GET", "/slow") > 0).then_some(())).unwrap();
    let open = |rig: &Rig| lock(&rig.tab.state).fetching.loads.iter().filter(|l| l.ended.is_none()).count();
    assert_eq!(open(&rig), 1);
    rig.click("Away");
    rig.pass(300);
    assert_eq!(open(&rig), 0);
}

#[test]
#[ignore = "needs a browser"]
fn a_link_clicked_with_the_command_key_or_the_middle_button_opens_behind() {
    let server = Server::start(|r, port| match r.path.as_str() {
        "/" => html(&format!(
            "<style>body{{margin:0}}a,iframe{{position:absolute;left:0;width:200px;height:40px;border:0}}</style><a href=/there style='top:0'>One</a>
             <a href=/there style='top:50px' onclick='event.preventDefault()'>Kept</a><iframe src='http://localhost:{port}/frame' style='top:100px'></iframe>"
        )),
        "/frame" => html("<style>body{margin:0}</style><a href=/there>In a frame</a>"),
        _ => html("there"),
    });
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/")]);
    rig.pass(400);
    let before = all_pages(&rig);
    let held = Mods { cmd: true, ..Mods::default() };
    let both = Mods { cmd: true, shift: true, ..Mods::default() };
    let there = server.url("/there");
    let framed = there.replace("127.0.0.1", "localhost");
    for (y, button, mods, opens) in [
        (10.0, Button::Left, held, Some((&there, false))),
        (10.0, Button::Left, both, Some((&there, true))),
        (10.0, Button::Middle, Mods::default(), Some((&there, false))),
        (60.0, Button::Left, held, None),
        (108.0, Button::Left, held, Some((&framed, false))),
    ] {
        rig.send(Msg::Input(Input::Move { x: 20.0, y, held: Button::None, mods }));
        rig.send(Msg::Input(Input::Press { x: 20.0, y, button, clicks: 1, mods }));
        rig.send(Msg::Input(Input::Release { x: 20.0, y, button, clicks: 1, mods }));
        let by = Instant::now() + Duration::from_millis(900);
        let mut opened = Vec::new();
        while Instant::now() < by {
            if let Ok(Told::Event(Event::NewTab { url, front, asked, .. })) = rig.told.recv_timeout(Duration::from_millis(20)) {
                assert!(asked);
                opened.push((url, front));
            }
        }
        assert_eq!(opened, opens.map(|(url, front)| (url.clone(), front)).into_iter().collect::<Vec<_>>(), "{y} {button:?}");
        assert_eq!((all_pages(&rig), rig.eval("location.pathname").as_str()), (before, "/"));
    }
}

#[test]
#[ignore = "needs a browser"]
fn a_page_that_clicks_a_link_of_another_program_over_and_over_is_told_of_a_few_times() {
    let server = Server::start(|_, _| {
        html("<style>body{margin:0}</style><a href='nyxtest:hello' id=a style='position:absolute;left:0;top:0;width:200px;height:40px'>app</a><script>let n = 0; const t = setInterval(() => { a.click(); if (++n > 300) clearInterval(t); }, 2)</script>")
    });
    let rig = Rig::new();
    rig.send(Msg::Load { url: server.url("/"), made: false });
    let told = |ms: u64| {
        let by = Instant::now() + Duration::from_millis(ms);
        std::iter::from_fn(|| rig.told.recv_timeout(by.saturating_duration_since(Instant::now())).ok()).filter(|told| matches!(told, Told::Event(Event::Refused { .. }))).count()
    };
    assert_eq!(told(3500), MOST_STRAYS as usize);
    // The person's own click counts as ever.
    rig.send(Msg::Input(Input::Press { x: 20.0, y: 10.0, button: Button::Left, clicks: 1, mods: Mods::default() }));
    rig.send(Msg::Input(Input::Release { x: 20.0, y: 10.0, button: Button::Left, clicks: 1, mods: Mods::default() }));
    assert_eq!(told(600), 1);
}

/// A server whose certificate nobody vouches for.
struct Untrusted {
    runs: std::process::Child,
    port: u16,
    _folder: Folder,
}

impl Untrusted {
    fn start() -> Untrusted {
        let folder = Folder::new();
        let at = |name: &str| folder.0.join(name).to_str().unwrap().to_string();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let run = |args: &[&str]| {
            let mut command = std::process::Command::new("/usr/bin/openssl");
            command.args(args).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            command.spawn().unwrap()
        };
        let (key, cert) = (at("key"), at("cert"));
        assert!(run(&["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=localhost", "-keyout", &key, "-out", &cert]).wait().unwrap().success());
        let runs = run(&["s_server", "-accept", &port.to_string(), "-cert", &cert, "-key", &key, "-www", "-quiet"]);
        std::thread::sleep(Duration::from_millis(500));
        Untrusted { runs, port, _folder: folder }
    }
}

impl Drop for Untrusted {
    fn drop(&mut self) {
        let _ = self.runs.kill();
        let _ = self.runs.wait();
    }
}

#[test]
#[ignore = "needs a browser"]
fn a_picture_with_a_bad_certificate_is_not_why_a_page_fails_later() {
    let bad = Untrusted::start();
    let url = format!("https://localhost:{}/", bad.port);
    let server = Server::start(|r, _| html(&format!("<img src='https://localhost:{0}/a.png'><iframe src='https://localhost:{0}/'></iframe>A page", &r.path[1..])));
    let mut rig = Rig::new();
    starts(&rig.web(&["open", &server.url(&format!("/{}", bad.port))]), "ok");
    rig.pass(500);
    // Nobody is there.
    let said = rig.web(&["open", "http://127.0.0.1:9/"]);
    assert!(said.starts_with("error") && !said.contains("certificate"), "{said}");
    // Its own is told as ever.
    let said = rig.web(&["open", &url]);
    assert!(said.contains("certificate"), "{said}");
}

/// Two fields, one above the other, and which has the keys.
const TWO: &str = "<style>body{margin:0}input{position:absolute;left:0;width:200px;height:30px;box-sizing:border-box}</style><input id=a style='top:0'><input id=b style='top:50px'>";

/// Has the tab do `hand` as if a script of the page's had asked for it.
fn does_by_hand(rig: &Rig, tag: u64, hand: &str) {
    rig.send(Msg::Eval { tag, script: format!("JSON.stringify({{hand: {hand}, n: 99}})"), gesture: true });
}

fn clicks_at(rig: &Rig, y: f64) {
    rig.send(Msg::Input(Input::Press { x: 20.0, y, button: Button::Left, clicks: 1, mods: Mods::default() }));
    rig.send(Msg::Input(Input::Release { x: 20.0, y, button: Button::Left, clicks: 1, mods: Mods::default() }));
}

#[test]
#[ignore = "needs a browser"]
fn a_text_of_many_lines_is_typed_in_little_room() {
    let server = Server::start(|_, _| html("An empty page"));
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/")]);
    does_by_hand(&rig, 9001, "Array.from({length: 40000}, (_, i) => i % 2 ? ['line'] : ['text', 'a'])");
    let by = Instant::now() + Duration::from_secs(60);
    let done = std::iter::from_fn(|| rig.told.recv_timeout(by.saturating_duration_since(Instant::now())).ok()).any(|told| matches!(told, Told::Event(Event::Evaluated { tag: 9001, .. })));
    assert!(done);
}

#[test]
#[ignore = "needs a browser"]
fn what_the_person_does_meanwhile_comes_after_in_its_order() {
    let server = Server::start(|_, _| html(TWO));
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/")]);
    let both = |rig: &mut Rig| rig.eval("`${a.value}|${b.value}`");
    for round in 0..5 {
        rig.eval("a.value = b.value = ''; a.focus(); ''");
        does_by_hand(&rig, 9100 + round, "[...Array(20).fill(['frame']), ['text', 'z']]");
        rig.pass(60);
        clicks_at(&rig, 60.0);
        rig.send(Msg::Paste("x".into()));
        rig.send(Msg::Input(Input::Text("y".into())));
        rig.pass(1200);
        assert_eq!(both(&mut rig), "z|xy", "{round}");
    }
    // Nor does another script of NyX's let go of it.
    rig.eval("a.value = b.value = ''; a.focus(); ''");
    does_by_hand(&rig, 9200, "[...Array(20).fill(['frame']), ['text', 'z']]");
    rig.pass(60);
    clicks_at(&rig, 60.0);
    rig.send(Msg::Input(Input::Text("x".into())));
    rig.send(Msg::Eval { tag: 9201, script: "''".into(), gesture: false });
    rig.pass(1200);
    assert_eq!(both(&mut rig), "z|x");
}

#[test]
#[ignore = "needs a browser"]
fn what_the_person_does_waits_no_longer_than_a_moment() {
    let server = Server::start(|_, _| html(TWO));
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/")]);
    rig.eval("a.focus(); ''");
    does_by_hand(&rig, 9001, "Array(300).fill(['frame'])");
    rig.pass(60);
    clicks_at(&rig, 60.0);
    rig.pass(1400);
    assert_eq!(rig.eval("document.activeElement.id"), "b");
}

#[test]
#[ignore = "needs a browser"]
fn after_a_take_over_the_next_click_is_the_persons() {
    let server = Server::start(|r, _| match r.path.as_str() {
        "/" => html(
            "<style>body{margin:0}button{position:absolute;left:0;width:200px;height:30px}</style><script>const slow = (path) => { const x = new XMLHttpRequest(); x.open('GET', path, false); x.send(); }; let [ups, downs] = [0, 0]; setInterval(() => { document.title = `${ups}|${downs}` }, 20)</script>
             <button style='top:0' onclick=\"if (++ups === 1) slow('/up')\">Up</button><button style='top:50px' onmousedown=\"if (!this.n) { this.n = 1; slow('/down') }\" onclick='downs++'>Down</button>",
        ),
        _ => {
            std::thread::sleep(Duration::from_millis(500));
            html("late")
        }
    });
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/")]);
    for (name, path, y, clicks) in [("Up", "/up", 10.0, "2|0"), ("Down", "/down", 60.0, "2|1")] {
        let at = rig.reference(name);
        let said = Drives::taken_over(&mut rig, &["click", &at], &|| server.times("GET", path) > 0);
        assert!(said.contains("may or may not have been pressed"), "{said}");
        clicks_at(&rig, y);
        rig.pass(300);
        assert_eq!(rig.eval("document.title"), clicks);
        rig.by_hand(false);
    }
}

#[test]
#[ignore = "needs a browser"]
fn a_text_never_lands_in_another_field_than_the_one_told() {
    let server = Server::start(|r, _| html(&match r.path.as_str() {
        "/" => "<input id=a type=password aria-label=From><input id=b aria-label=To><script>a.onkeydown = () => b.focus()</script>".to_string(),
        _ => "<input id=a type=password aria-label=From><iframe id=b srcdoc='<input id=c autofocus>'></iframe><script>a.onkeydown = () => b.contentDocument.getElementById('c').focus()</script>".to_string(),
    }));
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/")]);
    let from = rig.reference("From");
    let answer = rig.web(&["type", &from, "hunter2"]);
    assert_eq!(rig.eval("`${a.value}|${b.value}`"), "|");
    starts(&answer, "error");
    rig.web(&["open", &server.url("/frame")]);
    let from = rig.reference("From");
    let answer = rig.web(&["type", &from, "hunter2"]);
    // That it got it is not to be helped; but it is told.
    starts(&answer, "error  the page gave the keys to a page inside it");
}

/// Goes on for `ms` and tells the sizes of the pictures that came, each once
/// in a row.
fn sizes(rig: &mut Rig, ms: u64) -> Vec<(u32, u32)> {
    let (end, mut sizes) = (Instant::now() + Duration::from_millis(ms), Vec::new());
    while Instant::now() < end {
        rig.pass(5);
        if let Some(p) = rig.tab.live.take()
            && p.width > 0
            && sizes.last() != Some(&(p.width, p.height))
        {
            sizes.push((p.width, p.height));
        }
    }
    sizes
}

#[test]
#[ignore = "needs a browser"]
fn a_page_is_shown_as_large_as_its_pane_when_its_tab_comes_to_the_front() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.send(Msg::Size { width: 896.0, height: 721.0 });
    rig.tab.live.visible(true);
    rig.web(&["open", &server.url("/ticks")]);
    assert_eq!(sizes(&mut rig, 500).last(), Some(&(1792, 1442)));

    // Another pane comes and goes: Chrome has this one in front then, and would
    // show as much of it as its own small window has room for.
    for i in 0..3 {
        let mut other = beside(&rig);
        other.web(&["open", &server.url("/second")]);
        drop(other);
        assert_eq!(sizes(&mut rig, 700), [(1792, 1442)], "a pane closed, {i}");
    }
    let mut other = beside(&rig);
    other.web(&["open", &server.url("/second")]);
    let target = |rig: &Rig, end: &str| {
        let all = rig.engine.connection().unwrap().call(None, "Target.getTargets", json!({}), Duration::from_secs(5)).unwrap();
        all["targetInfos"].as_array().unwrap().iter().find(|t| t["url"].as_str().unwrap().ends_with(end)).unwrap()["targetId"].clone()
    };
    for i in 0..3 {
        for end in ["/second", "/ticks"] {
            let to = json!({"targetId": target(&rig, end)});
            rig.engine.connection().unwrap().call(None, "Target.activateTarget", to, Duration::from_secs(5)).unwrap();
            rig.pass(100);
        }
        assert_eq!(sizes(&mut rig, 700), [(1792, 1442)], "to the front, {i}");
    }

    // The pane is resized: pictures of its new size come, and no others last.
    for (width, height) in [(1200.0, 800.0), (333.0, 517.0), (896.0, 721.0)] {
        rig.send(Msg::Size { width, height });
        let last = sizes(&mut rig, 700).last().copied();
        assert_eq!(last, Some((width as u32 * 2, height as u32 * 2)));
    }
    rig.send(Msg::Zoom(1.1));
    let last = sizes(&mut rig, 700).last().copied().unwrap();
    assert!(last.0.abs_diff(1792) < 4 && last.1.abs_diff(1442) < 4, "{last:?}");
}

#[test]
#[ignore = "needs a browser"]
fn a_title_that_a_script_gives_later_is_told() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/second")]);
    rig.pass(500);
    for title in ["(1) New message", "Seen"] {
        rig.eval(&format!("document.title = '{title}'"));
        assert_eq!(rig.until(Duration::from_secs(3), |rig| (lock(&rig.tab.state).title == title).then_some(())), Some(()), "{title}");
    }
}
