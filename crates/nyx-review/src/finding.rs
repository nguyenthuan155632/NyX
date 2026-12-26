//! A finding as an agent writes it: the JSON of `nyx review add`, version 1.
//! Whatever is not exactly that is refused with what is wrong, so an agent can
//! mend it: a field nobody knows, a value outside of its list, a path out of
//! the repository, a range that ends before it starts, too much text.

use serde::{Deserialize, Serialize};

use crate::limits::{self, MAX_DOCUMENT, MAX_EVIDENCE, MAX_LOCATIONS, MAX_RANGE, MAX_STEP, MAX_STEPS, MAX_TEXT, MAX_TITLE};

/// The version of a finding that is written and read.
pub const VERSION: u32 = 1;

/// How bad it is when it happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
}

/// What kind of issue it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Correctness,
    Performance,
    Reliability,
    Maintainability,
    /// Nothing is wrong, but it could be better.
    Improvement,
}

/// How sure the reviewer is that it is one, whatever its severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    /// It was made to happen.
    Reproduced,
    Likely,
    Possible,
}

impl Severity {
    /// As a document has it: `high`.
    pub fn name(self) -> &'static str {
        match self {
            Severity::Critical => "critical",
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
        }
    }
}

impl Category {
    /// As a document has it: `performance`.
    pub fn name(self) -> &'static str {
        match self {
            Category::Correctness => "correctness",
            Category::Performance => "performance",
            Category::Reliability => "reliability",
            Category::Maintainability => "maintainability",
            Category::Improvement => "improvement",
        }
    }
}

impl Confidence {
    /// As a document has it: `likely`.
    pub fn name(self) -> &'static str {
        match self {
            Confidence::Reproduced => "reproduced",
            Confidence::Likely => "likely",
            Confidence::Possible => "possible",
        }
    }
}

/// A side of a diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    /// Before the change: removed lines, and those that stayed.
    Old,
    /// After the change: added lines, and those that stayed.
    New,
}

impl Side {
    pub fn other(self) -> Side {
        if self == Side::Old { Side::New } else { Side::Old }
    }
}

/// Where a finding points, as the agent says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Location {
    /// Lines `start` to `end` of one side of the review's diff.
    Diff { path: String, side: Side, start: u32, end: u32 },
    /// Lines `start` to `end` of a file, changed or not.
    File { path: String, start: u32, end: u32 },
}

impl Location {
    pub fn path(&self) -> &str {
        match self {
            Location::Diff { path, .. } | Location::File { path, .. } => path,
        }
    }

    /// The first line and the last, from 1.
    pub fn range(&self) -> (u32, u32) {
        match self {
            Location::Diff { start, end, .. } | Location::File { start, end, .. } => (*start, *end),
        }
    }

    /// The side of the diff; `None` for a file.
    pub fn side(&self) -> Option<Side> {
        match self {
            Location::Diff { side, .. } => Some(*side),
            Location::File { .. } => None,
        }
    }

    /// `src/checkout.ts:41-45`, or `:41` for one line.
    pub fn label(&self) -> String {
        match self.range() {
            (start, end) if start == end => format!("{}:{start}", self.path()),
            (start, end) => format!("{}:{start}-{end}", self.path()),
        }
    }

    pub(crate) fn check(&self, name: &str) -> Result<(), String> {
        limits::path(&format!("{name}.path"), self.path())?;
        let (start, end) = self.range();
        if start == 0 {
            return Err(format!("{name}.start is 0; lines count from 1"));
        }
        if end < start {
            return Err(format!("{name} ends at line {end}, before it starts at {start}"));
        }
        if end - start >= MAX_RANGE {
            return Err(format!("{name} has {} lines; at most {MAX_RANGE} are taken", end - start + 1));
        }
        Ok(())
    }
}

/// One issue a reviewer found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    /// [`VERSION`].
    pub version: u32,
    /// The agent's own name for it. A second one with the same id takes the
    /// place of the first.
    pub id: String,
    /// Counts up with each change of the finding.
    pub sequence: u64,
    pub severity: Severity,
    pub category: Category,
    pub confidence: Confidence,
    pub title: String,
    pub impact: String,
    /// What was seen that shows it.
    pub evidence: String,
    /// The steps that make it happen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reproduce: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
    /// The first one of a diff is what Show opens.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locations: Vec<Location>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

