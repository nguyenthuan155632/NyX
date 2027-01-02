//! Work started at the top of `main`, before the event loop exists, so that
//! it overlaps AppKit's own startup: the shell, the GPU device and the font
//! database. Also startup tracing.
//!
//! With `NYX_TRACE_STARTUP=1`, `mark` prints one line per phase to stderr:
//!
//! ```text
//! nyx-trace <ms since exec> <ms since main> <unix time in µs> <phase>
//! ```
//!
//! Without the variable every call is a load of a cached flag.

use std::collections::HashSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use glyphon::fontdb::{Database, FaceInfo, Source};
use glyphon::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Weight};
use nyx_edit::reviewed::Reviewed;

use crate::config::Config;
use crate::editors;
use crate::render::{Gpu, GpuCore};
use crate::workspace::{PaneId, PaneIds};

/// How a shell reaches the app it runs in, for `nyx segment`: set only when
/// this app listens on the instance socket.
#[derive(Clone, Debug, Default)]
pub struct Reach {
    pub socket: Option<PathBuf>,
    /// This binary, which runs `nyx segment`.
    pub exe: Option<PathBuf>,
}

/// The command for pane `pane`'s shell in `cwd` (home when `None` or not
/// a directory): the configured `shell` run as written, else the user's
/// login shell started directly as a login shell.
///
/// When the app listens on its socket, the shell gets `NYX_PANE` (this
/// pane, see `instance::pane_ref`), `NYX_SOCKET` and `NYX_BIN` (this
/// binary), which `scripts/nyx-segment.sh` uses to set status segments
/// through the socket rather than the terminal.
pub fn command(cfg: &Config, cwd: Option<PathBuf>, reach: &Reach, pane: u64) -> nyx_pty::Command {
    let cmd = cfg
        .shell
        .as_ref()
        .and_then(crate::config::Shell::command)
        .unwrap_or_else(nyx_pty::Command::shell);
    environment(cmd, cfg, cwd, reach, pane)
}

/// What a tab opened on a file runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editor {
    /// NyX's own editor, `nyx edit`.
    Builtin,
    /// The command in `[finder] editor`.
    External,
    /// `nyx view`, which holds the pane of an image NyX shows as a
    /// preview; there is no text to edit.
    View,
}

/// The editor `edit_command` runs with this config.
pub fn editor(cfg: &Config) -> Editor {
    if cfg.finder.editor.is_some() { Editor::External } else { Editor::Builtin }
}

/// The binary that runs `nyx edit`: this one as found at startup, or, when
/// that path is gone (the app was moved, or replaced by one at another
/// path), as the system names it now; else `nyx` on the PATH.
fn builtin_editor_exe(remembered: Option<&Path>, current: Option<&Path>) -> PathBuf {
    [remembered, current]
        .into_iter()
        .flatten()
        .find(|p| p.is_file())
        .or(remembered)
        .or(current)
        .map_or_else(|| "nyx".into(), Path::to_path_buf)
}

/// Where an editor starts in its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub line: usize,
    pub col: Option<usize>,
    /// The lines of a review that NyX's own editor marks if they are what
    /// was reviewed.
    pub reviewed: Option<Reviewed>,
}

impl From<(usize, Option<usize>)> for At {
    fn from((line, col): (usize, Option<usize>)) -> At {
        At { line, col, reviewed: None }
    }
}

/// The command for pane `pane` of a tab that edits `file` (a path relative
/// to `root`, where the editor starts), at line and column `at` when given.
///
/// By default that is NyX's own editor: this binary run as `nyx edit
/// [+LINE[:COL]] -- FILE`, with no shell in between. With `[finder] editor` set, it is that
/// command line, run through the user's login shell so the PATH and the
/// variables its startup files set apply; the line is shell code, as for
/// git, and is passed to the shell as an argument, not spliced into code.
/// `editor` is `Builtin` for a pane that was in NyX's own editor (one
/// restored from the session): that one again, whatever the config says.
pub fn edit_command(
    cfg: &Config,
    editor: Editor,
    root: PathBuf,
    file: &str,
    at: Option<At>,
    reach: &Reach,
    pane: u64,
) -> nyx_pty::Command {
    let external = cfg.finder.editor.as_ref().filter(|_| editor == Editor::External);
    let cmd = match external {
        None => {
            let exe = builtin_editor_exe(reach.exe.as_deref(), std::env::current_exe().ok().as_deref());
            let mut cmd = nyx_pty::Command::new(exe);
            cmd.arg("edit");
            if let Some(lines) = at.and_then(|at| at.reviewed) {
                cmd.args(["--reviewed", &lines.to_string()]);
            }
            if let Some(at) = at_arg(at.map(|at| (at.line, at.col))) {
                cmd.arg(at);
            }
            cmd.args(["--", file]);
            cmd
        }
        Some(editor) => {
            let shell = std::env::var("SHELL").ok().filter(|s| s.starts_with('/')).unwrap_or_else(|| "/bin/zsh".into());
            let at = match at.map(|at| (at.line, at.col)) {
                Some((line, Some(col))) if counts_utf16(editor) => Some((line, utf16_column(&root.join(file), line, col))),
                at => at,
            };
            let (program, args) = edit_argv(&shell, editor, &editor_args(editor, file, at));
            let mut cmd = nyx_pty::Command::new(program);
            cmd.login(nyx_pty::Login::Direct).args(args);
            cmd
        }
    };
    environment(cmd, cfg, Some(root), reach, pane)
}

/// The command for pane `pane` of a tab that runs `program` with `args` in `root`. It is
/// found as in the person's own shell, which reads its startup files first; nothing of
/// `args` is read as code.
pub fn program_command(cfg: &Config, root: PathBuf, program: &str, args: &[String], reach: &Reach, pane: u64) -> nyx_pty::Command {
    let shell = std::env::var("SHELL").ok().filter(|s| s.starts_with('/')).unwrap_or_else(|| "/bin/zsh".into());
    let (program, args) = script_argv(&shell, PROGRAM_SCRIPT, program, args);
    let mut cmd = nyx_pty::Command::new(program);
    cmd.login(nyx_pty::Login::Direct).args(args);
    environment(cmd, cfg, Some(root), reach, pane)
}

/// Runs the program `$1` on the other arguments and, when it cannot be found, says so
/// until Return is pressed.
const PROGRAM_SCRIPT: &str = r#"if command -v "$1" >/dev/null 2>&1; then exec "$@"; fi
printf '\033[1;31mnyx: cannot find %s\033[0m\n[press return to close]' "$1"
read -r _
exit 127"#;

/// The command for pane `pane` of a tab that shows image `file` (a path
/// relative to `root`): this binary run as `nyx view -- FILE`, which waits
/// under the preview NyX puts over the pane.
pub fn view_command(cfg: &Config, root: PathBuf, file: &str, reach: &Reach, pane: u64) -> nyx_pty::Command {
    let exe = builtin_editor_exe(reach.exe.as_deref(), std::env::current_exe().ok().as_deref());
    let mut cmd = nyx_pty::Command::new(exe);
    cmd.args(["view", "--", file]);
    environment(cmd, cfg, Some(root), reach, pane)
}

