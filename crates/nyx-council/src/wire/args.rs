//! Fields of a message. What is wrong is said with the right form, and never
//! with what was sent: that could be a word of someone else.

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::act::{Rev, named};
use crate::ids::{DecisionId, SeatId, is_numbered};
use crate::refs::Ref;
use crate::refusal::Refusal;
use crate::task::Check;
use crate::wire::verbs::Verb;

#[derive(Clone, Debug)]
pub struct Args {
    pub verb: &'static Verb,
    pub map: Map<String, Value>,
}

type Got<T> = Result<T, Refusal>;

impl Args {
    fn missing(&self, key: &str) -> Refusal {
        self.verb.wrong(&format!("`{key}` is missing."))
    }

    fn odd(&self, key: &str) -> Refusal {
        self.verb.wrong(&format!("`{key}` is not as it has to be."))
    }

    fn get(&self, key: &str) -> Option<&Value> {
        self.map.get(key).filter(|v| !v.is_null())
    }

    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn opt(&self, key: &str) -> Got<Option<String>> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            // From a shell a number has no quotes.
            Some(Value::Number(n)) => Ok(Some(n.to_string())),
            Some(_) => Err(self.odd(key)),
        }
    }

    pub fn text(&self, key: &str) -> Got<String> {
        let text = self.opt(key)?.filter(|t| !t.trim().is_empty());
        text.ok_or_else(|| self.missing(key))
    }

    pub fn or_empty(&self, key: &str) -> Got<String> {
        Ok(self.opt(key)?.unwrap_or_default())
    }

    pub fn flag(&self, key: &str) -> Got<Option<bool>> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(Value::String(s)) if matches!(s.as_str(), "true" | "yes" | "") => Ok(Some(true)),
            Some(Value::String(s)) if matches!(s.as_str(), "false" | "no") => Ok(Some(false)),
            Some(_) => Err(self.odd(key)),
        }
    }

    pub fn is(&self, key: &str) -> Got<bool> {
        Ok(self.flag(key)?.unwrap_or(false))
    }

    pub fn number(&self, key: &str) -> Got<Option<u64>> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::Number(n)) => n.as_u64().map(Some).ok_or_else(|| self.odd(key)),
            Some(Value::String(s)) => s.trim().parse().map(Some).map_err(|_| self.odd(key)),
            Some(_) => Err(self.odd(key)),
        }
    }

    /// A list, one thing, or several with commas between them.
    pub fn list(&self, key: &str) -> Got<Option<Vec<String>>> {
        let parts = |text: &str| {
            let parts = text.split(',').map(str::trim).filter(|p| !p.is_empty());
            parts.map(str::to_owned).collect::<Vec<_>>()
        };
        match self.get(key) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(parts(text))),
            Some(Value::Array(all)) => {
                let texts = all.iter().map(|v| v.as_str().map(str::to_owned));
                texts.collect::<Option<Vec<_>>>().map(Some).ok_or_else(|| self.odd(key))
            }
            Some(_) => Err(self.odd(key)),
        }
    }

    pub fn names(&self, key: &str) -> Got<Vec<String>> {
        Ok(self.list(key)?.unwrap_or_default())
    }

    /// Something of more parts.
    pub fn whole<T: DeserializeOwned>(&self, key: &str) -> Got<Option<T>> {
        match self.get(key) {
            None => Ok(None),
            Some(value) => {
                serde_json::from_value(value.clone()).map(Some).map_err(|_| self.odd(key))
            }
        }
    }

    /// One word of a few.
    pub fn word<T: DeserializeOwned>(&self, key: &str) -> Got<Option<T>> {
        match self.opt(key)? {
            None => Ok(None),
            Some(text) => {
                let word = Value::String(text.trim().to_lowercase().replace('-', "_"));
                serde_json::from_value(word).map(Some).map_err(|_| self.odd(key))
            }
        }
    }

    pub fn refs(&self, key: &str) -> Got<Vec<Ref>> {
        if let Some(Value::Array(_) | Value::Object(_)) = self.get(key) {
            return Ok(self.whole(key)?.unwrap_or_default());
        }
        let refs = self.names(key)?.iter().map(|t| Ref::parse(t)).collect::<Option<_>>();
        refs.ok_or_else(|| {
            self.verb.wrong(&format!("`{key}` names things as `d3.7`, `a.4`, `e2` or `file:line`."))
        })
    }

    /// A decision, and which wording of it.
    pub fn decision(&self, key: &str) -> Got<Option<(DecisionId, Rev)>> {
        let Some(text) = self.opt(key)? else { return Ok(None) };
        named(text.trim()).map(Some).ok_or_else(|| {
            self.verb
                .wrong(&format!("`{key}` names a point as `d3`, or a wording as `d3@2#9f2c41`."))
        })
    }

    pub fn needs_decision(&self, key: &str) -> Got<(DecisionId, Rev)> {
        self.decision(key)?.ok_or_else(|| self.missing(key))
    }

    pub fn decisions(&self, key: &str) -> Got<Vec<DecisionId>> {
        let all = self.names(key)?.iter().map(|t| named(t).map(|n| n.0)).collect::<Option<_>>();
        all.ok_or_else(|| self.odd(key))
    }

    /// Something with a number, such as `t2`.
    pub fn id(&self, key: &str, letter: &str) -> Got<String> {
        let text = self.text(key)?.trim().to_lowercase();
        if is_numbered(&text, letter) { Ok(text) } else { Err(self.odd(key)) }
    }

    pub fn ids(&self, key: &str, letter: &str) -> Got<Vec<String>> {
        let all = self.names(key)?;
        if all.iter().all(|t| is_numbered(t, letter)) { Ok(all) } else { Err(self.odd(key)) }
    }

    pub fn seat(&self, key: &str) -> Got<Option<SeatId>> {
        let Some(text) = self.opt(key)? else { return Ok(None) };
        SeatId::parse(text.trim()).map(Some).ok_or_else(|| self.odd(key))
    }

    /// A command, as one line or word for word.
    pub fn command(&self, key: &str) -> Got<Vec<String>> {
        match self.get(key) {
            None => Ok(Vec::new()),
            Some(Value::String(line)) => Ok(words_of(line)),
            Some(_) => self.names(key),
        }
    }

    pub fn checks(&self, key: &str) -> Got<Option<Vec<Check>>> {
        let check = |v: &Value| match v {
            Value::String(line) => Some(Check { command: words_of(line), ..Check::of("") }),
            other => serde_json::from_value(other.clone()).ok(),
        };
        match self.get(key) {
            None => Ok(None),
            Some(Value::Array(all)) => {
                all.iter().map(check).collect::<Option<_>>().map(Some).ok_or_else(|| self.odd(key))
            }
            Some(one) => check(one).map(|c| Some(vec![c])).ok_or_else(|| self.odd(key)),
        }
    }
}

