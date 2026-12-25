//! What an agent shows the person in the page: an outline, an arrow and a few
//! words. It does nothing in the page, and stays while the agent goes on
//! reading and while the person has the page. The words are the agent's, so
//! the script in the page always gives them the same look, which is none of
//! NyX's own marks.

use super::*;

/// Most elements at once, and most characters of the words.
const MOST_AT_ONCE: usize = 20;
const MOST_WORDS: usize = 200;
/// Most elements a line names.
const MOST_TOLD: usize = 3;

const USAGE: &str = "point takes references like e14, or --area X,Y,W,H, and then one text in quotes, which may be left out; or --off alone";
/// What is told when it shows where nobody looks.
const UNSEEN: &str = "\nnote  the person does not see it now: the page is hidden; ask them to go to its tab";

/// What is to be shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Point {
    /// Elements, with words beside the first.
    At(Vec<u32>, String),
    /// A part of the page as it shows: left, top, width and height in its pixels.
    Area([f64; 4], String),
    /// Nothing any more.
    Off,
}

impl Point {
    /// The words after `point`.
    pub(super) fn parse(rest: &[String]) -> Result<Point, String> {
        let words = |rest: &[String]| match rest {
            [] => Ok(String::new()),
            [text] if !text.starts_with("--") => {
                let text = tidy(text);
                let long = text.chars().count();
                if long > MOST_WORDS { Err(format!("this text has {long} characters, and point shows at most {MOST_WORDS}")) } else { Ok(text) }
            }
            _ => Err(USAGE.to_string()),
        };
        if rest == ["--off"] {
            return Ok(Point::Off);
        }
        let given = match rest {
            [flag, area, rest @ ..] if flag == "--area" => Some((area.as_str(), rest)),
            [word, rest @ ..] => word.strip_prefix("--area=").map(|area| (area, rest)),
            [] => None,
        };
        if let Some((given, rest)) = given {
            let area = area(given).ok_or("--area takes the left, the top, the width and the height of a part of the page, like 300,200,120,40")?;
            return Ok(Point::Area(area, words(rest)?));
        }
        let mut ids: Vec<u32> = Vec::new();
        let named = rest.iter().map_while(|word| numbered(word, 'e'));
        let count = named.clone().count();
        for id in named {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            return Err(USAGE.into());
        }
        if ids.len() > MOST_AT_ONCE {
            return Err(format!("point takes at most {MOST_AT_ONCE} references"));
        }
        Ok(Point::At(ids, words(&rest[count..])?))
    }

    /// `e5 “Email”, e6`, or `300,200 120x40 px`. `names`: those of its elements,
    /// once the page told them.
    fn place(&self, names: &[String]) -> String {
        match self {
            Point::At(ids, _) => {
                let name = |(n, id): (usize, &u32)| named(*id, &names.get(n).map(|name| tidy(name)).unwrap_or_default());
                let told: Vec<String> = ids.iter().enumerate().take(MOST_TOLD).map(name).collect();
                let more = if ids.len() > MOST_TOLD { format!(" and {} more", ids.len() - MOST_TOLD) } else { String::new() };
                told.join(", ") + &more
            }
            Point::Area([x, y, w, h], _) => format!("{x},{y} {w}x{h} px"),
            Point::Off => "nothing".into(),
        }
    }

    fn words(&self) -> &str {
        if let Point::At(_, text) | Point::Area(_, text) = self { text } else { "" }
    }

    /// The step in the log, after its verb.
    pub(super) fn subject(&self, names: &[String]) -> String {
        let said = if self.words().is_empty() { String::new() } else { format!(": {}", awaited(self.words())) };
        format!("at {}{said}", self.place(names))
    }

    /// The step once it ended, and what could not be done.
    pub(super) fn did(&self) -> (String, String) {
        match self {
            Point::Off => ("stopped pointing".into(), "stop pointing".into()),
            _ => (format!("pointed at {}", self.place(&[])), format!("point at {}", self.place(&[]))),
        }
    }
}

/// `300,200,120,40` as a part of the page that is not empty.
fn area(word: &str) -> Option<[f64; 4]> {
    let number = |n: &str| if n.bytes().all(|b| b.is_ascii_digit() || b == b'.') { n.parse::<f64>().ok() } else { None };
    let sides: Vec<f64> = word.split(',').map(number).collect::<Option<_>>()?;
    let [x, y, w, h] = sides[..] else { return None };
    (w >= 1.0 && h >= 1.0).then_some([x, y, w, h])
}

/// What is pointed at on the page that is there.
#[derive(Debug)]
struct Shows {
    /// What the script calls it.
    n: u64,
    /// `e5 “Email” with “Sign in here”`
    what: String,
    /// Its line in the log.
    line: Option<u64>,
    /// What it takes of the view, which is no change of the page.
    cover: Cover,
}

/// All that is known of it.
#[derive(Debug, Default)]
pub(super) struct Pointing {
    shows: Option<Shows>,
    /// The tag of the script that is to show another, what it calls it, and
    /// the document it was sent to.
    asked: Option<(u64, u64, u64)>,
    /// It is out of sight for a picture.
    veiled: bool,
    /// The page is not where the person could see it.
    hidden: bool,
}

impl Pointing {
    /// Whether this is the tag of the script that is to show something.
    pub(super) fn asked(&self, tag: u64) -> bool {
        self.asked.is_some_and(|(asked, ..)| asked == tag)
    }
}

impl Page {
    /// Whether the page shows on the screen now, or in a tab or pane that is
    /// hidden.
    pub fn in_view(&mut self, seen: bool) {
        self.pointing.hidden = !seen;
    }

