//! Workflows of `nyx web`: steps that once worked, kept to be run again. A
//! flow holds what was done and how to tell each element again (`webfit`),
//! never what was typed: that is a parameter, given with each run. It is kept
//! as a file each in NyX's data folder, and what is in one is checked as
//! something anybody could have written.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::browsing::{self, Dialogs};
use crate::pagescript::mouse::How;
use crate::pagescript::{Key, Way};
use crate::webfit::Element;
use crate::webview::composed;
use crate::webtyped::{self, Looked, TELLING, Texts, Typed};

const VERSION: u64 = 1;
/// Most steps of a flow, and most parameters.
pub const MOST: usize = 50;
const MOST_PARAMS: usize = 40;
/// Bytes of all that was typed: each step is searched for each line of it.
const MOST_TYPED: usize = 2 << 20;
/// Longest text in a flow, and longest address.
pub const MOST_TEXT: usize = 500;
const MOST_ADDRESS: usize = 2048;
const MOST_FILE: u64 = 256 << 10;
/// How many pixels a drag goes to one side.
const MOST_FAR: f64 = 10000.0;
const MOST_NAME: usize = 64;
/// Longest wait a step may have of its own.
pub const MOST_SECONDS: u64 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    /// Never told again, neither in a reply nor anywhere else.
    Secret,
    File,
}

/// What a run has to be given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub key: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Does {
    Open,
    Click,
    Hover,
    Drag,
    Type,
    Press,
    Scroll,
    Back,
    Forward,
    Reload,
    Wait,
}

/// What a step waits for; one of the three.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wait {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gone: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u64>,
}

/// One step. `{key}` in a text stands for that parameter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(rename = "do")]
    pub does: Does,
    /// For `open`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The page it was done on (see `place`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<Element>,
    /// For `click`: how, when it is no plain one.
    #[serde(default, skip_serializing_if = "How::is_plain")]
    pub how: How,
    /// For `drag`: the element it goes to, or how far it goes; one of the two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Element>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<(f64, f64)>,
    /// For `type`: the parameter that is typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// For `click`: the parameters whose files the page gets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// For `press`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// For `scroll`: `down` and so on, and how many screens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub way: Option<(String, u32)>,
    /// For `click` and `press` on what they turn on and off: what it was after
    /// that. What is so already is left alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// It sends a form: to this site, empty for what is none of the web.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submits: Option<String>,
    /// For `click`, `press` and `type`: what is said to what the page asks then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialogs: Option<Dialogs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Wait>,
    /// The page that was there after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leads: Option<String>,
}

/// How it is known that all of it worked: one of the two.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Done {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    pub version: u64,
    pub params: Vec<Param>,
    pub steps: Vec<Step>,
    pub done: Done,
}

/// What `save` writes, and what the agent has to know of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub flow: Flow,
    pub notes: Vec<String>,
}

// --- Addresses --------------------------------------------------------------

/// `url` as scheme, host with its port, and what follows.
fn parts(url: &str) -> Option<(String, &str)> {
    let (host, port) = browsing::authority(url)?;
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let port = port.filter(|&p| p != if scheme == "https" { 443 } else { 80 }).map(|p| format!(":{p}")).unwrap_or_default();
    Some((format!("{scheme}://{host}{port}"), &rest[rest.find(['/', '?', '#']).unwrap_or(rest.len())..]))
}

/// The scheme, host and port of `url`; `None` for what is not of the web.
pub fn origin(url: &str) -> Option<String> {
    parts(url).map(|p| p.0)
}

fn segments(rest: &str) -> Vec<String> {
    let path = rest.split(['?', '#']).next().unwrap_or_default();
    path.trim_matches('/').split('/').filter(|s| !s.is_empty()).map(|s| s.replace('*', "%2A")).collect()
}

fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::with_capacity(bytes.len()), 0);
    while at < bytes.len() {
        let code = bytes.get(at + 1..at + 3).filter(|_| bytes[at] == b'%').and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        match code {
            Some(b) => (out.push(b), at += 3).1,
            None => (out.push(if bytes[at] == b'+' { b' ' } else { bytes[at] }), at += 1).1,
        }
    }
    composed(&String::from_utf8_lossy(&out))
}

fn encoded(text: &str) -> String {
    let one = |b: u8| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") };
    text.bytes().map(one).collect()
}

/// The same with the signs left that part a whole fragment, or a whole pair of a
/// query: what reads it looks for them.
fn encoded_whole(text: &str) -> String {
    ["/", "?", "=", ":", "&"].iter().fold(encoded(text), |out, sign| out.replace(&encoded(sign), sign))
}

/// A part of a path that names one thing, such as a number or a token.
fn made_up(segment: &str) -> bool {
    let digit = |b: u8| b.is_ascii_digit();
    let run = segment.as_bytes().split(|&b| !digit(b)).map(<[u8]>::len).max().unwrap_or(0);
    run == segment.len() || run >= 3 || is_token(segment)
}

/// It may be as good as a password.
fn is_token(segment: &str) -> bool {
    let long = |part: &str| part.len() >= 16 && part.bytes().any(|b| b.is_ascii_digit()) && part.bytes().any(|b| b.is_ascii_alphabetic());
    // The name of a file ends with a dot and a few letters; a token can have
    // dots between its parts.
    let file = segment.split_once('.').is_some_and(|(_, end)| (1..=5).contains(&end.len()) && end.bytes().all(|b| b.is_ascii_alphanumeric()));
    !file && segment.split('.').any(long)
}

/// Where a page is, as a flow keeps it: its site and its path, with `*` for
/// each part that is a number, a token or something that was `typed`. What a
/// query or a fragment says is left out.
fn place(url: &str, typed: &impl Fn(&str) -> bool) -> Option<String> {
    let (site, rest) = parts(url)?;
    let all = segments(rest);
    // Over several parts it stands in each.
    let over = !all.iter().any(|s| typed(&decoded(s))) && typed(&decoded(&all.join(" ")));
    let kept = |s: String| if over || made_up(&s) || typed(&decoded(&s)) { "*".into() } else { s };
    Some(format!("{site}/{}", all.into_iter().map(kept).collect::<Vec<_>>().join("/")))
}

/// Whether the page at `url` is at the `place` a flow keeps.
pub fn is_at(place: &str, url: &str) -> bool {
    let (Some((site, path)), Some((here, rest))) = (parts(place), parts(url)) else { return false };
    let wanted: Vec<&str> = path.trim_matches('/').split('/').filter(|s| !s.is_empty()).collect();
    let is = segments(rest);
    site == here && wanted.len() == is.len() && wanted.iter().zip(&is).all(|(want, is)| *want == "*" || want == is)
}

/// What an address says without its query, for a reply.
pub fn told(url: &str) -> String {
    let short = parts(url).map(|(site, rest)| format!("{}{}", site.split_once("://").map_or("", |s| s.1), rest.split(['?', '#']).next().unwrap_or_default()));
    short.map(|s| s.trim_end_matches('/').to_string()).unwrap_or_else(|| "no page of the web".into())
}

// --- Parameters -------------------------------------------------------------

/// A key made of `name`; `None` when nothing of it can be typed anywhere.
fn key_of(name: &str) -> Option<String> {
    if !name.is_ascii() {
        return None;
    }
    let words: Vec<String> = name.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    let mut key = String::new();
    for word in words.iter().take(4) {
        if key.len() + word.len() < 32 {
            key.push_str(if key.is_empty() { "" } else { "_" });
            key.push_str(word);
        }
    }
    (!key.is_empty()).then_some(key)
}

fn is_key(key: &str) -> bool {
    (1..=40).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') && !key.starts_with('-')
}

/// The parameters named in `text`, of those that are `known`.
fn named<'a>(text: &str, known: &'a [Param]) -> Vec<&'a Param> {
    known.iter().filter(|p| text.contains(&format!("{{{}}}", p.key))).collect()
}

/// `text` with the values of the parameters it names. A value is not looked
/// through again.
fn filled(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let known = rest[start + 1..].split_once('}').and_then(|(key, after)| Some((value(key)?, after)));
        match known {
            Some((value, after)) => {
                out.push_str(&value);
                rest = after;
            }
            None => {
                out.push('{');
                rest = &rest[start + 1..];
            }
        }
    }
    out + rest
}

/// The same of an address, whose values are to stay in their places.
fn address(url: &str, value: &impl Fn(&str) -> Option<String>) -> String {
    let part = |text: &str| filled(text, |key| value(key).map(|v| encoded(&v)));
    let (rest, fragment) = url.split_once('#').map_or((url, None), |(rest, f)| (rest, Some(f)));
    let (path, query) = rest.split_once('?').map_or((rest, None), |(path, q)| (path, Some(q)));
    // One that is all of a pair has the name in it; it still is only one pair.
    let pair = |text: &str| if text.starts_with('{') && !text.contains('=') { filled(text, |key| value(key).map(|v| encoded_whole(&v).replace('&', "%26"))) } else { part(text) };
    let query = query.map(|q| format!("?{}", q.split('&').map(pair).collect::<Vec<_>>().join("&")));
    let fragment = fragment.map(|f| format!("#{}", filled(f, |key| value(key).map(|v| encoded_whole(&v)))));
    part(path) + &query.unwrap_or_default() + &fragment.unwrap_or_default()
}

/// `text` with `{key}` in place of `value`, where that stands as words of its
/// own.
fn without(text: &str, value: &str, key: &str) -> String {
    let (mut out, mut from) = (String::new(), 0);
    while let Some(at) = text[from..].find(value).map(|at| from + at) {
        let end = at + value.len();
        let apart = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        let whole = apart(text[..at].chars().next_back()) && apart(text[end..].chars().next());
        out.push_str(&text[from..at]);
        out.push_str(&if whole { format!("{{{key}}}") } else { value.to_string() });
        from = end;
    }
    out + &text[from..]
}

// --- What a page records ------------------------------------------------------

