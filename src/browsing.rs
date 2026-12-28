//! The app's side of browsing: what a web pane holds, what a command from
//! an agent leads to, and what the person is asked first. Plain functions
//! and state, so they can be tested without a window.
//!
//! The app owns one `Page` per web pane. It feeds it commands, events of the
//! web view and the time, and carries out the `Effect`s it gets back, in
//! their order. One step runs at a time: what comes meanwhile waits in line.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nyx_sight::Moved;
use nyx_sight::coords::Rect;

use crate::actions;
use crate::pagescript::{self, Edge, ElementKind, Found, Key, Look, Points, Snapshot, Submit, Target, Thing, Way, Wordless};
use crate::tabs::Rename;
use crate::webchanges::{Changes, Given, Known};
use crate::webfind;
use crate::webfit;
use crate::webflow::{self, Does, Recorded};
use crate::webmoving::Motion;
use crate::webtyped::Typed;
use crate::webmarks;
use crate::webocr;
use crate::webpanes;
use crate::webpictures::{self, Cover, Given as Pictured, Made, Of, Order, Seat, Task, Wait, Work};
use crate::webreading::{self, Pieces, Reading, Since};
use crate::webview::browser::{Dialog, Permission};
pub use crate::webview::browser::{Failure, Fetched, Fetching, Load, Profile, State};

mod act;
mod address;
mod cancelling;
mod command;
mod dialogs;
mod handover;
mod mouse;
mod navigation;
mod numbers;
mod pictures;
mod pointing_out;
mod prompts;
mod requests;
mod scripts;
mod settling;
mod steps;
mod telling;
mod view;
mod words;
#[cfg(test)]
mod tests;

pub use act::*;
pub use address::*;
pub use cancelling::{Cut, Sent};
pub use command::*;
pub use dialogs::Dialogs;
use numbers::{Gives, Numbers, number_of};
pub use pointing_out::Point;
use pointing_out::Pointing;
pub use view::*;
pub use words::*;

/// How long a load is waited for by a command that waits `timeout` for its
/// reply. A little longer than that: it is the one to say that time is up.
fn patience(timeout: Option<Duration>) -> Duration {
    timeout.map_or(PATIENCE, |t| t.min(MOST_PATIENCE) + Duration::from_secs(1)).max(PATIENCE)
}