    /// Begins an `Act::Point`.
    pub(super) fn points(&mut self, point: &Point, now: Instant, out: &mut Vec<Effect>) {
        let (ids, area, text) = match point {
            Point::Off => {
                let text = match self.pointing.shows.as_ref().map(|shows| shows.what.clone()) {
                    Some(what) => format!("ok  {}, no longer points at {what}", self.name()),
                    None => "ok  nothing was pointed at".into(),
                };
                self.points_no_more("taken away", out);
                return self.finish(text, out);
            }
            Point::At(ids, text) => (ids.as_slice(), None, text),
            Point::Area(area, text) => (&[][..], Some(*area), text),
        };
        self.tag += 1;
        let n = self.tag;
        let tag = self.eval(pagescript::point(n, ids, area, text), out);
        self.pointing.asked = Some((tag, n, self.document));
        self.stage(Stage::Point(tag), now);
    }

    /// The page answered the script with this tag, which was to show something.
    /// Whether anybody still waits for that: what the person ended by taking
    /// the page is not to stay in it.
    pub(super) fn pointed(&mut self, tag: u64, result: Result<String, String>, out: &mut Vec<Effect>) {
        let Some((_, n, document)) = self.pointing.asked.take_if(|(asked, ..)| *asked == tag) else { return };
        let here = document == self.document;
        let answer = result.and_then(|json| pagescript::parse_pointed(&json));
        let job = self.job.as_ref().filter(|job| job.stage == Stage::Point(tag));
        let act = job.and_then(|job| if let Act::Point(point) = &job.act { Some((point.clone(), job.line)) } else { None });
        let Some((point, line)) = act.clone().filter(|_| here) else {
            if matches!(answer, Ok(Found::Yes(_))) {
                self.shows_no_more("taken away");
                self.eval(pagescript::unpoint(), out);
            }
            if act.is_some() {
                self.finish(GOES_ON.into(), out);
            }
            return;
        };
        let pointed = match answer {
            Ok(Found::Yes(pointed)) => pointed,
            // What was there before still is.
            Ok(Found::Stale) => return self.stale(out),
            Err(e) => return self.finish(no_answer(&e), out),
        };
        // The script took that away itself.
        self.shows_no_more("taken away");
        let place = point.place(&pointed.names);
        let with = if point.words().is_empty() { String::new() } else { format!(" with {}", awaited(point.words())) };
        let cover = Cover::default();
        cover.set(pointed.areas);
        self.pointing.shows = Some(Shows { n, what: format!("{place}{with}"), line, cover });
        if let Some(line) = line {
            self.rewrite(line, point.subject(&pointed.names));
        }
        let unseen = if self.pointing.hidden { UNSEEN } else { "" };
        self.finish(format!("ok  {}, pointed at {place}{unseen}", self.name()), out);
    }

    /// The script in the page tells what became by itself of what it calls `n`.
    pub fn points_now(&mut self, n: u64, points: Points, now: Instant) -> Vec<Effect> {
        let mut out = Vec::new();
        if let Some(shows) = self.pointing.shows.as_ref().filter(|shows| shows.n == n) {
            match points {
                Points::At(areas) => shows.cover.set(areas),
                Points::Clicked => self.shows_no_more("you clicked it"),
                Points::Gone => self.shows_no_more("gone"),
            }
            if self.pointing.shows.is_none() {
                out.push(Effect::Redraw);
            }
        }
        self.settle(out, now)
    }

    /// Takes away what is pointed at, if anything is. `why`: for its line in the
    /// log.
    pub(super) fn points_no_more(&mut self, why: &str, out: &mut Vec<Effect>) {
        if self.pointing.shows.is_some() {
            self.shows_no_more(why);
            self.eval(pagescript::unpoint(), out);
        }
    }

    /// It is not there any more: the page went to another, or took it away.
    pub(super) fn shows_no_more(&mut self, why: &str) {
        self.pointing.veiled = false;
        if let Some(shows) = self.pointing.shows.take() {
            // A wait under way compares what was under it from now on.
            shows.cover.set(Vec::new());
            if let Some(line) = shows.line {
                self.note(line, why);
            }
        }
    }

    /// What it takes of the view.
    pub(super) fn covered_by(&self) -> Cover {
        self.pointing.shows.as_ref().map(|shows| shows.cover.clone()).unwrap_or_default()
    }

    /// `script`, after which a picture is taken that is to show the page
    /// without what is pointed at: that is none of the page, and must not pass
    /// for a change of it.
    pub(super) fn bare(&mut self, script: String) -> String {
        if self.pointing.shows.is_none() {
            return script;
        }
        self.pointing.veiled = true;
        pagescript::veiled(&script)
    }

    /// Whether a wait for a change first needs a picture of the page as it is
    /// under what is pointed at, which it has none of; and whether that is the
    /// one to be taken now.
    pub(super) fn needs_bare(&self) -> Option<bool> {
        self.pointing.shows.as_ref().map(|_| self.pointing.veiled)
    }

    /// Shows it again once the picture is taken, or is not going to be.
    pub(super) fn unveils(&mut self, out: &mut Vec<Effect>) {
        let pictures = self.job.as_ref().is_some_and(|job| match job.stage {
            Stage::Look(_) | Stage::Shoot(_) => true,
            // More of them may follow, to tell what only moves. It goes once
            // for all of them.
            Stage::Make(_) | Stage::Again(_) => matches!(job.act, Act::Shot(_, Order { of: Of::Changes(_), .. })),
            _ => false,
        });
        if !pictures && std::mem::take(&mut self.pointing.veiled) {
            self.eval(pagescript::unveil(), out);
        }
    }

    /// What `status` says of it.
    pub(super) fn points_note(&self) -> String {
        let note = |shows: &Shows| format!("\nnote  points at {}; nyx web point --off takes it away", shows.what);
        self.pointing.shows.as_ref().map(note).unwrap_or_default()
    }
}
