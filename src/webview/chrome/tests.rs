//! With a Chrome that runs, on pages of a small server here: `cargo test -p
//! nyx chrome -- --ignored`. The rules are the app's own (`browsing::Page`);
//! only the window is left out.

use super::*;
use crate::browsing::{Command, Effect, Engine as Kind, Page, Profile, Shared, Window as Opens, parse_command};
use crate::webview::browser::Dialog;
use crate::webview::compare::{self, Both};
use crate::webview::framecosts::{self, Costs};
use crate::webview::phoneshown;
use crate::webview::pointshown;
use crate::webview::pilotshown;
use crate::webview::testsite::{self, Drives, Folder, Request, Server, html};

#[path = "tests_apart.rs"]
mod apart;
#[path = "tests_dialogs.rs"]
mod dialogs;
#[path = "tests_more.rs"]
mod more;
#[path = "tests_pilot.rs"]
mod pilot;

const COMPLEX: &str = include_str!("../../../crates/nyx-sight/testdata/complex.html");

fn site(r: &Request, port: u16) -> (String, String) {
    let to = |to: &str| (format!("302 Found\r\nLocation: {to}"), String::new());
    match r.path.split('?').next().unwrap_or_default() {
        "/complex" => (String::new(), COMPLEX.into()),
        "/login" if r.method == "POST" => {
            let good = r.body.contains("password=open+sesame");
            if good {
                ("303 See Other\r\nLocation: /home\r\nSet-Cookie: sid=42; Max-Age=86400; Path=/; HttpOnly".into(), String::new())
            } else {
                html("wrong password")
            }
        }
        "/login" => html(r#"<form method=post action=/login><input name=user aria-label=User><input name=password type=password aria-label=Password><button>Sign in</button></form>"#),
        "/home" if r.cookie.contains("sid=42") => html("Welcome back, you are signed in"),
        "/home" => html("Please sign in"),
        "/links" => html(&format!(
            r#"<a href="/redirect-file">to a file</a><br><a href="/redirect-web">to the web</a><br><a href="file:///etc/hosts">file</a><br>
            <a href="nyxtest:hello">app</a><br><a href="http://localhost:{port}/home">other site</a><br>
            <button onclick="location.href='file:///etc/hosts'">script file</button><button onclick="location.href='chrome://version'">script chrome</button>
            <button onclick="location.href='nyxtest:hello'">script app</button><a href="/second" target=_blank>new window</a>
            <button onclick="window.open('/second')">script window</button><button onclick="window.open('about:blank')">empty window</button>
            <a href="/second" target=_blank rel=opener>window with opener</a>"#
        )),
        "/redirect-file" => to("file:///etc/hosts"),
        "/redirect-web" => to("/second"),
        "/second" => html("The second page"),
        "/post" if r.method == "POST" => html(&format!("Sent: {}", r.body)),
        "/post" => html(r#"<form method=post action=/post><input name=q aria-label=Question><button>Send</button></form>
            <form method=post action=/post target=_blank><input type=hidden name=w value=1><button>Send to a window</button></form>"#),
        "/files" => html(r#"<input type=file aria-label=Upload onchange="this.files[0].text().then(t => out.textContent = this.files[0].name + ' has ' + t)"><p id=out></p>
            <a href=/report.csv>Report</a> <a href=/slow.csv>Slow report</a><button onclick="setTimeout(() => location.href='/report.csv', 3500)">later</button>"#),
        "/self-download" => html("<p>Here it comes</p><script>onload = () => setTimeout(() => location.href='/report.csv', 1200)</script>"),
        "/report.csv" => ("200 OK\r\nContent-Type: text/csv\r\nContent-Disposition: attachment; filename=\"report.csv\"".into(), "a,b\n1,2\n".into()),
        "/slow.csv" => {
            std::thread::sleep(Duration::from_millis(900));
            ("200 OK\r\nContent-Type: text/csv\r\nContent-Disposition: attachment; filename=\"slow.csv\"".into(), "a\n".into())
        }
        "/dialogs" => html(r#"<button onclick="out.textContent = 'got ' + confirm('Delete everything?')">confirm</button>
            <button onclick="alert('Hello there'); out.textContent = 'after alert'">alert</button>
            <button onclick="out.textContent = 'got ' + prompt('Your name?', 'x')">prompt</button><p id=out></p>"#),
        "/asks" => html(r#"<p id=out></p><script>
            const say = (t) => { const p = document.createElement('p'); p.textContent = t; out.append(p); };
            navigator.geolocation.getCurrentPosition(() => say('place given'), (e) => say('place refused ' + e.code));
            navigator.mediaDevices?.getUserMedia({ video: true }).then(() => say('camera given'), (e) => say('camera refused ' + e.name));
            navigator.mediaDevices?.getUserMedia({ audio: true }).then(() => say('microphone given'), (e) => say('microphone refused ' + e.name));
            Notification.requestPermission().then((p) => say('notifications ' + p));
            say('devices ' + ['bluetooth', 'usb', 'hid', 'serial'].filter((d) => d in navigator).join() + ('showOpenFilePicker' in window ? ' files' : ''));
            </script>"#),
        "/where" => html(r#"<div id=box style="position:absolute;left:300px;top:200px;width:60px;height:40px;background:#c33"></div>
            <input id=field aria-label=Field style="position:absolute;left:20px;top:300px;width:300px"><pre id=out style="position:absolute;top:340px"></pre>
            <div style="height:4000px"></div><script>
            addEventListener('mousedown', (e) => out.textContent = `${e.target.id || 'none'} ${e.clientX},${e.clientY} b${e.button} d${e.detail}`);
            addEventListener('keydown', (e) => document.title = `${e.key} ${e.code} ${e.keyCode} ${e.metaKey}`);
            </script>"#),
        "/frames" => html(&format!(r#"<iframe src="http://localhost:{port}/files" width=500 height=300></iframe>"#)),
        "/parts" => html(PARTS),
        "/long" => html(&long()),
        "/ticks" => html("<h1 id=n>0</h1><script>let n = 0; const f = () => { document.getElementById('n').textContent = ++n; requestAnimationFrame(f); }; f();</script>"),
        path => more::answer(path, port).unwrap_or(("404 Not Found\r\nContent-Type: text/plain".into(), "nothing here".into())),
    }
}

/// A page with all that `read --main` tells apart, and states without words.
const PARTS: &str = r##"<header><nav><a href="/second">Home</a><a href="/second" aria-current=page>Orders</a></nav></header>
    <div role=navigation>Menu words</div>
    <main><nav>Bread crumbs</nav><h1>The order</h1><p>Khách sạn <a href="/second">Hà Nội</a> đã đặt</p>
    <button id=fold aria-expanded=false onclick="this.setAttribute('aria-expanded', 'true'); more.hidden = false">Details</button><p id=more hidden>All the details</p>
    <button disabled>Pay</button><button disabled aria-label="Only a picture"></button><input disabled aria-label=Code value=X1>
    <button aria-pressed=true>Bold</button><button aria-pressed=false>Italic</button>
    <div role=tab aria-selected=true>First tab</div><div role=tab aria-selected=false>Second tab</div>
    <input aria-label=Email aria-invalid=true value=me><input aria-label=Name required>
    <details><summary>Fold</summary>Folded words</details><table><tr aria-selected=true><td>Row<td>one</tr><tr><td>Row<td>two</tr></table>
    <aside>Ads beside it</aside><aside>Filter <input aria-label=Filter></aside><footer>Footer of it</footer></main>
    <aside style="position:fixed;left:0;bottom:0;width:80px;height:80px">Chat</aside><footer>Company words</footer>
    <div id=cover style="display:none;position:fixed;inset:0;background:#0008"><div style="position:absolute;left:300px;top:200px;width:400px;height:300px;background:#fff">Really delete? <button>Yes</button></div></div>
    <dialog id=box>Spoken for <button>Close</button></dialog>"##;

/// A page of three parts, most of it its article, and the longest marks.
fn long() -> String {
    let links = |n: usize, what: &str| (0..n).map(|i| format!("<li><a href='/second?{what}{i}'>{what} number {i}</a>")).collect::<String>();
    let text: String = (0..700)
        .map(|i| format!("<p>Paragraph {i} tells of surfaces, <a href='/second?{i}'>formats</a> and the modes a window can present them in, one after the other, until all are told.</p>"))
        .collect();
    let states = "aria-expanded=true aria-pressed=mixed aria-invalid=true aria-selected=true aria-current=page";
    format!(
        "<nav><ul>{}</ul></nav><article><h1>Surfaces</h1><button id=go onclick=\"out.textContent = 'Now 3 results'\">Count</button><p id=out>Not counted</p>{text}
         <button {states}>{}</button><input {states} aria-label='{}' value='{}'></article><aside><ul>{}</ul></aside><footer>Company words</footer>",
        links(200, "Menu"), "漢".repeat(300), "漢".repeat(300), "漢".repeat(900), links(200, "Related")
    )
}

/// A pane without its window: the page's rules, the tab, and what goes to and
/// fro between them as `App::browser_events` and `App::web_effects` do it.
struct Rig {
    page: Page,
    tab: Handle,
    told: Receiver<Told>,
    ticket: u64,
    replies: HashMap<u64, String>,
    folder: Folder,
    engine: Engine,
    /// The Chrome is another rig's.
    guest: bool,
    /// What came by that is no event of the page.
    shapes: Vec<String>,
    lists: Vec<List>,
    copied: Vec<String>,
    carets: Vec<[f64; 4]>,
    /// The person's dialogs that wait for an answer.
    dialogs: Vec<(u64, String)>,
    /// What the comparison asked of the page past NyX's rules.
    own: Option<Result<Vec<u8>, String>>,
    /// What came for Pilot, and the view the page is seen in then.
    pilot: Vec<Event>,
    view: Option<pilotshown::Stage>,
}

/// The tag of that.
const OWN: u64 = 9_999_998;

impl Drop for Rig {
    fn drop(&mut self) {
        if !self.guest {
            self.engine.quit();
        }
    }
}

impl Rig {
    fn new() -> Rig {
        let folder = Folder::new();
        let engine = Engine::new(folder.0.join("chrome"));
        Rig::with(folder, engine)
    }

    /// The same, with a page that is apart from the profile.
    fn alone() -> Rig {
        let folder = Folder::new();
        let engine = Engine::new(folder.0.join("chrome"));
        Rig::within(folder, engine, Some(Arc::default()))
    }

    fn with(folder: Folder, engine: Engine) -> Rig {
        Rig::within(folder, engine, None)
    }

    /// One whose page is in `context`.
    fn within(folder: Folder, engine: Engine, context: Option<Arc<Context>>) -> Rig {
        let (tx, told) = mpsc::channel();
        let tx = Mutex::new(tx);
        let tab = start(engine.clone(), context, 1, move |t| drop(lock(&tx).send(t))).unwrap();
        tab.tx.send(Msg::Size { width: 1000.0, height: 700.0 }).unwrap();
        let page = Page::new(Profile::Agent, Some("claude".into()), &Shared::default()).on(Kind::Chrome);
        Rig { page, tab, told, ticket: 0, replies: HashMap::new(), folder, engine, guest: false, shapes: vec![], lists: vec![], copied: vec![], carets: vec![], dialogs: vec![], own: None, pilot: vec![], view: None }
    }

    fn send(&self, msg: Msg) {
        self.tab.tx.send(msg).unwrap();
    }

    fn effects(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Reply { ticket, text } => drop(self.replies.insert(ticket, text)),
                Effect::Load(url) => self.send(Msg::Load { url, made: false }),
                Effect::Made(url) => self.send(Msg::Load { url, made: true }),
                Effect::Back => self.send(Msg::Back),
                Effect::Forward => self.send(Msg::Forward),
                Effect::Reload => self.send(Msg::Reload),
                Effect::Stop => self.send(Msg::Stop),
                Effect::Eval { tag, script, gesture } => self.send(Msg::Eval { tag, script, gesture }),
                Effect::Halt => self.send(Msg::Halt),
                Effect::Shot { tag } => self.send(Msg::Shot { tag }),
                Effect::Make { tag, work } => {
                    let made = work.run();
                    let effects = self.page.made(tag, made, |file, png| std::fs::write(file, png).is_ok(), Instant::now());
                    self.effects(effects);
                }
                Effect::Watch { tag, wait } => self.tab.live.watch(Some((tag, wait))),
                Effect::Unwatch => self.tab.live.watch(None),
                Effect::Files { id, files } => self.send(Msg::FilesAnswer { id, files: files.unwrap_or_default() }),
                Effect::Download { id, go: false } => self.send(Msg::DownloadCancel { id }),
                Effect::Download { id, go: true } => self.send(Msg::DownloadTo { id, path: self.folder.0.join(format!("saved-{id}")) }),
                Effect::Guard(hosts) => assert_eq!(hosts, None, "nothing to hold Chrome's pages to"),
                Effect::Form(form) => assert_eq!(form, None),
                Effect::OpenSystem(url) => panic!("opens {url} elsewhere"),
                Effect::Permit { .. } | Effect::Acts | Effect::ActsInside | Effect::Redraw => {}
            }
        }
        assert_eq!(self.page.view().prompt, None, "nobody is asked anything");
    }

    fn look(&mut self) {
        let state = lock(&self.tab.state).clone();
        let effects = self.page.changed(state, Instant::now());
        self.effects(effects);
    }

    fn event(&mut self, event: Event) {
        let now = Instant::now();
        let effects = match event {
            Event::Changed(_) => return self.look(),
            Event::Committed(_) => {
                self.look();
                self.page.committed(now)
            }
            Event::Ready { since, .. } => {
                self.look();
                self.page.ready(since, now)
            }
            Event::Finished(_) => {
                self.look();
                self.page.finished(now)
            }
            Event::Failed { url, failure, .. } => self.page.failed(url, failure, now),
            Event::Refused { url, why, .. } => self.page.refused(&url, &why, now),
            Event::Kept { why, .. } | Event::Unsent { why, .. } => {
                self.look();
                self.page.kept(&why, now)
            }
            Event::Evaluated { tag: OWN, result, .. } => return self.own = Some(result.map(String::into_bytes)),
            Event::Shot { tag: OWN, taken, .. } => return self.own = Some(taken.and_then(|taken| taken.file()).map(Arc::unwrap_or_clone).ok_or("no picture".into())),
            Event::PilotSees { .. } => return self.pilot.push(event),
            Event::Evaluated { tag, .. } if tag >= pilotshown::TAG => return self.pilot.push(event),
            Event::Evaluated { tag, result, .. } => {
                let fetching = lock(&self.tab.state).fetching.clone();
                self.page.fetches(fetching);
                self.page.evaluated(tag, result, now)
            }
            Event::Points { n, points, .. } => self.page.points_now(n, points, now),
            Event::Holds { tag, idle, .. } => {
                self.look();
                self.page.holds(tag, idle, now)
            }
            Event::NewTab { url, asked, .. } => match self.page.new_window(&url, asked, now) {
                Opens::Here(effects) => effects,
                Opens::Tab(_) => panic!("a tab for an agent's page"),
            },
            Event::DownloadBegan { id, began, .. } => {
                self.page.began(id, began);
                vec![]
            }
            Event::DownloadAsked { id, host, name, foreign, began, .. } => match self.page.download(id, &name, &host, foreign, began, now) {
                Some(effects) => effects,
                None => vec![Effect::Download { id, go: true }],
            },
            Event::DownloadDone { id, path, .. } => self.page.downloaded(id, Ok(&path), now),
            Event::DownloadFailed { id, why, .. } => self.page.downloaded(id, Err(&why), now),
            Event::DialogAsked { id, kind: Dialog::Leave, .. } => {
                self.send(Msg::DialogAnswer { id, answer: Answer::Ok });
                vec![]
            }
            Event::DialogAsked { id, kind, message, default, .. } => match self.page.answers(kind, &message, &default, now) {
                Some((answer, effects)) => {
                    self.send(Msg::DialogAnswer { id, answer });
                    effects
                }
                None => {
                    self.dialogs.push((id, message));
                    vec![]
                }
            },
            Event::Shot { tag, taken, .. } => self.page.shot(tag, taken, now),
            Event::Moved { tag, moved, .. } => self.page.moved(tag, moved, now),
            Event::FilesAsked { id, host, many, folders, .. } => self.page.files_asked(id, &host, many, folders, crate::browsing::sendable, now),
            other => panic!("{other:?}"),
        };
        self.effects(effects);
    }

    /// Lets things happen until `done` answers, at the most for `limit`.
    fn until<T>(&mut self, limit: Duration, mut done: impl FnMut(&mut Rig) -> Option<T>) -> Option<T> {
        let by = Instant::now() + limit;
        loop {
            if let Some(done) = done(self) {
                return Some(done);
            }
            let now = Instant::now();
            if now >= by {
                return None;
            }
            if self.page.wake().is_some_and(|at| at <= now) {
                self.look();
                let effects = self.page.tick(now);
                self.effects(effects);
            }
            match self.told.recv_timeout(Duration::from_millis(10)) {
                Ok(Told::Event(event)) => self.event(event),
                Ok(Told::Shape(shape)) => self.shapes.push(shape),
                Ok(Told::List(list)) => self.lists.push(list),
                Ok(Told::Copied(text)) => self.copied.push(text),
                Ok(Told::Caret(at)) => self.carets.push(at),
                Ok(Told::Picture) | Err(_) => {}
            }
        }
    }

    /// Runs `nyx web` with these words, and gives its reply.
    fn web(&mut self, words: &[&str]) -> String {
        self.web_for(words, None)
    }

    fn web_for(&mut self, words: &[&str], timeout: Option<Duration>) -> String {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        let command = parse_command(&words).unwrap();
        self.look();
        self.ticket += 1;
        let ticket = self.ticket;
        let effects = self.page.command(ticket, "claude", command, timeout, Instant::now());
        self.effects(effects);
        let said = self.until(Duration::from_secs(20), |rig| rig.replies.remove(&ticket)).unwrap_or_else(|| panic!("no reply to {words:?}"));
        println!("{words:?}\n    {}", said.replace('\n', "\n    "));
        said
    }

    /// The reference `read` gives what is called `name`.
    fn reference(&mut self, name: &str) -> String {
        let text = self.web(&["read"]);
        let of = |mark: &str| {
            let (id, rest) = mark.split_once(' ')?;
            let named = rest.split(']').next()?;
            (named == name || named.strip_prefix("field ") == Some(name)).then(|| id.to_string())
        };
        text.split('[').skip(1).find_map(of).unwrap_or_else(|| panic!("no {name:?} in {text}"))
    }

    fn click(&mut self, name: &str) -> String {
        let at = self.reference(name);
        self.web(&["click", &at])
    }

    fn eval(&mut self, script: &str) -> String {
        self.send(Msg::Eval { tag: 9_999_999, script: script.into(), gesture: false });
        let by = Instant::now() + Duration::from_secs(5);
        while Instant::now() < by {
            match self.told.recv_timeout(Duration::from_millis(50)) {
                Ok(Told::Event(Event::Evaluated { tag: 9_999_999, result, .. })) => return result.unwrap(),
                Ok(Told::Event(event)) => self.event(event),
                Ok(Told::List(list)) => self.lists.push(list),
                Ok(Told::Copied(text)) => self.copied.push(text),
                Ok(Told::Shape(shape)) => self.shapes.push(shape),
                Ok(Told::Caret(at)) => self.carets.push(at),
                _ => {}
            }
        }
        panic!("no answer to {script}");
    }

    fn pass(&mut self, ms: u64) {
        self.until(Duration::from_millis(ms), |_| None::<()>);
    }
}

/// Runs `test` on a page of the profile and on one that is apart from it: what
/// Chrome is told once does not hold in both.
fn in_both(test: fn(Rig)) {
    [Rig::new, Rig::alone].into_iter().for_each(|rig| test(rig()));
}

fn starts(text: &str, with: &str) {
    assert!(text.starts_with(with), "{with:?} in {text}");
}

fn has(text: &str, what: &str) {
    assert!(text.contains(what), "{what:?} in {text}");
}

#[test]
#[ignore = "needs a browser"]
fn an_agent_reads_and_goes_through_the_history_as_in_webkit() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    let said = rig.web(&["open", &server.url("/links")]);
    starts(&said, "ok  “Test”");
    has(&said, "note  this page is in Chrome");
    starts(&rig.web(&["back"]), "error  there is no page before this one");
    starts(&rig.click("to the web"), "ok");
    has(&rig.web(&["read"]), "The second page");
    starts(&rig.web(&["back"]), "ok");
    has(&rig.web(&["read"]), "to the web");
    starts(&rig.web(&["forward"]), "ok");
    starts(&rig.web(&["reload"]), "ok");
    has(&rig.web(&["status"]), "/second, claude drives\nnote  this page is in Chrome");
    // A site it never was at is not asked about.
    starts(&rig.web(&["open", &format!("http://localhost:{}/home", server.port)]), "ok");
    let shot = rig.folder.0.join("a.png");
    starts(&rig.web(&["shot", shot.to_str().unwrap()]), "ok");
    assert_eq!(crate::webmarks::png_size(&std::fs::read(&shot).unwrap()), Some((2000, 1400)));
}

#[test]
#[ignore = "needs a browser"]
fn a_page_leads_nowhere_but_to_the_web() {
    in_both(leads_nowhere_else);
}

fn leads_nowhere_else(mut rig: Rig) {
    let server = Server::start(site);
    for name in ["to a file", "file", "app", "script file", "script chrome", "script app"] {
        rig.web(&["open", &server.url("/links")]);
        let mut said = rig.click(name);
        if !said.contains("does not open") {
            rig.pass(400);
            said.push_str(&rig.web(&["status"]));
        }
        println!("== {name}: {said}");
        assert_eq!(rig.eval("location.pathname"), "/links", "{name}");
        if name != "script file" && name != "script chrome" {
            has(&said, "does not open");
        }
    }
    let said = rig.web(&["open", "file:///etc/hosts"]);
    starts(&said, "error  only http and https");
    // Not even when the rules are left out.
    rig.send(Msg::Load { url: "file:///etc/hosts".into(), made: false });
    rig.pass(500);
    assert_eq!(rig.eval("location.pathname"), "/links");
}

#[test]
#[ignore = "needs a browser"]
fn a_window_opens_in_the_same_pane() {
    in_both(opens_windows_in_place);
}

fn opens_windows_in_place(mut rig: Rig) {
    let server = Server::start(site);
    for name in ["new window", "window with opener", "script window"] {
        rig.web(&["open", &server.url("/links")]);
        starts(&rig.click(name), "ok");
        has(&rig.web(&["read"]), "The second page");
    }
    assert_eq!(server.times("GET", "/second"), 3, "each once, by the pane alone");
    rig.web(&["open", &server.url("/links")]);
    rig.click("empty window");
    rig.pass(3500);
    has(&rig.web(&["status"]), "empty window, which NyX does not show");
    rig.web(&["open", &server.url("/post")]);
    let said = rig.click("Send to a window");
    rig.pass(500);
    has(&(said + &rig.web(&["status"])), "cannot send a form to a new window");
    assert_eq!(server.times("POST", "/post"), 0);
}

#[test]
#[ignore = "needs a browser"]
fn a_form_is_sent_without_a_question_and_only_once() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/post")]);
    let field = rig.reference("Question");
    starts(&rig.web(&["type", &field, "how"]), "ok");
    starts(&rig.click("Send"), "ok");
    has(&rig.web(&["read"]), "Sent: q=how");
    has(&rig.web(&["reload"]), "would send the form again");
    // Nor by the page's own doing.
    rig.eval("location.reload(); ''");
    rig.pass(600);
    starts(&rig.web(&["back"]), "ok");
    rig.web(&["forward"]);
    assert_eq!(server.times("POST", "/post"), 1);
}

/// Whether the process is there, also as one that ended and was not asked.
fn runs(pid: u32) -> bool {
    // SAFETY: signal 0 is none; it only asks.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[test]
#[ignore = "needs a browser"]
fn quitting_leaves_no_chrome_behind() {
    // Files that begin and then take for ever, one at once and one after its
    // first bytes.
    let server = Server::start(|r, _| {
        let file = |name: &str| format!("200 OK\r\nContent-Type: text/csv\r\nContent-Disposition: attachment; filename=\"{name}\"");
        match r.path.as_str() {
            "/long.csv" => (format!("{}\r\nContent-Length: 9000000", file("long.csv")), "a,b\n".repeat(20_000)),
            "/done.csv" => (file("done.csv"), "a,b\n1,2\n".into()),
            _ => html("<a href=/long.csv>Long</a> <a href=/done.csv>Done</a>"),
        }
    });
    // Right after the click, in the middle, and with a Chrome that hangs.
    for (rests, hangs, apart) in [(0, false, false), (700, false, false), (0, true, false), (0, false, true), (700, false, true)] {
        let mut rig = if apart { Rig::alone() } else { Rig::new() };
        rig.web(&["open", &server.url("/")]);
        rig.click("Done");
        starts(&rig.web(&["wait", "p1"]), "ok  saved ");
        let link = rig.reference("Long");
        rig.send(Msg::Eval { tag: 1, script: format!("document.querySelector('a').click(); '{link}'"), gesture: true });
        rig.pass(rests);
        let pid = rig.engine.pid().unwrap();
        if hangs {
            // SAFETY: stops the process this test started.
            unsafe { libc::kill(pid as i32, libc::SIGSTOP) };
        }
        let began = Instant::now();
        rig.engine.quit();
        let took = began.elapsed();
        println!("quit after {rests} ms, hangs: {hangs}, apart: {apart}: {took:?}");
        assert!(!runs(pid) && took < Duration::from_millis(3200), "{took:?}");
        // Once there was a context Chrome takes near two seconds to go, whatever is
        // done to that before.
        assert!(took < Duration::from_millis(if apart { 2600 } else { 1500 }) || hangs, "{took:?}");
        let left: Vec<_> = std::fs::read_dir(rig.folder.0.join("chrome/downloads")).unwrap().flatten().map(|f| f.path()).collect();
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(std::fs::read_dir(&rig.folder.0).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("saved-")).count(), 1);
    }
}

fn sign_in(rig: &mut Rig, server: &Server) {
    rig.web(&["open", &server.url("/login")]);
    let (user, password) = (rig.reference("User"), rig.reference("Password"));
    starts(&rig.web(&["type", &user, "me"]), "ok");
    starts(&rig.web(&["type", &password, "open sesame"]), "ok");
    let log: Vec<String> = rig.page.view().log.iter().map(|l| l.text.clone()).collect();
    assert!(!log.iter().any(|l| l.contains("sesame")), "{log:?}");
    starts(&rig.click("Sign in"), "ok");
    has(&rig.web(&["read"]), "you are signed in");
}

#[test]
#[ignore = "needs a browser"]
fn a_login_outlives_chrome_and_goes_with_the_profile() {
    use std::os::unix::fs::PermissionsExt;
    let server = Server::start(site);
    let mut rig = Rig::new();
    sign_in(&mut rig, &server);
    let dir = rig.folder.0.join("chrome");
    assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    // Another NyX is told, and does no harm.
    let other = Engine::new(dir.clone());
    let (tx, _rx) = mpsc::channel();
    let why = other.open(Viewport::default(), None, tx).err().unwrap();
    assert_eq!(why, super::super::engine::IN_USE);
    let before = rig.engine.pid();
    rig.engine.stop();
    rig.pass(200);
    assert_eq!(rig.engine.pid(), None);
    starts(&rig.web(&["open", &server.url("/home")]), "ok");
    assert_ne!(rig.engine.pid(), before);
    has(&rig.web(&["read"]), "you are signed in");
    rig.engine.delete_profile().unwrap();
    rig.pass(200);
    assert!(!rig.engine.has_profile());
    rig.web(&["open", &server.url("/home")]);
    has(&rig.web(&["read"]), "Please sign in");
}

#[test]
#[ignore = "needs a browser"]
fn a_crash_is_told_and_the_page_loads_again() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/second")]);
    let pid = rig.engine.pid().unwrap() as i32;
    // SAFETY: the Chrome this test started.
    unsafe { libc::kill(pid, libc::SIGKILL) };
    rig.pass(1500);
    assert!(*lock(&rig.tab.dead));
    assert!(matches!(rig.page.view().shown, crate::browsing::Shown::Failed { failure: Failure::Other(why), .. } if why == STOPPED));
    has(&rig.web(&["read"]), STOPPED);
    starts(&rig.web(&["reload"]), "ok");
    has(&rig.web(&["read"]), "The second page");
}

#[test]
#[ignore = "needs a browser"]
fn files_go_and_come_only_with_a_command() {
    in_both(files_need_a_command);
}

fn files_need_a_command(mut rig: Rig) {
    let server = Server::start(site);
    let file = rig.folder.0.join("note.txt");
    std::fs::write(&file, "hello").unwrap();
    rig.web(&["open", &server.url("/files")]);
    let field = rig.reference("Upload");
    has(&rig.web(&["click", &field]), "only the person can choose");
    has(&rig.web(&["click", &field, "--file", file.to_str().unwrap()]), "gave “note.txt” to 127.0.0.1");
    has(&rig.web(&["wait", "--text", "note.txt has hello"]), "ok");
    // Downloads: one led to by a click, and one of a slow server.
    let said = rig.click("Report");
    starts(&said, "ok  downloading “report.csv”; nyx web wait p1");
    let said = rig.web(&["wait", "p1"]);
    starts(&said, "ok  saved ");
    assert_eq!(std::fs::read_to_string(said.lines().next().unwrap().trim_start_matches("ok  saved ")).unwrap(), "a,b\n1,2\n");
    let marks = std::process::Command::new("/usr/bin/xattr").arg(said.lines().next().unwrap().trim_start_matches("ok  saved ")).output().unwrap();
    has(&String::from_utf8_lossy(&marks.stdout), "com.apple.quarantine");
    starts(&rig.click("Slow report"), "ok  downloading “slow.csv”");
    starts(&rig.web(&["wait", "p2"]), "ok  saved ");
    // What the page starts by itself is refused, and told.
    starts(&rig.web(&["open", &server.url("/self-download")]), "ok");
    rig.pass(2500);
    has(&rig.web(&["status"]), "the page sent “report.csv” by itself, so it was not saved");
    let kept: Vec<_> = std::fs::read_dir(rig.folder.0.join("chrome/downloads")).unwrap().flatten().map(|f| f.path()).collect();
    assert!(kept.is_empty(), "{kept:?}");
}

#[test]
#[ignore = "needs a browser"]
fn a_frame_of_another_site_is_held_to_the_same() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/frames")]);
    rig.pass(300);
    // The upload field in the frame: a chooser opens, and nobody sees one.
    rig.send(Msg::Input(Input::Press { x: 40.0, y: 20.0, button: Button::Left, clicks: 1, mods: Mods::default() }));
    rig.send(Msg::Input(Input::Release { x: 40.0, y: 20.0, button: Button::Left, clicks: 1, mods: Mods::default() }));
    rig.pass(700);
    has(&rig.web(&["status"]), "the page asked for a file");
}

#[test]
#[ignore = "needs a browser"]
fn dialogs_do_not_hold_an_agent_up_and_wait_for_the_person() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/dialogs")]);
    has(&rig.click("confirm"), "the page asked “Delete everything?”; cancelled");
    has(&rig.web(&["read"]), "got false");
    has(&rig.click("alert"), "the page said “Hello there”");
    has(&rig.web(&["read"]), "after alert");
    has(&rig.click("prompt"), "the page asked “Your name?”; cancelled");
    has(&rig.web(&["read"]), "got null");
    // Taken over, the person answers.
    let effects = rig.page.take_over(Instant::now());
    rig.effects(effects);
    starts(&rig.web(&["read"]), "paused");
    let at = rig.eval("const b = document.querySelector('button').getBoundingClientRect(); `${b.x + 5},${b.y + 5}`");
    let (x, y) = at.split_once(',').map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap())).unwrap();
    rig.send(Msg::Input(Input::Press { x, y, button: Button::Left, clicks: 1, mods: Mods::default() }));
    rig.send(Msg::Input(Input::Release { x, y, button: Button::Left, clicks: 1, mods: Mods::default() }));
    let (id, says) = rig.until(Duration::from_secs(3), |rig| rig.dialogs.pop()).unwrap();
    assert_eq!(says, "Delete everything?");
    rig.send(Msg::DialogAnswer { id, answer: Answer::Ok });
    rig.pass(200);
    assert_eq!(rig.eval("out.textContent"), "got true");
    let effects = rig.page.hand_back(Instant::now());
    rig.effects(effects);
    starts(&rig.web(&["wait"]), "resumed");
    has(&rig.web(&["read"]), "got true");
}

