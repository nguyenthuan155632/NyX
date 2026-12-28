use super::dialogs::{can_ask, is_option, takes};
use super::*;
use crate::pagescript::mouse::{Goal, How, Spot};

/// What an agent asks of the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Open(String),
    Read(Vec<u32>),
    /// Read only this of the page.
    Show(Show),
    /// Read on from an earlier `Read` of the page: its part of this number,
    /// from 2 on.
    Part(usize),
    Click(u32),
    Type(u32, String),
    /// Press a key on an element, or on what has the focus.
    Press(Key, Option<u32>),
    /// Wait for a prompt's answer (`Some(id)`), or for the person to hand
    /// back; that one ends as soon as the page needs the person.
    Wait(Option<u32>),
    /// Wait for the page itself, not for the person.
    Until(Until),
    Back,
    Forward,
    Reload,
    Shot(PathBuf),
    Status,
    /// A picture of less, or with the numbers of the elements in it.
    Picture(PathBuf, Order),
    /// The text in the picture of what is in view, or of an element.
    Recognise(Option<u32>),
    /// Click what is at a point of the page as it shows, in its pixels.
    ClickAt(f64, f64),
    /// A click that is no plain one.
    ClickAs(Spot, How),
    /// Move the mouse there, and leave it.
    Hover(Spot),
    Drag(Spot, Goal<Spot>),
    /// Scroll so many screens; an element, or what scrolls around it, or the
    /// page.
    Scroll(Way, u32, Option<u32>),
    /// Show the person something in the page.
    Point(Point),
    /// One that acts, and then a `Read` of the page, told together.
    AndRead(Box<Command>),
    /// The same with a `Show`.
    AndShow(Box<Command>, Show),
    /// One that acts, answered once this is so of the page after it.
    AndUntil(Box<Command>, Until),
    /// A click, with files for the page should it ask for some because of it.
    AndFiles(Box<Command>, Vec<PathBuf>),
    /// One that says this to what the page asks because of it.
    AndSays(Box<Command>, Dialogs),
    /// An `Open` in a page of this engine.
    In(Box<Command>, Engine),
    /// A step of a flow, whose element is to be found first.
    Flow(Box<webflow::Order>),
    /// The steps done in the page, or so many of the last, as a flow that ends
    /// once this text is there.
    Recorded(Option<usize>, Option<String>),
}

/// What goes with a command that acts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct More {
    pub(super) reads: Option<Show>,
    pub(super) until: Option<Until>,
    pub(super) files: Vec<PathBuf>,
    pub(super) dialogs: Option<Dialogs>,
    /// The engine an `open` names.
    pub engine: Option<Engine>,
}

impl More {
    /// The page is read after it.
    pub fn reads(&self) -> bool {
        self.reads.is_some()
    }

    /// The same with its files as they are on the disk (see `sendable`), or
    /// why one of them cannot be given.
    pub fn found(self) -> Result<More, String> {
        let files = self.files.iter().map(|f| sendable(f)).collect::<Result<_, _>>()?;
        Ok(More { files, ..self })
    }
}

/// The file at `path`, when a page can be given it: a link is followed, so
/// that the person is asked about the file that is sent.
pub fn sendable(path: &Path) -> Result<PathBuf, String> {
    use std::io::{Error, ErrorKind};
    let says = |why: &str| format!("{}: {why}", tidy(&path.to_string_lossy()));
    let fails = |e: Error| match e.kind() {
        ErrorKind::NotFound => says("there is no such file"),
        ErrorKind::PermissionDenied => says("NyX may not read it"),
        _ => says(&e.to_string()),
    };
    let real = path.canonicalize().map_err(fails)?;
    let kind = real.metadata().map_err(fails)?;
    if kind.is_dir() {
        return Err(says("that is a folder; only files can be given"));
    }
    // Opening a pipe would wait for whoever writes to it.
    if !kind.is_file() {
        return Err(says("that is no regular file"));
    }
    std::fs::File::open(&real).map_err(fails)?;
    Ok(real)
}