/// A line as a shell would cut it, with quotes and nothing else of a shell.
fn words_of(line: &str) -> Vec<String> {
    let (mut out, mut word, mut quote, mut begun) = (Vec::new(), String::new(), None, false);
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => (quote, begun) = (Some(c), true),
            None if c.is_whitespace() => {
                if begun || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                begun = false;
            }
            None => word.push(c),
        }
    }
    if begun || !word.is_empty() {
        out.push(word);
    }
    out
}

/// What stands on a command line, as the same JSON that the tool server sends.
/// `body` is what came on stdin. A word without a name takes the next place of
/// the verb.
pub fn from_command(words: &[String], body: Option<Value>) -> Result<Value, Refusal> {
    let mut map = match body {
        None => Map::new(),
        Some(Value::Object(map)) => map,
        Some(_) => {
            return Err(Refusal::new(crate::Code::WrongUse, "The body is one JSON object."));
        }
    };
    let mut plain: Vec<Value> = Vec::new();
    let mut add = |key: String, value: Value| match map.get_mut(&key) {
        Some(Value::Array(all)) => all.push(value),
        Some(old) if key != "text" => *old = Value::Array(vec![old.take(), value]),
        _ => drop(map.insert(key, value)),
    };
    let mut rest = words.iter().peekable();
    while let Some(word) = rest.next() {
        if matches!(word.as_str(), "-h" | "--help") {
            add("help".into(), true.into());
        } else if let Some(key) = word.strip_prefix("--").filter(|k| !k.is_empty()) {
            let (key, value) = match key.split_once('=') {
                Some((key, value)) => (key, Some(value.to_owned())),
                None => (key, rest.next_if(|w| !w.starts_with("--")).cloned()),
            };
            add(key.replace('-', "_"), value.map_or(Value::Bool(true), Value::String));
        } else {
            plain.push(word.clone().into());
        }
    }
    if !plain.is_empty() {
        let verb = plain.remove(0);
        map.insert("verb".into(), verb);
        map.insert("args".into(), plain.into());
    }
    Ok(Value::Object(map))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_cut_as_by_a_shell() {
        assert_eq!(
            words_of("cargo test -p 'my crate' \"\""),
            ["cargo", "test", "-p", "my crate", ""]
        );
        assert!(words_of("  ").is_empty());
    }

    #[test]
    fn a_command_is_the_same_json() {
        let words = ["stand", "d3@2", "agree", "--because", "e2", "--because", "a.4", "--final"];
        let words = words.map(str::to_owned);
        let value = from_command(&words, None).unwrap();
        let args = serde_json::json!(["d3@2", "agree"]);
        assert_eq!(value["verb"], "stand");
        assert_eq!(value["args"], args);
        assert_eq!(value["because"], serde_json::json!(["e2", "a.4"]));
        assert_eq!(value["final"], true);
    }
}
