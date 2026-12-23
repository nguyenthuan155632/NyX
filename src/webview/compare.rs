//! `nyx web` beside automation by whole screenshots: the same tasks on the same
//! pages in the same engine, each checked by the page's real state at its end.
//! `scripts/compare-web.sh DIR` runs it, docs/browser-benchmark.md says what
//! it does and does not show.
//!
//! No model takes part. The steps are written down here, so a success says that
//! the mechanics of a way reach the goal, not that a model would.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nyx_sight::Image;
use nyx_sight::tokens::{Anthropic, Gemini, ImageTokens, OpenAiPatches, OpenAiTiles};
use serde_json::{Value, json};

use crate::webbatch;
use crate::webflow::Store;
use crate::webflowrun;
use crate::webpictures;
use crate::webview::testsite::{Drives, Server, leads};
use meter::Meter;
pub use meter::Pids;
use site::{DRAWN, FACT, FIELDS, ORDER, SENT, TOTAL, site};

mod meter;
mod report;
mod site;

/// The size of the page in all ways: what is advised for web pages, and one
/// picture of it is not reduced by any of the models below.
const PAGE: (f64, f64) = (1280.0, 800.0);
/// Before each picture of the way with a fixed pause: the value in the example
/// of Anthropic's documentation of its computer use tool.
const PAUSE: Duration = Duration::from_millis(500);
/// Between two pictures of the way that waits until they are the same, and how
/// long it goes on in a page that never is still.
const POLL: Duration = Duration::from_millis(100);
const MOST: Duration = Duration::from_secs(3);
/// What a model takes to decide, where that is played.
const THINKS: Duration = Duration::from_secs(3);
const SECRET: &str = "open sesame 77";

const MODELS: [&dyn ImageTokens; 5] = [&Anthropic::STANDARD, &Anthropic::HIGH_RESOLUTION, &OpenAiPatches::HIGH, &OpenAiTiles, &Gemini::High];

type Done<T = ()> = Result<T, String>;

/// A page that is driven with `nyx web`, and by hand as a plain browser is.
pub trait Both: Drives {
    /// Which processes draw it.
    fn pids(&self) -> Pids;
    fn place(&mut self, width: f64, height: f64);
    /// By hand from now on, without NyX's rules for agents; or no more.
    fn by_hand(&mut self, on: bool);
    /// Lets things happen for so long.
    fn rest(&mut self, time: Duration);
    /// What an expression of JavaScript gives, as a text.
    fn js(&mut self, script: &str) -> Done<String>;
    fn go(&mut self, url: &str);
    fn click_at(&mut self, x: f64, y: f64);
    fn write(&mut self, text: &str);
    fn wheel(&mut self, down: f64);
    /// All that is in view, as a PNG file.
    fn picture(&mut self) -> Done<Vec<u8>>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// A whole picture after each action and a fixed pause.
    Pause,
    /// The same as soon as two pictures are the same.
    Still,
    /// As `Still`, with all actions that one picture is enough for in one turn.
    Turns,
    /// `nyx web`, one command at a time.
    Single,
    /// Batches, and only parts of the page's text.
    Batch,
    /// A saved flow for all but the first time.
    Flow,
    /// `nyx web` with pictures of what changed.
    Crops,
    /// `Pause` and `Batch` with a model's time before each action.
    PauseThinks,
    BatchThinks,
}

impl Way {
    fn name(self) -> &'static str {
        match self {
            Way::Pause => "A1 screenshots, 0.5 s pause",
            Way::Still => "A2 screenshots, once still",
            Way::Turns => "A3 screenshots, several actions a turn",
            Way::Single => "B  nyx web, single commands",
            Way::Batch => "C  nyx web, batch and partial reads",
            Way::Flow => "D  nyx web, saved flow",
            Way::Crops => "P  nyx web, pictures of changes",
            Way::PauseThinks => "A1 with 3 s before each action",
            Way::BatchThinks => "C  with 3 s before each action",
        }
    }

    fn looks(self) -> bool {
        matches!(self, Way::Pause | Way::Still | Way::Turns | Way::PauseThinks)
    }
}

const ALL: [Way; 5] = [Way::Pause, Way::Still, Way::Turns, Way::Single, Way::Batch];
const SEEN: [Way; 6] = [Way::Pause, Way::Still, Way::Turns, Way::Single, Way::Batch, Way::Crops];

