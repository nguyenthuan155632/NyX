//! What ties a location to the code it is about: the text of its lines as the
//! reviewer saw them. Line numbers move when something above them changes, so
//! a location counts only while its lines still say the same. When they do
//! not, it is stale, and nothing is guessed: not the same number elsewhere,
//! nor the same text at another number. Of two equal lines one can take the
//! place of the other, so the line on each side of it is known too.

use std::fmt;
use std::ops::Range;
use std::path::Path;

use nyx_git::{Diff, DiffLine, FileDiff};
use serde::{Deserialize, Serialize};

use crate::finding::{Location, Side};
use crate::limits::{self, MAX_ANCHOR};
use crate::lines::Lines;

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
    /// the finding was about once the code is gone. When it does not even take
    /// the first one, the beginning of that and [`CUT`].
    pub text: String,
    /// The [`digest`] of all of them.
    pub digest: String,
    /// The digest of the line before them, and of the one after: what tells
    /// them from the same text elsewhere. None when there is no such line, or
    /// the diff did not show it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

/// Stands for the rest of a line that is too long to keep.
const CUT: char = '…';
/// What git's bytes become where they are not UTF-8.
const NOT_TEXT: char = '\u{fffd}';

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

/// The lines of the hunk right before and right after `place`, on its side.
pub(crate) fn beside<'d>(diff: &'d Diff, place: &DiffPlace) -> (Option<&'d str>, Option<&'d str>) {
    let lines = &diff.files[place.file].hunks[place.hunk].lines;
    let on_side = |line: &&DiffLine| number(line, place.side).is_some();
    let before = lines[..place.lines.start].iter().rev().find(on_side);
    let after = lines[place.lines.end..].iter().find(on_side);
    (before.map(|l| l.text.as_str()), after.map(|l| l.text.as_str()))
}

/// Lines `start` to `end` of a file's `content`; `None` when it has fewer. A
/// file with nothing in it has none.
pub fn lines_of(content: &str, (start, end): (u32, u32)) -> Option<Vec<&str>> {
    if content.is_empty() {
        return None;
    }
    let content = content.strip_suffix('\n').unwrap_or(content);
    let lines: Vec<&str> = content.split('\n').skip(start as usize - 1).take((end - start) as usize + 1).collect();
    (lines.len() as u64 == u64::from(end - start) + 1).then_some(lines)
}

/// Whether every one of `lines` was UTF-8. Of one that was not, nothing tells
/// what it said, so it is never taken for another.
pub(crate) fn is_text(lines: &[&str]) -> bool {
    !lines.iter().any(|l| l.contains(NOT_TEXT))
}

impl Anchor {
    /// The anchor of `lines`, of the file `paths` (before and after).
    pub fn new(paths: (Option<String>, Option<String>), lines: &[&str]) -> Anchor {
        let mut text = String::new();
        let mut room = MAX_ANCHOR;
        for (i, line) in lines.iter().enumerate() {
            let size = size(shown(line));
            if size > room {
                if i == 0 {
                    text = beginning(line);
                }
                break;
            }
            room -= size;
            if i > 0 {
                text.push('\n');
            }
            text.extend(shown(line));
        }
        Anchor { old_path: paths.0, new_path: paths.1, text, digest: digest(lines), before: None, after: None }
    }

    /// With the lines right before and after it, as far as they are known.
    pub(crate) fn between(self, (before, after): (Option<&str>, Option<&str>)) -> Anchor {
        Anchor { before: digest_of(before), after: digest_of(after), ..self }
    }

    /// The name the file had on `side` of what was reviewed.
    pub fn path_on(&self, side: Side) -> Option<&str> {
        if side == Side::Old { self.old_path.as_deref() } else { self.new_path.as_deref() }
    }

    /// Whether `text` has the first line only, and not all of that.
    pub(crate) fn is_cut(&self) -> bool {
        // A character takes 4 bytes at most, so there was no room for another.
        self.text.ends_with(CUT) && !self.text.contains('\n') && size(self.text.chars()) + 4 > MAX_ANCHOR
    }