/// How long the page shows where a step acts on it.
const LANDS: Duration = Duration::from_millis(800);
/// How long after a load was stopped another may start before there is none,
/// and how often a page that shows nothing yet is looked at again.
const QUIET: Duration = Duration::from_millis(400);
/// How long the element of a step of a flow is looked for, and how often: a page
/// may still make it.
const SEEKS: Duration = Duration::from_secs(3);
const SEEK: Duration = Duration::from_millis(150);
/// Most steps kept of what was done in a page.
const RECORDS: usize = 100;
/// Typed texts that are remembered, to keep them out of a flow.
const TYPED: usize = 300;
/// How the reply begins of a step of a flow that did nothing.
pub const NOTHING: &str = "error  nothing was done: ";
/// How long nothing in a page has to change before a step in it is answered: a
/// few frames, in which a page shows what it got or asks for the next thing.
const SOON: Duration = Duration::from_millis(150);
/// The same for a `wait --quiet`, which was asked to be sure.
const REST: Duration = Duration::from_millis(300);
/// How long after a step landed, or after something it loaded was there, what
/// the page begins to load is that step's doing. Less when the page has come
/// to rest before (see `Own`).
const STARTS: Duration = Duration::from_millis(500);
/// How long a load of a step is waited for with no other of its loads
/// beginning or ending.
const LOADS: Duration = Duration::from_secs(5);
/// The same after typing: many pages ask only once nothing was typed for this
/// long.
const TYPED_ON: Duration = Duration::from_millis(600);
/// How long a page that goes on changing keeps a step from being answered once
/// all is there that the step loaded.
const CHANGING: Duration = Duration::from_secs(3);
/// The longest a step waits for all of that, one thing after the other.
const IN_ALL: Duration = Duration::from_secs(10);
/// How long a page has to take in what was typed, or a key: two or three
/// frames.
const FRAMES: Duration = Duration::from_millis(50);
/// How long an element has to become one a step can land on.
const AIMS: Duration = Duration::from_secs(2);
/// How long the page has to say when it last changed.
const SAYS: Duration = Duration::from_millis(250);
/// Most loads that are named in a reply.
const NAMED: usize = 3;
/// How long a page opened that shows nothing yet is looked at again: some
/// are made by their scripts, or check the browser first.
const EMPTY: Duration = Duration::from_secs(3);
/// How long before an `open` gives up waiting that stops: its answer has to
/// get there in time.
const IN_TIME: Duration = Duration::from_secs(1);
/// How long a click that ended well may still lead somewhere: some pages
/// check a form, or wait for a server, before they send it.
const LATE: Duration = Duration::from_secs(5);
/// How long after a click of the person what a page sends or opens is theirs.
const CLICK: Duration = Duration::from_secs(5);
/// How long a prompt is shown before it can be allowed: a press meant for
/// the one before it, or for something else, must not land on it.
const READ_FIRST: Duration = Duration::from_millis(500);
/// The longest a load, or an answer from the page, is waited for, unless the
/// command says it waits longer.
const PATIENCE: Duration = Duration::from_secs(30);
/// The longest a command can make it.
const MOST_PATIENCE: Duration = Duration::from_secs(24 * 60 * 60);
/// How long a page is waited for to change without `--timeout` (see `Until`).
pub const CHANGES: Duration = Duration::from_secs(10);
/// The least it is, so that the page is looked at once in any case.
const ONE_LOOK: Duration = Duration::from_millis(250);
/// Most characters of the text waited for in a reply or the log.
const AWAITED: usize = 80;
/// How often the page is asked what the person edited while they have it.
const LOOK: Duration = Duration::from_secs(1);
/// The longest the last of those answers is waited for after a hand back.
const HAND_BACK: Duration = Duration::from_secs(2);
/// Most elements an `open` lists; `read` shows all of them in the text.
const LISTED: usize = 50;
/// Most characters of an element's name in that list.
const NAME: usize = 120;
/// Most characters the address row takes.
const MOST_ADDRESS: usize = 2048;
/// The reply about a prompt the person refused.
const DENIED: &str = "denied  the person chose Don’t allow";
/// The reply about a prompt whose page went before it was answered.
const PDF: &str = "\nnote  this is a PDF file, whose text is not here; nyx web read --ocr reads what is in view, nyx web shot FILE shows it";
const PAGE_WENT: &str = "stale-ref  the page went on to another before the person answered; read it again";
/// Most characters of a page's dialog that an agent is told.
const MOST_DIALOG: usize = 300;
/// Most bytes of a reply. The command line cuts one at 1 MiB without a
/// word, so it is cut here, and says so.
const REPLY: usize = 200_000;
/// Most files a page sends with no click of the person before it is refused
/// more: the first, and those asked about.
const MOST_FILES: u32 = 20;
/// Most questions of the page itself in line; more are refused.
const MOST_WANTS: usize = 32;
/// Why a page's file is refused by then.
const NO_MORE_FILES: &str = "This page may send no more files by itself";
/// Why a page is not left by a link in it.
const HELD: &str = "You chose to stay on this page; type an address to leave it";
/// Why a page's window does not open.
const ONE_WINDOW: &str = "This page may open one window for each click";
/// Why a page's window with what the page made itself does not open.
const NOT_ITS_OWN: &str = "NyX does not open this window";
/// Why ⌥⌘I shows nothing.
const NO_INSPECTOR: &str = "WebKit did not open its inspector";
/// What an agent is told of a page that is the person's.
const NOT_YOURS: &str = "error  no page is open: the one here is the person’s; run nyx web open URL first";
/// The step this answers did not happen, though the answer speaks of a prompt or
/// of the page.
pub const NOT_DONE: &str = "note  this step was not done; it has to be asked for again";
/// In the log, of a step that was stopped under way.
const UNSURE: &str = "may or may not have been done";
/// What a command is told while the person has the page.
const NO_EDITS: &str = "resumed  the person edited no field and opened no page; what else they did is not known: read the page again";
const THEIRS: &str = "paused  the person has the page";
/// What it is told when another page came while a picture was taken.
const OTHER_PAGE: &str = "stale-ref  the page went on to another while its picture was taken; run it again";
/// What an agent is told that would click or type in a page that is being left.
const GOES_ON: &str = "stale-ref  the page is going on to another; read it again once that one is there";
/// Log lines kept.
const LOG: usize = 100;
/// Most screens one `scroll` goes.
const MOST_SCREENS: u32 = 100;
/// Most different things a page is refused that the log tells of, until the
/// agent goes on: a page can make up as many as it likes.
const TOLD: usize = 8;
/// Results of answered prompts kept, for a `wait` that comes late.
const OUTCOMES: usize = 16;
/// The search `address` uses unless the config names another.
pub const SEARCH: &str = "https://duckduckgo.com/?q=";
/// This Mac, as the host of a URL: never asked about.
const LOOPBACK: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