#[test]
#[ignore = "needs a browser"]
fn a_page_gets_nothing_of_this_mac() {
    in_both(gets_nothing_of_this_mac);
}

fn gets_nothing_of_this_mac(mut rig: Rig) {
    let server = Server::start(site);
    rig.web(&["open", &server.url("/asks")]);
    rig.web(&["wait", "--text", "microphone"]);
    let text = rig.web(&["read"]);
    for what in ["place refused 1", "camera refused NotAllowedError", "microphone refused NotAllowedError", "notifications denied"] {
        has(&text, what);
    }
    assert!(!text.contains("given") && !text.contains("bluetooth") && !text.contains(" files"), "{text}");
}

#[test]
#[ignore = "needs a browser"]
fn what_the_person_does_lands_where_they_see_it() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/where")]);
    let click = |rig: &mut Rig, x, y| {
        rig.send(Msg::Input(Input::Move { x, y, held: Button::None, mods: Mods::default() }));
        rig.send(Msg::Input(Input::Press { x, y, button: Button::Left, clicks: 1, mods: Mods::default() }));
        rig.send(Msg::Input(Input::Release { x, y, button: Button::Left, clicks: 1, mods: Mods::default() }));
        rig.pass(150);
    };
    // The view counts in points, which are the page's pixels, on any screen.
    click(&mut rig, 301.0, 201.0);
    assert_eq!(rig.eval("out.textContent"), "box 301,201 b0 d1");
    click(&mut rig, 299.0, 201.0);
    assert_eq!(rig.eval("out.textContent"), "none 299,201 b0 d1");
    // Zoomed to twice its size, the same place of the page is twice as far.
    rig.send(Msg::Zoom(2.0));
    rig.pass(300);
    assert_eq!(rig.eval("`${innerWidth}x${innerHeight}`"), "500x350");
    click(&mut rig, 602.0, 402.0);
    assert_eq!(rig.eval("out.textContent"), "box 301,201 b0 d1");
    rig.send(Msg::Zoom(1.0));
    // Another size.
    rig.send(Msg::Size { width: 640.0, height: 480.0 });
    rig.pass(300);
    assert_eq!(rig.eval("`${innerWidth}x${innerHeight}`"), "640x480");
    click(&mut rig, 340.0, 230.0);
    assert_eq!(rig.eval("out.textContent"), "box 340,230 b0 d1");
    // Text, an input method, keys, the clipboard.
    click(&mut rig, 60.0, 310.0);
    let key = |key: &str, code, number, text: &str, commands: &[&str]| {
        KeyPress { key: key.into(), code, number, text: text.into(), commands: commands.iter().map(|c| c.to_string()).collect(), ..KeyPress::default() }
    };
    let press = |rig: &mut Rig, k: KeyPress| {
        rig.send(Msg::Input(Input::Key(k.clone())));
        rig.send(Msg::Input(Input::KeyUp(k)));
    };
    press(&mut rig, key("a", "KeyA", 65, "a", &[]));
    for text in ["t", "ti", "tiê", "tiế", "tiếng"] {
        rig.send(Msg::Input(Input::Compose { text: text.into(), from: text.encode_utf16().count(), to: text.encode_utf16().count() }));
    }
    rig.pass(200);
    assert_eq!(rig.eval("field.value"), "atiếng");
    rig.send(Msg::Input(Input::Text("tiếng Việt".into())));
    rig.pass(200);
    assert_eq!(rig.eval("field.value"), "atiếng Việt");
    press(&mut rig, key("Backspace", "Backspace", 8, "", &["deleteBackward"]));
    press(&mut rig, key("ArrowLeft", "ArrowLeft", 37, "", &["moveToBeginningOfLine"]));
    rig.pass(200);
    assert_eq!(rig.eval("`${field.value}|${field.selectionStart}|${document.title}`"), "atiếng Việ|0|ArrowLeft ArrowLeft 37 false");
    press(&mut rig, key("a", "KeyA", 65, "", &["selectAll"]));
    rig.send(Msg::Copy { cut: true });
    assert_eq!(rig.until(Duration::from_secs(2), |rig| rig.copied.pop()).as_deref(), Some("atiếng Việ"));
    assert_eq!(rig.eval("field.value"), "");
    rig.send(Msg::Paste("dán".into()));
    rig.pass(200);
    assert_eq!(rig.eval("field.value"), "dán");
    // The wheel.
    rig.send(Msg::Input(Input::Wheel { x: 300.0, y: 100.0, dx: 0.0, dy: -120.0, mods: Mods::default() }));
    rig.pass(700);
    assert_eq!(rig.eval("String(scrollY)"), "120");
}

