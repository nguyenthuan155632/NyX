use super::mouse::{End, goes, how_so};
use super::*;
use crate::pagescript::mouse::{Goal, How, Spot};

/// What the app carries out for a page.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Load(String),
    /// Show what the page made itself, in its place: the page's own doing.
    Made(String),
    Back,
    Forward,
    Reload,
    Stop,
    /// The script that comes next clicks, types or presses a key in the page,
    /// or the person is asked about a form of it.
    Acts,
    /// `gesture`: the page may do what it may after a click of the person,
    /// such as open a window.
    Eval { tag: u64, script: String, gesture: bool },
    /// The same for a click in a frame of the page's own site: what is sent
    /// from there counts as sent by the page.
    ActsInside,
    /// Nothing more is done of the click, key or typing under way.
    Halt,
    /// Answered with `Page::shot`.
    Shot { tag: u64 },
    /// To be run on a thread of its own, and answered with `Page::made`.
    Make { tag: u64, work: Box<Work> },
    /// What is in view is watched until it changes and comes to rest, which is
    /// answered once with `Page::moved`; or until it is to stop.
    Watch { tag: u64, wait: Wait },
    Unwatch,
    Guard(Option<Vec<String>>),
    /// The one form the page may send while there is a guard: where to.
    Form(Option<String>),
    /// The answer to the command that came with this ticket.
    Reply { ticket: u64, text: String },
    /// Open in the system's browser.
    OpenSystem(String),
    /// Download `id` may be saved, or not.
    Download { id: u64, go: bool },
    /// The answer to the page that asked for files with this number: these, or
    /// none.
    Files { id: u64, files: Option<Vec<PathBuf>> },
    /// The answer to what the page asked with this number. `keep`: the host
    /// may always use it from now on.
    Permit { id: u64, host: String, kind: Permission, allow: bool, keep: bool },
    Redraw,
}

/// Where a click goes that was given a point. `what`: the element there, when
/// it is none with a reference.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct At {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) what: Option<String>,
    /// How large the page showed when it was found there.
    pub(super) size: Option<(f64, f64)>,
}

/// `e14`, or `<canvas> at 300,200` for what has no reference.
pub(super) fn clicks(id: u32, at: Option<&At>) -> String {
    match at {
        Some(At { x, y, what: Some(what), .. }) => format!("<{}> at {x},{y}", tidy(what)),
        _ => format!("e{id}"),
    }
}

/// The same with its name.
fn clicks_named(id: u32, name: &str, at: Option<&At>) -> String {
    if at.is_some_and(|at| at.what.is_some()) { clicks(id, at) } else { named(id, name) }
}

/// The files that go with a click.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Files {
    pub(super) paths: Vec<PathBuf>,
    /// The host that may have them; `None` until the person allowed it.
    pub(super) to: Option<String>,
}

/// What a step does.
#[derive(Clone, Debug)]
pub(super) enum Act {
    /// `link`: the element whose link this follows.
    Open { url: String, link: Option<(u32, String)> },
    /// `at`: only once `ClickAt` found what is there.
    Click { id: u32, name: String, href: Option<String>, at: Option<At>, files: Option<Files>, how: How },
    /// Becomes a `Click` as soon as the page said what is there, and is one
    /// in all that follows.
    ClickAt { x: f64, y: f64, files: Option<Files>, how: How },
    /// The mouse goes there and stays.
    Hover(End),
    Drag { from: End, to: Goal<End> },
    Scroll { way: Way, screens: u32, id: Option<u32> },
    Type { id: u32, name: String, text: String, password: bool },
    /// `id`: `None` for the page itself, and until it is known what has the
    /// focus. `href`: the link it follows. `password`: that is a password's.
    Press { key: Key, id: Option<u32>, name: String, href: Option<String>, password: bool },
    Read(Vec<u32>),
    Show(Show),
    Part(usize),
    Until(Until),
    Back,
    Forward,
    Reload,
    Shot(PathBuf, Order),
    Recognise(Option<u32>),
    Point(Point),
    /// Find the element of a step of a flow, and become that step.
    Seek { order: Box<webflow::Order>, files: Vec<PathBuf> },
    /// Keep the file of download `id`. Not a step of its own: it is only
    /// held by a prompt.
    Download { id: u64, name: String },
    /// The person handed back: what they changed is read.
    HandBack,
}