/// The command for web pane `pane`: this binary run as `nyx web-pane
/// --hold` in `cwd`, which waits under the page and shows nothing.
pub fn web_command(cfg: &Config, cwd: Option<PathBuf>, reach: &Reach, pane: u64) -> nyx_pty::Command {
    let exe = builtin_editor_exe(reach.exe.as_deref(), std::env::current_exe().ok().as_deref());
    let mut cmd = nyx_pty::Command::new(exe);
    cmd.args(crate::cli::WEB_PANE);
    environment(cmd, cfg, cwd, reach, pane)
}

/// Runs the editor command line in `$1` on the other arguments and, when
/// it cannot be found, says so until Return is pressed.
const EDIT_SCRIPT: &str = r#"e=$1
shift
eval "set -- $e \"\$@\""
if command -v "$1" >/dev/null 2>&1; then exec "$@"; fi
printf '\033[1;31mnyx: cannot find the editor: %s\033[0m\nCheck [finder] editor in ~/.config/nyx/config.toml, or remove it to use the built-in editor.\n[press return to close]' "$e"
read -r _
exit 127"#;

/// `nyx edit`'s `+LINE[:COLUMN]`.
fn at_arg(at: Option<(usize, Option<usize>)>) -> Option<String> {
    match at? {
        (line, Some(col)) => Some(format!("+{line}:{col}")),
        (line, None) => Some(format!("+{line}")),
    }
}

/// The program of the command line `editor`, without its directory: its
/// first word, read as the shell reads it (quotes and backslashes, so a
/// path with spaces), after any `NAME=value` and `env` with its options.
fn editor_name(editor: &str) -> String {
    let words = shell_words(editor);
    let mut rest = words.iter().map(String::as_str).skip_while(|w| is_assignment(w)).peekable();
    if rest.peek().is_some_and(|w| Path::new(w).file_name().is_some_and(|n| n == "env")) {
        rest.next();
        while rest.peek().is_some_and(|w| w.starts_with('-') || is_assignment(w)) {
            // `-u NAME` and `-P DIR` take the next word too.
            if rest.next().is_some_and(|w| w == "-u" || w == "-P" || w == "-S") {
                rest.next();
            }
        }
    }
    let program = rest.next().unwrap_or("");
    Path::new(program).file_name().and_then(|n| n.to_str()).unwrap_or("").to_string()
}

/// `NAME=value`, as the shell takes a variable before a command.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(|c| c == '_' || c.is_ascii_alphanumeric())
    })
}

