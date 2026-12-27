//! `nyx setup`: installs the status segment scripts and turns them on in
//! Claude Code and Codex, replacing the manual steps in the README, and adds the
//! hooks that tell NyX what an agent does (`hooks`, and `docs/agents.md`).
//!
//! Every change is planned first, as a list of file operations, and only
//! then carried out, so `--dry-run` shows exactly what a real run would do.
//! A file that is changed or removed is first copied next to itself as
//! `<name>.nyx-backup-<UTC time>` (never over an earlier backup); new
//! contents are written to a sibling file and renamed over the old one, and
//! only if the file still holds what setup read. A symlinked file is edited
//! where the link points; a link to nothing, a read-only file or a directory
//! where a file belongs is reported and left alone. Running setup again
//! changes nothing, and `--remove` takes away only what setup adds and puts
//! back a status line that `--force` replaced.
//!
//! All paths come in through `Env`, so tests run against temp directories.

mod hooks;

use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

pub const HELP: &str = "\
Set up NyX's status bar integrations

Usage:
  nyx setup [TARGET...] [OPTIONS]

Targets (default: scripts claude codex):
  scripts   install the status segment scripts in ~/.config/nyx/scripts
  claude    use them as the Claude Code status line, and add the hooks that tell
            NyX what the agent does (~/.claude/settings.json)
  codex     the same for Codex, as hooks (~/.codex/config.toml); Codex runs
            them only once you trusted them with /hooks
  zsh       mark commands with OSC 133 in ~/.zshrc (exit code and duration)
  path      link `nyx` into ~/.local/bin so it can be run from a shell

Claude Code and Codex are only configured when their directory exists.
`--remove` with no targets removes everything setup can add.

Options:
  --dry-run       show what would change, change nothing
  --remove        undo: remove what setup added
  --force         replace a status line or `nyx` link that is not NyX's
  --bin-dir DIR   where `path` puts the link (default ~/.local/bin)
  -h, --help      show this help
";

/// The scripts, built in so a copied NyX.app is enough. `scripts/` is the
/// source.
pub const SCRIPTS: [(&str, &str); 3] = [
    ("nyx-segment.sh", include_str!("../scripts/nyx-segment.sh")),
    ("statusline-nyx.sh", include_str!("../scripts/statusline-nyx.sh")),
    ("codex-nyx-hook.sh", include_str!("../scripts/codex-nyx-hook.sh")),
];

const STATUS_LINE: &str = "statusline-nyx.sh";
const SEGMENT: &str = "nyx-segment.sh";
const CODEX_HOOK: &str = "codex-nyx-hook.sh";
const CODEX_EVENTS: [&str; 3] = ["SessionStart", "Stop", "SessionEnd"];

const ZSH_BEGIN: &str = "# >>> nyx shell integration >>>";
const ZSH_END: &str = "# <<< nyx shell integration <<<";
const ZSH_BODY: &str = r#"if [[ $TERM_PROGRAM == nyx ]]; then
  _nyx_preexec() { printf '\e]133;C\a' }
  _nyx_precmd() { printf '\e]133;D;%s\a\e]133;A\a' "$?" }
  preexec_functions+=(_nyx_preexec)
  precmd_functions=(_nyx_precmd $precmd_functions)
fi
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Scripts,
    Claude,
    Codex,
    Zsh,
    Path,
}

const ALL: [Target; 5] = [Target::Scripts, Target::Claude, Target::Codex, Target::Zsh, Target::Path];

impl Target {
    fn name(self) -> &'static str {
        match self {
            Target::Scripts => "scripts",
            Target::Claude => "claude",
            Target::Codex => "codex",
            Target::Zsh => "zsh",
            Target::Path => "path",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args {
    /// As given; empty means the defaults.
    pub targets: Vec<Target>,
    pub dry_run: bool,
    pub remove: bool,
    pub force: bool,
    pub bin_dir: Option<PathBuf>,
    pub help: bool,
}

impl Args {
    /// The targets to work on, in a fixed order. Installing Claude Code or
    /// Codex support also installs the scripts they run.
    fn chosen(&self) -> Vec<Target> {
        let wanted = |t: Target| {
            if self.targets.is_empty() {
                self.remove || matches!(t, Target::Scripts | Target::Claude | Target::Codex)
            } else {
                self.targets.contains(&t)
                    || (t == Target::Scripts
                        && !self.remove
                        && self.targets.iter().any(|t| matches!(t, Target::Claude | Target::Codex)))
            }
        };
        ALL.into_iter().filter(|&t| wanted(t)).collect()
    }
}

/// Parse the arguments after `setup`.
pub fn parse(args: &[&OsString]) -> Result<Args, String> {
    let mut out = Args::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let text = arg.to_str().ok_or("arguments must be text")?;
        match text {
            "--dry-run" | "-n" => out.dry_run = true,
            "--remove" => out.remove = true,
            "--force" | "-f" => out.force = true,
            "-h" | "--help" => out.help = true,
            "--bin-dir" => {
                let dir = iter.next().ok_or("--bin-dir needs a directory")?;
                out.bin_dir = Some(PathBuf::from(dir));
            }
            _ => {
                let target = ALL
                    .into_iter()
                    .find(|t| t.name() == text)
                    .ok_or_else(|| format!("unknown setup target or option {text} (see nyx setup --help)"))?;
                if !out.targets.contains(&target) {
                    out.targets.push(target);
                }
            }
        }
    }
    Ok(out)
}

/// Where everything goes.
#[derive(Clone, Debug)]
pub struct Env {
    pub home: PathBuf,
    /// Claude Code's directory (`CLAUDE_CONFIG_DIR`, else ~/.claude).
    pub claude: PathBuf,
    /// Codex's directory (`CODEX_HOME`, else ~/.codex).
    pub codex: PathBuf,
    pub scripts: PathBuf,
    pub zshrc: PathBuf,
    pub bin_dir: PathBuf,
    /// What setup must remember between runs: status lines it replaced.
    pub state: PathBuf,
    /// The binary `path` links to.
    pub exe: Option<PathBuf>,
    /// `PATH`, to find jq and to tell whether `bin_dir` is on it.
    pub path: Option<OsString>,
    /// Suffix of backup names.
    pub stamp: String,
}

impl Env {
    /// Locations under `home`, as the tools use them by default.
    pub fn under(home: &Path) -> Self {
        Self {
            home: home.to_path_buf(),
            claude: home.join(".claude"),
            codex: home.join(".codex"),
            scripts: home.join(".config/nyx/scripts"),
            zshrc: home.join(".zshrc"),
            bin_dir: home.join(".local/bin"),
            state: home.join(".config/nyx/setup-state.json"),
            exe: None,
            path: None,
            stamp: stamp(std::time::SystemTime::now()),
        }
    }

    /// This user's locations, honouring the tools' own variables.
    pub fn current(args: &Args) -> Result<Self, String> {
        let home = dirs::home_dir().ok_or("no home directory")?;
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let mut env = Self::under(&home);
        if let Some(dir) = var("CLAUDE_CONFIG_DIR") {
            env.claude = dir;
        }
        if let Some(dir) = var("CODEX_HOME") {
            env.codex = dir;
        }
        if let Some(dir) = var("ZDOTDIR") {
            env.zshrc = dir.join(".zshrc");
        }
        if let Some(dir) = &args.bin_dir {
            env.bin_dir = std::path::absolute(dir).map_err(|e| e.to_string())?;
        }
        env.exe = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
        env.path = std::env::var_os("PATH");
        Ok(env)
    }

    fn script(&self, name: &str) -> PathBuf {
        self.scripts.join(name)
    }

    /// `path` with the home directory shown as `~`.
    fn show(&self, path: &Path) -> String {
        match path.strip_prefix(&self.home) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        }
    }

    /// Whether `command` runs `path`: written out (quoted as `shell_word`
    /// quotes it, or bare as older versions wrote it), or with `~` or
    /// `$HOME`.
    fn runs(&self, command: &str, path: &Path) -> bool {
        let command = command.trim();
        let full = path.display().to_string();
        if command == shell_word(path) {
            return true;
        }
        let short = path
            .strip_prefix(&self.home)
            .map(|rest| rest.display().to_string())
            .ok();
        command == full
            || short.is_some_and(|rest| {
                [format!("~/{rest}"), format!("$HOME/{rest}"), format!("${{HOME}}/{rest}")]
                    .iter()
                    .any(|form| form == command || format!("\"{form}\"") == command)
            })
    }

    fn on_path(&self, dir: &Path) -> bool {
        self.path
            .as_ref()
            .is_some_and(|p| std::env::split_paths(p).any(|d| d == dir))
    }

    fn find_program(&self, name: &str) -> bool {
        self.path.as_ref().is_some_and(|p| {
            std::env::split_paths(p).any(|d| {
                std::fs::metadata(d.join(name)).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            })
        })
    }
}

/// `YYYYMMDD-HHMMSS` in UTC.
pub fn stamp(time: std::time::SystemTime) -> String {
    let secs = time.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

/// One change to the file system.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Write `bytes` to the file, if it still holds `before` (`None`: if it
    /// still does not exist).
    Write { path: PathBuf, bytes: Vec<u8>, mode: Option<u32>, before: Option<Vec<u8>> },
    /// Remove a file, first copying it aside if `backup`.
    Remove { path: PathBuf, backup: bool },
    /// Remove the directory if it is empty.
    RemoveDir(PathBuf),
    Link { path: PathBuf, target: PathBuf },
}

