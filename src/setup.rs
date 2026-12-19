//! `nyx setup`: installs the status segment scripts and turns them on in
//! Claude Code and Codex, replacing the manual steps in the README.
//!
//! Every change is planned first, as a list of file operations, and only
//! then carried out, so `--dry-run` shows exactly what a real run would do.
//! A file that is changed or removed is first copied next to itself as
//! `<name>.nyx-backup-<UTC time>`; new contents are written to a sibling
//! file and renamed over the old one. A symlinked file is edited where the
//! link points. Running setup again changes nothing, and `--remove` takes
//! away only what setup adds.
//!
//! All paths come in through `Env`, so tests run against temp directories.

use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

pub const HELP: &str = "\
Set up Nyx's status bar integrations

Usage:
  nyx setup [TARGET...] [OPTIONS]

Targets (default: scripts claude codex):
  scripts   install the status segment scripts in ~/.config/nyx/scripts
  claude    use them as the Claude Code status line (~/.claude/settings.json)
  codex     run them as Codex hooks (~/.codex/config.toml)
  zsh       mark commands with OSC 133 in ~/.zshrc (exit code and duration)
  path      link `nyx` into ~/.local/bin so it can be run from a shell

Claude Code and Codex are only configured when their directory exists.
`--remove` with no targets removes everything setup can add.

Options:
  --dry-run       show what would change, change nothing
  --remove        undo: remove what setup added
  --force         replace a status line or `nyx` link that is not Nyx's
  --bin-dir DIR   where `path` puts the link (default ~/.local/bin)
  -h, --help      show this help
";

/// The scripts, built in so a copied Nyx.app is enough. `scripts/` is the
/// source.
pub const SCRIPTS: [(&str, &str); 3] = [
    ("nyx-segment.sh", include_str!("../scripts/nyx-segment.sh")),
    ("statusline-nyx.sh", include_str!("../scripts/statusline-nyx.sh")),
    ("codex-nyx-hook.sh", include_str!("../scripts/codex-nyx-hook.sh")),
];

const STATUS_LINE: &str = "statusline-nyx.sh";
const CODEX_HOOK: &str = "codex-nyx-hook.sh";
const CODEX_EVENTS: [&str; 3] = ["SessionStart", "Stop", "SessionEnd"];

const ZSH_BEGIN: &str = "# >>> nyx shell integration >>>";
const ZSH_END: &str = "# <<< nyx shell integration <<<";
const ZSH_BODY: &str = r#"if [[ $TERM_PROGRAM == nyx ]]; then
  _nyx_preexec() { printf '\e]133;C\a' }
  _nyx_precmd() { printf '\e]133;D;%s\a' "$?" }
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

    /// Whether `command` runs `path`: written out, or with `~` or `$HOME`.
    fn runs(&self, command: &str, path: &Path) -> bool {
        let command = command.trim();
        let full = path.display().to_string();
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
    Write { path: PathBuf, bytes: Vec<u8>, mode: Option<u32> },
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
        for op in &step.ops {
            let _ = write!(note, "\n  {}", describe(op, env));
            if args.dry_run {
                continue;
            }
            match apply(op, &env.stamp) {
                Ok(Some(backup)) => {
                    let _ = write!(note, " (backup: {})", env.show(&backup));
                }
                Ok(None) => {}
                Err(err) => {
                    failed = true;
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

/// Carry out `op`. Returns the backup made, if any.
pub fn apply(op: &Op, stamp: &str) -> io::Result<Option<PathBuf>> {
    match op {
        Op::Write { path, bytes, mode } => {
            // Write where a symlink points, keeping the link.
            let path = path.canonicalize().unwrap_or_else(|_| path.clone());
            let backup = backup(&path, stamp)?;
            let dir = path.parent().ok_or_else(|| io::Error::other("no parent directory"))?;
            std::fs::create_dir_all(dir)?;
            let tmp = sibling(&path, ".nyx-tmp");
            std::fs::write(&tmp, bytes)?;
            let perms = match (mode, std::fs::metadata(&path)) {
                (Some(mode), _) => Some(std::fs::Permissions::from_mode(*mode)),
                (None, Ok(meta)) => Some(meta.permissions()),
                (None, Err(_)) => None,
            };
            if let Some(perms) = perms {
                std::fs::set_permissions(&tmp, perms)?;
            }
            std::fs::rename(&tmp, &path).inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })?;
            Ok(backup)
        }
        Op::Remove { path, backup: keep } => {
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
            let backup = backup(path, stamp)?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = sibling(path, ".nyx-tmp");
            let _ = std::fs::remove_file(&tmp);
            std::os::unix::fs::symlink(target, &tmp)?;
            std::fs::rename(&tmp, path).inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })?;
            Ok(backup)
        }
    }
}

/// `path` with `suffix` added to its name.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or(OsStr::new("file")).to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Copy a regular file at `path` aside before it changes. Symlinks and
/// missing files need none.
fn backup(path: &Path, stamp: &str) -> io::Result<Option<PathBuf>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            let to = sibling(path, &format!(".nyx-backup-{stamp}"));
            std::fs::copy(path, &to)?;
            Ok(Some(to))
        }
        _ => Ok(None),
    }
}