/// Where a step stands. The numbers are the tags of the scripts it waits for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// The element of a step of a flow is looked for, until then: the script
    /// that does, or when it is asked next.
    Seek { tag: Option<u64>, at: Instant, until: Instant },
    /// The element is waited for until the step can land on it, or until then
    /// (see `Page::watches`).
    Aim { until: Instant },
    /// The page is asked why it cannot.
    Missed(u64),
    /// The element is asked what acting on it would do.
    Describe(u64),
    /// The click or the key itself. The script refuses it when what a form
    /// sends is no longer what was told when it was described.
    Press(u64),
    Fill(u64),
    /// The page loads. `quiet`: when it counts as settled if no load starts,
    /// where there is no page to tell.
    Load { quiet: Option<Instant> },
    /// The page is there, and is to come to rest (see `Page::watches`). At
    /// `cap` it is seen whether that is still waited for.
    Settle { cap: Instant },
    /// The step landed, and the page is to be as the command says.
    Expect,
    /// Neither came in time: the page is asked when it last changed.
    Ago(u64),
    /// The page's elements are numbered and listed.
    Number(u64),
    Text(u64),
    Shoot(u64),
    /// What was asked for is made of the picture.
    Make(u64),
    /// Another picture is taken then.
    Again(Instant),
    Changes(u64),
    /// The page starts to scroll, or is asked where it got.
    Scroll(u64),
    /// The page is asked what of it a picture will show.
    Look(u64),
    /// The page is waited for to change (see `Page::watches`).
    Watch,
    /// What is in view is, by its pictures.
    Moves(u64),
    /// It did, and the page is asked what is there.
    Where(u64),
    /// Something is shown to the person (see `Page::points`).
    Point(u64),
}

/// How long a step is waited for, when it had better be answered, what the page
/// is to be like by then, and what the step says to what the page asks.
type Terms = (Duration, Instant, Option<Until>, Option<Dialogs>);