/// What setup does for one target: a line for the summary and the changes.
#[derive(Debug, Default)]
pub struct Step {
    pub target: &'static str,
    pub note: String,
    pub ops: Vec<Op>,
    /// Something is wrong (a file setup cannot read or edit).
    pub failed: bool,
}

impl Step {
    fn new(target: Target, note: impl Into<String>) -> Self {
        Self {
            target: target.name(),
            note: note.into(),
            ..Self::default()
        }
    }

    fn failed(target: Target, note: impl Into<String>) -> Self {
        Self {
            failed: true,
            ..Self::new(target, note)
        }
    }
}

/// The steps for `args`, without changing anything.
pub fn plan(args: &Args, env: &Env) -> Vec<Step> {
    args.chosen()
        .into_iter()
        .map(|target| match (target, args.remove) {
            (Target::Scripts, false) => install_scripts(env),
            (Target::Scripts, true) => remove_scripts(env),
            (Target::Claude, _) => claude(env, args),
            (Target::Codex, _) => codex(env, args),
            (Target::Zsh, _) => zsh(env, args),
            (Target::Path, _) => link(env, args),
        })
        .collect()
}

/// Run `nyx setup`, writing the summary to `out`. Returns the exit status.
pub fn run(args: &Args, env: &Env, out: &mut impl io::Write) -> i32 {
    if args.help {
        let _ = write!(out, "{HELP}");
        return 0;
    }
    let steps = plan(args, env);
    let mut failed = false;
    let mut report = String::new();
    if args.dry_run {
        report.push_str("Dry run: nothing is changed.\n");
    }
    for step in &steps {
        let mut note = step.note.clone();
        failed |= step.failed;
        // A step's ops depend on the ones before them (the Claude step
        // records the user's status line before replacing it), so after one
        // fails the rest are not carried out.
        let mut stopped = false;
        for op in &step.ops {
            let _ = write!(note, "\n  {}", describe(op, env));
            if args.dry_run {
                continue;
            }
            if stopped {
                note.push_str(" (skipped: an earlier change failed)");
                continue;
            }
            match apply(op, &env.stamp) {
                Ok(Some(backup)) => {
                    let _ = write!(note, " (backup: {})", env.show(&backup));
                }
                Ok(None) => {}
                Err(err) => {
                    failed = true;
                    stopped = true;
                    let _ = write!(note, " FAILED: {err}");
                }
            }
        }
        let _ = writeln!(report, "{:<8} {}", step.target, note.trim_end());
    }
    let needs_jq = !args.remove
        && args
            .chosen()
            .iter()
            .any(|t| matches!(t, Target::Scripts | Target::Claude | Target::Codex));
    if needs_jq && !env.find_program("jq") {
        report.push_str("warning: jq is not on PATH; the scripts need it (brew install jq)\n");
    }
    let _ = write!(out, "{report}");
    i32::from(failed)
}

fn describe(op: &Op, env: &Env) -> String {
    match op {
        Op::Write { path, .. } if path.exists() => format!("update {}", env.show(path)),
        Op::Write { path, .. } => format!("create {}", env.show(path)),
        Op::Remove { path, .. } => format!("remove {}", env.show(path)),
        Op::RemoveDir(path) => format!("remove {} if empty", env.show(path)),
        Op::Link { path, target } => format!("link {} -> {}", env.show(path), target.display()),
    }
}

/// Carry out `op`. Returns the backup made, if any. A failure leaves the
/// file as it was.
pub fn apply(op: &Op, stamp: &str) -> io::Result<Option<PathBuf>> {
    match op {
        Op::Write { path, bytes, mode, before } => {
            // Write where a symlink points, keeping the link.
            let path = resolve(path)?;
            writable(&path)?;
            let dir = path.parent().ok_or_else(|| io::Error::other("no parent directory"))?;
            std::fs::create_dir_all(dir)?;
            let current = match std::fs::read(&path) {
                Ok(bytes) => Some(bytes),
                Err(err) if err.kind() == io::ErrorKind::NotFound => None,
                Err(err) => return Err(err),
            };
            if current != *before {
                return Err(io::Error::other("changed while setup was running; left alone"));
            }
            let perms = match (mode, std::fs::metadata(&path)) {
                (Some(mode), _) => Some(std::fs::Permissions::from_mode(*mode)),
                (None, Ok(meta)) => Some(meta.permissions()),
                (None, Err(_)) => None,
            };
            let tmp = temp_file(&path, bytes, perms)?;
            let backup = backup(&path, stamp).inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })?;
            std::fs::rename(&tmp, &path).inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })?;
            Ok(backup)
        }
        Op::Remove { path, backup: keep } => {
            match std::fs::symlink_metadata(path) {
                Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(err) => return Err(err),
                Ok(meta) if meta.is_dir() => return Err(io::Error::other("is a directory; left alone")),
                Ok(_) => {}
            }
            let backup = if *keep { backup(path, stamp)? } else { None };
            match std::fs::remove_file(path) {
                Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
                _ => Ok(backup),
            }
        }
        Op::RemoveDir(path) => {
            let _ = std::fs::remove_dir(path);
            Ok(None)
        }
        Op::Link { path, target } => {
            if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
                return Err(io::Error::other("is a directory; left alone"));
            }
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = unique_sibling(path, |tmp| std::os::unix::fs::symlink(target, tmp))?;
            let backup = backup(path, stamp).inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })?;
            std::fs::rename(&tmp, path).inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })?;
            Ok(backup)
        }
    }
}

/// The file `path` names: itself, or where a symlink leads. A link that
/// leads nowhere is an error, so that no file is put in its place.
fn resolve(path: &Path) -> io::Result<PathBuf> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_symlink() => path.canonicalize().map_err(|_| {
            let to = std::fs::read_link(path).map_or_else(|_| "?".into(), |t| t.display().to_string());
            io::Error::other(format!("is a symlink to {to}, which does not exist; left alone"))
        }),
        _ => Ok(path.to_path_buf()),
    }
}

/// Whether setup may replace the file at `path` (already resolved): it is
/// missing, or a regular file that is not read-only.
fn writable(path: &Path) -> io::Result<()> {
    match std::fs::metadata(path) {
        Ok(meta) if !meta.is_file() => Err(io::Error::other("is not a regular file; left alone")),
        Ok(meta) if meta.permissions().readonly() => Err(io::Error::other("is read-only; left alone")),
        _ => Ok(()),
    }
}

/// `path` with `suffix` added to its name.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or(OsStr::new("file")).to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Makes a new file next to `path` with `create`, under a name no other
/// file (or concurrent run of setup) has, and returns that name.
fn unique_sibling(path: &Path, create: impl Fn(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    loop {
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let tmp = sibling(path, &format!(".nyx-tmp-{}-{n}", std::process::id()));
        match create(&tmp) {
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
            Ok(()) => return Ok(tmp),
        }
    }
}

/// A new file next to `path` holding `bytes`.
fn temp_file(path: &Path, bytes: &[u8], perms: Option<std::fs::Permissions>) -> io::Result<PathBuf> {
    use std::io::Write as _;
    let tmp = unique_sibling(path, |tmp| std::fs::OpenOptions::new().write(true).create_new(true).open(tmp).map(drop))?;
    let written = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if let Some(perms) = perms {
            std::fs::set_permissions(&tmp, perms)?;
        }
        Ok(())
    })();
    match written {
        Ok(()) => Ok(tmp),
        Err(err) => {
            let _ = std::fs::remove_file(&tmp);
            Err(err)
        }
    }
}

/// Copy a regular file at `path` aside before it changes, under a name not
/// taken yet: `<name>.nyx-backup-<stamp>`, else with `-2`, `-3`, ...
/// Symlinks and missing files need none.
fn backup(path: &Path, stamp: &str) -> io::Result<Option<PathBuf>> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => meta,
        _ => return Ok(None),
    };
    let mut from = std::fs::File::open(path)?;
    for n in 1.. {
        let suffix = if n == 1 { format!(".nyx-backup-{stamp}") } else { format!(".nyx-backup-{stamp}-{n}") };
        let to = sibling(path, &suffix);
        let mut file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        };
        let copied = io::copy(&mut from, &mut file).and_then(|_| file.sync_all());
        if let Err(err) = copied {
            let _ = std::fs::remove_file(&to);
            return Err(err);
        }
        let _ = std::fs::set_permissions(&to, meta.permissions());
        return Ok(Some(to));
    }
    unreachable!()
}

/// The text of the file at `path`, `None` if there is none. A symlink to
/// nothing is an error: writing there would replace the link.
fn read(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => resolve(path).map(|_| None),
        Err(err) => Err(err),
    }
}

fn install_scripts(env: &Env) -> Step {
    let (mut added, mut updated) = (0, 0);
    let mut ops = Vec::new();
    for (name, text) in SCRIPTS {
        let path = env.script(name);
        let current = std::fs::read(&path).ok();
        let executable = std::fs::metadata(&path).is_ok_and(|m| m.permissions().mode() & 0o111 == 0o111);
        if current.as_deref() == Some(text.as_bytes()) && executable {
            continue;
        }
        if current.is_some() {
            updated += 1;
        } else {
            added += 1;
        }
        ops.push(Op::Write {
            path,
            bytes: text.as_bytes().to_vec(),
            mode: Some(0o755),
            before: current,
        });
    }
    let dir = env.show(&env.scripts);
    let note = match (added, updated) {
        (0, 0) => format!("up to date in {dir}"),
        (n, 0) => format!("install {n} in {dir}"),
        (0, n) => format!("update {n} in {dir}"),
        (a, u) => format!("install {a} and update {u} in {dir}"),
    };
    Step {
        ops,
        ..Step::new(Target::Scripts, note)
    }
}