/// The tasks by name, with what they are and the ways they are done in.
pub const TASKS: [(&str, &str, &[Way]); 11] = [
    ("login", "1 Login, then a button in one row", &ALL),
    ("form", "2 A form of 8 fields", &ALL),
    ("long", "3 A fact in a long page", &ALL),
    ("late", "4 A result that comes late", &ALL),
    ("sparse", "5 Three sparse changes in a still page", &SEEN),
    ("shifting", "5b The same, where a change also shifts the columns", &SEEN),
    ("canvas", "6 Text and a button only in a canvas", &SEEN),
    ("motion", "7 A page with animation and a feed", &[Way::Pause, Way::Still, Way::Turns, Way::Single, Way::Batch, Way::PauseThinks, Way::BatchThinks]),
    ("complex", "8 The complex page", &ALL),
    ("repeat", "9 Task 1 five times, twice after a new layout", &[Way::Pause, Way::Still, Way::Turns, Way::Single, Way::Batch, Way::Flow]),
    ("unchanged", "Nothing changed: asked three times", &[Way::Pause, Way::Batch, Way::Crops]),
];

/// What one run took.
#[derive(Default)]
struct Run {
    /// Replies the agent has to look at before it can go on.
    calls: usize,
    /// Of them, those because what it needs was not there yet.
    again: usize,
    pictures: usize,
    tokens: [u64; MODELS.len()],
    /// Characters it was given, and those it wrote.
    given: usize,
    wrote: usize,
    /// Questions to the person, and how long they took to answer.
    asked: usize,
    person: Duration,
    /// Of a repeated task: the calls each time took.
    each: Vec<usize>,
}

impl Run {
    fn picture(&mut self, width: u32, height: u32) {
        self.pictures += 1;
        for (sum, model) in self.tokens.iter_mut().zip(MODELS) {
            *sum += model.estimate(width, height);
        }
    }
}

// --- By screenshots -------------------------------------------------------------

/// What is in view and not covered, by name.
const SEES: &str = "(() => { const out = {}; for (const e of document.querySelectorAll('[data-t],tr[id],input[id],button[id]')) {
    const r = e.getBoundingClientRect(); if (!r.width || !r.height || r.top < 0 || r.left < 0 || r.bottom > innerHeight || r.right > innerWidth) continue;
    const top = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2); if (!top || !e.contains(top)) continue;
    out[e.dataset.t || e.id] = [r.left, r.top, r.width, r.height]; } return JSON.stringify(out); })()";

struct Eyes<'a> {
    rig: &'a mut dyn Both,
    run: &'a mut Run,
    way: Way,
    /// Where things were when the last picture was taken: better than any model
    /// could read them from it.
    seen: HashMap<String, [f64; 4]>,
    /// Something was done since.
    acted: bool,
}

impl Eyes<'_> {
    fn look(&mut self) -> Done {
        let small = |png: Vec<u8>| -> Done<Image> {
            let mut image = Image::default();
            image.decode(&png).map_err(|e| e.to_string())?;
            Ok(image.reduced((f64::from(image.width) / PAGE.0).round() as u32))
        };
        // One asked for while the page goes to another gets lost: once more.
        let shot = |rig: &mut dyn Both| {
            let mut got = rig.picture();
            for _ in 0..5 {
                if got.is_ok() {
                    break;
                }
                println!("no picture, once more: {got:?}");
                rig.rest(Duration::from_millis(20));
                got = rig.picture();
            }
            got
        };
        let image = if matches!(self.way, Way::Pause | Way::PauseThinks) {
            self.rig.rest(PAUSE);
            small(shot(self.rig)?)?
        } else {
            let since = Instant::now();
            self.rig.rest(POLL);
            let mut last = small(shot(self.rig)?)?;
            loop {
                self.rig.rest(POLL);
                let now = small(shot(self.rig)?)?;
                if now == last || since.elapsed() > MOST {
                    break now;
                }
                last = now;
            }
        };
        std::hint::black_box(image.to_png().map_err(|e| e.to_string())?);
        self.run.picture(image.width, image.height);
        self.run.calls += 1;
        // None while the page is on its way to another.
        self.seen = self.rig.js(SEES).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        self.acted = false;
        Ok(())
    }

    /// After an action: a picture, unless more actions go in the same turn.
    fn after(&mut self, wrote: Value) -> Done {
        self.run.wrote += wrote.to_string().chars().count();
        self.acted = true;
        if self.way == Way::Turns {
            self.rig.rest(Duration::from_millis(20));
            return Ok(());
        }
        self.look()
    }

    fn show(&mut self) -> Done {
        if self.acted { self.look() } else { Ok(()) }
    }

    fn think(&mut self) {
        if self.way == Way::PauseThinks {
            self.rig.rest(THINKS);
        }
    }

    fn open(&mut self, url: &str) -> Done {
        self.think();
        self.rig.go(url);
        // Nobody takes a picture of a page that is not there yet.
        let ready = format!("String(document.readyState === 'complete' && location.href === {})", json!(url));
        let by = Instant::now() + Duration::from_secs(10);
        while self.rig.js(&ready).as_deref() != Ok("true") {
            if Instant::now() > by {
                return Err(format!("{url} did not load"));
            }
            self.rig.rest(Duration::from_millis(5));
        }
        self.after(json!({"action": "open", "url": url}))
    }

    /// Where `name` is in the last picture; when it is not there the agent waits
    /// and looks again.
    fn find(&mut self, name: &str) -> Done<[f64; 4]> {
        for _ in 0..8 {
            if let Some(at) = self.seen.get(name) {
                return Ok(*at);
            }
            if !self.acted {
                self.run.again += 1;
                self.run.wrote += json!({"action": "wait", "duration": 1}).to_string().chars().count();
                self.rig.rest(Duration::from_secs(1));
            }
            self.look()?;
        }
        Err(format!("{name} never came into view"))
    }

    fn click(&mut self, name: &str) -> Done {
        let [x, y, w, h] = self.find(name)?;
        self.click_at(x + w / 2.0, y + h / 2.0)
    }

    fn click_at(&mut self, x: f64, y: f64) -> Done {
        self.think();
        self.rig.click_at(x, y);
        self.after(json!({"action": "left_click", "coordinate": [x.round(), y.round()]}))
    }

    fn write(&mut self, text: &str) -> Done {
        self.think();
        self.rig.write(text);
        self.after(json!({"action": "type", "text": text}))
    }

    fn scroll_to(&mut self, name: &str) -> Done {
        self.show()?;
        for _ in 0..40 {
            if self.seen.contains_key(name) {
                return Ok(());
            }
            self.rig.wheel(700.0);
            self.after(json!({"action": "scroll", "coordinate": [640, 400], "scroll_direction": "down", "scroll_amount": 7}))?;
            self.show()?;
        }
        Err(format!("scrolled 40 times without {name}"))
    }
}

