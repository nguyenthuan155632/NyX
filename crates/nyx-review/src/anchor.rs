//! What ties a location to the code it is about: the text of its lines as the
//! reviewer saw them. Line numbers move when something above them changes, so
//! a location counts only while its lines still say the same. When they do
//! not, it is stale, and nothing is guessed: not the same number elsewhere,
//! nor the same text at another number.

use std::fmt;
use std::ops::Range;
use std::path::Path;

use nyx_git::{Diff, DiffLine, FileDiff};
use serde::{Deserialize, Serialize};

use crate::finding::{Location, Side};
use crate::limits::{self, MAX_ANCHOR};

/// The lines of a location as they were in what was reviewed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    /// The file before and after the change; both for a file that was only
    /// changed, two different ones for a renamed file. Neither for a location
    /// that is not in the diff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_path: Option<String>,
    /// The first of the lines, as many as [`MAX_ANCHOR`] takes: to show what
    /// the finding was about once the code is gone.
    pub text: String,
    /// The [`digest`] of all of them.
    pub digest: String,
}

/// A location after its lines were looked up in what was reviewed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Binding {
    Bound(Anchor),
    /// There are no such lines, and why.
    Unavailable { reason: String },
}

/// Where the lines of a location are in a [`Diff`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffPlace {
    /// Index in `Diff::files`.
    pub file: usize,
    /// Index in `FileDiff::hunks`.
    pub hunk: usize,
    /// Indices in `Hunk::lines`, from the first line to the last. Lines of
    /// the other side can lie between them.
    pub lines: Range<usize>,
    pub side: Side,
    pub start: u32,
    pub end: u32,
}

impl DiffPlace {
    /// Whether `line`, one of the hunk, is one of the location's own.
    pub fn has(&self, line: &DiffLine) -> bool {
        number(line, self.side).is_some_and(|n| (self.start..=self.end).contains(&n))
    }
}

/// Where a location was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Diff(DiffPlace),
    /// At its own lines of its file.
    File,
}

/// Where a location is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    Resolved(Place),
    /// Its lines say something else now, or are gone.
    Stale,
    /// It never was there, or cannot be looked up; and why.
    Unavailable(String),
}

impl Resolution {
    /// `resolved`, `stale` or `unavailable`.
    pub fn name(&self) -> &'static str {
        match self {
            Resolution::Resolved(_) => "resolved",
            Resolution::Stale => "stale",
            Resolution::Unavailable(_) => "unavailable",
        }
    }
}

/// Why lines are not in a diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missing {
    /// No file of that path on that side.
    File,
    /// The file, but not all of the lines in one hunk.
    Lines,
    /// The diff was cut off before it.
    Cut,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Missing::File => "the diff has no such file",
            Missing::Lines => "the diff does not show all of these lines in one piece",
            Missing::Cut => "the diff is too large to show it",
        })
    }
}

/// The number of `line` on `side`.
fn number(line: &DiffLine, side: Side) -> Option<u32> {
    match side {
        Side::Old => line.old_line,
        Side::New => line.new_line,
    }
}

/// The path of `file` on `side`; `None` when there is no file on it.
pub fn path_on(file: &FileDiff, side: Side) -> Option<&str> {
    let path = if side == Side::Old { &file.old_path } else { &file.new_path };
    path.as_deref().and_then(Path::to_str)
}

/// Which file of `diff` is `path` on `side`. A renamed file goes by either
/// name: it is one file, and the side says which of its two texts is meant.
/// One that has the name on that very side goes first, as another file may
/// have the old name by now.
pub fn file_of(diff: &Diff, path: &str, side: Side) -> Option<usize> {
    let named = |side: Side| diff.files.iter().position(|f| path_on(f, side) == Some(path));
    named(side).or_else(|| named(side.other()).filter(|&i| path_on(&diff.files[i], side).is_some()))
}