/// The words of a simple shell command line: split at blanks, with single
/// and double quotes and backslashes taken off. Enough to find a program's
/// name; nothing is expanded.
fn shell_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' => words.extend(word.take()),
            '\'' => word.get_or_insert_default().extend(chars.by_ref().take_while(|&c| c != '\'')),
            '"' => {
                let w = word.get_or_insert_default();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => w.extend(chars.next()),
                        c => w.push(c),
                    }
                }
            }
            '\\' => word.get_or_insert_default().extend(chars.next()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// The editor counts columns in UTF-16 units (VS Code and its kin).
fn counts_utf16(editor: &str) -> bool {
    editors::at(&editor_name(editor)) == Some(editors::At::Goto)
}

/// Most of a file `utf16_column` reads, so a huge file or line does not
/// hold up the UI.
const COLUMN_READ: u64 = 8 << 20;

/// Column `col` of line `line` of `path`, counted in characters, in UTF-16
/// units, as VS Code and its kin count them; None when the line cannot be
/// read, or lies past the first `COLUMN_READ` bytes.
fn utf16_column(path: &Path, line: usize, col: usize) -> Option<usize> {
    use std::io::{BufRead, Read};
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mut file = std::io::BufReader::new(std::fs::File::open(path).ok()?.take(COLUMN_READ));
    let mut buf = Vec::new();
    let mut read = 0;
    for _ in 0..line.checked_sub(1)? {
        buf.clear();
        match file.read_until(b'\n', &mut buf).ok()? {
            0 => return None,
            n => read += n,
        }
    }
    buf.clear();
    let n = file.read_until(b'\n', &mut buf).ok()?;
    if n == 0 {
        return None;
    }
    // Cut short by the limit: the characters before the column may not
    // all be there.
    let cut = read + n == COLUMN_READ as usize && buf.last() != Some(&b'\n');
    if buf.last() == Some(&b'\n') {
        buf.pop();
    }
    let text = String::from_utf8_lossy(&buf);
    let text = if line == 1 { text.strip_prefix('\u{FEFF}').unwrap_or(&text) } else { &text };
    let before = col.checked_sub(1)?;
    let mut units = 0;
    let mut chars = text.chars();
    for _ in 0..before {
        match chars.next() {
            Some(c) => units += c.len_utf16(),
            None if cut => return None,
            None => break,
        }
    }
    Some(units + 1)
}

/// What an external editor gets after its command line: the file, and for
/// editors known to take one, the line in their own form; the file alone
/// for others. Each is its own argument. The column (in UTF-16 units for
/// VS Code and its kin, characters for the others) goes only to editors
/// known to count it that way.
fn editor_args(editor: &str, file: &str, at: Option<(usize, Option<usize>)>) -> Vec<String> {
    // A name starting with `-` would read as an option, one with `+` as a
    // command (vi, emacs).
    let file = if file.starts_with(['-', '+']) { format!("./{file}") } else { file.to_string() };
    let Some((line, col)) = at else {
        return vec![file];
    };
    let place = match col {
        Some(col) => format!("{line}:{col}"),
        None => line.to_string(),
    };
    match editors::at(&editor_name(editor)) {
        // These count columns in display cells or bytes: the line alone.
        Some(editors::At::Plus) => vec![format!("+{line}"), file],
        Some(editors::At::Colon) => vec![format!("{file}:{place}")],
        Some(editors::At::Goto) => vec!["--goto".into(), format!("{file}:{place}")],
        None => vec![file],
    }
}

/// Program and arguments that run `EDIT_SCRIPT` with the command line
/// `editor` on `args` (the file, see `editor_args`) through `shell`
/// (interactive, and made a login shell by the caller). The script, the
/// command line and the arguments travel as arguments: nothing is spliced
/// into shell code. A shell whose syntax is unknown is skipped for /bin/sh.
fn edit_argv(shell: &str, editor: &str, args: &[String]) -> (String, Vec<String>) {
    script_argv(shell, EDIT_SCRIPT, editor, args)
}

/// The same for any `script`, which gets `first` and `args`.
fn script_argv(shell: &str, script: &str, first: &str, args: &[String]) -> (String, Vec<String>) {
    let name = Path::new(shell).file_name().and_then(|n| n.to_str()).unwrap_or("");
    let outer = match name {
        "zsh" | "bash" | "sh" | "ksh" | "mksh" | "dash" | "yash" => r#"exec /bin/sh -c "$0" nyx-edit "$@""#,
        "fish" => "exec /bin/sh -c $argv[1] nyx-edit $argv[2..-1]",
        _ => {
            let mut all = vec!["-c".into(), script.into(), "nyx-edit".into(), first.into()];
            all.extend_from_slice(args);
            return ("/bin/sh".into(), all);
        }
    };
    let mut all = vec!["-i".into(), "-c".into(), outer.into(), script.into(), first.into()];
    all.extend_from_slice(args);
    (shell.to_string(), all)
}

/// Sets what every pane's program gets: directory, terminal, locale and
/// variables.
fn environment(mut cmd: nyx_pty::Command, cfg: &Config, cwd: Option<PathBuf>, reach: &Reach, pane: u64) -> nyx_pty::Command {
    // Without LANG or LC_* in the environment (started from the Dock), the
    // shell gets LANG for the system's language and region.
    static LOCALE: OnceLock<Option<String>> = OnceLock::new();
    cmd.system_locale(LOCALE.get_or_init(sys_locale::get_locale).as_deref());
    if let Some(dir) = cwd {
        cmd.cwd(dir);
    }
    // nyx-pty also sets COLORTERM=truecolor.
    cmd.term("xterm-256color");
    cmd.term_program(Some(("nyx", None)));
    // This CLI draws inline images only in terminals it knows by name, and
    // only with its full-screen renderer. NyX supports the protocol it uses,
    // so opt in. `[env]` in the config can override either.
    cmd.env("CLAUDE_CODE_FORCE_TERMINAL_IMAGES", "1");
    cmd.env("CLAUDE_CODE_NO_FLICKER", "1");
    // Not inherited from a NyX this one was started in.
    for key in ["NYX_PANE", "NYX_SOCKET", "NYX_BIN", crate::cli::WEB_SESSION] {
        cmd.env_remove(key);
    }
    if let (Some(socket), Some(exe)) = (&reach.socket, &reach.exe) {
        cmd.env("NYX_PANE", crate::instance::pane_ref(pane));
        cmd.env("NYX_SOCKET", socket);
        cmd.env("NYX_BIN", exe);
    }
    // The user's variables come last so they can override ours.
    for (key, value) in &cfg.env {
        cmd.env(key, value);
    }
    cmd
}

/// The first shell, started before there is an app to make its pane. It was
/// told the pane's number in `NYX_PANE`, so the two stay together.
pub fn first_shell(
    cfg: &Config,
    cwd: Option<PathBuf>,
    reach: &Reach,
    grid: (usize, usize),
    ids: &mut PaneIds,
) -> Option<(PaneId, nyx_pty::Pty)> {
    let size = nyx_pty::WindowSize::new(grid.0 as u16, grid.1 as u16);
    ids.if_made(|ids| {
        let id = ids.fresh();
        match nyx_pty::Pty::spawn(&command(cfg, cwd, reach, id.get()), size, nyx_pty::Options::default()) {
            Ok(pty) => Some((id, pty)),
            Err(err) => {
                // Retried, and reported, when the first window opens.
                if enabled() {
                    eprintln!("nyx: early shell spawn failed: {err}");
                }
                None
            }
        }
    })
}

/// Startup work running in the background.
pub struct Early {
    /// The first shell, already running, at the provisional size `grid`, and
    /// the number of its pane. Its output waits in the PTY's buffer until the
    /// pane attaches.
    pub shell: Option<(PaneId, nyx_pty::Pty)>,
    pub grid: (usize, usize),
    gpu: Option<JoinHandle<GpuCore>>,
    fonts: Option<JoinHandle<FontSystem>>,
}

impl Early {
    /// Spawns the first shell in `cwd`, then starts the GPU and font threads.
    pub fn start(cfg: &Config, cwd: Option<PathBuf>, reach: &Reach, ids: &mut PaneIds) -> Self {
        // The window is not there yet, so the grid is the configured one; the
        // first window resizes it to what really fits. Forking now, while
        // the process is small and single-threaded, is also the cheapest.
        let grid = (usize::from(cfg.cols).max(2), usize::from(cfg.rows).max(1));
        let shell = first_shell(cfg, cwd, reach, grid, ids);
        mark("shell spawned");
        let gpu = thread::Builder::new()
            .name("nyx-gpu-init".into())
            .spawn(|| GpuCore::new(None))
            .ok();
        let family = cfg.font_family.clone();
        let font_size = cfg.font_size;
        let fonts = thread::Builder::new()
            .name("nyx-font-init".into())
            .spawn(move || {
                let mut fs = load_fonts();
                mark("font system ready");
                warm_up(&mut fs, &family, font_size);
                mark("fonts warmed up");
                fs
            })
            .ok();
        Self {
            shell,
            grid,
            gpu,
            fonts,
        }
    }

    /// Waits for the GPU and font threads. Falls back to doing the work here
    /// if a thread could not be started; a panic in one (no GPU) is re-raised.
    pub fn gpu(&mut self) -> Gpu {
        fn join<T>(h: JoinHandle<T>) -> T {
            h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
        }
        let core = self.gpu.take().map_or_else(|| GpuCore::new(None), join);
        mark("gpu core joined");
        let fonts = self.fonts.take().map_or_else(load_fonts, join);
        mark("font system joined");
        Gpu::assemble(core, fonts)
    }
}

/// Builds the same font database as `FontSystem::new()` (same directories,
/// same face order, same default families), several files at a time, and keeps
/// every file memory-mapped.
///
/// Keeping the files mapped matters beyond startup: cosmic-text resolves each
/// new set of text attributes (any new color counts) by reading every face
/// whose weight differs, and an unmapped face is opened from disk each time,
/// which costs tens of milliseconds per new color.
/// Al Bayan's private-use face maps U+E000.. to Arabic fragments: font
/// fallback must never draw Powerline or Nerd Font icons with it.
fn usable(face: &FaceInfo) -> bool {
    !face.post_script_name.starts_with(".AlBayanPUA")
}

pub fn load_fonts() -> FontSystem {
    let files = font_files();
    let threads = thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 6);
    let chunk = files.len().div_ceil(threads).max(1);
    let parsed: Vec<Vec<(PathBuf, Vec<FaceInfo>)>> = thread::scope(|scope| {
        let handles: Vec<_> = files
            .chunks(chunk)
            .map(|paths| scope.spawn(move || paths.iter().filter_map(|p| parse_file(p)).collect()))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_default())
            .collect()
    });
    let mut db = Database::new();
    let mut seen = HashSet::new();
    for (path, faces) in parsed.into_iter().flatten() {
        if seen.insert(path) {
            for face in faces.into_iter().filter(usable) {
                db.push_face_info(face);
            }
        }
    }
    // As in cosmic-text's FontSystem::new().
    db.set_monospace_family("Noto Sans Mono");
    db.set_sans_serif_family("Open Sans");
    db.set_serif_family("DejaVu Serif");
    let locale = sys_locale::get_locale().unwrap_or_else(|| "en-US".into());
    FontSystem::new_with_locale_and_db(locale, db)
}

