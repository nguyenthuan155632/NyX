//! The command line: `nyx [DIR]` opens a window in DIR (in the running app
//! when there is one), `nyx setup` installs the status bar integrations,
//! `nyx tabs` and `nyx tab` list and select the running app's tabs, `nyx
//! web` drives the web page beside this terminal, `nyx review` shows what an
//! agent found in the code, `nyx pilot` points at what an agent was asked
//! about, `nyx edit` runs the editor in this terminal.
//! Decided at the top of `main`, before any window or GPU work; started with
//! no arguments from Finder or the Dock, NyX runs as it always has.

mod results;

use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::instance::{self, Open, SelectTab, Sent};
use crate::setup;
use crate::webbatch;
use crate::webflow;
use crate::webflowrun;

pub mod agent;
pub mod codex_bar;
pub mod council;
pub mod pilot;
pub mod remote;

/// Internal: run as the app and open this request once the session is
/// restored. Passed by the CLI when it starts the app.
pub const LAUNCH: &str = "--launch";

pub const HELP: &str = "\
NyX, a GPU terminal for macOS

Usage:
  nyx [--window | --tab] [DIR]   open DIR (default: the current directory)
  nyx setup [TARGET...] [OPTIONS]
  nyx edit [--wrap | --no-wrap] [--reviewed LINES] [+LINE[:COL]] [--]
           FILE[:LINE[:COL]]
  nyx preview FILE
  nyx segment KEY [TEXT]
  nyx tabs
  nyx tab WINDOW INDEX | --id ID
  nyx web COMMAND [ARGS...] [--timeout SECONDS]
  nyx review COMMAND [ARGS...]
  nyx pilot point REFERENCE LABEL | clear REFERENCE
  nyx remote [pair | remove PHONE | show ...]
  nyx agent claude|codex EVENT
  nyx council VERB [ARGS...]
  nyx --help | --version

Opening:
  If NyX is running, it opens a new window (or with --tab, a tab in its
  front window) with the shell in DIR, and this command returns at once.
  Otherwise NyX starts, restores the last session, and opens DIR on top.

Commands:
  edit     edit FILE in this terminal with NyX's editor, at LINE when
           given; a FILE that does not exist is made on the first save;
           --wrap / --no-wrap wrap long lines or not (default: prose
           wraps, code does not);
           --reviewed FIRST-LAST:DIGEST starts at these lines, marked if
           they still say what a review found in them
  preview  show FILE (Markdown, an image, HTML or CSV) as a preview in a
           new tab of the running app's front window, starting NyX if it
           is not running
  setup    install the status bar integrations (nyx setup --help)
  segment  set (with no TEXT: clear) status segment KEY of the pane this
           runs in; does nothing outside NyX
  tabs     list the running app's tabs, a line each: window number, tab
           index from 0, 1 for a window's active tab (else 0), title,
           group (session or file) and tab id, separated by tabs
  tab      make tab INDEX the active tab of window WINDOW, or the tab
           with id ID (as listed by nyx tabs), without bringing the
           window to the front
  web      open, read and act on a web page beside this terminal, from a
           program running in it (nyx web help)
  review   show the findings of a code review in the Git panel, from an
           agent running in a pane (nyx review help)
  pilot    show the person which of the things they shared with NyX Pilot
           an agent talks about, from that agent (nyx pilot help)
  remote   say which phones are paired with NyX, pair another or remove one,
           show them a picture (nyx remote help)
  agent    what the hooks of Claude Code and Codex run to say what they do
           (nyx agent help)
  council  have two to five agents think about one objective, decide with you
           and build it (nyx council help; for you: nyx council help person).
           Off without preview = true under [council] in the config

Options:
  --window     open a new window (the default)
  --tab        open a tab in the front window
  -h, --help   show this help
  -V, --version  show the version
";

pub const WEB_HELP: &str = "\
Drive the web page beside this terminal

Usage:
  nyx web open URL           open URL and list its references
  nyx web open --chrome URL  the same in Chrome, where nothing is asked of the
                             person; --webkit in WebKit. Without either: the
                             page you have, or what agent_engine in the config
                             says
  nyx web read [REF...]      print the page's text, or only these elements'
  nyx web read --part N      print part N of a page too long for one reply
  nyx web read --find TEXT   print only the lines with TEXT in them, of all of
                             the page, and two around each; capitals do not
                             count
  nyx web read --changes     print only what is new in the text since you were
                             last given it. --changes=N says that you have
                             text N: when that is not the last one, the page
                             comes as by read
  nyx web read --main        print only the main content, without the menus,
                             side columns and footers
  nyx web read --ocr [REF]   print the words in the picture of what is in view,
                             or of one element, each line after its point for
                             click --at; for words that read does not give.
                             They are recognised, so they may be wrong
  nyx web click REF          click an element
  nyx web click --at X,Y     click what is at that point of the page as it
                             shows, in the px that shot tells, from its top
                             left; for what has no reference
  nyx web click REF --file PATH
                             click it and, when the page asks for a file
                             because of that, give it this one; again for more
                             files. The person is asked first, every time,
                             but not in Chrome
  nyx web click REF --double | --right
                             a double click, or one with the right button, for
                             the page's own menu; with --at X,Y as well
  nyx web click REF --with KEYS
                             click while keys are held: shift, command, option,
                             control, or several with commas between. Not on
                             a link or what sends a form
  nyx web hover REF          move the mouse onto an element and leave it there,
                             such as for a menu that opens under it; or --at X,Y
  nyx web drag REF --to REF | X,Y
                             drag an element onto another one, or to a point
  nyx web drag REF --by DX,DY
                             drag it so many px to the right and down, such as
                             a slider by 40,0; less than 0 for left and up.
                             Both with --at X,Y in place of the first REF
  nyx web scroll [up|down|top|bottom] [N] [REF]
                             scroll the page N screens (default: down, 1), or
                             the element REF or what scrolls around it
  nyx web type REF TEXT      type TEXT into a field
  nyx web press KEY [REF]    press a key on an element, or where the focus
                             is: Return, Tab, Shift+Tab, Escape, Space,
                             Backspace, Delete, Up, Down, Left, Right,
                             PageUp, PageDown, Home or End
  nyx web wait [PROMPT] [--timeout SECONDS]
                             wait for the answer to PROMPT, or for the
                             person to hand the page back; with no PROMPT
                             also ends once the person has to answer
  nyx web wait --text TEXT   wait until TEXT is in the page's text, as read
                             prints it; capitals count
  nyx web wait --gone TEXT   wait until TEXT is not in it any more
  nyx web wait --quiet       wait until nothing loads and the page has not
                             changed for 0.3 seconds
  nyx web wait --changed     wait until something in view looks different and
                             is at rest, and say where; what never rests,
                             such as a spinner, does not count
  nyx web back               go back a page
  nyx web forward            go forward a page
  nyx web reload             load the page again
  nyx web shot FILE          save the visible page to FILE as a PNG
  nyx web shot --small FILE  the same reduced: one dot for each px
  nyx web shot REF FILE      only this element, as far as it is in view
  nyx web shot --changes FILE
                             only what looks different since the last picture
                             you were given of the page, without what never
                             rests; more places go to FILE-2 and so on, and
                             none writes no file. --changes=N says that you
                             have picture N: when that is not the last one,
                             all that is in view comes, reduced
  nyx web shot --marks FILE  with the reference of each element on it; goes
                             with each of these
  nyx web point REF... [TEXT]
                             show the person these elements: an outline, an
                             arrow and TEXT, at most 200 characters. It does
                             nothing in the page and is in no text or picture
                             you get. It stays until another point, until the
                             person clicks there, and until the first of them
                             or the page is gone
  nyx web point --area X,Y,W,H [TEXT]
                             the same for a part of the page as it shows, in
                             the px that shot tells
  nyx web point --off        take it away
  nyx web status             say where the page is and who drives it
  nyx web batch STEP...      run up to 20 of these commands one after the other,
                             each STEP one argument, such as 'type e4 \"a b\"',
                             or one a line on standard input. All are checked
                             first, and it stops at the first one that is not
                             ok; --timeout is for all of them together
  nyx web flow save NAME [--last N] [--done-text TEXT] [--replace]
                             keep the steps done in this page since the last
                             open, or the last N, to run them again; TEXT is
                             on the page once all worked. What was typed is
                             not kept: each becomes a KEY of the flow. Steps
                             whose words show it are not saved
  nyx web flow run NAME [KEY=VALUE...] [-] [--from STEP] [--wait PROMPT]
                             run it, checking before each step that the page
                             and the one element it means are there; - reads
                             KEY=VALUE lines from standard input, for what
                             the shell is not to remember; with --read, --main
                             or --find TEXT the page is printed at the end
  nyx web flow list | show NAME | delete NAME

  nyx web swarm start --name NAME [--jobs N] [--queue N] [--deadline SECONDS]
                             [--suite NAME] [--seed N] [--build TEXT]
                             start a run, to hand browser work out to several
                             helpers at once, and print its handle. --jobs says
                             how many tasks go on together (default: 4, at most
                             8), --queue how many more may wait (32) and
                             --deadline how long all of it may take (3600). The
                             rest is for its results
  nyx web session create --swarm RUN --name NAME [--engine webkit|chrome]
                             [--isolated | --shared-auth] [--viewport WxH]
                             [--after NAME]... [--goal TEXT]
                             [--data KEY=VALUE]... [--assert ID=TEXT]...
                             [--deadline SECONDS]
                             add a task to it, with a page of its own, and
                             print its handle for the helper that gets it, and
                             what that is to do. It goes on once the tasks it
                             comes --after have passed, for --deadline seconds
                             at most (600). Its cookies, logins and storage are
                             those that a page of nyx web open has, so it is
                             signed in where the person is. With --isolated it
                             has its own, empty and in memory only, and with
                             --shared-auth those of all sessions of the run that
                             ask for it in the same engine, in memory too. It is
                             in WebKit unless --engine says chrome, whatever the
                             configuration has for the page of an agent. The
                             reply is blocked when the engine cannot be used: no
                             other is taken
  nyx web swarm engines      say which engines sessions can use now, or why not
  nyx web --session HANDLE COMMAND...
                             any of the commands above, batch and flow too, in
                             the page of that session. Without --session the
                             handle in NYX_WEB_SESSION counts, and without
                             either the page beside this terminal. The first
                             open waits until the task has its turn; the reply
                             is queued when that takes longer than --timeout
  nyx web --session HANDLE brief
                             say what this task is to do
  nyx web --session HANDLE report step TEXT
                             note what was done
  nyx web --session HANDLE report assert ID --expected TEXT --actual TEXT
                             [--pass | --fail]
                             report an assertion, and whether it holds. That
                             can be left out only when both are the same
  nyx web --session HANDLE report evidence --text TEXT | --shot
                             keep a text, or a picture of the page
  nyx web --session HANDLE report build TEXT
                             say which build the server says it serves, as its
                             page or its version address has it
  nyx web --session HANDLE report finish [--blocked WHY]
                             end the task. It has passed when all it was to
                             report was reported, and holds
  nyx web --session HANDLE cancel
                             stop what that session waits for: each command is
                             answered with cancelled, and whether it had
                             reached the page
  nyx web session close HANDLE
                             close the session and its page. A task that had
                             not finished is incomplete
  nyx web swarm status RUN   say what each task of a run is at
  nyx web swarm results RUN [--out FILE]
                             say what each attempt came to; with --json, or in
                             FILE, all that was reported. Also once it is closed
  nyx web swarm retry RUN --task NAME [--build TEXT]
                             try a task that has ended again, with a new
                             session, on another build if one is given. What
                             it found before stays
  nyx web swarm pause RUN    begin no more tasks of a run. Those that run go on
  nyx web swarm resume RUN   begin them again, unless the person paused it
  nyx web swarm cancel RUN --task NAME
                             cancel the task of that name and close its page
  nyx web swarm close RUN    close the run and all its sessions
                             The swarm and session commands, brief and report
                             take --json. A handle is printed once, works only
                             in the terminal that made it, and is all it takes
                             to use the page: give it to that helper and nobody
                             else

  --read                     with open, click, hover, drag, type, press,
                             scroll, back, forward and reload: print the
                             page's text as well once that is done, as
                             nyx web read does
  --find TEXT, --changes[=N], --main
                             with the same, one of them: print that of it
  --until-text TEXT          with the same: answer as soon as TEXT is on the
                             page after the command did what it does
  --until-gone TEXT          the same once TEXT is not on it any more
  --accept-dialog [TEXT]     with click, press and type, after the element, in
                             a page of Chrome: answer OK to what the page asks
                             in a confirm or prompt dialog because of this one
                             step; with TEXT only when its message has TEXT in
                             it. Without this all of them are cancelled
  --dialog-answer TEXT       with the same: enter TEXT in a prompt dialog and
                             answer OK. A confirm still needs --accept-dialog

