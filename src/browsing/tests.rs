use super::*;
use serde_json::json;

mod cancelling;
mod dialogs;
mod downloads;
mod driving;
mod files;
mod flow;
mod forms;
mod keys;
mod loading;
mod mouse;
mod permissions;
mod pictures;
mod pointing;
mod pointing_out;
mod reading;
mod refusals;
mod settling;
mod sites;
mod waits;
mod words;

const URL: &str = "https://docs.nyx.test/surface";

fn shared() -> Shared {
    Shared { clock: || (14, 6), ..Shared::default() }
}

/// A page with a clock of its own, and the replies it gave.
struct Pane {
    page: Page,
    now: Instant,
    out: Vec<Effect>,
    /// The page changes all the time. One that does not says so.
    changes: bool,
    /// No step can land on an element of it yet.
    hindered: bool,
    /// The script that watched it at the end of the last `pass`, and since
    /// when.
    watched: Option<(u64, Instant)>,
}

impl Pane {
    fn new(shared: &Shared) -> Pane {
        let page = Page::new(Profile::Agent, Some("claude".into()), shared);
        Pane { page, now: Instant::now(), out: Vec::new(), changes: false, hindered: false, watched: None }
    }

    /// A page `claude` opened at `URL`, with nothing pending.
    fn open() -> Pane {
        Pane::open_with(&shared())
    }

    fn open_with(shared: &Shared) -> Pane {
        let mut p = Pane::new(shared);
        p.run(1, Command::Open(URL.into()));
        p.arrive(URL, "Surface");
        p.answer_eval(snapshot(1, 4, "Surface"));
        assert!(p.said(1).starts_with("ok  “Surface”"));
        p
    }

    fn run(&mut self, ticket: u64, command: Command) {
        self.command(ticket, command, None);
    }

    fn command(&mut self, ticket: u64, command: Command, timeout: Option<Duration>) {
        self.out = self.page.command(ticket, "claude", command, timeout, self.now);
        self.aims();
    }

    /// Lets a step land on its element, unless the page is `hindered`.
    fn aims(&mut self) {
        while !self.hindered
            && let Some(Watching { tag, .. }) = self.page.watching
            && self.page.job.as_ref().is_some_and(|job| matches!(job.stage, Stage::Aim { .. }))
        {
            let mut before = std::mem::take(&mut self.out);
            before.retain(|e| !matches!(e, Effect::Eval { tag: t, .. } if *t == tag));
            let then = self.page.evaluated(tag, Ok(json!({ "holds": true }).to_string()), self.now);
            // What it may do is set first, as in one call.
            let (first, then): (Vec<_>, Vec<_>) = then.into_iter().partition(|e| matches!(e, Effect::Guard(_) | Effect::Form(_)));
            self.out = first.into_iter().chain(before).chain(then).collect();
        }
    }

    /// The view tells of a load: its start, then its end. One an `open`
    /// waits for settles as well.
    fn arrive(&mut self, url: &str, title: &str) {
        self.arrive_only(url, title);
        self.settle();
    }

    fn arrive_only(&mut self, url: &str, title: &str) {
        self.state(url, title, true);
        self.out = self.page.committed(self.now);
        self.state(url, title, false);
        self.out = self.page.finished(self.now);
    }

    /// Lets a page a step waits for be quiet.
    fn settle(&mut self) {
        let opens = |job: &Job| matches!(job.stage, Stage::Settle { .. });
        if self.page.job.as_ref().is_some_and(opens) {
            let out = std::mem::take(&mut self.out);
            self.pass(QUIET.as_millis() as u64);
            self.out.splice(0..0, out);
        }
    }

    fn state(&mut self, url: &str, title: &str, loading: bool) {
        let state = State { url: url.into(), title: title.into(), loading, can_back: true, secure: true, ..State::default() };
        self.out = self.page.changed(state, self.now);
    }

    /// The page that is there, which still loads or not, is being left
    /// for `url`.
    fn leaves(&mut self, url: &str, loading: bool) {
        let state = State { url: url.into(), loading, leaving: true, ..self.page.state.clone() };
        self.out = self.page.changed(state, self.now);
    }

    /// The page at `url` got here, and still loads.
    fn comes(&mut self, url: &str, title: &str) {
        self.state(url, title, true);
        self.out = self.page.committed(self.now);
    }

    /// Its document is complete.
    fn is_ready(&mut self) {
        self.out = self.page.ready(self.now, self.now);
    }