// --- With nyx web ---------------------------------------------------------------

struct Hands<'a> {
    rig: &'a mut dyn Both,
    run: &'a mut Run,
    way: Way,
}

fn good(said: String) -> Done<String> {
    if said.starts_with("ok") { Ok(said) } else { Err(said.chars().take(400).collect()) }
}

/// The reference that stands before `name` in `text`.
fn at(text: &str, name: &str) -> Done<String> {
    let missing = || format!("no {name:?} in {}", text.chars().take(1500).collect::<String>());
    let (before, _) = text.split_once(name).ok_or_else(missing)?;
    let start = before.rfind("[e").ok_or_else(missing)? + 1;
    Ok(text[start..].split([' ', ']']).next().unwrap_or_default().into())
}

fn quoted(word: &str) -> String {
    if word.is_empty() || word.contains(|c: char| c.is_whitespace() || "\"'?&$;|".contains(c)) { format!("\"{word}\"") } else { word.into() }
}

impl Hands<'_> {
    fn think(&mut self) {
        if self.way == Way::BatchThinks {
            self.rig.rest(THINKS);
        }
    }

    fn told(&mut self, wrote: usize, said: &str) {
        self.run.calls += 1;
        self.run.wrote += wrote;
        self.run.given += said.chars().count();
        self.rig.pids();
    }

    fn allow(&mut self) -> Done {
        let since = Instant::now();
        if !self.rig.allows() {
            return Err("nobody was asked".into());
        }
        self.run.asked += 1;
        self.run.person += since.elapsed();
        Ok(())
    }

    /// One command, and a `wait` for each question to the person.
    fn one(&mut self, words: &[&str]) -> Done<String> {
        self.think();
        let line: Vec<String> = words.iter().map(|w| quoted(w)).collect();
        let mut said = self.rig.web(words, None);
        self.told("nyx web ".len() + line.join(" ").chars().count(), &said);
        while said.starts_with("needs-permission") {
            self.allow()?;
            let prompt = said.split_whitespace().nth(1).unwrap_or_default().to_string();
            said = self.rig.web(&["wait", &prompt], None);
            self.told(format!("nyx web wait {prompt}").len(), &said);
        }
        good(said)
    }

    /// Several in one call, and the rest of them after each question.
    fn batch(&mut self, list: &[String]) -> Done<String> {
        self.think();
        let mut left = list.to_vec();
        loop {
            let steps: Vec<_> = left
                .iter()
                .map(|line| webbatch::split(line).and_then(|words| webbatch::Step::new(&words, words.clone(), None)))
                .collect::<Result<_, _>>()
                .map_err(|e| format!("{e:?}"))?;
            let rig = &mut *self.rig;
            let said = webbatch::run(&steps, None, |step, timeout| Ok(rig.web(&step.words.iter().map(String::as_str).collect::<Vec<_>>(), timeout))).map_err(|e| format!("{e:?}"))?;
            self.told("nyx web batch".len() + left.iter().map(|l| l.chars().count() + 3).sum::<usize>(), &said);
            if !said.starts_with("needs-permission") {
                return good(said);
            }
            self.allow()?;
            let done = said.lines().filter(|l| l.starts_with("step ") && !l.ends_with("not run")).count();
            left.drain(..done);
            left.insert(0, format!("wait {}", said.split_whitespace().nth(1).unwrap_or_default()));
        }
    }

    /// `said` when `text` is in it; else, as after a question, what `words` say.
    fn or(&mut self, said: String, text: &str, words: &[&str]) -> Done<String> {
        if said.contains(text) {
            return Ok(said);
        }
        let said = self.one(words)?;
        if said.contains(text) { Ok(said) } else { Err(format!("no {text:?} in {}", said.chars().take(600).collect::<String>())) }
    }

    fn flow(&mut self, args: &[&str], input: &str) -> Done<String> {
        let folder = self.rig.file("data");
        let mut args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let first = args.clone();
        loop {
            let with = webflowrun::With { store: Store::new(&folder), most: None, input: &mut || Ok(input.to_string()), cwd: folder.clone() };
            let rig = &mut *self.rig;
            let said = webflowrun::flow(&args, with, &mut |words, timeout| Ok(rig.web(&words.iter().map(String::as_str).collect::<Vec<_>>(), timeout)))?;
            println!("flow {args:?}\n    {}", said.replace('\n', "\n    "));
            self.told("nyx web flow ".len() + args.join(" ").chars().count() + if args[0] == "run" { input.chars().count() } else { 0 }, &said);
            if !said.starts_with("needs-permission") {
                return good(said);
            }
            self.allow()?;
            let hint: Vec<&str> = said.rsplit("--wait ").next().unwrap_or_default().split_whitespace().take(3).collect();
            let [prompt, _, from] = hint[..] else { return Err(format!("no way on in {said}")) };
            args = first.iter().cloned().chain(["--wait", prompt, "--from", from].map(String::from)).collect();
        }
    }

    /// A `shot`, alone or as the last step of a batch, and one more call to open
    /// what it wrote. The parts of the page the pictures show.
    fn shot(&mut self, before: &[String], words: &[&str]) -> Done<Vec<[f64; 4]>> {
        let file = self.rig.file("look.png");
        let files = || (0..9).map(|n| webpictures::file(&file, n)).collect::<Vec<PathBuf>>();
        for old in files() {
            let _ = std::fs::remove_file(old);
        }
        let path = file.to_str().ok_or("a path")?.to_string();
        let words = [&["shot"], words, &[path.as_str()]].concat();
        let said = if before.is_empty() { self.one(&words)? } else { self.batch(&[before, &[words.iter().map(|w| quoted(w)).collect::<Vec<_>>().join(" ")]].concat())? };
        let ways: Vec<&str> = said.lines().filter(|l| l.contains("of the picture is ")).collect();
        let mut parts = Vec::new();
        for (n, file) in files().iter().filter(|f| f.exists()).enumerate() {
            let (width, height) = crate::webmarks::png_size(&std::fs::read(file).map_err(|e| e.to_string())?).ok_or("no picture")?;
            self.run.picture(width, height);
            let line = ways.get(n).or(ways.last()).ok_or_else(|| format!("no way back in {said}"))?;
            let point = |x: f64, y: f64| -> [f64; 2] { leads(line, (x, y)).split_once(',').map(|(x, y)| [x.parse().unwrap_or(-1.0), y.parse().unwrap_or(-1.0)]).unwrap_or_default() };
            let ([x, y], [right, bottom]) = (point(0.0, 0.0), point(width.into(), height.into()));
            parts.push([x, y, right - x, bottom - y]);
        }
        if !parts.is_empty() {
            self.run.calls += 1;
            self.run.wrote += path.len();
        }
        Ok(parts)
    }
}