#[test]
#[ignore = "needs a browser"]
fn a_complex_page_works_with_the_same_commands() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    let said = rig.web(&["open", &server.url("/complex")]);
    starts(&said, "ok  “Orders”");
    let marks = rig.folder.0.join("m.png");
    starts(&rig.web(&["shot", "--marks", marks.to_str().unwrap()]), "ok");
    starts(&rig.web(&["scroll", "2"]), "ok");
    starts(&rig.web(&["click", "--at", "300,300"]), "ok");
}

impl Rig {
    /// Runs `nyx web batch` with these steps.
    fn batch(&mut self, list: &[&str]) -> String {
        let step = |line: &&str| {
            let words = crate::webbatch::split(line).unwrap();
            crate::webbatch::Step::new(&words, words.clone(), None).unwrap()
        };
        let steps: Vec<_> = list.iter().map(step).collect();
        let send = |step: &crate::webbatch::Step, _| Ok(self.web(&step.words.iter().map(String::as_str).collect::<Vec<_>>()));
        let said = crate::webbatch::run(&steps, None, send).unwrap();
        println!("batch {list:?}\n    {}", said.replace('\n', "\n    "));
        said
    }
}

/// The reference before `name` in `text`.
fn mark(text: &str, name: &str) -> String {
    let at = text.find(name).unwrap_or_else(|| panic!("no {name:?} in {text}"));
    let start = text[..at].rfind("[e").unwrap() + 1;
    text[start..].split([' ', ']']).next().unwrap().into()
}