    fn pass(&mut self, ms: u64) {
        let mut end = self.now + Duration::from_millis(ms);
        let mut out = Vec::new();
        // What the script in a page that is still tells meanwhile.
        while !self.changes
            && let Some(Watching { tag, .. }) = self.page.watching
            && self.page.job.as_ref().is_some_and(|job| matches!(job.stage, Stage::Settle { .. }))
        {
            let at = self.watched.filter(|w| w.0 == tag).map_or(self.now, |w| w.1) + SOON;
            if at > end {
                self.watched = Some((tag, at - SOON));
                break;
            }
            self.now = at.max(self.now);
            out.extend(self.page.holds(tag, false, self.now));
        }
        end = end.max(self.now);
        self.now = end;
        out.extend(self.page.tick(self.now));
        self.out = out;
        self.aims();
    }

    fn answer(&mut self, answer: Answer) {
        // Shown and read first.
        let id = self.prompt().map_or(0, |p| p.id);
        self.page.seen(id, self.now);
        self.now += READ_FIRST;
        self.out = self.page.answer(answer, id, self.now);
        self.aims();
    }

    fn hosts_refused(&self) -> usize {
        self.page.refused.len()
    }

    fn take_over(&mut self) {
        self.out = self.page.take_over(self.now);
    }

    fn hand_back(&mut self) {
        self.out = self.page.hand_back(self.now);
    }

    /// Answers the last script sent.
    fn answer_eval(&mut self, json: serde_json::Value) {
        let tag = self.tag_of("");
        self.answer_tag(tag, json);
    }

    fn answer_tag(&mut self, tag: u64, json: serde_json::Value) {
        self.out = self.page.evaluated(tag, Ok(json.to_string()), self.now);
        self.aims();
    }

    /// The tag of the last script sent that calls `name`.
    fn tag_of(&self, name: &str) -> u64 {
        let call = format!("__nyx.{name}");
        let found = self.out.iter().rev().find_map(|e| match e {
            Effect::Eval { tag, script, .. } if script.contains(&call) => Some(*tag),
            _ => None,
        });
        found.unwrap_or_else(|| panic!("no {name:?} in {:?}", self.out))
    }

    fn ran(&self, script: String) -> bool {
        self.out.iter().any(|e| matches!(e, Effect::Eval { script: s, .. } if *s == script))
    }

    /// The only reply to `ticket` in the last effects.
    fn said(&self, ticket: u64) -> String {
        let said = self.replies(ticket);
        assert_eq!(said.len(), 1, "{ticket} in {:?}", self.out);
        said[0].clone()
    }

    fn replies(&self, ticket: u64) -> Vec<String> {
        let of = |e: &Effect| match e {
            Effect::Reply { ticket: t, text } if *t == ticket => Some(text.clone()),
            _ => None,
        };
        // Which engine it is has a test of its own.
        let told = |text: String| text.replacen("\nnote  this page is in WebKit", "", 1);
        self.out.iter().filter_map(of).map(told).collect()
    }

    fn silent(&self) -> bool {
        !self.out.iter().any(|e| matches!(e, Effect::Reply { .. }))
    }

    fn loads(&self) -> Vec<&str> {
        self.out.iter().filter_map(|e| if let Effect::Load(url) = e { Some(url.as_str()) } else { None }).collect()
    }

    fn log(&self) -> Vec<(Verb, &str, &str)> {
        self.page.view().log.iter().map(|l| (l.verb, l.text.as_str(), l.note.as_str())).collect()
    }

    fn prompt(&self) -> Option<&Prompt> {
        self.page.view().prompt
    }
}

fn snapshot(from: u32, next: u32, title: &str) -> serde_json::Value {
    let elements: Vec<_> = (from..next)
        .map(|id| json!({ "id": id, "kind": "link", "name": format!("Link {id}"), "value": null, "href": URL, "password": false }))
        .collect();
    json!({ "title": title, "url": URL, "next": next, "elements": elements, "new": (from..next).collect::<Vec<_>>(),
        "tables": 1, "code_blocks": 1, "forms": 0, "text": "Modes\n[e2 Link 2]" })
}

fn link(name: &str, href: &str) -> serde_json::Value {
    json!({ "kind": "link", "name": name, "href": href, "password": false, "submit": null })
}

fn field(name: &str, password: bool) -> serde_json::Value {
    json!({ "kind": "field", "name": name, "href": null, "password": password, "submit": null })
}