/// A step a page did, as it was. What was typed is in it: it never leaves the
/// memory of NyX, and says nothing where it is printed.
#[derive(Clone)]
pub struct Recorded {
    /// Its texts and addresses as they were.
    pub step: Step,
    pub typed: Option<String>,
    /// How many files the page was given.
    pub files: usize,
    /// Why it cannot be done again.
    pub problem: Option<String>,
    /// The person had the page before it.
    pub after_person: bool,
    /// It was answered though what it waited for did not come.
    pub cut: bool,
}

impl std::fmt::Debug for Recorded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Recorded({:?})", self.step.does)
    }
}

impl Step {
    pub fn new(does: Does) -> Step {
        Step { does, url: None, page: None, element: None, how: How::default(), to: None, by: None, value: None, files: Vec::new(), key: None, way: None, on: None, submits: None, dialogs: None, until: None, leads: None }
    }

    /// Every text of it that may name parameters.
    fn texts(&mut self) -> Vec<&mut String> {
        let mut all: Vec<&mut String> = Vec::new();
        for e in self.element.iter_mut().chain(&mut self.to) {
            all.push(&mut e.name);
            if let Some(row) = &mut e.row {
                all.push(&mut row.text);
                all.extend(&mut row.column);
            }
            all.extend([&mut e.near, &mut e.heading, &mut e.form, &mut e.landmark, &mut e.id, &mut e.field].into_iter().flatten());
        }
        if let Some(until) = &mut self.until {
            all.extend([&mut until.text, &mut until.gone].into_iter().flatten());
        }
        all.extend(self.dialogs.iter_mut().flat_map(Dialogs::texts));
        all
    }

    /// The sites it names, besides the address it opens.
    fn sites(&self) -> Vec<&str> {
        let elements = self.element.iter().chain(&self.to).flat_map(|e| [e.link.as_ref(), e.sends.as_ref().map(|s| &s.to)]);
        let of = [self.page.as_ref(), self.leads.as_ref(), self.submits.as_ref()];
        of.into_iter().chain(elements).flatten().filter_map(|url| parts(url).map(|(site, _)| &url[..site.len().min(url.len())])).collect()
    }

    /// The parameters it needs.
    fn needs<'a>(&self, known: &'a [Param]) -> Vec<&'a Param> {
        let mut step = self.clone();
        let mut all: Vec<String> = step.texts().into_iter().map(|t| t.clone()).collect();
        all.extend(self.url.clone());
        let mut needs: Vec<&Param> = all.iter().flat_map(|t| named(t, known)).collect();
        needs.extend(known.iter().filter(|p| self.value.as_ref() == Some(&p.key) || self.files.contains(&p.key)));
        needs
    }

    /// The same with the values its texts name; what is typed and which files
    /// are given stays named.
    pub fn resolved(&self, value: &impl Fn(&str) -> Option<String>) -> Step {
        let mut step = self.clone();
        for text in step.texts() {
            *text = composed(&filled(text, value)).split_whitespace().collect::<Vec<_>>().join(" ");
        }
        step.url = step.url.map(|url| address(&url, value));
        // Entered as it is, spaces and all.
        if let (Some(dialogs), Some(own)) = (&mut step.dialogs, &self.dialogs) {
            dialogs.answer = own.answer.as_ref().map(|text| filled(text, value));
        }
        step
    }

    /// How replies name it.
    pub fn label(&self) -> String {
        let of = self.element.as_ref().map(Element::words).unwrap_or_default();
        let on = match self.on {
            Some(true) => " (to be on)",
            Some(false) => " (to be off)",
            None => "",
        };
        let verb = match self.does {
            Does::Open => format!("open {}", self.url.as_deref().map(told).unwrap_or_default()),
            Does::Click => format!("{} {of}{}{on}", self.how.verb(), self.how.with()),
            Does::Hover => format!("hover {of}"),
            Does::Drag => {
                let by = self.by.map_or_else(|| "to a point".into(), |(dx, dy)| format!("by {dx},{dy}"));
                format!("drag {of} {}", self.to.as_ref().map_or(by, |to| format!("to {}", to.words())))
            }
            Does::Type => format!("type {{{}}} into {of}", self.value.as_deref().unwrap_or_default()),
            Does::Press if of.is_empty() => format!("press {}", self.key.as_deref().unwrap_or_default()),
            Does::Press => format!("press {} in {of}{on}", self.key.as_deref().unwrap_or_default()),
            Does::Scroll => {
                let (way, n) = self.way.clone().unwrap_or_default();
                format!("scroll {way} {n}{}{of}", if of.is_empty() { "" } else { " in " })
            }
            Does::Back => "back".into(),
            Does::Forward => "forward".into(),
            Does::Reload => "reload".into(),
            Does::Wait => "wait".into(),
        };
        let until = self.until.as_ref().map(|u| match u {
            Wait { text: Some(text), .. } => format!(" until “{text}”"),
            Wait { gone: Some(text), .. } => format!(" until “{text}” is gone"),
            _ => " until quiet".into(),
        });
        format!("{verb}{}", until.unwrap_or_default())
    }

    /// Whether it is a step a flow may have. `params`: what its flow declares;
    /// `None` once it is `resolved`.
    pub fn check(&self, params: Option<&[Param]>) -> Result<(), String> {
        let mut own = self.clone();
        let kind = |key: &str| params.map(|all| all.iter().find(|p| p.key == key).map(|p| p.kind));
        let declared = |key: &String, is: &dyn Fn(Kind) -> bool| match kind(key) {
            None => is_key(key),
            Some(kind) => kind.is_some_and(is),
        };
        for text in own.texts() {
            clean(text, MOST_TEXT)?;
            if params.is_some_and(|all| named(text, all).iter().any(|p| p.kind != Kind::Text)) {
                return Err("a secret or a file stands in a text".into());
            }
        }
        let has = [self.url.is_some(), self.value.is_some(), !self.files.is_empty(), self.key.is_some(), self.way.is_some()];
        let takes = [self.does == Does::Open, self.does == Does::Type, self.does == Does::Click && has[2], self.does == Does::Press, self.does == Does::Scroll];
        if has != takes {
            return Err("it has what does not belong to it, or lacks something".into());
        }
        let far = |n: f64| n.is_finite() && n.abs() <= MOST_FAR;
        let drags = match (&self.to, self.by) {
            (None, None) => self.does != Does::Drag,
            (to, by) => self.does == Does::Drag && to.is_some() != by.is_some() && by.is_none_or(|(dx, dy)| far(dx) && far(dy)),
        };
        let how = &self.how;
        if !drags || !how.is_plain() && (self.does != Does::Click || !self.files.is_empty() || how.double && how.right) {
            return Err("it has what does not belong to it, or lacks something".into());
        }
        if self.on.is_some() && (self.element.is_none() || !matches!(self.does, Does::Click | Does::Press)) {
            return Err("it turns on what it does not name".into());
        }
        if let Some(dialogs) = &self.dialogs {
            dialogs.check()?;
            if !matches!(self.does, Does::Click | Does::Press | Does::Type) {
                return Err("it says something to a dialog that it cannot open".into());
            }
        }
        let on_element = matches!(self.does, Does::Click | Does::Hover | Does::Drag | Does::Type);
        let element = match (&self.element, self.does) {
            (Some(e), Does::Click | Does::Hover | Does::Drag | Does::Type | Does::Press | Does::Scroll) => Some(e),
            (None, _) if !on_element => None,
            _ => return Err("it names an element and takes none, or the other way round".into()),
        };
        for e in element.into_iter().chain(&self.to) {
            for site in e.link.iter().chain(e.sends.as_ref().map(|s| &s.to)) {
                if !site.is_empty() && origin(site).as_ref() != Some(site) {
                    return Err("a link or a form of it goes to no site".into());
                }
            }
            clean(&e.sends.as_ref().map(|s| s.method.clone()).unwrap_or_default(), 10)?;
        }
        match (&self.page, self.does) {
            (None, Does::Open) => {}
            (Some(page), does) if does != Does::Open => is_place(page)?,
            _ => return Err("it does not say which page it is for".into()),
        }
        if let Some(leads) = &self.leads {
            is_place(leads)?;
        }
        if self.submits.as_ref().is_some_and(|to| !to.is_empty() && origin(to).as_ref() != Some(to)) {
            return Err("its form goes to no site".into());
        }
        if let Some(url) = &self.url {
            clean(url, MOST_ADDRESS)?;
            let example = filled(url, |key| params.is_none_or(|all| all.iter().any(|p| p.key == key)).then(|| "x".into()));
            let end = url.find("://").map_or(0, |at| at + 3);
            let site = url[end..].split(['/', '?', '#']).next().unwrap_or_default();
            if browsing::host(&example).is_none() || site.contains(['{', '@']) {
                return Err("only http and https addresses open here, with the site written out".into());
            }
            if params.is_some_and(|all| named(url, all).iter().any(|p| p.kind == Kind::File)) {
                return Err("a file stands in an address".into());
            }
        }
        if let Some(value) = &self.value {
            let secret = element.is_some_and(|e| e.secret);
            if !declared(value, &|k| k == if secret { Kind::Secret } else { Kind::Text }) {
                return Err("what is typed is no parameter of the kind its field needs".into());
            }
        }
        if self.files.len() > 10 || !self.files.iter().all(|key| declared(key, &|k| k == Kind::File)) {
            return Err("its files are no parameters".into());
        }
        if self.key.as_ref().is_some_and(|key| Key::named(key).is_none()) {
            return Err("there is no such key".into());
        }
        if self.way.as_ref().is_some_and(|(way, n)| Way::named(way).is_none() || !(1..=100).contains(n)) {
            return Err("it scrolls nowhere".into());
        }
        if self.does == Does::Wait && self.until.is_none() {
            return Err("it waits for nothing".into());
        }
        if let Some(until) = &self.until {
            let given = [until.text.is_some(), until.gone.is_some(), until.quiet].into_iter().filter(|g| *g).count();
            let empty = until.text.iter().chain(&until.gone).any(|t| t.trim().is_empty());
            if given != 1 || empty || (until.quiet && self.does != Does::Wait)  {
                return Err("what it waits for is not one thing".into());
            }
            if until.seconds.is_some_and(|s| s > MOST_SECONDS) {
                return Err(format!("it waits for longer than {MOST_SECONDS} seconds"));
            }
        }
        Ok(())
    }
}

