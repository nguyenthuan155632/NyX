//! The command line: `nyx [DIR]` opens a window in DIR (in the running app
//! when there is one), `nyx setup` installs the status bar integrations,
//! `nyx tabs` and `nyx tab` list and select the running app's tabs, `nyx
//! edit` runs the editor in this terminal.
//! Decided at the top of `main`, before any window or GPU work; started with
//! no arguments from Finder or the Dock, NyX runs as it always has.

use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use crate::instance::{self, Open, SelectTab, Sent};
use crate::setup;

/// Internal: run as the app and open this request once the session is
/// restored. Passed by the CLI when it starts the app.
pub const LAUNCH: &str = "--launch";

pub const HELP: &str = "\
NyX, a GPU terminal for macOS

Usage:
  nyx [--window | --tab] [DIR]   open DIR (default: the current directory)
  nyx setup [TARGET...] [OPTIONS]
  nyx edit [--wrap | --no-wrap] [+LINE[:COL]] [--] FILE[:LINE[:COL]]
  nyx preview FILE
  nyx segment KEY [TEXT]
  nyx tabs
  nyx tab WINDOW INDEX | --id ID
  nyx --help | --version

Opening:
  If NyX is running, it opens a new window (or with --tab, a tab in its
  front window) with the shell in DIR, and this command returns at once.
  Otherwise NyX starts, restores the last session, and opens DIR on top.

Commands:
  edit     edit FILE in this terminal with NyX's editor, at LINE when
           given; a FILE that does not exist is made on the first save;
           --wrap / --no-wrap wrap long lines or not (default: prose
           wraps, code does not)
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

Options:
  --window     open a new window (the default)
  --tab        open a tab in the front window
  -h, --help   show this help
  -V, --version  show the version
";

#[derive(Debug, PartialEq)]
pub enum Cli {
    /// Run the app, opening `Option<Open>` once it is up.
    App(Option<Open>),
    /// Ask the running app, or a new one, to open a directory.
    Open { dir: Option<PathBuf>, tab: bool },
    Setup(setup::Args),
    /// Edit a file in this terminal; `wrap` from `--wrap` / `--no-wrap`.
    Edit { path: PathBuf, line: Option<usize>, col: Option<usize>, wrap: Option<bool> },
    /// Show a file's preview in the running app (or a new one).
    Preview(PathBuf),
    /// Internal: hold the pane of an image NyX shows as a preview.
    View(PathBuf),
    /// Set or clear a status segment of the pane this runs in.
    Segment { key: String, text: OsString },
    /// List the running app's tabs.
    Tabs,
    /// Select a tab of the running app.
    SelectTab(SelectTab),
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

const EDIT_USAGE: &str = "usage: nyx edit [--wrap | --no-wrap] [+LINE[:COLUMN]] [--] FILE[:LINE[:COLUMN]]";

/// `nyx edit [--wrap | --no-wrap] [+LINE[:COLUMN]] [--] FILE[:LINE[:COLUMN]][:]`,
/// the flags and the position in any order before the file. A file whose
/// name really ends in `:12` (`exists` says so) keeps it, and so does any
/// name after `+LINE`, as NyX opens files. A `+` before the file that is
/// not a position is an error: `--` or `./` before a name that starts
/// with `+`.
fn parse_edit(args: &[&OsString], exists: impl Fn(&Path) -> bool) -> Result<Cli, String> {
    let number = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<usize>().ok()).flatten();
    let mut args = args;
    let mut wrap = None;
    let mut at = None;
    while let [first, rest @ ..] = args {
        match first.to_str() {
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
    let edit = |path: PathBuf, line, col| Cli::Edit { path, line, col, wrap };
    if let Some((line, col)) = at {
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
        return Ok(edit(PathBuf::from(file), Some(line), col));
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
pub fn edit(path: PathBuf, line: Option<usize>, col: Option<usize>, wrap: Option<bool>) -> i32 {
    let config = crate::config::load_quiet();
    let theme = config.colors.theme();
    let wrap = wrap.or(config.editor.wrap.on());
    let opts = nyx_edit::Options { selection: theme.selection, wrap, ..Default::default() };
    nyx_edit::run(nyx_edit::tty::Args { path, line, col, opts })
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
fn file_size(n: u64) -> String {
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
        let e = |p: &str, line: Option<usize>, col: Option<usize>| Ok(Cli::Edit { path: p.into(), line, col, wrap: None });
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
        let w = |p: &str, wrap| Ok(Cli::Edit { path: p.into(), line: Some(2), col: None, wrap });
        assert_eq!(edit(&["--wrap", "a.md:2"], none), w("a.md", Some(true)));
        assert_eq!(edit(&["--no-wrap", "--", "a.md:2"], none), w("a.md", Some(false)));
        assert_eq!(edit(&["--wrap", "--no-wrap", "a.md:2"], none), w("a.md", Some(false)));
        assert!(edit(&["--wrap"], none).is_err());
        // With a position given apart, in any order before the file.
        let wa = |p: &str, wrap| Ok(Cli::Edit { path: p.into(), line: Some(3), col: Some(4), wrap });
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
        let e = |p: &str, line: Option<usize>, col: Option<usize>| Ok(Cli::Edit { path: p.into(), line, col, wrap: None });
        assert_eq!(edit(&["+12", "a.rs"]), e("a.rs", Some(12), None));
        assert_eq!(edit(&["+12:5", "--", "a.rs"]), e("a.rs", Some(12), Some(5)));
        // The name is taken as it is: no position read from it.
        assert_eq!(edit(&["+1", "--", "-a.rs:7"]), e("-a.rs:7", Some(1), None));
        assert_eq!(edit(&["+1", "--", "+2"]), e("+2", Some(1), None));
        for bad in [&["+", "a"][..], &["+x", "a"], &["+1:", "a"], &["+1:2:3", "a"], &["+1"], &["+1", "-a"], &["+1", "a", "b"], &["+1", "--", ""]] {
            assert!(edit(bad).is_err(), "{bad:?}");
        }
        assert_eq!(parse(&args(&["edit", "+3:4", "--", "x.txt"]), SHELL), e("x.txt", Some(3), Some(4)));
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