fn form(action: &str) -> serde_json::Value {
    json!({ "kind": "button", "name": "Send report", "href": null, "password": false, "submit": {
        "action": action, "method": "post",
        "fields": [{ "id": 3, "name": "Page", "value": "Present modes", "hidden": false, "password": false }] } })
}

fn done() -> serde_json::Value {
    json!({ "done": true })
}

fn changes(list: &[(u32, &str)], next: Option<u32>) -> serde_json::Value {
    let list: Vec<_> = list.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
    json!({ "changes": list, "next": next })
}

/// `page` is what `describeKey` answers for element `id`.
fn gets_key(id: Option<u32>, next: u32, mut page: serde_json::Value) -> serde_json::Value {
    page["id"] = json!(id);
    page["next"] = json!(next);
    page
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| w.to_string()).collect()
}

/// A page of `lines` lines, each of 100 characters.
fn long(lines: usize) -> serde_json::Value {
    let mut page = snapshot(4, 4, "Surface");
    page["text"] = json!((0..lines).map(|i| format!("{i:<99}\n")).collect::<String>());
    page
}

/// A page with this text.
fn holding(text: &str) -> serde_json::Value {
    let mut page = snapshot(4, 4, "Surface");
    page["text"] = json!(text);
    page
}

/// Runs `nyx web` with these words, for one that reads the page as `text`.
fn reads(p: &mut Pane, list: &[&str], text: &str) -> String {
    p.run(90, parse_command(&words(list)).unwrap());
    p.answer_eval(holding(text));
    p.said(90)
}

fn asked_to_submit(ticket: u64, p: &mut Pane) {
    p.run(ticket, Command::Click(5));
    p.answer_eval(form("https://docs.nyx.test/report"));
    assert!(!p.ran(pagescript::click(5)));
}

/// What the page tells of the button `name` of its own.
fn traits(name: &str, to: Option<&str>) -> serde_json::Value {
    json!({ "ref": 5, "kind": "button", "name": name, "sends": to.map(|to| json!({ "to": to, "method": "post" })), "others": [], "place": [1, 1] })
}

/// The button about to be pressed, which sends a form or none.
fn told(name: &str, to: Option<&str>) -> serde_json::Value {
    let mut told = to.map_or_else(button, |to| form(&format!("{to}/send")));
    told["seen"] = traits(name, to);
    told
}

fn kept(p: &mut Pane) -> Vec<Does> {
    p.page.records.iter().map(|r| r.step.does).collect()
}

fn files(list: &[&str]) -> Vec<PathBuf> {
    list.iter().map(PathBuf::from).collect()
}

fn with_files(command: Command, list: &[&str]) -> Command {
    Command::AndFiles(Box::new(command), files(list))
}

fn button() -> serde_json::Value {
    json!({ "kind": "button", "name": "Upload", "href": null, "password": false, "submit": null })
}

const HOST: &str = "docs.nyx.test";

impl Pane {
    /// The page asks for files as question 9; what it got.
    fn asks_files(&mut self, host: &str, many: bool, folders: bool) -> Option<Vec<PathBuf>> {
        self.out = self.page.files_asked(9, host, many, folders, |f| Ok(f.to_path_buf()), self.now);
        self.got()
    }

    fn got(&self) -> Option<Vec<PathBuf>> {
        let got: Vec<_> = self.out.iter().filter_map(|e| if let Effect::Files { id: 9, files } = e { Some(files.clone()) } else { None }).collect();
        assert_eq!(got.len(), 1, "one answer in {:?}", self.out);
        got[0].clone()
    }
}

/// A page of Chrome's that `claude` opened, with nothing pending.
fn in_chrome() -> Pane {
    let mut p = Pane::new(&shared());
    p.page = Page::new(Profile::Agent, Some("claude".into()), &shared()).on(Engine::Chrome);
    p.run(1, Command::Open(URL.into()));
    assert_eq!(p.loads(), [URL], "a site the person never allowed");
    p.arrive(URL, "Surface");
    p.answer_eval(snapshot(1, 4, "Surface"));
    assert!(p.said(1).starts_with("ok  “Surface”") && p.said(1).contains("\nnote  this page is in Chrome"));
    p
}

fn downloads(p: &Pane) -> Vec<(u64, bool)> {
    p.out.iter().filter_map(|e| if let Effect::Download { id, go } = e { Some((*id, *go)) } else { None }).collect()
}

impl Pane {
    fn wants(&mut self, id: u64, kind: Permission) {
        self.out = self.page.permission(id, "meet.test".into(), kind, self.now);
    }