/// The step under way.
#[derive(Debug)]
struct Job {
    act: Act,
    stage: Stage,
    start: Instant,
    /// Who gets the result: the command's ticket, or those waiting for the
    /// prompt that allowed it.
    tickets: Vec<u64>,
    /// The prompt that allowed it.
    prompt: Option<u32>,
    /// Its line in the log.
    line: Option<u64>,
    /// When it is given up, and how long after the last sign of life.
    until: Instant,
    patience: Duration,
    /// What went wrong while a load may still explain it.
    error: Option<String>,
    /// The click whose answer is still to come though a load ended: it may
    /// tell that nothing was pressed.
    press: Option<u64>,
    /// For an address opened: whether its page got here.
    arrived: bool,
    /// A page came since the step reached the one before: an end that is told
    /// earlier is that one's.
    came: bool,
    /// For the same: until when the page that is there is asked again while
    /// it shows nothing, and the latest that may be for any page.
    empty: Option<Instant>,
    by: Instant,
    /// Where the form goes that the person allowed to be sent.
    sends: Option<String>,
    /// What the page opened tried meanwhile and was refused, told with a
    /// result that is good.
    aside: Option<String>,
    /// What a key gave the focus to.
    focus: Option<(u32, String)>,
    /// The good result of the step this one reads the page after (`--read`).
    told: Option<String>,
    /// What of the page the picture shows, and which document that was.
    look: Look,
    document: u64,
    /// What changed in view (see `Until::Changed`).
    moved: Option<Moved>,
    /// The pictures that were taken for `Of::Changes`.
    motion: Option<Box<Motion>>,
    rest: Rest,
    /// What the page is to be like before it is answered.
    expects: Option<Until>,
    /// What the person allowed with it, until it lands.
    allowed: Option<Allowed>,
    /// What the page gets if it asks for files, from when the step lands until
    /// it asked or went to another page.
    files: Option<Files>,
    /// `gave “a.png” to docs.rs`, once it got them.
    gave: Option<String>,
    /// What the page's script noted of the step as it landed, such as what a
    /// field holds in the place of what was typed.
    noted: Option<String>,
    /// What the element is that it lands on, once described, and whether what
    /// it turns on and off was on.
    kind: Option<ElementKind>,
    on: Option<bool>,
    /// It is in a page inside this one, whose changes nothing tells of.
    inside: bool,
    /// The page's address as it landed.
    from: String,
    /// Until when what the page does is taken for its doing while what it
    /// `expects` is waited for, and whether that is over.
    its: Option<Instant>,
    late: bool,
    /// It as a step of a flow, once that is known.
    record: Option<Box<Recorded>>,
    flow: Option<Box<Flowing>>,
    /// What it says to what the page asks, and why that was no OK to something
    /// it asked (see `Page::answers`).
    dialogs: Option<Dialogs>,
    wrong: Option<String>,
}

/// The step of a flow that a step carries out.
#[derive(Clone, Debug)]
struct Flowing {
    step: webflow::Step,
    looks: bool,
    /// The first of its two elements, once the second is looked for.
    first: Option<u32>,
    /// What was found when it was looked for last, and why that was not it.
    found: Option<u32>,
    lacks: String,
}

/// Where a step the person allowed may lead: only from when it lands.
#[derive(Debug)]
struct Allowed {
    sends: Option<String>,
    to: Option<String>,
}

/// How the page of a step comes to rest.
#[derive(Clone, Debug, Default)]
struct Rest {
    /// It loaded before the step did anything in it: that is not waited for.
    loaded: bool,
    /// When the step began to land; `None` once it led to another page, all of
    /// whose loads are its doing.
    from: Option<Instant>,
    /// When it had landed, or the document of the page it led to was there.
    landed: Option<Instant>,
    /// When a page that was empty at first showed something: it begins anew.
    shows: Option<Instant>,
    /// The page was asked to tell since, so it is free.
    runs: bool,
    /// When the page had not changed for a moment.
    quiets: Vec<Instant>,
    /// What the scroll before this one left open.
    owed: Vec<u64>,
    /// It showed nothing when it was looked at.
    blank: bool,
    /// What a good reply says of the page besides.
    note: Option<String>,
    /// It still changed when that was said.
    changing: bool,
    /// It typed, and the page is told with its reply: a page may ask its server
    /// only after a pause.
    typed: bool,
    /// It is being scrolled: it can only come to rest once that is over.
    rolls: bool,
    /// It was scrolled as far as it goes, and waited for: where it stands now
    /// is the answer.
    stands: bool,
}

impl Rest {
    /// When what began at `at` leads to no more loads: once the page comes to
    /// rest after it, or `STARTS` later.
    fn closes(&self, at: Instant) -> Instant {
        let quiet = self.quiets.iter().find(|&&q| q >= at + SOON);
        quiet.map_or(at + STARTS, |&q| q.min(at + STARTS))
    }