/// A step as the app is asked to do it: with the values its texts name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    pub step: Step,
    /// For `type`: what is typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// For `click`: the files for the page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<PathBuf>,
    /// It is no step: it only looks whether the end is as it should be.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub looks: bool,
}

impl Order {
    /// The words after `nyx web` that ask for it.
    pub fn words(&self) -> Result<Vec<String>, String> {
        Ok(vec![STEP.into(), serde_json::to_string(self).map_err(|e| e.to_string())?])
    }

    pub fn parse(json: &str) -> Result<Order, String> {
        let order: Order = serde_json::from_str(json).map_err(|_| "this is no step of a flow")?;
        if order.looks {
            // To be on a page is something to look for, not to do.
            let step = &order.step;
            if step.does != Does::Wait || step.page.is_some() == step.until.is_some() {
                return Err("this is nothing to look for".into());
            }
            let nowhere = || Some("http://localhost/".to_string());
            let wait = || Some(Wait { quiet: true, ..Wait::default() });
            Step { page: step.page.clone().or_else(nowhere), until: step.until.clone().or_else(wait), ..step.clone() }.check(None)?;
        } else {
            order.step.check(None)?;
        }
        let fits = (order.text.is_some(), order.files.len()) == (order.step.does == Does::Type, order.step.files.len());
        if order.step.does == Does::Open || !fits || !order.files.iter().all(|f| f.is_absolute()) { Err("this is no step of a flow".into()) } else { Ok(order) }
    }
}

/// The words that only `nyx web flow` sends to the app: a step, and the ones
/// the page recorded.
pub const STEP: &str = "flow-step";
pub const RECORDED: &str = "flow-recorded";

/// Whether `text` may stand in a flow.
fn clean(text: &str, most: usize) -> Result<(), String> {
    if text.chars().count() > most || text.chars().any(char::is_control) { Err("a text in it is too long or has control characters".into()) } else { Ok(()) }
}

fn is_place(place: &str) -> Result<(), String> {
    clean(place, MOST_ADDRESS)?;
    let good = parts(place).is_some_and(|(site, rest)| rest.starts_with('/') && !rest.contains(['?', '#']) && place.starts_with(&site));
    if good { Ok(()) } else { Err("a page it names is none of the web".into()) }
}

impl Flow {
    pub fn check(&self) -> Result<(), String> {
        let keys: HashSet<&str> = self.params.iter().map(|p| p.key.as_str()).collect();
        if keys.len() != self.params.len() || keys.len() > MOST_PARAMS || !self.params.iter().all(|p| is_key(&p.key)) {
            return Err("its parameters are not right".into());
        }
        if !(1..=MOST).contains(&self.steps.len()) {
            return Err(format!("it has to have 1 to {MOST} steps"));
        }
        for (n, step) in self.steps.iter().enumerate() {
            step.check(Some(&self.params)).map_err(|why| format!("step {}: {why}", n + 1))?;
        }
        match &self.done {
            Done { text: Some(text), page: None } if !text.trim().is_empty() => {
                clean(text, MOST_TEXT)?;
                if named(text, &self.params).iter().any(|p| p.kind != Kind::Text) {
                    return Err("a secret or a file stands in a text".into());
                }
                Ok(())
            }
            Done { text: None, page: Some(page) } => is_place(page),
            _ => Err("it does not say when it is done".into()),
        }
    }

    /// What a run from step `from` on (counted from 1) has to be given.
    pub fn needs(&self, from: usize) -> Vec<&Param> {
        let steps = self.steps.iter().skip(from - 1).flat_map(|s| s.needs(&self.params));
        let needed: Vec<&Param> = steps.chain(self.done.text.iter().flat_map(|t| named(t, &self.params))).collect();
        self.params.iter().filter(|p| needed.contains(p)).collect()
    }

    /// Its parameters for a person: `email, password (secret)`.
    pub fn params(&self) -> String {
        let one = |p: &Param| match p.kind {
            Kind::Text => p.key.clone(),
            Kind::Secret => format!("{} (secret)", p.key),
            Kind::File => format!("{} (file)", p.key),
        };
        if self.params.is_empty() { "no parameters".into() } else { self.params.iter().map(one).collect::<Vec<_>>().join(", ") }
    }

    /// What of it says something to what the page asks, for a person:
    /// `, with --accept-dialog`.
    pub fn says(&self) -> String {
        let all = self.steps.iter().filter_map(|s| s.dialogs.as_ref());
        let both = all.fold(Dialogs::default(), |all, one| Dialogs { accept: all.accept || one.accept, only: None, answer: all.answer.or(one.answer.clone()) });
        let names = both.names();
        if names.is_empty() { names } else { format!(", with {names}") }
    }

    /// The text that is to be there at its end.
    pub fn done_text(&self, value: &impl Fn(&str) -> Option<String>) -> Option<String> {
        self.done.text.as_ref().map(|text| composed(&filled(text, value)))
    }

    /// All of it, for `nyx web flow show`.
    pub fn show(&self) -> String {
        let mut out = String::new();
        for (n, step) in self.steps.iter().enumerate() {
            let url = step.url.as_ref().map(|url| format!("open {url}"));
            let on = step.page.as_deref().map(|p| format!(", on {}", told(p))).unwrap_or_default();
            let form = if step.submits.is_some() { ", sends a form" } else { "" };
            let label = match (url, &step.until) {
                (Some(url), None) => url,
                _ => step.label(),
            };
            let files: String = step.files.iter().map(|f| format!(", gives {{{f}}}")).collect();
            let says = step.dialogs.as_ref().map(|d| format!(", {}", d.words())).unwrap_or_default();
            out.push_str(&format!("step {}  {label}{files}{says}{form}{on}\n", n + 1));
        }
        let done = match &self.done {
            Done { text: Some(text), .. } => format!("“{text}” is on the page"),
            Done { page, .. } => format!("the page is {}", page.as_deref().map(told).unwrap_or_default()),
        };
        out + &format!("done when {done}")
    }
}

/// The words of a page, as they are compared.
type Words = HashSet<Vec<char>>;

/// What may not be in a flow: all that was typed, each with the words the page
/// had before that.
struct Unsaid {
    all: Vec<(Typed, Looked, Rc<Words>)>,
}

impl Unsaid {
    fn of(records: &[Recorded], typed: &[Typed]) -> Unsaid {
        let before = |typed: &Typed| {
            let Some(at) = typed.at else { return HashSet::new() };
            let mut texts: Vec<String> = Vec::new();
            for record in records.iter().take(at) {
                // What was said to a dialog is the agent's, not the page's.
                let mut step = Step { dialogs: None, ..record.step.clone() };
                texts.extend(step.texts().into_iter().map(|t| t.clone()));
                texts.extend([step.url, step.page, step.leads].into_iter().flatten());
            }
            // Its own field was there before it as well, but not what followed.
            if let Some(own) = records.get(at).filter(|r| r.typed.as_ref() == Some(&typed.value)) {
                let mut step = Step { until: None, dialogs: None, ..own.step.clone() };
                texts.extend(step.texts().into_iter().map(|t| t.clone()));
                texts.extend(step.page);
            }
            webtyped::words(texts.iter().map(String::as_str))
        };
        let none = Rc::default();
        let one = |t: &Typed| (t.clone(), Looked::new(&t.value, t.secret), if t.at.is_some() { Rc::new(before(t)) } else { Rc::clone(&none) });
        Unsaid { all: typed.iter().map(one).collect() }
    }

    /// What of it these texts show that stand together, if any.
    fn shown(&self, texts: &[&str]) -> Option<&Typed> {
        let exact = |t: &Typed| t.secret && t.value.chars().count() >= TELLING && texts.iter().any(|text| text.contains(&t.value));
        let ready = Texts::of(texts.to_vec());
        self.all.iter().find(|(t, looked, own)| exact(t) || looked.is_in(&ready, own)).map(|(t, ..)| t)
    }

    /// A part of an address has any of it that was typed before step `at`, which
    /// is no typing: what a field did not take is no step, and has its number.
    fn in_address(&self, text: &str, at: usize) -> bool {
        let (none, ready) = (HashSet::new(), Texts::of(vec![text]));
        let exact = |t: &Typed| t.value.trim().chars().count() >= TELLING && text.contains(t.value.trim());
        self.all.iter().any(|(t, looked, _)| t.at.is_none_or(|typed| typed <= at) && (exact(t) || looked.is_in(&ready, &none)))
    }

    /// `named`: the agent opened that site itself, whatever it typed before.
    fn in_site(&self, site: &str, named: bool) -> bool {
        self.all.iter().any(|(t, looked, own)| (t.secret || !named) && looked.is_whole_in(site, own))
    }
}