// --- The tasks ------------------------------------------------------------------

fn check(is: bool, what: &str) -> Done {
    if is { Ok(()) } else { Err(what.into()) }
}

/// Task 1, with the login and the list laid out as `layout` says.
fn login(way: Way, rig: &mut dyn Both, run: &mut Run, server: &Server, layout: &str) -> Done {
    let url = server.url(&format!("/login?l={layout}"));
    let pay = format!("/paid/{ORDER}");
    let paid = server.times("GET", &pay);
    if way.looks() {
        let mut e = Eyes { rig: &mut *rig, run, way, seen: HashMap::new(), acted: false };
        e.open(&url)?;
        e.click("email")?;
        e.write("anna@example.test")?;
        e.click("password")?;
        e.write(SECRET)?;
        e.click("signin")?;
        e.click(&format!("pay{ORDER}"))?;
        e.find("paid")?;
    } else {
        let mut h = Hands { rig: &mut *rig, run, way };
        let page = h.one(&["open", &url, "--read"])?;
        let (email, password, go) = (at(&page, " field Email")?, at(&page, " field Password")?, at(&page, " Sign in]")?);
        let row = |page: &str| page.lines().find(|l| l.contains(ORDER) && l.contains(" Pay]")).map(String::from).ok_or_else(|| format!("no row in {page}")).and_then(|l| at(&l, " Pay]"));
        if way == Way::Single {
            h.one(&["type", &email, "anna@example.test"])?;
            h.one(&["type", &password, SECRET])?;
            let said = h.one(&["click", &go, "--read"])?;
            let page = h.or(said, " Pay]", &["read"])?;
            let said = h.one(&["click", &row(&page)?, "--read"])?;
            h.or(said, "Thank you", &["read"])?;
        } else {
            let said = h.batch(&[format!("type {email} anna@example.test"), format!("type {password} \"{SECRET}\""), format!("click {go} --find {ORDER}")])?;
            let page = h.or(said, " Pay]", &["read", "--find", ORDER])?;
            let said = h.one(&["click", &row(&page)?, "--find", "Thank you"])?;
            h.or(said, "# Thank you", &["read", "--find", "Thank you"])?;
        }
    }
    check(server.times("GET", &pay) == paid + 1, "the order was not paid once")?;
    check(rig.js("location.pathname")? == pay, "the last page is another")
}