A command that loads or changes the page answers once what it started is done,
not once the whole page is silent. When that takes too long, a line starting
with note  not settled  says what is still open. wait --quiet waits for all of
the page. A click waits up to 2 seconds until its element can be clicked, and
hover and drag do the same.

The first word of every reply is the result: ok when the command finished,
needs-permission when the person has to answer first, or what went wrong.
References look like e14 (from open and read), prompts like p2 (from
needs-permission). The first line of a reply with text of the page says the
number of what you have of it then, such as text 3, and that of one with a
picture says picture 3: --changes=3 names it. --timeout works with every
command (default: 30, and 10 for wait with --text, --gone, --quiet or
--changed).
";

/// The arguments of the program a web pane holds (see `web_pane`). A
/// directory named `web-pane` still opens by its name alone.
pub const WEB_PANE: [&str; 2] = ["web-pane", "--hold"];

/// The variable that gives `nyx web` its session where `--session` does not.
pub const WEB_SESSION: &str = "NYX_WEB_SESSION";

#[derive(Debug, PartialEq)]
pub enum Cli {
    /// Run the app, opening `Option<Open>` once it is up.
    App(Option<Open>),
    /// Ask the running app, or a new one, to open a directory.
    Open { dir: Option<PathBuf>, tab: bool },
    Setup(setup::Args),
    /// Edit a file in this terminal; `wrap` from `--wrap` / `--no-wrap`,
    /// `reviewed` the lines to start at and mark if they are what was
    /// reviewed.
    Edit { path: PathBuf, line: Option<usize>, col: Option<usize>, wrap: Option<bool>, reviewed: Option<nyx_edit::reviewed::Reviewed> },
    /// Show a file's preview in the running app (or a new one).
    Preview(PathBuf),
    /// Internal: hold the pane of an image NyX shows as a preview.
    View(PathBuf),
    /// Internal: hold a web pane.
    WebPane,
    /// Set or clear a status segment of the pane this runs in.
    Segment { key: String, text: OsString },
    /// Internal: the status line of Codex, which Codex runs.
    CodexBar,
    /// List the running app's tabs.
    Tabs,
    /// Select a tab of the running app.
    SelectTab(SelectTab),
    /// Drive the web page beside this terminal, or that of a `session`: the
    /// words after `nyx web`, and how long to wait for the reply when
    /// `--timeout` says so.
    Web { words: Vec<String>, timeout: Option<Duration>, session: Option<String> },
    /// Publish and read reviews of the code: see `review`.
    Review(crate::review::Command),
    /// Point at a target that Pilot gave an agent.
    Pilot(instance::pilot::Order),
    /// The phones that are paired with the app.
    Remote(remote::Command),
    /// A hook of an agent was run.
    Agent(nyx_agents::Agent),
    /// Say something to a Council, or look at one.
    Council(council::Command),
    /// The status line of Claude Code was.
    AgentLimits,
    Help(&'static str),
    Version,
}

/// How the process was started, which decides what no arguments mean.
#[derive(Clone, Copy, Debug)]
pub struct Context {
    /// Standard input is a terminal: run from a shell, not from Finder.
    pub tty: bool,
    /// The binary is the one inside NyX.app.
    pub bundled: bool,
    /// Started by Launch Services (Finder, the Dock, `open -a`): its parent
    /// is launchd. To Launch Services this process already is the running
    /// NyX, so it must not hand anything to `open -a` again.
    pub launched: bool,
}

impl Context {
    pub fn current() -> Self {
        Self {
            tty: std::io::stdin().is_terminal(),
            bundled: bundle().is_some(),
            launched: unsafe { libc::getppid() } == 1,
        }
    }
}

/// Parse the arguments after the program name.
pub fn parse(args: &[OsString], ctx: Context) -> Result<Cli, String> {
    // Older macOS versions pass a process serial number to apps it starts.
    let args: Vec<&OsString> = args
        .iter()
        .filter(|a| !a.to_str().is_some_and(|s| s.starts_with("-psn_")))
        .collect();
    let Some(first) = args.first() else {
        // From a shell, the app binary opens the current directory like
        // `nyx .`. A binary outside the app (cargo run) runs in the
        // foreground as before.
        return Ok(if ctx.tty && ctx.bundled {
            Cli::Open { dir: None, tab: false }
        } else {
            Cli::App(None)
        });
    };
    if first.as_os_str() == "setup" {
        return setup::parse(&args[1..]).map(Cli::Setup);
    }
    if first.as_os_str() == "segment" {
        return parse_segment(&args[1..]);
    }
    if first.as_os_str() == codex_bar::COMMAND {
        return match &args[1..] {
            [] => Ok(Cli::CodexBar),
            _ => Err(codex_bar::USAGE.into()),
        };
    }
    if first.as_os_str() == "edit" {
        return parse_edit(&args[1..], |p| p.exists());
    }
    if first.as_os_str() == "preview" || first.as_os_str() == "view" {
        let preview = first.as_os_str() == "preview";
        let usage = if preview { "usage: nyx preview FILE" } else { "usage: nyx view FILE" };
        let file = match &args[1..] {
            [file] if file.as_os_str() == "-h" || file.as_os_str() == "--help" => return Ok(Cli::Help(HELP)),
            [file] if file.to_str().is_some_and(|f| f.starts_with('-')) => return Err(format!("unknown option {}\n{usage}", file.to_string_lossy())),
            [file] => *file,
            [dash, file] if dash.as_os_str() == "--" => *file,
            _ => return Err(usage.into()),
        };
        if file.is_empty() {
            return Err(usage.into());
        }
        let file = PathBuf::from(file);
        return Ok(if preview { Cli::Preview(file) } else { Cli::View(file) });
    }
    if first.as_os_str() == "tabs" {
        return match &args[1..] {
            [] => Ok(Cli::Tabs),
            _ => Err("usage: nyx tabs".into()),
        };
    }
    if first.as_os_str() == "tab" {
        return parse_select_tab(&args[1..]);
    }
    if first.as_os_str() == "web" {
        return parse_web(&args[1..]);
    }
    if first.as_os_str() == "review" {
        return crate::review::parse(&args[1..]).map(Cli::Review);
    }
    if first.as_os_str() == "pilot" {
        return pilot::parse(&args[1..]);
    }
    if first.as_os_str() == "agent" {
        return agent::parse(&args[1..]);
    }
    if first.as_os_str() == "council" {
        return council::parse(&args[1..]);
    }
    if first.as_os_str() == "remote" {
        return remote::parse(&args[1..]);
    }
    if args.iter().map(|a| a.as_os_str()).eq(WEB_PANE.iter().map(std::ffi::OsStr::new)) {
        return Ok(Cli::WebPane);
    }
    let launch = first.as_os_str() == LAUNCH;
    let mut tab = false;
    let mut preview = false;
    let mut dir: Option<PathBuf> = None;
    let mut options = true;
    for arg in &args[usize::from(launch)..] {
        let text = arg.to_str().unwrap_or("");
        if options && text.starts_with('-') && text != "-" {
            match text {
                "--" => options = false,
                "--tab" => tab = true,
                "--window" => tab = false,
                // Only from `launch_args`: DIR is a file to preview.
                "--preview" if launch => preview = true,
                "-h" | "--help" => return Ok(Cli::Help(HELP)),
                "-V" | "--version" => return Ok(Cli::Version),
                _ => return Err(format!("unknown option {text}")),
            }
        } else if dir.is_some() {
            return Err("only one directory can be given".into());
        } else {
            dir = Some(PathBuf::from(arg));
        }
    }
    if launch {
        if preview && dir.is_none() {
            return Err("no file to preview".into());
        }
        let tab = tab || preview;
        return Ok(Cli::App(Some(Open { dir, tab, preview })));
    }
    // `open -a NyX --args DIR`: this is the app, with no shell to resolve
    // DIR against (Launch Services starts apps in `/`). Asking `open -a` to
    // start the app would only reach this same process, without DIR.
    if ctx.bundled && ctx.launched && !ctx.tty {
        let dir = dir.map(|d| normalize(Path::new("/"), &d));
        return Ok(Cli::App(Some(Open { dir, tab, preview: false })));
    }
    Ok(Cli::Open { dir, tab })
}

const EDIT_USAGE: &str =
    "usage: nyx edit [--wrap | --no-wrap] [--reviewed FIRST-LAST:DIGEST] [+LINE[:COLUMN]] [--] FILE[:LINE[:COLUMN]]";

/// `nyx edit [--wrap | --no-wrap] [+LINE[:COLUMN]] [--] FILE[:LINE[:COLUMN]][:]`,
/// the flags and the position in any order before the file. A file whose
/// name really ends in `:12` (`exists` says so) keeps it, and so does any
/// name after `+LINE` or `--reviewed LINES`, as NyX opens files. A `+` before the file that is
/// not a position is an error: `--` or `./` before a name that starts
/// with `+`.
fn parse_edit(args: &[&OsString], exists: impl Fn(&Path) -> bool) -> Result<Cli, String> {
    let number = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<usize>().ok()).flatten();
    let mut args = args;
    let mut wrap = None;
    let mut at = None;
    let mut reviewed = None;
    while let [first, rest @ ..] = args {
        let mut rest = rest;
        match first.to_str() {
            Some("--reviewed") => {
                let [lines, after @ ..] = rest else { return Err(EDIT_USAGE.into()) };
                let Some(lines) = lines.to_str().and_then(nyx_edit::reviewed::Reviewed::parse) else {
                    return Err(format!("bad lines {}\n{EDIT_USAGE}", lines.to_string_lossy()));
                };
                reviewed = Some(lines);
                rest = after;
            }
            Some("--wrap") => wrap = Some(true),
            Some("--no-wrap") => wrap = Some(false),
            // `+LINE` or `+LINE:COLUMN`, as vi takes it.
            Some(arg) if arg.starts_with('+') => {
                let pos = &arg[1..];
                let parsed = match pos.split_once(':') {
                    Some((line, col)) => number(line).zip(number(col)).map(|(line, col)| (line, Some(col))),
                    None => number(pos).map(|line| (line, None)),
                };
                let Some(parsed) = parsed else {
                    return Err(format!("bad position {arg}\n{EDIT_USAGE}"));
                };
                at = Some(parsed);
            }
            _ => break,
        }
        args = rest;
    }
    let edit = |path: PathBuf, line, col| Cli::Edit { path, line, col, wrap, reviewed };
    if at.is_some() || reviewed.is_some() {
        let file = match args {
            [file] if file.to_str().is_some_and(|f| f.starts_with('-') && f != "-") => {
                return Err(format!("unknown option {}\n{EDIT_USAGE}", file.to_string_lossy()));
            }
            [file] => *file,
            [dash, file] if dash.as_os_str() == "--" => *file,
            _ => return Err(EDIT_USAGE.into()),
        };
        if file.is_empty() {
            return Err(EDIT_USAGE.into());
        }
        return Ok(edit(PathBuf::from(file), at.map(|(line, _)| line), at.and_then(|(_, col)| col)));
    }
    let file = match args {
        [file] if file.as_os_str() == "-h" || file.as_os_str() == "--help" => return Ok(Cli::Help(HELP)),
        [file] if file.to_str().is_some_and(|f| f.starts_with('-') && f != "-") => {
            return Err(format!("unknown option {}\n{EDIT_USAGE}", file.to_string_lossy()));
        }
        [file] => *file,
        [dash, file] if dash.as_os_str() == "--" => *file,
        _ => return Err(EDIT_USAGE.into()),
    };
    let path = PathBuf::from(file);
    if file.is_empty() {
        return Err(EDIT_USAGE.into());
    }
    let plain = edit(path.clone(), None, None);
    let Some(text) = file.to_str().filter(|_| !exists(&path)) else {
        return Ok(plain);
    };
    // `grep -n` and compilers print `FILE:LINE:` and `FILE:LINE:COLUMN:`.
    let text = match text.strip_suffix(':') {
        Some(t) if t.rsplit_once(':').is_some_and(|(name, n)| !name.is_empty() && number(n).is_some()) => t,
        _ => text,
    };
    let mut parts = text.rsplitn(3, ':');
    let last = parts.next().and_then(number);
    let middle = parts.next();
    let rest = parts.next();
    Ok(match (rest, middle.and_then(number), last) {
        (Some(name), Some(line), Some(col)) if !name.is_empty() => {
            edit(name.into(), Some(line), Some(col))
        }
        _ => match text.rsplit_once(':') {
            Some((name, line)) if !name.is_empty() && number(line).is_some() => {
                edit(name.into(), number(line), None)
            }
            _ => plain,
        },
    })
}