impl Act {
    /// The step a command asks for; `None` for those that only ask.
    pub(super) fn of(command: Command) -> Option<Act> {
        Some(match command {
            Command::Open(url) => Act::Open { url, link: None },
            Command::Read(ids) => Act::Read(ids),
            Command::Click(id) => Act::click(id, How::default()),
            Command::ClickAt(x, y) => Act::ClickAt { x, y, files: None, how: How::default() },
            Command::ClickAs(Spot::Ref(id), how) => Act::click(id, how),
            Command::ClickAs(Spot::At(x, y), how) => Act::ClickAt { x, y, files: None, how },
            Command::Hover(spot) => Act::Hover(End::of(spot)),
            Command::Drag(from, to) => {
                let to = match to {
                    Goal::To(spot) => Goal::To(End::of(spot)),
                    Goal::By(dx, dy) => Goal::By(dx, dy),
                };
                Act::Drag { from: End::of(from), to }
            }
            Command::Scroll(way, screens, id) => Act::Scroll { way, screens, id },
            Command::Show(show) => Act::Show(show),
            Command::AndRead(command) | Command::AndShow(command, _) | Command::AndUntil(command, _) | Command::AndSays(command, _) | Command::In(command, _) => return Act::of(*command),
            Command::AndFiles(command, files) => return Act::of(*command).map(|act| act.with(files)),
            Command::Part(n) => Act::Part(n),
            Command::Until(until) => Act::Until(until),
            Command::Type(id, text) => Act::Type { id, name: String::new(), text, password: false },
            Command::Press(key, id) => Act::Press { key, id, name: String::new(), href: None, password: false },
            Command::Back => Act::Back,
            Command::Forward => Act::Forward,
            Command::Reload => Act::Reload,
            Command::Shot(file) => Act::Shot(file, Order::default()),
            Command::Picture(file, order) => Act::Shot(file, order),
            Command::Recognise(id) => Act::Recognise(id),
            Command::Point(point) => Act::Point(point),
            Command::Flow(order) => Act::Seek { order, files: Vec::new() },
            Command::Wait(_) | Command::Status | Command::Recorded(..) => return None,
        })
    }

    fn click(id: u32, how: How) -> Act {
        Act::Click { id, name: String::new(), href: None, at: None, files: None, how }
    }

    /// The same click with files for the page, if there are any.
    pub(super) fn with(mut self, paths: Vec<PathBuf>) -> Act {
        if let Act::Click { files, .. } | Act::ClickAt { files, .. } = &mut self {
            *files = (!paths.is_empty()).then_some(Files { paths, to: None });
        } else if let Act::Seek { files, .. } = &mut self {
            *files = paths;
        }
        self
    }

    /// What a step of a flow does once its element is found, as `id`, and that
    /// it is dragged to, as `to`; `None` for one that only looks where the page
    /// is.
    pub(super) fn found(order: &webflow::Order, files: &[PathBuf], id: Option<u32>, to: Option<u32>) -> Option<Act> {
        let step = &order.step;
        Some(match (step.does, id) {
            (Does::Click, Some(id)) => Act::click(id, step.how.clone()).with(files.to_vec()),
            (Does::Hover, Some(id)) => Act::Hover(End::element(id)),
            (Does::Drag, Some(id)) => {
                let by = || step.by.map(|(dx, dy)| Goal::By(dx, dy));
                Act::Drag { from: End::element(id), to: to.map(|to| Goal::To(End::element(to))).or_else(by)? }
            }
            (Does::Type, Some(id)) => Act::Type { id, name: String::new(), text: order.text.clone().unwrap_or_default(), password: false },
            (Does::Press, id) => Act::Press { key: Key::named(step.key.as_deref()?)?, id, name: String::new(), href: None, password: false },
            (Does::Scroll, id) => {
                let (way, screens) = step.way.as_ref()?;
                Act::Scroll { way: Way::named(way)?, screens: *screens, id }
            }
            (Does::Back, _) => Act::Back,
            (Does::Forward, _) => Act::Forward,
            (Does::Reload, _) => Act::Reload,
            (Does::Wait, _) => Act::Until(Until::of(step.until.as_ref()?)?),
            (Does::Open | Does::Click | Does::Hover | Does::Drag | Does::Type, _) => return None,
        })
    }