impl Command {
    /// Whether it does something in the page: not one that goes to an address,
    /// waits, or looks.
    pub fn acts(&self) -> bool {
        match self {
            Command::Click(_) | Command::Type(..) | Command::Press(..) | Command::Back | Command::Forward | Command::Reload => true,
            Command::ClickAt(..) | Command::ClickAs(..) | Command::Hover(_) | Command::Drag(..) | Command::Scroll(..) => true,
            Command::Flow(order) => !order.looks,
            Command::AndRead(command) | Command::AndShow(command, _) | Command::AndUntil(command, _) | Command::AndFiles(command, _) | Command::AndSays(command, _) | Command::In(command, _) => command.acts(),
            _ => false,
        }
    }

    /// The command that acts, and what goes with it.
    pub fn first(self) -> (Command, More) {
        match self {
            Command::AndRead(command) => {
                let (command, more) = command.first();
                (command, More { reads: Some(Show::All), ..more })
            }
            Command::AndShow(command, show) => {
                let (command, more) = command.first();
                (command, More { reads: Some(show), ..more })
            }
            Command::AndUntil(command, until) => {
                let (command, more) = command.first();
                (command, More { until: Some(until), ..more })
            }
            Command::AndFiles(command, files) => {
                let (command, more) = command.first();
                (command, More { files, ..more })
            }
            Command::AndSays(command, dialogs) => {
                let (command, more) = command.first();
                (command, More { dialogs: Some(dialogs), ..more })
            }
            Command::In(command, engine) => {
                let (command, more) = command.first();
                (command, More { engine: Some(engine), ..more })
            }
            command => (command, More::default()),
        }
    }

    /// The other way round.
    pub fn and(self, more: More) -> Command {
        let command = if let Some(engine) = more.engine { Command::In(Box::new(self), engine) } else { self };
        let command = if more.files.is_empty() { command } else { Command::AndFiles(Box::new(command), more.files) };
        let command = if let Some(dialogs) = more.dialogs { Command::AndSays(Box::new(command), dialogs) } else { command };
        let command = match more.until {
            Some(until) => Command::AndUntil(Box::new(command), until),
            None => command,
        };
        match more.reads {
            None => command,
            Some(Show::All) => Command::AndRead(Box::new(command)),
            Some(show) => Command::AndShow(Box::new(command), show),
        }
    }
}

/// Why two of these do not go together.
pub(super) const ONE_SHOW: &str = "one of --find, --changes and --main is given, once, and no --part, --ocr or reference with it";

/// The commands `--read`, `--until-text` and `--until-gone` go with.
const ACTS: [&str; 10] = ["open", "click", "hover", "drag", "press", "type", "back", "forward", "reload", "scroll"];

/// Which of `words` is a text that may look like a flag but is none, by where
/// it stands: what `type` types, what is waited for, the files of `click`, and
/// what is said to a dialog.
pub fn is_text(words: &[String], at: usize) -> bool {
    if words.first().is_some_and(|w| w == "flow") {
        let mut text = false;
        for word in &words[1..at.min(words.len())] {
            text = !text && matches!(word.as_str(), "--done-text" | "--find");
        }
        return text;
    }
    if let Some(verb) = words.first().filter(|w| matches!(w.as_str(), "report" | "session")) {
        const TEXTS: [&str; 7] = ["--expected", "--actual", "--text", "--blocked", "--goal", "--data", "--assert"];
        let (mut text, mut step) = (false, verb == "report");
        for word in &words[1..at.min(words.len())] {
            text = !text && (TEXTS.contains(&word.as_str()) || step && word == "step");
            step = false;
        }
        return text;
    }
    let acts = words.first().is_some_and(|verb| ACTS.contains(&verb.as_str()));
    // The words so far that are no flag, and whether the next is a text.
    let (mut plain, mut text) = (0, false);
    for (i, word) in words.iter().enumerate().take(at + 1).skip(1) {
        let typed = words[0] == "type" && plain == 1;
        let is = text || typed;
        if i == at {
            return is;
        }
        if text {
            text = false;
        } else if !typed
            && (acts && matches!(word.as_str(), "--find" | "--until-text" | "--until-gone")
                || words[0] == "read" && word == "--find"
                || words[0] == "click" && word == "--file"
                || words[0] == "wait" && i == 1 && matches!(word.as_str(), "--text" | "--gone"))
        {
            text = true;
        } else if !typed && can_ask(&words[0]) && is_option(word) {
            text = takes(word, words.get(i + 1));
        } else if typed || !matches!(word.as_str(), "--read" | "--changes" | "--main") && !["--until-", "--find=", "--changes="].iter().any(|flag| word.starts_with(flag)) {
            plain += 1;
        }
    }
    text || words.first().is_some_and(|w| w == "type") && plain == 1
}