fn form(way: Way, rig: &mut dyn Both, run: &mut Run, server: &Server) -> Done {
    let url = server.url("/form");
    if way.looks() {
        let mut e = Eyes { rig: &mut *rig, run, way, seen: HashMap::new(), acted: false };
        e.open(&url)?;
        for (name, _, value) in FIELDS {
            e.click(name)?;
            e.write(value)?;
        }
        e.click("express")?;
        e.click("agree")?;
        e.click("send")?;
        e.find("sent")?;
    } else {
        let mut h = Hands { rig: &mut *rig, run, way };
        let page = h.one(&["open", &url, "--read"])?;
        let fields = FIELDS.iter().map(|(_, label, value)| Ok((at(&page, &format!(" field {label}"))?, *value))).collect::<Done<Vec<_>>>()?;
        let (express, agree, send) = (at(&page, "Express delivery")?, at(&page, "I agree")?, at(&page, " Send request]")?);
        let said = if way == Way::Single {
            for (field, value) in &fields {
                h.one(&["type", field, value])?;
            }
            h.one(&["click", &express])?;
            h.one(&["click", &agree])?;
            h.one(&["click", &send, "--read"])?
        } else {
            let mut list: Vec<String> = fields.iter().map(|(field, value)| format!("type {field} \"{value}\"")).collect();
            list.extend([format!("click {express}"), format!("click {agree}"), format!("click {send} --read")]);
            h.batch(&list)?
        };
        h.or(said, "Request received", &["read"])?;
    }
    let sent = rig.js("location.search")?;
    check(sent.trim_start_matches('?') == SENT, &format!("sent {sent}"))
}

fn long(way: Way, rig: &mut dyn Both, run: &mut Run, server: &Server) -> Done {
    let url = server.url("/long");
    if way.looks() {
        let mut e = Eyes { rig, run, way, seen: HashMap::new(), acted: false };
        e.open(&url)?;
        return e.scroll_to("fact");
    }
    let mut h = Hands { rig, run, way };
    if way != Way::Single {
        return check(h.one(&["open", &url, "--find", "K-7"])?.contains(FACT), "the fact was not given");
    }
    let mut said = h.one(&["open", &url, "--read"])?;
    for part in 2..9 {
        if said.contains(FACT) {
            return Ok(());
        }
        said = h.one(&["read", "--part", &part.to_string()])?;
    }
    Err("the fact was not given".into())
}

fn late(way: Way, rig: &mut dyn Both, run: &mut Run, server: &Server) -> Done {
    let url = server.url("/late");
    if way.looks() {
        let mut e = Eyes { rig: &mut *rig, run, way, seen: HashMap::new(), acted: false };
        e.open(&url)?;
        e.click("count")?;
        e.click("open")?;
        e.find("first")?;
    } else {
        let mut h = Hands { rig: &mut *rig, run, way };
        let page = h.one(&["open", &url, "--read"])?;
        let gives = if way == Way::Single { vec!["--read"] } else { vec!["--find", "Open the first"] };
        let page = h.one(&[&["click", &at(&page, " Count]")?, "--until-text", "3 results"], &gives[..]].concat())?;
        let said = h.one(&["click", &at(&page, " Open the first one]")?, "--read"])?;
        h.or(said, "Result one", &["read"])?;
    }
    check(rig.js("location.pathname")? == "/first", "the result was not opened")
}

