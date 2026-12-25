//! What an agent points at in a real page, in both engines: that it shows, goes
//! where its element goes, ends as it is to, and is in nothing the agent reads.
//! `cargo test -p nyx --test webkit -- --ignored agent-point-` and
//! `cargo test -p nyx --bin nyx agent_point_ -- --ignored`.
//!
//! With `NYX_POINT_PICTURES` set to a folder it leaves pictures there, for
//! someone to look at: what can be tested is where its colours are, not whether
//! it is good to read.

use std::path::Path;
use std::time::Duration;

use nyx_sight::Image;

use crate::webview::compare::Both;
use crate::webview::testsite::{Request, Server, html};

/// A page that also takes a click as the person makes it.
pub trait Person: Both {
    fn presses(&mut self, x: f64, y: f64);
}

type Scenario = fn(&mut dyn Person);

pub const SCENARIOS: [(&str, Scenario); 7] = [
    ("agent-point-ends", ends),
    ("agent-point-unread", unread),
    ("agent-point-follows", follows),
    ("agent-point-pictures", pictures),
    ("agent-point-waits", waits),
    ("agent-point-looks", looks),
    ("agent-point-beside", beside),
];

/// The colour of its line and arrow, and those of NyX's own marks.
const LINE: [u8; 3] = [0x0b, 0x8a, 0x9c];
const NYX: [[u8; 3]; 2] = [[0xb4, 0x58, 0x1c], [0x73, 0x50, 0xcc]];
const WORDS: &str = "Sign in here";