/// `args` without what goes with a command that acts, and that.
fn without_more(args: &[String]) -> Result<(Vec<String>, More), String> {
    let mut more = More::default();
    let reads = args.first().is_some_and(|verb| verb == "read");
    if !reads && !args.first().is_some_and(|verb| ACTS.contains(&verb.as_str())) {
        return Ok((args.to_vec(), more));
    }
    let show = |of: Show, more: &mut More| match &more.reads {
        None | Some(Show::All) => {
            more.reads = Some(of);
            Ok(())
        }
        Some(_) => Err(ONE_SHOW.to_string()),
    };
    let mut left = vec![args[0].clone()];
    let mut at = 1;
    while let Some(word) = args.get(at) {
        let flag = if is_text(args, at) { "" } else { word.as_str() };
        let (name, given) = flag.split_once('=').map_or((flag, None), |(name, text)| (name, Some(text.to_string())));
        match name {
            "--read" if given.is_none() && !reads => drop(more.reads.get_or_insert(Show::All)),
            "--changes" => show(Show::Changes(given.map(|n| number_of("text", &n)).transpose()?), &mut more)?,
            "--main" if given.is_none() => show(Show::Main, &mut more)?,
            "--find" => {
                let text = given.or_else(|| {
                    at += 1;
                    args.get(at).cloned()
                });
                let text = text.filter(|t| !tidy(t).is_empty()).ok_or("--find needs the text to look for, in quotes")?;
                show(Show::Find(text), &mut more)?;
            }
            _ if reads => left.push(word.clone()),
            "--until-text" | "--until-gone" => {
                let text = given.or_else(|| {
                    at += 1;
                    args.get(at).cloned()
                });
                let text = text.filter(|t| !tidy(t).is_empty()).ok_or_else(|| format!("{name} needs the text to wait for, in quotes"))?;
                if more.until.is_some() {
                    return Err("one of --until-text and --until-gone goes with a command, once".into());
                }
                more.until = Some(if name == "--until-text" { Until::Text(text) } else { Until::Gone(text) });
            }
            "--chrome" | "--webkit" if args[0] == "open" && given.is_none() => {
                if more.engine.is_some() {
                    return Err("one of --chrome and --webkit goes with open, once".into());
                }
                more.engine = Some(if name == "--chrome" { Engine::Chrome } else { Engine::WebKit });
            }
            "--accept-dialog" | "--dialog-answer" => {
                let next = args.get(at + 1).filter(|_| given.is_none() && takes(name, args.get(at + 1)));
                at += usize::from(next.is_some());
                more.dialogs = Some(Dialogs::option(more.dialogs.take(), &args[0], name, given, next.cloned())?);
            }
            "--file" if args[0] != "click" => return Err("--file goes with click only".into()),
            "--file" => {
                let file = given.or_else(|| {
                    at += 1;
                    args.get(at).cloned()
                });
                let file = file.filter(|f| f.starts_with('/')).ok_or("--file needs the full path of one file")?;
                more.files.push(file.into());
            }
            _ => left.push(word.clone()),
        }
        at += 1;
    }
    Ok((left, more))
}

/// `300,200` as a point.
pub(super) fn point(word: &str) -> Option<(f64, f64)> {
    let number = |n: &str| if n.bytes().all(|b| b.is_ascii_digit() || b == b'.') { n.parse::<f64>().ok() } else { None };
    let (x, y) = word.split_once(',')?;
    Some((number(x)?, number(y)?))
}