    /// It as a step of a flow, as far as that is known before it lands: its
    /// element is told later. `None` for what only looks.
    pub(super) fn record(&self) -> Option<Recorded> {
        let mut step = webflow::Step::new(match self {
            Act::Open { .. } => Does::Open,
            Act::Click { .. } => Does::Click,
            Act::Hover(_) => Does::Hover,
            Act::Drag { .. } => Does::Drag,
            Act::Type { .. } => Does::Type,
            Act::Press { .. } => Does::Press,
            Act::Scroll { .. } => Does::Scroll,
            Act::Back => Does::Back,
            Act::Forward => Does::Forward,
            Act::Reload => Does::Reload,
            Act::Until(_) => Does::Wait,
            _ => return None,
        });
        match self {
            Act::Open { url, .. } => step.url = Some(url.clone()),
            Act::Click { how, .. } => step.how = how.clone(),
            Act::Drag { to: Goal::By(dx, dy), .. } => step.by = Some((*dx, *dy)),
            Act::Press { key, .. } => step.key = Some(key.name().into()),
            Act::Scroll { way, screens, .. } => step.way = Some((way.name().into(), *screens)),
            Act::Until(until) => step.until = Some(until.kept(None)?),
            _ => {}
        }
        let typed = if let Act::Type { text, .. } = self { Some(text.clone()) } else { None };
        let files = self.files().map_or(0, |f| f.paths.len());
        Some(Recorded { step, typed, files, problem: None, after_person: false, cut: false })
    }

    /// The files that go with it.
    pub(super) fn files(&self) -> Option<&Files> {
        if let Act::Click { files, .. } | Act::ClickAt { files, .. } = self { files.as_ref() } else { None }
    }

    pub(super) fn verb(&self) -> Verb {
        match self {
            Act::Open { .. } => Verb::Open,
            Act::Click { .. } | Act::ClickAt { .. } => Verb::Click,
            Act::Hover(_) => Verb::Hover,
            Act::Drag { .. } => Verb::Drag,
            Act::Scroll { .. } => Verb::Scroll,
            Act::Type { .. } => Verb::Type,
            Act::Press { .. } => Verb::Press,
            Act::Read(_) | Act::Show(_) | Act::Part(_) | Act::Recognise(_) => Verb::Read,
            Act::Until(_) => Verb::Wait,
            Act::Seek { order, .. } => match order.step.does {
                Does::Open => Verb::Open,
                Does::Click => Verb::Click,
                Does::Hover => Verb::Hover,
                Does::Drag => Verb::Drag,
                Does::Type => Verb::Type,
                Does::Press => Verb::Press,
                Does::Scroll => Verb::Scroll,
                Does::Back => Verb::Back,
                Does::Forward => Verb::Forward,
                Does::Reload => Verb::Reload,
                Does::Wait => Verb::Wait,
            },
            Act::Back => Verb::Back,
            Act::Forward => Verb::Forward,
            Act::Reload => Verb::Reload,
            Act::Shot(..) => Verb::Shot,
            Act::Point(_) => Verb::Point,
            Act::Download { .. } => Verb::Ask,
            Act::HandBack => Verb::You,
        }
    }