/// Lines `start` to `end` of `side` of the file `path` in `diff`, with their
/// texts. All of them have to be in one hunk.
pub fn find<'d>(diff: &'d Diff, path: &str, side: Side, (start, end): (u32, u32)) -> Result<(DiffPlace, Vec<&'d str>), Missing> {
    let gone = |cut: bool, otherwise: Missing| if cut { Missing::Cut } else { otherwise };
    let file = file_of(diff, path, side).ok_or_else(|| gone(diff.truncated, Missing::File))?;
    for (h, hunk) in diff.files[file].hunks.iter().enumerate() {
        let of = |i: usize| number(&hunk.lines[i], side).filter(|n| (start..=end).contains(n)).map(|_| i);
        let at: Vec<usize> = (0..hunk.lines.len()).filter_map(of).collect();
        let (Some(&first), Some(&last)) = (at.first(), at.last()) else { continue };
        // A hunk has every line of either side between its first and its
        // last, so counting them is enough.
        if at.len() as u64 != u64::from(end - start) + 1 {
            break;
        }
        let texts = at.iter().map(|&i| hunk.lines[i].text.as_str()).collect();
        return Ok((DiffPlace { file, hunk: h, lines: first..last + 1, side, start, end }, texts));
    }
    Err(gone(diff.files[file].truncated, Missing::Lines))
}

/// Lines `start` to `end` of a file's `content`; `None` when it has fewer.
pub fn lines_of(content: &str, (start, end): (u32, u32)) -> Option<Vec<&str>> {
    let content = content.strip_suffix('\n').unwrap_or(content);
    let lines: Vec<&str> = content.split('\n').skip(start as usize - 1).take((end - start) as usize + 1).collect();
    (lines.len() as u64 == u64::from(end - start) + 1).then_some(lines)
}

impl Anchor {
    /// The anchor of `lines`, of the file `paths` (before and after).
    pub fn new(paths: (Option<String>, Option<String>), lines: &[&str]) -> Anchor {
        let mut text = String::new();
        let mut room = MAX_ANCHOR;
        for (i, line) in lines.iter().enumerate() {
            let line = printable(line);
            // As JSON writes it, which is what a message has to hold.
            let size = serde_json::to_string(&line).map_or(usize::MAX, |s| s.len());
            if size > room {
                break;
            }
            room -= size;
            if i > 0 {
                text.push('\n');
            }
            text.push_str(&line);
        }
        Anchor { old_path: paths.0, new_path: paths.1, text, digest: digest(lines) }
    }

    /// The name the file had on `side` of what was reviewed.
    pub fn path_on(&self, side: Side) -> Option<&str> {
        if side == Side::Old { self.old_path.as_deref() } else { self.new_path.as_deref() }
    }

    /// Whether `lines` say what this was made from.
    pub fn matches(&self, lines: &[&str]) -> bool {
        digest(lines) == self.digest
    }

    /// Whether this can be an anchor of `location`.
    pub fn check(&self, location: &Location) -> Result<(), String> {
        for path in [&self.old_path, &self.new_path].into_iter().flatten() {
            limits::path("anchor.path", path)?;
        }
        // The file has to be on the side, by whichever name it is called.
        let (old, new) = (self.old_path.as_deref(), self.new_path.as_deref());
        let named = old == Some(location.path()) || new == Some(location.path());
        let fits = match location.side() {
            Some(Side::Old) => old.is_some() && named,
            Some(Side::New) => new.is_some() && named,
            None => old.is_none() && new.is_none(),
        };
        if !fits {
            return Err(format!("the anchor is not of {}", location.path()));
        }
        limits::text("anchor.text", &self.text, MAX_ANCHOR, false)?;
        if self.digest.len() != 16 || !self.digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err("anchor.digest is not one".into());
        }
        let (start, end) = location.range();
        if self.text.split('\n').count() as u64 > u64::from(end - start) + 1 {
            return Err("the anchor has more lines than the location".into());
        }
        Ok(())
    }

    /// Where `location` is in `diff` now: nowhere else than at its own lines,
    /// and only when they still say the same.
    pub fn in_diff(&self, location: &Location, diff: &Diff) -> Resolution {
        let Some(side) = location.side() else { return Resolution::Unavailable("it is not in the diff".into()) };
        match find(diff, location.path(), side, location.range()) {
            Ok((place, lines)) if self.matches(&lines) => Resolution::Resolved(Place::Diff(place)),
            Ok(_) | Err(Missing::File | Missing::Lines) => Resolution::Stale,
            Err(cut @ Missing::Cut) => Resolution::Unavailable(cut.to_string()),
        }
    }

    /// Where `location` is in its file now, whose `content` this is.
    pub fn in_file(&self, location: &Location, content: Option<&str>) -> Resolution {
        match content.and_then(|c| lines_of(c, location.range())) {
            Some(lines) if self.matches(&lines) => Resolution::Resolved(Place::File),
            _ => Resolution::Stale,
        }
    }
}