    fn sends_file(&mut self, id: u64) {
        self.page.began(id, self.now);
        self.out = self.page.download(id, "report.pdf", "files.test", false, self.now, self.now).expect("an agent drives");
    }
}

/// Whether the page's file `id` is saved without asking.
fn sends(p: &mut Pane, id: u64, foreign: bool) -> bool {
    p.page.began(id, p.now);
    arrives(p, id, foreign, p.now)
}

/// The same for one that began at `began`.
fn arrives(p: &mut Pane, id: u64, foreign: bool, began: Instant) -> bool {
    let out = p.page.download(id, "report.pdf", "files.test", foreign, began, p.now);
    let saved = out.is_none();
    p.out = out.unwrap_or_default();
    saved
}

fn persons() -> Pane {
    let mut p = Pane::open();
    p.out = p.page.leave("the agent ended", p.now);
    // To a page of their own.
    p.page.touched(p.now);
    p.arrive("https://bank.test/", "Balance");
    p
}

/// The person's page, with `claude` about to open `url` in its pane.
fn comes_for(url: &str) -> Pane {
    let mut p = persons();
    p.run(20, Command::Open(url.into()));
    p
}

impl Pane {
    /// As `arrive`, with so many pages behind.
    fn arrive_at(&mut self, url: &str, behind: usize) {
        for loading in [true, false] {
            let state = State { url: url.into(), title: "A page".into(), loading, can_back: true, behind, ..State::default() };
            self.out = self.page.changed(state, self.now);
            self.out = if loading { self.page.committed(self.now) } else { self.page.finished(self.now) };
        }
        self.settle();
    }
}

/// The tag of a click that just landed on a button that sends no form.
fn pressed(p: &mut Pane, ticket: u64) -> u64 {
    p.run(ticket, Command::Click(3));
    p.answer_eval(json!({ "kind": "button", "name": "Go", "href": null, "password": false, "submit": null }));
    p.tag_of("click")
}

/// A page opened at `URL` whose document is complete, while a picture of it
/// still loads.
fn still_loading() -> Pane {
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open(URL.into()));
    p.comes(URL, "Surface");
    p.is_ready();
    p
}

/// The same, once the agent was told of it.
fn told_early() -> Pane {
    let mut p = still_loading();
    p.pass(150);
    p.answer_eval(snapshot(1, 4, "Surface"));
    assert!(p.said(1).starts_with("ok  “Surface”, 3 references") && !p.said(1).contains("note"));
    p
}

/// `GET /more`, load `id` of a page.
fn load(id: u64, began: Instant, ended: Option<Instant>) -> Load {
    Load { id, what: Fetched::Data, began, ended, name: "GET /more".into() }
}

impl Pane {
    /// The page fetches these, the oldest first.
    fn fetches(&mut self, loads: &[Load]) {
        self.page.fetches(Fetching { loads: loads.to_vec() });
    }

    /// Time was up for the page: it says that it changed so long ago.
    fn changed_ago(&mut self, ms: Option<u64>) {
        let tag = self.tag_of("endWait");
        assert!(matches!(self.page.job.as_ref().map(|job| job.stage), Some(Stage::Ago(t)) if t == tag));
        self.answer_tag(tag, json!({ "done": true, "ago": ms }));
    }
}

fn until(command: Command, until: Until) -> Command {
    Command::AndUntil(Box::new(command), until)
}

const NEXT: &str = "https://docs.nyx.test/next";

/// How a page of 500x400 px stands.
fn stands(y: u32) -> serde_json::Value {
    json!({ "width": 500, "height": 400, "x": 0, "y": y, "things": [] })
}

fn and_read(command: Command) -> Command {
    Command::AndRead(Box::new(command))
}

/// What is at a point: element 14, or something with no reference.
fn there(mut target: serde_json::Value, what: Option<&str>) -> serde_json::Value {
    target["id"] = json!(14);
    target["next"] = json!(15);
    target["what"] = json!(what);
    target
}

fn text(text: &str) -> Command {
    Command::Until(Until::Text(text.into()))
}

const QUIETLY: Command = Command::Until(Until::Quiet);

fn holds(holds: bool) -> serde_json::Value {
    json!({ "holds": holds })
}

impl Pane {
    /// The script in the page says that what it waits for is so.
    fn tells(&mut self, tag: u64) {
        self.out = self.page.holds(tag, false, self.now);
    }

    fn stops_looking(&self) -> bool {
        self.ran(pagescript::end_wait())
    }
}