#[test]
#[ignore = "needs a browser"]
fn a_complex_page_is_found_in_followed_and_filled_in_one_go() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    starts(&rig.batch(&[&format!("open {}", server.url("/complex")), "wait --text '60 | '"]), "ok");
    let whole = rig.web(&["read"]);
    let find = rig.web(&["read", "--find", "ENVELOPES"]);
    let one = rig.web(&["read", "--find", "Email"]);
    let main = rig.web(&["read", "--main"]);
    has(&main, " characters left out, such as menus");
    // The cards go; the column with the form stays.
    assert!(!main.contains("Campaign 1:") && !main.contains("Quarterly") && main.contains("field Email") && main.contains("Total: 0"), "{main}");
    let (name, email, send) = (mark(&one, " field Name"), mark(&one, " field Email"), mark(&whole, " Send]"));
    let said = rig.batch(&[&format!("type {name} \"Nguyễn Văn A\""), &format!("type {email} wrong"), &format!("click {send} --changes")]);
    starts(&said, "ok  “Orders”, ");
    has(&said, "\n+ This is not an address");
    has(&said, "Nguyễn Văn A]");
    assert!(!said.contains("A name is needed") && !said.contains("Campaign"), "{said}");
    let nothing = rig.web(&["read", "--changes"]);
    starts(&nothing, "ok  no changes");
    // It loads more when it is scrolled to its end.
    let more = rig.web(&["scroll", "bottom", "--find", "120 orders"]);
    has(&more, "1 match for “120 orders”");
    let grown = rig.web(&["read", "--changes"]);
    println!("whole {}, main {}, find a product {}, find a field {}, changes of a step {}, no changes {}, 60 rows more {}",
        whole.chars().count(), main.chars().count(), find.chars().count(), one.chars().count(), said.chars().count(), nothing.chars().count(), grown.chars().count());
    // A dialog that does not say it is one.
    rig.eval("document.getElementById('shade').style.display = 'block'; document.getElementById('modal').style.opacity = 1; ''");
    has(&rig.web(&["read", "--main"]), "Delete order 12?");
    starts(&rig.batch(&["click e9999", "read"]), "stale-ref");
}