fn remove_scripts(env: &Env) -> Step {
    let mut ops: Vec<Op> = SCRIPTS
        .iter()
        .map(|(name, text)| (env.script(name), text))
        .filter(|(p, _)| p.symlink_metadata().is_ok())
        // A script changed since setup wrote it is kept aside.
        .map(|(path, text)| Op::Remove {
            backup: std::fs::read(&path).ok().as_deref() != Some(text.as_bytes()),
            path,
        })
        .collect();
    if ops.is_empty() {
        return Step::new(Target::Scripts, "not installed");
    }
    ops.push(Op::RemoveDir(env.scripts.clone()));
    Step {
        ops,
        ..Step::new(Target::Scripts, format!("remove from {}", env.show(&env.scripts)))
    }
}

/// The result of editing a config file's text.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Nothing to do, and why.
    Unchanged(String),
    /// New text, and what changed.
    Changed(String, String),
    /// Refused, and why.
    Refused(String),
}

/// The step for an edit of the file at `path`, whose text was `before`.
fn step_for(target: Target, path: &Path, env: &Env, before: Option<&str>, edit: Result<Edit, String>) -> Step {
    let shown = env.show(path);
    match edit {
        Ok(Edit::Unchanged(why)) => Step::new(target, why),
        Ok(Edit::Refused(why)) => Step::new(target, why),
        Ok(Edit::Changed(text, what)) => {
            if let Err(err) = resolve(path).and_then(|p| writable(&p)) {
                return Step::failed(target, format!("{shown} {err}"));
            }
            Step {
                ops: vec![Op::Write {
                    path: path.to_path_buf(),
                    bytes: text.into_bytes(),
                    mode: None,
                    before: before.map(|t| t.as_bytes().to_vec()),
                }],
                ..Step::new(target, format!("{what} in {shown}"))
            }
        }
        Err(err) => Step::failed(target, format!("{shown}: {err}; left alone")),
    }
}

/// Setup's own state (`Env::state`), as text and as an object.
fn read_state(env: &Env) -> Result<(Option<String>, serde_json::Map<String, serde_json::Value>), String> {
    let text = read(&env.state).map_err(|e| format!("{}: {e}", env.show(&env.state)))?;
    let map = parse_settings(text.as_deref()).map_err(|e| format!("{}: {e}", env.show(&env.state)))?;
    Ok((text, map))
}

/// The op that stores `map` as setup's state, removing the file when empty.
fn state_op(env: &Env, before: Option<String>, map: serde_json::Map<String, serde_json::Value>) -> Result<Op, String> {
    if map.is_empty() {
        return Ok(Op::Remove { path: env.state.clone(), backup: false });
    }
    Ok(Op::Write {
        path: env.state.clone(),
        bytes: settings_text(map)?.into_bytes(),
        mode: None,
        before: before.map(String::into_bytes),
    })
}

/// Key of `Env::state` under which a replaced status line is kept.
const REPLACED: &str = "replaced_claude_status_lines";

/// What NyX puts in Claude Code's settings, and how to recognise it.
pub struct ClaudeSetup<'a> {
    /// The status line command.
    pub status: &'a str,
    /// The SessionEnd hook command, which clears the segment.
    pub end: &'a str,
    pub ours_status: &'a dyn Fn(&str) -> bool,
    pub ours_end: &'a dyn Fn(&str) -> bool,
}

/// Whether `command`, which runs NyX's script, is the script's full path
/// written without the quotes `wanted` (from `shell_word`) has.
fn unquoted(command: &str, wanted: &str) -> bool {
    let command = command.trim();
    command.starts_with('/') && command != wanted
}

/// `path` as a word of a shell command.
pub(crate) fn shell_word(path: &Path) -> String {
    let text = path.display().to_string();
    if text.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-+@%=:,".contains(&b)) {
        text
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

fn claude(env: &Env, args: &Args) -> Step {
    if !env.claude.is_dir() {
        return Step::new(Target::Claude, format!("skipped: Claude Code not found ({} missing)", env.show(&env.claude)));
    }
    let path = env.claude.join("settings.json");
    let text = match read(&path) {
        Ok(text) => text,
        Err(err) => return Step::failed(Target::Claude, format!("{}: {err}", env.show(&path))),
    };
    let (state_text, mut state) = match read_state(env) {
        Ok(state) => state,
        Err(err) => return Step::failed(Target::Claude, format!("{err}; left alone")),
    };
    let status = env.script(STATUS_LINE);
    let segment = env.script(SEGMENT);
    let end = format!("{} claude \"\"", shell_word(&segment));
    let ours_status = |c: &str| env.runs(c, &status);
    let ours_end = |c: &str| {
        let c = c.trim();
        ["claude \"\"", "claude ''", "claude"]
            .iter()
            .find_map(|tail| c.strip_suffix(tail))
            .is_some_and(|rest| env.runs(rest, &segment) || env.runs(rest.trim_end().trim_matches('\''), &segment))
    };
    let nyx = ClaudeSetup {
        status: &shell_word(&status),
        end: &end,
        ours_status: &ours_status,
        ours_end: &ours_end,
    };
    let key = path.display().to_string();
    let replaced = state.get(REPLACED).and_then(|r| r.get(&key)).cloned();
    if args.remove {
        let edit = claude_remove(text.as_deref(), &nyx, replaced.as_ref());
        let restored = matches!(&edit, Ok(Edit::Changed(..))) && replaced.is_some();
        let edit = hooks::both(text.as_deref(), edit, nyx_agents::setup::claude_remove);
        let mut step = step_for(Target::Claude, &path, env, text.as_deref(), edit);
        // Forget the replaced status line once it is back (or when it can
        // no longer be put back because NyX's is gone).
        let gone = restored || !step.failed && claude_status(text.as_deref()).is_none_or(|c| !ours_status(&c));
        if replaced.is_some() && gone && !step.failed {
            if let Some(serde_json::Value::Object(r)) = state.get_mut(REPLACED) {
                r.shift_remove(&key);
                if r.is_empty() {
                    state.shift_remove(REPLACED);
                }
            }
            match state_op(env, state_text, state) {
                Ok(op) => step.ops.push(op),
                Err(err) => return Step::failed(Target::Claude, err),
            }
        }
        return step;
    }
    let edit = claude_install(text.as_deref(), &nyx, args.force);
    let status = edit.as_ref().map(|(e, _)| e.clone()).map_err(Clone::clone);
    let mut step = step_for(Target::Claude, &path, env, text.as_deref(), hooks::both(text.as_deref(), status, nyx_agents::setup::claude_install));
    if let Ok((Edit::Changed(..), Some(old))) = edit
        && !step.failed
    {
        // Remember the user's status line first, so that `--remove` can put
        // it back: if writing settings.json then fails, nothing is lost.
        let r = state.entry(REPLACED).or_insert_with(|| serde_json::Value::Object(Default::default()));
        if let serde_json::Value::Object(r) = r {
            r.insert(key, old);
        }
        match state_op(env, state_text, state) {
            Ok(op) => step.ops.insert(0, op),
            Err(err) => return Step::failed(Target::Claude, err),
        }
    }
    step
}

/// The command of the status line in settings `text`, if any.
fn claude_status(text: Option<&str>) -> Option<String> {
    let map = parse_settings(text).ok()?;
    Some(map.get("statusLine")?.get("command")?.as_str()?.to_string())
}

fn parse_settings(text: Option<&str>) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    match text.map(str::trim) {
        None | Some("") => Ok(serde_json::Map::new()),
        Some(text) => match serde_json::from_str(text) {
            Ok(serde_json::Value::Object(map)) => Ok(map),
            Ok(_) => Err("not a JSON object".into()),
            Err(err) => Err(format!("not valid JSON ({err})")),
        },
    }
}

fn settings_text(map: serde_json::Map<String, serde_json::Value>) -> Result<String, String> {
    serde_json::to_string_pretty(&serde_json::Value::Object(map))
        .map(|text| text + "\n")
        .map_err(|e| e.to_string())
}

/// Whether the SessionEnd hooks in `map` include one that `ours` accepts.
/// `Err` when `hooks.SessionEnd` is not shaped as Claude Code documents it.
fn has_end_hook(map: &serde_json::Map<String, serde_json::Value>, ours: &dyn Fn(&str) -> bool) -> Result<bool, String> {
    let Some(hooks) = map.get("hooks") else {
        return Ok(false);
    };
    let hooks = hooks.as_object().ok_or("`hooks` is not an object")?;
    let Some(groups) = hooks.get("SessionEnd") else {
        return Ok(false);
    };
    let groups = groups.as_array().ok_or("`hooks.SessionEnd` is not an array")?;
    Ok(groups.iter().any(|g| {
        g.get("hooks")
            .and_then(|h| h.as_array())
            .is_some_and(|h| h.iter().any(|h| h.get("command").and_then(|c| c.as_str()).is_some_and(ours)))
    }))
}

