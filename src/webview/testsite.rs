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

/// A request: its method, path with the query, cookies and body.
pub struct Request {
    pub method: String,
    pub path: String,
    pub cookie: String,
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
    let (mut cookie, mut length) = (String::new(), 0);
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).unwrap_or(0) < 3 {
            break;
        }
        let (name, value) = line.split_once(':').unwrap_or_default();
        match name.to_ascii_lowercase().as_str() {
            "cookie" => cookie = value.trim().to_string(),
            "content-length" => length = value.trim().parse().unwrap_or(0),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    let _ = from.read_exact(&mut body);
    seen.lock().unwrap().push((method.clone(), path.clone()));
    let request = Request { method, path, cookie, body: String::from_utf8_lossy(&body).into_owned() };
    let (head, body) = answers(&request, port);
    let head = if head.is_empty() { "200 OK\r\nContent-Type: text/html; charset=utf-8".into() } else { head };
    let mut to = stream;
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

/// Pages whose pictures say nothing that the text lacks.
const NICE: [&str; 6] = [
    r#"<body style="margin:0"><canvas width=2000 height=1400 style="position:fixed;inset:0;width:100%;height:100%;pointer-events:none"></canvas><h1>Welcome</h1><p>Drawn behind the words.</p>"#,
    r#"<body style="margin:0"><img alt="" src="/dot.svg" style="width:900px;height:500px"><p>A hero that says it is only nice.</p>"#,
    r#"<body style="margin:0"><img alt="Two people at a desk" src="/dot.svg" style="width:900px;height:500px"><p>One with a description.</p>"#,
    r#"<body><h1>Shop</h1><img src="/dot.svg" style="width:120px;height:120px"><img src="/dot.svg" style="width:120px;height:120px"><canvas width=60 height=20></canvas><p>Small ones.</p>"#,
    r#"<body><canvas aria-label="Orders by month: 3, 5, 9" style="width:900px;height:500px"></canvas><p>A chart with its words.</p>"#,
    r#"<body style="margin:0"><canvas style="position:absolute;width:900px;height:500px"></canvas><h1 style="position:relative;padding:200px">Everything you need, in one place</h1>"#,
];

fn dot(r: &Request) -> (String, String) {
    match r.path.as_str() {
        "/dot.svg" => ("200 OK\r\nContent-Type: image/svg+xml".into(), r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="teal"/></svg>"#.into()),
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
fn leads(line: &str, (x, y): (f64, f64)) -> String {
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

    for n in 0..NICE.len() {
        rig.web(&["open", &server.url(&format!("/nice/{n}"))], None);
        let read = rig.web(&["read"], None);
        assert!(!read.contains("--ocr"), "{n}: {read}");
    }
}