#[test]
#[ignore = "needs a browser"]
fn a_long_page_costs_little_when_only_some_of_it_is_asked_for() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/long")]);
    let mut whole = vec![rig.web(&["read"])];
    has(&whole[0], "note  part 1 of 3; nyx web read --part 2 reads on");
    whole.extend(["2", "3"].map(|n| rig.web(&["read", "--part", n])));
    let main = [rig.web(&["read", "--main"]), rig.web(&["read", "--part", "2"])];
    has(&main[1], "part 2 of 2, the last");
    // In the third part.
    let find = rig.web(&["read", "--find", "paragraph 690 tells of surfaces, formats and"]);
    starts(&find, "ok  1 match");
    let said = rig.web(&["click", &mark(&whole[0], " Count]"), "--changes"]);
    starts(&said, "ok  “Test”, clicked e201 “Count”, 1 change since text 3, now text 4\n- Not counted\n+ Now 3 results");
    assert!(!said.contains("note  some of the page was never given"), "{said}");
    starts(&rig.web(&["read", "--changes"]), "ok  no changes");
    // The longest marks are no longer than parts are made for.
    let longest = whole.iter().flat_map(|t| t.lines()).flat_map(|l| l.split_inclusive(']')).filter(|m| m.contains("partly pressed")).map(str::len).collect::<Vec<_>>();
    assert!(longest.len() == 2 && longest.iter().all(|&n| n > 900 && n < 1600), "{longest:?}");
    let chars = |all: &[String]| all.iter().map(|t| t.chars().count()).sum::<usize>();
    let find = [find];
    println!("sizes: whole {} in 3 parts (the first {}), main {} in 2 parts (the first {}), find {}, changes of a step {}, longest marks {longest:?}",
        chars(&whole), chars(&whole[..1]), chars(&main), chars(&main[..1]), chars(&find), chars(&[said]));
    assert!(chars(&find) * 50 < chars(&whole));
}