/// What the page is waited for.
#[derive(Clone, Debug, PartialEq)]
pub enum Until {
    /// This is in the text of the page, as `Command::Read` gives it.
    Text(String),
    /// It is not in it any more.
    Gone(String),
    /// Nothing loads and nothing in the page has changed for a moment.
    Quiet,
    /// What is in view looks different, and has come to rest.
    Changed,
}

impl Until {
    /// What a step of a flow waits for.
    pub(super) fn of(wait: &webflow::Wait) -> Option<Until> {
        let gone = || wait.gone.clone().map(Until::Gone);
        wait.text.clone().map(Until::Text).or_else(gone).or(wait.quiet.then_some(Until::Quiet))
    }

    /// The same the other way round; `None` for what only pictures tell.
    pub(super) fn kept(&self, seconds: Option<u64>) -> Option<webflow::Wait> {
        let wait = webflow::Wait { seconds, ..webflow::Wait::default() };
        Some(match self {
            Until::Text(text) => webflow::Wait { text: Some(tidy(text)), ..wait },
            Until::Gone(text) => webflow::Wait { gone: Some(tidy(text)), ..wait },
            Until::Quiet => webflow::Wait { quiet: true, ..wait },
            Until::Changed => return None,
        })
    }

    /// The words after `wait`, of which the first is a flag.
    fn parse(words: &[String]) -> Result<Until, String> {
        let (flag, text) = match words {
            [flag] if flag == "--quiet" => return Ok(Until::Quiet),
            [flag] if flag == "--changed" => return Ok(Until::Changed),
            [flag, text] => (flag.as_str(), text.as_str()),
            [word] => word.split_once('=').unwrap_or((word, "")),
            _ => ("", ""),
        };
        let until = match flag {
            "--text" => Until::Text(text.into()),
            "--gone" => Until::Gone(text.into()),
            _ => return Err("wait takes one of --text \"TEXT\", --gone \"TEXT\", --quiet and --changed, with TEXT in quotes".into()),
        };
        if tidy(text).is_empty() { Err(format!("{flag} needs the text to wait for, in quotes")) } else { Ok(until) }
    }

    /// The script that tells when it is so, as wait `n`.
    pub(super) fn script(&self, n: u64) -> String {
        match self {
            Until::Text(text) => pagescript::wait(n, text, false),
            Until::Gone(text) => pagescript::wait(n, text, true),
            Until::Quiet => pagescript::rest(n, REST, false),
            // The web view watches for it (see `Page::looks_on`).
            Until::Changed => String::new(),
        }
    }

    /// The step in the log, after its verb.
    pub(super) fn subject(&self) -> String {
        match self {
            Until::Text(text) => format!("for {}", awaited(text)),
            Until::Gone(text) => format!("for {} to go", awaited(text)),
            Until::Quiet => "for the page to be quiet".into(),
            Until::Changed => "for what is in view to change".into(),
        }
    }

    /// The step once it ended, and what could not be done.
    pub(super) fn did(&self) -> (String, String) {
        match self {
            Until::Text(text) => (format!("saw {}", awaited(text)), format!("find {}", awaited(text))),
            Until::Gone(text) => (format!("saw {} go", awaited(text)), format!("see {} go", awaited(text))),
            Until::Quiet => ("saw the page be quiet".into(), "see the page be quiet".into()),
            Until::Changed => ("saw the page change".into(), "see the page change".into()),
        }
    }

    /// What the agent is told when it is so.
    pub(super) fn met(&self) -> String {
        match self {
            Until::Text(text) => format!("ok  {} is on the page", awaited(text)),
            Until::Gone(text) => format!("ok  {} is not on the page", awaited(text)),
            Until::Quiet => "ok  the page is quiet".into(),
            Until::Changed => "ok  what is in view changed".into(),
        }
    }

    /// What it is told when that did not come in time. `loads`: the page is
    /// not all there yet, or goes on to another.
    pub(super) fn missed(&self, loads: bool) -> String {
        let why = match self {
            _ if loads => "the page still loads".into(),
            Until::Text(text) => format!("{} is not on the page yet", awaited(text)),
            Until::Gone(text) => format!("{} is still on the page", awaited(text)),
            Until::Quiet => "the page keeps changing".into(),
            Until::Changed => "nothing in view changed and came to rest".into(),
        };
        format!("timed-out  {why}; see what is there with nyx web read, then go on or wait again")
    }
}