fn sparse(way: Way, rig: &mut dyn Both, run: &mut Run, url: &str) -> Done {
    if way.looks() {
        let mut e = Eyes { rig, run, way, seen: HashMap::new(), acted: false };
        e.open(url)?;
        for n in 1..=3 {
            e.click("next")?;
            // Each change is looked at before the next.
            e.find(&format!("jam{n}"))?;
        }
        return Ok(());
    }
    let mut h = Hands { rig, run, way };
    let page = h.one(&["open", url, "--read"])?;
    let mut next = at(&page, " Check the next one]")?;
    if way == Way::Crops {
        h.shot(&[], &["--small"])?;
    }
    for n in 1..=3 {
        let text = format!("jammed {n}");
        match way {
            Way::Single => {
                let page = h.one(&["click", &next, "--read"])?;
                check(page.contains(&text), "the change was not given")?;
                next = at(&page, " Check the next one]")?;
            }
            Way::Batch => check(h.one(&["click", &next, "--changes"])?.contains(&text), "the change was not given")?,
            _ => {
                let parts = h.shot(&[format!("click {next}")], &["--changes"])?;
                let at: Vec<f64> = serde_json::from_str(&h.rig.js(&format!("(() => {{ const r = document.querySelector('[data-t=jam{n}]').getBoundingClientRect(); return JSON.stringify([r.left, r.top, r.right, r.bottom]); }})()"))?).map_err(|e| e.to_string())?;
                let shows = |p: &[f64; 4]| p[0] <= at[0] && p[1] <= at[1] && p[0] + p[2] >= at[2] && p[1] + p[3] >= at[3];
                check(parts.iter().any(shows), &format!("{at:?} is in none of {parts:?}"))?;
            }
        }
    }
    Ok(())
}

fn canvas(way: Way, rig: &mut dyn Both, run: &mut Run, server: &Server) -> Done {
    let url = server.url("/canvas");
    if way.looks() {
        let mut e = Eyes { rig: &mut *rig, run, way, seen: HashMap::new(), acted: false };
        e.open(&url)?;
        let [x, y, ..] = e.find("chart")?;
        e.click_at(x + DRAWN.0, y + DRAWN.1)?;
        e.show()?;
    } else {
        let mut h = Hands { rig: &mut *rig, run, way };
        let page = h.one(&["open", &url, "--read"])?;
        let chart = page.split("nyx web read --ocr ").nth(1).and_then(|t| t.split_whitespace().next()).ok_or_else(|| format!("no canvas in {page}"))?.to_string();
        if way == Way::Crops {
            h.shot(&[], &["--small"])?;
            let r: Vec<f64> = serde_json::from_str(&h.rig.js("(() => { const r = document.querySelector('canvas').getBoundingClientRect(); return JSON.stringify([r.left, r.top]); })()")?).map_err(|e| e.to_string())?;
            let point = format!("click --at {},{}", r[0] + DRAWN.0, r[1] + DRAWN.1);
            check(!h.shot(&[point], &["--changes"])?.is_empty(), "no picture of the change")?;
        } else {
            let words = h.one(&["read", "--ocr", &chart])?;
            check(words.contains(TOTAL), &format!("read as {words}"))?;
            let point = words.lines().find(|l| l.contains("Approve")).and_then(|l| l.split_whitespace().next()).ok_or("the button was not read")?.to_string();
            let words = if way == Way::Single {
                h.one(&["click", "--at", &point])?;
                h.one(&["read", "--ocr", &chart])?
            } else {
                h.batch(&[format!("click --at {point}"), format!("read --ocr {chart}")])?
            };
            check(words.contains("Approved"), &format!("after the click: {words}"))?;
        }
    }
    check(rig.js("document.body.dataset.approved || ''")? == "1", "it was not approved once")
}

