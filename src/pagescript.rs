//! The script NyX runs in a browsed page, and what it answers: the page as
//! a list of numbered elements an agent can name, and the acts on them.
//!
//! The script is `assets/page.js`, with `assets/mouse.js` before it. The functions here build the calls to it
//! as JavaScript source, and the `parse_*` functions read the JSON it
//! answers with. The page can shape much of what an answer says, so nothing
//! in one is taken on trust.

use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::webfit::{self, Seen, Sought};

pub mod mouse;
pub mod phone;
pub mod pilot;
mod pointing;

pub use pointing::*;

/// Installed in every browsed page before the page's own scripts run.
pub const SOURCE: &str = concat!(
    include_str!("../assets/mouse.js"),
    include_str!("../assets/follow.js"),
    include_str!("../assets/pilot.js"),
    include_str!("../assets/phone.js"),
    include_str!("../assets/page.js")
);

/// What an element is to someone using the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ElementKind {
    Link,
    Button,
    /// One line of text, a password, a date, a file.
    Field,
    /// Several lines of text, or an editor.
    Area,
    Select,
    Check,
    Radio,
    /// A tab, a menu item, the line that opens a fold.
    Other,
}

/// One thing on the page an agent can name: `e<id>`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Element {
    pub id: u32,
    pub kind: ElementKind,
    pub name: String,
    /// What a field holds, cut when long; `true` or `false` for a check box
    /// or a radio button. Never set for a password.
    pub value: Option<String>,
    /// Where a link leads, absolute.
    pub href: Option<String>,
    pub password: bool,
}

/// The page as an agent reads it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Snapshot {
    pub title: String,
    pub url: String,
    /// The first number not used yet; pass it to the next `snapshot`.
    pub next: u32,
    /// The first ones; the text marks them all.
    pub elements: Vec<Element>,
    /// How many there are beside those.
    #[serde(default)]
    pub more: u32,
    /// Ids that were given by this call.
    pub new: Vec<u32>,
    /// Ids of what is another thing than was told of it before this call. Of
    /// those that are not given to the agent, `untold` has to say so.
    #[serde(default)]
    pub retold: Vec<(u32, String)>,
    /// It is a PDF file, whose text is not here.
    #[serde(default)]
    pub pdf: bool,
    pub tables: u32,
    pub code_blocks: u32,
    pub forms: u32,
    /// The page as text, with each element marked where it stands: `[e14 Fallback order]`.
    pub text: String,
    /// The page goes on after `text`, too long to be read whole.
    #[serde(default)]
    pub over: bool,
    /// Where in `text` the main content is, from and to in UTF-16 units, when
    /// that was asked for and the page tells.
    #[serde(default)]
    pub main: Option<Vec<(usize, usize)>>,
    /// What takes much of the view and has no words here, if there is one.
    #[serde(default)]
    pub wordless: Option<Wordless>,
}

/// An element whose words, if it has any, are only in its picture.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Wordless {
    pub id: u32,
    /// Else a picture.
    pub canvas: bool,
}

/// A key an agent can press in a page. None of them is a shortcut of NyX's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Return,
    Tab,
    BackTab,
    Escape,
    Space,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
}

impl Key {
    pub const ALL: [Key; 15] = [
        Key::Return,
        Key::Tab,
        Key::BackTab,
        Key::Escape,
        Key::Space,
        Key::Backspace,
        Key::Delete,
        Key::Up,
        Key::Down,
        Key::Left,
        Key::Right,
        Key::PageUp,
        Key::PageDown,
        Key::Home,
        Key::End,
    ];

    /// Its name, for people and for the script.
    pub fn name(self) -> &'static str {
        match self {
            Key::Return => "Return",
            Key::Tab => "Tab",
            Key::BackTab => "Shift+Tab",
            Key::Escape => "Escape",
            Key::Space => "Space",
            Key::Backspace => "Backspace",
            Key::Delete => "Delete",
            Key::Up => "Up",
            Key::Down => "Down",
            Key::Left => "Left",
            Key::Right => "Right",
            Key::PageUp => "PageUp",
            Key::PageDown => "PageDown",
            Key::Home => "Home",
            Key::End => "End",
        }
    }

    /// The key called `name`, in small or capital letters; also as the web
    /// calls it (`Enter`, `ArrowUp`).
    pub fn named(name: &str) -> Option<Key> {
        let name = name.to_ascii_lowercase();
        let name = match name.as_str() {
            "enter" => "return",
            "esc" => "escape",
            "arrowup" => "up",
            "arrowdown" => "down",
            "arrowleft" => "left",
            "arrowright" => "right",
            name => name,
        };
        Key::ALL.into_iter().find(|key| key.name().eq_ignore_ascii_case(name))
    }
}

/// One value a form sends.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FormField {
    /// Its number, when it has one.
    pub id: Option<u32>,
    /// Its label, with the name it is sent under when that is another; only
    /// that name when the person cannot see it.
    pub name: String,
    /// Empty for a password.
    pub value: String,
    /// The person cannot see this field on the page.
    pub hidden: bool,
    pub password: bool,
}