#[test]
#[ignore = "needs a browser"]
fn the_main_content_and_states_are_told() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    let said = rig.web(&["open", &server.url("/parts"), "--main"]);
    for what in ["# The order", "Hà Nội]", "Details (collapsed)]", "Pay (disabled)", "Only a picture (disabled)", "Code: X1 (disabled)", " Bold (pressed)]", " Italic]",
        " First tab (selected)]", " Second tab]", " field Email: me (invalid)]", " field Name]", " Fold (collapsed)]", "Row | one (selected)", "Row | two\n", "field Filter]"] {
        has(&said, what);
    }
    for what in ["Home", "Menu words", "Bread crumbs", "Ads beside", "Footer of it", "Company", "Chat", "Really", "Spoken", "Folded words"] {
        assert!(!said.contains(what), "{what} in {said}");
    }
    let whole = rig.web(&["read"]);
    has(&whole, " Orders (current)]");
    // Its words are in a link in part, with their accents apart.
    has(&rig.web(&["read", "--find", "kha\u{301}ch sạn hà nội ĐÃ"]), "1 match");
    let said = rig.web(&["click", &mark(&whole, " Details"), "--changes"]);
    has(&said, "Details (expanded)]");
    has(&said, "All the details");
    rig.eval("document.getElementById('cover').style.display = 'block'; ''");
    let said = rig.web(&["read", "--main"]);
    has(&said, "Really delete?");
    has(&said, "# The order");
    rig.eval("document.getElementById('cover').style.display = 'none'; document.getElementById('box').showModal(); ''");
    has(&rig.web(&["read", "--main"]), "Spoken for");
    // A page that names nothing its main content is given whole.
    has(&rig.web(&["open", &server.url("/links"), "--main"]), "note  this page does not tell what its main content is");
}

/// The newest picture there is within `limit`.
fn picture(rig: &mut Rig, limit: u64) -> Option<super::super::live::Picture> {
    let live = rig.tab.live.clone();
    rig.until(Duration::from_millis(limit), |_| live.take().filter(|p| p.width > 0))
}

/// A page that takes its time over every move holds the person's mouse up no
/// longer than it may: the drag is called off, and the agent is told.
#[test]
#[ignore = "needs a browser"]
fn a_drag_that_takes_too_long_is_called_off() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/where")]);
    for (drag, slow, ends) in [("", "pointermove", "mouseup"), ("draggable=true", "dragover", "dragend")] {
        rig.eval(&format!(
            "document.body.innerHTML = '<main id=all style=\"height:400px\"><div id=a tabindex=0 {drag}>Box</div></main><button>After</button><p id=said>it had'; \
             for (const kind of ['mouseup', 'dragend', 'drop']) all.addEventListener(kind, () => {{ said.textContent += ' ' + kind; }}); \
             all.addEventListener('{slow}', (e) => {{ if (e.type === 'pointermove' && !e.buttons) return; const by = Date.now() + 900; while (Date.now() < by); }}); \
             all.addEventListener('mousemove', (e) => {{ said.dataset.held = e.buttons; }}); ''"
        ));
        let at = rig.reference("Box");
        let said = rig.web_for(&["drag", &at, "--by", "300,200"], Some(Duration::from_secs(19)));
        assert_eq!(said, format!("error  the page took too long over the drag of {at}, so it was called off"));
        rig.web(&["hover", &at]);
        assert_eq!(rig.eval("said.textContent + ', held ' + said.dataset.held"), format!("it had {ends}, held 0"));
        assert!(rig.click("After").starts_with("ok"));
    }
}

#[test]
#[ignore = "needs a browser"]
fn the_picture_is_sharp_live_and_only_there_when_seen() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.web(&["open", &server.url("/where")]);
    assert_eq!(rig.tab.live.stats().frames, 0, "hidden");
    rig.tab.live.visible(true);
    let seen = picture(&mut rig, 5000).unwrap();
    assert_eq!((seen.width, seen.height), (2000, 1400));
    // The box, at two dots to a point: its edge is exact.
    let at = |x: usize, y: usize| { let i = (y * 2000 + x) * 4; [seen.pixels[i + 2], seen.pixels[i + 1], seen.pixels[i]] };
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 24);
    assert!(near(at(603, 403), [0xcc, 0x33, 0x33]) && near(at(596, 403), [255; 3]), "{:?} {:?}", at(603, 403), at(596, 403));
    // What changes is pointed at only while an agent drives.
    rig.tab.live.marks(true);
    rig.pass(1200);
    while rig.tab.live.take().is_some() {}
    rig.eval("box.style.background = '#33c'; ''");
    let live = rig.tab.live.clone();
    let mut changed = Vec::new();
    rig.until(Duration::from_secs(3), |_| {
        changed.extend(live.take().map(|p| p.changed).unwrap_or_default());
        (!changed.is_empty()).then_some(())
    });
    assert!(changed.iter().any(|r| r.x <= 600 && r.right() >= 720 && r.y <= 400), "{changed:?}");
    rig.tab.live.visible(false);
    rig.pass(900);
    let frames = rig.tab.live.stats();
    assert!(!frames.runs);
    rig.eval("box.style.background = '#3c3'; ''");
    rig.pass(600);
    assert_eq!(rig.tab.live.stats().frames, frames.frames);
    // Zoomed, there are fewer of the page's pixels in the same place.
    rig.send(Msg::Zoom(2.0));
    rig.pass(300);
    while rig.tab.live.take().is_some() {}
    rig.tab.live.visible(true);
    let zoomed = picture(&mut rig, 5000).unwrap();
    assert_eq!(f64::from(zoomed.width) * 2.0 / SCALE, 1000.0, "what the view makes of it");
}