/// Only the version, whatever else is there: a later version may have fields
/// this one does not know, and should be told by its number.
#[derive(Deserialize)]
struct Versioned {
    version: Option<u64>,
}

impl Finding {
    /// The finding in `json`, checked.
    pub fn parse(json: &[u8]) -> Result<Finding, String> {
        if json.len() > MAX_DOCUMENT {
            return Err(format!("the finding has {} bytes; at most {MAX_DOCUMENT} are taken", json.len()));
        }
        version(json, "the finding")?;
        let finding: Finding = serde_json::from_slice(json).map_err(|e| format!("the finding is not valid: {e}"))?;
        // Written again it is never longer, so what is taken here is there too.
        finding.check()?;
        Ok(finding)
    }

    /// Whether every part is within its bounds.
    pub fn check(&self) -> Result<(), String> {
        if self.version != VERSION {
            return Err(unknown_version("the finding", self.version.into()));
        }
        limits::id(&self.id)?;
        limits::line("title", &self.title, MAX_TITLE)?;
        limits::text("impact", &self.impact, MAX_TEXT, true)?;
        limits::text("evidence", &self.evidence, MAX_EVIDENCE, true)?;
        if self.reproduce.len() > MAX_STEPS {
            return Err(format!("reproduce has {} steps; at most {MAX_STEPS} are taken", self.reproduce.len()));
        }
        for (i, step) in self.reproduce.iter().enumerate() {
            limits::text(&format!("reproduce[{i}]"), step, MAX_STEP, true)?;
        }
        for (name, value) in [("expected", &self.expected), ("actual", &self.actual), ("suggestion", &self.suggestion)] {
            limits::text(name, value.as_deref().unwrap_or_default(), MAX_TEXT, false)?;
        }
        if self.locations.len() > MAX_LOCATIONS {
            return Err(format!("the finding has {} locations; at most {MAX_LOCATIONS} are taken", self.locations.len()));
        }
        self.locations.iter().enumerate().try_for_each(|(i, l)| l.check(&format!("locations[{i}]")))?;
        // Each part can be within its bounds and all of them too much.
        let size = serde_json::to_vec(self).map_err(|e| e.to_string())?.len();
        if size > MAX_DOCUMENT {
            return Err(format!("the finding has {size} bytes; at most {MAX_DOCUMENT} are taken"));
        }
        Ok(())
    }

    /// What is expected instead, when that is said.
    pub fn expects(&self) -> Option<&str> {
        self.expected.as_deref().filter(|e| !e.trim().is_empty())
    }

    /// The location that stands for the finding: the first one in the diff,
    /// else the first one.
    pub fn primary(&self) -> Option<usize> {
        self.locations.iter().position(|l| l.side().is_some()).or((!self.locations.is_empty()).then_some(0))
    }
}

/// Refuse a document `what` whose version is not [`VERSION`].
pub(crate) fn version(json: &[u8], what: &str) -> Result<(), String> {
    let Versioned { version } = serde_json::from_slice(json).map_err(|e| format!("{what} is not valid: {e}"))?;
    match version {
        Some(v) if v == u64::from(VERSION) => Ok(()),
        Some(v) => Err(unknown_version(what, v)),
        None => Err(format!("{what} has no version; this NyX reads version {VERSION}")),
    }
}

