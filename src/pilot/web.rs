//! Pointing at the elements of a web page. The script in the page finds them,
//! and says where they are from then on (see `pagescript::pilot`): `Sees` is
//! what is known of one page. An element is known by the document it is in and
//! its number there, never by its words or its place, so that another one like
//! it is not taken for it.

use std::time::{Duration, Instant};

use unicode_segmentation::UnicodeSegmentation;

use super::asked;
use super::payload;
use super::target::{self, Excerpt, Source, Target, Withheld};
use super::{Picked, Pilot};
use crate::pagescript::pilot::{self as page, Barrier, Kept, Over, Part, Seen};

/// Why nothing was picked in a page.
pub const LEFT: &str = "The page went on to another one: point at it again";
pub const MUTE: &str = "The page did not answer: point at it again";
/// What is there cannot be told, and something else on the page can be.
const CHOSEN: &str = "NyX cannot tell what is there: click the text you selected to point at that";

fn says(barrier: Barrier) -> &'static str {
    match barrier {
        Barrier::Frame => "This part of the page is from another site, and NyX cannot look into it",
        Barrier::Canvas => "This is a drawing: NyX cannot tell what is in it",
        Barrier::Pdf => "This page is a PDF: NyX cannot tell what is in it",
        Barrier::Picture => "This page is a picture or a film: NyX cannot tell what is in it",
        Barrier::Plugin => "This is drawn by something in the page that NyX cannot look into",
        Barrier::Closed => "The page keeps the inside of this closed: NyX cannot tell what is in it",
    }
}

/// How long the page may take to say what is under the pointer before it is
/// asked anew.
const SLOW: Duration = Duration::from_secs(1);
/// Most of a name, and of a value of a style, in characters.
const NAME: usize = 80;
const VALUE: usize = 80;
const STYLES: usize = 12;
/// Documents that were left: what they still tell is not of the page any more.
const PAST: usize = 16;

/// Something in a page that was picked.
#[derive(Clone, PartialEq)]
pub struct Anchor {
    pub pane: u64,
    /// Which of the documents of that pane it is in, as NyX counts them, and
    /// as the script calls it.
    document: u64,
    doc: String,
    /// Its number there.
    pin: u64,
    /// The terminal whose agent drives the page now.
    driver: Option<u64>,
    /// What it is, and what it is called. Nothing for a private page.
    what: Option<(String, String)>,
    /// What the person calls it instead; empty when they took the name out.
    called: Option<String>,
    /// The site it is from.
    origin: String,
    /// How it looks: for telling it from another one.
    pub styles: Vec<(String, String)>,
}

/// Neither what it is nor of which site: that is in no log.
impl std::fmt::Debug for Anchor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Anchor(pane {}, {} styles)", self.pane, self.styles.len())
    }
}

/// What is asked of the page for a pick.
#[derive(Debug, PartialEq)]
pub struct Question {
    pub pane: u64,
    /// The document that was there.
    document: u64,
    /// The point of the view, from 0 to 1.
    at: (f32, f32),
    private: bool,
}

/// A web pane, for Pilot.
#[derive(Clone, Copy, Debug)]
pub struct Page<'a> {
    pub pane: u64,
    /// See `browsing::Page::document`.
    pub document: u64,
    pub private: bool,
    pub driver: Option<u64>,
    pub sees: &'a Sees,
}

/// What is known of the page in one pane.
#[derive(Debug, Default)]
pub struct Sees {
    document: u64,
    now: Option<Seen>,
    /// The names of documents that were left.
    past: Vec<String>,
    /// Where the pointer is, where the page was told that it is, and since
    /// when that is not answered.
    aim: Option<(f32, f32)>,
    told: Option<(f32, f32)>,
    asked: Option<Instant>,
    /// What the page was told last to keep.
    kept: Option<(Vec<u64>, u64)>,
    /// It was told that it does not show, so that it follows nothing, and what
    /// is known of it is from before that.
    rests: bool,
    old: bool,
    /// Where the page shows, in pixels of the window, while it does.
    pub area: Option<crate::scene::Rect>,
}

impl Sees {
    /// Another document is there. What was known is of the one before.
    fn turn(&mut self, document: u64) {
        if self.document == document {
            return;
        }
        self.document = document;
        self.past.extend(self.now.take().map(|seen| seen.doc));
        let over = self.past.len().saturating_sub(PAST);
        self.past.drain(..over);
        (self.told, self.asked, self.kept) = (None, None, None);
        (self.rests, self.old) = (false, false);
    }