/// Font files in the order `fontdb::Database::load_system_fonts` visits them.
fn font_files() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "macos")]
    {
        dirs.push("/Library/Fonts".into());
        dirs.push("/System/Library/Fonts".into());
        if let Ok(entries) = std::fs::read_dir("/System/Library/AssetsV2") {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("com_apple_MobileAsset_Font")
                {
                    dirs.push(entry.path());
                }
            }
        }
        dirs.push("/Network/Library/Fonts".into());
        if let Ok(home) = std::env::var("HOME") {
            dirs.push(Path::new(&home).join("Library/Fonts"));
        }
    }
    let mut files = Vec::new();
    let mut seen_dirs = HashSet::new();
    for dir in dirs {
        walk(&dir, &mut files, &mut seen_dirs);
    }
    files
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>, seen_dirs: &mut HashSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        // Symlinks are followed, as fontdb does.
        let is_dir = if kind.is_symlink() {
            path.is_dir()
        } else {
            kind.is_dir()
        };
        if is_dir {
            if let Ok(canon) = std::fs::canonicalize(&path)
                && seen_dirs.insert(canon.clone())
            {
                walk(&canon, files, seen_dirs);
            }
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("ttf" | "ttc" | "TTF" | "TTC" | "otf" | "otc" | "OTF" | "OTC")
        ) {
            files.push(path);
        }
    }
}

/// Maps one font file and reads its faces. Returns the canonical path, which
/// is also the path fontdb would record.
fn parse_file(path: &Path) -> Option<(PathBuf, Vec<FaceInfo>)> {
    let path = std::fs::canonicalize(path).ok()?;
    let file = File::open(&path).ok()?;
    // SAFETY: as in fontdb, which maps font files the same way: a font file
    // changed on disk while mapped can make reads return garbage.
    let map = unsafe { memmap2::Mmap::map(&file).ok()? };
    let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(map);
    let mut db = Database::new();
    db.load_font_source(Source::SharedFile(path.clone(), data.clone()));
    let bytes: &[u8] = data.as_ref().as_ref();
    let faces: Vec<FaceInfo> = db
        .faces()
        .filter(|face| has_scalable_metrics(bytes, face.index))
        .cloned()
        .collect();
    release_pages(bytes);
    (!faces.is_empty()).then_some((path, faces))
}

