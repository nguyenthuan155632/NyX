//! The script NyX runs in a browsed page, and what it answers: the page as
//! a list of numbered elements an agent can name, and the acts on them.
//!
//! The script is `assets/page.js`. The functions here build the calls to it
//! as JavaScript source, and the `parse_*` functions read the JSON it
//! answers with. The page can shape much of what an answer says, so nothing
//! in one is taken on trust.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Installed in every browsed page before the page's own scripts run.
pub const SOURCE: &str = include_str!("../assets/page.js");

/// What an element is to someone using the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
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
    pub elements: Vec<Element>,
    /// Ids in `elements` that were numbered by this call.
    pub new: Vec<u32>,
    pub headings: u32,
    pub tables: u32,
    pub code_blocks: u32,
    pub forms: u32,
    /// The page as text, with each element marked where it stands: `[e14 Fallback order]`.
    pub text: String,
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
    pub kind: ElementKind,
    pub name: String,
    /// Where a link leads, absolute.
    pub href: Option<String>,
    pub password: bool,
    /// Set when clicking it submits a form.
    pub submit: Option<Submit>,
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

pub fn parse_snapshot(json: &str) -> Result<Snapshot, String> {
    present(parse(json)?)
}

/// Asks what acting on an element would do. A button that submits a form has
/// to be described before `click` presses it.
pub fn describe(id: u32) -> String {
    call("describe", &[quote(&id)])
}

pub fn parse_target(json: &str) -> Result<Found<Target>, String> {
    parse(json)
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

/// Replaces what a field holds; `true` or `false` for a check box, an
/// option's text for a list. `password`: the person allowed typing into a
/// password field; without it one is left alone.
pub fn fill(id: u32, text: &str, password: bool) -> String {
    call("fill", &[quote(&id), quote(text), quote(&password)])
}

/// The answer of `click`, `fill`, `mark`, `unmark` and `watch`.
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
        Found::Yes(read) => Found::Yes(read.text),
        Found::Stale => Found::Stale,
    })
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
    next: Option<u32>,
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

/// The first number not used after `changes`, which numbers fields that had
/// none; `None` when the page was never read. Keep it for the next `snapshot`.
pub fn parse_changes_next(json: &str) -> Result<Option<u32>, String> {
    let answer: Changes = present(parse(json)?)?;
    Ok(answer.next)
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
            "snapshot", "describe", "click", "fill", "read", "mark", "unmark", "watch", "changes",
        ] {
            assert!(SOURCE.contains(&format!("{name}: answer(")), "{name}");
        }
    }

    #[test]
    fn a_snapshot_is_read() {
        let json = r#"{"title":"Surface","url":"https://docs.nyx.test/surface","next":5,
            "elements":[
              {"id":3,"kind":"link","name":"Present modes","value":null,"href":"https://docs.nyx.test/modes","password":false},
              {"id":4,"kind":"field","name":"Password","value":null,"href":null,"password":true}],
            "new":[4],"headings":2,"tables":1,"code_blocks":1,"forms":0,"text":"\u0023 Surface"}"#;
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
        assert_eq!(parse_changes_next(json), Ok(Some(9)));
        assert_eq!(parse_changes_next(r#"{"changes":[],"next":null}"#), Ok(None));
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
    fn errors(json: &str) -> [String; 6] {
        [
            parse_snapshot(json).unwrap_err(),
            parse_target(json).unwrap_err(),
            parse_done(json).unwrap_err(),
            parse_read(json).unwrap_err(),
            parse_changes(json).unwrap_err(),
            parse_changes_next(json).unwrap_err(),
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