    /// The script in document `document` told this. Whether anything is
    /// elsewhere now; what comes late or from a page that was left is dropped.
    pub fn hear(&mut self, document: u64, seen: Seen) -> bool {
        self.turn(document);
        let late = self.now.as_ref().is_some_and(|now| now.doc == seen.doc && now.seq >= seen.seq);
        if late || self.past.contains(&seen.doc) {
            return false;
        }
        let same = self.now.as_ref().is_some_and(|now| (&now.doc, &now.over, &now.pins) == (&seen.doc, &seen.over, &seen.pins));
        self.now = Some(seen);
        let old = !self.rests && std::mem::take(&mut self.old);
        !same || old
    }

    /// The answer to what `due` gave.
    pub fn answered(&mut self, document: u64, answer: &Result<String, String>) -> bool {
        self.turn(document);
        self.asked = None;
        let seen = answer.as_ref().ok().and_then(|json| page::parse_seen(json).ok());
        seen.is_some_and(|seen| self.hear(document, seen))
    }

    /// The pointer is there now, or not over the page.
    pub fn aim(&mut self, at: Option<(f32, f32)>) {
        self.aim = at;
    }

    #[cfg(test)]
    pub fn known(&self) -> Option<Seen> {
        self.now.clone()
    }

    #[cfg(test)]
    pub fn aimed(&self) -> Option<(f32, f32)> {
        self.aim
    }

    /// What to run in the page at `now`. `wanted`: what is pinned there and
    /// pointed at; `None` while a pick is asked for, which may not be known
    /// yet.
    pub fn due(&mut self, document: u64, wanted: Option<&[u64]>, now: Instant) -> Option<String> {
        self.turn(document);
        // One at a time: what a page at work did not get to is not wanted
        // any more.
        if self.asked.is_some_and(|at| now < at + SLOW) {
            return None;
        }
        if self.area.is_none() {
            if self.now.is_some() && !self.rests {
                (self.rests, self.old, self.told, self.asked) = (true, true, None, Some(now));
                return Some(page::rest());
            }
        } else if self.rests || self.aim != self.told {
            (self.rests, self.told, self.asked) = (false, self.aim, Some(now));
            return Some(page::over(self.aim));
        }
        let (wanted, seen) = (wanted?, self.now.as_ref()?);
        let last = seen.pins.iter().map(|(n, _)| *n).max()?;
        let kept = (wanted.to_vec(), last);
        if seen.pins.iter().all(|(n, _)| wanted.contains(n)) || self.kept.as_ref() == Some(&kept) {
            return None;
        }
        self.asked = Some(now);
        let script = page::keep(&kept.0, last);
        self.kept = Some(kept);
        Some(script)
    }

    fn of(&self, document: u64) -> Option<&Seen> {
        self.now.as_ref().filter(|_| self.document == document)
    }

    /// Where `rows` of the view are, in pixels of the window.
    fn placed(&self, rows: &[Part]) -> Option<(Vec<crate::scene::Rect>, crate::scene::Rect)> {
        // What went elsewhere while nobody saw it is not known yet.
        let area = self.area.filter(|_| !self.old)?;
        let place = |[x, y, w, h]: &Part| crate::scene::Rect::new(area.x + x * area.w, area.y + y * area.h, w * area.w, h * area.h);
        (!rows.is_empty()).then(|| (rows.iter().map(place).collect(), area))
    }
}

/// Where something is in the window, and where the page shows that has it.
pub type Placed = (Vec<crate::scene::Rect>, crate::scene::Rect);

impl Page<'_> {
    /// The point of the view that is at `pos` of the window.
    pub fn point(&self, pos: (f32, f32)) -> Option<(f32, f32)> {
        let area = self.sees.area.filter(|a| a.contains(pos.0, pos.1))?;
        Some(((pos.0 - area.x) / area.w, (pos.1 - area.y) / area.h))
    }
}