/// Numbers for a release build: `cargo test --release -p nyx chrome_measures
/// -- --ignored --nocapture`.
#[test]
#[ignore = "measures"]
fn chrome_measures() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    let used = || {
        // SAFETY: getrusage fills in the struct it is given.
        let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
        let time = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
        time(usage.ru_utime) + time(usage.ru_stime)
    };
    for path in ["/second", "/complex", "/ticks"] {
        rig.web(&["open", &server.url(path)]);
        rig.tab.live.visible(true);
        rig.pass(1500);
        let (before, cpu, since) = (rig.tab.live.stats(), used(), Instant::now());
        let live = rig.tab.live.clone();
        let mut taken = 0;
        rig.until(Duration::from_secs(5), |_| {
            if let Some(p) = live.take() {
                taken += 1;
                live.give_back(p.pixels);
            }
            None::<()>
        });
        let secs = since.elapsed().as_secs_f64();
        let after = rig.tab.live.stats();
        println!("{path}: {:.1} frames/s, {taken} taken, {:.0}% of a core here", (after.frames - before.frames) as f64 / secs, (used() - cpu) / secs * 100.0);
        let ps = std::process::Command::new("ps").args(["-axo", "pid,ppid,rss,%cpu,args"]).output().unwrap();
        let pid = rig.engine.pid().unwrap().to_string();
        let (mut rss, mut cpu) = (0u64, 0.0f64);
        for line in String::from_utf8_lossy(&ps.stdout).lines() {
            let f: Vec<&str> = line.split_whitespace().take(4).collect();
            if f.len() == 4 && (f[0] == pid || f[1] == pid) {
                rss += f[2].parse::<u64>().unwrap_or(0);
                cpu += f[3].parse::<f64>().unwrap_or(0.0);
            }
        }
        println!("    Chrome: {} MB in all its processes, {cpu:.0}% of a core", rss / 1024);
    }
    // From a key to the picture that shows it.
    rig.web(&["open", &server.url("/where")]);
    rig.pass(500);
    rig.eval("field.focus(); ''");
    rig.pass(500);
    let mut delays = Vec::new();
    for _ in 0..30 {
        while rig.tab.live.take().is_some() {}
        rig.pass(120);
        while rig.tab.live.take().is_some() {}
        let since = Instant::now();
        rig.send(Msg::Input(Input::Key(KeyPress { key: "m".into(), code: "KeyM", number: 77, text: "m".into(), ..KeyPress::default() })));
        while rig.tab.live.take().is_none() && since.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_micros(200));
        }
        delays.push(since.elapsed().as_secs_f64() * 1000.0);
    }
    delays.sort_by(f64::total_cmp);
    println!("key to picture: median {:.1} ms, worst {:.1} ms", delays[15], delays[29]);
}

#[test]
#[ignore = "runs Chrome"]
fn a_page_that_opens_as_the_pane_is_resized_moves_on() {
    let server = Server::start(site);
    let mut rig = Rig::new();
    rig.tab.live.visible(true);
    let live = rig.tab.live.clone();
    for i in 0..6 {
        rig.send(Msg::Size { width: 900.0 + f64::from(i) * 20.0, height: 700.0 });
        rig.web(&["open", &server.url("/ticks")]);
        rig.pass(300);
        let before = live.stats().frames;
        rig.pass(700);
        assert!(live.stats().frames > before, "it stands still after {i}");
    }
}

/// How smooth a page is while it is scrolled, as `chrome_measures` is run.
#[test]
#[ignore = "measures"]
fn chrome_scrolling_measures() {
    let server = Server::start(|_, _| {
        let card = |n: usize| format!("<article><h2>Entry {n}</h2><p>{}</p><div style='height:60px;background:linear-gradient(90deg,hsl({} 70% 60%),#fff)'></div></article>", "Some words of a page that is read. ".repeat(12), n * 37 % 360);
        (String::new(), format!("<style>body{{font:15px sans-serif;columns:2}}</style>{}", (0..600).map(card).collect::<String>()))
    });
    let mut rig = Rig::new();
    for (width, height) in [(1000.0, 700.0), (1500.0, 900.0)] {
        rig.send(Msg::Size { width, height });
        rig.web(&["open", &server.url("/")]);
        rig.tab.live.visible(true);
        rig.pass(1500);
        let live = rig.tab.live.clone();
        let start = Instant::now();
        let (mut at, mut wheel, mut gaps) = (start, start, Vec::new());
        while start.elapsed() < Duration::from_secs(4) {
            if wheel.elapsed() >= Duration::from_micros(8333) {
                wheel = Instant::now();
                rig.send(Msg::Input(Input::Wheel { x: 300.0, y: 300.0, dx: 0.0, dy: -12.0, mods: Mods::default() }));
            }
            if let Some(p) = live.take() {
                gaps.push(at.elapsed().as_secs_f64() * 1000.0);
                at = Instant::now();
                live.give_back(p.pixels);
            }
            std::thread::sleep(Duration::from_micros(300));
        }
        gaps.remove(0);
        let rate = gaps.len() as f64 / 4.0;
        gaps.sort_by(f64::total_cmp);
        println!("{width}x{height}: {rate:.0} pictures/s; between two: median {:.1} ms, 95% {:.1} ms, worst {:.1} ms", gaps[gaps.len() / 2], gaps[gaps.len() * 95 / 100], gaps[gaps.len() - 1]);
    }
}

#[test]
fn what_leads_off_the_web_is_known_by_its_address() {
    assert!(may_load("https://a.test/") && may_load("HTTP://a.test"));
    for url in ["file:///etc/hosts", "chrome://version", "mailto:a@b.test", "data:text/html,x", "about:blank", "ws://a.test", "", "javascript:1"] {
        assert!(!may_load(url), "{url}");
    }
    let to = |location: &str| redirect("https://a.test/x", &json!([{"name": "LOCATION", "value": location}])).unwrap();
    assert_eq!(to("file:///etc/hosts"), "file:///etc/hosts");
    assert_eq!(to(" MAILTO:a@b.test"), "MAILTO:a@b.test");
    for near in ["/b", "b?u=file:///c", "//b.test/c", "?a:b", "b/c:d"] {
        assert_eq!(to(near), "https://a.test/x", "{near}");
    }
    assert_eq!(redirect("https://a.test/x", &json!([])), None);
}

#[test]
fn what_is_there_is_never_written_over() {
    let folder = Folder::new();
    let (from, to) = (folder.0.join("guid"), folder.0.join("report.csv"));
    std::fs::write(&from, "new").unwrap();
    std::fs::write(&to, "old").unwrap();
    assert_eq!(put(&from, &to).unwrap_err().kind(), ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "old");
    std::fs::remove_file(&to).unwrap();
    put(&from, &to).unwrap();
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "new");
    assert!(!from.exists());
}

/// Chrome gives a key that has the code of a Mac's keyboard to its own menu when the page
/// makes nothing of it.
#[test]
fn no_key_reaches_chromes_own_menu() {
    for key in [keys::typed("e".into(), "KeyE", 69), keys::named("Escape").unwrap(), keys::line()] {
        for down in [true, false] {
            let params = key_params(&key, down);
            assert_eq!(params.get("nativeVirtualKeyCode"), None, "{params}");
            assert_eq!(params["windowsVirtualKeyCode"], key.number);
        }
    }
}

#[test]
fn an_error_of_chromes_is_told_as_webkits_is() {
    assert_eq!(failure("net::ERR_NAME_NOT_RESOLVED"), failure("NameNotResolved"));
    assert_eq!(failure("NameNotResolved"), Failure::HostNotFound);
    assert_eq!((failure("ConnectionRefused"), failure("InternetDisconnected")), (Failure::Refused, Failure::Offline));
    assert!(matches!(failure("net::ERR_CERT_AUTHORITY_INVALID"), Failure::Certificate(why) if why.contains("ERR_CERT_AUTHORITY_INVALID")));
    assert!(matches!(failure("Failed"), Failure::Other(_)));
}

#[test]
fn no_command_is_named_for_chrome_alone() {
    let words = |w: &[&str]| parse_command(&w.iter().map(|w| w.to_string()).collect::<Vec<_>>());
    let (command, more) = words(&["open", "--chrome", "a.test"]).unwrap().first();
    assert_eq!((command, more.engine), (Command::Open("a.test".into()), Some(Kind::Chrome)));
}

impl Drives for Rig {
    fn log(&self) -> String {
        format!("{:?}", self.page.view().log)
    }

    fn allows(&mut self) -> bool {
        false
    }

    fn web(&mut self, words: &[&str], timeout: Option<Duration>) -> String {
        self.web_for(words, timeout)
    }

    fn taken_over(&mut self, words: &[&str], then: &dyn Fn() -> bool) -> String {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        self.ticket += 1;
        let effects = self.page.command(self.ticket, "claude", parse_command(&words).unwrap(), None, Instant::now());
        self.effects(effects);
        self.until(Duration::from_secs(10), |_| then().then_some(())).expect("it began");
        self.by_hand(true);
        self.pass(1000);
        self.replies.remove(&self.ticket).unwrap()
    }

    fn hands_back(&mut self) {
        self.by_hand(false);
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.0.join(name)
    }
}

