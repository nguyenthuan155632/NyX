//! What is pointed at, whatever it is in.

use unicode_segmentation::UnicodeSegmentation;

use super::diff;
use super::editor;
use super::payload::{self, clean, cleaned};
use super::terminal::Anchor;
use super::web;

/// The letter a target is called by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    A,
    B,
}

impl Slot {
    pub const ALL: [Slot; 2] = [Slot::A, Slot::B];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn letter(self) -> &'static str {
        match self {
            Slot::A => "A",
            Slot::B => "B",
        }
    }
}

/// Exactly what would be shared of a target (see `payload::quoted` for the
/// most there can be of it).
#[derive(Clone, PartialEq)]
pub struct Excerpt {
    pub text: String,
    /// There was more than is taken of one target.
    pub cut: bool,
    /// So many characters were in it that show nothing, and are left out.
    pub unseen: usize,
    /// Nothing of it is shared, and `text` is empty.
    pub withheld: Option<Withheld>,
}

/// How much it is and no more: what was picked is in no log.
impl std::fmt::Debug for Excerpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Excerpt({} bytes)", self.text.len())
    }
}

/// Why a source gives no text of what was picked. A source decides it before
/// it reads the text: what is withheld is never in an `Excerpt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Withheld {
    PrivatePage,
    Password,
    /// A value the page keeps out of sight.
    HiddenValue,
}

impl Withheld {
    pub fn says(self) -> &'static str {
        match self {
            Withheld::PrivatePage => "a private page",
            Withheld::Password => "a password field",
            Withheld::HiddenValue => "a hidden value",
        }
    }
}

impl Excerpt {
    pub fn new(text: &str, cut: bool) -> Self {
        let (text, unseen) = cleaned(text);
        Self { text, cut, unseen, withheld: None }
    }

    /// Of what a source gives no text of.
    pub fn withheld(why: Withheld) -> Self {
        Self { text: String::new(), cut: false, unseen: 0, withheld: Some(why) }
    }

    pub fn lines(&self) -> usize {
        self.text.lines().count()
    }
}

/// What a target is of, and what its adapter needs to find it again. Each
/// kind has an adapter that says what is under the pointer, takes it, looks
/// where it is now and lets go of it: the rules of one are in a module beside
/// this one (see `terminal`), and `app::pilot::sources` gives it what it looks
/// at.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Terminal(Anchor),
    Editor(editor::Anchor),
    Diff(diff::Anchor),
    Web(web::Anchor),
}

impl Source {
    /// What kind of place it is, in a word for the agent.
    pub fn kind(&self) -> &'static str {
        match self {
            Source::Terminal(_) => "terminal",
            Source::Editor(_) => "editor",
            Source::Diff(_) => "git diff",
            Source::Web(_) => "web",
        }
    }

    pub fn place(&self) -> Place {
        match self {
            Source::Terminal(anchor) => Place::Pane(anchor.pane),
            Source::Editor(anchor) => Place::Pane(anchor.pane),
            Source::Diff(_) => Place::Git,
            Source::Web(anchor) => Place::Pane(anchor.pane),
        }
    }

    /// Whether a target of it is called by where it is, a file and its lines or
    /// an element and its site, rather than by its first words.
    fn has_name(&self) -> bool {
        match self {
            Source::Terminal(_) => false,
            Source::Editor(_) | Source::Diff(_) | Source::Web(_) => true,
        }
    }

    /// Whether both are the same, picked twice before the first was there. A
    /// terminal is asked nothing: there it is seen at the pick.
    pub(super) fn is_same(&self, other: &Source) -> bool {
        match (self, other) {
            (Source::Editor(one), Source::Editor(other)) => one.is_same(other),
            (Source::Diff(one), Source::Diff(other)) => one.is_same(other),
            (Source::Web(one), Source::Web(other)) => one.is_same(other),
            _ => false,
        }
    }
}

/// What part of NyX the pointer is over, or a target is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Pane(u64),
    /// The diff in the Git panel of the window.
    Git,
}

impl Place {
    /// The pane it is, or is in. What it is about is gone with that.
    pub fn pane(self) -> Option<u64> {
        match self {
            Place::Pane(id) => Some(id),
            Place::Git => None,
        }
    }
}

/// Where a target is now, as the adapter of its source tells: in cells or in
/// pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Look<T> {
    /// In view, here.
    Shown(T),
    /// It is what it was, and out of view.
    Away,
    /// It is being drawn anew, and nobody sees it half done: it is as it was
    /// until that is over.
    Changing,
    /// Something else is in its place, or nothing. It does not come back.
    Gone,
}

/// What a target is called once the person took all its text out.
const EMPTY: &str = "text removed";

/// Something pinned. The excerpt is as it was when it was picked, whatever
/// becomes of the text in the pane, until the person changes it.
#[derive(Clone, PartialEq)]
pub struct Target {
    /// Its first words, or where it is (see `Source::has_name`).
    pub label: String,
    pub excerpt: Excerpt,
    pub source: Source,
    /// It is a line, which can be shared with the lines around it.
    pub(super) line: bool,
    /// While it is: what is shared of the line alone.
    pub(super) alone: Option<(Excerpt, Source)>,
    /// The person changed what is shared: what it was before, and its label.
    pub(super) picked: Option<(Excerpt, String)>,
}