/// What a form sends, and where.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Submit {
    /// Absolute.
    pub action: String,
    /// `get`, `post` or `dialog`.
    pub method: String,
    pub fields: Vec<FormField>,
}

/// What acting on an element would do, asked before acting.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Target {
    /// For a key: the element that gets it; `None` when that is the page.
    #[serde(default)]
    pub id: Option<u32>,
    pub kind: ElementKind,
    pub name: String,
    /// Where a link leads, absolute; for a key only when it follows it.
    pub href: Option<String>,
    pub password: bool,
    /// Set when clicking it, or the key, submits a form.
    pub submit: Option<Submit>,
    /// The browser would not send that: a field is not filled in as it has to
    /// be.
    #[serde(default)]
    pub held: bool,
    /// For what a press turns on and off: whether it is on.
    #[serde(default)]
    pub on: Option<bool>,
    /// For a point: what is drawn there (`canvas`), when that is nothing with
    /// a reference.
    #[serde(default)]
    pub what: Option<String>,
    /// For a point: it is in a frame.
    #[serde(default)]
    pub inside: bool,
    /// For a point: how wide and high the page shows, in its pixels.
    #[serde(default)]
    pub size: Option<(f64, f64)>,
    /// What tells it again without its number.
    #[serde(default)]
    pub seen: Option<Box<Seen>>,
    /// For a drag: what is at its other end.
    #[serde(default)]
    pub to: Option<Box<Target>>,
}

/// Where to scroll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Top,
    Bottom,
}

impl Way {
    /// Its name, for people and for the script.
    pub fn name(self) -> &'static str {
        match self {
            Way::Up => "up",
            Way::Down => "down",
            Way::Top => "top",
            Way::Bottom => "bottom",
        }
    }

    pub fn named(name: &str) -> Option<Way> {
        [Way::Up, Way::Down, Way::Top, Way::Bottom].into_iter().find(|way| way.name() == name)
    }
}

/// Where what was scrolled stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Top,
    Bottom,
    /// All of it is in view.
    All,
}

/// The answer of `roll` and `rolled`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Rolled {
    /// How long it still takes, in milliseconds; 0 once it ended.
    pub ms: u32,
    #[serde(default)]
    pub edge: Option<Edge>,
    /// What was scrolled holds other text than before.
    #[serde(default)]
    pub other: bool,
    /// As that of a `Target`, for what was named.
    #[serde(default)]
    pub seen: Option<Box<Seen>>,
}

/// How much of a page shows, in its own pixels, and where.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Look {
    pub width: f64,
    pub height: f64,
    /// How far the page is scrolled.
    #[serde(default)]
    pub x: f64,
    pub y: f64,
    /// The elements with a reference that are in view, when asked for.
    #[serde(default)]
    pub things: Vec<Thing>,
    /// Where the element is that was asked for.
    #[serde(default)]
    pub part: Option<Part>,
    /// The fields whose text is not to be told, and the language the page says
    /// it is in, when its picture is to be read.
    #[serde(default)]
    pub hidden: Vec<[f64; 4]>,
    #[serde(default)]
    pub language: Option<String>,
}

/// What of an element is in view.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Part {
    #[serde(rename = "box")]
    pub area: [f64; 4],
    /// Some of it is not.
    pub cut: bool,
}

/// Where an element is: boxes of left, top, width and height.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Thing {
    pub id: u32,
    #[serde(default)]
    pub name: String,
    pub boxes: Vec<[f64; 4]>,
    /// Those of what is written in it.
    #[serde(default)]
    pub texts: Vec<[f64; 4]>,
}

/// An answer about one element: it may have left the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Found<T> {
    Yes(T),
    Stale,
}

/// Reads the page, numbering elements that have no number from `next` on.
pub fn snapshot(next: u32) -> String {
    call("snapshot", &[quote(&next)])
}

/// The same, which also tells where the main content is.
pub fn snapshot_main(next: u32) -> String {
    call("snapshot", &[quote(&next), "true".into()])
}

/// Says that the agent was not given these of the last snapshot: what it was
/// told of them before still holds.
pub fn untold(ids: &[u32]) -> String {
    call("untold", &[quote(ids)])
}

pub fn parse_snapshot(json: &str) -> Result<Snapshot, String> {
    let read: Snapshot = present(parse(json)?)?;
    Ok(Snapshot { text: its_own(read.text), ..read })
}

/// What the error begins with when an element is not what was told of it.
pub const OTHER: &str = "stale-ref  ";

/// Words that begin a line of a reply when two spaces follow them.
const LEADS: [&str; 14] = ["note", "ok", "error", "nearest", "run", "pending", "loading", "paused", "denied", "timed-out", "stale-ref", "needs-permission", "step", "steps"];