/// `line` with nothing in it that would drive a terminal; code can hold such.
fn printable(line: &str) -> String {
    shown(line).collect()
}

fn shown(line: &str) -> impl Iterator<Item = char> {
    line.trim_end_matches('\r').chars().map(|c| if c.is_control() && c != '\t' { '\u{fffd}' } else { c })
}

/// Whether `line` is kept as `text` in an anchor.
pub(crate) fn kept_as(line: &str, text: &str) -> bool {
    shown(line).eq(text.chars())
}

/// A number that stands for `lines`, in hexadecimal: 64-bit FNV-1a over them,
/// the same on every machine and in every version. A carriage return at the
/// end of a line is left out, as git may add or drop it on checkout. It tells
/// changed code from unchanged code, not a forged one from a true one.
pub fn digest(lines: &[&str]) -> String {
    let mut hash = Fnv::default();
    for line in lines {
        hash.add(line.trim_end_matches('\r').as_bytes());
        hash.add(b"\n");
    }
    hash.hex()
}

/// [`digest`] of a whole diff: whether the same is changed in the same way.
pub fn fingerprint(diff: &Diff) -> String {
    let mut hash = Fnv::default();
    for file in &diff.files {
        hash.add(format!("{} {:?} {:?} {}\n", file.status.letter(), file.old_path, file.new_path, file.binary).as_bytes());
        for line in file.hunks.iter().flat_map(|h| &h.lines) {
            hash.add(format!("{:?} {:?} ", line.old_line, line.new_line).as_bytes());
            hash.add(line.text.as_bytes());
            hash.add(b"\n");
        }
    }
    hash.hex()
}

struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    fn add(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    fn hex(self) -> String {
        format!("{:016x}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_git::{DiffLimits, parse_diff};

    const DIFF: &str = "diff --git a/src/pay.rs b/src/pay.rs
--- a/src/pay.rs
+++ b/src/pay.rs
@@ -10,5 +10,6 @@ fn pay() {
     start();
-    once();
-    done();
+    twice();
+    wait();
+    done();
     end();
 }
@@ -40,3 +41,3 @@ fn refund() {
     start();
-    twice();
+    once();
     end();
diff --git a/src/old.rs b/src/new.rs
similarity index 90%
rename from src/old.rs
rename to src/new.rs
--- a/src/old.rs
+++ b/src/new.rs
@@ -1,2 +1,2 @@
-a
+b
 c
";

    fn diff(text: &str) -> Diff {
        parse_diff(text.as_bytes(), DiffLimits::default())
    }

    fn at(path: &str, side: Side, start: u32, end: u32) -> Location {
        Location::Diff { path: path.into(), side, start, end }
    }

    fn bind(d: &Diff, l: &Location) -> Anchor {
        let (place, lines) = find(d, l.path(), l.side().unwrap(), l.range()).unwrap();
        let file = &d.files[place.file];
        let path = |p: &Option<std::path::PathBuf>| p.as_ref().map(|p| p.display().to_string());
        let a = Anchor::new((path(&file.old_path), path(&file.new_path)), &lines);
        a.check(l).unwrap();
        a
    }

    fn place(r: Resolution) -> DiffPlace {
        match r {
            Resolution::Resolved(Place::Diff(p)) => p,
            r => panic!("{r:?}"),
        }
    }

    #[test]
    fn lines_are_found_on_their_side() {
        let d = diff(DIFF);
        // Added lines 11 to 13, which removed ones come before.
        let l = at("src/pay.rs", Side::New, 11, 13);
        let p = place(bind(&d, &l).in_diff(&l, &d));
        assert_eq!((p.file, p.hunk, p.lines.clone()), (0, 0, 3..6));
        assert_eq!(bind(&d, &l).text, "    twice();\n    wait();\n    done();");
        // The same numbers on the old side are other lines.
        let l = at("src/pay.rs", Side::Old, 11, 13);
        let p = place(bind(&d, &l).in_diff(&l, &d));
        assert_eq!(p.lines, 1..7, "from the first removed one to the line that stayed");
        let own: Vec<bool> = d.files[0].hunks[0].lines[p.lines.clone()].iter().map(|line| p.has(line)).collect();
        assert_eq!(own, [true, true, false, false, false, true]);
        // `twice();` is there twice; each is found only at its own place.
        let (a, b) = (at("src/pay.rs", Side::New, 11, 11), at("src/pay.rs", Side::Old, 41, 41));
        assert_eq!(bind(&d, &a).digest, bind(&d, &b).digest);
        assert_eq!((place(bind(&d, &a).in_diff(&a, &d)).hunk, place(bind(&d, &b).in_diff(&b, &d)).hunk), (0, 1));
    }

    #[test]
    fn a_renamed_file_goes_by_either_name_and_the_side_says_which_text() {
        let d = diff(DIFF);
        for path in ["src/old.rs", "src/new.rs"] {
            for (side, text) in [(Side::Old, "a"), (Side::New, "b")] {
                let l = at(path, side, 1, 1);
                let anchor = bind(&d, &l);
                assert_eq!((anchor.text.as_str(), anchor.path_on(Side::Old), anchor.path_on(Side::New)), (text, Some("src/old.rs"), Some("src/new.rs")));
                assert_eq!(place(anchor.in_diff(&l, &d)).file, 1);
            }
        }
        // Another file that has the old name by now is that file.
        let again = format!("{DIFF}diff --git a/src/old.rs b/src/old.rs\nnew file mode 100644\n--- /dev/null\n+++ b/src/old.rs\n@@ -0,0 +1 @@\n+other\n");
        let d = diff(&again);
        assert_eq!((file_of(&d, "src/old.rs", Side::New), file_of(&d, "src/old.rs", Side::Old)), (Some(2), Some(1)));
        // A file that was only added has no lines on the old side.
        let added = diff(&again[again.find("diff --git a/src/old.rs b/src/old.rs").unwrap()..]);
        assert_eq!(find(&added, "src/old.rs", Side::Old, (1, 1)).unwrap_err(), Missing::File);
    }

    #[test]
    fn lines_the_diff_does_not_show_are_missing() {
        let d = diff(DIFF);
        for range in [(1, 3), (14, 16), (14, 42), (90, 91)] {
            assert_eq!(find(&d, "src/pay.rs", Side::New, range).unwrap_err(), Missing::Lines, "{range:?}");
        }
        let cut = parse_diff(DIFF.as_bytes(), DiffLimits { max_lines: 9, ..DiffLimits::default() });
        assert_eq!(find(&cut, "src/pay.rs", Side::New, (41, 43)).unwrap_err(), Missing::Cut);
        let l = at("src/pay.rs", Side::New, 42, 42);
        assert!(matches!(bind(&d, &l).in_diff(&l, &cut), Resolution::Unavailable(why) if why.contains("too large")));
    }

    #[test]
    fn code_that_moved_or_changed_is_stale_and_nothing_else() {
        let d = diff(DIFF);
        let l = at("src/pay.rs", Side::New, 11, 11);
        let anchor = bind(&d, &l);
        assert_eq!(anchor.text, "    twice();");
        // A line above moved it down by one: its number has other text now,
        // and the text has another number.
        let moved = diff(&DIFF.replace("+    twice();\n", "+    first();\n+    twice();\n").replace("+10,6", "+10,7"));
        assert_eq!(anchor.in_diff(&l, &moved), Resolution::Stale);
        // Changed, no longer in the diff, and the whole file reverted.
        assert_eq!(anchor.in_diff(&l, &diff(&DIFF.replace("+    twice();", "+    twice(1);"))), Resolution::Stale);
        assert_eq!(anchor.in_diff(&l, &diff("")), Resolution::Stale);
        // Only a line outside of it changed: it is still there.
        assert_eq!(place(anchor.in_diff(&l, &diff(&DIFF.replace("+    wait();", "+    sleep();")))).lines, 3..4);
        // A carriage return is no change.
        assert_eq!(place(anchor.in_diff(&l, &diff(&DIFF.replace("+    twice();", "+    twice();\r")))).lines, 3..4);
    }

    #[test]
    fn a_file_is_matched_at_its_own_lines() {
        let l = Location::File { path: "a.rs".into(), start: 2, end: 3 };
        let anchor = Anchor::new((None, None), &lines_of("one\ntwo\nthree\n", l.range()).unwrap());
        anchor.check(&l).unwrap();
        assert_eq!(anchor.in_file(&l, Some("1\ntwo\nthree\nfour")), Resolution::Resolved(Place::File));
        for other in [Some("zero\none\ntwo\nthree\n"), Some("one\ntwo\n"), Some(""), None] {
            assert_eq!(anchor.in_file(&l, other), Resolution::Stale, "{other:?}");
        }
        assert_eq!(lines_of("one\ntwo\n", (2, 3)), None, "the new line at the end starts no line");
    }

    #[test]
    fn a_long_range_keeps_its_first_lines_and_a_digest_of_all() {
        let lines: Vec<String> = (0..400).map(|i| format!("let \"a{i}\" = {i};\u{7}")).collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let a = Anchor::new((None, None), &lines);
        assert!(serde_json::to_string(&a.text).unwrap().len() <= MAX_ANCHOR + 2, "{}", a.text.len());
        assert!(a.text.starts_with("let \"a0\" = 0;\u{fffd}\nlet \"a1\""));
        a.check(&Location::File { path: "a".into(), start: 1, end: 400 }).unwrap();
        let mut other = lines.clone();
        assert!(a.matches(&other));
        other[399] = "changed";
        assert!(!a.matches(&other), "past what is kept");
    }

    #[test]
    fn an_anchor_of_something_else_is_refused() {
        let d = diff(DIFF);
        let l = at("src/pay.rs", Side::New, 11, 11);
        let good = bind(&d, &l);
        let bad = |change: &dyn Fn(&mut Anchor)| {
            let mut a = good.clone();
            change(&mut a);
            a.check(&l).unwrap_err()
        };
        assert!(bad(&|a| (a.old_path, a.new_path) = (Some("src/a.rs".into()), Some("src/b.rs".into()))).contains("not of src/pay.rs"));
        assert!(bad(&|a| a.new_path = None).contains("not of src/pay.rs"));
        assert!(bad(&|a| a.old_path = Some("/etc/passwd".into())).contains("absolute"));
        assert!(bad(&|a| a.text = "one\ntwo".into()).contains("more lines"));
        assert!(bad(&|a| a.digest = "zz".into()).contains("digest"));
        assert!(good.check(&Location::File { path: "src/pay.rs".into(), start: 11, end: 11 }).is_err());
    }
}