/// The flow of the last `last` of `records`, or of those since the last `open`.
/// `typed`: all that was typed into the page, also before `records` begin.
/// `done`: a text that is there at its end.
pub fn draft(records: &[Recorded], typed: &[Typed], last: Option<usize>, done: Option<&str>) -> Result<Draft, String> {
    let from = match last {
        Some(n) if n > records.len() => return Err(format!("this page did only {} steps that can be saved", records.len())),
        Some(n) => records.len() - n,
        None => records.iter().rposition(|r| r.step.does == Does::Open).ok_or("no open is among the last steps of this page; say how many of them with --last N")?,
    };
    let mut taken: Vec<(usize, Recorded)> = Vec::new();
    for (at, record) in records.iter().enumerate().skip(from) {
        // What was typed over was not meant.
        let over = |(_, before): &(usize, Recorded)| before.step.does == Does::Type && record.step.does == Does::Type && before.step.element == record.step.element && before.step.page == record.step.page;
        if taken.last().is_some_and(over) {
            taken.pop();
        }
        taken.push((at, record.clone()));
    }
    if taken.is_empty() || taken.len() > MOST {
        return Err(format!("a flow has 1 to {MOST} steps, and these are {}", taken.len()));
    }
    // The page's texts have each letter in one with its accents.
    let typed: &[Typed] = &typed.iter().map(|t| Typed { value: composed(&t.value), ..t.clone() }).collect::<Vec<_>>();
    for (_, record) in &mut taken {
        record.typed = record.typed.as_deref().map(composed);
        for text in record.step.texts() {
            *text = composed(text);
        }
    }
    let done = done.map(composed);
    let done = done.as_deref();
    if typed.iter().map(|t| t.value.len()).sum::<usize>() > MOST_TYPED {
        return Err("too much was typed in this pane to look for it in the steps; do them in a new pane and save them there".into());
    }
    let unsaid = Unsaid::of(records, typed);
    let mut notes = Vec::new();
    for (n, (_, record)) in taken.iter().enumerate() {
        let n = n + 1;
        if let Some(why) = &record.problem {
            let label = Some(record.step.label()).filter(|label| unsaid.shown(&[label]).is_none()).map(|label| format!(", {label},")).unwrap_or_default();
            return Err(format!("step {n}{label} cannot be found again: {why}; --last N leaves out what is before the last N steps"));
        }
        if record.after_person && n > 1 {
            notes.push(format!("the person had the page before step {n}; what they did there is no step of it"));
        }
        if record.step.until.as_ref().is_some_and(|u| u.seconds == Some(MOST_SECONDS)) {
            notes.push(format!("step {n} waits for {MOST_SECONDS} seconds, as long as a step of a flow can"));
        }
        if record.cut {
            notes.push(format!("what step {n} waited for did not come then, so it waits for nothing"));
        }
        if let Some(text) = record.step.dialogs.as_ref().and_then(|d| d.answer.as_ref()) {
            notes.push(format!("step {n} enters “{text}” when the page asks for a text; that is kept in the flow as it is"));
        }
        if record.step.element.iter().chain(&record.step.to).any(Element::alike) {
            notes.push(format!("nothing tells the element of step {n} from its equals, so a run stops there"));
        }
    }
    // Braces that are the page's own stand for nothing.
    let mut braces: Vec<String> = done.map(String::from).into_iter().collect();
    for (_, record) in &mut taken {
        braces.extend(record.step.texts().into_iter().map(|t| t.clone()));
        braces.extend(record.step.url.clone());
    }
    braces.retain(|text| text.contains('{'));
    // Which parameters there are, and what they stood for.
    let mut params: Vec<Param> = Vec::new();
    let mut values: Vec<(String, String)> = Vec::new();
    let mut secrets: Vec<String> = Vec::new();
    let mut steps: Vec<Step> = Vec::new();
    for (at, record) in &mut taken {
        let mut add = |name: String, kind: Kind, value: &str| {
            let free = |key: &String| !params.iter().any(|p| p.key == *key) && !braces.iter().any(|text| text.contains(&format!("{{{key}}}")));
            let key = std::iter::once(name.clone()).chain((2..).map(|n| format!("{name}_{n}"))).find(free).unwrap_or(name);
            params.push(Param { key: key.clone(), kind });
            match kind {
                Kind::Text => values.push((key.clone(), value.to_string())),
                Kind::Secret => secrets.push(value.to_string()),
                Kind::File => {}
            }
            key
        };
        let mut step = record.step.clone();
        if let Some(url) = &step.url {
            step.url = Some(kept_url(url, &|text| unsaid.in_address(text, *at), &mut add)?);
        }
        // A name of the page can show what was typed.
        let key = |name: &str| key_of(name).filter(|_| !unsaid.in_address(name, usize::MAX));
        let of = |e: &Element| key(&e.name).or(e.field.as_deref().and_then(key)).or(e.id.as_deref().and_then(key));
        let named = step.element.as_ref().and_then(of);
        if let Some(typed) = &record.typed {
            let e = step.element.as_ref().ok_or("a step that types has no field")?;
            let kind = if e.secret { Kind::Secret } else { Kind::Text };
            let name = step.value.take().or(named.clone()).unwrap_or_else(|| "text".into());
            step.value = Some(add(name, kind, if e.takes_words() { typed } else { "" }));
        }
        let given = std::mem::take(&mut step.files);
        for n in 0..record.files {
            let name = given.get(n).cloned().or(named.clone()).unwrap_or_else(|| "file".into());
            step.files.push(add(name, Kind::File, ""));
        }
        steps.push(step);
    }
    // The longest first: one can be a part of another.
    values.retain(|(_, value)| value.trim().chars().count() >= TELLING);
    values.sort_by_key(|(_, value)| std::cmp::Reverse(value.len()));
    let secret = |of: &str| format!("{of} has a text with a secret in it, so nothing was saved");
    // Has the parameter stand where the page says its value.
    let mut fills = |texts: Vec<&mut String>, of: &str| {
        for text in texts {
            if secrets.iter().any(|s| s.chars().count() >= TELLING && text.contains(s.as_str())) {
                return Err(secret(of));
            }
            let mut keys = Vec::new();
            for (key, value) in &values {
                let with = without(text, value.trim(), key);
                if with != *text {
                    *text = with;
                    keys.push(format!("{{{key}}}"));
                }
            }
            if !keys.is_empty() {
                notes.push(format!("{of} has {} where that was typed: “{text}”", keys.join(" and ")));
            }
        }
        Ok(())
    };
    // What the texts show besides.
    let shown = |texts: Vec<&mut String>| {
        let left: Vec<String> = texts.into_iter().map(|text| filled(text, |key| params.iter().any(|p| p.key == key).then(|| " ".into()))).collect();
        unsaid.shown(&left.iter().map(String::as_str).collect::<Vec<_>>()).map(|t| t.secret)
    };
    let why = |is_secret: bool, of: &str| if is_secret { secret(of) } else { shows(of) };
    for (n, step) in steps.iter_mut().enumerate() {
        let of = format!("step {}", n + 1);
        fills(step.texts(), &of)?;
        // What shows something typed is left out where it is not needed.
        while let Some(is_secret) = shown(step.texts()) {
            let elements = step.element.iter_mut().chain(&mut step.to).filter(|_| !is_secret);
            let spare = elements.into_iter().find_map(|e| e.spare(|text| shown(vec![&mut text.to_string()]).is_some()));
            *spare.ok_or_else(|| why(is_secret, &of))? = None;
        }
        let opened: HashSet<String> = records[..=taken[n].0].iter().filter_map(|r| browsing::host(r.step.url.as_deref()?)).collect();
        let shows_it = |site: &str| unsaid.in_site(site, browsing::host(site).is_some_and(|host| opened.contains(&host)));
        if step.sites().into_iter().chain(step.url.as_deref().and_then(origin).as_deref()).any(shows_it) {
            return Err(shows(&of));
        }
    }
    let mut done = done.map(str::to_string);
    if let Some(text) = &mut done {
        fills(vec![text], "--done-text")?;
        if let Some(is_secret) = shown(vec![text]) {
            return Err(why(is_secret, "--done-text"));
        }
    }
    let is_typed = |text: &str| values.iter().any(|(_, v)| text.contains(v.trim())) || secrets.iter().any(|s| s.chars().count() >= TELLING && text.contains(s.as_str())) || unsaid.in_address(text, usize::MAX);
    for (n, step) in steps.iter_mut().enumerate() {
        for at in [&mut step.page, &mut step.leads].into_iter().flatten() {
            *at = place(at, &is_typed).ok_or_else(|| format!("step {} was on a page that is none of the web", n + 1))?;
        }
    }
    let end = steps.last().and_then(|s| s.leads.clone());
    let done = Done { page: if done.is_some() { None } else { end }, text: done };
    let flow = Flow { version: VERSION, params, steps, done };
    flow.check()?;
    Ok(Draft { flow, notes })
}

/// Why a step that shows what was typed is not saved.
fn shows(of: &str) -> String {
    format!("{of} has a text of the page that shows something typed there before, in part or in another form, so nothing was saved; type it as the page shows it, or leave that step out")
}

/// Whether what is called so in a query is likely a secret. By its words, as
/// `keyword`, `zipcode` and `author` are none.
fn names_secret(name: &str) -> bool {
    const PARTS: [&str; 17] = [
        "token", "secret", "passw", "passphrase", "passcode", "passkey", "apikey", "accesskey", "authkey", "privatekey", "sessionkey", "authcode", "accesscode", "verificationcode",
        "logincode", "credential", "signature",
    ];
    const WORDS: [&str; 9] = ["pass", "pwd", "auth", "session", "sessionid", "sid", "sig", "jwt", "otp"];
    let mut words = vec![String::new()];
    let mut small = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || (small && c.is_uppercase()) {
            words.push(String::new());
        }
        small = c.is_lowercase();
        if let Some(word) = words.last_mut().filter(|_| c.is_alphanumeric()) {
            word.extend(c.to_lowercase());
        }
    }
    words.retain(|word| !word.is_empty());
    let all = words.concat();
    PARTS.iter().any(|part| all.contains(part)) || words.iter().any(|word| WORDS.contains(&word.as_str())) || matches!(all.as_str(), "key" | "code")
}