/// `text` of a page, in which no line can be taken for one of NyX's own: those
/// have two spaces after their first word, as only code on a page can have too.
/// It stays as long as it was, since places in it are told by their number.
pub fn its_own(mut text: String) -> String {
    let mut at = 0;
    let mut like = Vec::new();
    for line in text.split_inclusive('\n') {
        if let Some(space) = line.find("  ") {
            let lead = &line[..space];
            let numbered = lead.split_once(' ').is_some_and(|(word, n)| word.starts_with("step") && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit() || b == b'-'));
            if numbered || LEADS.contains(&lead) {
                like.push(at + space + 1);
            }
        }
        at += line.len();
    }
    for at in like {
        text.replace_range(at..=at, "\t");
    }
    text
}

/// Asks what acting on an element would do. A button that submits a form has
/// to be described before `click` presses it.
pub fn describe(id: u32) -> String {
    call("describe", &[quote(&id)])
}

pub fn parse_target(json: &str) -> Result<Found<Target>, String> {
    parse(json)
}

/// Looks for `want`, and numbers what it finds from `next` on.
pub fn seek(next: u32, want: &webfit::Element) -> String {
    call("seek", &[quote(&next), quote(want)])
}

pub fn parse_sought(json: &str) -> Result<Sought, String> {
    present(parse(json)?)
}

/// Outline the elements and label them (`Click e14`, `Reading`), for `ms`
/// milliseconds (0: until `unmark`). Without ids, the whole view is outlined.
pub fn mark(ids: &[u32], label: &str, ms: u32) -> String {
    call("mark", &[quote(ids), quote(label), quote(&ms)])
}

pub fn unmark() -> String {
    call("unmark", &[])
}

pub fn click(id: u32) -> String {
    call("click", &[quote(&id)])
}