fn motion(way: Way, rig: &mut dyn Both, run: &mut Run, server: &Server) -> Done {
    let url = server.url("/motion");
    let done = if way.looks() {
        let mut e = Eyes { rig: &mut *rig, run, way, seen: HashMap::new(), acted: false };
        e.open(&url).and_then(|()| e.click("follow")).and_then(|()| e.find("following").map(drop))
    } else {
        let mut h = Hands { rig: &mut *rig, run, way };
        let gives: &[&str] = if way == Way::Single { &["--read"] } else { &["--find", "Mai Tran"] };
        // Not the name in the first line, which says what was looked for.
        let button = |page: &str| page.split_once('\n').unwrap_or_default().1.split_once("Mai Tran").ok_or("no Mai Tran".to_string()).and_then(|(_, rest)| Ok(rest.split_once("[e").ok_or("no button after the name")?.1.split([' ', ']']).next().map(|n| format!("e{n}")).unwrap_or_default()));
        let open: &[&str] = if way == Way::Single { &["open", &url] } else { &["open", &url, "--until-text", "Mai Tran"] };
        let said = h.one(&[open, gives].concat())?;
        let said = h.one(&[&["click", &button(&said)?, "--until-text", "Following"], gives].concat())?;
        check(said.contains("Following"), "the reply does not say so")
    };
    // What was hit tells more than that the right one was not.
    let hit = rig.js("document.body.dataset.followed || ''")?;
    check(hit == "Mai Tran", &format!("followed {hit:?}")).and(done)
}

fn complex(way: Way, rig: &mut dyn Both, run: &mut Run, server: &Server) -> Done {
    let url = server.url("/complex");
    let (name, email) = ("Anna Berg", "anna@example.test");
    let mut told = None;
    if way.looks() {
        let mut e = Eyes { rig: &mut *rig, run, way, seen: HashMap::new(), acted: false };
        e.open(&url)?;
        e.click("name")?;
        e.write(name)?;
        e.click("email")?;
        e.write(email)?;
        e.click("send")?;
        e.scroll_to("row100")?;
    } else {
        let mut h = Hands { rig: &mut *rig, run, way };
        if way == Way::Single {
            let page = h.one(&["open", &url, "--read"])?;
            let (n, m, send) = (at(&page, " field Name")?, at(&page, " field Email")?, at(&page, " Send]")?);
            h.one(&["type", &n, name])?;
            h.one(&["type", &m, email])?;
            h.one(&["click", &send, "--read"])?;
            // Until the row is there: more come when the end is in view.
            let mut said = h.one(&["scroll", "bottom", "--read"])?;
            for _ in 0..4 {
                if said.contains("\n100 | ") {
                    break;
                }
                h.run.again += 1;
                said = h.one(if said.contains("read --part 2") { &["read", "--part", "2"] } else { &["scroll", "bottom", "--read"] })?;
            }
            told = Some(said);
        } else {
            let page = h.one(&["open", &url, "--find", "Email"])?;
            let page = if page.contains(" Send]") && page.contains(" field Name") { page } else { h.one(&["read", "--main"])? };
            let (n, m, send) = (at(&page, " field Name")?, at(&page, " field Email")?, at(&page, " Send]")?);
            let mut said = h.batch(&[format!("type {n} \"{name}\""), format!("type {m} {email}"), format!("click {send} --changes"), "scroll bottom --find \"100 | \"".into()])?;
            for _ in 0..4 {
                if said.contains("\n100 | ") {
                    break;
                }
                h.run.again += 1;
                said = h.one(&["read", "--find", "100 | "])?;
            }
            told = Some(said);
        }
    }
    let state = rig.js("(() => { const v = (id) => document.getElementById(id); return [v('name').value, v('email').value, v('name-error').textContent, v('email-error').textContent, document.body.dataset.sent].join('|'); })()")?;
    check(state == format!("{name}|{email}|||1"), &format!("the form is {state}"))?;
    if let Some(told) = told {
        let row = rig.js("[...document.getElementById('row100').cells].map((c) => c.textContent).join(' | ')")?;
        check(told.contains(&row), "the row was not given")?;
    }
    Ok(())
}

/// Task 1 five times: as it was at first, and from the fourth on laid out anew.
fn repeat(way: Way, rig: &mut dyn Both, run: &mut Run, server: &Server, number: usize) -> Done {
    let name = format!("pay{number}");
    for (n, layout) in ["1", "1", "1", "2", "2"].into_iter().enumerate() {
        let before = run.calls;
        if way != Way::Flow {
            login(way, rig, run, server, layout)?;
        } else if n == 0 {
            // Done once as in C, and kept.
            login(Way::Batch, rig, run, server, layout)?;
            Hands { rig: &mut *rig, run, way }.flow(&["save", &name, "--done-text", "Thank you"], "")?;
        } else {
            let paid = server.times("GET", &format!("/paid/{ORDER}"));
            let input = format!("l={layout}\nemail=anna@example.test\npassword={SECRET}\n");
            Hands { rig: &mut *rig, run, way }.flow(&["run", &name, "-"], &input)?;
            check(server.times("GET", &format!("/paid/{ORDER}")) == paid + 1, "the order was not paid once")?;
        }
        run.each.push(run.calls - before);
    }
    Ok(())
}