/// `nyx edit`: the editor on this terminal, with the colours and the wrap
/// setting of the config (`wrap`, from the command line, goes first).
/// Returns the exit status.
pub fn edit(path: PathBuf, line: Option<usize>, col: Option<usize>, wrap: Option<bool>, reviewed: Option<nyx_edit::reviewed::Reviewed>) -> i32 {
    let config = crate::config::load_quiet();
    let theme = config.colors.theme();
    let wrap = wrap.or(config.editor.wrap.on());
    let opts = nyx_edit::Options { selection: theme.selection, wrap, ..Default::default() };
    nyx_edit::run(nyx_edit::tty::Args { path, line, col, reviewed, opts })
}

/// `nyx view FILE`: what the pane of an image shows under its preview,
/// or instead of it when the preview cannot be shown: the file's name,
/// type and size. Waits for q, Ctrl-C or the end of input. Returns the
/// exit status.
pub fn view(file: PathBuf) -> i32 {
    use std::io::{Read, Write};
    let name = file.file_name().map_or_else(|| file.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    let size = std::fs::metadata(&file).ok().filter(|m| m.is_file()).map(|m| m.len());
    let mut out = std::io::stdout();
    let _ = out.write_all(view_text(&name, size).as_bytes());
    let _ = out.flush();
    let raw = RawMode::new();
    let mut input = std::io::stdin();
    let mut byte = [0u8; 1];
    loop {
        match input.read(&mut byte) {
            Ok(0) => break,
            Ok(_) if matches!(byte[0], b'q' | b'Q' | 0x03 | 0x04) => break,
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    drop(raw);
    let _ = out.write_all(b"\x1b[?25h");
    0
}

/// `nyx web-pane --hold`: the program of a web pane, whose page lies over
/// it. Prints nothing and takes no notice of keys; ends with its terminal.
/// Returns the exit status.
pub fn web_pane() -> i32 {
    use std::io::Read;
    // Raw, so a ^C or ^D that reaches it ends nothing.
    let raw = RawMode::new();
    let mut input = std::io::stdin();
    let mut bytes = [0u8; 256];
    loop {
        match input.read(&mut bytes) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    drop(raw);
    0
}

/// The text `nyx view` shows for a file named `name` of `size` bytes
/// (`None` when it cannot be read): control characters in the name are
/// shown as `?`, so a name cannot drive the terminal.
fn view_text(name: &str, size: Option<u64>) -> String {
    let shown: String = name.chars().map(|c| if c.is_control() { '?' } else { c }).collect();
    let kind = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => format!("{} image", ext.to_uppercase()),
        _ => "Image".into(),
    };
    let kind: String = kind.chars().map(|c| if c.is_control() { '?' } else { c }).collect();
    let size = match size {
        Some(n) => file_size(n),
        None => "cannot be read".into(),
    };
    format!("\x1b[?25l\r\n  \x1b[1m{shown}\x1b[0m\r\n  {kind} · {size}\r\n\r\n  \x1b[2mThe preview shows over this pane. q or ⌘W closes it.\x1b[0m\r\n")
}

/// A file size as people read it: 512 bytes, 820 KB, 1.2 MB.
pub(crate) fn file_size(n: u64) -> String {
    const KB: f64 = 1000.0;
    let f = n as f64;
    if n < 1000 {
        format!("{n} bytes")
    } else if f < KB * KB {
        format!("{:.0} KB", f / KB)
    } else if f < KB * KB * KB {
        format!("{:.1} MB", f / (KB * KB))
    } else {
        format!("{:.1} GB", f / (KB * KB * KB))
    }
}

/// The terminal in raw mode, without echo, until dropped.
struct RawMode(Option<libc::termios>);

impl RawMode {
    fn new() -> RawMode {
        // SAFETY: termios calls on standard input with a zeroed struct the
        // call fills in.
        unsafe {
            let mut old: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut old) != 0 {
                return RawMode(None);
            }
            let mut raw = old;
            libc::cfmakeraw(&mut raw);
            if libc::tcsetattr(0, libc::TCSANOW, &raw) != 0 {
                return RawMode(None);
            }
            RawMode(Some(old))
        }
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        if let Some(old) = self.0 {
            // SAFETY: puts back what `tcgetattr` gave.
            unsafe {
                libc::tcsetattr(0, libc::TCSANOW, &old);
            }
        }
    }
}

const SEGMENT_USAGE: &str = "usage: nyx segment KEY [TEXT]";

fn parse_segment(args: &[&OsString]) -> Result<Cli, String> {
    let (key, text) = match args {
        [key] => (key, OsString::new()),
        [key, text] => (key, (*text).clone()),
        _ => return Err(SEGMENT_USAGE.into()),
    };
    let key = key.to_str().filter(|k| instance::valid_key(k)).ok_or_else(|| {
        format!(
            "segment key must be 1 to {} of A-Z a-z 0-9 _ -\n{SEGMENT_USAGE}",
            crate::status::MAX_KEY
        )
    })?;
    Ok(Cli::Segment { key: key.to_string(), text })
}

fn parse_select_tab(args: &[&OsString]) -> Result<Cli, String> {
    const USAGE: &str = "usage: nyx tab WINDOW INDEX\n       nyx tab --id ID";
    fn number<T: std::str::FromStr>(arg: &OsString) -> Option<T> {
        arg.to_str()
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse().ok())
    }
    let [first, second] = args else {
        return Err(USAGE.into());
    };
    if first.as_os_str() == "--id" {
        return match number(second) {
            Some(id) => Ok(Cli::SelectTab(SelectTab::Id(id))),
            None => Err(format!("ID must be a number\n{USAGE}")),
        };
    }
    match (number(first), number(second)) {
        (Some(window), Some(index)) => Ok(Cli::SelectTab(SelectTab::At { window, index })),
        _ => Err(format!("WINDOW and INDEX must be numbers\n{USAGE}")),
    }
}

/// `nyx web WORD...`: takes `--timeout SECONDS` out, wherever it stands but
/// as the text to type, and `--session HANDLE` before the command, and leaves
/// the other words as they are, for the app to check.
fn parse_web(args: &[&OsString]) -> Result<Cli, String> {
    let seconds = |text: Option<&str>| {
        text.filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse().ok())
            .map(Duration::from_secs)
            .ok_or("--timeout takes a whole number of seconds")
    };
    let mut words: Vec<String> = Vec::new();
    let mut timeout = None;
    let mut session = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let word = arg.to_str().ok_or_else(|| format!("{}: not UTF-8 text", arg.to_string_lossy()))?;
        // What comes after `type e4` is typed, whatever it looks like, and what
        // comes after `wait --text` is waited for.
        if crate::browsing::is_text(&words, words.len()) {
            words.push(word.to_string());
        } else if word == "--timeout" {
            timeout = Some(seconds(args.next().and_then(|n| n.to_str()))?);
        } else if let Some(n) = word.strip_prefix("--timeout=") {
            timeout = Some(seconds(Some(n))?);
        } else if word == "--session" || word.starts_with("--session=") {
            // Later it would be a word for the page of the terminal, which is
            // the last thing who gives a session wants.
            if !words.is_empty() {
                return Err(format!("--session goes before the command: nyx web --session HANDLE {}", words[0]));
            }
            let handle = match word.strip_prefix("--session=") {
                Some(handle) => Some(handle),
                None => args.next().and_then(|h| h.to_str()),
            };
            let handle = handle.filter(|h| !h.is_empty()).ok_or("--session takes the handle of a session")?;
            if session.replace(handle.to_string()).is_some() {
                return Err("--session is there twice".into());
            }
        } else {
            words.push(word.to_string());
        }
    }
    match words.first().map(String::as_str) {
        None | Some("help" | "-h" | "--help") => Ok(Cli::Help(WEB_HELP)),
        Some("batch" | "flow") if words.get(1).is_some_and(|w| matches!(w.as_str(), "help" | "-h" | "--help")) => Ok(Cli::Help(WEB_HELP)),
        Some(_) => Ok(Cli::Web { words, timeout, session }),
    }
}

/// How long `nyx web` waits for a reply without `--timeout`.
pub const WEB_WAIT: Duration = Duration::from_secs(30);
/// How long it waits before asking again for a reply that was not ready: most
/// are within a few milliseconds, and the longer one took, the less a little
/// more matters.
fn web_poll(elapsed: Duration) -> Duration {
    let most = if elapsed < Duration::from_secs(10) { 50 } else { 100 };
    (elapsed / 10).clamp(Duration::from_millis(5), Duration::from_millis(most))
}

/// What a command of `nyx web` waits for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum WaitsFor {
    /// What it did, or a page to load.
    Page,
    /// The person.
    Person,
    /// The page to change, for so long. The app says when time is up: it ends
    /// the wait then, and the next command does not stand in line behind it.
    Change(Duration),
}

/// How much longer than the app this waits for a page to change, or for a task
/// to have its turn.
const WEB_GRACE: Duration = Duration::from_secs(1);

/// How often it asks whether its task has a page: that can take minutes.
const WEB_TURN: Duration = Duration::from_millis(200);

/// What `nyx web` does with a reply.
#[derive(Debug, PartialEq)]
enum WebStep {
    /// Print this and stop.
    Print(String),
    /// Sleep this long, then ask for the reply with this ticket.
    Ask { ticket: String, after: Duration },
}

/// What to do with `reply`, received `elapsed` after the command was sent,
/// when `--timeout` gave `timeout`.
fn web_step(reply: String, elapsed: Duration, timeout: Option<Duration>, waits: WaitsFor) -> WebStep {
    let after = |word: &str| reply.strip_prefix(word).map(str::trim_end).filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()));
    if let Some(ticket) = after("queued ") {
        // The task has no page yet, so how long a page may take does not count.
        // The app ends this wait, and says what it was for.
        return match timeout.map(|most| most.saturating_add(WEB_GRACE).saturating_sub(elapsed)) {
            Some(left) if left.is_zero() => WebStep::Print("queued  no answer yet, and nothing was done; send the same again".into()),
            left => WebStep::Ask { ticket: ticket.to_string(), after: WEB_TURN.min(left.unwrap_or(WEB_TURN)) },
        };
    }
    let Some(ticket) = after("pending ") else {
        return WebStep::Print(reply);
    };
    let most = match waits {
        WaitsFor::Change(most) => most.saturating_add(WEB_GRACE),
        WaitsFor::Page | WaitsFor::Person => timeout.unwrap_or(WEB_WAIT),
    };
    let left = most.saturating_sub(elapsed);
    if left.is_zero() {
        return WebStep::Print(match timeout {
            _ if matches!(waits, WaitsFor::Change(_)) => "timed-out  no answer yet; see what is there with nyx web read".into(),
            Some(_) => "timed-out  no answer yet".into(),
            None if waits == WaitsFor::Person => "timed-out  no answer yet".into(),
            None => format!("loading  still loading after {} s", WEB_WAIT.as_secs()),
        });
    }
    // Shortened at the end, so the last look is at the deadline.
    WebStep::Ask { ticket: ticket.to_string(), after: web_poll(elapsed).min(left) }
}