/// Goes on with part `n` of a step that a script answered it does in parts, as
/// that answer says; `None` for an answer that is the last.
pub fn go_on(json: &str) -> Option<String> {
    let n = json.starts_with("{\"hand\":").then(|| serde_json::from_str::<Value>(json).ok()?.get("n")?.as_u64())??;
    // Another page may be there by now, and may have no script of NyX's yet.
    let gone = quote(if did(json) { DONE } else { r#"{"error":"the page went to another before anything was done to it; read it again"}"# });
    Some(format!("typeof __nyx === 'undefined' ? {gone} : __nyx.goOn({n}, {})", did(json)))
}

/// The answer of a step that is done, with nothing to tell.
pub const DONE: &str = r#"{"done":true}"#;

/// Whether a script that answered to go on in parts did what it was for: the
/// rest only looks what became of it, and may find another page.
pub fn did(json: &str) -> bool {
    json.starts_with("{\"hand\":") && serde_json::from_str::<Value>(json).is_ok_and(|v| v["did"] == true)
}

/// Has the step that is done in parts end where it is.
pub fn halt() -> String {
    call("halt", &[])
}

/// Replaces what a field holds; `true` or `false` for a check box, an
/// option's text for a list. `password`: the person allowed typing into a
/// password field; without it one is left alone.
pub fn fill(id: u32, text: &str, password: bool) -> String {
    call("fill", &[quote(&id), quote(text), quote(&password)])
}

/// Asks what `key` would do to an element, or to what has the focus, which
/// gets a number then, from `next` on. It has to come before `press`.
pub fn describe_key(id: Option<u32>, key: Key, next: u32) -> String {
    call("describeKey", &[quote(&id), quote(key.name()), quote(&next)])
}

/// Presses `key` on an element, or on the page itself. `password`: the person
/// allowed it for a password field; without it one is left alone.
pub fn press(id: Option<u32>, key: Key, password: bool) -> String {
    call("pressKey", &[quote(&id), quote(key.name()), quote(&password)])
}

/// What has the focus after a `press`, when that is another element than
/// before: its number and its name. `None` for the answer of anything else.
pub fn parse_focus(json: &str) -> Option<(u32, String)> {
    let focus = serde_json::from_str::<Value>(json).ok()?.get_mut("focus")?.take();
    serde_json::from_value::<Change>(focus).ok().map(|c| (c.id, c.name))
}

/// What is to be told of a `click`, a `press` or a `fill` beside that it was
/// done, such as why the browser did not send the form.
pub fn parse_note(json: &str) -> Option<String> {
    let note = serde_json::from_str::<Value>(json).ok()?.get("note")?.as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!note.is_empty()).then_some(note)
}

/// Whether what a `click` or a `press` turns on and off is on after it.
pub fn parse_on(json: &str) -> Option<bool> {
    serde_json::from_str::<Value>(json).ok()?.get("on")?.as_bool()
}

/// The first number not used after a script that may give some; `None` when
/// it does not say, or the page was never read. Keep it for the next one.
pub fn parse_next(json: &str) -> Option<u32> {
    serde_json::from_str::<Value>(json).ok()?.get("next")?.as_u64()?.try_into().ok()
}

/// The answer of `click`, `press`, `fill`, `mark`, `unmark` and `watch`.
pub fn parse_done(json: &str) -> Result<Found<()>, String> {
    #[derive(Deserialize)]
    struct Done {
        done: bool,
    }
    match parse::<Done>(json)? {
        Found::Yes(Done { done: true }) => Ok(Found::Yes(())),
        Found::Yes(_) => Err("the page did not do it".into()),
        Found::Stale => Ok(Found::Stale),
    }
}

/// The text of these elements (their value for fields), or of the whole page when empty.
/// With more than one id, each element's text starts with its reference.
pub fn read(ids: &[u32]) -> String {
    call("read", &[quote(ids)])
}

pub fn parse_read(json: &str) -> Result<Found<String>, String> {
    #[derive(Deserialize)]
    struct Text {
        text: String,
    }
    Ok(match parse::<Text>(json)? {
        Found::Yes(read) => Found::Yes(its_own(read.text)),
        Found::Stale => Found::Stale,
    })
}

/// Asks whether `text` is in what `read` shows of the page or, with `gone`,
/// is not. If that is not so yet the script tells, once, when it is: with a
/// message that says `n`. It takes the place of a wait before it.
pub fn wait(n: u64, text: &str, gone: bool) -> String {
    call("wait", &[quote(&n), quote(text), quote(&gone), "0".into(), "false".into()])
}

/// The same for a page that has not changed for `rest`. `fresh`: the page was
/// just loaded, and one with no script of its own is at rest at once.
pub fn rest(n: u64, rest: Duration, fresh: bool) -> String {
    call("wait", &[quote(&n), "null".into(), "false".into(), quote(&(rest.as_millis() as u64)), quote(&fresh)])
}

/// Ends that; the page is looked at no more. The answer says when it last
/// changed (see `parse_ago`).
pub fn end_wait() -> String {
    call("endWait", &[])
}

/// How long ago the page last changed, by the answer of `end_wait`; `None`
/// when it did not while it was watched.
pub fn parse_ago(json: &str) -> Option<Duration> {
    let ago = serde_json::from_str::<Value>(json).ok()?.get("ago")?.as_f64()?;
    Duration::try_from_secs_f64(ago / 1000.0).ok()
}

/// The message of a wait that is over: its `n`, and whether nothing at all in
/// the page changed since the last click or key.
pub fn parse_told(message: &str) -> Option<(u64, bool)> {
    match message.split_once(' ') {
        None => Some((message.parse().ok()?, false)),
        Some((n, "idle")) => Some((n.parse().ok()?, true)),
        Some(_) => None,
    }
}

/// Asks whether element `id` can be acted on now, and has the script tell when
/// it can, as wait `n`: it is seen, not disabled, not covered and stands still.
/// `press`: it is to be clicked, so its middle is what must not be covered.
pub fn aim(n: u64, id: u32, press: bool) -> String {
    call("aim", &[quote(&n), quote(&id), quote(&press)])
}

/// `aim` for a click at a point: element `id` is there, in a page that shows as
/// large as `size`, when it was found there.
pub fn aim_at(n: u64, id: u32, (x, y): (f64, f64), size: (f64, f64)) -> String {
    call("aimAt", &[quote(&n), quote(&id), quote(&x), quote(&y), quote(&size.0), quote(&size.1)])
}

/// Ends that; the answer is as that of `click`, with what was in the way as
/// its error.
pub fn missed() -> String {
    call("missed", &[])
}

/// The answer of `aim`: whether it can be acted on already.
pub fn parse_aimed(json: &str) -> Result<Found<bool>, String> {
    #[derive(Deserialize)]
    struct Holds {
        holds: bool,
    }
    Ok(match parse::<Holds>(json)? {
        Found::Yes(aimed) => Found::Yes(aimed.holds),
        Found::Stale => Found::Stale,
    })
}

/// The answer of `wait`: whether it is so already.
pub fn parse_holds(json: &str) -> Result<bool, String> {
    #[derive(Deserialize)]
    struct Holds {
        holds: bool,
    }
    present(parse::<Holds>(json)?).map(|answer| answer.holds)
}

/// Start noting which fields the person edits (trusted events only).
pub fn watch() -> String {
    call("watch", &[])
}

/// Asks for the fields edited since `watch`, and stops noting them.
pub fn changes() -> String {
    call("changes", &[])
}

#[derive(Deserialize)]
struct Changes {
    changes: Vec<Change>,
}

#[derive(Deserialize)]
struct Change {
    id: u32,
    name: String,
}

/// The fields edited since `watch`: id and name. The id is 0 for a field
/// that has no number because the page was never read.
pub fn parse_changes(json: &str) -> Result<Vec<(u32, String)>, String> {
    let answer: Changes = present(parse(json)?)?;
    Ok(answer.changes.into_iter().map(|c| (c.id, c.name)).collect())
}

/// `describe` for what is at a point of the page as it shows, in its pixels.
/// The answer names the element, which gets a number from `next` on.
pub fn describe_at(x: f64, y: f64, next: u32) -> String {
    call("describeAt", &[quote(&x), quote(&y), quote(&next)])
}

/// `describe` for what `click_at` does to element `id` now.
pub fn describe_again(id: u32, x: f64, y: f64) -> String {
    call("describe", &[quote(&id), quote(&x), quote(&y)])
}

/// `click` at a point that `describe_at` found the element at.
pub fn click_at(id: u32, x: f64, y: f64) -> String {
    call("click", &[quote(&id), quote(&x), quote(&y)])
}

/// Starts to scroll: element `id`, or what scrolls around it, or the page.
/// `rolled` has to follow once the time it answers with is over.
pub fn roll(id: Option<u32>, way: Way, screens: u32) -> String {
    call("roll", &[quote(&id), quote(way.name()), quote(&screens)])
}

/// Ends the scrolling, and asks where it got.
pub fn rolled() -> String {
    call("rolled", &[])
}

/// Stops it where it is.
pub fn stay() -> String {
    call("stay", &[])
}

pub fn parse_rolled(json: &str) -> Result<Found<Rolled>, String> {
    parse(json)
}

/// Asks how much of the page shows. `next`: also where its elements are,
/// numbered from there on as by `snapshot`.
pub fn look(next: Option<u32>) -> String {
    call("look", &[quote(&next)])
}

/// The same, and where element `id` is. `words`: the picture is to be read.
pub fn look_at(next: Option<u32>, id: Option<u32>, words: bool) -> String {
    call("look", &[quote(&next), quote(&id), quote(&words)])
}

pub fn parse_look(json: &str) -> Result<Found<Look>, String> {
    parse(json)
}

/// A call to the script that also answers where the script is missing, as
/// on a page that failed to load.
fn call(name: &str, args: &[String]) -> String {
    format!(
        "typeof globalThis.__nyx?.{name} === \"function\" ? globalThis.__nyx.{name}({}) : '{{\"error\":\"the page is not ready\"}}'",
        args.join(", ")
    )
}

/// A value as a JavaScript literal. JSON is one, apart from the two line
/// separators older engines end a line at; `<` is escaped as well so the
/// text cannot close a script element.
fn quote<T: Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "null".into())
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn parse<T: DeserializeOwned>(json: &str) -> Result<Found<T>, String> {
    let unreadable = |e: serde_json::Error| format!("the page gave an answer NyX cannot read: {e}");
    let value: Value = serde_json::from_str(json).map_err(unreadable)?;
    if let Some(error) = value.get("error") {
        return Err(error.as_str().unwrap_or("the page script failed").to_string());
    }
    // What an element was and is now: NyX did not do anything to it.
    if let Some(other) = value.get("became") {
        return Err(format!("{OTHER}{}; read it again", other.as_str().unwrap_or("it was another thing")));
    }
    if value.get("stale") == Some(&Value::Bool(true)) {
        return Ok(Found::Stale);
    }
    serde_json::from_value(value).map(Found::Yes).map_err(unreadable)
}