fn read(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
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
#[derive(Debug, PartialEq)]
pub enum Edit {
    /// Nothing to do, and why.
    Unchanged(String),
    /// New text, and what changed.
    Changed(String, String),
    /// Refused, and why.
    Refused(String),
}

fn step_for(target: Target, path: &Path, env: &Env, edit: Result<Edit, String>) -> Step {
    let shown = env.show(path);
    match edit {
        Ok(Edit::Unchanged(why)) => Step::new(target, why),
        Ok(Edit::Refused(why)) => Step::new(target, why),
        Ok(Edit::Changed(text, what)) => Step {
            ops: vec![Op::Write {
                path: path.to_path_buf(),
                bytes: text.into_bytes(),
                mode: None,
            }],
            ..Step::new(target, format!("{what} in {shown}"))
        },
        Err(err) => Step::failed(target, format!("{shown}: {err}; left alone")),
    }
}

fn claude(env: &Env, args: &Args) -> Step {
    if !env.claude.is_dir() {
        return Step::new(Target::Claude, format!("skipped: Claude Code not found ({} missing)", env.show(&env.claude)));
    }
    let path = env.claude.join("settings.json");
    let edit = read(&path).map_err(|e| e.to_string()).and_then(|text| {
        let command = env.script(STATUS_LINE);
        let ours = |c: &str| env.runs(c, &command);
        if args.remove {
            claude_remove(text.as_deref(), ours)
        } else {
            claude_install(text.as_deref(), &command.display().to_string(), ours, args.force)
        }
    });
    step_for(Target::Claude, &path, env, edit)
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

/// Set `statusLine` to run `command`, keeping every other key.
pub fn claude_install(text: Option<&str>, command: &str, ours: impl Fn(&str) -> bool, force: bool) -> Result<Edit, String> {
    let mut map = parse_settings(text)?;
    let current = map.get("statusLine");
    let current_command = current.and_then(|s| s.get("command")).and_then(|c| c.as_str());
    if current_command.is_some_and(&ours) {
        return Ok(Edit::Unchanged("already set up".into()));
    }
    if current.is_some() && !force {
        let what = current_command.map_or_else(|| "another status line".to_string(), |c| format!("status line {c:?}"));
        return Ok(Edit::Refused(format!(
            "skipped: settings.json already has {what}; use --force to replace it"
        )));
    }
    let what = if current.is_some() { "replace statusLine" } else { "set statusLine" };
    map.insert(
        "statusLine".into(),
        serde_json::json!({ "type": "command", "command": command }),
    );
    Ok(Edit::Changed(settings_text(map)?, what.into()))
}

/// Remove `statusLine` if it is Nyx's.
pub fn claude_remove(text: Option<&str>, ours: impl Fn(&str) -> bool) -> Result<Edit, String> {
    if text.is_none() {
        return Ok(Edit::Unchanged("not set up".into()));
    }
    let mut map = parse_settings(text)?;
    let Some(current) = map.get("statusLine") else {
        return Ok(Edit::Unchanged("not set up".into()));
    };
    if !current.get("command").and_then(|c| c.as_str()).is_some_and(ours) {
        return Ok(Edit::Unchanged("statusLine is not Nyx's; left alone".into()));
    }
    map.shift_remove("statusLine");
    Ok(Edit::Changed(settings_text(map)?, "remove statusLine".into()))
}

fn codex(env: &Env, args: &Args) -> Step {
    if !env.codex.is_dir() {
        return Step::new(Target::Codex, format!("skipped: Codex not found ({} missing)", env.show(&env.codex)));
    }
    let path = env.codex.join("config.toml");
    let edit = read(&path).map_err(|e| e.to_string()).and_then(|text| {
        let command = env.script(CODEX_HOOK);
        let ours = |c: &str| env.runs(c, &command);
        let text = text.unwrap_or_default();
        if args.remove {
            codex_remove(&text, ours)
        } else {
            codex_install(&text, &command.display().to_string(), ours)
        }
    });
    let mut step = step_for(Target::Codex, &path, env, edit);
    if !args.remove && !step.ops.is_empty() {
        step.note.push_str(" (Codex hooks must be on; see `codex features list`)");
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
    let mut added = Vec::new();
    for event in CODEX_EVENTS {
        let entries = hooks.entry(event).or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()));
        let Some(entries) = entries.as_array_of_tables_mut() else {
            return Ok(Edit::Refused(format!(
                "skipped: hooks.{event} is not written as [[hooks.{event}]]; add the hooks by hand"
            )));
        };
        if entries.iter().any(|e| hook_commands(e).iter().any(|c| ours(c))) {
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
    if added.is_empty() {
        return Ok(Edit::Unchanged("already set up".into()));
    }
    let out = doc.to_string();
    let out = out.strip_prefix('\n').map(str::to_string).unwrap_or(out);
    Ok(Edit::Changed(out, format!("add {} hooks", added.join(", "))))
}

/// Remove the hooks that run Nyx's command, and entries and tables left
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
        // Drop entries that held only Nyx's hook.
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
    let edit = read(path).map_err(|e| e.to_string()).map(|text| {
        let text = text.unwrap_or_default();
        if args.remove { zsh_remove(&text) } else { zsh_install(&text) }
    });
    let mut step = step_for(Target::Zsh, path, env, edit);
    // Left empty: the file was setup's own.
    if let [Op::Write { bytes, .. }] = step.ops.as_slice()
        && bytes.iter().all(u8::is_ascii_whitespace)
    {
        step.ops = vec![Op::Remove { path: path.clone(), backup: true }];
    }
    step
}

fn zsh_block() -> String {
    format!("{ZSH_BEGIN}\n{ZSH_BODY}{ZSH_END}\n")
}

/// Append the OSC 133 block, unless it, or marks set up by hand, are there.
pub fn zsh_install(text: &str) -> Edit {
    if text.contains(ZSH_BEGIN) {
        return Edit::Unchanged("already set up".into());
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

/// Whether `target` is a Nyx binary that setup may have linked to.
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
            _ if current.is_some() => Step::new(Target::Path, format!("{shown} is not Nyx's link; left alone")),
            _ => Step::new(Target::Path, "not set up"),
        };
    }
    let Some(exe) = env.exe.clone() else {
        return Step::failed(Target::Path, "cannot tell where this nyx binary is");
    };
    let mut note = String::new();
    if crate::cli::bundle_of(&exe).is_none() {
        note.push_str(&format!(" (note: {} is not inside Nyx.app)", exe.display()));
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
        env.exe = Some(home.join("Nyx.app/Contents/MacOS/nyx"));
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
        let Ok(Edit::Changed(text, _)) = claude_install(None, CMD, ours, false) else {
            panic!()
        };
        assert_eq!(
            text,
            "{\n  \"statusLine\": {\n    \"type\": \"command\",\n    \"command\": \"/h/.config/nyx/scripts/statusline-nyx.sh\"\n  }\n}\n"
        );
        let existing = r#"{"model": "opus", "env": {"A": "1"}, "permissions": {"allow": ["Bash(ls)"]}}"#;
        let Ok(Edit::Changed(text, _)) = claude_install(Some(existing), CMD, ours, false) else {
            panic!()
        };
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["model"], "opus");
        assert_eq!(value["env"]["A"], "1");
        assert_eq!(value["permissions"]["allow"][0], "Bash(ls)");
        assert_eq!(value["statusLine"]["command"], CMD);
        // Key order is kept, the new key last.
        let keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["model", "env", "permissions", "statusLine"]);
        // Again: nothing to do.
        assert_eq!(claude_install(Some(&text), CMD, ours, false), Ok(Edit::Unchanged("already set up".into())));
        assert!(claude_install(Some("{ not json"), CMD, ours, false).is_err());
        assert!(claude_install(Some("[1]"), CMD, ours, false).is_err());
    }

    #[test]
    fn claude_other_status_line_needs_force() {
        let other = r#"{"statusLine": {"type": "command", "command": "~/bin/mine.sh"}, "theme": "dark"}"#;
        let Ok(Edit::Refused(why)) = claude_install(Some(other), CMD, ours, false) else {
            panic!()
        };
        assert!(why.contains("~/bin/mine.sh") && why.contains("--force"), "{why}");
        let Ok(Edit::Changed(text, what)) = claude_install(Some(other), CMD, ours, true) else {
            panic!()
        };
        assert_eq!(what, "replace statusLine");
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["statusLine"]["command"], CMD);
        assert_eq!(value["theme"], "dark");
        // Removing leaves someone else's status line alone.
        assert!(matches!(claude_remove(Some(other), ours), Ok(Edit::Unchanged(_))));
    }

    #[test]
    fn claude_removal() {
        let with = format!(r#"{{"model": "opus", "statusLine": {{"type": "command", "command": "{CMD}"}}, "z": 1}}"#);
        let Ok(Edit::Changed(text, _)) = claude_remove(Some(&with), ours) else {
            panic!()
        };
        assert_eq!(text, "{\n  \"model\": \"opus\",\n  \"z\": 1\n}\n");
        assert!(matches!(claude_remove(Some(&text), ours), Ok(Edit::Unchanged(_))));
        assert!(matches!(claude_remove(None, ours), Ok(Edit::Unchanged(_))));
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
        std::fs::write(
            home.join(".claude/settings.json"),
            format!("{{\n  \"statusLine\": {{\n    \"type\": \"command\",\n    \"command\": \"{line}\"\n  }}\n}}\n"),
        )
        .unwrap();
        let hook = env.script(CODEX_HOOK).display().to_string();
        let toml = CODEX_EVENTS
            .map(|e| format!("[[hooks.{e}]]\n[[hooks.{e}.hooks]]\ntype = \"command\"\ncommand = \"{hook}\"\n"))
            .join("\n");
        std::fs::write(home.join(".codex/config.toml"), format!("model = \"x\"\n\n{toml}")).unwrap();
        env.path = Some(OsString::from("/nowhere"));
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
}