    /// Which of `loads`, the oldest first, are the step's doing.
    fn own<'a>(&self, loads: &'a [Load]) -> Own<'a> {
        let mut own = Own::default();
        // From when to when what begins is.
        let closes = |at: Instant| if self.typed { at + TYPED_ON } else { self.closes(at) };
        let mut times = vec![(self.from, self.landed.map(closes))];
        times.extend(self.shows.map(|at| (at.checked_sub(QUIET), Some(self.closes(at)))));
        for load in loads.iter().filter(|l| l.what == Fetched::Data) {
            let its = times.iter().any(|(from, to)| from.is_none_or(|at| load.began >= at) && to.is_none_or(|at| load.began <= at));
            if !its && !self.owed.contains(&load.id) {
                continue;
            }
            own.any = true;
            own.moved = own.moved.max(Some(load.began)).max(load.ended);
            match load.ended {
                Some(at) => {
                    own.ended = own.ended.max(Some(at));
                    // Not one that began just before: a script asks for more
                    // only once it has this, and WebKit tells of both in turn.
                    times.push((Some(at), Some(self.closes(at))));
                }
                None => own.open.push(load),
            }
        }
        own
    }
}

/// The loads of a page that a step began: those that began as it landed, and
/// those that began once one of these was there. What was open before, or began
/// in between by itself, as a page does that looks for news all the time, is
/// not waited for.
#[derive(Debug, Default)]
struct Own<'a> {
    any: bool,
    open: Vec<&'a Load>,
    /// When the last of them ended, and when the last began or ended.
    ended: Option<Instant>,
    moved: Option<Instant>,
}

/// `2 loads this click started are open (GET /api/search…, GET /api/me)`.
fn open_loads(open: &[&Load], whose: &str) -> String {
    let mut names: Vec<String> = open.iter().take(NAMED).map(|l| tidy(&l.name)).collect();
    if open.len() > NAMED {
        names.push(format!("{} more", open.len() - NAMED));
    }
    format!("{} {whose} {} open ({})", count(open.len(), "load"), if open.len() == 1 { "is" } else { "are" }, names.join(", "))
}

/// `not settled after 1.5 s: …`, the one form in which a reply says so.
fn not_settled(after: Duration, why: &[String]) -> String {
    format!("not settled after {:.1} s: {}", after.as_secs_f64(), why.join("; "))
}

/// The last step that acted, as far as what it started still matters.
#[derive(Debug)]
struct After {
    rest: Rest,
    noun: &'static str,
    /// The page still changed when it was answered.
    changing: bool,
}

/// The script in the page that tells when what is waited for is so.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Watching {
    tag: u64,
    /// It answered that it is not so yet. One that did not is sent again once
    /// more of the page is there.
    runs: bool,
}

/// A click, or a key, that ended well and led nowhere yet.
#[derive(Debug)]
struct Late {
    /// Where the form goes that the person allowed with it.
    form: Option<String>,
    /// `None` until the clock is known, and while a dialog holds the page.
    until: Option<Instant>,
}

impl Job {
    /// One that has to be given its stage.
    fn new(act: Act, tickets: Vec<u64>, now: Instant, patience: Duration, by: Instant) -> Job {
        Job {
            act,
            stage: Stage::Load { quiet: None },
            start: now,
            tickets,
            prompt: None,
            line: None,
            until: now + patience,
            patience,
            error: None,
            press: None,
            arrived: false,
            came: false,
            empty: None,
            by,
            sends: None,
            aside: None,
            focus: None,
            told: None,
            look: Look::default(),
            document: 0,
            moved: None,
            motion: None,
            rest: Rest { from: Some(now), ..Rest::default() },
            expects: None,
            allowed: None,
            files: None,
            gave: None,
            noted: None,
            kind: None,
            on: None,
            inside: false,
            from: String::new(),
            its: None,
            late: false,
            record: None,
            flow: None,
            dialogs: None,
            wrong: None,
        }
    }