/// Whether face `index` of a font file has a `head` table with a usable
/// units-per-em. Bitmap-only faces such as macOS's "GB18030 Bitmap" (an
/// Apple `bhed` font) have none: the shaper then computes infinite line
/// metrics, and a terminal row that falls back to such a face for one
/// character is laid out at NaN and not drawn at all.
fn has_scalable_metrics(d: &[u8], index: u32) -> bool {
    let u32_at = |o: usize| {
        d.get(o..o.checked_add(4)?)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let u16_at = |o: usize| {
        d.get(o..o.checked_add(2)?)
            .map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
    };
    let off = if d.starts_with(b"ttcf") {
        match u32_at(12 + 4 * index as usize) {
            Some(off) => off,
            None => return false,
        }
    } else {
        0
    };
    let tables = u16_at(off + 4).unwrap_or(0);
    (0..tables).any(|t| {
        let rec = off + 12 + 16 * t;
        d.get(rec..rec + 4) == Some(b"head".as_slice())
            && u32_at(rec + 8)
                .and_then(|head| u16_at(head + 18))
                .is_some_and(|upem| (16..=16384).contains(&upem))
    })
}

/// Drops the pages that parsing touched from this process's resident set,
/// except the ones cosmic-text reads from every face whenever it resolves new
/// text attributes: the collection header, the table directories and `fvar`.
/// The rest (names, cmap, metrics of hundreds of fonts never drawn) would
/// otherwise count towards RSS for the life of the process.
fn release_pages(data: &[u8]) {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn msync(addr: *mut std::ffi::c_void, len: usize, flags: i32) -> i32;
            fn getpagesize() -> i32;
        }
        const MS_INVALIDATE: i32 = 0x2;
        // SAFETY: plain libc call.
        let page = usize::try_from(unsafe { getpagesize() })
            .unwrap_or(16384)
            .max(4096);
        let pages = data.len().div_ceil(page);
        let mut keep = vec![false; pages];
        for r in header_ranges(data) {
            let end = r.end.min(data.len());
            if r.start < end {
                keep[r.start / page..=(end - 1) / page].fill(true);
            }
        }
        let mut i = 0;
        while i < pages {
            if keep[i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < pages && !keep[i] {
                i += 1;
            }
            let len = (i * page).min(data.len()) - start * page;
            // SAFETY: a page-aligned subrange of one read-only file mapping;
            // invalidating it only discards pages, which are re-read on access.
            unsafe {
                msync(
                    data.as_ptr().add(start * page).cast_mut().cast(),
                    len,
                    MS_INVALIDATE,
                )
            };
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = data;
}

/// Byte ranges of a font file's collection header, table directories and
/// `fvar` tables.
fn header_ranges(d: &[u8]) -> Vec<std::ops::Range<usize>> {
    let u32_at = |o: usize| {
        d.get(o..o + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let u16_at = |o: usize| {
        d.get(o..o + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
    };
    let mut ranges = Vec::new();
    let mut faces = Vec::new();
    if d.starts_with(b"ttcf") {
        let n = u32_at(8).unwrap_or(0).min(4096);
        ranges.push(0..12 + 4 * n);
        faces.extend((0..n).filter_map(|i| u32_at(12 + 4 * i)));
    } else {
        faces.push(0);
    }
    for off in faces {
        let tables = u16_at(off + 4).unwrap_or(0);
        ranges.push(off..off + 12 + 16 * tables);
        for t in 0..tables {
            let rec = off + 12 + 16 * t;
            if d.get(rec..rec + 4) == Some(b"fvar".as_slice())
                && let (Some(start), Some(len)) = (u32_at(rec + 8), u32_at(rec + 12))
            {
                ranges.push(start..start + len);
            }
        }
    }
    ranges
}

/// Loads the fonts the first frame needs, so the main thread finds them ready.
fn warm_up(fs: &mut FontSystem, mono: &str, size: f32) {
    let find = |fs: &FontSystem, name: &str| {
        fs.db().faces().find_map(|face| {
            face.families
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(n, _)| n.clone())
        })
    };
    let mono = find(fs, mono);
    let ui = ["Inter", ".SF NS", "System Font", "Helvetica Neue"]
        .iter()
        .find_map(|name| find(fs, name));
    let mono_family = mono.as_deref().map_or(Family::Monospace, Family::Name);
    let ui_family = ui.as_deref().map_or(Family::SansSerif, Family::Name);
    let runs = [
        (mono_family, Weight::NORMAL, "M~$%"),
        (mono_family, Weight::BOLD, "M"),
        (
            ui_family,
            Weight::MEDIUM,
            "NyX zsh · 100×30 fill 55% blur 36px 0.00 ms",
        ),
        (ui_family, Weight::NORMAL, "×"),
    ];
    for (family, weight, text) in runs {
        let mut buf = Buffer::new_empty(Metrics::new(size, (size * 1.3).ceil()));
        buf.set_text(
            text,
            &Attrs::new().family(family).weight(weight),
            Shaping::Advanced,
            None,
        );
        buf.shape_until_scroll(fs, false);
    }
}

struct Trace {
    main: Instant,
    /// Process start (exec) as Unix time in µs, when the kernel tells us.
    exec_us: Option<u64>,
    seen: Mutex<Vec<&'static str>>,
}

static TRACE: OnceLock<Option<Trace>> = OnceLock::new();

/// Call first thing in `main`.
pub fn init() {
    TRACE.get_or_init(|| {
        let on = std::env::var_os("NYX_TRACE_STARTUP").is_some_and(|v| !v.is_empty() && v != "0");
        on.then(|| Trace {
            main: Instant::now(),
            exec_us: process_start_us(),
            seen: Mutex::new(Vec::new()),
        })
    });
}

fn trace() -> Option<&'static Trace> {
    TRACE.get().and_then(Option::as_ref)
}

pub fn enabled() -> bool {
    trace().is_some()
}

/// Records a phase.
pub fn mark(phase: &str) {
    let Some(t) = trace() else { return };
    let now_us = unix_us();
    let since_main = t.main.elapsed().as_secs_f64() * 1000.0;
    let since_exec = t
        .exec_us
        .map_or(f64::NAN, |e| now_us.saturating_sub(e) as f64 / 1000.0);
    eprintln!("nyx-trace {since_exec:8.1} {since_main:8.1} {now_us} {phase}");
}

/// Records a phase the first time only.
pub fn mark_once(phase: &'static str) {
    let Some(t) = trace() else { return };
    {
        let mut seen = t.seen.lock().unwrap_or_else(|e| e.into_inner());
        if seen.contains(&phase) {
            return;
        }
        seen.push(phase);
    }
    mark(phase);
}

fn unix_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_micros() as u64)
}

/// Start time of this process from `sysctl(KERN_PROC_PID)`.
#[cfg(target_os = "macos")]
fn process_start_us() -> Option<u64> {
    use std::ffi::c_void;
    unsafe extern "C" {
        fn sysctl(
            name: *const i32,
            namelen: u32,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *const c_void,
            newlen: usize,
        ) -> i32;
    }
    // struct kinfo_proc is 648 bytes on 64-bit macOS and starts with
    // kp_proc.p_un.__p_starttime, a struct timeval { i64 sec; i32 usec }.
    let mut buf = [0u64; 81];
    let mut len = std::mem::size_of_val(&buf);
    let mib = [1, 14, 1, std::process::id() as i32]; // CTL_KERN, KERN_PROC, KERN_PROC_PID
    // SAFETY: the buffer is writable for `len` bytes and the MIB is valid.
    let rc = unsafe {
        sysctl(
            mib.as_ptr(),
            4,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null(),
            0,
        )
    };
    if rc != 0 || len < 16 {
        return None;
    }
    let sec = buf[0];
    let usec = buf[1] & 0xffff_ffff;
    Some(sec * 1_000_000 + usec)
}

#[cfg(not(target_os = "macos"))]
fn process_start_us() -> Option<u64> {
    None
}

/// Lets a window's first frame be drawn before macOS reports the window as
/// visible.
///
/// wgpu hands out no drawable while the window's occlusion state says "not
/// visible", and a window only reports "visible" about 100 ms after it is on
/// screen. wgpu finds the window through the Metal layer's delegate, or the
/// first delegate above it, so for the first frame the layer gets a stand-in
/// delegate: a view that belongs to no window. It is removed again right after
/// presenting, before Core Animation looks at the layer.
///
/// wgpu's check exists because acquiring drawables for a hidden window can
/// block for a second once they are all queued; a single frame on a fresh
/// layer cannot run into that.
#[cfg(target_os = "macos")]
pub struct Unhosted {
    layer: objc2::rc::Retained<objc2::runtime::AnyObject>,
    // Kept alive while it is the layer's (weak) delegate.
    _stand_in: objc2::rc::Retained<objc2::runtime::AnyObject>,
}

#[cfg(target_os = "macos")]
impl Unhosted {
    /// `None` if the layer already has a delegate or the surface is not a
    /// Metal one. Main thread only.
    pub fn new(surface: &wgpu::Surface) -> Option<Self> {
        use objc2::rc::Retained;
        use objc2::runtime::AnyObject;
        use objc2::{class, msg_send, msg_send_id};

        // SAFETY: only reads the layer pointer; the surface keeps the layer
        // alive, and the lock is released before wgpu takes it again.
        let layer: *mut AnyObject = unsafe {
            let hal = surface.as_hal::<wgpu::hal::api::Metal>()?;
            let guard = hal.render_layer().lock();
            object_ptr(&*guard)
        };
        // SAFETY: `layer` is a live CAMetalLayer, we are on the main thread,
        // and these are plain CALayer / NSView messages.
        unsafe {
            let layer = Retained::retain(layer)?;
            let current: Option<Retained<AnyObject>> = msg_send_id![&*layer, delegate];
            if current.is_some() {
                return None;
            }
            let stand_in: Retained<AnyObject> = msg_send_id![class!(NSView), new];
            let _: () = msg_send![&*layer, setDelegate: &*stand_in];
            Some(Self {
                layer,
                _stand_in: stand_in,
            })
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for Unhosted {
    fn drop(&mut self) {
        use objc2::msg_send;
        let none: *const objc2::runtime::AnyObject = std::ptr::null();
        // SAFETY: as in `new`; the layer is retained by us.
        unsafe {
            let _: () = msg_send![&*self.layer, setDelegate: none];
        }
    }
}

/// Raw pointer of an objc2 0.6 object (wgpu's), for use with our objc2 0.5.
#[cfg(target_os = "macos")]
fn object_ptr<T>(retained: &T) -> *mut objc2::runtime::AnyObject
where
    T: std::ops::Deref,
{
    std::ptr::from_ref::<T::Target>(&**retained)
        .cast_mut()
        .cast()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the editor command's script the way the shell would, with
    /// `editor` as the configured command line. VISUAL and EDITOR are set
    /// to something else to show they decide nothing.
    fn edit_through(shell: &str, file: &str, editor: &str) -> std::process::Output {
        edit_through_at(shell, file, None, editor)
    }

    fn edit_through_at(shell: &str, file: &str, at: Option<(usize, Option<usize>)>, editor: &str) -> std::process::Output {
        let (program, args) = edit_argv(shell, editor, &editor_args(editor, file, at));
        // Not interactive here: the test must not read the user's rc files.
        let args: Vec<&String> = args.iter().filter(|a| *a != "-i").collect();
        std::process::Command::new(program)
            .args(args)
            .env("VISUAL", "echo visual")
            .env("EDITOR", "echo editor")
            .env("ZDOTDIR", "/nonexistent")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    }

    const HOSTILE: [&str; 10] = [
        "plain.rs",
        "with space.txt",
        "quote\"double.md",
        "quote'single.md",
        "$(touch /tmp/nyx-pwned).txt",
        "`id`.txt",
        "semi;colon && rm -rf x.txt",
        "glob*?.txt",
        "back\\slash.txt",
        "new\nline.txt",
    ];

    #[test]
    fn edit_command_passes_hostile_names_as_one_argument() {
        for shell in ["/bin/zsh", "/bin/bash", "/bin/sh", "/usr/local/bin/unknown-shell"] {
            for name in HOSTILE {
                let out = edit_through(shell, name, "printf '<%s>\\n'");
                assert!(out.status.success(), "{out:?}");
                assert_eq!(String::from_utf8_lossy(&out.stdout), format!("<{name}>\n"), "{shell}");
            }
            // A leading dash is not an option.
            let out = edit_through(shell, "-rf.txt", "printf '<%s>\\n'");
            assert_eq!(String::from_utf8_lossy(&out.stdout), "<./-rf.txt>\n", "{shell}");
        }
        assert!(!Path::new("/tmp/nyx-pwned").exists());
    }

    #[test]
    fn external_editors_get_the_line_in_their_own_form() {
        let at = Some((12, Some(5)));
        let args = |editor: &str, file: &str| editor_args(editor, file, at);
        assert_eq!(args("nvim", "a.rs"), ["+12", "a.rs"]);
        assert_eq!(args("/opt/homebrew/bin/vim -p", "a.rs"), ["+12", "a.rs"]);
        assert_eq!(args("nvim-0.10", "a.rs"), ["+12", "a.rs"]);
        // Those that count columns otherwise get the line alone.
        assert_eq!(args("nano", "a.rs"), ["+12", "a.rs"]);
        assert_eq!(args("emacs -nw", "a.rs"), ["+12", "a.rs"]);
        assert_eq!(args("hx", "a.rs"), ["a.rs:12:5"]);
        assert_eq!(args("zed --wait", "a.rs"), ["a.rs:12:5"]);
        assert_eq!(args("code --wait", "a.rs"), ["--goto", "a.rs:12:5"]);
        assert_eq!(args("micro", "a.rs"), ["+12", "a.rs"]);
        assert_eq!(args("kak", "a.rs"), ["+12", "a.rs"]);
        assert_eq!(args("subl -w", "a.rs"), ["a.rs:12:5"]);
        assert_eq!(args("/usr/local/bin/cursor", "a.rs"), ["--goto", "a.rs:12:5"]);
        assert_eq!(args("pico", "a.rs"), ["+12", "a.rs"]);
        // Without a column, the line alone in each form.
        assert_eq!(editor_args("nano", "a.rs", Some((12, None))), ["+12", "a.rs"]);
        assert_eq!(editor_args("kak", "a.rs", Some((12, None))), ["+12", "a.rs"]);
        assert_eq!(editor_args("hx", "+a.rs", Some((12, None))), ["./+a.rs:12"]);
        // Unknown editors get the file alone, and so does every editor
        // without a line.
        assert_eq!(args("ed", "a.rs"), ["a.rs"]);
        assert_eq!(args("myeditor", "a.rs"), ["a.rs"]);
        assert_eq!(editor_args("nvim", "a.rs", None), ["a.rs"]);
        // Names that read as options or commands.
        assert_eq!(args("vim", "-rf.txt"), ["+12", "./-rf.txt"]);
        assert_eq!(args("vim", "+qa!"), ["+12", "./+qa!"]);
        assert_eq!(editor_args("vim", "+qa!", None), ["./+qa!"]);
        assert_eq!(args("zed", "-x"), ["./-x:12:5"]);
        // Through the shell, hostile names stay one argument.
        for shell in ["/bin/zsh", "/bin/sh"] {
            for name in HOSTILE.into_iter().chain(["a.rs:12"]) {
                let out = edit_through_at(shell, name, at, "printf '<%s>\\n'");
                assert_eq!(String::from_utf8_lossy(&out.stdout), format!("<{name}>\n"), "{shell}");
            }
            let (program, args) = edit_argv(shell, "vim", &editor_args("vim", "$(touch /tmp/nyx-pwned)", at));
            assert_eq!(program, shell);
            assert_eq!(args[args.len() - 2..], ["+12", "$(touch /tmp/nyx-pwned)"]);
        }
        assert!(!Path::new("/tmp/nyx-pwned").exists());
    }

    #[test]
    fn vs_code_gets_the_column_in_utf16_units() {
        let dir = std::env::temp_dir().join(format!("nyx-utf16-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "\u{FEFF}é needle\nx😀é needle\n").unwrap();
        // Characters before the match: "é " on line 1 (after the mark),
        // "x😀é " on line 2, where 😀 is two units.
        assert_eq!(utf16_column(&file, 1, 3), Some(3));
        assert_eq!(utf16_column(&file, 2, 5), Some(6));
        assert_eq!(utf16_column(&file, 3, 1), None);
        assert_eq!(utf16_column(&dir.join("none"), 1, 1), None);
        assert!(counts_utf16("/usr/local/bin/code --wait") && counts_utf16("cursor") && !counts_utf16("hx"));
        let cfg = Config { finder: crate::config::Finder { editor: Some("code --wait".into()) }, ..Default::default() };
        let reach = Reach { socket: None, exe: None };
        let args = |at| {
            let cmd = edit_command(&cfg, editor(&cfg), dir.clone(), "a.txt", at, &reach, 1);
            cmd.get_args().iter().map(|a| a.to_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        assert!(args(Some((2, Some(5)).into())).ends_with(&["--goto".into(), "a.txt:2:6".into()]));
        // A line it cannot read: the line alone.
        assert!(args(Some((9, Some(5)).into())).ends_with(&["--goto".into(), "a.txt:9".into()]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_builtin_editor_gets_the_line_as_an_option() {
        let cfg = Config::default();
        let reach = Reach { socket: None, exe: Some("/Applications/NyX.app/Contents/MacOS/nyx".into()) };
        for name in HOSTILE.into_iter().chain(["-rf.txt", "--", "-", "a.rs:12", "+3"]) {
            let cmd = edit_command(&cfg, editor(&cfg), "/tmp/root".into(), name, Some((7, Some(2)).into()), &reach, 1);
            let args: Vec<_> = cmd.get_args().iter().map(|a| a.to_str().unwrap()).collect();
            assert_eq!(args, ["edit", "+7:2", "--", name]);
        }
        let cmd = edit_command(&cfg, editor(&cfg), "/tmp/root".into(), "a.rs", None, &reach, 1);
        let args: Vec<_> = cmd.get_args().iter().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(args, ["edit", "--", "a.rs"]);
    }

    #[test]
    fn edit_command_reports_a_missing_editor() {
        let out = edit_through("/bin/sh", "a.txt", "no-such-editor-nyx --wait");
        assert_eq!(out.status.code(), Some(127));
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("cannot find the editor: no-such-editor-nyx --wait"), "{text}");
        assert!(text.contains("[finder] editor"), "{text}");
    }

    #[test]
    fn edit_command_runs_the_configured_editor_only() {
        let out = edit_through("/bin/sh", "a.txt", "echo configured");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "configured a.txt\n");
        let mut cfg = Config::default();
        cfg.finder.editor = Some("echo configured".into());
        assert_eq!(editor(&cfg), Editor::External);
        let cmd = edit_command(&cfg, editor(&cfg), "/tmp".into(), "a.txt", None, &Reach::default(), 1);
        let args: Vec<_> = cmd.get_args().iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args[args.len() - 2..], ["echo configured", "a.txt"]);
        // A pane restored from NyX's own editor gets it back.
        let cmd = edit_command(&cfg, Editor::Builtin, "/tmp".into(), "a.txt", Some((3, Some(2)).into()), &Reach::default(), 1);
        assert_eq!(cmd.get_program(), std::env::current_exe().ok().as_deref().map(Path::as_os_str));
        let args: Vec<_> = cmd.get_args().iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["edit", "+3:2", "--", "a.txt"]);
        // The lines of a review are for that one alone.
        let lines = Reviewed { start: 3, end: 5, digest: 0xab };
        let at = Some(At { line: 3, col: None, reviewed: Some(lines) });
        let args = |editor| {
            let cmd = edit_command(&cfg, editor, "/tmp".into(), "a.txt", at, &Reach::default(), 1);
            cmd.get_args().iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        assert_eq!(args(Editor::Builtin), ["edit", "--reviewed", "3-5:00000000000000ab", "+3", "--", "a.txt"]);
        assert!(!args(Editor::External).iter().any(|a| a.contains("reviewed")));
    }

    #[test]
    fn edit_command_opens_at_a_line_and_column() {
        let args = |cmd: nyx_pty::Command| -> Vec<String> {
            cmd.get_args().iter().map(|a| a.to_string_lossy().into_owned()).collect()
        };
        let cfg = Config::default();
        let reach = Reach::default();
        let cmd = edit_command(&cfg, editor(&cfg), "/tmp".into(), "$(x) a.rs", Some((12, Some(5)).into()), &reach, 1);
        assert_eq!(args(cmd), ["edit", "+12:5", "--", "$(x) a.rs"]);
        let cmd = edit_command(&cfg, editor(&cfg), "/tmp".into(), "-a.rs", Some((3, None).into()), &reach, 1);
        assert_eq!(args(cmd), ["edit", "+3", "--", "-a.rs"]);
        // Other editors: the way each takes a position, if known.
        let e = |editor: &str, at| editor_args(editor, "a b.rs", at);
        assert_eq!(e("vim", Some((12, Some(5)))), ["+12", "a b.rs"]);
        assert_eq!(e("/usr/local/bin/nvim -p", Some((12, None))), ["+12", "a b.rs"]);
        assert_eq!(e("nano", Some((12, Some(5)))), ["+12", "a b.rs"]);
        assert_eq!(e("emacsclient -t", Some((12, Some(5)))), ["+12", "a b.rs"]);
        assert_eq!(e("code --wait", Some((12, Some(5)))), ["--goto", "a b.rs:12:5"]);
        assert_eq!(e("subl -w", Some((12, None))), ["a b.rs:12"]);
        assert_eq!(e("ed", Some((12, Some(5)))), ["a b.rs"]);
        assert_eq!(e("vim", None), ["a b.rs"]);
        assert_eq!(editor_args("code", "-x.rs", Some((1, None))), ["--goto", "./-x.rs:1"]);
        // Through the shell, hostile names stay one argument.
        let dir = std::env::temp_dir().join(format!("nyx-startup-code-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let code = dir.join("code");
        std::fs::write(&code, "#!/bin/sh\nprintf '<%s>\\n' \"$@\"\n").unwrap();
        std::fs::set_permissions(&code, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        for name in HOSTILE {
            let out = edit_through_at("/bin/sh", name, Some((7, Some(2))), code.to_str().unwrap());
            assert_eq!(String::from_utf8_lossy(&out.stdout), format!("<--goto>\n<{name}:7:2>\n"), "{out:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
        assert!(!Path::new("/tmp/nyx-pwned").exists());
    }

    #[test]
    fn the_editor_binary_is_one_that_exists() {
        let here = std::env::current_exe().unwrap();
        let gone = Path::new("/nonexistent/NyX.app/Contents/MacOS/nyx");
        assert_eq!(builtin_editor_exe(Some(&here), Some(gone)), here);
        assert_eq!(builtin_editor_exe(Some(gone), Some(&here)), here);
        // Neither exists: the remembered one, to say what failed.
        assert_eq!(builtin_editor_exe(Some(gone), None), gone);
        assert_eq!(builtin_editor_exe(None, None), Path::new("nyx"));
    }

    #[test]
    fn edit_command_runs_nyx_edit_by_default() {
        let cfg = Config::default();
        assert_eq!(editor(&cfg), Editor::Builtin);
        // A binary that is there on any machine: one that is gone falls
        // back to this process's own.
        let exe = Path::new("/bin/ls");
        let reach = Reach { socket: None, exe: Some(exe.into()) };
        for name in HOSTILE.into_iter().chain(["-rf.txt", "--", "-"]) {
            let cmd = edit_command(&cfg, editor(&cfg), "/tmp/root".into(), name, None, &reach, 1);
            assert_eq!(cmd.get_program(), Some(exe.as_os_str()));
            let args: Vec<_> = cmd.get_args().iter().map(|a| a.to_str().unwrap()).collect();
            assert_eq!(args, ["edit", "--", name]);
            assert_eq!(cmd.get_cwd(), Some(Path::new("/tmp/root")));
        }
        // Without the socket's binary, this one.
        let cmd = edit_command(&cfg, editor(&cfg), "/tmp".into(), "a.txt", None, &Reach::default(), 1);
        assert_eq!(cmd.get_program(), std::env::current_exe().ok().as_deref().map(Path::as_os_str));
    }

    #[test]
    fn web_command_runs_what_holds_a_web_pane() {
        let exe = Path::new("/bin/ls");
        let reach = Reach { socket: None, exe: Some(exe.into()) };
        let cmd = web_command(&Config::default(), Some("/tmp/root".into()), &reach, 1);
        assert_eq!(cmd.get_program(), Some(exe.as_os_str()));
        let args: Vec<_> = cmd.get_args().iter().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(args, crate::cli::WEB_PANE);
        assert_eq!(cmd.get_cwd(), Some(Path::new("/tmp/root")));
    }

    #[test]
    fn view_command_runs_nyx_view() {
        let cfg = Config::default();
        let exe = Path::new("/bin/ls");
        let reach = Reach { socket: None, exe: Some(exe.into()) };
        for name in HOSTILE.into_iter().chain(["-rf.png", "--", "a b#?.png"]) {
            let cmd = view_command(&cfg, "/tmp/root".into(), name, &reach, 1);
            assert_eq!(cmd.get_program(), Some(exe.as_os_str()));
            let args: Vec<_> = cmd.get_args().iter().map(|a| a.to_str().unwrap()).collect();
            assert_eq!(args, ["view", "--", name]);
            assert_eq!(cmd.get_cwd(), Some(Path::new("/tmp/root")));
        }
    }

    #[test]
    fn same_faces_as_font_system_new() {
        let ours = load_fonts();
        let theirs = FontSystem::new();
        let key = |f: &FaceInfo| {
            let path = match &f.source {
                Source::File(p) | Source::SharedFile(p, _) => p.clone(),
                Source::Binary(_) => PathBuf::new(),
            };
            (
                path,
                f.index,
                f.families.clone(),
                f.post_script_name.clone(),
                f.weight,
            )
        };
        // Less the faces without scalable metrics, and the unusable ones,
        // which are left out.
        let scalable = |f: &&FaceInfo| match &f.source {
            Source::File(p) | Source::SharedFile(p, _) => {
                std::fs::read(p).is_ok_and(|d| has_scalable_metrics(&d, f.index))
            }
            Source::Binary(_) => true,
        };
        let a: Vec<_> = ours.db().faces().map(key).collect();
        let b: Vec<_> = theirs.db().faces().filter(scalable).filter(|f| usable(f)).map(key).collect();
        assert_eq!(a.len(), b.len());
        assert!(a == b, "face order differs");
        assert_eq!(ours.locale(), theirs.locale());
        assert!(
            ours.db()
                .faces()
                .all(|f| matches!(f.source, Source::SharedFile(..)))
        );
    }

    #[test]
    fn bitmap_only_faces_are_left_out() {
        // A face whose `head` says 1 unit per em, and one with no `head`.
        let mut font = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        font.extend_from_slice(b"head");
        font.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 28, 0, 0, 0, 54]);
        font.resize(28 + 54, 0);
        font[28 + 19] = 1;
        assert!(!has_scalable_metrics(&font, 0));
        font[28 + 18..28 + 20].copy_from_slice(&2048u16.to_be_bytes());
        assert!(has_scalable_metrics(&font, 0));
        font[12..16].copy_from_slice(b"bhed");
        assert!(!has_scalable_metrics(&font, 0));
    }

    /// On random lines (ASCII, accents,
    /// CJK, astral emoji, tabs, a ZWJ sequence) with LF or CRLF endings and
    /// a byte order mark, the UTF-16 column of every character column in
    /// the line is the UTF-16 length of the characters before it, plus 1,
    /// and the end of the file or a column of 0 give None.
    #[test]
    fn utf16_column_matches_the_characters_before() {
        let dir = std::env::temp_dir().join(format!("nyx-utf16-column-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.txt");
        let pieces = ["a", "Z", " ", "\t", "é", "e\u{301}", "中", "😀", "👩\u{200D}💻", "\u{FFFD}", "𝔸"];
        let mut seed: u64 = 0xdead_beef_cafe_f00d;
        let mut rnd = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for round in 0..60 {
            let lines: Vec<String> =
                (0..1 + rnd(4)).map(|_| (0..rnd(12)).map(|_| pieces[rnd(pieces.len())]).collect()).collect();
            let eol = if round % 2 == 0 { "\n" } else { "\r\n" };
            let bom = round % 3 == 0;
            let mut text = String::new();
            if bom {
                text.push('\u{FEFF}');
            }
            for l in &lines {
                text.push_str(l);
                text.push_str(eol);
            }
            std::fs::write(&file, &text).unwrap();
            for (i, l) in lines.iter().enumerate() {
                let chars: Vec<char> = l.chars().collect();
                for col in 1..=chars.len() + 1 {
                    let want = chars[..col - 1].iter().map(|c| c.len_utf16()).sum::<usize>() + 1;
                    assert_eq!(utf16_column(&file, i + 1, col), Some(want), "{text:?} line {} col {col}", i + 1);
                }
                assert_eq!(utf16_column(&file, i + 1, 0), None);
            }
            assert_eq!(utf16_column(&file, lines.len() + 2, 1), None, "{text:?}");
            assert_eq!(utf16_column(&file, 0, 1), None);
        }
        // Not UTF-8 (Latin-1 "café"): one unit per bad byte, as a UTF-8
        // decoder that replaces each one shows it.
        std::fs::write(&file, b"caf\xe9 x\n").unwrap();
        assert_eq!(utf16_column(&file, 1, 6), Some(6));
        // A directory or FIFO is not read.
        assert_eq!(utf16_column(&dir, 1, 1), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A line past the read limit is not read; a line cut short by it gives
    /// a column only when the characters before it were all read.
    #[test]
    fn utf16_column_reads_only_the_start_of_a_huge_file() {
        let dir = std::env::temp_dir().join(format!("nyx-utf16-huge-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("big.txt");
        let limit = COLUMN_READ as usize;
        let mut text = vec![b'x'; limit + 10];
        text[3] = b'\n';
        std::fs::write(&file, &text).unwrap();
        assert_eq!(utf16_column(&file, 1, 3), Some(3));
        assert_eq!(utf16_column(&file, 2, 5), Some(5));
        assert_eq!(utf16_column(&file, 2, limit), None);
        text[limit + 2] = b'\n';
        std::fs::write(&file, &text).unwrap();
        assert_eq!(utf16_column(&file, 3, 1), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_editor_is_known_by_its_program_name() {
        for (line, name) in [
            ("code --wait", "code"),
            ("/usr/local/bin/code --wait", "code"),
            ("env X=1 code -w", "code"),
            ("/usr/bin/env -u TERM -i X=1 cursor", "cursor"),
            ("EDITOR_X=1 hx", "hx"),
            ("'/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code' --wait", "code"),
            ("\"/Applications/My Apps/code\" -w", "code"),
            ("/Applications/Sublime\\ Text.app/Contents/SharedSupport/bin/subl -w", "subl"),
            ("", ""),
            ("env", ""),
        ] {
            assert_eq!(editor_name(line), name, "{line}");
        }
        assert!(counts_utf16("env ELECTRON_RUN_AS_NODE= code --wait"));
        assert_eq!(editor_args("env X=1 vim", "a.rs", Some((3, Some(2)))), ["+3", "a.rs"]);
    }
}