/// `words` as the app takes them: the file of `shot` and those of `click`
/// made absolute, since the app does not run in this shell's directory.
fn web_words(mut words: Vec<String>, cwd: impl Fn() -> Result<PathBuf, String>) -> Result<Vec<String>, String> {
    let absolute = |file: &str| {
        let path = normalize(&cwd()?, Path::new(file)).into_os_string();
        path.into_string().map_err(|path| format!("{}: not UTF-8 text", path.to_string_lossy()))
    };
    if words.first().is_some_and(|w| w == "click") {
        for at in 1..words.len() {
            // What follows a flag that takes a text is none itself.
            if crate::browsing::is_text(&words, at) {
                if words[at - 1] == "--file" && !crate::browsing::is_text(&words, at - 1) && !words[at].is_empty() {
                    words[at] = absolute(&words[at])?;
                }
            } else if let Some(file) = words[at].strip_prefix("--file=").filter(|f| !f.is_empty()) {
                words[at] = format!("--file={}", absolute(file)?);
            }
        }
    }
    let shot = words.first().is_some_and(|w| w == "shot");
    let mut plain = words.iter_mut().skip(1).filter(|w| !matches!(w.as_str(), "--marks" | "--small" | "--changes") && !w.starts_with("--changes="));
    let file = match (plain.next(), plain.next(), plain.next()) {
        (Some(file), None, _) => Some(file),
        // The first is the element the picture is of.
        (Some(_), Some(file), None) => Some(file),
        _ => None,
    };
    if let Some(file) = file.filter(|file| shot && !file.is_empty()) {
        *file = absolute(file)?;
    }
    Ok(words)
}

/// The session that `nyx web` is for: the one given, else that of the shell it
/// runs in. One that is set to nothing is a mistake, such as a handle that was
/// not made, and must not lead to the page of the terminal.
fn web_session(given: Option<String>, env: &impl Fn(&str) -> Option<OsString>) -> Result<Option<String>, String> {
    let Some(set) = env(WEB_SESSION).filter(|_| given.is_none()) else {
        return Ok(given);
    };
    if set.is_empty() {
        return Err(format!("{WEB_SESSION} is empty: set it to the handle of a session, or unset it for the page beside this terminal"));
    }
    set.into_string().map(Some).map_err(|_| format!("{WEB_SESSION} is no handle of a session"))
}

/// Send `words` to the app this shell runs in, for `session` if there is one,
/// and wait for the reply. An error when the app could not be reached or the
/// words cannot be sent.
fn web_reply(
    words: Vec<String>,
    timeout: Option<Duration>,
    session: Option<&str>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Result<String, String> {
    use std::io::ErrorKind;
    const OUTSIDE: &str = "run it in a NyX pane";
    let (Some(pane), Some(socket)) = (env("NYX_PANE"), env("NYX_SOCKET")) else {
        return Err(OUTSIDE.into());
    };
    let pane = pane.to_str().ok_or(OUTSIDE)?;
    let words = web_words(words, current_dir)?;
    let mut start = Instant::now();
    let mut queued = false;
    let waits = match (crate::browsing::waits_for_page(&words, timeout), words.first().map(String::as_str)) {
        (Some(most), _) => WaitsFor::Change(most),
        (None, Some("wait")) => WaitsFor::Person,
        _ => WaitsFor::Page,
    };
    let encode = |words: &[String]| instance::encode_web(pane, session, words, instance::Timing { sent: Some(instance::uptime()), timeout });
    let mut request = encode(&words).or_else(|why| crate::swarm::sending::shortened(&words, instance::MAX_REQUEST).map_or(Err(why), |short| encode(&short)))?;
    let mut waiting: Option<String> = None;
    loop {
        let reply = match (instance::ask(Path::new(&socket), &request), &waiting) {
            // Another app has the socket now: this shell outlived its own.
            (Ok(reply), _) if reply.is_empty() => {
                return Err("the NyX this shell was started in is no longer running".into());
            }
            (Ok(reply), _) => reply,
            // It did not come to the command in time, and will not carry it
            // out later (see `instance::too_late`).
            (Err(err), None) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                format!("error  {}", instance::BUSY)
            }
            // The app was slow to answer this once; the command goes on.
            (Err(err), Some(ticket))
                if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
                    || err.kind() == ErrorKind::Other && err.to_string() == instance::BUSY =>
            {
                format!("{} {ticket}", if queued { "queued" } else { "pending" })
            }
            // The app's own refusal is a reply like the others.
            (Err(err), _) if err.kind() == ErrorKind::Other => format!("error  {err}"),
            (Err(err), _) => return Err(err.to_string()),
        };
        if std::mem::replace(&mut queued, reply.starts_with("queued ")) && !queued {
            // It is its turn: from here on it is a command like any other.
            start = Instant::now();
        }
        match web_step(reply, start.elapsed(), timeout, waits) {
            WebStep::Print(text) => return Ok(text),
            WebStep::Ask { ticket, after } => {
                std::thread::sleep(after);
                request = encode(&["result".to_string(), ticket.clone()])?;
                waiting = Some(ticket);
            }
        }
    }
}

/// The steps of `nyx web batch`: `args`, one each, or without any the lines of
/// `input`. All of them are checked here, before the first one runs.
fn web_batch(args: &[String], input: impl FnOnce() -> Result<String, String>, cwd: impl Fn() -> Result<PathBuf, String>) -> Result<Vec<webbatch::Step>, String> {
    let given: Vec<String> = if args.is_empty() { input()?.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect() } else { args.to_vec() };
    if given.is_empty() {
        return Err("batch needs its steps: each one argument, in quotes, or one a line on standard input".into());
    }
    if given.len() > webbatch::MOST {
        return Err(format!("a batch has at most {} steps, and this has {}", webbatch::MOST, given.len()));
    }
    let step = |line: &String| {
        let words = webbatch::split(line)?;
        let args: Vec<OsString> = words.iter().map(OsString::from).collect();
        let Cli::Web { words, timeout, session } = parse_web(&args.iter().collect::<Vec<_>>())? else {
            return Err("a step is a command, like click e4".to_string());
        };
        if session.is_some() {
            return Err("--session goes before batch, for all of its steps".into());
        }
        webbatch::Step::new(&words, web_words(words.clone(), &cwd)?, timeout)
    };
    given.iter().enumerate().map(|(n, line)| step(line).map_err(|why| format!("step {}: {why}", n + 1))).collect()
}

/// `nyx web flow ARGS...`, whose files are in NyX's data folder.
fn web_flow(args: &[String], most: Option<Duration>, session: Option<&str>, env: &impl Fn(&str) -> Option<OsString>) -> Result<String, String> {
    let data = instance::state_dir().ok_or("no home folder")?;
    let mut input = || {
        let input = std::io::stdin();
        if input.is_terminal() { Err("- reads KEY=VALUE lines from standard input, and none is given".into()) } else { std::io::read_to_string(input).map_err(|e| e.to_string()) }
    };
    let with = webflowrun::With { store: webflow::Store::new(&data), most, input: &mut input, cwd: current_dir()? };
    webflowrun::flow(args, with, &mut |words, timeout| web_reply(words.to_vec(), timeout, session, env))
}

/// `nyx web WORD...`: carry out a command on the web page this terminal
/// drives and print the reply, whose first word is the result. The app is
/// found from `NYX_PANE` and `NYX_SOCKET` (read through `env`) and never
/// started. Returns the exit status: 0 for every reply of the app.
pub fn web(words: Vec<String>, timeout: Option<Duration>, session: Option<String>, env: impl Fn(&str) -> Option<OsString>) -> i32 {
    use std::io::Write;
    let session = match web_session(session, &env) {
        Ok(session) => session,
        Err(err) => {
            eprintln!("nyx web: {err}");
            return 1;
        }
    };
    let session = session.as_deref();
    let reply = if words.first().is_some_and(|w| w == "batch") {
        let input = || {
            let input = std::io::stdin();
            if input.is_terminal() { Ok(String::new()) } else { std::io::read_to_string(input).map_err(|e| e.to_string()) }
        };
        match web_batch(&words[1..], input, current_dir) {
            Ok(steps) => webbatch::run(&steps, timeout, |step, timeout| web_reply(step.words.clone(), timeout, session, &env)),
            Err(why) => Ok(format!("error  {why}; nothing was run")),
        }
    } else if words.first().is_some_and(|w| w == "flow") {
        web_flow(&words[1..], timeout, session, &env)
    } else if words.first().is_some_and(|w| w.starts_with("flow-")) {
        // Only the runs of a flow send those.
        Ok(format!("error  there is no command {:?}", words[0]))
    } else {
        match results::to_file(words, current_dir) {
            Ok((words, None)) => web_reply(words.clone(), timeout, session, env).map(|reply| crate::swarm::sending::printed(&words, reply)),
            Ok((words, file)) => web_reply(words, timeout, session, env).map(|reply| results::written(reply, file.as_deref())),
            Err(why) => Ok(format!("error  {why}")),
        }
    };
    match reply {
        Ok(mut text) => {
            if !text.ends_with('\n') {
                text.push('\n');
            }
            // A reader that stopped early (`| head -1`) is not an error.
            let mut out = std::io::stdout();
            let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
            0
        }
        Err(err) => {
            eprintln!("nyx web: {err}");
            1
        }
    }
}

/// `nyx tabs` (`select` `None`) or `nyx tab WINDOW INDEX` / `nyx tab --id
/// ID`: ask the running
/// app, print what it answers. Never starts the app. Returns the exit
/// status.
pub fn tabs(select: Option<SelectTab>) -> i32 {
    let Some(state) = instance::state_dir() else {
        eprintln!("nyx: no application support directory");
        return 1;
    };
    let request = match select {
        Some(select) => instance::encode_select_tab(select),
        None => instance::encode_tabs(),
    };
    match instance::ask(&instance::socket_path(&state), &request) {
        Ok(list) => {
            print!("{list}");
            0
        }
        Err(err) => {
            eprintln!("nyx: {err}");
            1
        }
    }
}

/// `nyx segment KEY [TEXT]`: send the segment to the app this shell runs
/// in, found from `NYX_PANE` and `NYX_SOCKET` (read through `env`). Runs on
/// every status line refresh, so it is quick and quiet: outside NyX, or
/// with no app listening, it does nothing and succeeds. It never starts the
/// app. Returns the exit status.
pub fn segment(key: &str, text: &OsString, env: impl Fn(&str) -> Option<OsString>) -> i32 {
    use std::os::unix::ffi::OsStrExt;
    let (Some(pane), Some(socket)) = (env("NYX_PANE"), env("NYX_SOCKET")) else {
        return 0;
    };
    let Some(request) = pane
        .to_str()
        .and_then(|pane| instance::encode_segment(pane, key, text.as_bytes()))
    else {
        return 0;
    };
    let _ = instance::send_segment(Path::new(&socket), &request);
    0
}

/// `dir` (the current directory when `None`) as an absolute path, `.` and
/// `..` worked out by name, so a directory reached through a symlink keeps
/// the name the shell shows. An error when it is not a directory.
pub fn resolve_dir(dir: Option<&Path>, cwd: &Path) -> Result<PathBuf, String> {
    let given = dir.unwrap_or(Path::new("."));
    let out = normalize(cwd, given);
    match std::fs::metadata(&out) {
        Ok(meta) if meta.is_dir() => Ok(out),
        Ok(_) => Err(format!("{}: not a directory", given.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            Err(format!("{}: no such directory", given.display()))
        }
        Err(err) => Err(format!("{}: {err}", given.display())),
    }
}

/// `given` joined to `cwd`, with `.` and `..` worked out by name.
fn normalize(cwd: &Path, given: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in cwd.join(given).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The current directory as the shell names it: `$PWD` when it is the same
/// directory (it keeps symlinked names), else the real path.
pub fn current_dir() -> Result<PathBuf, String> {
    let real = std::env::current_dir().map_err(|e| format!("current directory: {e}"))?;
    if let Some(pwd) = std::env::var_os("PWD").map(PathBuf::from)
        && pwd.is_absolute()
        && same_file(&pwd, &real)
    {
        return Ok(pwd);
    }
    Ok(real)
}

fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
        _ => false,
    }
}