/// `url` as a flow keeps it: a parameter for each value of its query, for a
/// token in its path, for what was `typed` before, and for what a fragment says
/// that is no mere place.
fn kept_url(url: &str, typed: &impl Fn(&str) -> bool, add: &mut impl FnMut(String, Kind, &str) -> String) -> Result<String, String> {
    let (site, rest) = parts(url).ok_or("an address that was opened is none of the web")?;
    let (rest, fragment) = rest.split_once('#').map_or((rest, None), |(rest, f)| (rest, Some(f)));
    let (path, query) = rest.split_once('?').map_or((rest, None), |(path, q)| (path, Some(q)));
    let mut out = site;
    let over = typed(&decoded(&path.replace('/', " ")));
    let each = path.split('/').any(|part| typed(&decoded(part)));
    for (n, part) in path.split('/').enumerate() {
        out.push_str(if n == 0 { "" } else { "/" });
        let hidden = is_token(part) || typed(&decoded(part)) || (over && !each && !part.is_empty());
        out.push_str(&if hidden { format!("{{{}}}", add("part".into(), Kind::Secret, &decoded(part))) } else { part.replace('{', "%7B") });
    }
    if let Some(query) = query {
        let mut one = |pair: &str| match pair.split_once('=') {
            Some((name, value)) if !value.is_empty() && !typed(&decoded(name)) && !is_token(name) => {
                let kind = if names_secret(&decoded(name)) || is_token(value) { Kind::Secret } else { Kind::Text };
                format!("{name}={{{}}}", add(key_of(&decoded(name)).unwrap_or_else(|| "query".into()), kind, &decoded(value)))
            }
            Some((name, "")) if !typed(&decoded(name)) && !is_token(name) => pair.to_string(),
            // One without a name can be a value all the same.
            _ if !pair.is_empty() => {
                let kind = if is_token(pair) || pair.split('=').any(is_token) { Kind::Secret } else { Kind::Text };
                format!("{{{}}}", add("query".into(), kind, &decoded(pair)))
            }
            _ => pair.to_string(),
        };
        out.push('?');
        out.push_str(&query.split('&').map(&mut one).collect::<Vec<_>>().join("&"));
    }
    match fragment {
        None | Some("") => {}
        Some(f) if f.contains(['=', '?', '&']) || f.split('/').any(is_token) || typed(&decoded(f)) => out.push_str(&format!("#{{{}}}", add("fragment".into(), Kind::Secret, &decoded(f)))),
        Some(f) => out.push_str(&format!("#{}", f.replace('{', "%7B"))),
    }
    Ok(out)
}

// --- Files --------------------------------------------------------------------

/// The flows of a data folder.
pub struct Store(PathBuf);

/// `name` when it can name a flow, and so a file.
fn checked(name: &str) -> Result<&str, String> {
    let good = (1..=MOST_NAME).contains(&name.len()) && !name.starts_with('-') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if good { Ok(name) } else { Err(format!("{:?} cannot name a flow: letters, digits, - and _, at most {MOST_NAME}", name.chars().take(80).collect::<String>())) }
}

impl Store {
    pub fn new(data: &Path) -> Store {
        Store(data.join("web-flows"))
    }

    fn path(&self, name: &str) -> Result<PathBuf, String> {
        Ok(self.0.join(format!("{}.json", checked(name)?)))
    }

    pub fn exists(&self, name: &str) -> Result<bool, String> {
        Ok(self.path(name)?.symlink_metadata().is_ok())
    }

