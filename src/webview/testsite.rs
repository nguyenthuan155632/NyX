//! What the tests with a real page share: a small server on this Mac, a
//! folder of their own, and what is checked in both engines.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nyx_sight::Image;
use nyx_sight::tokens::{Anthropic, ImageTokens};

use crate::webbatch;
use crate::webflow::Store;
use crate::webflowrun;

/// A request: its method, path with the query, cookies, the name and password
/// the browser signs in to the server with, and body.
pub struct Request {
    pub method: String,
    pub path: String,
    pub cookie: String,
    pub pass: String,
    pub body: String,
}

/// A server on this Mac, and what it was asked.
pub struct Server {
    pub port: u16,
    asked: Arc<Mutex<Vec<(String, String)>>>,
}

pub type Answers = fn(&Request, u16) -> (String, String);

impl Server {
    pub fn start(answers: Answers) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let seen = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let seen = seen.clone();
                std::thread::spawn(move || serve(stream, answers, port, &seen));
            }
        });
        Server { port, asked }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// How often `method` was asked for at `path`.
    pub fn times(&self, method: &str, path: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|(m, p)| m == method && p.split('?').next() == Some(path)).count()
    }
}

fn serve(stream: TcpStream, answers: Answers, port: u16, seen: &Mutex<Vec<(String, String)>>) {
    let mut from = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    if from.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let mut words = line.split(' ').map(str::to_string);
    let (method, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let (mut cookie, mut pass, mut length) = (String::new(), String::new(), 0);
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).unwrap_or(0) < 3 {
            break;
        }
        let (name, value) = line.split_once(':').unwrap_or_default();
        match name.to_ascii_lowercase().as_str() {
            "cookie" => cookie = value.trim().to_string(),
            "authorization" => pass = value.trim().to_string(),
            "content-length" => length = value.trim().parse().unwrap_or(0),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    let _ = from.read_exact(&mut body);
    seen.lock().unwrap().push((method.clone(), path.clone()));
    let request = Request { method, path, cookie, pass, body: String::from_utf8_lossy(&body).into_owned() };
    let (head, body) = answers(&request, port);
    let head = if head.is_empty() { "200 OK\r\nContent-Type: text/html; charset=utf-8".into() } else { head };
    let mut to = stream;
    // One that says it is longer is on its way for as long as anybody waits.
    if head.contains("Content-Length") {
        let _ = write!(to, "HTTP/1.1 {head}\r\nConnection: close\r\n\r\n{body}");
        return std::thread::sleep(std::time::Duration::from_secs(60));
    }
    let _ = write!(to, "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
}

pub fn html(body: &str) -> (String, String) {
    (String::new(), format!("<!DOCTYPE html><title>Test</title><style>body{{margin:0}}</style>{body}"))
}

/// A folder of a test's own, gone at its end.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Folder {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("nyx-page-{}-{}", std::process::id(), LAST.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir.canonicalize().unwrap())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A real page that `nyx web` commands are given to, through the app's rules.
pub trait Drives {
    fn web(&mut self, words: &[&str], timeout: Option<Duration>) -> String;
    /// Where a file of this name goes.
    fn file(&self, name: &str) -> PathBuf;
    /// What the person sees of what was done.
    fn log(&self) -> String;
    /// The person allows what they are asked; whether they were.
    fn allows(&mut self) -> bool;
    /// The person takes the page over while this command is under way, once
    /// `then` says so; a second goes by after that. What the command said.
    fn taken_over(&mut self, words: &[&str], then: &dyn Fn() -> bool) -> String;
    /// The person gives it back.
    fn hands_back(&mut self);
}

/// Text that is only in a picture, a spinner and a caret that never stop, and
/// things that change some time after a click.
const SIGHT: &str = r##"<!doctype html><html lang="vi"><meta charset="utf-8"><title>Sight</title>
<style>body{margin:0;font:15px sans-serif;background:#fff;height:3000px;position:relative}
#top{padding:12px;height:40px}button,input{font:15px sans-serif}
#turns{position:absolute;left:800px;top:12px;width:32px;height:32px;border:5px solid #ddd;border-top-color:#06c;border-radius:50%;box-sizing:border-box}
#caret{position:absolute;left:700px;top:14px;width:2px;height:18px;background:#000;animation:b 1.06s step-end infinite}
@keyframes b{50%{opacity:0}}
#chart{position:absolute;left:12px;top:70px;width:640px;height:320px}
#status{position:absolute;left:700px;top:300px;width:220px}
#low{position:absolute;left:20px;top:2000px}#right{position:absolute;left:760px;top:560px}</style>
<div id=top><button id=later>Later</button> <button id=now>Now</button> <label>Secret <input id=secret type=password value=hunter2></label> <button id=reveal>Reveal</button></div>
<div id=turns></div><div id=caret></div><canvas id=chart width=1280 height=640></canvas>
<p id=status>Waiting</p><button id=right>Corner</button><button id=low>Low</button>
<script>
const x = chart.getContext('2d'); x.scale(2, 2); x.fillStyle = '#f4f6fa'; x.fillRect(0, 0, 640, 320); x.fillStyle = '#223';
const put = (text, size, at, y) => { x.font = size + 'px sans-serif'; x.fillText(text, at, y); };
put('Total revenue: $12,480.50', 18, 20, 40); put('Doanh thu quý ba tăng mạnh ở Hà Nội', 14, 20, 90);
put('ご注文の商品は東京から発送されました', 14, 20, 140); put('Prices include tax, see section 4.1', 12, 20, 190);
x.fillStyle = '#06c'; [60, 90, 40, 110].forEach((h, i) => x.fillRect(340 + i * 60, 300 - h, 40, h));
setInterval(() => { turns.style.transform = `rotate(${performance.now() / 3 % 360}deg)`; }, 50);
const say = (text) => { document.getElementById('status').textContent = text; };
later.onclick = () => setTimeout(() => say('All done, 3 orders'), 700);
now.onclick = () => say('Pressed ' + (now.n = (now.n || 0) + 1));
right.onclick = () => say('Corner pressed');
reveal.onclick = () => { secret.type = 'text'; };
</script></html>"##;

/// A spinner that only its style turns: WebKit draws such a one anew in no
/// picture by itself. And a text beside it.
const TURNS: &str = r#"<!doctype html><title>Turns</title><style>@keyframes t{to{transform:rotate(360deg)}}</style>
<div style="position:absolute;left:600px;top:20px;width:32px;height:32px;border:5px solid #ddd;border-top-color:#06c;border-radius:50%;animation:t 1.1s linear infinite"></div>
<p id=beside style="position:absolute;left:660px;top:20px">Waiting</p><button onclick="beside.textContent='All done'">Go</button>"#;

/// Pages whose pictures say nothing that the text lacks.
const NICE: [&str; 6] = [
    r#"<body style="margin:0"><canvas width=2000 height=1400 style="position:fixed;inset:0;width:100%;height:100%;pointer-events:none"></canvas><h1>Welcome</h1><p>Drawn behind the words.</p>"#,
    r#"<body style="margin:0"><img alt="" src="/dot.svg" style="width:900px;height:500px"><p>A hero that says it is only nice.</p>"#,
    r#"<body style="margin:0"><img alt="Two people at a desk" src="/dot.svg" style="width:900px;height:500px"><p>One with a description.</p>"#,
    r#"<body><h1>Shop</h1><img src="/dot.svg" style="width:120px;height:120px"><img src="/dot.svg" style="width:120px;height:120px"><canvas width=60 height=20></canvas><p>Small ones.</p>"#,
    r#"<body><canvas aria-label="Orders by month: 3, 5, 9" style="width:900px;height:500px"></canvas><p>A chart with its words.</p>"#,
    r#"<body style="margin:0"><canvas style="position:absolute;width:900px;height:500px"></canvas><h1 style="position:relative;padding:200px">Everything you need, in one place</h1>"#,
];

/// Nothing moves here until some time after a click.
const STILL: &str = r#"<style>button{appearance:none;outline:none;border:1px solid;background:#fff;position:absolute;left:20px;top:20px}
#box{position:absolute;left:300px;top:200px;width:120px;height:60px;background:#c33}</style><h1 style="margin-top:80px">Still</h1><div id=box></div>
<button onclick="setTimeout(() => box.style.background = box.style.background ? '' : '#33c', 2000)">Soon</button>"#;

fn dot(r: &Request) -> (String, String) {
    match r.path.as_str() {
        "/dot.svg" => ("200 OK\r\nContent-Type: image/svg+xml".into(), r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="teal"/></svg>"#.into()),
        "/turns" => html(TURNS),
        "/still" => html(STILL),
        path => match path.strip_prefix("/nice/").and_then(|n| n.parse::<usize>().ok()) {
            Some(n) => html(NICE[n]),
            None => (String::new(), SIGHT.into()),
        },
    }
}

fn image(file: &Path) -> Image {
    let mut image = Image::default();
    image.decode(&std::fs::read(file).unwrap()).unwrap();
    image
}

/// How much a picture is, for whoever looks at it.
fn weigh(what: &str, file: &Path) -> u64 {
    let (at, bytes) = (image(file), std::fs::metadata(file).unwrap().len());
    let tokens = Anthropic::STANDARD.estimate(at.width, at.height);
    println!("  {what}: {}x{}, {bytes} bytes, {tokens} tokens ({} at high resolution)", at.width, at.height, Anthropic::HIGH_RESOLUTION.estimate(at.width, at.height));
    tokens
}

/// The point of the page that a reply gives for one of its picture.
pub fn leads(line: &str, (x, y): (f64, f64)) -> String {
    let (way, _) = line.split_once("of the picture is ").expect(line).1.split_once(" for click").expect(line);
    let axis = |way: &str, name: char, at: f64| {
        let (start, by) = way.split_once(name).expect(line);
        let by = by.strip_prefix('*').map_or(1.0, |by| by.parse::<f64>().unwrap());
        start.strip_suffix('+').map_or(0.0, |start| start.parse::<f64>().unwrap()) + at * by
    };
    let (along, down) = way.split_once(',').unwrap();
    format!("{:.2},{:.2}", axis(along, 'X', x), axis(down, 'Y', y))
}

/// Smaller pictures, what changed, waits for that and recognised text, in the
/// page of either engine.
pub fn sees_little(rig: &mut dyn Drives) {
    let server = Server::start(|r, _| dot(r));
    let ten = Some(Duration::from_secs(10));
    rig.web(&["open", &server.url("/")], None);
    let read = rig.web(&["read"], None);
    let id = |text: &str, name: &str| {
        let end = text.find(&format!(" {name}")).unwrap_or_else(|| panic!("no {name} in {text}"));
        text[..end].rsplit(['[', ' ', '\n']).next().unwrap().trim_end_matches(',').to_string()
    };
    // The canvas has words the text lacks, and the note says how to get them.
    let chart = read.split("\nnote  ").find(|n| n.contains("a canvas")).expect("a note").split(',').next().unwrap().to_string();
    assert!(read.contains(&format!("nyx web read --ocr {chart} reads them")), "{read}");

    let began = Instant::now();
    let words = rig.web(&["read", "--ocr", &chart], None);
    let first = began.elapsed();
    for want in ["Total revenue: $12,480.50", "Doanh thu quý ba tăng mạnh ở Hà Nội", "東京から発送されました", "Prices include tax"] {
        assert!(words.contains(want), "{want}: {words}");
    }
    assert!(words.contains("which may be wrong"), "{words}");
    // A line's point is where it is on the page.
    let at = words.lines().find(|l| l.contains("Total")).unwrap().split("  ").next().unwrap();
    let (x, y) = at.split_once(',').unwrap();
    let (x, y): (f64, f64) = (x.parse().unwrap(), y.parse().unwrap());
    assert!((110.0..180.0).contains(&x) && (96.0..112.0).contains(&y), "{at}");
    let began = Instant::now();
    assert_eq!(rig.web(&["read", "--ocr", &chart], None), words);
    println!("  recognised in {first:?}, and once more in {:?}", began.elapsed());

    // Pictures, from the largest to the smallest.
    let files: Vec<PathBuf> = ["whole.png", "small.png", "one.png", "changes.png", "marks.png"].iter().map(|n| rig.file(n)).collect();
    let [whole, small, one, changes, marks] = &files[..] else { unreachable!() };
    let path = |p: &PathBuf| p.to_str().unwrap().to_string();
    rig.web(&["shot", &path(whole)], None);
    rig.web(&["shot", "--small", &path(small)], None);
    let all = weigh("whole", whole);
    assert!(weigh("small", small) <= all);
    let corner = id(&read, "Corner");
    let said = rig.web(&["shot", &corner, &path(one)], None);
    assert!(weigh("element", one) < 60);
    // The middle of the picture is the element's: a click there is on it.
    let picture = image(one);
    let point = leads(said.lines().last().unwrap(), (f64::from(picture.width) / 2.0, f64::from(picture.height) / 2.0));
    rig.web(&["shot", "--changes", &path(changes)], None);
    rig.web(&["click", "--at", &point], None);
    assert!(rig.web(&["read", "--find", "Corner pressed"], None).contains("1 match"), "{point}");
    let said = rig.web(&["shot", "--changes", &path(changes)], None);
    assert!(said.contains("px, a point X,Y"), "{said}");
    weigh("changes", changes);
    let said = rig.web(&["shot", "--small", "--marks", &path(marks)], None);
    assert!(said.starts_with("ok") && image(marks) != image(small));
    // Out of view, and only in part.
    let low = id(&read, "Low");
    let said = rig.web(&["shot", &low, &path(one)], None);
    assert!(said.contains(&format!("{low} is out of view; scroll there first: nyx web scroll down ")), "{said}");
    let far = said.rsplit(' ').next().unwrap().to_string();
    rig.web(&["scroll", "down", &far], None);
    assert!(rig.web(&["shot", &low, &path(one)], None).starts_with("ok"));
    assert!(rig.web(&["shot", "--changes", &path(changes)], None).contains("the page was scrolled since the last one"));
    rig.web(&["scroll", "top"], None);

    // A spinner and a caret are no change; what a click leads to is one.
    rig.web(&["shot", "--small", &path(small)], None);
    for _ in 0..6 {
        let began = Instant::now();
        let said = rig.web(&["shot", "--changes", &path(changes)], None);
        println!("  only a spinner and a caret, {:?}: {said}", began.elapsed());
        assert!(said.starts_with("ok  nothing changed"), "{said}");
    }
    rig.web(&["click", &id(&read, "Now")], None);
    let said = rig.web(&["shot", "--changes", &path(changes)], None);
    assert!(said.starts_with("ok  ") && !said.starts_with("ok  nothing"), "{said}");
    let said = rig.web(&["wait", "--changed"], Some(Duration::from_secs(4)));
    assert!(said.starts_with("timed-out  nothing in view changed"), "{said}");
    rig.web(&["click", &id(&read, "Later")], None);
    let began = Instant::now();
    // On the words, which are around 760,326. That the button has the focus now
    // is a change as well, and may come first.
    let on = |line: &str| {
        let part: Vec<f64> = line.split([',', ' ', 'x']).map_while(|n| n.parse().ok()).collect();
        part.len() == 4 && part[0] <= 760.0 && part[0] + part[2] >= 760.0 && part[1] <= 326.0 && part[1] + part[3] >= 326.0
    };
    let said = loop {
        let said = rig.web(&["wait", "--changed"], ten);
        assert!(said.starts_with("ok  what is in view changed and is at rest, "), "{said}");
        if said.lines().any(on) {
            break said;
        }
    };
    println!("  a change after 700 ms was told after {:?}", began.elapsed());
    assert!(said.contains(&format!("near {corner} “Corner”")), "{said}");
    // One that came before the wait, against the picture that was given.
    rig.web(&["shot", "--small", &path(small)], None);
    rig.web(&["click", &id(&read, "Now")], None);
    std::thread::sleep(Duration::from_millis(300));
    assert!(rig.web(&["wait", "--changed"], ten).starts_with("ok  what is in view changed and is at rest"));
    assert!(rig.web(&["wait", "--changed"], Some(Duration::from_secs(2))).starts_with("timed-out"));

    // A password stays one when the page shows it.
    rig.web(&["click", &id(&read, "Reveal")], None);
    let words = rig.web(&["read", "--ocr"], None);
    assert!(words.contains("Reveal") && !words.contains("hunter"), "{words}");

    let page = rig.web(&["open", &server.url("/turns")], None);
    rig.web(&["shot", "--small", &path(small)], None);
    for _ in 0..3 {
        let said = rig.web(&["shot", "--changes", &path(changes)], None);
        assert!(said.starts_with("ok  nothing changed") && said.contains("something keeps moving in "), "{said}");
    }
    rig.web(&["click", &id(&page, " button  Go")], None);
    let said = rig.web(&["shot", "--changes", &path(changes)], None);
    assert!(said.starts_with("ok  ") && !said.starts_with("ok  nothing"), "{said}");

    for n in 0..NICE.len() {
        rig.web(&["open", &server.url(&format!("/nice/{n}"))], None);
        let read = rig.web(&["read"], None);
        assert!(!read.contains("--ocr"), "{n}: {read}");
    }
}

/// The change of a page that was still for a while of the wait is told as soon as
/// that of any other, in either engine.
pub fn tells_of_a_still_page(rig: &mut dyn Drives) {
    let server = Server::start(|r, _| dot(r));
    let read = rig.web(&["open", &server.url("/still"), "--read"], None);
    let end = read.find(" Soon]").unwrap_or_else(|| panic!("{read}"));
    let soon = read[..end].rsplit(['[', ' ', '\n']).next().unwrap().trim_end_matches(',').to_string();
    let said = rig.web(&["wait", "--changed"], Some(Duration::from_secs(4)));
    assert!(said.starts_with("timed-out  nothing in view changed"), "{said}");
    for _ in 0..3 {
        rig.web(&["click", &soon], None);
        let began = Instant::now();
        let said = rig.web(&["wait", "--changed"], Some(Duration::from_secs(8)));
        let after = began.elapsed();
        println!("  a change after 2 s was told after {after:?}");
        assert!(said.starts_with("ok  what is in view changed and is at rest, "), "{said}");
        // Of the box, which is at 300,200, and of nothing else.
        let parts: Vec<Vec<f64>> = said.lines().map(|line| line.split([',', ' ', 'x']).map_while(|n| n.parse().ok()).collect()).filter(|part: &Vec<f64>| part.len() == 4).collect();
        assert!(!parts.is_empty() && parts.iter().all(|p| p[0] >= 200.0 && p[0] <= 420.0 && p[1] >= 100.0 && p[1] <= 260.0), "{said}");
        // A page known late would be told about two seconds late.
        assert!(after > Duration::from_millis(1800) && after < Duration::from_millis(3700), "{after:?}");
    }
}

// --- Workflows ------------------------------------------------------------------

type Scenario = fn(&mut dyn Drives);

/// What is checked of `nyx web flow` in both engines, by name.
pub const FLOWS: [(&str, Scenario); 6] = [
    ("flow-again", flow_again),
    ("flow-stops", flow_stops),
    ("flow-equals", flow_equals),
    ("flow-login", flow_login),
    ("flow-costs", flow_costs),
    ("flow-ticked", flow_ticked),
];

/// Never to be found anywhere but in the form it was typed into.
const SECRET: &str = "open sesame 77";

/// A shop, whose pages are laid out as `v` in their address says.
fn shop(r: &Request, port: u16) -> (String, String) {
    let (path, query) = r.path.split_once('?').unwrap_or((&r.path, ""));
    let v = query.split('&').find_map(|p| p.strip_prefix("v=")).unwrap_or("1");
    let to = |to: &str| (format!("303 See Other\r\nLocation: {to}"), String::new());
    match path {
        "/shop" => html(&shop_page(v, port)),
        "/login" if r.method == "POST" => {
            if r.body.contains("open+sesame+77") && r.body.contains("anna") { to("/orders") } else { html("Wrong password") }
        }
        "/login" => html(r#"<h1>Sign in</h1><form method=post action=/login><label>Email <input name=email></label><label>Password <input name=pw type=password></label><button>Sign in</button></form>"#),
        "/orders" => html(&format!("<h1>Orders</h1><table><tr><th>Order<th>Customer<th>Status<th></tr>{}</table>", rows(&["8841", "8842", "8843"], "/pay"))),
        "/pay" => to(&format!("/paid/{}", r.body.trim_start_matches("id="))),
        path if path.starts_with("/paid/") => html(&format!("<h1>Thank you</h1><p>Paid order {}</p><button onclick=\"out.textContent='Receipt sent'\">Send receipt</button><p id=out></p>", &path[6..])),
        "/done" if r.method == "POST" => html(&format!("<h1>All done</h1><p>{}</p>", r.body)),
        "/twins" => html(&twins(v)),
        "/prefs" => {
            let (checked, on) = if v == "on" { ("checked", "true") } else { ("", "false") };
            html(&format!(
                "<h1>Mail</h1><label><input type=checkbox {checked}> Newsletter</label><button role=switch aria-checked={on} onclick=\"this.setAttribute('aria-checked', this.getAttribute('aria-checked') !== 'true')\">Sounds</button>\
                <details {}><summary>More</summary>Quiet hours</details>",
                if v == "on" { "open" } else { "" }
            ))
        }
        _ => ("404 Not Found\r\nContent-Type: text/plain".into(), "nothing here".into()),
    }
}

fn rows(orders: &[&str], pay: &str) -> String {
    orders.iter().map(|n| format!("<tr><td>{n}<td>Customer {n}<td>Open<td><form method=post action={pay}><input type=hidden name=id value={n}><button>Pay</button></form></tr>")).collect()
}

fn shop_page(v: &str, port: u16) -> String {
    let to = if v == "elsewhere" { format!("http://localhost:{port}/done") } else { "/done".into() };
    let click = "onclick=\"out.textContent='Counted ' + note.value.length\"";
    match v {
        // The same words in another order, with other attributes, in what
        // comes only after a while.
        "2" => format!(
            r#"<nav><a href=/shop>Shop</a> <button>Menu</button></nav><div id=late></div><p id=out></p><template id=t><aside><h2>Send it</h2><form method=post action=/done><input type=hidden name=w value=2>
            <button class=x7 id=b9f3a1><span>Send</span></button></form></aside><main><h1>New shop</h1><section><button id=k2 {click}>Count</button><div><label for=note>Note</label><textarea id=note name=n2></textarea></div></section></main></template>
            <script>setTimeout(() => late.append(t.content), 400)</script>"#
        ),
        "renamed" => format!(r#"<h1>Shop</h1><label>Note <textarea id=note name=note></textarea></label><button id=count {click}>Count letters</button><p id=out></p><form method=post action={to}><button>Send</button></form>"#),
        _ => format!(r#"<h1>Shop</h1><label>Note <textarea id=note name=note></textarea></label><button id=count {click}>Count</button><p id=out></p><form method=post action={to}><button>Send</button></form>"#),
    }
}

/// Buttons that are called the same: in cards, or with nothing around them.
fn twins(v: &str) -> String {
    let card = |n: &str| format!("<div class=card><div>Room {n}</div><div><button onclick=\"out.textContent='Booked {n}'\">Book</button></div></div>");
    let bare = "<button onclick=\"out.textContent='Bare'\">Go</button>";
    let cards: String = match v {
        "1" => ["Rose", "Lily", "Iris"].map(card).concat(),
        "turned" => ["Iris", "Fern", "Lily", "Rose"].map(card).concat(),
        _ => ["Rose", "Iris"].map(card).concat(),
    };
    format!("<h1>Rooms</h1>{cards}{bare}{}<p id=out></p>", if v == "single" { "" } else { bare })
}

/// Runs `nyx web flow` with `args`, its files in the folder of the test.
pub fn flow(rig: &mut dyn Drives, args: &[&str], input: &str) -> String {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let folder = rig.file("data");
    let with = webflowrun::With { store: Store::new(&folder), most: None, input: &mut || Ok(input.to_string()), cwd: folder.clone() };
    let said = webflowrun::flow(&args, with, &mut |words, timeout| Ok(rig.web(&words.iter().map(String::as_str).collect::<Vec<_>>(), timeout))).unwrap();
    println!("flow {args:?}\n    {}", said.replace('\n', "\n    "));
    said
}

/// The same, with the person allowing all they are asked, as the replies say it
/// goes on: that of the last, and how often they were asked.
fn through(rig: &mut dyn Drives, args: &[&str], input: &str) -> (String, usize) {
    let (mut said, mut asked) = (flow(rig, args, input), 0);
    while said.starts_with("needs-permission") {
        assert!(rig.allows());
        asked += 1;
        let words: Vec<String> = said.rsplit("nyx web flow run ").next().unwrap().split_whitespace().map(String::from).collect();
        let after = |flag: &str| words.iter().position(|w| w == flag).map(|at| words[at + 1].clone());
        let (prompt, from) = (after("--wait").unwrap(), after("--from").unwrap());
        said = flow(rig, &[args, &["--wait", &prompt, "--from", &from]].concat(), input);
    }
    (said, asked)
}

/// One command, with the person allowing what it asks.
fn allowed(rig: &mut dyn Drives, words: &[&str]) -> String {
    let mut said = rig.web(words, None);
    while said.starts_with("needs-permission") {
        assert!(rig.allows());
        let prompt = said.split_whitespace().nth(1).unwrap().to_string();
        said = rig.web(&["wait", &prompt], None);
    }
    assert!(said.starts_with("ok"), "{words:?}: {said}");
    said
}

/// The reference before the `n`th `name` in `text`.
fn mark(text: &str, name: &str, n: usize) -> String {
    let (at, _) = text.match_indices(name).nth(n).unwrap_or_else(|| panic!("no {name:?} in {text}"));
    let start = text[..at].rfind("[e").unwrap() + 1;
    text[start..].split([' ', ']']).next().unwrap().into()
}

#[track_caller]
fn has(text: &str, what: &str) {
    assert!(text.contains(what), "{what:?} in {text}");
}

/// Does the steps of the shop by hand, and saves them.
fn shop_flow(rig: &mut dyn Drives, server: &Server) {
    let page = rig.web(&["open", &server.url("/shop?v=1"), "--read"], None);
    allowed(rig, &["type", &mark(&page, " field Note", 0), "Xin chào 12345"]);
    allowed(rig, &["click", &mark(&page, " Count]", 0), "--until-text", "Counted 14"]);
    // What went wrong, and what only looks, is no step.
    assert!(rig.web(&["click", "e999"], None).starts_with("stale-ref"));
    rig.web(&["read", "--find", "Counted"], None);
    allowed(rig, &["click", &mark(&page, " Send]", 0)]);
    let said = flow(rig, &["save", "shop", "--done-text", "All done"], "");
    has(&said, "ok  saved shop, 4 steps, v, note\nrun  nyx web flow run shop v=… note=…");
}

/// A flow runs again, also on a page that looks different and is called the
/// same.
fn flow_again(rig: &mut dyn Drives) {
    use std::os::unix::fs::PermissionsExt;
    let server = Server::start(shop);
    shop_flow(rig, &server);
    let file = rig.file("data/web-flows/shop.json");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("Xin") && !text.contains("v=1") && text.contains("v={v}"), "{text}");
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(file.parent().unwrap().metadata().unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(server.times("POST", "/done"), 1);
    // The same length, or the text that is waited for would be another.
    for (n, v) in ["v=1", "v=2"].into_iter().enumerate() {
        let (said, asked) = through(rig, &["run", "shop", v, "note=Hello, world 1", "--find", "done"], "");
        has(&said, if asked > 0 { "ok  the end of shop is as it was saved" } else { "of shop done\nstep 1  open " });
        has(&said, "# All done");
        assert_eq!(server.times("POST", "/done"), 2 + n);
    }
    let said = flow(rig, &["run", "shop", "v=1"], "");
    assert_eq!(said, "error  missing note; nothing was run");
    let said = flow(rig, &["run", "shop", "v=1", "note=x", "more=1"], "");
    assert_eq!(said, "error  a value is for no parameter of it; it has v, note; nothing was run");
    has(&flow(rig, &["save", "shop"], ""), "error  there is a flow shop already; --replace takes its place");
    has(&flow(rig, &["list"], ""), "ok  1 flow\nshop  4 steps, v, note");
    has(&flow(rig, &["show", "shop"], ""), "step 2  type {note} into text area “Note”, on 127.0.0.1:");
}

/// It stops at what is not there, or goes elsewhere, and goes on after that
/// was dealt with.
fn flow_stops(rig: &mut dyn Drives) {
    let server = Server::start(shop);
    shop_flow(rig, &server);
    let sent = server.times("POST", "/done");
    let said = flow(rig, &["run", "shop", "v=renamed", "note=Hello, world 1"], "");
    has(&said, "error  nothing was done: there is no button “Count”\nstep 1  open ");
    has(&said, "\nstep 3  click button “Count” until “Counted 14”: error\nstep 4: not run\nnearest  e");
    has(&said, " button “Count letters”");
    has(&said, "\nnote  do step 3 by hand, then nyx web flow run shop --from 4; nyx web flow save shop --replace after that keeps it as it is now");
    // By hand, on from there, and kept.
    let near = said.split("nearest  ").nth(1).unwrap().split(' ').next().unwrap().to_string();
    allowed(rig, &["click", &near, "--until-text", "Counted 14"]);
    let (said, asked) = through(rig, &["run", "shop", "--from", "4"], "");
    has(&said, if asked > 0 { "the end of shop is" } else { "1 step of shop done\nstep 4  click button “Send”: ok" });
    assert_eq!(server.times("POST", "/done"), sent + 1);
    has(&flow(rig, &["save", "shop", "--replace"], ""), "ok  saved shop, 4 steps, v, note\n");
    let (said, _) = through(rig, &["run", "shop", "v=renamed", "note=Hello, world 1"], "");
    assert!(said.starts_with("ok  "), "{said}");
    let sent = server.times("POST", "/done");
    has(&flow(rig, &["run", "shop", "v=1", "note=Hello, world 1"], ""), "there is no button “Count letters”");

    // The same button, whose form goes to another site: not even asked about.
    shop_flow_anew(rig, &server);
    let posts = server.times("POST", "/done");
    let (said, asked) = through(rig, &["run", "shop", "v=elsewhere", "note=Hello, world 1"], "");
    has(&said, "error  nothing was done: button “Send” goes to http://localhost:");
    assert_eq!((asked, server.times("POST", "/done")), (0, posts));
    assert!(posts > sent);
    // A page that is another one.
    has(&flow(rig, &["run", "shop", "--from", "4"], ""), "error  nothing was done: button “Send” goes to");
    rig.web(&["open", &server.url("/twins")], None);
    has(&flow(rig, &["run", "shop", "--from", "4"], ""), "/twins, and this step is for 127.0.0.1:");
}

fn shop_flow_anew(rig: &mut dyn Drives, server: &Server) {
    flow(rig, &["delete", "shop"], "");
    shop_flow(rig, server);
}

/// One of several that are called the same is told by its card, or not at all.
fn flow_equals(rig: &mut dyn Drives) {
    let server = Server::start(shop);
    let page = rig.web(&["open", &server.url("/twins?v=1"), "--read"], None);
    allowed(rig, &["click", &mark(&page, " Book]", 1), "--until-text", "Booked Lily"]);
    has(&flow(rig, &["save", "book"], ""), "ok  saved book, 2 steps, v");
    has(&flow(rig, &["run", "book", "v=turned", "--find", "Booked"], ""), "\nBooked Lily");
    let said = flow(rig, &["run", "book", "v=gone"], "");
    has(&said, "there is no button “Book”, row “Room Lily”");
    has(&said, "nearest  e");
    // Nothing tells these two apart: not now, and not when one of them is left.
    rig.web(&["open", &server.url("/twins?v=1")], None);
    let page = page_of(rig);
    allowed(rig, &["click", &mark(&page, " Go]", 1)]);
    has(&flow(rig, &["save", "go"], ""), "note  nothing tells the element of step 2 from its equals, so a run stops there");
    for v in ["v=1", "v=single"] {
        has(&flow(rig, &["run", "go", v], ""), "button “Go” was one of 2 when this was saved, and nothing told them apart");
    }
    // One that was alone, of two that are there now.
    rig.web(&["open", &server.url("/twins?v=single")], None);
    let page = page_of(rig);
    allowed(rig, &["click", &mark(&page, " Go]", 0)]);
    has(&flow(rig, &["save", "alone"], ""), "ok  saved alone");
    has(&flow(rig, &["run", "alone", "v=1"], ""), "2 fit button “Go”, and nothing tells which is meant");
    has(&rig.web(&["read"], None), "Rooms");
    assert!(!page_of(rig).contains("Bare"), "nothing was clicked");
}

fn page_of(rig: &mut dyn Drives) -> String {
    rig.web(&["read"], None)
}

/// A login, then the button of a row; the password is nowhere.
fn flow_login(rig: &mut dyn Drives) {
    let server = Server::start(shop);
    login_by_hand(rig, &server, "8842");
    let saved = flow(rig, &["save", "pay", "--done-text", "Thank you"], "");
    has(&saved, "ok  saved pay, 5 steps, email, password (secret)");
    let input = format!("email=anna@example.test\npassword={SECRET}\n");
    let missing = flow(rig, &["run", "pay", "email=anna@example.test"], "");
    assert_eq!(missing, "error  missing password (secret); nothing was run");
    let (said, asked) = through(rig, &["run", "pay", "-", "--read"], &input);
    assert!(said.starts_with("ok  "), "{said}");
    has(&said, "Paid order 8842");
    // The password, the login and the payment, where the person is asked.
    assert!(asked == 0 || asked == 3, "{asked}");
    let first = flow(rig, &["run", "pay", "-"], &input);
    if asked > 0 {
        has(&first, "needs-permission p");
        has(&first, "step 3  type {password} into field “Password”: needs-permission\nsteps 4-5: not run\nnote  the rest never runs by itself");
    }
    assert_eq!(server.times("POST", "/pay"), if asked > 0 { 2 } else { 3 }, "each run once");
    // The person sees what else was typed, as ever.
    assert!(!rig.log().contains("sesame"), "{}", rig.log());
    let mut all = saved + &missing + &said + &first;
    for file in std::fs::read_dir(rig.file("data/web-flows")).unwrap() {
        all.push_str(&std::fs::read_to_string(file.unwrap().path()).unwrap());
    }
    assert!(!all.contains("sesame") && !all.contains("anna@"), "{all}");
}

fn login_by_hand(rig: &mut dyn Drives, server: &Server, order: &str) {
    let page = rig.web(&["open", &server.url("/login"), "--read"], None);
    allowed(rig, &["type", &mark(&page, " field Email", 0), "anna@example.test"]);
    allowed(rig, &["type", &mark(&page, " field Password", 0), SECRET]);
    allowed(rig, &["click", &mark(&page, " Sign in]", 0)]);
    let page = page_of(rig);
    let row = page.lines().find(|l| l.starts_with(order)).unwrap();
    allowed(rig, &["click", &mark(row, " Pay]", 0)]);
}

/// What a step ticked stays ticked where it is so already.
fn flow_ticked(rig: &mut dyn Drives) {
    let server = Server::start(shop);
    let page = rig.web(&["open", &server.url("/prefs?v=off"), "--read"], None);
    for name in [" check Newsletter", " check Sounds", " More"] {
        allowed(rig, &["click", &mark(&page, name, 0)]);
    }
    has(&flow(rig, &["save", "mail"], ""), "ok  saved mail, 4 steps, v");
    for (v, skipped) in [("v=off", 0), ("v=on", 3)] {
        let (said, _) = through(rig, &["run", "mail", v], "");
        assert!(said.starts_with("ok") && said.matches(" already, so it was not pressed").count() == skipped, "{v}: {said}");
        let page = page_of(rig);
        assert!(page.contains("check Newsletter: true") && page.contains("check Sounds: true") && page.contains("Quiet hours"), "{v}: {said}\n{page}");
    }
}

/// What an agent sent and was told.
struct Cost {
    began: Instant,
    commands: usize,
    read: usize,
}

impl Cost {
    fn new() -> Cost {
        Cost { began: Instant::now(), commands: 0, read: 0 }
    }

    fn add(&mut self, said: &str) {
        self.commands += 1;
        self.read += said.chars().count();
    }

    fn tell(self, what: &str) {
        println!("  COST {what}: {} commands, {} characters read, {:?}", self.commands, self.read, self.began.elapsed());
    }

    /// One command, with a `wait` for each question.
    fn one(&mut self, rig: &mut dyn Drives, words: &[&str]) -> String {
        let mut said = rig.web(words, None);
        self.add(&said);
        while said.starts_with("needs-permission") {
            assert!(rig.allows());
            let prompt = said.split_whitespace().nth(1).unwrap().to_string();
            said = rig.web(&["wait", &prompt], None);
            self.add(&said);
        }
        assert!(said.starts_with("ok"), "{words:?}: {said}");
        said
    }

    /// A batch, and the rest of it after each question.
    fn batch(&mut self, rig: &mut dyn Drives, list: &[String]) -> String {
        let mut left = list.to_vec();
        loop {
            let steps: Vec<_> = left
                .iter()
                .map(|line| {
                    let words = webbatch::split(line).unwrap();
                    webbatch::Step::new(&words, words.clone(), None).unwrap()
                })
                .collect();
            let said = webbatch::run(&steps, None, |step, timeout| Ok(rig.web(&step.words.iter().map(String::as_str).collect::<Vec<_>>(), timeout))).unwrap();
            self.add(&said);
            if !said.starts_with("needs-permission") {
                assert!(said.starts_with("ok"), "{said}");
                return said;
            }
            assert!(rig.allows());
            let done = said.lines().filter(|l| l.starts_with("step ") && !l.ends_with("not run")).count();
            left.drain(..done);
            left.insert(0, format!("wait {}", said.split_whitespace().nth(1).unwrap()));
        }
    }
}

/// What eight steps cost: one by one, as batches, and as a flow.
fn flow_costs(rig: &mut dyn Drives) {
    let server = Server::start(shop);
    let login = server.url("/login");
    let pay = |page: &str| mark(page.lines().find(|l| l.starts_with("8842")).unwrap(), " Pay]", 0);
    let mut cost = Cost::new();
    let page = cost.one(rig, &["open", &login, "--read"]);
    cost.one(rig, &["type", &mark(&page, " field Email", 0), "anna@example.test"]);
    cost.one(rig, &["type", &mark(&page, " field Password", 0), SECRET]);
    cost.one(rig, &["click", &mark(&page, " Sign in]", 0)]);
    let page = cost.one(rig, &["read"]);
    cost.one(rig, &["click", &pay(&page)]);
    let page = cost.one(rig, &["read"]);
    cost.one(rig, &["click", &mark(&page, " Send receipt]", 0), "--until-text", "Receipt sent"]);
    cost.one(rig, &["scroll", "bottom"]);
    cost.one(rig, &["press", "Escape"]);
    cost.tell("one by one");
    let saved = flow(rig, &["save", "receipt", "--done-text", "Receipt sent"], "");
    has(&saved, "ok  saved receipt, 8 steps");

    let mut cost = Cost::new();
    let page = cost.one(rig, &["open", &login, "--read"]);
    let page = cost.batch(rig, &[
        format!("type {} anna@example.test", mark(&page, " field Email", 0)),
        format!("type {} \"{SECRET}\"", mark(&page, " field Password", 0)),
        format!("click {} --read", mark(&page, " Sign in]", 0)),
    ]);
    // After a question the page is not read by itself.
    let page = if page.contains(" Pay]") { page } else { cost.one(rig, &["read"]) };
    let page = cost.batch(rig, &[format!("click {} --read", pay(&page))]);
    let page = if page.contains("Send receipt]") { page } else { cost.one(rig, &["read"]) };
    cost.batch(rig, &[format!("click {} --until-text \"Receipt sent\"", mark(&page, " Send receipt]", 0)), "scroll bottom".into(), "press Escape".into()]);
    cost.tell("as batches");

    let mut cost = Cost::new();
    let input = format!("email=anna@example.test\npassword={SECRET}\n");
    let mut said = flow(rig, &["run", "receipt", "-"], &input);
    cost.add(&said);
    while said.starts_with("needs-permission") {
        assert!(rig.allows());
        let hint: Vec<String> = said.rsplit("--wait ").next().unwrap().split_whitespace().take(3).map(String::from).collect();
        said = flow(rig, &["run", "receipt", "-", "--wait", &hint[0], "--from", &hint[2]], &input);
        cost.add(&said);
    }
    assert!(said.starts_with("ok  "), "{said}");
    cost.tell("as a flow");
}