    /// The lines that are kept.
    pub(crate) fn kept(&self) -> Vec<&str> {
        self.text.split('\n').collect()
    }

    /// Whether `line` is the one that is kept as `kept`.
    pub(crate) fn keeps(&self, kept: &str, line: &str) -> bool {
        let start = kept.strip_suffix(CUT).filter(|_| self.is_cut());
        shown(line).eq(kept.chars()) || start.is_some_and(|start| shown(line).take(start.chars().count()).eq(start.chars()))
    }

    /// Whether `lines` say what this was made from: what is kept of it, and
    /// all that the digest is of.
    pub fn matches(&self, lines: &[&str]) -> bool {
        let kept = self.kept();
        kept.len() <= lines.len() && kept.iter().zip(lines).all(|(kept, line)| self.keeps(kept, line)) && is_text(lines) && digest(lines) == self.digest
    }

    /// Whether a line beside it, which was known then and is now, says
    /// something else.
    pub(crate) fn moved_from(&self, (before, after): (Option<&str>, Option<&str>)) -> bool {
        let other = |then: &Option<String>, now| matches!((then, digest_of(now)), (Some(then), Some(now)) if *then != now);
        other(&self.before, before) || other(&self.after, after)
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
        for (name, digest) in [("digest", Some(&self.digest)), ("before", self.before.as_ref()), ("after", self.after.as_ref())] {
            if digest.is_some_and(|d| d.len() != 16 || !d.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))) {
                return Err(format!("anchor.{name} is not a digest"));
            }
        }
        let (start, end) = location.range();
        let (kept, count) = (self.kept(), u64::from(end - start) + 1);
        if kept.len() as u64 > count {
            return Err("the anchor has more lines than the location".into());
        }
        // Text that is shown for the lines has to be what they are looked for
        // by. Of one that is cut, or had a character that is not shown, only
        // a look at the code tells.
        if kept.len() as u64 == count && !self.is_cut() && is_text(&kept) && digest(&kept) != self.digest {
            return Err("the text of the anchor is not what its digest is of".into());
        }
        Ok(())
    }

    /// The name to look for the file of `location` by: the one it had on that
    /// side when it was reviewed. The other name of a renamed file can be the
    /// one of another file by now.
    pub(crate) fn name<'a>(&'a self, location: &'a Location, diff: &Diff) -> &'a str {
        let own = location.side().and_then(|side| self.path_on(side).filter(|name| file_of(diff, name, side).is_some()));
        own.unwrap_or(location.path())
    }

    /// Where `location` is in the file `path` of `diff` now: nowhere else than
    /// at its own lines, and only when they still say the same.
    pub(crate) fn in_diff(&self, path: &str, location: &Location, diff: &Diff) -> Resolution {
        let Some(side) = location.side() else { return Resolution::Unavailable("it is not in the diff".into()) };
        match find(diff, path, side, location.range()) {
            Ok((place, lines)) if self.matches(&lines) => Resolution::Resolved(Place::Diff(place)),
            Ok(_) | Err(Missing::File | Missing::Lines) => Resolution::Stale,
            Err(cut @ Missing::Cut) => Resolution::Unavailable(cut.to_string()),
        }
    }

    /// Where `location` is in its file now, which has these `lines`.
    pub(crate) fn in_file(&self, location: &Location, lines: Option<&Lines>) -> Resolution {
        match lines.and_then(|l| l.range(location.range())) {
            Some(lines) if self.matches(&lines) => Resolution::Resolved(Place::File),
            _ => Resolution::Stale,
        }
    }
}

/// `line` with nothing in it that would drive a terminal; code can hold such.
fn shown(line: &str) -> impl Iterator<Item = char> {
    line.trim_end_matches('\r').chars().map(|c| if c.is_control() && c != '\t' { NOT_TEXT } else { c })
}