fn unknown_version(what: &str, version: u64) -> String {
    format!("{what} has version {version}; this NyX reads version {VERSION}")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The finding of the documentation.
    pub(crate) const CHECKOUT: &str = r#"{
      "version": 1,
      "id": "checkout-duplicate-submit",
      "sequence": 1,
      "severity": "high",
      "category": "correctness",
      "confidence": "reproduced",
      "title": "A second click submits the same order twice",
      "impact": "One checkout creates two orders.",
      "evidence": "The fixture recorded two POST requests before the first reply.",
      "reproduce": ["Delay the first response", "Click Place order twice"],
      "expected": "One order",
      "actual": "Two orders",
      "locations": [
        {"kind":"file","path":"src/order.ts","start":18,"end":21},
        {"kind":"diff","path":"src/checkout.ts","side":"new","start":41,"end":45}
      ],
      "suggestion": "Prevent a second submission while the first is pending."
    }"#;

    fn with(change: impl FnOnce(&mut serde_json::Value)) -> Result<Finding, String> {
        let mut v: serde_json::Value = serde_json::from_str(CHECKOUT).unwrap();
        change(&mut v);
        Finding::parse(&serde_json::to_vec(&v).unwrap())
    }

    #[test]
    fn a_whole_finding_and_a_short_one() {
        let f = with(|_| {}).unwrap();
        assert_eq!((f.severity, f.category, f.confidence), (Severity::High, Category::Correctness, Confidence::Reproduced));
        assert_eq!(f.primary(), Some(1), "the one in the diff");
        assert_eq!((f.locations[0].label(), f.locations[1].label()), ("src/order.ts:18-21".into(), "src/checkout.ts:41-45".into()));
        assert_eq!(Finding::parse(&serde_json::to_vec(&f).unwrap()).unwrap(), f);
        let short = with(|v| {
            for key in ["reproduce", "expected", "actual", "locations", "suggestion"] {
                v.as_object_mut().unwrap().remove(key);
            }
        });
        assert_eq!(short.unwrap().primary(), None);
    }

    #[test]
    fn each_mistake_is_named() {
        let cases: [(&str, serde_json::Value, &str); 21] = [
            ("/version", 2.into(), "has version 2; this NyX reads version 1"),
            ("/version", serde_json::Value::Null, "has no version"),
            ("/id", "two words".into(), "id has to be"),
            ("/id", "".into(), "id has to be"),
            ("/id", "--json".into(), "id \"--json\" starts with a dash"),
            ("/severity", "urgent".into(), "unknown variant `urgent`"),
            ("/category", "style".into(), "unknown variant `style`"),
            ("/confidence", 0.9.into(), "the finding is not valid"),
            ("/title", " ".into(), "title is empty"),
            ("/title", "a\nb".into(), "title has to be one line"),
            ("/title", "t".repeat(MAX_TITLE + 1).into(), "title has 201 bytes; at most 200"),
            ("/impact", "\u{1b}[2J".into(), "impact has a control character"),
            ("/evidence", "e".repeat(MAX_EVIDENCE + 1).into(), "evidence has 16385 bytes"),
            ("/reproduce", vec!["step"; MAX_STEPS + 1].into(), "reproduce has 21 steps"),
            ("/locations/0/path", "/etc/passwd".into(), "locations[0].path \"/etc/passwd\" is absolute"),
            ("/locations/0/path", "../other/a.rs".into(), "may not have a \".\" or \"..\""),
            ("/locations/0/path", "src//a.rs".into(), "not written as git writes it"),
            ("/locations/0/path", "a\0b".into(), "locations[0].path has a control character"),
            ("/locations/1/start", 0.into(), "locations[1].start is 0"),
            ("/locations/1/end", 40.into(), "locations[1] ends at line 40, before it starts at 41"),
            ("/locations/1/end", 9000.into(), "locations[1] has 8960 lines"),
        ];
        for (at, value, want) in cases {
            let err = with(|v| *v.pointer_mut(at).unwrap() = value.clone()).unwrap_err();
            assert!(err.contains(want), "{at} {value}: {err}");
        }
    }

    #[test]
    fn nothing_unknown_and_nothing_too_large_is_taken() {
        let err = with(|v| v["sugestion"] = "typo".into()).unwrap_err();
        assert!(err.contains("unknown field `sugestion`"), "{err}");
        let err = with(|v| v["locations"][0]["side"] = "new".into()).unwrap_err();
        assert!(err.contains("unknown field `side`"), "a file has no side: {err}");
        assert!(Finding::parse(b"{\"version\":1").unwrap_err().contains("the finding is not valid"));
        assert!(Finding::parse(&vec![b' '; MAX_DOCUMENT + 1]).unwrap_err().contains("at most 32768 are taken"));
        let many = with(|v| {
            let one = v["locations"][0].clone();
            v["locations"] = vec![one; MAX_LOCATIONS + 1].into();
        });
        assert!(many.unwrap_err().contains("11 locations"));
    }

    /// Also when it is no document that was read, but parts that each are fine.
    #[test]
    fn all_of_a_finding_is_no_longer_than_a_document() {
        let mut f = with(|_| {}).unwrap();
        (f.evidence, f.impact) = ("e".repeat(MAX_EVIDENCE), "i".repeat(MAX_TEXT));
        f.check().unwrap();
        (f.expected, f.actual) = (Some("\"".repeat(MAX_TEXT)), Some("a".repeat(MAX_TEXT)));
        let err = f.check().unwrap_err();
        assert!(err.contains("the finding has 3") && err.contains("at most 32768 are taken"), "{err}");
    }
}