/// The page is looked at once, and then three times more though nothing happens.
/// Only those three count.
fn unchanged(way: Way, rig: &mut dyn Both, run: &mut Run, url: &str) -> Done {
    if way.looks() {
        let mut e = Eyes { rig, run, way, seen: HashMap::new(), acted: false };
        e.open(url)?;
        *e.run = Run::default();
        for _ in 0..3 {
            e.look()?;
        }
        return Ok(());
    }
    let mut h = Hands { rig, run, way };
    h.one(&["open", url, "--read"])?;
    if way == Way::Crops {
        h.shot(&[], &["--small"])?;
    }
    *h.run = Run::default();
    for _ in 0..3 {
        h.rig.rest(PAUSE);
        if way == Way::Crops {
            h.shot(&[], &["--changes"])?;
        } else {
            h.one(&["read", "--changes"])?;
        }
    }
    Ok(())
}

// --- Running and keeping --------------------------------------------------------

/// Where the numbers go: the folder that was asked for.
pub fn folder() -> PathBuf {
    std::env::var_os("NYX_COMPARE").map(PathBuf::from).expect("NYX_COMPARE names the folder for the numbers")
}

fn times() -> usize {
    std::env::var("NYX_COMPARE_RUNS").ok().and_then(|n| n.parse().ok()).unwrap_or(5)
}

/// Runs one task in all its ways, in turns, and writes the numbers of each run.
pub fn part(rig: &mut dyn Both, engine: &str, task: &str) {
    let (_, title, ways) = TASKS.into_iter().find(|(name, ..)| *name == task).expect("a task of this name");
    let server = Server::start(site);
    rig.place(PAGE.0, PAGE.1);
    let mut kept = Vec::new();
    // `unchanged` is done in a page that stands still, and in one with a spinner.
    let pages: &[&str] = if task == "unchanged" { &["/sparse", "/sparse?turns"] } else { &[""] };
    for number in 0..times() {
        for page in pages {
            for turn in 0..ways.len() {
                // Another one goes first each time.
                let way = ways[(turn + number) % ways.len()];
                rig.web(&["open", &server.url("/blank")], None);
                rig.by_hand(way.looks());
                rig.rest(Duration::from_millis(300));
                let mut run = Run::default();
                let meter = Meter::start(rig.pids());
                let since = Instant::now();
                let done = match task {
                    "login" => login(way, rig, &mut run, &server, "1"),
                    "form" => form(way, rig, &mut run, &server),
                    "long" => long(way, rig, &mut run, &server),
                    "late" => late(way, rig, &mut run, &server),
                    "sparse" => sparse(way, rig, &mut run, &server.url("/sparse")),
                    "shifting" => sparse(way, rig, &mut run, &server.url("/sparse?shifts")),
                    "canvas" => canvas(way, rig, &mut run, &server),
                    "motion" => motion(way, rig, &mut run, &server),
                    "complex" => complex(way, rig, &mut run, &server),
                    "repeat" => repeat(way, rig, &mut run, &server, number),
                    "unchanged" => unchanged(way, rig, &mut run, &server.url(page)),
                    _ => unreachable!(),
                };
                let wall = since.elapsed();
                meter.now(rig.pids());
                let used = meter.end();
                rig.by_hand(false);
                let ms = |d: Duration| (d.as_secs_f64() * 1e4).round() / 10.0;
                let mb = |b: u64| (b as f64 / 1e5).round() / 10.0;
                println!("RUN {engine} {task}{page} {}: {} calls, {} ms, {done:?}", way.name(), run.calls, ms(wall));
                kept.push(json!({
                    "way": format!("{}{}", way.name(), if page.contains("turns") { ", with a spinner" } else { "" }),
                    "ok": done.is_ok(), "why": done.err(), "calls": run.calls, "again": run.again, "each": run.each,
                    "pictures": run.pictures, "tokens": run.tokens, "given": run.given, "wrote": run.wrote,
                    "asked": run.asked, "person": ms(run.person), "wall": ms(wall), "cpu_here": ms(used.here), "cpu_engine": ms(used.engine),
                    "memory": used.memory.map(mb), "added": mb(used.added),
                }));
            }
        }
    }
    let to = folder().join("parts");
    std::fs::create_dir_all(&to).unwrap();
    let models: Vec<&str> = MODELS.iter().map(|m| m.name()).collect();
    let part = json!({"engine": engine, "task": task, "title": title, "models": models, "runs": kept});
    std::fs::write(to.join(format!("{engine}-{task}.json")), part.to_string()).unwrap();
}

/// Puts the parts together: a table, `results.json` and `report.html`.
pub fn tell(folder: &Path) {
    report::write(folder);
}