/// Set `statusLine` to run NyX's script and add a SessionEnd hook that
/// clears the segment, keeping every other key and hook. Also returns the
/// status line that was replaced (with `force`), for `--remove` to restore.
pub fn claude_install(text: Option<&str>, nyx: &ClaudeSetup, force: bool) -> Result<(Edit, Option<serde_json::Value>), String> {
    let mut map = parse_settings(text)?;
    let current = map.get("statusLine").cloned();
    let current_command = current.as_ref().and_then(|s| s.get("command")).and_then(|c| c.as_str());
    let status_ours = current_command.is_some_and(nyx.ours_status);
    // NyX's status line as older versions wrote it: the full path without
    // quotes, which does not run when the path has a space.
    let stale = status_ours && current_command.is_some_and(|c| unquoted(c, nyx.status));
    if current.is_some() && !status_ours && !force {
        let what = current_command.map_or_else(|| "another status line".to_string(), |c| format!("status line {c:?}"));
        return Ok((
            Edit::Refused(format!("skipped: settings.json already has {what}; use --force to replace it")),
            None,
        ));
    }
    let end_ours = match has_end_hook(&map, nyx.ours_end) {
        Ok(found) => found,
        Err(err) => return Ok((Edit::Refused(format!("skipped: {err}; add the hooks by hand")), None)),
    };
    if status_ours && !stale && end_ours {
        return Ok((Edit::Unchanged("already set up".into()), None));
    }
    let mut what = Vec::new();
    let mut replaced = None;
    if stale && let Some(serde_json::Value::Object(line)) = map.get_mut("statusLine") {
        what.push("quote the statusLine path");
        line.insert("command".into(), nyx.status.into());
    }
    if !status_ours {
        what.push(if current.is_some() { "replace statusLine" } else { "set statusLine" });
        replaced = current;
        map.insert(
            "statusLine".into(),
            serde_json::json!({ "type": "command", "command": nyx.status }),
        );
    }
    if !end_ours {
        what.push("add SessionEnd hook");
        let hooks = map.entry("hooks").or_insert_with(|| serde_json::json!({}));
        let groups = hooks
            .as_object_mut()
            .expect("checked above")
            .entry("SessionEnd")
            .or_insert_with(|| serde_json::json!([]));
        groups
            .as_array_mut()
            .expect("checked above")
            .push(serde_json::json!({ "hooks": [{ "type": "command", "command": nyx.end }] }));
    }
    Ok((Edit::Changed(settings_text(map)?, what.join(", ")), replaced))
}

/// Remove NyX's status line, putting back `replaced` (the one `--force`
/// replaced) if there is one, and NyX's SessionEnd hook.
pub fn claude_remove(text: Option<&str>, nyx: &ClaudeSetup, replaced: Option<&serde_json::Value>) -> Result<Edit, String> {
    if text.is_none() {
        return Ok(Edit::Unchanged("not set up".into()));
    }
    let mut map = parse_settings(text)?;
    let mut what = Vec::new();
    let status = map.get("statusLine").map(|s| s.get("command").and_then(|c| c.as_str()).is_some_and(nyx.ours_status));
    match (status, replaced) {
        (Some(true), Some(old)) => {
            map.insert("statusLine".into(), old.clone());
            what.push("restore the previous statusLine");
        }
        (Some(true), None) => {
            map.shift_remove("statusLine");
            what.push("remove statusLine");
        }
        _ => {}
    }
    if let Some(serde_json::Value::Object(hooks)) = map.get_mut("hooks") {
        if let Some(serde_json::Value::Array(groups)) = hooks.get_mut("SessionEnd") {
            let before = groups.clone();
            for group in groups.iter_mut() {
                if let Some(serde_json::Value::Array(list)) = group.get_mut("hooks") {
                    list.retain(|h| !h.get("command").and_then(|c| c.as_str()).is_some_and(nyx.ours_end));
                }
            }
            // Drop groups that held only NyX's hook.
            let emptied = |g: &serde_json::Value| g.get("hooks").and_then(|h| h.as_array()).is_some_and(|h| h.is_empty());
            let mut index = 0;
            groups.retain(|g| {
                index += 1;
                !(emptied(g) && !emptied(&before[index - 1]))
            });
            if *groups != before {
                what.push("remove SessionEnd hook");
            }
            if groups.is_empty() {
                hooks.shift_remove("SessionEnd");
            }
        }
        if hooks.is_empty() && what.contains(&"remove SessionEnd hook") {
            map.shift_remove("hooks");
        }
    }
    if what.is_empty() {
        let why = if status == Some(false) { "statusLine is not NyX's; left alone" } else { "not set up" };
        return Ok(Edit::Unchanged(why.into()));
    }
    Ok(Edit::Changed(settings_text(map)?, what.join(", ")))
}

fn codex(env: &Env, args: &Args) -> Step {
    if !env.codex.is_dir() {
        return Step::new(Target::Codex, format!("skipped: Codex not found ({} missing)", env.show(&env.codex)));
    }
    let path = env.codex.join("config.toml");
    let text = match read(&path) {
        Ok(text) => text,
        Err(err) => return Step::failed(Target::Codex, format!("{}: {err}", env.show(&path))),
    };
    let command = env.script(CODEX_HOOK);
    let ours = |c: &str| env.runs(c, &command);
    let current = text.as_deref().unwrap_or_default();
    let status = |text: &str| if args.remove { codex_remove(text, ours) } else { codex_install(text, &shell_word(&command), ours) };
    let edit = hooks::codex(current, status, args.remove);
    let mut step = step_for(Target::Codex, &path, env, text.as_deref(), edit);
    if !args.remove && !step.ops.is_empty() {
        step.note.push_str(" (Codex runs none of them until you allow it: start codex, type /hooks and trust them)");
    }
    step
}