/// What a click would pick in `page`, unless it is picked already: what the
/// page said last of where the pointer is.
pub fn over(pilot: &Pilot, page: Page, pos: (f32, f32)) -> Option<Placed> {
    page.point(pos).and(page.sees.aim)?;
    let seen = page.sees.of(page.document)?;
    let Over { rows, pin } = seen.over.as_ref()?;
    let is = |anchor: &Anchor| (anchor.pane, anchor.document, &anchor.doc, Some(anchor.pin)) == (page.pane, page.document, &seen.doc, *pin);
    if pilot.pointed().any(|t| matches!(&t.source, Source::Web(anchor) if is(anchor))) {
        return None;
    }
    page.sees.placed(rows)
}

/// A press at `pos` of the window, on `page`: what is there is asked for.
pub fn pick(pilot: &mut Pilot, page: Page, pos: (f32, f32)) -> Picked {
    match page.point(pos) {
        Some(at) => pilot.ask(asked::Question::Web(Question { pane: page.pane, document: page.document, at, private: page.private })),
        None => Picked::Nothing,
    }
}

impl Question {
    /// What to run in the page.
    pub fn script(&self) -> String {
        page::pick(self.at, self.private)
    }

    /// The target that `answer` makes, if it makes one. `document` is what
    /// is in the pane now: what was in the one before is gone.
    pub fn answer(self, answer: Result<String, String>, sees: &mut Sees, document: u64, driver: Option<u64>) -> Result<Option<Box<Target>>, &'static str> {
        if document != self.document {
            return Err(LEFT);
        }
        let pick = answer.and_then(|json| page::parse_pick(&json)).map_err(|_| MUTE)?;
        let doc = pick.now.doc.clone();
        sees.hear(document, pick.now);
        if let Some(barrier) = pick.cannot {
            return Err(if pick.chosen { CHOSEN } else { says(barrier) });
        }
        let Some(took) = pick.took else {
            return Ok(None);
        };
        let here = Anchor { pane: self.pane, document, doc, pin: took.pin, driver, what: None, called: None, origin: String::new(), styles: Vec::new() };
        // Whatever the script said: of a private page nothing is taken.
        let (anchor, excerpt) = if self.private {
            (here, Excerpt::withheld(Withheld::PrivatePage))
        } else {
            let role = if took.chosen { "selected text".into() } else { word(&took.role) };
            let what = Some((role, name(&took.name)));
            let styles = took.styles.iter().take(STYLES).map(|(name, value)| (line(name, VALUE), line(value, VALUE))).collect();
            let excerpt = match took.kept {
                Some(Kept::Password) => Excerpt::withheld(Withheld::Password),
                Some(Kept::Hidden) => Excerpt::withheld(Withheld::HiddenValue),
                None => Excerpt::new(&took.text, took.cut),
            };
            (Anchor { what, styles, origin: origin(&took.origin, &took.scheme), ..here }, excerpt)
        };
        let label = anchor.label(true);
        Ok(Some(Box::new(Target { label, excerpt, source: Source::Web(anchor), line: false, alone: None, picked: None })))
    }
}

impl Anchor {
    /// Whether both are the same element, picked twice.
    pub fn is_same(&self, other: &Anchor) -> bool {
        (self.pane, self.document, &self.doc, self.pin) == (other.pane, other.document, &other.doc, other.pin)
    }

    /// `button “Sign in” · https://app.example`; `named`: with what it is
    /// called.
    fn label(&self, named: bool) -> String {
        match &self.what {
            None => "part of a private page".into(),
            Some((role, _)) if named && !self.name().is_empty() => format!("{role} “{}” · {}", self.name(), self.origin),
            Some((role, _)) => format!("{role} · {}", self.origin),
        }
    }

    /// Whether the page has a name for it.
    pub(super) fn has_name(&self) -> bool {
        self.what.as_ref().is_some_and(|(_, name)| !name.is_empty())
    }

    /// What it is called now.
    pub(super) fn name(&self) -> &str {
        self.called.as_deref().or(self.what.as_ref().map(|(_, name)| name.as_str())).unwrap_or_default()
    }

    /// The person calls it `text`, or nothing at all; its label then.
    pub(super) fn call(&mut self, text: &str) -> String {
        self.called = Some(name(text));
        self.label(true)
    }

    pub(super) fn call_as_picked(&mut self) {
        self.called = None;
    }