/// `text` in quotes, cut when long.
pub(super) fn awaited(text: &str) -> String {
    let text = tidy(text);
    match text.char_indices().nth(AWAITED) {
        Some((end, _)) => quoted(&format!("{}…", &text[..end])),
        None => quoted(&text),
    }
}

/// How long the words after `nyx web` wait for the page to be as they say, with
/// the `timeout` given or without; `None` for what waits for something else.
pub fn waits_for_page(words: &[String], timeout: Option<Duration>) -> Option<Duration> {
    match parse_command(words).ok()?.first() {
        // It may have to be found first.
        (Command::Flow(order), _) if order.step.until.is_some() => Some(timeout.unwrap_or(if order.step.does == Does::Wait { CHANGES } else { PATIENCE }) + SEEKS),
        (Command::Until(_), _) => Some(timeout.unwrap_or(CHANGES)),
        (_, More { until: Some(_), .. }) => Some(timeout.unwrap_or(PATIENCE)),
        _ => None,
    }
}

/// `e14` as 14, with `letter` `e`.
pub(super) fn numbered(word: &str, letter: char) -> Option<u32> {
    let digits = word.strip_prefix(letter)?;
    if digits.bytes().all(|b| b.is_ascii_digit()) { digits.parse().ok() } else { None }
}

/// The words after `nyx web`, as the command line sent them.
pub fn parse_command(args: &[String]) -> Result<Command, String> {
    let (args, mut more) = without_more(args)?;
    let (word, rest) = args.split_first().ok_or("no command given")?;
    if word == "read"
        && let Some(show) = more.reads.take()
    {
        return if rest.is_empty() { Ok(Command::Show(show)) } else { Err(ONE_SHOW.into()) };
    }
    let command = parse_alone(word, rest)?;
    if !more.files.is_empty() && matches!(command, Command::ClickAs(..)) {
        return Err("--file goes with a plain click only".into());
    }
    Ok(command.and(more))
}