/// The NyX.app this binary is in, if it is the app's own binary.
pub fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    bundle_of(&exe)
}

/// `X.app` for a binary at `X.app/Contents/MacOS/<name>`.
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension()? == "app")
        .then(|| app.to_path_buf())
}

/// `nyx [DIR]`: hand the directory to the running app, or start the app
/// with it. Returns the exit status.
pub fn open(dir: Option<&Path>, tab: bool) -> i32 {
    let dir = match current_dir().and_then(|cwd| resolve_dir(dir, &cwd)) {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("nyx: {err}");
            return 1;
        }
    };
    deliver(Open { dir: Some(dir), tab, preview: false })
}

/// `nyx preview FILE`: hand the file to the running app to show its
/// preview in a new tab, or start the app with it. Returns the exit
/// status.
pub fn preview(file: &Path) -> i32 {
    let resolved = current_dir().map(|cwd| normalize(&cwd, file));
    let file = match resolved.and_then(|f| previewable(&f, file).map(|()| f)) {
        Ok(file) => file,
        Err(err) => {
            eprintln!("nyx: {err}");
            return 1;
        }
    };
    deliver(Open { dir: Some(file), tab: true, preview: true })
}

/// Whether NyX can preview `path` (`given` is how it was named).
fn previewable(path: &Path, given: &Path) -> Result<(), String> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(format!("{}: not a file", given.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Err(format!("{}: no such file", given.display())),
        Err(err) => return Err(format!("{}: {err}", given.display())),
    }
    match crate::preview::Kind::of(path) {
        Some(_) => Ok(()),
        None => Err(format!("{}: NyX previews Markdown, images, HTML and CSV files only", given.display())),
    }
}

/// Hand `request` to the running app, or start the app with it.
fn deliver(request: Open) -> i32 {
    let Some(state) = instance::state_dir() else {
        eprintln!("nyx: no application support directory");
        return 1;
    };
    match instance::send_or_launch(&state, &request, || launch(&request)) {
        Ok(Sent::Delivered) => {
            // Bring the app to the front; it has put the new window on top.
            if let Some(app) = bundle() {
                let _ = Command::new("/usr/bin/open").arg("-a").arg(app).status();
            }
            0
        }
        Ok(Sent::NotRunning) => 0,
        Err(err) => {
            eprintln!("nyx: {err}");
            1
        }
    }
}

/// Arguments that make a new app open `open` after restoring the session.
pub fn launch_args(open: &Open) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![LAUNCH.into(), if open.tab { "--tab" } else { "--window" }.into()];
    if open.preview {
        args.push("--preview".into());
    }
    args.push("--".into());
    if let Some(dir) = &open.dir {
        args.push(dir.into());
    }
    args
}