    /// Whether a navigation starting now is taken for this step's doing.
    fn leads(&self) -> bool {
        match self.stage {
            Stage::Press(_) | Stage::Fill(_) | Stage::Load { .. } | Stage::Settle { .. } | Stage::Scroll(_) | Stage::Ago(_) => true,
            Stage::Expect => !self.late,
            // A page that sends an address opened on to another.
            Stage::Number(_) => matches!(self.act, Act::Open { .. }),
            _ => false,
        }
    }

    /// Whether it already acted on the page.
    fn begun(&self) -> bool {
        matches!(
            self.stage,
            Stage::Press(_)
                | Stage::Fill(_)
                | Stage::Load { .. }
                | Stage::Settle { .. }
                | Stage::Number(_)
                | Stage::Shoot(_)
                | Stage::Make(_)
                | Stage::Again(_)
                | Stage::Scroll(_)
                | Stage::Expect
                | Stage::Ago(_)
        )
    }

    /// When a command that says what it expects is answered though that did not
    /// come.
    fn gives_up(&self) -> Option<Instant> {
        let waits = matches!(self.stage, Stage::Load { .. } | Stage::Settle { .. } | Stage::Expect);
        self.expects.as_ref().filter(|_| waits).map(|_| self.by)
    }
}

/// An open prompt and what happens when it is allowed.
#[derive(Debug)]
struct Asked {
    prompt: Prompt,
    held: Act,
    line: u64,
    waiters: Vec<u64>,
    /// When it was first on screen.
    seen: Option<Instant>,
    /// How long the step it allows is waited for, and what for.
    patience: Duration,
    expects: Option<Until>,
    /// The page asked for it by itself, with no step of the agent leading there.
    unasked: bool,
    /// Those of the step.
    record: Option<Box<Recorded>>,
    flow: Option<Box<Flowing>>,
}

/// What a page asks by itself.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wanted {
    Use(Permission),
    /// Send a file, the download of the question's number.
    Send,
}

/// What the page itself asks. No step of the agent waits for it, only a
/// `wait` that names its prompt.
#[derive(Debug)]
struct Want {
    id: u64,
    what: Wanted,
    prompt: Prompt,
    host: String,
    /// Its line in the log, while an agent drives.
    line: Option<u64>,
    seen: Option<Instant>,
    waiters: Vec<u64>,
}

/// A download the person allowed that somebody may wait for, until it is over.
#[derive(Debug)]
struct Saving {
    id: u64,
    name: String,
    prompt: u32,
    /// Its line in the log; `None` for a file the page sent by itself.
    line: Option<u64>,
    waiters: Vec<u64>,
}

/// The time the person has the page after taking over.
#[derive(Debug)]
struct Pause {
    /// The page's address when it began.
    url: String,
    edits: Vec<(u32, String)>,
    /// When the page is next asked what was edited, and the tags of the
    /// questions it has not answered: each answer tells only what is new.
    look: Instant,
    asked: Vec<u64>,
    waiters: Vec<u64>,
}