    /// The step in the log, after its verb. What is typed is not shown until
    /// the page said that the field is no password field.
    pub(super) fn subject(&self) -> String {
        match self {
            Act::Open { url, .. } => short(url).to_string(),
            Act::Click { id, name, at, how, .. } => format!("{}{}", clicks_named(*id, name, at.as_ref()), how_so(how)),
            Act::ClickAt { x, y, how, .. } => format!("at {x},{y}{}", how_so(how)),
            Act::Hover(end) if end.id.is_none() => format!("at {}", end.short()),
            Act::Hover(end) => end.words(),
            Act::Drag { from, to } => format!("{} {}", from.words(), goes(to, End::words)),
            Act::Scroll { way, screens, id } => {
                let far = if *screens > 1 { format!(", {screens} screens") } else { String::new() };
                let of = id.map(|id| format!(", at e{id}")).unwrap_or_default();
                format!("{}{far}{of}", way.name())
            }
            Act::Type { id, name, text, password } => {
                let chars = text.chars().count();
                let what = if *password {
                    count(chars, "hidden character")
                } else if name.is_empty() || chars > 40 {
                    count(chars, "character")
                } else {
                    quoted(text)
                };
                format!("{what} into {}", format!("e{id} {name}").trim_end())
            }
            Act::Press { key, id: Some(id), name, .. } => format!("{} in {}", key.name(), named(*id, name)),
            Act::Press { key, id: None, .. } => key.name().into(),
            Act::Part(n) => format!("part {n} of the page"),
            Act::Read(ids) if ids.is_empty() => "the page".into(),
            Act::Show(Show::All) => "the page".into(),
            Act::Show(Show::Main) => "the main content".into(),
            Act::Show(Show::Changes(_)) => "what changed".into(),
            Act::Show(Show::Find(text)) => format!("the page for {}", awaited(text)),
            Act::Read(ids) => list(ids),
            Act::Until(until) => until.subject(),
            Act::Seek { order, .. } => order.step.element.as_ref().map_or_else(|| "a step of a flow".into(), |e| tidy(&e.words())),
            Act::Back => "the page before".into(),
            Act::Forward => "the page after".into(),
            Act::Reload => "the page again".into(),
            Act::Shot(file, Order { of, .. }) => {
                let what = match of {
                    Of::View | Of::Small => "the page".into(),
                    Of::Element(id) => format!("e{id}"),
                    Of::Changes(_) => "what changed".into(),
                };
                format!("{what} to {}", file.file_name().unwrap_or_default().to_string_lossy())
            }
            Act::Point(point) => point.subject(&[]),
            Act::Recognise(None) => "the picture of the page".into(),
            Act::Recognise(Some(id)) => format!("the picture of e{id}"),
            Act::Download { name, .. } => format!("download {}", quoted(name)),
            Act::HandBack => "handed back".into(),
        }
    }

    /// The step under way, for the driver bar.
    pub(super) fn doing(&self) -> String {
        match self {
            Act::Open { url, .. } => format!("opening {}", short(url)),
            Act::Click { id, href: Some(href), .. } => format!("click e{id}, opens {}", short(href)),
            Act::Click { id, at, how, .. } => format!("{} {}{}", how.verb(), clicks(*id, at.as_ref()), how.with()),
            Act::ClickAt { x, y, how, .. } => format!("{} at {x},{y}{}", how.verb(), how.with()),
            Act::Hover(end) => format!("hover {}", end.short()),
            Act::Drag { from, to } => format!("drag {} {}", from.short(), goes(to, End::short)),
            Act::Scroll { .. } => format!("scrolling {}", self.subject()),
            Act::Type { id, .. } => format!("typing into e{id}"),
            Act::Press { key, id, href: Some(href), .. } => format!("press {}, opens {}", key_in(*key, *id), short(href)),
            Act::Press { key, id, .. } => format!("press {}", key_in(*key, *id)),
            Act::Read(_) | Act::Show(_) | Act::Part(_) | Act::Recognise(_) => format!("reading {}", self.subject()),
            Act::Until(until) => format!("waiting {}", until.subject()),
            Act::Seek { .. } => format!("looking for {}", self.subject()),
            Act::Back => "going back".into(),
            Act::Forward => "going forward".into(),
            Act::Reload => "loading the page again".into(),
            Act::Shot(..) => "taking a picture".into(),
            Act::Point(_) => format!("pointing {}", self.subject()),
            Act::Download { name, .. } => format!("downloading {}", quoted(name)),
            Act::HandBack => "reading what you changed".into(),
        }
    }