    pub fn load(&self, name: &str) -> Result<Flow, String> {
        use std::io::Read;
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let path = self.path(name)?;
        let bad = |why: &str| format!("the flow {name} cannot be used, {}: {why}; it was left as it is", path.display());
        let open = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&path);
        let file = match open {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(format!("there is no flow {name}; nyx web flow list names them")),
            Err(e) => return Err(bad(&e.to_string())),
        };
        let meta = file.metadata().map_err(|e| bad(&e.to_string()))?;
        // SAFETY: only reads who runs this.
        let me = unsafe { libc::geteuid() };
        if !meta.is_file() || meta.uid() != me || meta.mode() & 0o022 != 0 {
            return Err(bad("it is no file that only you can write"));
        }
        let mut text = String::new();
        file.take(MOST_FILE + 1).read_to_string(&mut text).map_err(|e| bad(&e.to_string()))?;
        if text.len() as u64 > MOST_FILE {
            return Err(bad("it is too large"));
        }
        let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| bad("it is damaged"))?;
        match value.get("version").and_then(serde_json::Value::as_u64) {
            Some(VERSION) => {}
            Some(n) if n > VERSION => return Err(bad("a newer NyX wrote it")),
            _ => return Err(bad("it is damaged")),
        }
        let flow: Flow = serde_json::from_value(value).map_err(|e| bad(&format!("it is damaged ({})", e.to_string().chars().filter(|c| !c.is_control()).take(120).collect::<String>())))?;
        flow.check().map_err(|why| bad(&why))?;
        Ok(flow)
    }

    /// Writes `flow` whole or not at all. One that is there stays, unless it is
    /// to be replaced and can be read.
    pub fn save(&self, name: &str, flow: &Flow, replace: bool) -> Result<PathBuf, String> {
        use std::io::Write;
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
        let path = self.path(name)?;
        let there = || format!("there is a flow {name} already; --replace takes its place");
        if self.exists(name)? {
            if !replace {
                return Err(there());
            }
            self.load(name)?;
        }
        flow.check()?;
        let text = serde_json::to_string_pretty(flow).map_err(|e| e.to_string())? + "\n";
        if text.len() as u64 > MOST_FILE {
            return Err("it is too large to be saved".into());
        }
        let fails = |e: std::io::Error| format!("{} could not be written: {e}", path.display());
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.0).map_err(fails)?;
        std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700)).map_err(fails)?;
        let tmp = self.0.join(format!(".{name}.{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let written = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).and_then(|mut f| f.write_all(text.as_bytes()).and_then(|()| f.sync_all()));
        // A link never takes the place of a file that came meanwhile.
        let done = written.and_then(|()| if replace { std::fs::rename(&tmp, &path) } else { std::fs::hard_link(&tmp, &path) });
        let _ = std::fs::remove_file(&tmp);
        match done {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(there()),
            done => done.map_err(fails).map(|()| path),
        }
    }

    pub fn delete(&self, name: &str) -> Result<(), String> {
        match std::fs::remove_file(self.path(name)?) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(format!("there is no flow {name}; nyx web flow list names them")),
            done => done.map_err(|e| format!("the flow {name} could not be deleted: {e}")),
        }
    }

    pub fn names(&self) -> Vec<String> {
        let files = std::fs::read_dir(&self.0).into_iter().flatten().flatten();
        let mut names: Vec<String> = files.filter_map(|f| Some(checked(f.file_name().to_str()?.strip_suffix(".json")?).ok()?.to_string())).collect();
        names.sort();
        names
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::webfit::By;
    use crate::webfit::tests::button;
    use crate::webfit::{Seen, Traits};

    const SHOP: &str = "https://a.test/orders/8841?tab=secret-tab#x";

    fn element(name: &str) -> Element {
        Element::of(&Seen { it: button(name), others: vec![], place: (1, 1) }).unwrap()
    }

    fn field(name: &str, secret: bool) -> Element {
        Element::of(&Seen { it: Traits { kind: crate::pagescript::ElementKind::Field, secret, ..button(name) }, others: vec![], place: (1, 1) }).unwrap()
    }

    fn done(does: Does, element: Option<Element>, typed: Option<&str>) -> Recorded {
        let step = Step { page: Some(SHOP.into()), leads: Some(SHOP.into()), element, ..Step::new(does) };
        Recorded { step, typed: typed.map(String::from), files: 0, problem: None, after_person: false, cut: false }
    }

    fn open(url: &str) -> Recorded {
        let mut r = done(Does::Open, None, None);
        (r.step.url, r.step.page) = (Some(url.into()), None);
        r
    }

    /// A login and a click, as a flow.
    pub fn login() -> Flow {
        let records = [
            open("https://a.test/login?next=%2Forders&token=abc"),
            done(Does::Type, Some(field("Email", false)), Some("anna@a.test")),
            done(Does::Type, Some(field("Password", true)), Some("hunter2!")),
            done(Does::Click, Some(element("Sign in")), None),
        ];
        drafted(&records, None, None).unwrap().flow
    }

    /// A click that gives the page a file.
    pub fn upload() -> Flow {
        let click = Recorded { files: 1, ..done(Does::Click, Some(element("Upload")), None) };
        drafted(&[open("https://a.test/"), click], None, None).unwrap().flow
    }

    fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-webflow-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn what_a_step_says_to_a_dialog_is_kept_and_checked() {
        let mut delete = done(Does::Click, Some(element("Delete")), None);
        delete.step.dialogs = Some(Dialogs { accept: true, only: Some("Delete Anna Smith?".into()), answer: None });
        let mut name = done(Does::Press, None, None);
        (name.step.key, name.step.dialogs) = (Some("Return".into()), Some(Dialogs { answer: Some("a  b".into()), ..Dialogs::default() }));
        let typed = done(Does::Type, Some(field("Name", false)), Some("Anna Smith"));
        let flow = drafted(&[open("https://a.test/"), typed, delete.clone(), name], None, None).unwrap().flow;
        // What was typed is a parameter in it, as in every text.
        assert_eq!(flow.steps[2].dialogs.as_ref().unwrap().only.as_deref(), Some("Delete {name}?"));
        let run = |step: &Step| step.resolved(&|key| (key == "name").then(|| "Bo".into())).dialogs.unwrap();
        assert_eq!((run(&flow.steps[2]).only.as_deref(), run(&flow.steps[3]).answer.as_deref()), (Some("Delete Bo?"), Some("a  b")));
        assert_eq!(flow.says(), ", with --accept-dialog and --dialog-answer");
        assert!(flow.show().contains(", --accept-dialog “Delete {name}?”, on a.test") && flow.show().contains(", --dialog-answer “a b”"), "{}", flow.show());
        let json = serde_json::to_string(&flow).unwrap();
        assert!(json.contains(r#""dialogs":{"accept":true,"only":"Delete {name}?"}"#), "{json}");
        assert_eq!(serde_json::from_str::<Flow>(&json).unwrap(), flow);
        // A secret does not get into it that way.
        let secret = done(Does::Type, Some(field("Password", true)), Some("Anna Smith"));
        assert!(drafted(&[open("https://a.test/"), secret, delete], None, None).is_err());
        let bad: [(Does, Dialogs); 5] = [
            (Does::Click, Dialogs::default()),
            (Does::Click, Dialogs { only: Some("x".into()), ..Dialogs::default() }),
            (Does::Click, Dialogs { only: Some("x".into()), answer: Some("x".into()), ..Dialogs::default() }),
            (Does::Click, Dialogs { accept: true, only: Some(" ".into()), answer: None }),
            (Does::Hover, Dialogs { accept: true, ..Dialogs::default() }),
        ];
        for (does, dialogs) in bad {
            let mut step = flow.steps[2].clone();
            (step.does, step.dialogs) = (does, Some(dialogs));
            assert!(step.check(Some(&flow.params)).is_err(), "{step:?}");
        }
    }

    #[test]
    fn what_the_mouse_did_is_kept_and_checked() {
        use crate::pagescript::mouse::Held;
        let mut drag = done(Does::Drag, Some(element("Fix login")), None);
        drag.step.to = Some(element("Done"));
        let mut slide = done(Does::Drag, Some(element("Volume")), None);
        slide.step.by = Some((40.0, -2.5));
        let mut twice = done(Does::Click, Some(element("report")), None);
        twice.step.how = How { double: true, ..How::default() };
        let mut range = done(Does::Click, Some(element("photo")), None);
        range.step.how = How { keys: vec![Held::Shift, Held::Command], ..How::default() };
        let hover = done(Does::Hover, Some(element("Products")), None);
        let flow = drafted(&[open("https://a.test/"), hover, drag, slide, twice, range], None, None).unwrap().flow;
        let labels: Vec<String> = flow.steps.iter().skip(1).map(Step::label).collect();
        let named = |name: &str| element(name).words();
        assert_eq!(labels, [
            format!("hover {}", named("Products")),
            format!("drag {} to {}", named("Fix login"), named("Done")),
            format!("drag {} by 40,-2.5", named("Volume")),
            format!("double-click {}", named("report")),
            format!("click {} with shift and command", named("photo")),
        ]);
        let json = serde_json::to_string(&flow).unwrap();
        assert_eq!(serde_json::from_str::<Flow>(&json).unwrap(), flow);
        assert!(flow.check().is_ok());
        // Only what belongs to such a step may be in it.
        type Change = fn(&mut Step);
        let bad: [(usize, Change); 8] = [
            (2, |s| s.to = None),
            (2, |s| s.by = Some((1.0, 2.0))),
            (3, |s| s.by = Some((f64::INFINITY, 0.0))),
            (3, |s| s.by = Some((0.0, 20000.0))),
            (1, |s| s.to = s.element.clone()),
            (1, |s| s.element = None),
            (2, |s| s.how.double = true),
            (4, |s| s.how.right = true),
        ];
        for (at, change) in bad {
            let mut flow = flow.clone();
            change(&mut flow.steps[at]);
            assert!(flow.check().is_err(), "{:?}", flow.steps[at]);
        }
    }

    #[test]
    fn what_was_typed_is_kept_out_of_what_it_is_dragged_to() {
        let mut drag = done(Does::Drag, Some(element("Fix login")), None);
        drag.step.to = Some(element("Column hunter2!"));
        let said = drafted(&[open("https://a.test/"), typing("Password", true, "hunter2!"), drag], None, None).unwrap_err();
        assert!(said.contains("step 3 has a text with a secret in it"), "{said}");
    }

    #[test]
    fn a_page_is_kept_without_what_names_one_thing() {
        for (url, kept) in [
            ("https://A.test:443/orders/8841/edit?x=1#y", "https://a.test/orders/*/edit"),
            ("http://localhost:3000", "http://localhost:3000/"),
            ("https://me:pw@a.test/v2/12/", "https://a.test/v2/*"),
            ("https://a.test/reset/5f2ab9c0de11aa33bb", "https://a.test/reset/*"),
            ("https://a.test/in/eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.dozjgNryP4J3jVmNHl0w5N", "https://a.test/in/*"),
            ("https://a.test/get/a-report-of-may-v2.pdf", "https://a.test/get/a-report-of-may-v2.pdf"),
            ("https://a.test/city/H%C3%A0%20N%E1%BB%99i", "https://a.test/city/*"),
            ("https://a.test/a*b", "https://a.test/a%2Ab"),
        ] {
            assert_eq!(place(url, &|text| text.contains("Hà Nội")).unwrap(), kept);
            assert!(is_at(kept, url), "{url}");
        }
        assert_eq!(place("blob:https://a.test/x", &|_| false), None);
        for other in ["http://a.test/orders/1", "https://b.test/orders/1", "https://a.test:8443/orders/1", "https://a.test/orders", "https://a.test/orders/1/2", "about:blank"] {
            assert!(!is_at("https://a.test/orders/*", other), "{other}");
        }
    }

    #[test]
    fn nothing_that_was_typed_is_kept() {
        let flow = login();
        let keys: Vec<_> = flow.params.iter().map(|p| (p.key.as_str(), p.kind)).collect();
        assert_eq!(keys, [("next", Kind::Text), ("token", Kind::Secret), ("email", Kind::Text), ("password", Kind::Secret)]);
        assert_eq!(flow.steps[0].url.as_deref(), Some("https://a.test/login?next={next}&token={token}"));
        assert_eq!(flow.done.page.as_deref(), Some("https://a.test/orders/*"));
        let text = serde_json::to_string(&flow).unwrap() + &flow.show();
        for bad in ["anna", "hunter", "abc", "secret-tab", "8841"] {
            assert!(!text.contains(bad), "{bad} in {text}");
        }
        assert!(!format!("{:?}", done(Does::Type, None, Some("hunter2!"))).contains("hunter"));
        // Where the page says it after that, the parameter stands.
        let mut wait = done(Does::Wait, None, None);
        wait.step.until = Some(Wait { text: Some("Results for Hanoi, not Hanoian".into()), ..Wait::default() });
        let records = [open("https://a.test/"), done(Does::Type, Some(field("City", false)), Some("Hanoi")), wait];
        let kept = drafted(&records, None, Some("Hanoi it is")).unwrap();
        assert_eq!(kept.flow.steps[2].until.as_ref().unwrap().text.as_deref(), Some("Results for {city}, not Hanoian"));
        assert_eq!(kept.flow.done.text.as_deref(), Some("{city} it is"));
        assert_eq!(kept.notes.len(), 2);
        // A secret is no part of a text.
        let records = [open("https://a.test/"), done(Does::Type, Some(field("Password", true)), Some("hunter2!"))];
        let why = drafted(&records, None, Some("Hello hunter2!")).unwrap_err();
        assert!(why.contains("a secret in it") && !why.contains("hunter"), "{why}");
    }

    fn typed(records: &[Recorded]) -> Vec<Typed> {
        let one = |(at, r): (usize, &Recorded)| Some(Typed { value: r.typed.clone()?, secret: r.step.element.as_ref()?.secret, at: Some(at) });
        records.iter().enumerate().filter_map(one).collect()
    }

    /// `draft` of what a page did since it is there.
    fn drafted(records: &[Recorded], last: Option<usize>, done: Option<&str>) -> Result<Draft, String> {
        draft(records, &typed(records), last, done)
    }

    fn typing(field_name: &str, secret: bool, text: &str) -> Recorded {
        done(Does::Type, Some(field(field_name, secret)), Some(text))
    }

    /// A click on `name` in the row `row`.
    fn click(name: &str, row: &str) -> Recorded {
        let mut e = element(name);
        e.row = (!row.is_empty()).then(|| crate::webfit::Row { text: row.into(), column: None });
        done(Does::Click, Some(e), None)
    }

    #[test]
    fn what_a_page_shows_of_what_was_typed_is_never_saved() {
        let long = "Please call me back about the broken heating in the flat on the third floor before Friday noon, thanks";
        let cut: String = long.chars().take(79).chain(['…']).collect();
        for (secret, typed, name, row) in [
            // Cut, in other letters, with other spaces or none.
            (false, long, "Delete", cut.as_str()),
            (false, long, cut.as_str(), ""),
            (false, "hanoi", "Hanoi", ""),
            (false, "HANOI", "Delete", "Hotel hanoi, 2 nights"),
            (false, "0901234567", "Delete", "0901 234 567"),
            (false, "0901 234 567", "Call 0901-234-567", ""),
            (true, "hunter2!", "Copy HUNTER2!", ""),
            (true, "hunter2!", "Delete", "h u n t e r 2 !"),
            (true, "4111 1111 1111 1234", "Delete", "4111111111111234"),
            (true, "correct horse battery", "Delete", "correct hor…"),
            // Masked in part.
            (true, "hunter2!", "Delete", "hu****2!"),
            (false, "4111111111111234", "Delete", "•••• •••• •••• 1234"),
            (false, "4111111111111234", "Card ending in 1234", ""),
            (false, "anna@a.test", "a***a@a.test", ""),
            (true, "hunter2!", "Delete", "hunter"),
            // Split over several texts.
            (true, "hunter2!", "hun", "ter2!"),
            (false, "Anna Nguyen", "Nguyen", "Anna"),
            (false, "Buy new shoes\nCall the plumber today", "Delete", "Call the plumber today"),
            // The name an address of post begins with.
            (false, "anna.nguyen@a.test", "Sign out Anna.Nguyen", ""),
        ] {
            let records = [open("https://a.test/"), typing("What", secret, typed), click(name, row)];
            let why = drafted(&records, None, None).map(|d| serde_json::to_string(&d).unwrap()).expect_err(&format!("{typed} in {name}, {row}"));
            assert!(why.contains("step 3") && why.contains("nothing was saved"), "{why}");
            assert!(!why.contains(typed) && !why.contains(name) || name == "Delete", "{why}");
        }
        // The same in each other text of a step, and at its end.
        type Put = fn(&mut Step);
        let puts: [Put; 5] = [
            |s| s.element.as_mut().unwrap().row = Some(crate::webfit::Row { text: "x".into(), column: Some("Hanoi".into()) }),
            |s| s.element.as_mut().unwrap().link = Some("https://hanoi.a.test".into()),
            |s| s.leads = Some("https://hanoi.a.test/".into()),
            |s| s.until = Some(Wait { text: Some("HANOI".into()), ..Wait::default() }),
            |s| s.until = Some(Wait { gone: Some("Rooms in HANOI".into()), ..Wait::default() }),
        ];
        for (n, put) in puts.iter().enumerate() {
            let mut last = click("Delete", "");
            put(&mut last.step);
            let why = drafted(&[open("https://a.test/"), typing("City", false, "hanoi"), last], None, None).expect_err(&format!("place {n}"));
            assert!(why.contains("step 3") && !why.to_lowercase().contains("hanoi"), "{n}: {why}");
        }
        // What only narrows a choice is left out, unless it tells the element
        // from its equals or stands for its name.
        type Trait = fn(&mut crate::webfit::Element) -> &mut Option<String>;
        let traits: [(Trait, By); 6] = [
            (|e| &mut e.near, By::Near),
            (|e| &mut e.heading, By::Heading),
            (|e| &mut e.form, By::Form),
            (|e| &mut e.landmark, By::Landmark),
            (|e| &mut e.id, By::Id),
            (|e| &mut e.field, By::Field),
        ];
        for (of, by) in traits {
            let with = |secret: bool, change: &dyn Fn(&mut crate::webfit::Element)| {
                let mut last = click("Delete", "");
                let e = last.step.element.as_mut().unwrap();
                *of(e) = Some("Rooms in HANOI".into());
                change(e);
                drafted(&[open("https://a.test/"), typing("City", secret, "hanoi"), last], None, None)
            };
            let kept = with(false, &|_| {}).unwrap_or_else(|why| panic!("{by:?}: {why}")).flow;
            assert_eq!(*of(&mut kept.steps[2].element.clone().unwrap()), None);
            assert!(!serde_json::to_string(&kept).unwrap().to_lowercase().contains("hanoi"));
            assert!(with(true, &|_| {}).unwrap_err().contains("a secret in it"), "{by:?}");
            assert!(with(false, &|e| (e.apart, e.place) = (vec![by], (1, 2))).is_err(), "{by:?}");
            if matches!(by, By::Id | By::Field | By::Near) {
                assert!(with(false, &|e| e.name.clear()).is_err(), "{by:?}");
            }
        }
        // Half of it in what is needed, half in what is not.
        let mut last = click("Nguyen", "");
        last.step.element.as_mut().unwrap().heading = Some("Anna".into());
        let kept = drafted(&[open("https://a.test/"), typing("Who", false, "Anna Nguyen"), last], None, None).unwrap().flow;
        assert_eq!(kept.steps[2].element.as_ref().unwrap().heading, None);
        let why = drafted(&[open("https://a.test/"), typing("City", false, "hanoi")], None, Some("Rooms in HANOI")).unwrap_err();
        assert!(why.contains("--done-text") && !why.contains("HANOI"), "{why}");
    }

    #[test]
    fn what_was_typed_before_the_saved_steps_is_not_in_them_either() {
        let sign_in = || [open("https://a.test/login"), typing("Password", true, "hunter2!"), typing("City", false, "Hanoi")];
        for text in ["hunter2!", "Rooms in Hanoi"] {
            // Before the last open, before the last N, and typed over.
            let mut records = sign_in().to_vec();
            records.extend([open("https://a.test/"), click("Delete", text)]);
            assert!(drafted(&records, None, None).unwrap_err().contains("step 2"));
            assert!(drafted(&records, Some(1), None).unwrap_err().contains("step 1"));
            let mut records = sign_in().to_vec();
            records.extend([typing("City", false, "Hue"), click("Delete", text)]);
            assert!(drafted(&records, None, None).is_err(), "{text}");
        }
        // And not in the keys, nor in the reply that says why.
        let records = [open("https://a.test/"), typing("City", false, "Hanoi"), typing("Note on Hanoi", false, "x1")];
        let text = serde_json::to_string(&drafted(&records, None, None).unwrap()).unwrap();
        assert!(!text.to_lowercase().contains("hanoi"), "{text}");
        let mut lost = click("Copy hunter2!", "");
        lost.problem = Some("it is in a page inside this one".into());
        let why = drafted(&[open("https://a.test/"), typing("Password", true, "hunter2!"), lost], None, None).unwrap_err();
        assert!(why.contains("step 3") && !why.contains("hunter"), "{why}");
        // Two texts of one: no note has what the other one takes out.
        let records = [open("https://a.test/"), typing("City", false, "Hanoi West"), typing("Who", false, "Anna"), click("Hanoi West, Anna", "")];
        let text = serde_json::to_string(&drafted(&records, None, None).unwrap()).unwrap();
        assert!(!text.contains("Hanoi") && !text.contains("Anna"), "{text}");
        // Addresses.
        let mut last = click("Delete", "");
        last.step.leads = Some("https://a.test/u/HANOI-west/x".into());
        let flow = drafted(&[open("https://a.test/"), typing("City", false, "Hanoi West"), last], None, None).unwrap().flow;
        assert_eq!(flow.done.page.as_deref(), Some("https://a.test/u/*/x"));
        let records = [open("https://a.test/"), typing("City", false, "Hanoi"), open("https://a.test/city/hanoi#hanoi"), click("Delete", "")];
        let text = serde_json::to_string(&drafted(&records, None, None).unwrap()).unwrap();
        assert!(!text.to_lowercase().contains("hanoi"), "{text}");
    }

    #[test]
    fn a_site_the_agent_opened_itself_may_have_been_typed_before() {
        let at = |page: &str, mut r: Recorded| {
            r.step.page = Some(page.into());
            r
        };
        let search = [open("https://duck.test/"), at("https://duck.test/", typing("Search", false, "github"))];
        let mut records = search.to_vec();
        records.extend([open("https://github.com/login"), at("https://github.com/login", click("Sign in", ""))]);
        drafted(&records, None, None).unwrap();
        drafted(&records, Some(1), None).unwrap();
        // Not one that only the page led to, nor a password.
        let mut led = search.to_vec();
        led.push(at("https://github.com/login", click("Sign in", "")));
        assert!(drafted(&led, None, None).is_err());
        let records = [open("https://a.test/"), at("https://a.test/", typing("Password", true, "hunter2!")), open("https://hunter2.a.test/")];
        assert!(drafted(&records, None, None).is_err());
    }

    #[test]
    fn only_what_is_named_as_a_secret_is_one() {
        for name in ["keyword", "keywords", "zipcode", "country_code", "productCode", "author", "design", "passengers", "sort-key", "hotkey", "q", ""] {
            assert!(!names_secret(name), "{name}");
        }
        for name in ["key", "code", "token", "accessToken", "api_key", "apikey", "X-Api-Key", "client_secret", "password", "passwd", "pass", "auth", "authCode", "session_id", "sessionId", "PHPSESSID_token", "sig", "X-Amz-Signature", "SID"] {
            assert!(names_secret(name), "{name}");
        }
        let flow = drafted(&[open("https://a.test/s?keyword=shoes"), click("Red shoes", "")], None, None).unwrap().flow;
        assert_eq!(flow.params, [Param { key: "keyword".into(), kind: Kind::Text }]);
        assert_eq!(flow.steps[1].element.as_ref().unwrap().name, "Red {keyword}");
    }

    #[test]
    fn a_token_that_is_all_of_a_query_is_a_secret() {
        for (query, kind) in [("a1b2c3d4e5f6a7b8c9d0", Kind::Secret), ("a1b2c3d4e5f6a7b8c9d0==", Kind::Secret), ("a1b2c3d4e5f6a7b8c9d0=", Kind::Secret), ("shoes", Kind::Text)] {
            let flow = drafted(&[open(&format!("https://a.test/s?{query}"))], None, None).unwrap().flow;
            assert_eq!(flow.params, [Param { key: "query".into(), kind }], "{query}");
        }
    }

    #[test]
    fn accents_apart_are_the_same_letters_in_a_flow() {
        // `Huế`, as the page has it and as it was typed.
        let (one, apart) = ("Hu\u{1ebf}", "Hue\u{302}\u{301}");
        let records = [open("https://a.test/"), typing("City", false, apart), click(&format!("Tour of {one}"), "")];
        let flow = drafted(&records, None, Some(&format!("Booked {apart}"))).unwrap().flow;
        assert_eq!(flow.steps[2].element.as_ref().unwrap().name, "Tour of {city}");
        assert_eq!(flow.done.text.as_deref(), Some("Booked {city}"));
        assert_eq!(flow.done_text(&|_| Some(apart.into())), Some(format!("Booked {one}")));
        assert_eq!(flow.steps[2].resolved(&|_| Some(apart.into())).element.unwrap().name, format!("Tour of {one}"));
    }

    #[test]
    fn a_flow_saved_before_steps_said_what_they_turn_on_still_runs() {
        let old = r#"{"do":"click","page":"https://a.test/","element":{"kind":"check","name":"News","place":[1,1]}}"#;
        let step: Step = serde_json::from_str(old).unwrap();
        assert!(step.on.is_none() && step.check(None).is_ok() && step.label() == "click check box “News”");
        assert_eq!(serde_json::to_string(&step).unwrap(), old);
        let on = Step { on: Some(true), ..step };
        assert!(on.check(None).is_ok() && on.label() == "click check box “News” (to be on)");
        assert!(Step { on: Some(true), page: Some("https://a.test/".into()), ..Step::new(Does::Back) }.check(None).is_err());
    }

    #[test]
    fn an_address_that_is_opened_again_is_the_same() {
        for (url, value) in [("https://a.test/#/orders?id=5&x=a%20b", "/orders?id=5&x=a b"), ("https://a.test/list?table=3#top", "table=3")] {
            let records = [open("https://a.test/"), typing("What", false, "table"), open(url)];
            let flow = drafted(&records, None, None).unwrap().flow;
            assert_eq!(flow.steps[0].resolved(&|_| Some(value.into())).url.as_deref(), Some(url));
        }
        // A value stays within its pair.
        let step = Step { url: Some("https://a.test/?{q}&b={b}#{f}".into()), ..Step::new(Does::Open) };
        assert_eq!(step.resolved(&|_| Some("a=1&c=2#d".into())).url.unwrap(), "https://a.test/?a=1%26c=2%23d&b=a%3D1%26c%3D2%23d#a=1&c=2%23d");
    }

    #[test]
    fn what_a_field_did_not_take_is_not_in_an_address_either() {
        let records = [open("https://a.test/"), open("https://a.test/search/hanoi")];
        let typed = [Typed { value: "hanoi".into(), secret: false, at: Some(1) }];
        let text = serde_json::to_string(&draft(&records, &typed, Some(2), None).unwrap()).unwrap();
        assert!(!text.contains("hanoi"), "{text}");
    }

    #[test]
    fn long_texts_hold_nobody_up() {
        let line = |n: usize| format!("line {n} of notes on order {} for shop {}\n", n * 7919 % 100_003, n % 97);
        let text = |k: usize| (0..1500).map(|n| line(k * 1500 + n)).collect::<String>();
        let mut records = vec![open("https://a.test/")];
        for n in 0..MOST - 1 {
            let mut one = click(&format!("Open {n}"), "Customer Anna, order in May");
            let e = one.step.element.as_mut().unwrap();
            (e.heading, e.near, e.form, e.id) = (Some("What there is to see".into()), Some("Next to this line…".into()), Some("Filter".into()), Some("open-it".into()));
            records.push(one);
        }
        let typed = |many: usize| (0..many).map(|k| Typed { value: text(k), secret: false, at: None }).collect::<Vec<_>>();
        // Ten times that when each line was looked for in each text.
        let began = std::time::Instant::now();
        draft(&records, &typed(5), None, None).unwrap();
        assert!(began.elapsed().as_secs() < 6, "{:?}", began.elapsed());
        assert!(draft(&records, &typed(40), None, None).unwrap_err().contains("too much was typed"));
    }

    #[test]
    fn signs_that_were_there_before_may_stay() {
        let press = |r: Recorded| (open("https://a.test/"), r);
        let (first, second) = press(click("C++", ""));
        let typed = |at| [Typed { value: "C++".into(), secret: false, at }];
        assert!(draft(&[first.clone(), second.clone(), second.clone()], &typed(Some(2)), None, None).is_ok());
        assert!(draft(&[first, second.clone(), second], &typed(Some(1)), None, None).is_err());
    }

    #[test]
    fn words_that_only_look_like_what_was_typed_can_be_saved() {
        for (secret, typed, name, row) in [
            (true, "password123", "Sign in", "Password"),
            (true, "password", "Sign in", "Password"),
            (true, "hunter2!", "Hungry?", "2 rooms"),
            (false, "Han", "Hanoi", "Hanoi Hotel"),
            (false, "Meeting with the team about the new shop", "Team", "The shop"),
            (false, "anna@a.test", "Test", "a.test"),
            (false, "2024-12-24", "Save", "© 2024"),
            (false, "red shoes", "Shoes", "Required *"),
            (false, "ok", "OK", "Ok…"),
        ] {
            let records = [open("https://a.test/"), typing(if secret { "Password" } else { "What" }, secret, typed), click(name, row)];
            let saved = drafted(&records, None, None).unwrap_or_else(|why| panic!("{typed} in {name}, {row}: {why}"));
            assert_eq!(saved.flow.steps[2].element.as_ref().unwrap().name, name);
        }
    }

    #[test]
    fn braces_of_the_page_are_no_parameter() {
        let records = [open("https://a.test/"), typing("Email", false, "anna@a.test"), click("Insert {email}", "")];
        let flow = drafted(&records, None, None).unwrap().flow;
        let step = flow.steps[2].resolved(&|key| flow.params.iter().any(|p| p.key == key).then(|| "bob".into()));
        assert_eq!(step.element.unwrap().name, "Insert {email}");
    }

    #[test]
    fn a_draft_takes_what_was_done_since_the_last_open() {
        let records = [open("https://a.test/"), done(Does::Click, Some(element("A")), None), open("https://a.test/b"), done(Does::Click, Some(element("B")), None)];
        assert_eq!(drafted(&records, None, None).unwrap().flow.steps.len(), 2);
        assert_eq!(drafted(&records, Some(3), None).unwrap().flow.steps[0].element.as_ref().unwrap().name, "A");
        assert!(drafted(&records, Some(5), None).unwrap_err().contains("only 4 steps"));
        assert!(drafted(&records[1..2], None, None).unwrap_err().contains("no open"));
        // Typed over: the last counts. Two fields of one name are two.
        let city = || Some(field("City", false));
        let records = [open("https://a.test/"), done(Does::Type, city(), Some("Hue")), done(Does::Type, city(), Some("Hanoi")), done(Does::Click, Some(element("A")), None), done(Does::Type, city(), Some("Hue"))];
        let flow = drafted(&records, None, None).unwrap().flow;
        assert_eq!(flow.steps.iter().filter_map(|s| s.value.clone()).collect::<Vec<_>>(), ["city", "city_2"]);
        let mut point = done(Does::Click, None, None);
        point.problem = Some("it is no element with a reference".into());
        assert!(drafted(&[open("https://a.test/"), point], None, None).unwrap_err().starts_with("step 2, click , cannot be found again"));
    }

    #[test]
    fn values_are_put_in_once_and_stay_in_their_place() {
        let value = |key: &str| [("a", "{b}"), ("b", "x/../?&#")].iter().find(|v| v.0 == key).map(|v| v.1.to_string());
        assert_eq!(filled("{a} {b} {c} {", value), "{b} x/../?&# {c} {");
        let step = Step { url: Some("https://a.test/{b}?q={b}".into()), ..Step::new(Does::Open) };
        assert_eq!(step.resolved(&value).url.unwrap(), "https://a.test/x%2F..%2F%3F%26%23?q=x%2F..%2F%3F%26%23");
    }

    #[test]
    fn a_file_is_written_whole_and_never_over_another() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("store");
        let store = Store::new(&dir);
        let flow = login();
        let path = store.save("login", &flow, false).unwrap();
        assert_eq!(store.load("login").unwrap(), flow);
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(path.parent().unwrap().metadata().unwrap().permissions().mode() & 0o777, 0o700);
        assert!(store.save("login", &flow, false).unwrap_err().contains("--replace"));
        store.save("login", &flow, true).unwrap();
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "nothing is left beside it");
        for name in ["", "../login", "a/b", "a.b", "-x", "é", &"x".repeat(65)] {
            assert!(store.load(name).is_err() && store.save(name, &flow, true).is_err() && store.delete(name).is_err(), "{name}");
        }
        store.delete("login").unwrap();
        assert!(store.load("login").unwrap_err().contains("there is no flow login"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_that_is_not_right_is_named_and_left_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("bad");
        let store = Store::new(&dir);
        let path = store.save("x", &login(), false).unwrap();
        let good = std::fs::read_to_string(&path).unwrap();
        let change = |from: &str, to: &str| {
            assert!(good.contains(from), "{from}");
            good.replacen(from, to, 1)
        };
        let huge = format!("{good}{}", " ".repeat(300 << 10));
        for (text, why) in [
            (good[..good.len() / 2].to_string(), "damaged"),
            (String::new(), "damaged"),
            (change("\"version\": 1", "\"version\": 2"), "a newer NyX"),
            (change("\"version\": 1", "\"version\": 1, \"engine\": \"chrome\""), "damaged"),
            (change("\"do\": \"click\"", "\"do\": \"click\", \"allowed\": true"), "damaged"),
            (change("\"do\": \"click\"", "\"do\": \"eval\""), "damaged"),
            (change("https://a.test/login", "file:///etc/hosts"), "only http and https"),
            (change("https://a.test/login", "javascript:alert(1)"), "only http and https"),
            (change("https://a.test/login", "https://{next}/login"), "with the site written out"),
            (change("https://a.test/login", "https://a.test@b.test/login"), "with the site written out"),
            // A secret to be shown, or typed where it is.
            (change("\"secret\": true,", ""), "no parameter of the kind"),
            (change("\"name\": \"Sign in\"", "\"name\": \"{password}\""), "a secret or a file"),
            (change("\"value\": \"email\"", "\"value\": \"password\""), "no parameter of the kind"),
            (change("\"name\": \"Sign in\"", "\"name\": \"Sign\\u001b[2J in\""), "control characters"),
            (change("\"key\": \"email\"", "\"key\": \"e mail\""), "parameters are not right"),
            (huge, "too large"),
        ] {
            std::fs::write(&path, &text).unwrap();
            let said = store.load("x").unwrap_err();
            assert!(said.contains(why) && said.contains("x.json") && said.contains("left as it is"), "{why}: {said}");
            assert!(!said.contains('\u{1b}'));
            assert!(store.save("x", &login(), true).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        }
        std::fs::write(&path, &good).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert!(store.load("x").unwrap_err().contains("only you can write"));
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", &path).unwrap();
        assert!(store.load("x").is_err());
        assert!(store.save("x", &login(), false).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_order_is_checked_as_a_file_is() {
        let click = Step { page: Some("https://a.test/".into()), element: Some(element("Pay")), ..Step::new(Does::Click) };
        let order = |step: Step| Order { step, text: None, files: vec![], looks: false };
        let words = order(click.clone()).words().unwrap();
        assert_eq!(Order::parse(&words[1]).unwrap().step, click);
        for bad in [
            order(Step { url: Some("https://a.test/".into()), ..Step::new(Does::Open) }),
            Order { text: Some("x".into()), ..order(click.clone()) },
            Order { files: vec!["/a".into()], ..order(click.clone()) },
            Order { looks: true, ..order(click) },
        ] {
            assert!(Order::parse(&bad.words().unwrap()[1]).is_err(), "{bad:?}");
        }
        assert!(Order::parse("{}").is_err() && Order::parse("").is_err());
    }
}