    /// The label once its text, which was `before`, is `text`: a name that has
    /// anything the person took out of it is not said either.
    pub(super) fn relabel(&self, before: &str, text: &str) -> String {
        let name = self.name().trim_end_matches('…');
        let has = |text: &str| name_of(text).contains(name);
        let (said, had, left) = (words(name), words(before), words(text));
        // Of a name that was cut off, the last word can be the start of one.
        let cut = said.last().filter(|_| self.name().ends_with('…'));
        let says = |word: &String| said.contains(word) || cut.is_some_and(|start| word.starts_with(start.as_str()));
        let out = had.iter().any(|word| says(word) && !left.contains(word));
        self.label(!text.trim().is_empty() && !out && (has(text) || !has(before)))
    }

    /// The same without the site, for its chip.
    pub(super) fn short(&self, label: &str) -> String {
        label.strip_suffix(&format!(" · {}", self.origin)).unwrap_or(label).into()
    }

    pub(super) fn driver(&self) -> Option<u64> {
        self.driver
    }
}

/// Where `anchor` is now. `page` is what is in its pane, if that is there and
/// has a page.
pub fn look(page: Option<Page>, anchor: &Anchor) -> target::Look<Placed> {
    use target::Look;
    let seen = page.and_then(|page| page.sees.of(anchor.document).filter(|_| page.document == anchor.document));
    let rows = seen.filter(|seen| seen.doc == anchor.doc).and_then(|seen| seen.pins.iter().find(|(n, _)| *n == anchor.pin));
    match (page, rows) {
        // Its number is given to no other one, so it does not come back.
        (_, None) | (None, _) => Look::Gone,
        (Some(page), Some((_, rows))) => page.sees.placed(rows).map_or(Look::Away, Look::Shown),
    }
}

/// Who drives the page may be another one now. No label says that.
pub fn follow(page: Page, target: &mut Target) {
    if let Source::Web(anchor) = &mut target.source {
        anchor.driver = page.driver;
    }
}

impl Pilot {
    /// The numbers of what it points at in the page of `pane`, also of what
    /// waits for its turn.
    pub fn pins_in(&self, pane: u64) -> impl Iterator<Item = u64> + '_ {
        self.pointed().chain(self.turns.targets()).filter_map(move |t| match &t.source {
            Source::Web(anchor) if anchor.pane == pane => Some(anchor.pin),
            _ => None,
        })
    }
}

/// The site a document is from: its scheme, host and port and nothing more,
/// whatever is after or before them. `said` is what the browser calls it.
fn origin(said: &str, scheme: &str) -> String {
    let site = said.split_once("://").filter(|(scheme, _)| matches!(*scheme, "http" | "https")).and_then(|(scheme, rest)| {
        let host = rest.split(['/', '\\', '?', '#']).next()?.rsplit('@').next()?;
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']');
        (!host.is_empty() && host.len() <= 260 && host.chars().all(plain)).then(|| format!("{scheme}://{}", host.to_ascii_lowercase()))
    });
    site.unwrap_or_else(|| if scheme == "file:" { "a local file" } else { "a page without an address" }.into())
}

/// `text` in one line, with no more than `most` characters.
fn line(text: &str, most: usize) -> String {
    let text = payload::line(text);
    match text.grapheme_indices(true).nth(most) {
        Some((end, _)) => format!("{}…", text[..end].trim_end_matches('…')),
        None => text,
    }
}

/// The same with the quotes that are around a name in a label made others: it
/// cannot end there and go on as NyX's own words.
fn name_of(text: &str) -> String {
    payload::line(text).replace(['“', '”', '„', '‟'], "\"")
}

fn name(text: &str) -> String {
    line(&name_of(text), NAME)
}

/// The words of `text`, however they are written. Of a script that has no blanks
/// between them each letter is one.
fn words(text: &str) -> Vec<String> {
    let alone = |c: char| matches!(c, '\u{e00}'..='\u{109f}' | '\u{1780}'..='\u{17ff}' | '\u{2e80}'..='\u{a4cf}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}');
    let mut all = Vec::new();
    for run in text.split(|c: char| !c.is_alphanumeric()) {
        all.extend(run.chars().filter(|&c| alone(c)).map(String::from));
        all.extend(run.split(alone).filter(|word| !word.is_empty()).map(str::to_lowercase));
    }
    all
}

/// What an element is, in a word.
fn word(role: &str) -> String {
    let plain = !role.is_empty() && role.len() <= 40 && role.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if plain { role.into() } else { "element".into() }
}

#[cfg(test)]
pub(crate) mod tests;