    /// The step once it ended, for the driver bar.
    pub(super) fn did(&self, ok: bool) -> String {
        let (did, could_not) = match self {
            Act::Open { url, .. } => (format!("opened {}", short(url)), format!("open {}", short(url))),
            Act::Click { id, at, how, .. } => {
                let what = format!("{}{}", clicks(*id, at.as_ref()), how.with());
                (format!("{}ed {what}", how.verb()), format!("{} {what}", how.verb()))
            }
            Act::ClickAt { x, y, how, .. } => {
                let what = format!("at {x},{y}{}", how.with());
                (format!("{}ed {what}", how.verb()), format!("{} {what}", how.verb()))
            }
            Act::Hover(end) => (format!("hovered {}", end.short()), format!("hover {}", end.short())),
            Act::Drag { from, to } => {
                let what = format!("{} {}", from.short(), goes(to, End::short));
                (format!("dragged {what}"), format!("drag {what}"))
            }
            Act::Scroll { .. } => (format!("scrolled {}", self.subject()), format!("scroll {}", self.subject())),
            Act::Type { id, .. } => (format!("typed into e{id}"), format!("type into e{id}")),
            Act::Press { key, id, .. } => (format!("pressed {}", key_in(*key, *id)), format!("press {}", key_in(*key, *id))),
            Act::Read(_) | Act::Show(_) | Act::Part(_) | Act::Recognise(_) => (format!("read {}", self.subject()), format!("read {}", self.subject())),
            Act::Until(until) => until.did(),
            Act::Seek { .. } => (format!("found {}", self.subject()), format!("find {}", self.subject())),
            Act::Back => ("went back".into(), "go back".into()),
            Act::Forward => ("went forward".into(), "go forward".into()),
            Act::Reload => ("loaded the page again".into(), "load the page again".into()),
            Act::Shot(..) => ("took a picture".into(), "take a picture".into()),
            Act::Point(point) => point.did(),
            Act::Download { name, .. } => (format!("downloaded {}", quoted(name)), format!("download {}", quoted(name))),
            Act::HandBack => return "you handed back".into(),
        };
        if ok { did } else { format!("couldn’t {could_not}") }
    }

    /// What the agent is told of a step the person's take over ended:
    /// `begun` when it had already reached the page.
    pub(super) fn cut(&self, begun: bool) -> String {
        match (self, begun) {
            (Act::Open { url, .. }, false) => format!("{} was not opened", short(url)),
            (Act::Open { url, .. }, true) => format!("{} was loading", short(url)),
            (Act::Click { id, at, .. }, false) => format!("{} was not pressed", clicks(*id, at.as_ref())),
            (Act::Click { id, at, .. }, true) => format!("{} was already pressed", clicks(*id, at.as_ref())),
            (Act::ClickAt { x, y, .. }, _) => format!("nothing was pressed at {x},{y}"),
            (Act::Hover(end), false) => format!("the mouse was not moved to {}", end.short()),
            (Act::Hover(end), true) => format!("the mouse was already on {}", end.short()),
            (Act::Drag { from, .. }, false) => format!("{} was not dragged", from.short()),
            (Act::Drag { from, to }, true) => format!("{} was already dragged {}", from.short(), goes(to, End::short)),
            (Act::Scroll { .. }, false) => "the page was not scrolled".into(),
            (Act::Scroll { .. }, true) => "the page was being scrolled".into(),
            (Act::Type { id, .. }, false) => format!("nothing was typed into e{id}"),
            (Act::Type { id, .. }, true) => format!("e{id} was already filled"),
            (Act::Press { key, .. }, false) => format!("{} was not pressed", key.name()),
            (Act::Press { key, .. }, true) => format!("{} was already pressed", key.name()),
            (Act::Read(_) | Act::Show(_) | Act::Part(_) | Act::Recognise(_), _) => "the page was not read".into(),
            (Act::Until(_), _) => "the wait is over".into(),
            (Act::Seek { .. }, _) => "nothing was done yet".into(),
            (Act::Point(_), _) => "nothing was pointed at".into(),
            (Act::Shot(..), false) => "no picture was taken".into(),
            (Act::Shot(..), true) => "the picture was being taken".into(),
            (Act::Download { name, .. }, _) => format!("{} was not downloaded", quoted(name)),
            (Act::Back | Act::Forward | Act::Reload | Act::HandBack, false) => "the page was left as it was".into(),
            (Act::Back | Act::Forward | Act::Reload | Act::HandBack, true) => "the page was loading".into(),
        }
    }