/// Commands of the hooks in one `[[hooks.<Event>]]` entry.
fn hook_commands(entry: &Table) -> Vec<String> {
    let command = |t: &dyn toml_edit::TableLike| t.get("command").and_then(|c| c.as_str()).map(str::to_string);
    match entry.get("hooks") {
        Some(Item::ArrayOfTables(hooks)) => hooks.iter().filter_map(|h| command(h)).collect(),
        Some(Item::Value(toml_edit::Value::Array(hooks))) => hooks
            .iter()
            .filter_map(|h| h.as_inline_table().and_then(|t| command(t)))
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_toml(text: &str) -> Result<DocumentMut, String> {
    text.parse::<DocumentMut>().map_err(|e| format!("not valid TOML ({})", e.to_string().trim()))
}

/// Add a command hook running `command` for each of the events, unless one
/// is there. Comments, order and other hooks stay as they are.
pub fn codex_install(text: &str, command: &str, ours: impl Fn(&str) -> bool) -> Result<Edit, String> {
    let mut doc = parse_toml(text)?;
    let hooks = doc.entry("hooks").or_insert_with(|| {
        let mut table = Table::new();
        table.set_implicit(true);
        Item::Table(table)
    });
    let Some(hooks) = hooks.as_table_mut() else {
        return Ok(Edit::Refused("skipped: `hooks` is not a plain table; add the hooks by hand".into()));
    };
    let (mut added, mut quoted) = (Vec::new(), Vec::new());
    for event in CODEX_EVENTS {
        let entries = hooks.entry(event).or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()));
        let Some(entries) = entries.as_array_of_tables_mut() else {
            return Ok(Edit::Refused(format!(
                "skipped: hooks.{event} is not written as [[hooks.{event}]]; add the hooks by hand"
            )));
        };
        if entries.iter().any(|e| hook_commands(e).iter().any(|c| ours(c))) {
            // Quote a path that older versions wrote bare.
            let mut changed = false;
            for entry in entries.iter_mut() {
                if let Some(Item::ArrayOfTables(inner)) = entry.get_mut("hooks") {
                    for hook in inner.iter_mut() {
                        let old = hook.get("command").and_then(|c| c.as_str()).filter(|c| ours(c) && unquoted(c, command));
                        if old.is_some() {
                            hook["command"] = value(command);
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                quoted.push(event);
            }
            continue;
        }
        let mut hook = Table::new();
        hook.decor_mut().set_prefix("");
        hook["type"] = value("command");
        hook["command"] = value(command);
        let mut inner = ArrayOfTables::new();
        inner.push(hook);
        let mut entry = Table::new();
        entry.insert("hooks", Item::ArrayOfTables(inner));
        // A blank line before it, as people write them.
        entry.decor_mut().set_prefix("\n");
        entries.push(entry);
        added.push(event);
    }
    if added.is_empty() && quoted.is_empty() {
        return Ok(Edit::Unchanged("already set up".into()));
    }
    let out = doc.to_string();
    let out = out.strip_prefix('\n').map(str::to_string).unwrap_or(out);
    let mut what = Vec::new();
    if !added.is_empty() {
        what.push(format!("add {} hooks", added.join(", ")));
    }
    if !quoted.is_empty() {
        what.push(format!("quote the path in {} hooks", quoted.join(", ")));
    }
    Ok(Edit::Changed(out, what.join(", ")))
}

/// Remove the hooks that run NyX's command, and entries and tables left
/// empty by that.
pub fn codex_remove(text: &str, ours: impl Fn(&str) -> bool) -> Result<Edit, String> {
    if text.is_empty() {
        return Ok(Edit::Unchanged("not set up".into()));
    }
    let mut doc = parse_toml(text)?;
    let Some(hooks) = doc.get_mut("hooks").and_then(Item::as_table_mut) else {
        return Ok(Edit::Unchanged("not set up".into()));
    };
    let mut removed = Vec::new();
    for event in CODEX_EVENTS {
        let Some(entries) = hooks.get_mut(event).and_then(Item::as_array_of_tables_mut) else {
            continue;
        };
        let before = entries.len();
        for entry in entries.iter_mut() {
            if let Some(Item::ArrayOfTables(inner)) = entry.get_mut("hooks") {
                inner.retain(|h| !h.get("command").and_then(|c| c.as_str()).is_some_and(&ours));
            }
        }
        // Drop entries that held only NyX's hook.
        entries.retain(|e| !(e.len() == 1 && e.get("hooks").and_then(Item::as_array_of_tables).is_some_and(|h| h.is_empty())));
        let emptied = entries.is_empty();
        if entries.len() != before || emptied {
            removed.push(event);
        }
        if emptied {
            hooks.remove(event);
        }
    }
    if hooks.is_empty() {
        doc.remove("hooks");
    }
    let out = doc.to_string();
    if out == text {
        return Ok(Edit::Unchanged("not set up".into()));
    }
    Ok(Edit::Changed(out, format!("remove {} hooks", removed.join(", "))))
}

fn zsh(env: &Env, args: &Args) -> Step {
    let path = &env.zshrc;
    let text = match read(path) {
        Ok(text) => text,
        Err(err) => return Step::failed(Target::Zsh, format!("{}: {err}", env.show(path))),
    };
    let current = text.as_deref().unwrap_or_default();
    let edit = if args.remove { zsh_remove(current) } else { zsh_install(current) };
    let mut step = step_for(Target::Zsh, path, env, text.as_deref(), Ok(edit));
    // Left empty: the file was setup's own, unless it is a symlink (into a
    // dotfiles repository, say): then the file it points to is emptied and
    // the link kept.
    let symlink = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink());
    if let [Op::Write { bytes, .. }] = step.ops.as_slice()
        && bytes.iter().all(u8::is_ascii_whitespace)
        && !symlink
    {
        step.ops = vec![Op::Remove { path: path.clone(), backup: true }];
    }
    step
}

fn zsh_block() -> String {
    format!("{ZSH_BEGIN}\n{ZSH_BODY}{ZSH_END}\n")
}

/// Append the OSC 133 block, unless it, or marks set up by hand, are there.
/// A block from an older NyX is brought up to date in place.
pub fn zsh_install(text: &str) -> Edit {
    if text.contains(ZSH_BEGIN) {
        if text.contains(&zsh_block()) {
            return Edit::Unchanged("already set up".into());
        }
        return match zsh_remove(text) {
            Edit::Changed(rest, _) => match zsh_install(&rest) {
                Edit::Changed(out, _) => Edit::Changed(out, "update OSC 133 marks".into()),
                other => other,
            },
            _ => Edit::Refused("skipped: the nyx block is damaged; remove it by hand".into()),
        };
    }
    if text.contains("133;C") {
        return Edit::Unchanged("skipped: the file already sends OSC 133 marks".into());
    }
    let mut out = text.to_string();
    if !out.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    out.push_str(&zsh_block());
    Edit::Changed(out, "add OSC 133 command marks".into())
}

/// Remove the block `zsh_install` added.
pub fn zsh_remove(text: &str) -> Edit {
    let (Some(start), Some(end)) = (text.find(ZSH_BEGIN), text.find(ZSH_END)) else {
        return Edit::Unchanged("not set up".into());
    };
    if end < start {
        return Edit::Refused("skipped: the nyx block is damaged; remove it by hand".into());
    }
    let mut end = end + ZSH_END.len();
    if text[end..].starts_with('\n') {
        end += 1;
    }
    let mut before = text[..start].to_string();
    // The blank line `zsh_install` put before the block.
    if before.ends_with("\n\n") {
        before.pop();
    }
    Edit::Changed(before + &text[end..], "remove OSC 133 command marks".into())
}

/// Whether `target` is a NyX binary that setup may have linked to.
fn is_nyx_binary(target: &Path, exe: Option<&Path>) -> bool {
    exe == Some(target) || crate::cli::bundle_of(target).is_some() && target.file_name() == Some(OsStr::new("nyx"))
}

fn link(env: &Env, args: &Args) -> Step {
    let path = env.bin_dir.join("nyx");
    let shown = env.show(&path);
    let current = std::fs::symlink_metadata(&path).ok();
    let points_to = std::fs::read_link(&path).ok();
    if args.remove {
        return match points_to {
            Some(target) if is_nyx_binary(&target, env.exe.as_deref()) => Step {
                ops: vec![Op::Remove { path, backup: false }],
                ..Step::new(Target::Path, format!("remove {shown}"))
            },
            _ if current.is_some() => Step::new(Target::Path, format!("{shown} is not NyX's link; left alone")),
            _ => Step::new(Target::Path, "not set up"),
        };
    }
    let Some(exe) = env.exe.clone() else {
        return Step::failed(Target::Path, "cannot tell where this nyx binary is");
    };
    let mut note = String::new();
    if crate::cli::bundle_of(&exe).is_none() {
        note.push_str(&format!(" (note: {} is not inside NyX.app)", exe.display()));
    }
    if !env.on_path(&env.bin_dir) {
        note.push_str(&format!(
            "\n  {} is not on PATH; add to ~/.zshrc: export PATH=\"{}:$PATH\"",
            env.show(&env.bin_dir),
            env.show(&env.bin_dir).replacen('~', "$HOME", 1)
        ));
    }
    if points_to.as_deref() == Some(exe.as_path()) {
        return Step::new(Target::Path, format!("already set up{note}"));
    }
    if current.is_some() && !args.force {
        return Step::new(Target::Path, format!("skipped: {shown} already exists; use --force to replace it{note}"));
    }
    Step {
        ops: vec![Op::Link { path, target: exe }],
        ..Step::new(Target::Path, format!("link nyx into {}{note}", env.show(&env.bin_dir)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(name: &str) -> (Scratch, Env) {
        let home = std::env::temp_dir().join(format!("nyx-setup-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let home = home.canonicalize().unwrap();
        let mut env = Env::under(&home);
        env.stamp = "20260101-000000".into();
        env.exe = Some(home.join("NyX.app/Contents/MacOS/nyx"));
        (Scratch(home), env)
    }

    fn args(list: &[&str]) -> Args {
        let list: Vec<OsString> = list.iter().map(OsString::from).collect();
        parse(&list.iter().collect::<Vec<_>>()).unwrap()
    }

    fn setup(env: &Env, list: &[&str]) -> (i32, String) {
        let mut out = Vec::new();
        let code = run(&args(list), env, &mut out);
        (code, String::from_utf8(out).unwrap())
    }

    fn ours(c: &str) -> bool {
        c == "/h/.config/nyx/scripts/statusline-nyx.sh"
    }

    const CMD: &str = "/h/.config/nyx/scripts/statusline-nyx.sh";
    const END: &str = "/h/.config/nyx/scripts/nyx-segment.sh claude \"\"";

    fn ours_end(c: &str) -> bool {
        c == END
    }

    fn nyx() -> ClaudeSetup<'static> {
        ClaudeSetup {
            status: CMD,
            end: END,
            ours_status: &ours,
            ours_end: &ours_end,
        }
    }

    /// Every file under `dir` with its contents, for before/after checks.
    fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    out.push((path.clone(), std::fs::read(&path).unwrap_or_default()));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn parses_targets_and_options() {
        let a = args(&["claude", "--dry-run", "codex", "--force", "claude"]);
        assert_eq!(a.targets, [Target::Claude, Target::Codex]);
        assert!(a.dry_run && a.force && !a.remove);
        assert_eq!(a.chosen(), [Target::Scripts, Target::Claude, Target::Codex]);
        assert_eq!(args(&[]).chosen(), [Target::Scripts, Target::Claude, Target::Codex]);
        assert_eq!(args(&["--remove"]).chosen(), ALL);
        assert_eq!(args(&["--remove", "claude"]).chosen(), [Target::Claude]);
        assert_eq!(args(&["zsh"]).chosen(), [Target::Zsh]);
        assert_eq!(args(&["--bin-dir", "/x"]).bin_dir, Some(PathBuf::from("/x")));
        let bad = |list: &[&str]| {
            let list: Vec<OsString> = list.iter().map(OsString::from).collect();
            parse(&list.iter().collect::<Vec<_>>()).is_err()
        };
        assert!(bad(&["fish"]));
        assert!(bad(&["--bin-dir"]));
    }

    #[test]
    fn backup_names_use_utc_time() {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_798_197_296);
        assert_eq!(stamp(t), "20261225-111456");
        assert_eq!(stamp(std::time::UNIX_EPOCH), "19700101-000000");
        assert_eq!(stamp(std::time::UNIX_EPOCH + std::time::Duration::from_secs(951_782_400)), "20000229-000000");
    }

    #[test]
    fn claude_settings_are_created_or_kept() {
        let Ok(Edit::Changed(text, _)) = claude_install(None, &nyx(), false).map(|(e, _)| e) else {
            panic!()
        };
        // The status line, and a SessionEnd hook that clears the segment.
        assert_eq!(
            text,
            "{\n  \"statusLine\": {\n    \"type\": \"command\",\n    \"command\": \"/h/.config/nyx/scripts/statusline-nyx.sh\"\n  },\n  \
             \"hooks\": {\n    \"SessionEnd\": [\n      {\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \
             \"command\": \"/h/.config/nyx/scripts/nyx-segment.sh claude \\\"\\\"\"\n          }\n        ]\n      }\n    ]\n  }\n}\n"
        );
        let existing = r#"{"model": "opus", "env": {"A": "1"}, "permissions": {"allow": ["Bash(ls)"]}}"#;
        let Ok(Edit::Changed(text, _)) = claude_install(Some(existing), &nyx(), false).map(|(e, _)| e) else {
            panic!()
        };
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["model"], "opus");
        assert_eq!(value["env"]["A"], "1");
        assert_eq!(value["permissions"]["allow"][0], "Bash(ls)");
        assert_eq!(value["statusLine"]["command"], CMD);
        // Key order is kept, the new key last.
        let keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["model", "env", "permissions", "statusLine", "hooks"]);
        // Again: nothing to do.
        assert_eq!(claude_install(Some(&text), &nyx(), false).map(|(e, _)| e), Ok(Edit::Unchanged("already set up".into())));
        assert!(claude_install(Some("{ not json"), &nyx(), false).map(|(e, _)| e).is_err());
        assert!(claude_install(Some("[1]"), &nyx(), false).map(|(e, _)| e).is_err());
    }

    #[test]
    fn claude_other_status_line_needs_force() {
        let other = r#"{"statusLine": {"type": "command", "command": "~/bin/mine.sh"}, "theme": "dark"}"#;
        let Ok(Edit::Refused(why)) = claude_install(Some(other), &nyx(), false).map(|(e, _)| e) else {
            panic!()
        };
        assert!(why.contains("~/bin/mine.sh") && why.contains("--force"), "{why}");
        let Ok(Edit::Changed(text, what)) = claude_install(Some(other), &nyx(), true).map(|(e, _)| e) else {
            panic!()
        };
        assert_eq!(what, "replace statusLine, add SessionEnd hook");
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["statusLine"]["command"], CMD);
        assert_eq!(value["theme"], "dark");
        // Removing leaves someone else's status line alone.
        assert!(matches!(claude_remove(Some(other), &nyx(), None), Ok(Edit::Unchanged(_))));
    }

    #[test]
    fn claude_removal() {
        let with = format!(r#"{{"model": "opus", "statusLine": {{"type": "command", "command": "{CMD}"}}, "z": 1}}"#);
        let Ok(Edit::Changed(text, _)) = claude_remove(Some(&with), &nyx(), None) else {
            panic!()
        };
        assert_eq!(text, "{\n  \"model\": \"opus\",\n  \"z\": 1\n}\n");
        assert!(matches!(claude_remove(Some(&text), &nyx(), None), Ok(Edit::Unchanged(_))));
        assert!(matches!(claude_remove(None, &nyx(), None), Ok(Edit::Unchanged(_))));
    }

    const HOOK: &str = "/h/.config/nyx/scripts/codex-nyx-hook.sh";

    fn hook(c: &str) -> bool {
        c == HOOK
    }

    const CODEX_CONFIG: &str = r#"# My Codex settings
model = "gpt-5" # inline comment

[features]
hooks = true

[[hooks.Stop]]
# someone else's hook
[[hooks.Stop.hooks]]
type = "command"
command = "notify-send done"

[mcp_servers.docs]
command = "docs-mcp"
"#;

    #[test]
    fn codex_hooks_are_added_once_and_keep_the_rest() {
        let Ok(Edit::Changed(text, what)) = codex_install(CODEX_CONFIG, HOOK, hook) else {
            panic!()
        };
        assert_eq!(what, "add SessionStart, Stop, SessionEnd hooks");
        // Everything that was there is still there, unchanged and in order.
        let mut rest = text.as_str();
        for line in CODEX_CONFIG.lines() {
            let at = rest.find(line).unwrap_or_else(|| panic!("lost {line:?} in\n{text}"));
            rest = &rest[at + line.len()..];
        }
        let doc: DocumentMut = text.parse().unwrap();
        for event in CODEX_EVENTS {
            let entries = doc["hooks"][event].as_array_of_tables().unwrap();
            let commands: Vec<String> = entries.iter().flat_map(hook_commands).collect();
            assert_eq!(commands.iter().filter(|c| *c == HOOK).count(), 1, "{event}");
        }
        assert_eq!(doc["hooks"]["Stop"].as_array_of_tables().unwrap().len(), 2);
        assert!(text.contains(&format!("\n\n[[hooks.SessionEnd]]\n[[hooks.SessionEnd.hooks]]\ntype = \"command\"\ncommand = \"{HOOK}\"\n")), "{text}");
        assert_eq!(codex_install(&text, HOOK, hook), Ok(Edit::Unchanged("already set up".into())));

        // And taken out again, leaving the file as it was.
        let Ok(Edit::Changed(removed, _)) = codex_remove(&text, hook) else {
            panic!()
        };
        assert_eq!(removed, CODEX_CONFIG);
        assert!(matches!(codex_remove(&removed, hook), Ok(Edit::Unchanged(_))));
    }

    #[test]
    fn codex_hooks_in_an_empty_file() {
        let Ok(Edit::Changed(text, _)) = codex_install("", HOOK, hook) else {
            panic!()
        };
        let one = |e: &str| format!("[[hooks.{e}]]\n[[hooks.{e}.hooks]]\ntype = \"command\"\ncommand = \"{HOOK}\"\n");
        assert_eq!(text, format!("{}\n{}\n{}", one("SessionStart"), one("Stop"), one("SessionEnd")));
        let Ok(Edit::Changed(removed, _)) = codex_remove(&text, hook) else {
            panic!()
        };
        assert_eq!(removed.trim(), "");
    }

    #[test]
    fn codex_hand_written_setup_is_recognised() {
        // As the README told people to write it, with `~`.
        let text = ["SessionStart", "Stop", "SessionEnd"]
            .map(|e| format!("[[hooks.{e}]]\n[[hooks.{e}.hooks]]\ntype = \"command\"\ncommand = \"~/.config/nyx/scripts/codex-nyx-hook.sh\"\n"))
            .join("\n");
        let (_s, env) = scratch("codex-tilde");
        let command = env.script(CODEX_HOOK);
        let ours = |c: &str| env.runs(c, &command);
        assert_eq!(codex_install(&text, "x", ours), Ok(Edit::Unchanged("already set up".into())));
        assert!(matches!(codex_install("hooks = 1\n", HOOK, hook), Ok(Edit::Refused(_))));
        assert!(matches!(codex_install("[hooks]\nStop = []\n", HOOK, hook), Ok(Edit::Refused(_))));
        assert!(codex_install("[[broken", HOOK, hook).is_err());
    }

    #[test]
    fn zsh_block() {
        let Edit::Changed(text, _) = zsh_install("export A=1") else { panic!() };
        assert!(text.starts_with("export A=1\n\n# >>> nyx"), "{text}");
        assert_eq!(zsh_install(&text), Edit::Unchanged("already set up".into()));
        let Edit::Changed(back, _) = zsh_remove(&text) else { panic!() };
        assert_eq!(back, "export A=1\n");
        assert!(matches!(zsh_install("precmd() { printf '\\e]133;C\\a' }"), Edit::Unchanged(_)));
        assert!(matches!(zsh_remove("export A=1\n"), Edit::Unchanged(_)));
        let Edit::Changed(fresh, _) = zsh_install("") else { panic!() };
        assert!(fresh.starts_with(ZSH_BEGIN));
        // The prompt start is marked, right after the command end, so a
        // width change can clear the prompt for the shell to redraw it.
        assert!(ZSH_BODY.contains(r"\e]133;D;%s\a\e]133;A\a"));
        // A block from an older NyX (without the prompt start) is updated in place.
        let old = format!("export A=1\n\n{ZSH_BEGIN}\nif [[ $TERM_PROGRAM == nyx ]]; then\n  _nyx_precmd() {{ printf '\\e]133;D;%s\\a' \"$?\" }}\nfi\n{ZSH_END}\nexport B=2\n");
        let Edit::Changed(updated, why) = zsh_install(&old) else { panic!() };
        assert_eq!(why, "update OSC 133 marks");
        assert_eq!(updated, format!("export A=1\nexport B=2\n\n{}", super::zsh_block()));
        assert_eq!(zsh_install(&updated), Edit::Unchanged("already set up".into()));
    }

    #[test]
    fn full_setup_in_a_scratch_home() {
        let (_s, env) = scratch("full");
        let home = env.home.clone();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude/settings.json"), "{\"model\": \"opus\"}\n").unwrap();
        // No ~/.codex: skipped.
        let (code, out) = setup(&env, &[]);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("codex    skipped: Codex not found"), "{out}");
        for (name, text) in SCRIPTS {
            let path = env.script(name);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o755);
        }
        let settings = std::fs::read_to_string(home.join(".claude/settings.json")).unwrap();
        assert!(settings.contains(&env.script(STATUS_LINE).display().to_string()));
        assert_eq!(
            std::fs::read_to_string(home.join(".claude/settings.json.nyx-backup-20260101-000000")).unwrap(),
            "{\"model\": \"opus\"}\n"
        );
        // Again: nothing changes, no new files.
        let before = snapshot(&home);
        let (code, out) = setup(&env, &[]);
        assert_eq!(code, 0);
        assert!(out.contains("scripts  up to date") && out.contains("claude   already set up"), "{out}");
        assert_eq!(snapshot(&home), before);

        // An older script is updated, with a backup.
        std::fs::write(env.script("nyx-segment.sh"), "old").unwrap();
        let (_, out) = setup(&env, &["scripts"]);
        assert!(out.contains("update 1"), "{out}");
        assert_eq!(std::fs::read_to_string(env.script("nyx-segment.sh")).unwrap(), SCRIPTS[0].1);
        let backup = sibling(&env.script("nyx-segment.sh"), ".nyx-backup-20260101-000000");
        assert_eq!(std::fs::read_to_string(backup).unwrap(), "old");

        // Remove everything again.
        let (code, out) = setup(&env, &["--remove"]);
        assert_eq!(code, 0, "{out}");
        // Only the backup made above is left.
        let left: Vec<_> = std::fs::read_dir(&env.scripts).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["nyx-segment.sh.nyx-backup-20260101-000000"]);
        let settings = std::fs::read_to_string(home.join(".claude/settings.json")).unwrap();
        assert_eq!(settings, "{\n  \"model\": \"opus\"\n}\n");
    }

    #[test]
    fn dry_run_changes_nothing() {
        let (_s, env) = scratch("dry");
        let home = env.home.clone();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::write(home.join(".codex/config.toml"), CODEX_CONFIG).unwrap();
        std::fs::write(home.join(".zshrc"), "export A=1\n").unwrap();
        let before = snapshot(&home);
        let (code, out) = setup(&env, &["--dry-run", "scripts", "claude", "codex", "zsh", "path"]);
        assert_eq!(code, 0, "{out}");
        assert!(out.starts_with("Dry run"), "{out}");
        assert!(out.contains("create ~/.claude/settings.json"), "{out}");
        assert!(out.contains("update ~/.codex/config.toml"), "{out}");
        assert!(out.contains("update ~/.zshrc"), "{out}");
        assert!(out.contains("link ~/.local/bin/nyx"), "{out}");
        assert_eq!(snapshot(&home), before);
        assert!(!env.scripts.exists() && !env.bin_dir.exists());
    }

    #[test]
    fn hand_made_setup_counts_as_done() {
        // Set up by hand with the README's snippets, pointing at the
        // installed scripts.
        let (_s, mut env) = scratch("byhand");
        let home = env.home.clone();
        let (code, _) = setup(&env, &["scripts"]);
        assert_eq!(code, 0);
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        let line = env.script(STATUS_LINE).display().to_string();
        // With the SessionEnd hook the README shows (written with `~`).
        std::fs::write(
            home.join(".claude/settings.json"),
            format!(
                "{{\n  \"statusLine\": {{\n    \"type\": \"command\",\n    \"command\": \"{line}\"\n  }},\n  \
                 \"hooks\": {{ \"SessionEnd\": [ {{ \"hooks\": [ {{ \"type\": \"command\", \
                 \"command\": \"~/.config/nyx/scripts/nyx-segment.sh claude ''\" }} ] }} ] }}\n}}\n"
            ),
        )
        .unwrap();
        let hook = env.script(CODEX_HOOK).display().to_string();
        let toml = CODEX_EVENTS
            .map(|e| format!("[[hooks.{e}]]\n[[hooks.{e}.hooks]]\ntype = \"command\"\ncommand = \"{hook}\"\n"))
            .join("\n");
        std::fs::write(home.join(".codex/config.toml"), format!("model = \"x\"\n\n{toml}")).unwrap();
        env.path = Some(OsString::from("/nowhere"));
        // Only the agent hooks are new, after what was there.
        let (code, out) = setup(&env, &[]);
        assert_eq!(code, 0);
        assert!(out.contains("claude   add the agent hooks") && out.contains("codex    add the agent hooks"), "{out}");
        let text = |file: &str| std::fs::read_to_string(home.join(file)).unwrap();
        assert!(text(".codex/config.toml").starts_with(&format!("model = \"x\"\n\n{toml}")));
        assert_eq!(text(".claude/settings.json").matches(&line).count(), 1);
        let before = snapshot(&home);
        let (code, out) = setup(&env, &[]);
        assert_eq!(code, 0);
        assert!(out.contains("claude   already set up") && out.contains("codex    already set up"), "{out}");
        assert!(out.contains("warning: jq is not on PATH"), "{out}");
        assert_eq!(snapshot(&home), before);
    }

    #[test]
    fn bad_files_are_left_alone_and_reported() {
        let (_s, env) = scratch("bad");
        let home = env.home.clone();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude/settings.json"), "{ oops").unwrap();
        let (code, out) = setup(&env, &["claude"]);
        assert_eq!(code, 1);
        assert!(out.contains("not valid JSON"), "{out}");
        assert_eq!(std::fs::read_to_string(home.join(".claude/settings.json")).unwrap(), "{ oops");
    }

    #[test]
    fn symlinked_files_are_edited_in_place() {
        let (_s, env) = scratch("symlink");
        let home = env.home.clone();
        std::fs::create_dir_all(home.join("dotfiles")).unwrap();
        std::fs::write(home.join("dotfiles/zshrc"), "export A=1\n").unwrap();
        std::os::unix::fs::symlink(home.join("dotfiles/zshrc"), &env.zshrc).unwrap();
        let (code, _) = setup(&env, &["zsh"]);
        assert_eq!(code, 0);
        assert!(std::fs::symlink_metadata(&env.zshrc).unwrap().is_symlink());
        assert!(std::fs::read_to_string(home.join("dotfiles/zshrc")).unwrap().contains(ZSH_BEGIN));
        assert!(home.join("dotfiles/zshrc.nyx-backup-20260101-000000").exists());
    }

    #[test]
    fn path_link() {
        let (_s, mut env) = scratch("link");
        env.path = Some(OsString::from("/usr/bin"));
        let link = env.bin_dir.join("nyx");
        let (code, out) = setup(&env, &["path"]);
        assert_eq!(code, 0);
        assert!(out.contains("~/.local/bin is not on PATH"), "{out}");
        assert_eq!(std::fs::read_link(&link).unwrap(), env.exe.clone().unwrap());
        let (_, out) = setup(&env, &["path"]);
        assert!(out.contains("already set up"), "{out}");
        // Someone else's file is kept unless forced.
        std::fs::remove_file(&link).unwrap();
        std::fs::write(&link, "#!/bin/sh\n").unwrap();
        let (_, out) = setup(&env, &["path"]);
        assert!(out.contains("--force"), "{out}");
        assert!(setup(&env, &["--remove", "path"]).1.contains("left alone"));
        assert!(std::fs::read_link(&link).is_err());
        setup(&env, &["path", "--force"]);
        assert_eq!(std::fs::read_link(&link).unwrap(), env.exe.clone().unwrap());
        assert!(sibling(&link, ".nyx-backup-20260101-000000").exists());
        let (_, out) = setup(&env, &["--remove", "path"]);
        assert!(out.contains("remove ~/.local/bin/nyx"), "{out}");
        assert!(std::fs::symlink_metadata(&link).is_err());
    }

    #[test]
    fn forced_status_line_comes_back_on_remove() {
        let (_s, env) = scratch("force-remove");
        let home = env.home.clone();
        let settings = home.join(".claude/settings.json");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let mine = r#"{"statusLine": {"type": "command", "command": "~/bin/mine.sh", "padding": 2}, "theme": "dark"}"#;
        std::fs::write(&settings, mine).unwrap();
        // Force and remove within the same second (same backup stamp).
        let (code, out) = setup(&env, &["claude", "--force"]);
        assert_eq!(code, 0, "{out}");
        assert!(std::fs::read_to_string(&settings).unwrap().contains("statusline-nyx.sh"));
        let (code, out) = setup(&env, &["--remove", "claude"]);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("restore the previous statusLine"), "{out}");
        let value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
        let original: serde_json::Value = serde_json::from_str(mine).unwrap();
        assert_eq!(value, original);
        // The state is gone again, and both backups are kept, the first
        // still holding the original file.
        assert!(!env.state.exists());
        let first = sibling(&settings, ".nyx-backup-20260101-000000");
        assert_eq!(std::fs::read_to_string(first).unwrap(), mine);
        assert!(sibling(&settings, ".nyx-backup-20260101-000000-2").exists());
        // Removing again: nothing to do.
        let (code, out) = setup(&env, &["--remove", "claude"]);
        assert_eq!(code, 0);
        assert!(out.contains("statusLine is not NyX's; left alone"), "{out}");
    }

    #[test]
    fn backups_never_replace_earlier_ones() {
        let (_s, env) = scratch("backups");
        let file = env.home.join("f");
        for n in 0..3 {
            std::fs::write(&file, format!("v{n}")).unwrap();
            backup(&file, "S").unwrap();
        }
        let read = |suffix: &str| std::fs::read_to_string(sibling(&file, suffix)).unwrap();
        assert_eq!([read(".nyx-backup-S"), read(".nyx-backup-S-2"), read(".nyx-backup-S-3")], ["v0", "v1", "v2"]);
    }

    #[test]
    fn session_end_hook_keeps_the_users_hooks() {
        let theirs = r#"{"hooks": {"SessionEnd": [{"matcher": "clear", "hooks": [{"type": "command", "command": "say bye"}]}], "Stop": [{"hooks": [{"type": "command", "command": "x"}]}]}}"#;
        let Ok((Edit::Changed(text, what), None)) = claude_install(Some(theirs), &nyx(), false) else {
            panic!()
        };
        assert_eq!(what, "set statusLine, add SessionEnd hook");
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let groups = value["hooks"]["SessionEnd"].as_array().unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0]["hooks"][0]["command"], "say bye");
        assert_eq!(groups[1]["hooks"][0]["command"], END);
        assert_eq!(value["hooks"]["Stop"][0]["hooks"][0]["command"], "x");
        assert_eq!(claude_install(Some(&text), &nyx(), false).map(|(e, _)| e), Ok(Edit::Unchanged("already set up".into())));
        let Ok(Edit::Changed(back, what)) = claude_remove(Some(&text), &nyx(), None) else { panic!() };
        assert_eq!(what, "remove statusLine, remove SessionEnd hook");
        let back: serde_json::Value = serde_json::from_str(&back).unwrap();
        assert_eq!(back, serde_json::from_str::<serde_json::Value>(theirs).unwrap());
        // A hooks table Claude Code would not accept is not touched.
        let odd = r#"{"hooks": {"SessionEnd": "x"}}"#;
        assert!(matches!(claude_install(Some(odd), &nyx(), false), Ok((Edit::Refused(_), None))));
    }

    #[test]
    fn dangling_symlinks_are_left_alone() {
        let (_s, env) = scratch("dangling");
        let home = env.home.clone();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        let links = [
            (home.join(".claude/settings.json"), home.join("dotfiles/claude.json")),
            (home.join(".codex/config.toml"), home.join("dotfiles/codex.toml")),
            (env.zshrc.clone(), home.join("dotfiles/zshrc")),
        ];
        for (link, target) in &links {
            std::os::unix::fs::symlink(target, link).unwrap();
        }
        let (code, out) = setup(&env, &["claude", "codex", "zsh"]);
        assert_eq!(code, 1, "{out}");
        assert_eq!(out.matches("which does not exist").count(), 3, "{out}");
        for (link, target) in &links {
            assert_eq!(&std::fs::read_link(link).unwrap(), target);
            assert!(!target.exists());
        }
        // And at the moment of writing, too.
        let op = Op::Write { path: links[0].0.clone(), bytes: b"{}".to_vec(), mode: None, before: None };
        assert!(apply(&op, "S").unwrap_err().to_string().contains("does not exist"));
        assert_eq!(std::fs::read_link(&links[0].0).unwrap(), links[0].1);
    }

    #[test]
    fn removing_from_a_symlinked_zshrc_edits_the_real_file() {
        let (_s, env) = scratch("zsh-link");
        let home = env.home.clone();
        let real = home.join("dotfiles/zshrc");
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::write(&real, "").unwrap();
        std::os::unix::fs::symlink(&real, &env.zshrc).unwrap();
        assert_eq!(setup(&env, &["zsh"]).0, 0);
        assert!(std::fs::read_to_string(&real).unwrap().contains(ZSH_BEGIN));
        let (code, out) = setup(&env, &["--remove", "zsh"]);
        assert_eq!(code, 0, "{out}");
        assert_eq!(std::fs::read_link(&env.zshrc).unwrap(), real);
        assert_eq!(std::fs::read_to_string(&real).unwrap().trim(), "");
        // A plain file that held only the block is removed, as before.
        std::fs::remove_file(&env.zshrc).unwrap();
        assert_eq!(setup(&env, &["zsh"]).0, 0);
        assert_eq!(setup(&env, &["--remove", "zsh"]).0, 0);
        assert!(!env.zshrc.exists());
    }

    #[test]
    fn unwritable_or_changed_files_are_left_untouched() {
        let (_s, env) = scratch("unwritable");
        let home = env.home.clone();
        // Read-only: refused, at plan time and when applied.
        std::fs::write(&env.zshrc, "export A=1\n").unwrap();
        std::fs::set_permissions(&env.zshrc, std::fs::Permissions::from_mode(0o444)).unwrap();
        let (code, out) = setup(&env, &["zsh"]);
        assert_eq!(code, 1, "{out}");
        assert!(out.contains("read-only"), "{out}");
        assert_eq!(std::fs::read_to_string(&env.zshrc).unwrap(), "export A=1\n");
        let op = Op::Write { path: env.zshrc.clone(), bytes: b"x".to_vec(), mode: None, before: Some(b"export A=1\n".to_vec()) };
        assert!(apply(&op, "S").is_err());
        assert_eq!(std::fs::read_to_string(&env.zshrc).unwrap(), "export A=1\n");
        std::fs::set_permissions(&env.zshrc, std::fs::Permissions::from_mode(0o644)).unwrap();

        // A directory where a file belongs.
        std::fs::create_dir_all(home.join(".claude/settings.json")).unwrap();
        let (code, out) = setup(&env, &["claude"]);
        assert_eq!(code, 1, "{out}");
        assert!(home.join(".claude/settings.json").is_dir());
        let _ = std::fs::remove_file(env.script("nyx-segment.sh"));
        std::fs::create_dir_all(env.script("nyx-segment.sh")).unwrap();
        let (code, out) = setup(&env, &["scripts"]);
        assert_eq!(code, 1, "{out}");
        assert!(env.script("nyx-segment.sh").is_dir());

        // Changed by someone else between reading and writing.
        let op = Op::Write { path: env.zshrc.clone(), bytes: b"x".to_vec(), mode: None, before: Some(b"old".to_vec()) };
        assert!(apply(&op, "S").unwrap_err().to_string().contains("changed while setup was running"));
        assert_eq!(std::fs::read_to_string(&env.zshrc).unwrap(), "export A=1\n");
        // No temporary files are left behind by any of it.
        let left: Vec<_> = snapshot(&home).into_iter().filter(|(p, _)| p.to_string_lossy().contains("nyx-tmp")).collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn commands_are_quoted_when_home_has_a_space() {
        let (_s, env) = scratch("with space");
        let home = env.home.clone();
        assert!(home.display().to_string().contains(' '));
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        let settings = home.join(".claude/settings.json");
        let config = home.join(".codex/config.toml");
        let status = shell_word(&env.script(STATUS_LINE));
        let hook = shell_word(&env.script(CODEX_HOOK));
        assert!(status.starts_with('\'') && hook.starts_with('\''));
        let (code, out) = setup(&env, &[]);
        assert_eq!(code, 0, "{out}");
        let value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
        assert_eq!(value["statusLine"]["command"], status.as_str());
        let doc: toml::Table = std::fs::read_to_string(&config).unwrap().parse().unwrap();
        assert_eq!(doc["hooks"]["Stop"][0]["hooks"][0]["command"].as_str(), Some(hook.as_str()));
        let before = snapshot(&home);
        let (_, out) = setup(&env, &[]);
        assert!(out.contains("claude   already set up") && out.contains("codex    already set up"), "{out}");
        assert_eq!(snapshot(&home), before);

        // As older versions wrote them, without quotes: recognised, and
        // quoted on the next run.
        let bare_status = env.script(STATUS_LINE).display().to_string();
        let bare_hook = env.script(CODEX_HOOK).display().to_string();
        let text = std::fs::read_to_string(&settings).unwrap().replace(&status, &bare_status);
        std::fs::write(&settings, &text).unwrap();
        let toml = std::fs::read_to_string(&config).unwrap().replace(&hook, &bare_hook);
        std::fs::write(&config, &toml).unwrap();
        let (code, out) = setup(&env, &[]);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("quote the statusLine path"), "{out}");
        assert!(out.contains("quote the path in SessionStart, Stop, SessionEnd hooks"), "{out}");
        let value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
        assert_eq!(value["statusLine"]["command"], status.as_str());
        assert!(!std::fs::read_to_string(&config).unwrap().contains(&format!("\"{bare_hook}\"")));

        // The old form is removed as well.
        std::fs::write(&settings, &text).unwrap();
        std::fs::write(&config, &toml).unwrap();
        let (code, out) = setup(&env, &["--remove"]);
        assert_eq!(code, 0, "{out}");
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), "{}\n");
        assert!(!std::fs::read_to_string(&config).unwrap().contains("hooks"));
    }

    #[test]
    fn a_failed_change_stops_the_rest_of_its_step() {
        let (_s, env) = scratch("stop");
        let home = env.home.clone();
        let settings = home.join(".claude/settings.json");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let mine = r#"{"statusLine": {"type": "command", "command": "~/bin/mine.sh"}}"#;
        std::fs::write(&settings, mine).unwrap();
        // The scripts are in place, but setup's state cannot be written.
        assert_eq!(setup(&env, &["scripts"]).0, 0);
        let dir = env.state.parent().unwrap().to_path_buf();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let (code, out) = setup(&env, &["claude", "--force"]);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(code, 1, "{out}");
        assert!(out.contains("FAILED"), "{out}");
        assert!(out.contains("update ~/.claude/settings.json (skipped: an earlier change failed)"), "{out}");
        // The user's status line is still there, since it could not be
        // recorded.
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), mine);
        assert!(!env.state.exists());
    }
}