/// What `src/webkit_test.rs` checks in WebKit.
#[test]
#[ignore = "runs Chrome"]
fn an_agent_sees_as_little_as_it_needs() {
    testsite::sees_little(&mut Rig::new());
}

#[test]
#[ignore = "runs Chrome"]
fn a_page_that_is_still_tells_its_change() {
    testsite::tells_of_a_still_page(&mut Rig::new());
}

/// Each of what is checked of `nyx web flow`, in a Chrome of its own.
fn flow(name: &str) {
    let (_, test) = testsite::FLOWS.into_iter().find(|(n, _)| *n == name).unwrap();
    test(&mut Rig::new());
}

#[test]
#[ignore = "needs a browser"]
fn flow_runs_again() {
    flow("flow-again");
}

#[test]
#[ignore = "needs a browser"]
fn flow_stops_and_goes_on() {
    flow("flow-stops");
}

#[test]
#[ignore = "needs a browser"]
fn flow_tells_equals_apart() {
    flow("flow-equals");
}

#[test]
#[ignore = "needs a browser"]
fn flow_logs_in_and_pays() {
    flow("flow-login");
}

#[test]
#[ignore = "needs a browser"]
fn flow_leaves_a_ticked_box_ticked() {
    flow("flow-ticked");
}

#[test]
#[ignore = "needs a browser"]
fn flow_costs_less() {
    flow("flow-costs");
}

/// What a page does when an agent uses it, each in a Chrome of its own.
fn agent(name: &str) {
    let (_, test) = crate::webview::asagent::SCENARIOS.into_iter().find(|(n, _)| *n == name).unwrap();
    test(&mut Rig::new());
}

macro_rules! agent {
    ($($test:ident $name:literal),*) => {$(
        #[test]
        #[ignore = "needs a browser"]
        fn $test() {
            agent($name);
        }
    )*};
}

agent!(
    agent_keys "agent-keys", agent_suggestion "agent-suggestion", agent_pointed_at "agent-pointed-at", agent_keyup "agent-keyup",
    agent_editor "agent-editor", agent_unread_answer "agent-unread-answer", agent_words "agent-words", agent_incomplete_form "agent-incomplete-form",
    agent_leaves "agent-leaves", agent_lines "agent-lines", agent_unnamed "agent-unnamed", agent_labels "agent-labels", agent_taken_over "agent-taken-over",
    agent_steps "agent-steps", agent_routes "agent-routes", agent_list_in_view "agent-list-in-view", agent_files "agent-files",
    agent_windows "agent-windows", agent_other_row "agent-other-row", agent_days "agent-days", agent_slow_suggestions "agent-slow-suggestions",
    agent_accents "agent-accents", agent_popover "agent-popover", agent_empty_window "agent-empty-window", agent_commas "agent-commas",
    agent_used_again "agent-used-again", agent_under_the_mouse "agent-under-the-mouse", agent_same_thing "agent-same-thing",
    agent_set_back "agent-set-back", agent_debounced "agent-debounced", agent_frames "agent-frames", agent_pdf "agent-pdf", agent_states "agent-states",
    agent_copies "agent-copies", agent_month "agent-month", agent_live "agent-live", agent_numbered "agent-numbered", agent_question "agent-question",
    agent_typed_away "agent-typed-away", agent_code "agent-code",
    agent_mouse_menus "agent-mouse-menus", agent_mouse_board "agent-mouse-board", agent_mouse_sorting "agent-mouse-sorting", agent_mouse_far "agent-mouse-far", agent_mouse_again "agent-mouse-again",
    agent_mouse_clicks "agent-mouse-clicks", agent_mouse_called_off "agent-mouse-called-off", agent_mouse_sends "agent-mouse-sends"
);

/// What an agent points at, the same way.
fn points(name: &str) {
    let (_, test) = pointshown::SCENARIOS.into_iter().find(|(n, _)| *n == name).unwrap();
    test(&mut Rig::new());
}

macro_rules! points {
    ($($test:ident $name:literal),*) => {$(
        #[test]
        #[ignore = "needs a browser"]
        fn $test() {
            points($name);
        }
    )*};
}

points!(
    agent_point_ends "agent-point-ends", agent_point_unread "agent-point-unread", agent_point_follows "agent-point-follows",
    agent_point_pictures "agent-point-pictures", agent_point_waits "agent-point-waits", agent_point_looks "agent-point-looks",
    agent_point_beside "agent-point-beside"
);

/// What the person does from a phone, the same way.
fn by_phone(name: &str) {
    let (_, test) = phoneshown::SCENARIOS.into_iter().find(|(n, _)| *n == name).unwrap();
    test(&mut Rig::new());
}

macro_rules! by_phone {
    ($($test:ident $name:literal),*) => {$(
        #[test]
        #[ignore = "needs a browser"]
        fn $test() {
            by_phone($name);
        }
    )*};
}

by_phone!(phone_page_taps "phone-taps", phone_page_types "phone-types", phone_page_scrolls "phone-scrolls");

impl pointshown::Person for Rig {
    fn presses(&mut self, x: f64, y: f64) {
        self.click_at(x, y);
    }
}

impl Both for Rig {
    fn pids(&self) -> compare::Pids {
        compare::Pids::Family(self.engine.pid().map_or(0, |pid| pid as i32))
    }

    fn place(&mut self, width: f64, height: f64) {
        self.send(Msg::Size { width, height });
    }

    fn by_hand(&mut self, on: bool) {
        let now = Instant::now();
        let effects = if on { self.page.take_over(now) } else { self.page.hand_back(now) };
        let back = !on && !effects.is_empty();
        self.effects(effects);
        if back {
            self.web(&["wait"]);
        }
    }

    fn rest(&mut self, time: Duration) {
        self.until(time, |_| None::<()>);
    }

    fn js(&mut self, script: &str) -> Result<String, String> {
        self.own = None;
        self.send(Msg::Eval { tag: OWN, script: script.into(), gesture: false });
        let text = self.until(Duration::from_secs(1), |rig| rig.own.take()).ok_or("no answer of the page")??;
        Ok(String::from_utf8_lossy(&text).into_owned())
    }

    fn go(&mut self, url: &str) {
        self.send(Msg::Load { url: url.into(), made: false });
    }

    fn click_at(&mut self, x: f64, y: f64) {
        self.send(Msg::Input(Input::Move { x, y, held: Button::None, mods: Mods::default() }));
        self.send(Msg::Input(Input::Press { x, y, button: Button::Left, clicks: 1, mods: Mods::default() }));
        self.send(Msg::Input(Input::Release { x, y, button: Button::Left, clicks: 1, mods: Mods::default() }));
    }

    fn write(&mut self, text: &str) {
        self.send(Msg::Input(Input::Text(text.into())));
    }

    fn wheel(&mut self, down: f64) {
        self.send(Msg::Input(Input::Wheel { x: 640.0, y: 400.0, dx: 0.0, dy: -down, mods: Mods::default() }));
    }

    fn picture(&mut self) -> Result<Vec<u8>, String> {
        self.own = None;
        self.send(Msg::Shot { tag: OWN });
        self.until(Duration::from_secs(1), |rig| rig.own.take()).ok_or("no picture came")?
    }
}

impl Costs for Rig {
    fn main_thread(&mut self) -> Option<[Duration; 2]> {
        None
    }
}

/// What pictures cost of a page that is not in view, as `framecosts` says.
#[test]
#[ignore = "measures"]
fn chrome_frames() {
    framecosts::frames(&mut Rig::new());
}

/// The tasks of the comparison named in `NYX_COMPARE_TASKS`, each in a Chrome of
/// its own: `scripts/compare-web.sh`.
#[test]
#[ignore = "takes minutes"]
fn compare_in_chrome() {
    let Ok(wanted) = std::env::var("NYX_COMPARE_TASKS") else {
        return println!("nothing to compare: NYX_COMPARE_TASKS names no tasks (see scripts/compare-web.sh)");
    };
    for task in wanted.split_whitespace() {
        compare::part(&mut Rig::new(), "chrome", task);
    }
}

/// Puts the parts that ran together.
#[test]
#[ignore = "needs the numbers of a run"]
fn compare_report() {
    if std::env::var_os("NYX_COMPARE").is_none() {
        return println!("nothing to tell: NYX_COMPARE names no folder with numbers (see scripts/compare-web.sh)");
    }
    compare::tell(&compare::folder());
}