/// `word` and the `rest` after it, which has no flag that goes with others.
fn parse_alone(word: &String, rest: &[String]) -> Result<Command, String> {
    let element = |w: &String| numbered(w, 'e').ok_or_else(|| format!("{w:?} is not a reference like e14"));
    let alone = |command: Command| if rest.is_empty() { Ok(command) } else { Err(format!("{word} takes nothing after it")) };
    match word.as_str() {
        "open" => {
            let url = rest.join(" ");
            if url.trim().is_empty() { Err("open needs an address".into()) } else { Ok(Command::Open(url)) }
        }
        "read" if rest.iter().any(|w| w == "--ocr") => match rest {
            [_] => Ok(Command::Recognise(None)),
            [flag, id] | [id, flag] if flag == "--ocr" => Ok(Command::Recognise(Some(element(id)?))),
            _ => Err("read --ocr takes at most one reference, like e14, and nothing else".into()),
        },
        "read" if rest.iter().any(|w| w.starts_with("--part")) => {
            let number = match rest {
                [flag, n] if flag == "--part" => Some(n.as_str()),
                [word] => word.strip_prefix("--part="),
                _ => None,
            };
            let number = number.filter(|n| n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok());
            match number {
                None | Some(0) => Err("--part takes the number of a part, like 2, and no reference goes with it".into()),
                Some(1) => Ok(Command::Read(Vec::new())),
                Some(n) => Ok(Command::Part(n)),
            }
        }
        "read" => Ok(Command::Read(rest.iter().map(element).collect::<Result<_, _>>()?)),
        "click" => mouse::click(rest),
        "hover" => mouse::hover(rest),
        "drag" => mouse::drag(rest),
        "scroll" => {
            const USAGE: &str = "scroll takes up, down, top or bottom, then a number of screens, then a reference, and each may be left out";
            let mut rest = rest;
            let mut next = |fits: &dyn Fn(&str) -> bool| {
                let (word, others) = rest.split_first().filter(|(word, _)| fits(word))?;
                rest = others;
                Some(word)
            };
            let way = next(&|w| Way::named(w).is_some()).and_then(|w| Way::named(w)).unwrap_or(Way::Down);
            let screens = next(&|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()));
            let id = next(&|w| numbered(w, 'e').is_some()).and_then(|w| numbered(w, 'e'));
            if !rest.is_empty() || (screens.is_some() && matches!(way, Way::Top | Way::Bottom)) {
                return Err(USAGE.into());
            }
            let screens = screens.map_or(Some(1), |n| n.parse().ok()).filter(|n| (1..=MOST_SCREENS).contains(n));
            let screens = screens.ok_or_else(|| format!("scroll goes from 1 to {MOST_SCREENS} screens"))?;
            Ok(Command::Scroll(way, screens, id))
        }
        "shot" => {
            const USAGE: &str = "shot needs the full path of one file, and before it one of a reference, --small and --changes, or none; --marks goes with each, once";
            let (flags, plain): (Vec<&String>, Vec<&String>) = rest.iter().partition(|w| w.starts_with("--"));
            let (id, file) = match plain[..] {
                [file] => (None, file),
                [id, file] => (Some(element(id)?), file),
                _ => return Err(USAGE.into()),
            };
            let has = |name: &str| flags.iter().filter(|w| **w == name).count();
            let numbers: Vec<u32> = flags.iter().filter_map(|w| w.strip_prefix("--changes=")).map(|n| number_of("picture", n)).collect::<Result<_, _>>()?;
            let (marks, small, changes) = (has("--marks"), has("--small"), has("--changes") + numbers.len());
            if !file.starts_with('/') || marks > 1 || marks + small + changes != flags.len() || small + changes + usize::from(id.is_some()) > 1 {
                return Err(USAGE.into());
            }
            let of = match id {
                Some(id) => Of::Element(id),
                None if small == 1 => Of::Small,
                None if changes == 1 => Of::Changes(numbers.first().copied()),
                None => Of::View,
            };
            let order = Order { of, marks: marks == 1 };
            Ok(if order == Order::default() { Command::Shot(file.into()) } else { Command::Picture(file.into(), order) })
        }
        "type" => match rest {
            [id, text] => Ok(Command::Type(element(id)?, text.clone())),
            _ => Err("type needs a reference and one text, in quotes".into()),
        },
        "press" => match rest {
            [key, on @ ..] if on.len() < 2 => {
                let Some(key) = Key::named(key) else {
                    return Err(format!("{key:?} is not a key it can press; those are {}", Key::ALL.map(Key::name).join(", ")));
                };
                Ok(Command::Press(key, on.first().map(element).transpose()?))
            }
            _ => Err("press needs a key, like Return, and at most one reference".into()),
        },
        "wait" => match rest {
            [] => Ok(Command::Wait(None)),
            [flag, ..] if flag.starts_with("--") => Until::parse(rest).map(Command::Until),
            [id] => numbered(id, 'p').map(|id| Command::Wait(Some(id))).ok_or_else(|| format!("{id:?} is not a prompt like p2")),
            _ => Err("wait takes one prompt, like p2".into()),
        },
        "point" => Point::parse(rest).map(Command::Point),
        "back" => alone(Command::Back),
        "forward" => alone(Command::Forward),
        "reload" => alone(Command::Reload),
        "status" => alone(Command::Status),
        webflow::STEP => {
            let [json] = rest else { return Err("this is no step of a flow".into()) };
            let mut order = webflow::Order::parse(json)?;
            let files = std::mem::take(&mut order.files);
            let until = if order.step.does == Does::Wait { None } else { order.step.until.as_ref().and_then(Until::of) };
            let dialogs = order.step.dialogs.clone();
            Ok(Command::Flow(Box::new(order)).and(More { files, until, dialogs, ..More::default() }))
        }
        webflow::RECORDED => match rest {
            [last, done] => {
                let last = if last.is_empty() { None } else { Some(last.parse().ok().filter(|n| *n > 0).ok_or("--last takes a number of steps, like 5")?) };
                Ok(Command::Recorded(last, Some(done.clone()).filter(|d| !d.is_empty())))
            }
            _ => Err("this asks for no steps".into()),
        },
        _ => Err(format!("there is no command {word:?}")),
    }
}