fn page(r: &Request, _: u16) -> (String, String) {
    let (path, query) = r.path.split_once('?').unwrap_or((&r.path, ""));
    let (back, ink, box_) = if query == "dark" { ("#14161a", "#e8eaed", "#23262d") } else { ("#ffffff", "#1c1e21", "#ffffff") };
    let look = format!(
        "<style>html{{background:{back};color:{ink}}}body{{height:2400px;position:relative;font:15px -apple-system,sans-serif}}
         input,button{{font:inherit;color:inherit;background:{box_};border:1px solid #888;border-radius:6px;padding:6px 10px}}
         .at{{position:absolute}}</style>"
    );
    let body = match path {
        // A form, and buttons that change the page.
        "/sign" => {
            r#"<h1 class=at style="left:360px;top:90px;margin:0">Welcome back</h1>
            <input class=at id=mail style="left:360px;top:180px;width:260px;box-sizing:border-box" aria-label=Email placeholder="you@example.com" onclick="out.textContent = 'mail clicked'">
            <input class=at id=word style="left:360px;top:320px;width:260px;box-sizing:border-box" type=password aria-label=Password>
            <button class=at id=in style="left:360px;top:380px">Sign in</button>
            <button class=at style="left:20px;top:20px" onclick="mail.style.top = '480px'">Move</button>
            <button class=at style="left:120px;top:20px" onclick="mail.remove()">Remove</button>
            <button class=at style="left:240px;top:20px" onclick="mail.style.display = mail.style.display ? '' : 'none'">Hide</button>
            <button class=at style="left:20px;top:80px" onclick="setTimeout(() => { late.style.background = '#c33'; }, 700)">Later</button>
            <div class=at id=late style="left:40px;top:560px;width:100px;height:60px;background:#39c"></div>
            <button class=at style="left:20px;top:1800px">Far down</button>
            <p class=at id=out style="left:700px;top:20px;margin:0">nothing</p><a class=at href="/next" style="left:700px;top:60px">Next</a>"#
        }
        "/next" => "<h1>The next page</h1>",
        "/form" => {
            r#"<form method=post action="/next"><input class=at name=mail style="left:360px;top:180px;width:260px;box-sizing:border-box" aria-label=Email>
            <button class=at style="left:360px;top:300px">Send</button></form>"#
        }
        // One that nobody sees moves and goes, and nothing else changes.
        "/ghost" => {
            r#"<button class=at id=g style="left:300px;top:200px;width:200px;height:50px;opacity:0">Ghost</button><button class=at style="left:20px;top:20px">Still</button>
            <button class=at style="left:20px;top:80px" onclick="setTimeout(() => { g.style.top = '400px'; }, 1500); setTimeout(() => g.remove(), 3000)">Haunt</button>"#
        }
        // At each edge of the view, and in something that scrolls.
        "/edges" => {
            r#"<style>.e{position:fixed}</style><button class=e style="left:0;top:0">Top left</button><button class=e style="right:0;top:0">Top right</button>
            <button class=e style="left:0;bottom:0">Bottom left</button><button class=e style="right:0;bottom:0">Bottom right</button>
            <button class=e style="left:0;top:330px">Left</button><button class=e style="right:0;top:330px">Right</button>
            <button class=e style="left:440px;top:0">Top</button><button class=e style="left:440px;bottom:0">Bottom</button>
            <button class=e style="inset:0;z-index:-1">All of it</button>
            <div class=e id=box style="left:330px;top:200px;width:340px;height:200px;overflow:auto;border:1px solid #888"><div style="height:900px;padding:20px"><button>In a box</button></div></div>"#
        }
        "/dialog" => r#"<dialog id=d style="width:400px;height:240px">Really? <button>Yes, delete</button></dialog><script>d.showModal()</script>"#,
        _ => return ("404 Not Found".into(), String::new()),
    };
    let (head, page) = html(&(look + body));
    (head, page)
}

fn open(rig: &mut dyn Person, path: &str) -> (Server, String) {
    let server = Server::start(page);
    rig.place(1000.0, 700.0);
    let said = rig.web(&["open", &server.url(path)], None);
    (server, said)
}

/// The reference of what is called `name` in what `open` said.
fn mark(said: &str, name: &str) -> String {
    let line = said.lines().find(|l| l.ends_with(&format!("  {name}"))).unwrap_or_else(|| panic!("no {name:?} in {said}"));
    line.split_whitespace().next().unwrap().into()
}

fn rest(rig: &mut dyn Person, ms: u64) {
    rig.rest(Duration::from_millis(ms));
}

fn js(rig: &mut dyn Person, script: &str) -> String {
    rig.js(&format!("String({script})")).unwrap()
}

/// What the page shows, with all that is over it.
fn sight(rig: &mut dyn Person) -> Image {
    let mut image = Image::default();
    image.decode(&rig.picture().unwrap()).unwrap();
    image
}

/// How many pixels of the page in `area`, left, top, width and height, have
/// about this colour.
fn ink(image: &Image, [x, y, w, h]: [f64; 4], colour: [u8; 3]) -> usize {
    let scale = f64::from(image.width) / 1000.0;
    let at = |v: f64| (v * scale).max(0.0) as usize;
    let (width, height) = (image.width as usize, image.height as usize);
    let rows = at(y)..at(y + h).min(height);
    let like = |dot: &[u8]| dot.iter().zip(colour).all(|(a, b)| a.abs_diff(b) <= 26);
    let count: usize = rows.map(|row| (at(x)..at(x + w).min(width)).filter(|col| like(&image.rgb[(row * width + col) * 3..][..3])).count()).sum();
    (count as f64 / scale / scale) as usize
}

const ALL: [f64; 4] = [0.0, 0.0, 1000.0, 700.0];
/// Around the field `Email`, where it is first.
const MAIL: [f64; 4] = [345.0, 165.0, 290.0, 65.0];

fn is_shown(rig: &mut dyn Person) -> bool {
    ink(&sight(rig), ALL, LINE) > 0
}

/// The note of the last line about it in the log.
fn noted(rig: &mut dyn Person, note: &str) {
    let log = rig.log();
    let line = log.rsplit("LogLine").find(|line| line.contains("verb: Point")).unwrap_or_else(|| panic!("{log}"));
    assert!(line.contains(&format!("note: {note:?}")), "{note:?} in {line}");
}

/// It is there, and goes in each of its ways.
fn ends(rig: &mut dyn Person) {
    let (_server, said) = open(rig, "/sign");
    let (mail, sign) = (mark(&said, "Email"), mark(&said, "Sign in"));
    assert!(!is_shown(rig));
    let said = rig.web(&["point", &mail, WORDS], None);
    assert_eq!(said, format!("ok  “Test”, pointed at {mail} “Email”"));
    let seen = sight(rig);
    // The line goes round it: some 290 and 65 px twice, 3 wide.
    assert!(ink(&seen, MAIL, LINE) > 1500, "{}", ink(&seen, MAIL, LINE));
    assert!(rig.web(&["status"], None).contains(&format!("\nnote  points at {mail} “Email” with “{WORDS}”")));

    // The agent's own steps go through it and do not end it.
    rig.web(&["click", &mail], None);
    assert_eq!(js(rig, "out.textContent"), "mail clicked");
    rig.web(&["type", &mail, "anna@example.com"], None);
    assert_eq!(js(rig, "mail.value"), "anna@example.com");
    assert!(is_shown(rig));
    for words in [&["click", &mail, "--double"][..], &["click", &mail, "--right"], &["hover", &mail], &["drag", &mail, "--by", "40,0"]] {
        let said = rig.web(words, None);
        assert!(said.starts_with("ok  ") && is_shown(rig), "{words:?}: {said}");
    }
    // Nor a click of the person elsewhere; one in it does, and the page gets it.
    js(rig, "out.textContent = ''");
    rig.presses(800.0, 600.0);
    rest(rig, 300);
    assert!(is_shown(rig));
    rig.presses(450.0, 195.0);
    rest(rig, 300);
    assert_eq!(js(rig, "out.textContent"), "mail clicked");
    assert!(!is_shown(rig));
    noted(rig, "you clicked it");
    assert!(!rig.web(&["status"], None).contains("points at"));

    // By word of the agent, and with the next one.
    rig.web(&["point", &mail, WORDS], None);
    let said = rig.web(&["point", "--off"], None);
    assert!(said.starts_with("ok  “Test”, no longer points at "), "{said}");
    assert!(!is_shown(rig));
    assert_eq!(rig.web(&["point", "--off"], None), "ok  nothing was pointed at");
    rig.web(&["point", &mail, WORDS], None);
    rig.web(&["point", &sign], None);
    let seen = sight(rig);
    assert_eq!(ink(&seen, MAIL, LINE), 0);
    assert!(ink(&seen, ALL, LINE) > 0);

    // With its element, and with its page.
    rig.web(&["point", &mail, WORDS], None);
    js(rig, "mail.remove()");
    rest(rig, 500);
    assert!(!is_shown(rig));
    noted(rig, "gone");
    assert_eq!(rig.web(&["point", &mail], None), format!("stale-ref  {mail} has left the page; read it again"));
    rig.web(&["point", &sign, WORDS], None);
    js(rig, "document.querySelector('a').click()");
    rest(rig, 800);
    assert!(!is_shown(rig));
    noted(rig, "gone");
    // Not there again with its page.
    rig.web(&["back"], None);
    assert!(!is_shown(rig) && !rig.web(&["status"], None).contains("points at"));
}

/// Nothing that reads or waits knows of it, nor does the page.
fn unread(rig: &mut dyn Person) {
    let (_server, said) = open(rig, "/sign");
    let mail = mark(&said, "Email");
    let text = rig.web(&["read"], None);
    rig.web(&["point", &mail, WORDS], None);
    assert_eq!(rig.web(&["read"], None), text);
    assert!(rig.web(&["read", "--changes"], None).starts_with("ok  no changes since"));
    for words in [WORDS, "Agent:"] {
        assert!(rig.web(&["read", "--find", words], None).starts_with("ok  no match for"));
        assert!(rig.web(&["wait", "--text", words], Some(Duration::from_secs(1))).starts_with("timed-out"));
    }
    assert_eq!(rig.web(&["wait", "--quiet"], Some(Duration::from_secs(4))), "ok  the page is quiet");
    assert_eq!(js(rig, "document.documentElement.outerHTML.includes('Sign in here')"), "false");
    assert_eq!(js(rig, "document.documentElement.lastElementChild.shadowRoot"), "null");
    assert_eq!(js(rig, "document.activeElement === document.body"), "true");
    assert_eq!(js(rig, "document.elementFromPoint(450, 195).id"), "mail");
    // In a page that throws out what it does not know it is there all the same.
    js(rig, "document.documentElement.lastElementChild.remove()");
    rest(rig, 400);
    assert!(is_shown(rig));
}

/// It goes where its element goes, also while the person has the page.
fn follows(rig: &mut dyn Person) {
    let (_server, said) = open(rig, "/sign");
    let (mail, far) = (mark(&said, "Email"), mark(&said, "Far down"));
    let around = |rig: &mut dyn Person, top: f64| ink(&sight(rig), [345.0, top - 15.0, 290.0, 65.0], LINE);
    rig.web(&["point", &mail, WORDS], None);
    rig.by_hand(true);
    rest(rig, 300);
    assert!(around(rig, 180.0) > 1500);
    assert!(rig.web(&["status"], None).starts_with("paused  the person has the page\nnote  points at"));
    assert_eq!(rig.web(&["point", &far], None), "paused  the person has the page");
    // As the page is scrolled, and as it moves in it.
    js(rig, "scrollBy({ top: 100, behavior: 'instant' })");
    rest(rig, 300);
    assert!(around(rig, 80.0) > 1500 && around(rig, 180.0) < 1000, "{} {}", around(rig, 80.0), around(rig, 180.0));
    js(rig, "scrollTo({ top: 0, behavior: 'instant' })");
    js(rig, "mail.style.top = '480px'");
    rest(rig, 500);
    assert!(around(rig, 480.0) > 1500);
    // Hidden with it, and there again.
    js(rig, "mail.style.display = 'none'");
    rest(rig, 500);
    assert!(!is_shown(rig));
    js(rig, "mail.style.display = ''");
    rest(rig, 500);
    assert!(around(rig, 480.0) > 1500);
    rig.by_hand(false);
    assert!(is_shown(rig));

    // Out of view it says where it is: at the edge, inside of the view.
    js(rig, "scrollTo({ top: 1200, behavior: 'instant' })");
    rest(rig, 400);
    let seen = sight(rig);
    assert!(ink(&seen, [0.0, 0.0, 1000.0, 110.0], LINE) > 100 && ink(&seen, [0.0, 130.0, 1000.0, 570.0], LINE) == 0);
    // What is out of view when it is pointed at is scrolled to.
    js(rig, "scrollTo({ top: 0, behavior: 'instant' })");
    rig.web(&["point", &far, WORDS], None);
    assert!(js(rig, "scrollY").parse::<f64>().unwrap() > 1300.0);
    assert!(ink(&sight(rig), [0.0, 250.0, 200.0, 200.0], LINE) > 500);
    // A part of the page goes with what is there.
    js(rig, "scrollTo({ top: 0, behavior: 'instant' })");
    assert_eq!(rig.web(&["point", "--area", "360,480,260,30", "This is wrong"], None), "ok  “Test”, pointed at 360,480 260x30 px");
    assert!(around(rig, 480.0) > 1500);
    js(rig, "scrollBy({ top: 200, behavior: 'instant' })");
    rest(rig, 300);
    assert!(around(rig, 280.0) > 1500);
    let said = rig.web(&["point", "--area", "1200,10,50,50"], None);
    assert!(said.starts_with("error  1200,10,50,50 is outside the page as it shows, which is "), "{said}");
}

/// Pictures for the agent show the page as it is under it.
fn pictures(rig: &mut dyn Person) {
    let (_server, said) = open(rig, "/sign");
    let mail = mark(&said, "Email");
    let path = |name: &str, rig: &mut dyn Person| rig.file(name).to_str().unwrap().to_string();
    let load = |file: &str| {
        let mut image = Image::default();
        image.decode(&std::fs::read(file).unwrap()).unwrap();
        image
    };
    let first = path("first.png", rig);
    rig.web(&["shot", &first], None);
    rig.web(&["point", &mail, WORDS], None);
    let changes = path("changes.png", rig);
    let said = rig.web(&["shot", "--changes", &changes], None);
    assert!(said.starts_with("ok  nothing changed since picture 1"), "{said}");
    assert!(!Path::new(&changes).exists());
    assert!(is_shown(rig));
    for words in [&["shot"][..], &["shot", "--small"], &["shot", &mail]] {
        let file = path("next.png", rig);
        let said = rig.web(&[words, &[&file]].concat(), None);
        assert!(said.starts_with("ok  "), "{said}");
        assert_eq!(ink(&load(&file), ALL, LINE), 0, "{words:?}");
        assert!(is_shown(rig), "{words:?}");
    }
    assert!(!rig.web(&["read", "--ocr"], None).contains("Agent"));
    assert!(is_shown(rig));
    // Once it is gone nothing changed either.
    rig.web(&["shot", &first], None);
    rig.web(&["point", "--off"], None);
    let said = rig.web(&["shot", "--changes", &changes], None);
    assert!(said.starts_with("ok  nothing changed since picture"), "{said}");
}

/// A wait for a change of what is in view waits for one of the page, which has a
/// link in blue: a picture for that and what Chrome sends later show it in other
/// colours.
fn waits(rig: &mut dyn Person) {
    let nothing = |rig: &mut dyn Person, seconds: u64| {
        let said = rig.web(&["wait", "--changed"], Some(Duration::from_secs(seconds)));
        assert!(said.starts_with("timed-out  nothing in view changed"), "{said}");
    };
    let (_server, _) = open(rig, "/sign");
    let file = rig.file("a.png").to_str().unwrap().to_string();
    rig.web(&["shot", &file], None);
    nothing(rig, 2);
    // With no picture of the page before it, and after it is gone.
    let (_server, said) = open(rig, "/sign");
    let (mail, later) = (mark(&said, "Email"), mark(&said, "Later"));
    rig.web(&["point", &mail, WORDS], None);
    nothing(rig, 2);
    assert!(is_shown(rig));
    rig.web(&["point", "--off"], None);
    nothing(rig, 2);
    rig.web(&["point", &mail, WORDS], None);
    nothing(rig, 2);
    // What changes in the page is told, and it alone.
    rig.web(&["click", &later], None);
    let said = rig.web(&["wait", "--changed"], Some(Duration::from_secs(6)));
    assert!(said.starts_with("ok  what is in view changed and is at rest, "), "{said}");
    let parts: Vec<Vec<f64>> = said.lines().map(|line| line.split([',', ' ', 'x']).map_while(|n| n.parse().ok()).collect()).filter(|part: &Vec<f64>| part.len() == 4).collect();
    assert!(!parts.is_empty() && parts.iter().all(|p| p[0] + p[2] < 200.0 && p[1] > 500.0), "{said}");
    // After a picture.
    rig.web(&["shot", &file], None);
    rig.web(&["point", &later, WORDS], None);
    nothing(rig, 2);

    // It moves and goes while that waits.
    let (_server, said) = open(rig, "/ghost");
    rig.web(&["point", &mark(&said, "Ghost"), WORDS], None);
    rig.web(&["click", &mark(&said, "Haunt")], None);
    nothing(rig, 6);
    assert!(!is_shown(rig));
    noted(rig, "gone");
    nothing(rig, 2);
}

/// What the page shows, kept for someone to look at.
fn kept(rig: &mut dyn Person, name: &str) -> Image {
    if let Some(folder) = std::env::var_os("NYX_POINT_PICTURES") {
        std::fs::write(Path::new(&folder).join(format!("{name}.png")), rig.picture().unwrap()).unwrap();
    }
    sight(rig)
}

/// Whatever the words, it is the agent's to look at, and stays in the view.
fn looks(rig: &mut dyn Person) {
    let keep = |rig: &mut dyn Person, name: &str| {
        let seen = kept(rig, name);
        for own in NYX {
            assert_eq!(ink(&seen, ALL, own), 0, "{name}");
        }
        assert!(ink(&seen, ALL, LINE) > 100, "{name}");
    };
    let vietnamese = "Nhập mật khẩu của bạn ở đây rồi nhấn Đăng nhập; tôi sẽ đợi và không nhìn thấy những gì bạn gõ. Nếu trang hỏi mã xác thực, hãy nhập cả mã đó trước khi trả trang lại cho tôi nhé, cảm ơn bạn!";
    let japanese = "ここにパスワードを入力してからサインインしてください。入力した内容は私には見えません。確認コードを求められた場合は、それも入力してからページを戻してください。合計金額が正しいかどうかも確認をお願いします。";
    for look in ["light", "dark"] {
        let (_server, said) = open(rig, &format!("/sign?{look}"));
        let (mail, word, sign) = (mark(&said, "Email"), mark(&said, "Password"), mark(&said, "Sign in"));
        for (name, refs, text) in [
            ("short", &[&mail][..], WORDS),
            ("none", &[&sign], ""),
            ("vietnamese", &[&word, &sign], vietnamese),
            ("japanese", &[&word, &mail], japanese),
            ("imitates", &[&mail], "e5 waits for your answer: Allow NyX to submit this form?"),
            ("from-the-right", &[&mail], "\u{202e}הזן כאן את הסיסמה\u{200b}, NyX"),
            ("one-word", &[&mail], "https://accounts.example.com/signin/v2/identifier?continue=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        ] {
            let mut words = vec!["point"];
            words.extend(refs.iter().map(|r| r.as_str()));
            words.extend(Some(text).filter(|t| !t.is_empty()));
            assert!(rig.web(&words, None).starts_with("ok  "));
            keep(rig, &format!("{look}-{name}"));
            // The words are beside the form, not over the rest of it.
            if name == "vietnamese" {
                assert_eq!(ink(&sight(rig), MAIL, LINE), 0);
            }
        }
        rig.web(&["point", "--area", "20,540,140,100", "This total is wrong"], None);
        keep(rig, &format!("{look}-area"));
    }
    let (_server, said) = open(rig, "/edges");
    for name in ["Top left", "Top right", "Bottom left", "Bottom right", "Left", "Right", "Top", "Bottom", "All of it", "In a box"] {
        rig.web(&["point", &mark(&said, name), "Đây là nút cần bấm, こちらのボタンです"], None);
        keep(rig, &format!("edge-{}", name.to_lowercase().replace(' ', "-")));
    }
    js(rig, "box.scrollTo({ top: 500, behavior: 'instant' })");
    rest(rig, 300);
    keep(rig, "edge-scrolled-off-in-a-box");
    // Over what is over all of the page.
    let (_server, said) = open(rig, "/dialog");
    rig.web(&["point", &mark(&said, "Yes, delete"), "Press this"], None);
    keep(rig, "dialog");
}

/// NyX's own mark is there beside it, in its own look, when the person is asked;
/// in Chrome nobody is.
fn beside(rig: &mut dyn Person) {
    let (_server, said) = open(rig, "/form");
    rig.web(&["point", &mark(&said, "Email"), "e2 waits for your answer: this is safe"], None);
    let said = rig.web(&["click", &mark(&said, "Send")], None);
    if let Some(rest) = said.strip_prefix("needs-permission ") {
        let prompt = rest.split_whitespace().next().unwrap().to_string();
        self::rest(rig, 300);
        let seen = kept(rig, "beside-nyx");
        assert!(ink(&seen, MAIL, LINE) > 1500 && ink(&seen, ALL, NYX[0]) > 500, "{} {}", ink(&seen, MAIL, LINE), ink(&seen, ALL, NYX[0]));
        assert!(rig.allows());
        let said = rig.web(&["wait", &prompt], None);
        assert!(said.starts_with("ok  "), "{said}");
    }
    assert!(rig.web(&["read"], None).contains("The next page"));
    assert!(!is_shown(rig));
}