/// How many bytes a line takes as JSON writes it, which is what a message has
/// to hold.
fn size(line: impl Iterator<Item = char>) -> usize {
    2 + line.map(|c| if matches!(c, '"' | '\\' | '\t' | '\n') { 2 } else { c.len_utf8() }).sum::<usize>()
}

/// As much of `line` as an anchor takes, and [`CUT`].
fn beginning(line: &str) -> String {
    let mut text = String::new();
    let mut room = MAX_ANCHOR - size(std::iter::once(CUT));
    for c in shown(line) {
        let size = size(std::iter::once(c)) - size(std::iter::empty());
        if size > room {
            break;
        }
        room -= size;
        text.push(c);
    }
    text.push(CUT);
    text
}

/// The [`digest`] of one line, when there is one and it was UTF-8.
fn digest_of(line: Option<&str>) -> Option<String> {
    line.filter(|l| is_text(&[l])).map(|l| digest(&[l]))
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

    impl Anchor {
        fn now(&self, l: &Location, d: &Diff) -> Resolution {
            self.in_diff(self.name(l, d), l, d)
        }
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
        let p = place(bind(&d, &l).now(&l, &d));
        assert_eq!((p.file, p.hunk, p.lines.clone()), (0, 0, 3..6));
        assert_eq!(bind(&d, &l).text, "    twice();\n    wait();\n    done();");
        // The same numbers on the old side are other lines.
        let l = at("src/pay.rs", Side::Old, 11, 13);
        let p = place(bind(&d, &l).now(&l, &d));
        assert_eq!(p.lines, 1..7, "from the first removed one to the line that stayed");
        let own: Vec<bool> = d.files[0].hunks[0].lines[p.lines.clone()].iter().map(|line| p.has(line)).collect();
        assert_eq!(own, [true, true, false, false, false, true]);
        // `twice();` is there twice; each is found only at its own place.
        let (a, b) = (at("src/pay.rs", Side::New, 11, 11), at("src/pay.rs", Side::Old, 41, 41));
        assert_eq!(bind(&d, &a).digest, bind(&d, &b).digest);
        assert_eq!((place(bind(&d, &a).now(&a, &d)).hunk, place(bind(&d, &b).now(&b, &d)).hunk), (0, 1));
    }

    #[test]
    fn a_renamed_file_goes_by_either_name_and_the_side_says_which_text() {
        let d = diff(DIFF);
        for path in ["src/old.rs", "src/new.rs"] {
            for (side, text) in [(Side::Old, "a"), (Side::New, "b")] {
                let l = at(path, side, 1, 1);
                let anchor = bind(&d, &l);
                assert_eq!((anchor.text.as_str(), anchor.path_on(Side::Old), anchor.path_on(Side::New)), (text, Some("src/old.rs"), Some("src/new.rs")));
                assert_eq!(place(anchor.now(&l, &d)).file, 1);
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
        assert!(matches!(bind(&d, &l).now(&l, &cut), Resolution::Unavailable(why) if why.contains("too large")));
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
        assert_eq!(anchor.now(&l, &moved), Resolution::Stale);
        // Changed, no longer in the diff, and the whole file reverted.
        assert_eq!(anchor.now(&l, &diff(&DIFF.replace("+    twice();", "+    twice(1);"))), Resolution::Stale);
        assert_eq!(anchor.now(&l, &diff("")), Resolution::Stale);
        // Only a line outside of it changed: it is still there.
        assert_eq!(place(anchor.now(&l, &diff(&DIFF.replace("+    wait();", "+    sleep();")))).lines, 3..4);
        // A carriage return is no change.
        assert_eq!(place(anchor.now(&l, &diff(&DIFF.replace("+    twice();", "+    twice();\r")))).lines, 3..4);
    }

    #[test]
    fn a_file_is_matched_at_its_own_lines() {
        let l = Location::File { path: "a.rs".into(), start: 2, end: 3 };
        let anchor = Anchor::new((None, None), &lines_of("one\ntwo\nthree\n", l.range()).unwrap());
        anchor.check(&l).unwrap();
        let now = |content: Option<&str>| anchor.in_file(&l, content.map(|c| Lines::new(c.into())).as_ref());
        assert_eq!(now(Some("1\ntwo\nthree\nfour")), Resolution::Resolved(Place::File));
        for other in [Some("zero\none\ntwo\nthree\n"), Some("one\ntwo\n"), Some(""), None] {
            assert_eq!(now(other), Resolution::Stale, "{other:?}");
        }
        assert_eq!(lines_of("one\ntwo\n", (2, 3)), None, "the new line at the end starts no line");
        assert_eq!((lines_of("", (1, 1)), lines_of("\n", (1, 1))), (None, Some(vec![""])), "nothing is no line, an empty one is");
    }

    /// Text that is not UTF-8 is read as the same character whatever it was.
    #[test]
    fn bytes_that_are_no_text_match_nothing() {
        let read = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        let (was, now) = (read(b"caf\xe9();"), read(b"caf\xe8();"));
        assert_eq!(was, now);
        let anchor = Anchor::new((None, None), &[&was]);
        assert!(!anchor.matches(&[&now]) && !anchor.matches(&[&was]));
        assert!(!anchor.clone().between((Some(&was), Some("done();"))).moved_from((Some("other();"), Some("done();"))), "nor do they differ");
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

    /// The first line alone is longer than all that is kept.
    #[test]
    fn a_very_long_line_keeps_its_beginning() {
        for line in ["x\t\"é語\"".repeat(900), "x".repeat(MAX_ANCHOR - 1), "語".repeat(700)] {
            let a = Anchor::new((None, None), &[&line, "second();"]);
            assert!(a.text.ends_with('…') && line.starts_with(a.text.trim_end_matches('…')), "{}", a.text);
            assert!((MAX_ANCHOR - 4..=MAX_ANCHOR).contains(&serde_json::to_string(&a.text).unwrap().len()), "{}", a.text.len());
            let l = Location::File { path: "a".into(), start: 1, end: 2 };
            a.check(&l).unwrap();
            Anchor::new((None, None), &[&line]).check(&Location::File { path: "a".into(), start: 1, end: 1 }).unwrap();
            assert!(a.matches(&[&line, "second();"]));
            assert!(!a.matches(&[&format!("{line}y"), "second();"]) && !a.matches(&[&format!("y{line}"), "second();"]));
        }
        let whole = "x".repeat(MAX_ANCHOR - 2);
        assert_eq!(Anchor::new((None, None), &[&whole]).text, whole);
    }

    /// What is shown as reviewed is what is looked for, also of a file or a
    /// message that somebody made up.
    #[test]
    fn text_that_the_digest_is_not_of_is_refused_and_found_nowhere() {
        let (d, l) = (diff(DIFF), at("src/pay.rs", Side::New, 11, 11));
        let forged = Anchor { text: "    safe();".into(), ..bind(&d, &l) };
        assert_eq!(forged.check(&l).unwrap_err(), "the text of the anchor is not what its digest is of");
        assert_eq!(forged.now(&l, &d), Resolution::Stale);
        // Where not all of the text is there, the digest cannot be made again:
        // it is only found where the text is, too.
        let l = at("src/pay.rs", Side::New, 11, 13);
        for text in ["    safe();", "    safe();…", "    safe();\n    wait();\n    d\u{fffd}ne();"] {
            let forged = Anchor { text: text.into(), ..bind(&d, &l) };
            assert_eq!((forged.check(&l), forged.now(&l, &d)), (Ok(()), Resolution::Stale), "{text}");
        }
        let held = Anchor { text: "    twice();".into(), ..bind(&d, &l) };
        assert!(held.check(&l).is_ok() && matches!(held.now(&l, &d), Resolution::Resolved(_)));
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
        assert!(bad(&|a| a.before = Some("zz".into())).contains("anchor.before is not a digest"));
        assert!(good.check(&Location::File { path: "src/pay.rs".into(), start: 11, end: 11 }).is_err());
    }
}