/// One web pane.
pub struct Page {
    profile: Profile,
    engine: Engine,
    shared: Shared,
    driver: Driver,
    state: State,
    shown: Shown,
    editing: Option<Rename>,
    last: String,
    now: String,
    status: String,
    log: Vec<LogLine>,
    /// Log lines dropped so far: line `n` is at `n - dropped`.
    dropped: u64,
    /// The last tag given to a script or a picture.
    tag: u64,
    /// The first element number not used yet in this pane.
    next: u32,
    /// The tags of the scripts that may hand out numbers and are not
    /// answered yet.
    numbering: Vec<u64>,
    /// The page as the agent last read it from the start, to read on in.
    reading: Option<Reading>,
    /// Its text as the agent was given it, whatever it asked for.
    known: Option<Known>,
    /// Its number, and those of the texts before it.
    texts: Numbers,
    /// The text and its number before the reply to this ticket, which may not be
    /// taken.
    before: Option<(u64, Option<Known>, u32)>,
    /// The page as the agent was given it in pictures, the number of that, and
    /// both before the reply to this ticket.
    pictured: Pictured,
    shots: Numbers,
    pictured_before: Option<(u64, Pictured, u32)>,
    /// What was recognised in its pictures.
    recognised: webocr::Known,
    /// The tag the web view watches what is in view for.
    looks_on: Option<u64>,
    /// What the agent points at.
    pointing: Pointing,
    /// Counts the pages that were here.
    document: u64,
    /// The last prompt number given.
    prompts: u32,
    asked: Option<Asked>,
    /// A download that is asked about once the step under way ends: its
    /// number, name and host.
    offered: Option<(u64, String, String)>,
    saving: Vec<Saving>,
    /// When the person last clicked in the page, or went to another, unless
    /// it sent a file or came since. It counts for a while (see `clicked`).
    touched: Option<Instant>,
    /// When the person last clicked in the page or pressed a key there, until
    /// that had its effect: only that starts another app.
    pressed: Option<Instant>,
    /// The page is on its way to where such a click led, however long that
    /// takes.
    going: bool,
    /// The page came of such a click, and has not printed yet: it may once
    /// without another.
    may_print: bool,
    /// When the person got the page from an agent: a file on its way since
    /// before is none of theirs.
    taken: Option<Instant>,
    /// When an agent last got the page from the person: a file on its way
    /// since before is none of the agent's.
    driven: Option<Instant>,
    /// The downloads on their way that the person clicked for, by number.
    clicks: Vec<u64>,
    /// When the page last opened a window, until the next click.
    window: Option<Instant>,
    /// The files the page sent by itself, counting the first in any case.
    sent: u32,
    /// What the page wants by itself, asked one after the other.
    wants: VecDeque<Want>,
    /// What the person refused this page: it is not asked for again.
    unwanted: Vec<(String, Permission)>,
    /// What the dialog says that the page waits in.
    dialog: Option<String>,
    job: Option<Job>,
    /// What waits in the page that is there, for an `Act::Until`.
    watching: Option<Watching>,
    /// The document of the page that is there is complete (see `ready`).
    ready: bool,
    /// An agent was told of the page that is there while it still loaded.
    early: bool,
    /// Ticket, agent, step, and what goes with that.
    queue: VecDeque<(u64, String, Act, Terms)>,
    /// The last step that acted in the page that is there.
    after: Option<After>,
    /// The steps that were done, for a flow to be made of them.
    records: VecDeque<Recorded>,
    /// How many there ever were, and all that was typed, each with how many
    /// there were before: none of it may get into a flow.
    recorded: u64,
    typed: VecDeque<(String, bool, u64)>,
    /// The person had the page since the last of them.
    handled: bool,
    /// The tickets whose step is to be followed by reading the page.
    reads: Vec<(u64, Show)>,
    /// The result of such a step, for the reading that is first in line.
    result: Option<String>,
    pause: Option<Pause>,
    /// The tickets, among those that wait, of a `wait` that named no prompt.
    plain: Vec<u64>,
    /// What the last hand back changed, for one `wait` that comes after it
    /// and before any other command.
    resumed: Option<String>,
    /// What became of the answered prompts.
    outcomes: VecDeque<(u32, String)>,
    /// The page there is the person's, who did not hand it over: an agent
    /// came for the pane, and no page it may open is there yet.
    theirs: bool,
    /// How many pages back the agent's first one is: those behind it are the
    /// person's.
    floor: Option<usize>,
    /// The host of the address an agent opens, until a page is there.
    coming: Option<String>,
    /// Whether an agent opened an address yet, and the host the first named.
    opened: bool,
    home: Option<String>,
    /// The host allowed only for the step under way.
    once: Option<String>,
    /// The hosts the person refused since the agent last went to a page.
    refused: BTreeSet<String>,
    /// The person refused where the page wanted to go by itself: it asks no
    /// more until the agent goes to another page.
    hushed: bool,
    /// Where the page wants to go by itself, asked once the step ends.
    wanted: Option<String>,
    /// What the log told of that the page was refused.
    told: BTreeSet<String>,
    /// What the page was refused with no step to blame: the agent hears of it
    /// with the next reply that is good.
    untold: Option<String>,
    /// What else it is to hear with its next reply, whatever page is there
    /// then.
    news: VecDeque<String>,
    /// The same of what the page said and asked in its dialogs.
    asks: VecDeque<String>,
    late: Option<Late>,
    /// The guard as the web view has it.
    guard: Option<Vec<String>>,
    /// The form that may be sent, as the web view has it.
    form: Option<String>,
    /// Why the page would not load again, until it does.
    notice: Option<String>,
}