/// Start the app, detached from this terminal: through Launch Services
/// when this binary is in NyX.app, so it is a proper app with a Dock icon;
/// otherwise this binary in a new session.
fn launch(open: &Open) -> std::io::Result<()> {
    if let Some(app) = bundle() {
        let status = Command::new("/usr/bin/open")
            .arg("-a")
            .arg(app)
            .arg("--args")
            .args(launch_args(open))
            .status()?;
        return if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!("cannot start NyX: open exited with {status}")))
        };
    }
    use std::os::unix::process::CommandExt;
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.args(launch_args(open))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Its own session: closing this terminal does not hang it up.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.spawn()
        .map(drop)
        .map_err(|err| std::io::Error::other(format!("cannot start NyX: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    const SHELL: Context = Context { tty: true, bundled: true, launched: false };
    const FINDER: Context = Context { tty: false, bundled: true, launched: true };
    const DEV: Context = Context { tty: true, bundled: false, launched: false };
    /// The app's binary run by a script or editor, without a terminal.
    const SCRIPT: Context = Context { tty: false, bundled: true, launched: false };

    fn app(dir: Option<&str>, tab: bool) -> Cli {
        Cli::App(Some(Open { dir: dir.map(PathBuf::from), tab, preview: false }))
    }

    fn open(dir: Option<&str>, tab: bool) -> Cli {
        Cli::Open { dir: dir.map(PathBuf::from), tab }
    }

    #[test]
    fn edit_files_and_lines() {
        let edit = |list: &[&str], exists: &dyn Fn(&Path) -> bool| {
            let a = args(list);
            let refs: Vec<&OsString> = a.iter().collect();
            parse_edit(&refs, exists)
        };
        let none = &|_: &Path| false;
        let e = |p: &str, line: Option<usize>, col: Option<usize>| Ok(Cli::Edit { path: p.into(), line, col, wrap: None, reviewed: None });
        assert_eq!(edit(&["a.rs"], none), e("a.rs", None, None));
        assert_eq!(edit(&["a.rs:12"], none), e("a.rs", Some(12), None));
        assert_eq!(edit(&["src/a.rs:12:5"], none), e("src/a.rs", Some(12), Some(5)));
        assert_eq!(edit(&["a:b.rs"], none), e("a:b.rs", None, None));
        assert_eq!(edit(&[":12"], none), e(":12", None, None));
        // With the colon after them that `grep -n` and compilers print.
        assert_eq!(edit(&["src/a.rs:12:"], none), e("src/a.rs", Some(12), None));
        assert_eq!(edit(&["src/a.rs:12:5:"], none), e("src/a.rs", Some(12), Some(5)));
        assert_eq!(edit(&["notes:"], none), e("notes:", None, None));
        assert_eq!(edit(&["a.rs:12:"], &|p: &Path| p == Path::new("a.rs:12:")), e("a.rs:12:", None, None));
        // A file really named so keeps its name.
        assert_eq!(edit(&["a.rs:12"], &|p: &Path| p == Path::new("a.rs:12")), e("a.rs:12", None, None));
        // `--` before a name that starts with a dash.
        assert_eq!(edit(&["--", "-x.txt"], none), e("-x.txt", None, None));
        assert!(edit(&["-x.txt"], none).is_err());
        assert!(edit(&[], none).is_err());
        assert!(edit(&["a", "b"], none).is_err());
        assert_eq!(edit(&["--help"], none), Ok(Cli::Help(HELP)));
        // `+LINE[:COLUMN]` first: the name after it is taken as it is.
        assert_eq!(edit(&["+12", "a.rs"], none), e("a.rs", Some(12), None));
        assert_eq!(edit(&["+12:5", "--", "a.rs"], none), e("a.rs", Some(12), Some(5)));
        assert_eq!(edit(&["+12:5", "--", "a.rs:3"], none), e("a.rs:3", Some(12), Some(5)));
        assert_eq!(edit(&["+1", "--", "-x.txt"], none), e("-x.txt", Some(1), None));
        assert_eq!(edit(&["+1", "--", "+2"], none), e("+2", Some(1), None));
        assert_eq!(edit(&["+1", "--", "--"], none), e("--", Some(1), None));
        assert!(edit(&["+1", "-x.txt"], none).is_err());
        assert!(edit(&["+1", "--"], none).is_err());
        assert!(edit(&["+1", "a", "b"], none).is_err());
        assert!(edit(&["+1", ""], none).is_err());
        // A lone `+12` is a position without a file; `--` names a file so.
        assert!(edit(&["+12"], none).is_err());
        assert_eq!(edit(&["--", "+12"], none), e("+12", None, None));
        assert!(edit(&["+x", "a.rs"], none).is_err());
        assert!(edit(&["+1:x", "a.rs"], none).is_err());
        // Through `parse`, from any context.
        assert_eq!(parse(&args(&["edit", "--", "x.txt"]), FINDER), e("x.txt", None, None));
        assert_eq!(parse(&args(&["edit", "x.txt:3"]), SHELL), e("x.txt", Some(3), None));
        // Wrapping, before the file.
        let w = |p: &str, wrap| Ok(Cli::Edit { path: p.into(), line: Some(2), col: None, wrap, reviewed: None });
        assert_eq!(edit(&["--wrap", "a.md:2"], none), w("a.md", Some(true)));
        assert_eq!(edit(&["--no-wrap", "--", "a.md:2"], none), w("a.md", Some(false)));
        assert_eq!(edit(&["--wrap", "--no-wrap", "a.md:2"], none), w("a.md", Some(false)));
        assert!(edit(&["--wrap"], none).is_err());
        // With a position given apart, in any order before the file.
        let wa = |p: &str, wrap| Ok(Cli::Edit { path: p.into(), line: Some(3), col: Some(4), wrap, reviewed: None });
        assert_eq!(edit(&["--wrap", "+3:4", "a.md"], none), wa("a.md", Some(true)));
        assert_eq!(edit(&["+3:4", "--no-wrap", "--", "a.md:2"], none), wa("a.md:2", Some(false)));
        assert_eq!(edit(&["+3:4", "--", "--wrap"], none), wa("--wrap", None));
        assert!(edit(&["--wrap", "+3"], none).is_err());
        assert!(edit(&["--no-wrap", "+x", "a.md"], none).is_err());
        assert_eq!(parse(&args(&["edit", "--wrap", "+3:4", "x.md"]), SHELL), wa("x.md", Some(true)));
    }

    #[test]
    fn edit_at_a_position_given_apart() {
        let edit = |list: &[&str]| {
            let a = args(list);
            let refs: Vec<&OsString> = a.iter().collect();
            parse_edit(&refs, |_: &Path| false)
        };
        let e = |p: &str, line: Option<usize>, col: Option<usize>| Ok(Cli::Edit { path: p.into(), line, col, wrap: None, reviewed: None });
        assert_eq!(edit(&["+12", "a.rs"]), e("a.rs", Some(12), None));
        assert_eq!(edit(&["+12:5", "--", "a.rs"]), e("a.rs", Some(12), Some(5)));
        // The name is taken as it is: no position read from it.
        assert_eq!(edit(&["+1", "--", "-a.rs:7"]), e("-a.rs:7", Some(1), None));
        assert_eq!(edit(&["+1", "--", "+2"]), e("+2", Some(1), None));
        for bad in [&["+", "a"][..], &["+x", "a"], &["+1:", "a"], &["+1:2:3", "a"], &["+1"], &["+1", "-a"], &["+1", "a", "b"], &["+1", "--", ""]] {
            assert!(edit(bad).is_err(), "{bad:?}");
        }
        assert_eq!(parse(&args(&["edit", "+3:4", "--", "x.txt"]), SHELL), e("x.txt", Some(3), Some(4)));
        // The lines of a review: the name is taken as it is here too.
        let lines = nyx_edit::reviewed::Reviewed { start: 41, end: 45, digest: 0xab };
        let given = |p: &str, line| Ok(Cli::Edit { path: p.into(), line, col: None, wrap: None, reviewed: Some(lines) });
        assert_eq!(edit(&["--reviewed", &lines.to_string(), "--", "a.rs:7"]), given("a.rs:7", None));
        assert_eq!(edit(&["--reviewed", &lines.to_string(), "+3", "a.rs"]), given("a.rs", Some(3)));
        for bad in [&["--reviewed"][..], &["--reviewed", "a.rs"], &["--reviewed", "41-45", "a.rs"], &["--reviewed", &lines.to_string()]] {
            assert!(edit(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn no_arguments() {
        assert_eq!(parse(&[], SHELL), Ok(open(None, false)));
        assert_eq!(parse(&[], FINDER), Ok(Cli::App(None)));
        assert_eq!(parse(&[], DEV), Ok(Cli::App(None)));
        assert_eq!(parse(&args(&["-psn_0_12345"]), FINDER), Ok(Cli::App(None)));
    }

    #[test]
    fn directories_and_options() {
        // From Launch Services the directory is for this process, the app,
        // to open: handing it to `open -a` would only reach this process
        // again and lose it. Launch Services starts apps in `/`.
        assert_eq!(parse(&args(&["."]), FINDER), Ok(app(Some("/"), false)));
        assert_eq!(parse(&args(&["."]), SCRIPT), Ok(open(Some("."), false)));
        // Only what NyX itself runs holds a web pane: a directory of that
        // name opens.
        assert_eq!(parse(&args(&WEB_PANE), SCRIPT), Ok(Cli::WebPane));
        assert_eq!(parse(&args(&["web-pane"]), SCRIPT), Ok(open(Some("web-pane"), false)));
        assert_eq!(parse(&args(&["web-pane", "--tab"]), SCRIPT), Ok(open(Some("web-pane"), true)));
        assert_eq!(parse(&args(&["--tab", "src"]), SHELL), Ok(open(Some("src"), true)));
        assert_eq!(parse(&args(&["--tab", "--window", "a"]), SHELL), Ok(open(Some("a"), false)));
        assert_eq!(parse(&args(&["--tab"]), DEV), Ok(open(None, true)));
        assert_eq!(parse(&args(&["--", "-dash"]), SHELL), Ok(open(Some("-dash"), false)));
        assert_eq!(parse(&args(&["-"]), SHELL), Ok(open(Some("-"), false)));
        assert_eq!(parse(&args(&["./setup"]), SHELL), Ok(open(Some("./setup"), false)));
        assert_eq!(parse(&args(&["--help"]), SHELL), Ok(Cli::Help(HELP)));
        assert_eq!(parse(&args(&["a", "-V"]), SHELL), Ok(Cli::Version));
        assert!(parse(&args(&["a", "b"]), SHELL).is_err());
        assert!(parse(&args(&["--bogus"]), SHELL).is_err());
    }

    /// `open -a NyX --args DIR` with NyX not running: this process is the
    /// app and must open DIR itself.
    #[test]
    fn repro_launch_services_dir_argument_runs_the_app() {
        assert_eq!(parse(&args(&["/tmp"]), FINDER), Ok(app(Some("/tmp"), false)));
        assert_eq!(parse(&args(&["--tab", "a/../b"]), FINDER), Ok(app(Some("/b"), true)));
        assert_eq!(parse(&args(&["--tab"]), FINDER), Ok(app(None, true)));
        assert!(parse(&args(&["--bogus"]), FINDER).is_err());
        assert!(matches!(parse(&args(&["setup"]), FINDER), Ok(Cli::Setup(_))));
    }

    #[test]
    fn launch_round_trips() {
        for request in [
            Open { dir: Some("/tmp/a b".into()), tab: true, preview: false },
            Open { dir: Some("/-x".into()), tab: false, preview: false },
            Open { dir: None, tab: false, preview: false },
            Open { dir: Some("/w/a b.md".into()), tab: true, preview: true },
        ] {
            assert_eq!(parse(&launch_args(&request), FINDER), Ok(Cli::App(Some(request))));
        }
        // Only the app's own launch takes `--preview`, and only with a file.
        assert!(parse(&args(&["--preview", "a.md"]), SHELL).is_err());
        assert!(parse(&args(&[LAUNCH, "--preview"]), FINDER).is_err());
    }

    #[test]
    fn view_text_names_the_file_safely() {
        let text = view_text("cat.PNG", Some(1_234_567));
        assert!(text.contains("cat.PNG") && text.contains("PNG image · 1.2 MB") && text.contains("q or ⌘W"), "{text}");
        let text = view_text("evil\x1b]0;x\x07.png", None);
        assert!(!text.contains("\x1b]") && !text.contains('\x07') && text.contains("cannot be read"), "{text:?}");
        assert_eq!(file_size(512), "512 bytes");
        assert_eq!(file_size(820_000), "820 KB");
        assert_eq!(file_size(3_400_000_000), "3.4 GB");
    }

    #[test]
    fn preview_and_view_take_one_file() {
        for ctx in [SHELL, FINDER, DEV] {
            assert_eq!(parse(&args(&["preview", "a.md"]), ctx), Ok(Cli::Preview("a.md".into())));
            assert_eq!(parse(&args(&["preview", "--", "-a.md"]), ctx), Ok(Cli::Preview("-a.md".into())));
            assert_eq!(parse(&args(&["view", "--", "x y.png"]), ctx), Ok(Cli::View("x y.png".into())));
            assert_eq!(parse(&args(&["preview", "--help"]), ctx), Ok(Cli::Help(HELP)));
        }
        for bad in [&["preview"][..], &["preview", "a", "b"], &["preview", "-x"], &["preview", ""], &["view"], &["view", "--", ""]] {
            assert!(parse(&args(bad), SHELL).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn only_previewable_files_are_sent() {
        let dir = std::env::temp_dir().join(format!("nyx-prev-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let md = dir.join("a.MD");
        std::fs::write(&md, "# hi").unwrap();
        let rs = dir.join("a.rs");
        std::fs::write(&rs, "fn main() {}").unwrap();
        assert_eq!(previewable(&md, Path::new("a.MD")), Ok(()));
        assert!(previewable(&rs, Path::new("a.rs")).unwrap_err().contains("previews Markdown"));
        assert!(previewable(&dir, Path::new("d")).unwrap_err().contains("not a file"));
        assert!(previewable(&dir.join("gone.md"), Path::new("gone.md")).unwrap_err().contains("no such file"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn segment_is_a_command() {
        for ctx in [SHELL, FINDER, DEV, SCRIPT] {
            assert_eq!(
                parse(&args(&["segment", "build", "a b"]), ctx),
                Ok(Cli::Segment { key: "build".into(), text: "a b".into() })
            );
            assert_eq!(
                parse(&args(&["segment", "build"]), ctx),
                Ok(Cli::Segment { key: "build".into(), text: "".into() })
            );
        }
        for bad in [&["segment"][..], &["segment", "a", "b", "c"], &["segment", "a b"], &["segment", ""]] {
            assert!(parse(&args(bad), SHELL).is_err(), "{bad:?}");
        }
    }

    /// Outside NyX, or with no app there, `nyx segment` does nothing,
    /// quickly, and succeeds; it never starts the app or creates anything.
    #[test]
    fn segment_without_an_app_does_nothing() {
        use std::collections::HashMap;
        use std::ffi::OsStr;
        use std::time::{Duration, Instant};
        let base = PathBuf::from(format!("/tmp/nyx-seg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let socket = base.join("state/nyx.sock");
        let pane = instance::pane_ref(3);
        let pane = OsStr::new(&pane);
        let run = |vars: &[(&str, &OsStr)]| {
            let vars: HashMap<String, OsString> =
                vars.iter().map(|(k, v)| (k.to_string(), v.to_os_string())).collect();
            let start = Instant::now();
            let status = segment("build", &"ok".into(), |name| vars.get(name).cloned());
            assert!(start.elapsed() < Duration::from_millis(500));
            status
        };
        assert_eq!(run(&[]), 0);
        assert_eq!(run(&[("NYX_PANE", pane)]), 0);
        assert_eq!(run(&[("NYX_SOCKET", socket.as_os_str())]), 0);
        assert_eq!(run(&[("NYX_PANE", pane), ("NYX_SOCKET", socket.as_os_str())]), 0);
        assert_eq!(run(&[("NYX_PANE", OsStr::new("junk")), ("NYX_SOCKET", socket.as_os_str())]), 0);
        assert!(!socket.parent().unwrap().exists());
        // A socket file nobody listens on (the app crashed).
        std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
        drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
        assert_eq!(run(&[("NYX_PANE", pane), ("NYX_SOCKET", socket.as_os_str())]), 0);
        let left: Vec<_> = std::fs::read_dir(socket.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, [OsString::from("nyx.sock")]);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Inside NyX it reaches the app.
    #[test]
    fn segment_reaches_the_app() {
        use std::io::Read;
        let base = PathBuf::from(format!("/tmp/nyx-segok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let socket = base.join("nyx.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let pane = OsString::from(instance::pane_ref(3));
        let env = |name: &str| match name {
            "NYX_PANE" => Some(pane.clone()),
            "NYX_SOCKET" => Some(socket.clone().into()),
            _ => None,
        };
        assert_eq!(segment("build", &"a b".into(), env), 0);
        let mut bytes = Vec::new();
        listener.accept().unwrap().0.read_to_end(&mut bytes).unwrap();
        assert_eq!(
            instance::decode_request(&bytes),
            Ok(instance::Request::Segment(instance::Segment {
                pid: std::process::id(),
                pane: 3,
                key: "build".into(),
                text: "a b".into(),
            }))
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn tabs_are_commands() {
        for ctx in [SHELL, FINDER, DEV, SCRIPT] {
            assert_eq!(parse(&args(&["tabs"]), ctx), Ok(Cli::Tabs));
            assert_eq!(
                parse(&args(&["tab", "4521", "2"]), ctx),
                Ok(Cli::SelectTab(SelectTab::At { window: 4521, index: 2 }))
            );
            assert_eq!(parse(&args(&["tab", "--id", "17"]), ctx), Ok(Cli::SelectTab(SelectTab::Id(17))));
        }
        for bad in [
            &["tabs", "x"][..],
            &["tab"],
            &["tab", "1"],
            &["tab", "1", "2", "3"],
            &["tab", "-1", "2"],
            &["tab", "1", "+2"],
            &["tab", "x", "2"],
            &["tab", "", "2"],
            &["tab", "99999999999999999999", "0"],
            &["tab", "--id"],
            &["tab", "--id", "x"],
            &["tab", "--id", "-1"],
            &["tab", "--id", ""],
            &["tab", "--id", "1", "2"],
            &["tab", "4521", "--id"],
            &["tab", "--id", "99999999999999999999999"],
        ] {
            assert!(parse(&args(bad), SHELL).is_err(), "{bad:?}");
        }
        // A directory of that name is still reachable.
        assert_eq!(parse(&args(&["./tabs"]), SHELL), Ok(open(Some("./tabs"), false)));
    }

    #[test]
    fn web_is_a_command() {
        let web = |list: &[&str], timeout: Option<u64>| {
            Ok(Cli::Web { words: list.iter().map(|w| w.to_string()).collect(), timeout: timeout.map(Duration::from_secs), session: None })
        };
        for ctx in [SHELL, FINDER, DEV, SCRIPT] {
            assert_eq!(parse(&args(&["web", "open", "docs.nyx.test"]), ctx), web(&["open", "docs.nyx.test"], None));
            for help in [&["web"][..], &["web", "help"], &["web", "--help"], &["web", "-h"]] {
                assert_eq!(parse(&args(help), ctx), Ok(Cli::Help(WEB_HELP)));
            }
        }
        // Words go through as they are, whatever they look like.
        assert_eq!(parse(&args(&["web", "type", "e4", " --help\n\"x\" "]), SHELL), web(&["type", "e4", " --help\n\"x\" "], None));
        assert_eq!(parse(&args(&["web", "type", "e4", ""]), SHELL), web(&["type", "e4", ""], None));
        assert_eq!(parse(&args(&["web", "type", "e4", "--help"]), SHELL), web(&["type", "e4", "--help"], None));
        // `--timeout` is taken out, wherever it stands.
        assert_eq!(parse(&args(&["web", "wait", "p2", "--timeout", "90"]), SHELL), web(&["wait", "p2"], Some(90)));
        assert_eq!(parse(&args(&["web", "wait", "--timeout=5", "p2"]), SHELL), web(&["wait", "p2"], Some(5)));
        assert_eq!(parse(&args(&["web", "wait", "--timeout", "0"]), SHELL), web(&["wait"], Some(0)));
        // But not as the text to type.
        for text in ["--timeout", "--timeout=5", "--timeout=x"] {
            assert_eq!(parse(&args(&["web", "type", "e4", text]), SHELL), web(&["type", "e4", text], None));
            assert_eq!(parse(&args(&["web", "type", "e4", text, "--timeout", "9"]), SHELL), web(&["type", "e4", text], Some(9)));
        }
        // The text of this one may be left out, that of the other not.
        assert_eq!(parse(&args(&["web", "click", "e4", "--accept-dialog", "--timeout", "9"]), SHELL), web(&["click", "e4", "--accept-dialog"], Some(9)));
        assert_eq!(parse(&args(&["web", "click", "e4", "--accept-dialog", "Sure?", "--timeout=9"]), SHELL), web(&["click", "e4", "--accept-dialog", "Sure?"], Some(9)));
        assert_eq!(parse(&args(&["web", "click", "e4", "--dialog-answer", "--timeout"]), SHELL), web(&["click", "e4", "--dialog-answer", "--timeout"], None));
        assert_eq!(parse(&args(&["web", "type", "--timeout", "9", "e4", "x"]), SHELL), web(&["type", "e4", "x"], Some(9)));
        assert_eq!(parse(&args(&["web", "type", "--read", "e4", "--timeout"]), SHELL), web(&["type", "--read", "e4", "--timeout"], None));
        for bad in [
            &["web", "wait", "--timeout"][..],
            &["web", "wait", "--timeout", "p2"],
            &["web", "wait", "--timeout", "-1"],
            &["web", "wait", "--timeout", "+1"],
            &["web", "wait", "--timeout", ""],
            &["web", "wait", "--timeout="],
            &["web", "wait", "--timeout=1.5"],
            &["web", "wait", "--timeout", "99999999999999999999999"],
        ] {
            assert!(parse(&args(bad), SHELL).is_err(), "{bad:?}");
        }
        use std::os::unix::ffi::OsStringExt;
        assert!(parse(&["web".into(), "open".into(), OsString::from_vec(vec![0xff])], SHELL).is_err());
        // A directory of that name is still reachable.
        assert_eq!(parse(&args(&["./web"]), SHELL), Ok(open(Some("./web"), false)));
    }

    #[test]
    fn web_takes_a_session_before_the_command_and_nowhere_else() {
        let web = |list: &[&str], session: Option<&str>| {
            Ok(Cli::Web { words: list.iter().map(|w| w.to_string()).collect(), timeout: None, session: session.map(String::from) })
        };
        let shell = |list: &[&str]| parse(&args(list), SHELL);
        assert_eq!(shell(&["web", "--session", "s_a-1", "read", "e4"]), web(&["read", "e4"], Some("s_a-1")));
        assert_eq!(shell(&["web", "--session=s_a-1", "batch", "read"]), web(&["batch", "read"], Some("s_a-1")));
        // Whatever it is: the app says whether it is one.
        assert_eq!(shell(&["web", "--session", "nonsense", "cancel"]), web(&["cancel"], Some("nonsense")));
        let words = ["wait"].map(String::from).to_vec();
        let both = Ok(Cli::Web { words, timeout: Some(Duration::from_secs(9)), session: Some("s_a-1".into()) });
        assert_eq!(shell(&["web", "--timeout", "9", "--session", "s_a-1", "wait"]), both);
        assert_eq!(shell(&["web", "--session", "s_a-1", "--timeout=9", "wait"]), both);
        // A text that looks like it is a text.
        for text in ["--session", "--session=s_a-1"] {
            assert_eq!(shell(&["web", "type", "e4", text]), web(&["type", "e4", text], None));
            assert_eq!(shell(&["web", "wait", "--text", text]), web(&["wait", "--text", text], None));
            assert_eq!(shell(&["web", "--session", "s_b-2", "type", "e4", text]), web(&["type", "e4", text], Some("s_b-2")));
        }
        for (bad, why) in [
            (&["web", "--session"][..], "--session takes the handle"),
            (&["web", "--session=", "read"], "--session takes the handle"),
            (&["web", "--session", "", "read"], "--session takes the handle"),
            (&["web", "--session", "s_a-1", "--session", "s_b-2", "read"], "--session is there twice"),
            // Else it would be an address to look up in the terminal's page.
            (&["web", "open", "a.test", "--session", "s_a-1"], "--session goes before the command: nyx web --session HANDLE open"),
            (&["web", "read", "--session=s_a-1"], "--session goes before the command"),
        ] {
            let said = shell(bad).unwrap_err();
            assert!(said.starts_with(why) && !said.contains("s_a-1"), "{bad:?}: {said}");
        }
        assert_eq!(shell(&["web", "--session", "s_a-1"]), Ok(Cli::Help(WEB_HELP)));
    }

    #[test]
    fn web_takes_the_session_of_its_shell_when_none_is_given() {
        let of = |given: Option<&str>, set: Option<&str>| web_session(given.map(String::from), &|name| set.filter(|_| name == WEB_SESSION).map(OsString::from));
        assert_eq!(of(None, None), Ok(None));
        assert_eq!(of(None, Some("s_a-1")), Ok(Some("s_a-1".into())));
        assert_eq!(of(Some("s_b-2"), Some("s_a-1")), Ok(Some("s_b-2".into())));
        assert_eq!(of(Some("s_b-2"), Some("")), Ok(Some("s_b-2".into())));
        assert!(of(None, Some("")).unwrap_err().contains("NYX_WEB_SESSION is empty"));
    }

    #[test]
    fn what_a_helper_reports_is_a_text_whatever_it_looks_like() {
        let words = |given: &[&str]| match parse(&args(given), SHELL) {
            Ok(Cli::Web { words, timeout, session }) => (words, timeout, session),
            other => panic!("{other:?}"),
        };
        let report = ["report", "evidence", "--text", "--timeout=3 was ignored"];
        let (told, timeout, session) = words(&[&["web", "--session", "s_a-x"], &report[..], &["--timeout", "9"]].concat());
        assert_eq!((told, timeout, session.as_deref()), (report.map(String::from).to_vec(), Some(Duration::from_secs(9)), Some("s_a-x")));
        let create = ["session", "create", "--goal", "--session is given to the helper", "--data", "--timeout"];
        assert_eq!(words(&[&["web"], &create[..]].concat()).0, create.map(String::from));
    }

    #[test]
    fn a_command_in_line_waits_past_the_time_a_page_has() {
        let step = |reply: &str, elapsed, timeout: Option<u64>| web_step(reply.to_string(), Duration::from_secs(elapsed), timeout.map(Duration::from_secs), WaitsFor::Page);
        let ask = || WebStep::Ask { ticket: "17".into(), after: WEB_TURN };
        for (elapsed, timeout) in [(0, None), (31, None), (5000, None), (10, Some(60)), (60, Some(60))] {
            assert_eq!(step("queued 17", elapsed, timeout), ask(), "{elapsed} {timeout:?}");
        }
        // The app says when it is over; this is for when it does not.
        assert_eq!(step("queued 17", 61, Some(60)), WebStep::Print("queued  no answer yet, and nothing was done; send the same again".into()));
        for told in ["queued  2 of 2 at a time are running: nothing was done", "queued", "queued x"] {
            assert_eq!(step(told, 0, None), WebStep::Print(told.into()));
        }
    }

    #[test]
    fn web_waits_for_pending_replies_until_the_deadline() {
        let ms = Duration::from_millis;
        let step = |reply: &str, elapsed, timeout| web_step(reply.to_string(), elapsed, timeout, WaitsFor::Page);
        let print = |text: &str| WebStep::Print(text.into());
        let ask = |after| WebStep::Ask { ticket: "17".into(), after };
        // A final reply is printed as it is, however late.
        for reply in ["ok  “Surface”, 9 references\ne2  link  Resizing", "needs-permission p2  submit form", "ok  a\npending 3", "\n"] {
            assert_eq!(step(reply, ms(0), None), print(reply));
            assert_eq!(step(reply, ms(99_000), Some(ms(1000))), print(reply));
        }
        // Only `pending` and a number is a ticket.
        for reply in ["pending", "pending ", "pending x", "pending 1 2", "pending  17"] {
            assert_eq!(step(reply, ms(0), None), print(reply));
        }
        // Soon at first, then less often.
        for (elapsed, after) in [(0, 5), (50, 5), (200, 20), (500, 50), (9_999, 50), (10_000, 100)] {
            assert_eq!(step("pending 17", ms(elapsed), None), ask(ms(after)), "{elapsed} ms");
        }
        assert_eq!(step("pending 17\n", ms(29_000), None), ask(ms(100)));
        assert_eq!(step("pending 17", ms(29_970), None), ask(ms(30)));
        assert_eq!(step("pending 17", ms(30_000), None), print("loading  still loading after 30 s"));
        assert_eq!(step("pending 17", ms(30_000), Some(ms(90_000))), ask(ms(100)));
        assert_eq!(step("pending 17", ms(90_000), Some(ms(90_000))), print("timed-out  no answer yet"));
        assert_eq!(step("pending 17", ms(0), Some(ms(0))), print("timed-out  no answer yet"));
        // Nothing loads while the person is waited for.
        assert_eq!(web_step("pending 17".into(), ms(30_000), None, WaitsFor::Person), print("timed-out  no answer yet"));
        // The app has a second more to say that a page did not change.
        let change = |elapsed, timeout: Option<Duration>| {
            web_step("pending 17".into(), elapsed, timeout, WaitsFor::Change(timeout.unwrap_or(ms(10_000))))
        };
        let late = print("timed-out  no answer yet; see what is there with nyx web read");
        assert_eq!(change(ms(10_970), None), ask(ms(30)));
        assert_eq!(change(ms(11_000), None), late);
        assert_eq!(change(ms(2_990), Some(ms(2000))), ask(ms(10)));
        assert_eq!(change(ms(3_000), Some(ms(2000))), late);
        assert_eq!(change(ms(0), Some(Duration::MAX)), ask(ms(5)));
    }

    #[test]
    fn web_leaves_the_text_waited_for_alone() {
        let web = |list: &[&str], timeout: Option<u64>| {
            Ok(Cli::Web { words: list.iter().map(|w| w.to_string()).collect(), timeout: timeout.map(Duration::from_secs), session: None })
        };
        let shell = |list: &[&str]| parse(&args(list), SHELL);
        for flag in ["--text", "--gone"] {
            assert_eq!(shell(&["web", "wait", flag, "Loaded result", "--timeout", "5"]), web(&["wait", flag, "Loaded result"], Some(5)));
            assert_eq!(shell(&["web", "wait", "--timeout", "5", flag, "x"]), web(&["wait", flag, "x"], Some(5)));
            for text in ["--timeout", "--timeout=9", "--quiet", ""] {
                assert_eq!(shell(&["web", "wait", flag, text]), web(&["wait", flag, text], None));
            }
            // Only as the first word: after a prompt it takes no text.
            assert_eq!(shell(&["web", "wait", "p1", flag, "--timeout", "5"]), web(&["wait", "p1", flag], Some(5)));
        }
        assert_eq!(shell(&["web", "wait", "--quiet", "--timeout=3"]), web(&["wait", "--quiet"], Some(3)));
        // The same for what goes with a command that acts.
        for flag in ["--until-text", "--until-gone"] {
            assert_eq!(shell(&["web", "click", "e7", flag, "--timeout", "--timeout", "5"]), web(&["click", "e7", flag, "--timeout"], Some(5)));
            assert_eq!(
                shell(&["web", "type", flag, "Hello", "e4", "--timeout", "--timeout=5"]),
                web(&["type", flag, "Hello", "e4", "--timeout"], Some(5))
            );
            assert_eq!(shell(&["web", "type", "e4", flag, "--timeout", "5"]), web(&["type", "e4", flag], Some(5)));
        }
    }

    #[test]
    fn web_makes_the_file_of_a_shot_absolute() {
        let run = |list: &[&str]| web_words(list.iter().map(|w| w.to_string()).collect(), || Ok("/w/site".into())).unwrap();
        assert_eq!(run(&["shot", "a b.png"]), ["shot", "/w/site/a b.png"]);
        assert_eq!(run(&["shot", "../out/x.png"]), ["shot", "/w/out/x.png"]);
        assert_eq!(run(&["shot", "/tmp/x.png"]), ["shot", "/tmp/x.png"]);
        // Everything else is the app's to judge.
        assert_eq!(run(&["shot", "--marks", "a.png"]), ["shot", "--marks", "/w/site/a.png"]);
        assert_eq!(run(&["shot", "a.png", "--marks"]), ["shot", "/w/site/a.png", "--marks"]);
        assert_eq!(run(&["shot", "--marks"]), ["shot", "--marks"]);
        assert_eq!(run(&["shot"]), ["shot"]);
        assert_eq!(run(&["shot", ""]), ["shot", ""]);
        assert_eq!(run(&["shot", "e14", "b.png"]), ["shot", "e14", "/w/site/b.png"]);
        assert_eq!(run(&["shot", "--small", "a.png", "--marks"]), ["shot", "--small", "/w/site/a.png", "--marks"]);
        assert_eq!(run(&["shot", "--changes", "a.png"]), ["shot", "--changes", "/w/site/a.png"]);
        assert_eq!(run(&["shot", "--changes=3", "a.png"]), ["shot", "--changes=3", "/w/site/a.png"]);
        assert_eq!(run(&["shot", "a.png", "--marks", "--changes="]), ["shot", "/w/site/a.png", "--marks", "--changes="]);
        assert_eq!(run(&["shot", "a", "b", "c"]), ["shot", "a", "b", "c"]);
        assert_eq!(run(&["open", "a"]), ["open", "a"]);
    }

    #[test]
    fn web_makes_the_files_of_a_click_absolute() {
        let run = |list: &[&str]| web_words(list.iter().map(|w| w.to_string()).collect(), || Ok("/w/site".into())).unwrap();
        assert_eq!(
            run(&["click", "e5", "--file", "a b.png", "--read", "--file=../b.png", "--file", "/tmp/c"]),
            ["click", "e5", "--file", "/w/site/a b.png", "--read", "--file=/w/b.png", "--file", "/tmp/c"]
        );
        assert_eq!(run(&["click", "--file", "--file", "e5"]), ["click", "--file", "/w/site/--file", "e5"]);
        assert_eq!(run(&["click", "e5", "--until-text", "--file", "--file", "x"]), ["click", "e5", "--until-text", "--file", "--file", "/w/site/x"]);
        // The app says what is wrong with these.
        assert_eq!(run(&["click", "e5", "--file"]), ["click", "e5", "--file"]);
        assert_eq!(run(&["click", "e5", "--file", ""]), ["click", "e5", "--file", ""]);
        assert_eq!(run(&["type", "e5", "--file=x"]), ["type", "e5", "--file=x"]);
        // `--timeout` as the name of a file is one.
        let args = args(&["web", "click", "e5", "--file", "--timeout", "--timeout", "5"]);
        let words = ["click", "e5", "--file", "--timeout"].map(String::from).to_vec();
        assert_eq!(parse(&args, SHELL), Ok(Cli::Web { words, timeout: Some(Duration::from_secs(5)), session: None }));
    }

    #[test]
    fn web_batch_checks_every_step_before_the_first() {
        let steps = |list: &[&str], input: &str| {
            let list: Vec<String> = list.iter().map(|w| w.to_string()).collect();
            web_batch(&list, || Ok(input.to_string()), || Ok("/w/site".into()))
        };
        let words = |list: &[&str], input: &str| steps(list, input).unwrap().iter().map(|s| s.words.join("|")).collect::<Vec<_>>();
        assert_eq!(
            words(&["type e2 \"Hà Nội\"", "shot 'a b.png'", "wait p1 --timeout 90", "type e2 --timeout"], "not read"),
            ["type|e2|Hà Nội", "shot|/w/site/a b.png", "wait|p1", "type|e2|--timeout"]
        );
        assert_eq!(steps(&["wait p1 --timeout 90"], "").unwrap()[0].timeout, Some(Duration::from_secs(90)));
        assert_eq!(words(&[], "type e2 \"a\"\r\n\n  click e3 --find \"3 results\"\n"), ["type|e2|a", "click|e3|--find|3 results"]);
        for (list, why) in [
            (&["click e1", "clik e2"][..], "step 2: there is no command \"clik\""),
            (&["click e1", "type e2 \"a"], "step 2: a \" is not closed"),
            (&["read", "batch read"], "step 2: a batch takes no other batch"),
            (&["read", "help"], "step 2: a step is a command"),
            (&["read --timeout x"], "step 1: --timeout takes"),
            (&["read", "--session s_a-1 read"], "step 2: --session goes before batch"),
            (&["read --session s_a-1"], "step 1: --session goes before the command"),
            (&[], "batch needs its steps"),
            (&["read"; 21], "a batch has at most 20 steps"),
        ] {
            let e = steps(list, "").unwrap_err();
            assert!(e.starts_with(why), "{e}");
        }
        let ctx = |list: &[&str]| parse(&args(list), SHELL);
        assert_eq!(ctx(&["web", "batch", "--help"]), Ok(Cli::Help(WEB_HELP)));
        let words = ["batch", "wait p1 --timeout 5"].map(String::from).to_vec();
        assert_eq!(ctx(&["web", "batch", "wait p1 --timeout 5", "--timeout", "60"]), Ok(Cli::Web { words, timeout: Some(Duration::from_secs(60)), session: None }));
        // The text looked for is no option.
        let words = ["read", "--find", "--timeout"].map(String::from).to_vec();
        assert_eq!(ctx(&["web", "read", "--find", "--timeout"]), Ok(Cli::Web { words, timeout: None, session: None }));
    }

    #[test]
    fn web_needs_a_pane_and_an_app() {
        let run = |pane: Option<&str>, socket: Option<&str>, words: &[&str]| {
            let (pane, socket) = (pane.map(OsString::from), socket.map(OsString::from));
            web_reply(words.iter().map(|w| w.to_string()).collect(), None, None, |name| match name {
                "NYX_PANE" => pane.clone(),
                "NYX_SOCKET" => socket.clone(),
                _ => None,
            })
        };
        let missing = "/tmp/nyx-web-no-such.sock";
        assert_eq!(run(None, None, &["read"]).unwrap_err(), "run it in a NyX pane");
        assert_eq!(run(Some("1:2"), None, &["read"]).unwrap_err(), "run it in a NyX pane");
        assert_eq!(run(None, Some(missing), &["read"]).unwrap_err(), "run it in a NyX pane");
        assert!(run(Some("1:2"), Some(missing), &["read"]).unwrap_err().contains("not running"));
        let long = "x".repeat(100_000);
        assert!(run(Some("1:2"), Some(missing), &["type", "e4", &long]).unwrap_err().contains("too long"));
    }

    /// Against a stand-in for the app: asks again with the ticket until the
    /// reply is there, over a new connection each time.
    #[test]
    fn web_asks_again_until_the_reply_is_there() {
        use std::io::{Read, Write};
        let base = PathBuf::from(format!("/tmp/nyx-webok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let socket = base.join("nyx.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        // Answers each connection in turn, and gives back the words it got.
        let app = |answers: &'static [&'static str]| {
            let listener = listener.try_clone().unwrap();
            std::thread::spawn(move || {
                let mut got = Vec::new();
                for answer in answers {
                    let mut stream = listener.accept().unwrap().0;
                    let mut bytes = Vec::new();
                    stream.read_to_end(&mut bytes).unwrap();
                    let Ok(instance::Request::Web(web)) = instance::decode_request(&bytes) else { panic!() };
                    assert_eq!((web.pid, web.pane), (std::process::id(), 3));
                    assert!(web.timing.sent.is_some_and(|at| at <= instance::uptime()));
                    let of = web.session.map(|s| format!("{s}: ")).unwrap_or_default();
                    got.push(format!("{of}{}", web.args.join("|")));
                    stream.write_all(answer.as_bytes()).unwrap();
                }
                got
            })
        };
        let env = |name: &str| match name {
            "NYX_PANE" => Some(OsString::from(instance::pane_ref(3))),
            "NYX_SOCKET" => Some(socket.clone().into()),
            _ => None,
        };
        let click = || vec!["click".to_string(), "e 3".to_string()];
        // An app too busy to answer one of the questions is asked again.
        let seen = app(&["ok\npending 8", "ok\npending 8", "error NyX is busy\n", "ok\nok  “Present modes”\n"]);
        assert_eq!(web_reply(click(), None, None, env), Ok("ok  “Present modes”\n".into()));
        assert_eq!(seen.join().unwrap(), ["click|e 3", "result|8", "result|8", "result|8"]);
        // The session goes with each question, or its reply is not given.
        let seen = app(&["ok\npending 8", "ok\nok"]);
        assert_eq!(web_reply(click(), None, Some("s_a-1"), env), Ok("ok".into()));
        assert_eq!(seen.join().unwrap(), ["s_a-1: click|e 3", "s_a-1: result|8"]);
        // A failure is sent however long it is told.
        let seen = app(&["ok\nok  order failed"]);
        let failed = ["report", "assert", "order", "--expected", "1", "--actual", &"x".repeat(100_000), "--fail"].map(String::from).to_vec();
        assert_eq!(web_reply(failed, None, Some("s_a-1"), env), Ok("ok  order failed".into()));
        let sent = &seen.join().unwrap()[0];
        assert!(sent.starts_with("s_a-1: report|assert|order|--expected|1|--actual|xxx") && sent.ends_with("x…|--fail"));
        // With no time given, the reply is looked at once and not waited for.
        let seen = app(&["ok\npending 9", "ok\npending 9"]);
        let start = Instant::now();
        let zero = web_reply(click(), Some(Duration::ZERO), None, env);
        assert_eq!(zero, Ok("timed-out  no answer yet".into()));
        assert_eq!(web_reply(click(), Some(Duration::ZERO), None, env), zero);
        assert!(start.elapsed() < Duration::from_secs(2));
        seen.join().unwrap();
        // A refusal is a reply; an empty one comes from another app.
        let seen = app(&["error web: not ready\n", "ok\n"]);
        assert_eq!(web_reply(click(), None, None, env), Ok("error  web: not ready".into()));
        assert!(web_reply(click(), None, None, env).unwrap_err().contains("no longer running"));
        seen.join().unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn setup_is_a_command() {
        assert!(matches!(parse(&args(&["setup"]), SHELL), Ok(Cli::Setup(_))));
        assert!(parse(&args(&["setup", "--bogus"]), SHELL).is_err());
    }

    #[test]
    fn directories_resolve_against_the_caller() {
        let base = std::env::temp_dir().join(format!("nyx-cli-{}", std::process::id()));
        let sub = base.join("a/b");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(base.join("file"), "").unwrap();
        assert_eq!(resolve_dir(None, &sub), Ok(sub.clone()));
        assert_eq!(resolve_dir(Some(Path::new(".")), &sub), Ok(sub.clone()));
        assert_eq!(resolve_dir(Some(Path::new("..")), &sub), Ok(base.join("a")));
        assert_eq!(resolve_dir(Some(Path::new("a/./b/")), &base), Ok(sub.clone()));
        assert_eq!(resolve_dir(Some(&sub), Path::new("/")), Ok(sub.clone()));
        assert_eq!(resolve_dir(Some(Path::new("file")), &base), Err("file: not a directory".into()));
        assert_eq!(resolve_dir(Some(Path::new("nope")), &base), Err("nope: no such directory".into()));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn bundle_paths() {
        assert_eq!(
            bundle_of(Path::new("/Applications/NyX.app/Contents/MacOS/nyx")),
            Some(PathBuf::from("/Applications/NyX.app"))
        );
        // Any bundle name counts, so an app installed as Nyx.app before the
        // rename, or one renamed in Finder, is still the bundled app.
        assert_eq!(
            bundle_of(Path::new("/Applications/Nyx.app/Contents/MacOS/nyx")),
            Some(PathBuf::from("/Applications/Nyx.app"))
        );
        assert_eq!(
            bundle_of(Path::new("/Users/me/Apps/Terminal X.app/Contents/MacOS/nyx")),
            Some(PathBuf::from("/Users/me/Apps/Terminal X.app"))
        );
        assert_eq!(bundle_of(Path::new("/work/nyx/target/release/nyx")), None);
        assert_eq!(bundle_of(Path::new("/nyx")), None);
    }
}