/// For answers about the whole page, which cannot be stale.
fn present<T>(found: Found<T>) -> Result<T, String> {
    match found {
        Found::Yes(value) => Ok(value),
        Found::Stale => Err("the page answered about an element that is gone".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOSTILE: &str = "a\"b\\c'd`${e}\n\r</script><!--\u{2028}\u{2029}\u{0}é🙂";

    /// The arguments of a call, read back as JSON.
    fn arguments(source: &str, name: &str) -> Value {
        let start = format!("? globalThis.__nyx.{name}(");
        let from = source.find(&start).expect("the call") + start.len();
        let to = source.rfind(") : '").expect("its end");
        serde_json::from_str(&format!("[{}]", &source[from..to])).expect("arguments as JSON")
    }

    #[test]
    fn a_step_goes_on_only_where_it_says_so() {
        assert!(go_on(r#"{"hand":[["frame"]],"n":7}"#).unwrap().ends_with("__nyx.goOn(7, false)"));
        let rest = r#"{"hand":[["frame"]],"n":7,"did":true}"#;
        assert_eq!(go_on(rest).unwrap(), format!("typeof __nyx === 'undefined' ? {} : __nyx.goOn(7, true)", quote(DONE)));
        assert!(did(rest) && !did(r#"{"hand":[["frame"]],"n":7}"#) && !did(DONE));
        for other in [r#"{"done":true}"#, r#"{"hand":[["frame"]]}"#, r#"{"hand":[],"n":"1);alert(1"}"#, r#"{"hand":"#, r#"{"name":"x","hand":[],"n":7}"#, ""] {
            assert_eq!(go_on(other), None, "{other}");
        }
    }

    #[test]
    fn what_became_another_thing_is_stale_and_says_what_it_is() {
        let answer = r#"{"became":"e4 was “Delete” in “Order 4” and is “Delete” in “Order 5” now"}"#;
        let said = "stale-ref  e4 was “Delete” in “Order 4” and is “Delete” in “Order 5” now; read it again";
        assert_eq!(parse_done(answer), Err(said.into()));
        assert_eq!(parse_target(answer), Err(said.into()));
        assert_eq!(parse_aimed(answer), Err(said.into()));
        assert_eq!((parse_on(r#"{"done":true,"on":false}"#), parse_on(r#"{"done":true,"on":null}"#)), (Some(false), None));
    }

    #[test]
    fn a_note_is_one_line() {
        assert_eq!(parse_note("{\"note\":\"the field\\n  holds “a”\"}").as_deref(), Some("the field holds “a”"));
        for none in [r#"{"note":" "}"#, r#"{"note":3}"#, r#"{"done":true}"#, "no"] {
            assert_eq!(parse_note(none), None, "{none}");
        }
    }

    #[test]
    fn hostile_text_stays_inside_its_string() {
        let source = fill(4, HOSTILE, false);
        assert_eq!(arguments(&source, "fill"), serde_json::json!([4, HOSTILE, false]));
        for bad in ["</script", "<!--", "\n", "\r", "\u{2028}", "\u{2029}", "\u{0}"] {
            assert!(!source.contains(bad), "{bad:?} is in the source");
        }
        let source = mark(&[3, 4], HOSTILE, 800);
        assert_eq!(arguments(&source, "mark"), serde_json::json!([[3, 4], HOSTILE, 800]));
    }

    #[test]
    fn calls_carry_their_numbers() {
        assert_eq!(arguments(&snapshot(15), "snapshot"), serde_json::json!([15]));
        assert_eq!(arguments(&describe(5), "describe"), serde_json::json!([5]));
        assert_eq!(arguments(&click(u32::MAX), "click"), serde_json::json!([u32::MAX]));
        assert_eq!(arguments(&read(&[]), "read"), serde_json::json!([[]]));
        assert_eq!(arguments(&read(&[3, 4]), "read"), serde_json::json!([[3, 4]]));
        for (source, name) in [(unmark(), "unmark"), (watch(), "watch"), (changes(), "changes")] {
            assert_eq!(arguments(&source, name), serde_json::json!([]));
        }
    }

    #[test]
    fn the_script_offers_every_call() {
        for name in [
            "snapshot", "describe", "click", "describeKey", "pressKey", "fill", "read", "mark", "unmark", "wait", "endWait", "watch",
            "changes", "aim", "missed", "seek",
        ] {
            assert!(SOURCE.contains(&format!("{name}: answer(")), "{name}");
        }
    }

    #[test]
    fn points_scrolling_and_pictures_have_their_calls() {
        assert_eq!(arguments(&describe_at(300.0, 20.5, 9), "describeAt"), serde_json::json!([300.0, 20.5, 9]));
        assert_eq!(arguments(&click_at(4, 300.0, 200.0), "click"), serde_json::json!([4, 300.0, 200.0]));
        assert_eq!(arguments(&describe_again(4, 300.0, 200.0), "describe"), serde_json::json!([4, 300.0, 200.0]));
        assert_eq!(arguments(&aim_at(7, 4, (300.0, 200.0), (896.0, 721.0)), "aimAt"), serde_json::json!([7, 4, 300.0, 200.0, 896.0, 721.0]));
        assert_eq!(arguments(&roll(Some(4), Way::Up, 3), "roll"), serde_json::json!([4, "up", 3]));
        assert_eq!(arguments(&roll(None, Way::Bottom, 1), "roll"), serde_json::json!([null, "bottom", 1]));
        assert_eq!(arguments(&look(None), "look"), serde_json::json!([null]));
        assert_eq!(arguments(&look(Some(7)), "look"), serde_json::json!([7]));
        assert_eq!(arguments(&look_at(None, Some(4), true), "look"), serde_json::json!([null, 4, true]));
        for name in ["describeAt", "aimAt", "roll", "rolled", "stay", "look"] {
            assert!(SOURCE.contains(&format!("{name}: answer(")), "{name}");
        }
        for (name, way) in [("up", Way::Up), ("down", Way::Down), ("top", Way::Top), ("bottom", Way::Bottom)] {
            assert_eq!((Way::named(name), way.name()), (Some(way), name));
        }
        assert_eq!(Way::named("left"), None);
        assert_eq!(parse_rolled(r#"{"done":true,"ms":240,"edge":null}"#), Ok(Found::Yes(Rolled { ms: 240, edge: None, other: false, seen: None })));
        let rolled = Rolled { ms: 0, edge: Some(Edge::Bottom), other: true, seen: None };
        assert_eq!(parse_rolled(r#"{"ms":0,"edge":"bottom","other":true}"#), Ok(Found::Yes(rolled)));
        assert_eq!(parse_rolled(r#"{"stale":true}"#), Ok(Found::Stale));
        let seen = parse_look(r#"{"width":1280,"height":900,"y":12,"things":[{"id":3,"boxes":[[1,2,3,4.5]],"texts":[]}],"next":4}"#);
        let Ok(Found::Yes(seen)) = seen else { panic!("{seen:?}") };
        assert_eq!((seen.width, seen.y, seen.things[0].boxes[0][3]), (1280.0, 12.0, 4.5));
        assert!(parse_look(r#"{"error":"the page is not ready"}"#).is_err());
        assert_eq!(parse_look(r#"{"stale":true}"#), Ok(Found::Stale));
        let part = r#"{"width":1280,"height":900,"x":3,"y":12,"part":{"box":[1,2,3,4],"cut":true},"hidden":[[5,6,7,8]],"language":"vi"}"#;
        let Ok(Found::Yes(seen)) = parse_look(part) else { panic!() };
        assert_eq!((seen.x, seen.part, seen.hidden.len(), seen.language.as_deref()), (3.0, Some(Part { area: [1.0, 2.0, 3.0, 4.0], cut: true }), 1, Some("vi")));
    }

    #[test]
    fn a_snapshot_is_read() {
        let json = r#"{"title":"Surface","url":"https://docs.nyx.test/surface","next":5,
            "elements":[
              {"id":3,"kind":"link","name":"Present modes","value":null,"href":"https://docs.nyx.test/modes","password":false},
              {"id":4,"kind":"field","name":"Password","value":null,"href":null,"password":true}],
            "new":[4],"tables":1,"code_blocks":1,"forms":0,"text":"\u0023 Surface"}"#;
        let page = parse_snapshot(json).unwrap();
        assert_eq!((page.next, page.new.as_slice(), page.tables), (5, &[4][..], 1));
        assert_eq!(page.text, "# Surface");
        assert_eq!(
            page.elements[0],
            Element {
                id: 3,
                kind: ElementKind::Link,
                name: "Present modes".into(),
                value: None,
                href: Some("https://docs.nyx.test/modes".into()),
                password: false,
            }
        );
        assert!(page.elements[1].password);
    }

    #[test]
    fn a_target_is_read_with_all_its_form_sends() {
        let json = r#"{"kind":"button","name":"Send report","href":null,"password":false,"submit":{
            "action":"https://docs.nyx.test/report","method":"post","fields":[
              {"id":3,"name":"Page","value":"Present modes","hidden":false,"password":false},
              {"id":null,"name":"token","value":"x1","hidden":true,"password":false}]}}"#;
        let Found::Yes(target) = parse_target(json).unwrap() else {
            panic!("stale");
        };
        let submit = target.submit.unwrap();
        assert_eq!(submit.method, "post");
        assert_eq!(submit.fields[0].id, Some(3));
        assert!(submit.fields[1].hidden && submit.fields[1].id.is_none());

        let link = r#"{"kind":"link","name":"x","href":"https://a.test/","password":false,"submit":null}"#;
        let Found::Yes(target) = parse_target(link).unwrap() else {
            panic!("stale");
        };
        assert_eq!((target.kind, target.submit), (ElementKind::Link, None));
    }

    #[test]
    fn every_kind_the_script_names_is_known() {
        for kind in ["link", "button", "field", "area", "select", "check", "radio", "other"] {
            assert!(serde_json::from_value::<ElementKind>(kind.into()).is_ok(), "{kind}");
        }
    }

    #[test]
    fn done_read_and_changes_are_read() {
        assert_eq!(parse_done(r#"{"done":true}"#), Ok(Found::Yes(())));
        assert!(parse_done(r#"{"done":false}"#).is_err());
        assert_eq!(parse_read(r#"{"text":"a\nb"}"#), Ok(Found::Yes("a\nb".into())));
        let json = r#"{"changes":[{"id":4,"name":"What is wrong"}],"next":9}"#;
        assert_eq!(parse_changes(json), Ok(vec![(4, "What is wrong".into())]));
        assert_eq!(parse_next(json), Some(9));
        for none in [r#"{"changes":[],"next":null}"#, r#"{"done":true}"#, r#"{"next":-1}"#, r#"{"next":99999999999}"#, "[]", ""] {
            assert_eq!(parse_next(none), None, "{none}");
        }
        assert_eq!(parse_focus(r#"{"done":true,"focus":{"id":7,"name":"City"},"next":8}"#), Some((7, "City".into())));
        for none in [r#"{"done":true,"focus":null}"#, r#"{"done":true}"#, r#"{"focus":{"id":"x"}}"#, "", "7"] {
            assert_eq!(parse_focus(none), None, "{none}");
        }
    }

    #[test]
    fn a_key_goes_by_its_name_and_the_script_knows_it() {
        for key in Key::ALL {
            assert_eq!(Key::named(key.name()), Some(key));
            assert_eq!(Key::named(&key.name().to_uppercase()), Some(key));
            let entry = [format!("\n    {}: {{ key:", key.name()), format!("\n    '{}': {{ key:", key.name())];
            assert!(entry.iter().any(|e| SOURCE.contains(e)), "{key:?}");
        }
        for (name, key) in [("enter", Key::Return), ("Esc", Key::Escape), ("ArrowUp", Key::Up), ("shift+tab", Key::BackTab)] {
            assert_eq!(Key::named(name), Some(key), "{name}");
        }
        for name in ["", "a", "cmd+w", "⌘W", "command+return", "ctrl+c", "shift+return", "F5", "return "] {
            assert_eq!(Key::named(name), None, "{name}");
        }
    }

    #[test]
    fn a_key_is_described_and_pressed_by_name() {
        assert_eq!(arguments(&describe_key(Some(4), Key::Return, 9), "describeKey"), serde_json::json!([4, "Return", 9]));
        assert_eq!(arguments(&describe_key(None, Key::BackTab, 1), "describeKey"), serde_json::json!([null, "Shift+Tab", 1]));
        assert_eq!(arguments(&press(Some(4), Key::Space, true), "pressKey"), serde_json::json!([4, "Space", true]));
        assert_eq!(arguments(&press(None, Key::Escape, false), "pressKey"), serde_json::json!([null, "Escape", false]));
    }

    #[test]
    fn a_wait_carries_its_number_and_text() {
        assert_eq!(arguments(&wait(7, HOSTILE, true), "wait"), serde_json::json!([7, HOSTILE, true, 0, false]));
        assert_eq!(arguments(&rest(8, Duration::from_millis(150), true), "wait"), serde_json::json!([8, null, false, 150, true]));
        assert_eq!(arguments(&end_wait(), "endWait"), serde_json::json!([]));
        assert_eq!(parse_holds(r#"{"holds":true}"#), Ok(true));
        assert_eq!(parse_holds(r#"{"holds":false}"#), Ok(false));
        assert_eq!(parse_holds(r#"{"error":"the page is not ready"}"#), Err("the page is not ready".into()));
        for bad in ["", "null", r#"{"done":true}"#, r#"{"stale":true}"#, r#"{"holds":1}"#] {
            assert!(parse_holds(bad).is_err(), "{bad}");
        }
        // It tells through what `webview::browser` gives NyX's own scripts.
        assert!(SOURCE.contains("webkit.messageHandlers.nyx.postMessage(idle ? `${n} idle` : String(n))"));
        assert_eq!((parse_told("8"), parse_told("8 idle")), (Some((8, false)), Some((8, true))));
        for bad in ["", "x", "8 ", "8 moves", " idle", "8 idle idle"] {
            assert_eq!(parse_told(bad), None, "{bad:?}");
        }
        assert_eq!(parse_ago(r#"{"done":true,"ago":40}"#), Some(Duration::from_millis(40)));
        for none in [r#"{"done":true,"ago":null}"#, r#"{"done":true}"#, r#"{"ago":-1}"#, r#"{"ago":"x"}"#, ""] {
            assert_eq!(parse_ago(none), None, "{none}");
        }
    }

    #[test]
    fn an_aim_says_whether_a_step_can_land() {
        assert_eq!(arguments(&aim(7, 14, true), "aim"), serde_json::json!([7, 14, true]));
        assert_eq!(arguments(&missed(), "missed"), serde_json::json!([]));
        assert_eq!(parse_aimed(r#"{"holds":true}"#), Ok(Found::Yes(true)));
        assert_eq!(parse_aimed(r#"{"holds":false}"#), Ok(Found::Yes(false)));
        assert_eq!(parse_aimed(r#"{"stale":true}"#), Ok(Found::Stale));
        assert_eq!(parse_aimed(r#"{"error":"the page is not ready"}"#), Err("the page is not ready".into()));
    }

    #[test]
    fn a_gone_element_is_stale() {
        let json = r#"{"stale":true}"#;
        assert_eq!(parse_target(json), Ok(Found::Stale));
        assert_eq!(parse_done(json), Ok(Found::Stale));
        assert_eq!(parse_read(json), Ok(Found::Stale));
        assert!(parse_snapshot(json).is_err());
        assert!(parse_changes(json).is_err());
    }

    /// What each parser says went wrong with `json`.
    fn errors(json: &str) -> [String; 5] {
        [
            parse_snapshot(json).unwrap_err(),
            parse_target(json).unwrap_err(),
            parse_done(json).unwrap_err(),
            parse_read(json).unwrap_err(),
            parse_changes(json).unwrap_err(),
        ]
    }

    #[test]
    fn an_error_of_the_script_is_passed_on() {
        assert!(errors(r#"{"error":"e5 is disabled"}"#).iter().all(|e| e == "e5 is disabled"));
        assert!(errors(r#"{"error":7}"#).iter().all(|e| e == "the page script failed"));
    }

    #[test]
    fn a_malformed_answer_is_an_error() {
        for json in ["", "null", "[]", "7", "{", "{}", r#"{"stale":"yes"}"#, r#"{"id":-1}"#, "undefined"] {
            for error in errors(json) {
                assert!(error.contains("cannot read"), "{json}: {error}");
            }
        }
        let unknown = r#"{"kind":"lever","name":"","href":null,"password":false,"submit":null}"#;
        assert!(parse_target(unknown).is_err());
    }
}