impl Page {
    /// `agent`: the program that opened it, for a page an agent opened.
    pub fn new(profile: Profile, agent: Option<String>, shared: &Shared) -> Page {
        Page {
            profile,
            engine: Engine::default(),
            shared: shared.clone(),
            driver: agent.map_or(Driver::Person, Driver::Agent),
            state: State::default(),
            shown: Shown::Blank,
            editing: None,
            last: String::new(),
            now: String::new(),
            status: String::new(),
            log: Vec::new(),
            dropped: 0,
            tag: 0,
            next: 1,
            numbering: Vec::new(),
            reading: None,
            known: None,
            texts: Numbers::default(),
            before: None,
            pictured: Pictured::default(),
            shots: Numbers::default(),
            pictured_before: None,
            recognised: webocr::Known::default(),
            looks_on: None,
            pointing: Pointing::default(),
            document: 0,
            prompts: 0,
            asked: None,
            offered: None,
            saving: Vec::new(),
            touched: None,
            pressed: None,
            going: false,
            may_print: false,
            taken: None,
            driven: None,
            clicks: Vec::new(),
            window: None,
            sent: 0,
            wants: VecDeque::new(),
            plain: Vec::new(),
            unwanted: Vec::new(),
            dialog: None,
            job: None,
            watching: None,
            ready: false,
            early: false,
            queue: VecDeque::new(),
            after: None,
            records: VecDeque::new(),
            recorded: 0,
            typed: VecDeque::new(),
            handled: false,
            reads: Vec::new(),
            result: None,
            pause: None,
            resumed: None,
            outcomes: VecDeque::new(),
            theirs: false,
            floor: None,
            coming: None,
            opened: false,
            home: None,
            once: None,
            refused: BTreeSet::new(),
            hushed: false,
            wanted: None,
            told: BTreeSet::new(),
            untold: None,
            news: VecDeque::new(),
            asks: VecDeque::new(),
            late: None,
            guard: None,
            form: None,
            notice: None,
        }
    }

    /// The same in a view of `engine`.
    pub fn on(self, engine: Engine) -> Page {
        Page { engine, ..self }
    }

    /// Whether an agent acts in the page without the person being asked. What
    /// the page does by itself is refused then, not asked about.
    fn free(&self) -> bool {
        self.engine == Engine::Chrome
    }

    pub fn view(&self) -> View<'_> {
        let failed = matches!(self.shown, Shown::Failed { .. });
        View {
            url: self.url(),
            title: if failed { "" } else { &self.state.title },
            secure: self.state.secure && !failed,
            loading: self.state.loading,
            progress: self.state.progress,
            can_back: self.state.can_back || self.covered(),
            can_forward: self.state.can_forward,
            editing: self.editing.as_ref(),
            driver: &self.driver,
            profile: self.profile,
            engine: self.engine,
            last: &self.last,
            now: &self.now,
            prompt: self.open_prompt(),
            log: &self.log,
            shown: &self.shown,
            status: &self.status,
            dialog: self.dialog.is_some(),
        }
    }

    /// The prompt the person sees: the agent's, else the page's own.
    fn open_prompt(&self) -> Option<&Prompt> {
        self.asked.as_ref().map(|a| &a.prompt).or(self.wants.front().map(|w| &w.prompt))
    }
}