/// Not what it is called either: that is its text, or a name from there.
impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Target({}, {} bytes)", self.source.kind(), self.excerpt.text.len())
    }
}

impl Target {
    pub fn place(&self) -> Place {
        self.source.place()
    }

    /// The terminal pane whose program it is from, when that is an agent.
    /// A page is from the one that drives it.
    pub fn origin(&self) -> Option<u64> {
        match &self.source {
            Source::Web(anchor) => anchor.driver(),
            source => source.place().pane(),
        }
    }

    /// Whether the lines around it are shared too; `None` when that is no
    /// question: also once its text was changed, which reading it anew would
    /// undo.
    pub fn around(&self) -> Option<bool> {
        self.line.then_some(self.alone.is_some()).filter(|_| !self.changed())
    }

    /// The person changed its text.
    pub fn changed(&self) -> bool {
        self.picked.is_some()
    }

    /// What the person can change of it: its text or, of a part of a page that has
    /// none to share, such as a field, what it is called.
    pub(super) fn said(&self) -> Option<&str> {
        let picked = self.picked.as_ref().map_or(&self.excerpt, |(excerpt, _)| excerpt);
        match &self.source {
            Source::Web(anchor) if picked.text.is_empty() && anchor.has_name() => Some(anchor.name()),
            _ => picked.withheld.is_none().then_some(&self.excerpt.text),
        }
    }

    /// The person made `text` of that.
    pub(super) fn say(&mut self, text: &str) {
        let picked = self.picked.as_ref().map_or(&self.excerpt, |(excerpt, _)| excerpt);
        match &mut self.source {
            Source::Web(anchor) if picked.text.is_empty() && anchor.has_name() => {
                let (excerpt, name) = self.picked.take().unwrap_or_else(|| (self.excerpt.clone(), self.label.clone()));
                self.label = anchor.call(text);
                self.picked = (self.label != name).then_some((excerpt, name));
            }
            _ => self.rewrite(text),
        }
    }

    /// `text` is shared of it from now on. The label goes with what it was
    /// made of: what was taken out is not in it either.
    pub fn rewrite(&mut self, text: &str) {
        if self.excerpt.withheld.is_some() {
            return;
        }
        let text = clean(text);
        let (excerpt, name) = self.picked.take().unwrap_or_else(|| (self.excerpt.clone(), self.label.clone()));
        if text == excerpt.text {
            (self.excerpt, self.label) = (excerpt, name);
            return;
        }
        self.label = if let Source::Web(anchor) = &self.source {
            anchor.relabel(&excerpt.text, &text)
        } else if self.source.has_name() {
            name.clone()
        } else if text.trim().is_empty() {
            EMPTY.into()
        } else if text.lines().any(|line| label(line) == name) {
            name.clone()
        } else {
            label(&text)
        };
        self.excerpt.text = text;
        self.picked = Some((excerpt, name));
    }

    /// It is called `label` from now on, also with the text that was picked.
    /// Whether that is another name.
    pub(super) fn rename(&mut self, label: String) -> bool {
        if let Some((_, name)) = &mut self.picked {
            name.clone_from(&label);
        }
        std::mem::replace(&mut self.label, label) != self.label
    }

    /// What it is called for the agent. The name of a file is all there, and
    /// as it is.
    pub fn head(&self) -> String {
        if self.source.has_name() { self.label.clone() } else { payload::short_line(&self.label, crate::status::MAX_TEXT) }
    }

    /// What its chip calls it: of a long path the end, which tells more, and of
    /// an element not its site.
    pub fn short(&self) -> String {
        if let Source::Web(anchor) = &self.source {
            return anchor.short(&self.label);
        }
        match self.label.rsplit_once('/').filter(|_| self.source.has_name() && self.label.graphemes(true).count() > LABEL) {
            Some((_, end)) => format!("…/{end}"),
            None => self.label.clone(),
        }
    }

    /// What was picked is shared again.
    pub fn restore(&mut self) {
        if let Some((excerpt, name)) = self.picked.take() {
            (self.excerpt, self.label) = (excerpt, name);
        }
        if let Source::Web(anchor) = &mut self.source {
            anchor.call_as_picked();
        }
    }
}

/// Longest a label gets, and what it keeps of the start and the end of a
/// longer line, in characters as seen.
const LABEL: usize = 40;
const HEAD: usize = 24;
const TAIL: usize = 13;

/// What to call `text`: its first line, in the middle of which words are left
/// out when it is long. What failed is said at the start of a line, and how
/// at its end.
pub fn label(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<&str> = line.graphemes(true).collect();
    if chars.len() <= LABEL {
        return line;
    }
    let (head, tail) = (&chars[..HEAD], &chars[chars.len() - TAIL..]);
    // Whole words, unless one is too long for that.
    let head = head.iter().rposition(|c| *c == " ").filter(|&i| i >= HEAD / 2).map_or(head, |i| &head[..i]);
    let tail = tail.iter().position(|c| *c == " ").filter(|&i| i <= TAIL / 2).map_or(tail, |i| &tail[i + 1..]);
    format!("{} … {}", head.concat().trim_end(), tail.concat().trim_start())
}