    /// The same of one that was stopped while the page was at it.
    pub(super) fn cut_short(&self) -> String {
        let what = match self {
            Act::Click { id, at, .. } => format!("{} may or may not have been pressed", clicks(*id, at.as_ref())),
            Act::Type { id, .. } => format!("e{id} may or may not have been filled"),
            Act::Press { key, .. } => format!("{} may or may not have been pressed", key.name()),
            // It is called off, unless it was over that very moment.
            Act::Drag { from, .. } => format!("the drag of {} was called off, unless it had just ended", from.short()),
            _ => return self.cut(true),
        };
        format!("{what}; read the page")
    }

    /// The same, as a note in the log.
    pub(super) fn cut_note(&self) -> &'static str {
        match self {
            Act::Open { .. } => "not opened",
            Act::Click { .. } | Act::ClickAt { .. } | Act::Press { .. } => "not pressed",
            Act::Type { .. } => "not typed",
            Act::Drag { .. } => "not dragged",
            Act::Download { .. } => "not downloaded",
            _ => "stopped",
        }
    }
}

impl Act {
    /// Ends the download this holds, which was not allowed.
    pub(super) fn no_download(&self) -> Option<Effect> {
        if let Act::Download { id, .. } = self { Some(Effect::Download { id: *id, go: false }) } else { None }
    }

    /// The element it lands on, which has to be one it can. A click at a point
    /// has none until what is there was found by that.
    pub(super) fn aim(&self) -> Option<u32> {
        match self {
            Act::Click { id, .. } | Act::Type { id, .. } | Act::Press { id: Some(id), .. } => Some(*id),
            Act::Hover(end) => end.id,
            _ => None,
        }
    }

    /// Whether it is a click as any other, which may turn something on or off.
    pub(super) fn turns(&self) -> bool {
        match self {
            Act::Click { how, .. } => how.is_plain(),
            act => matches!(act, Act::Press { .. }),
        }
    }

    /// It types into something, for which many pages ask their server for more.
    pub(super) fn types(&self) -> bool {
        matches!(self, Act::Type { .. } | Act::Press { key: Key::Backspace | Key::Delete, .. })
    }

    /// What was pressed, for the first line of its reply.
    pub(super) fn pressed(&self) -> String {
        match self {
            Act::Click { id, name, at, how, .. } => format!(", {}ed {}{}", how.verb(), clicks_named(*id, name, at.as_ref()), how.with()),
            Act::Hover(end) => format!(", hovered {}", end.words()),
            Act::Drag { from, to } => format!(", dragged {} {}", from.words(), goes(to, End::words)),
            Act::Press { key, id: Some(id), name, .. } => format!(", pressed {} in {}", key.name(), named(*id, name)),
            _ => String::new(),
        }
    }

    /// How a reply names it as what began a load.
    pub(super) fn noun(&self) -> &'static str {
        match self {
            Act::Click { .. } => "this click",
            Act::Hover(_) => "this hover",
            Act::Drag { .. } => "this drag",
            Act::Press { .. } => "this key",
            Act::Scroll { .. } => "this scroll",
            Act::Type { .. } => "this step",
            _ => "this page",
        }
    }

    /// Whether the page may ask a server for something, or go to another page,
    /// because of it. Any other key, and typing, mostly do neither.
    pub(super) fn starts(&self, kind: Option<ElementKind>) -> bool {
        match self {
            Act::Press { key, .. } => matches!(key, Key::Return | Key::Space),
            Act::Type { .. } => matches!(kind, Some(ElementKind::Select | ElementKind::Check | ElementKind::Radio)),
            _ => true,
        }
    }

    /// Whether the page settles after it.
    pub(super) fn acts(&self) -> bool {
        !matches!(self, Act::Read(_) | Act::Show(_) | Act::Part(_) | Act::Until(_) | Act::Shot(..) | Act::Recognise(_) | Act::Point(_) | Act::Download { .. } | Act::HandBack | Act::Seek { .. })
    }
}
