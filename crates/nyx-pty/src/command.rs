//! What to run in a new PTY: program, arguments, environment, directory and
//! how a login shell is started.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString, OsStr, OsString};
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// How the user's shell becomes a login shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Login {
    /// Exec the shell directly with argv[0] prefixed by `-`, which is how
    /// shells recognise a login shell. The default: no extra process, no
    /// setuid helper, and about 30-45 ms faster to the first output.
    Direct,
    /// Start the shell through `/usr/bin/login -flp $USER`, like Terminal.app.
    /// This records the session in utmpx (so `who`, `w` and `last` list it)
    /// and prints the "Last login" line unless `~/.hushlogin` exists.
    Wrapper,
    /// Run the program as given, without making it a login shell.
    None,
}

/// A program to start in a PTY. With no program set, the user's shell is
/// started as a login shell (see [`Login`]).
#[derive(Clone, Debug)]
pub struct Command {
    program: Option<OsString>,
    args: Vec<OsString>,
    login: Login,
    cwd: Option<PathBuf>,
    env: BTreeMap<OsString, Option<OsString>>,
    term: OsString,
    term_program: Option<(OsString, Option<OsString>)>,
    locale_fallback: Option<OsString>,
}

impl Default for Command {
    fn default() -> Self {
        Self::shell()
    }
}

impl Command {
    /// The user's login shell (`$SHELL`, else the password database), started
    /// as a login shell in the home directory.
    pub fn shell() -> Self {
        Self {
            program: None,
            args: Vec::new(),
            login: Login::Direct,
            cwd: None,
            env: BTreeMap::new(),
            term: "xterm-256color".into(),
            term_program: Some(("Nyx".into(), None)),
            locale_fallback: Some(default_locale_fallback().into()),
        }
    }

    /// `program` with no arguments yet, not as a login shell.
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: Some(program.into()),
            login: Login::None,
            ..Self::shell()
        }
    }

    /// Parses a configured shell line such as `"/opt/homebrew/bin/fish -l"`
    /// or `zsh -c 'tmux new -A -s main'`: split into words the way a shell
    /// does (single and double quotes, backslash escapes), the first word is
    /// the program. An absolute program path that contains spaces may also be
    /// written unquoted. The program is run as written, not made a login
    /// shell (pass `-l` for that). `None` when the line has no words.
    pub fn from_line(line: &str) -> Option<Self> {
        let mut words = split_words(line);
        if words.is_empty() {
            return None;
        }
        // `/Applications/My Tools/bin/fish -l`: the program is the shortest
        // run of leading words that names an existing file.
        if words[0].starts_with('/') && !Path::new(&words[0]).is_file() {
            for n in 2..=words.len() {
                let joined = words[..n].join(" ");
                if Path::new(&joined).is_file() {
                    words.splice(..n, [joined]);
                    break;
                }
            }
        }
        Self::from_argv(&words)
    }

    /// The program and its arguments as separate words (the array form of
    /// the `shell` setting). `None` when `argv` is empty.
    pub fn from_argv<S: AsRef<OsStr>>(argv: &[S]) -> Option<Self> {
        let (program, args) = argv.split_first()?;
        let mut cmd = Self::new(program.as_ref());
        cmd.args.extend(args.iter().map(|a| a.as_ref().to_os_string()));
        Some(cmd)
    }

    /// Sets the locale a shell gets when the environment names none, from
    /// the system's locale identifier (`en-US`, `vi_VN`, `zh-Hans-CN`): it
    /// becomes `LANG=<lang>_<REGION>.UTF-8` when the system has such a
    /// locale, as Terminal.app does. Without one, or with `None`, only the
    /// character set is chosen (`LC_CTYPE=C.UTF-8`, else `UTF-8`).
    pub fn system_locale(&mut self, id: Option<&str>) -> &mut Self {
        let name = id.and_then(|id| locale_name(id, |name| locale_dir().join(name).is_dir()));
        self.locale_fallback = Some(name.map_or_else(|| default_locale_fallback().into(), OsString::from));
        self
    }

    pub fn arg(&mut self, arg: impl Into<OsString>) -> &mut Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I: IntoIterator<Item = S>, S: Into<OsString>>(&mut self, args: I) -> &mut Self {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// The program, `None` for the user's shell.
    pub fn get_program(&self) -> Option<&OsStr> {
        self.program.as_deref()
    }

    /// The arguments given so far.
    pub fn get_args(&self) -> &[OsString] {
        &self.args
    }

    /// The working directory, if set.
    pub fn get_cwd(&self) -> Option<&Path> {
        self.cwd.as_deref()
    }

    /// How the program is made a login shell. For an explicit program,
    /// `Direct` and `Wrapper` run that program as the login shell.
    pub fn login(&mut self, login: Login) -> &mut Self {
        self.login = login;
        self
    }

    /// Working directory. When unset, or not a directory at spawn time, the
    /// home directory is used.
    pub fn cwd(&mut self, dir: impl Into<PathBuf>) -> &mut Self {
        self.cwd = Some(dir.into());
        self
    }

    pub fn env(&mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> &mut Self {
        self.env.insert(key.into(), Some(value.into()));
        self
    }

    pub fn env_remove(&mut self, key: impl Into<OsString>) -> &mut Self {
        self.env.insert(key.into(), None);
        self
    }

    /// `TERM` for the child; `xterm-256color` by default.
    pub fn term(&mut self, term: impl Into<OsString>) -> &mut Self {
        self.term = term.into();
        self
    }

    /// `TERM_PROGRAM` and `TERM_PROGRAM_VERSION`; `Nyx` with no version by
    /// default. `None` passes on whatever the parent environment has.
    pub fn term_program(&mut self, name: Option<(&str, Option<&str>)>) -> &mut Self {
        self.term_program = name.map(|(n, v)| (n.into(), v.map(Into::into)));
        self
    }

    /// Everything `posix_spawn` needs, resolved now (user, shell, home,
    /// directory, environment).
    pub(crate) fn prepare(&self) -> io::Result<Prepared> {
        let user = User::current();
        let program: OsString = match &self.program {
            Some(p) => p.clone(),
            None => user.shell.clone().into(),
        };
        let name = Path::new(&program)
            .file_name()
            .unwrap_or(program.as_os_str())
            .to_os_string();
        let mut argv0 = name.clone();
        if self.login != Login::None {
            argv0 = OsString::from("-");
            argv0.push(&name);
        }

        let (path, argv) = match self.login {
            Login::Wrapper => {
                // `login -l` skips its own `-` prefix (and the chdir to
                // $HOME), so a helper zsh execs the shell under the `-name`
                // argv[0]. The shell path and arguments travel as positional
                // parameters: nothing is ever spliced into the script.
                let hush = Path::new(&user.home).join(".hushlogin").exists();
                let mut argv: Vec<OsString> = vec![
                    "login".into(),
                    if hush { "-qflp" } else { "-flp" }.into(),
                    user.name.clone().into(),
                    "/bin/zsh".into(),
                    "-fc".into(),
                    r#"exec -a "$0" "$@""#.into(),
                    argv0,
                    program.clone(),
                ];
                argv.extend(self.args.iter().cloned());
                (OsString::from("/usr/bin/login"), argv)
            }
            Login::Direct | Login::None => {
                let mut argv = vec![argv0];
                argv.extend(self.args.iter().cloned());
                (program.clone(), argv)
            }
        };

        // Not checked here: a stat of a directory on a network volume whose
        // server is gone can block for a long time. The child's chdir
        // decides, falling back to `home`.
        let cwd = self.cwd.clone().unwrap_or_else(|| PathBuf::from(&user.home));

        let env = self.environment(&user);
        let search_path = !path.as_bytes().contains(&b'/');
        let search = if search_path {
            program_dirs(env.get(OsStr::new("PATH")).map(OsString::as_os_str), &user.home)
        } else {
            Vec::new()
        };
        Ok(Prepared {
            search_path,
            search,
            path: cstring(path)?,
            argv: argv.into_iter().map(cstring).collect::<io::Result<_>>()?,
            env: env
                .into_iter()
                .map(|(k, v)| {
                    let mut kv = k;
                    kv.push("=");
                    kv.push(v);
                    cstring(kv)
                })
                .collect::<io::Result<_>>()?,
            cwd: cstring(cwd.into_os_string())?,
            home: cstring(user.home.clone().into())?,
        })
    }

    fn environment(&self, user: &User) -> BTreeMap<OsString, OsString> {
        let mut env: BTreeMap<OsString, OsString> = std::env::vars_os().collect();
        // When NyX itself was started from a terminal (or tmux), sizes and
        // that terminal's identity would mislead programs and shell
        // integrations running in ours.
        //
        // The same goes for the session of an editor or coding agent NyX was
        // started from: `claude` refuses to start inside what looks like
        // another Claude Code session, and `GIT_EDITOR=true` makes `git
        // commit` give up. Variables set in `[env]` are applied after this.
        env.retain(|k, _| !is_session_variable(k.as_bytes()));
        env.insert("TERM".into(), self.term.clone());
        env.insert("COLORTERM".into(), "truecolor".into());
        if let Some((name, version)) = &self.term_program {
            env.insert("TERM_PROGRAM".into(), name.clone());
            if let Some(v) = version {
                env.insert("TERM_PROGRAM_VERSION".into(), v.clone());
            }
        }
        env.entry("USER".into())
            .or_insert_with(|| user.name.clone().into());
        env.entry("LOGNAME".into())
            .or_insert_with(|| user.name.clone().into());
        env.entry("HOME".into())
            .or_insert_with(|| user.home.clone().into());
        env.entry("SHELL".into())
            .or_insert_with(|| user.shell.clone().into());
        if let Some(locale) = &self.locale_fallback {
            let set = |k: &str| env.get(OsStr::new(k)).is_some_and(|v| !v.is_empty());
            if !set("LC_ALL") && !set("LC_CTYPE") && !set("LANG") {
                let key = if locale.as_bytes().contains(&b'_') {
                    "LANG"
                } else {
                    "LC_CTYPE"
                };
                env.insert(key.into(), locale.clone());
            }
        }
        for (k, v) in &self.env {
            match v {
                Some(v) => env.insert(k.clone(), v.clone()),
                None => env.remove(k),
            };
        }
        // `KEY=value` cannot carry a key that is empty, holds `=` (the child
        // would see another key and value) or NUL: such variables are left
        // out rather than failing the spawn or passing something else on.
        env.retain(|k, _| {
            let k = k.as_bytes();
            !k.is_empty() && !k.contains(&b'=') && !k.contains(&0)
        });
        env
    }
}

/// Variables that belong to the terminal, editor or agent session NyX was
/// started from, not to the user: none of them is right in a new shell.
const SESSION_VARIABLES: &[&str] = &[
    // Sizes and the identity of another terminal.
    "LINES",
    "COLUMNS",
    "TERM_SESSION_ID",
    "TERM_PROGRAM_VERSION",
    "WINDOWID",
    "VTE_VERSION",
    "TMUX",
    "TMUX_PANE",
    "STY",
    "TERMINAL_EMULATOR",
    "INSIDE_EMACS",
    "ZED_TERM",
    "KONSOLE_VERSION",
    // Coding agents.
    "CLAUDECODE",
    "AI_AGENT",
    "CURSOR_TRACE_ID",
    // Editors that set themselves up as git's editor or credential helper.
    "GIT_EDITOR",
    "GIT_ASKPASS",
    "SSH_ASKPASS",
    "NVIM",
    "VIM",
    "VIMRUNTIME",
    "MYVIMRC",
    // `cargo run`.
    "CARGO",
    "CARGO_MANIFEST_DIR",
    "CARGO_MANIFEST_PATH",
    "CARGO_PRIMARY_PACKAGE",
    "CARGO_CRATE_NAME",
    "CARGO_BIN_NAME",
    // The launching shell's own state; the new shell sets its own.
    "SHLVL",
    "OLDPWD",
    "PWD",
    "_",
    "__CFBundleIdentifier",
    "XPC_SERVICE_NAME",
];

/// Prefixes of such variables.
const SESSION_PREFIXES: &[&str] = &[
    "GHOSTTY_",
    "ITERM_",
    "KITTY_",
    "ALACRITTY_",
    "WEZTERM_",
    "WARP_",
    "LC_TERMINAL",
    "CLAUDE_CODE_",
    "CODEX_SANDBOX",
    "NVIM_",
    "VSCODE_",
    "CARGO_PKG_",
    "__INTELLIJ_",
];

fn is_session_variable(key: &[u8]) -> bool {
    SESSION_VARIABLES.iter().any(|v| v.as_bytes() == key)
        || SESSION_PREFIXES.iter().any(|p| key.starts_with(p.as_bytes()))
}

/// Where the system keeps its locales.
fn locale_dir() -> &'static Path {
    Path::new("/usr/share/locale")
}

/// `LC_CTYPE` value that selects UTF-8 without choosing a language:
/// `C.UTF-8`, which Linux hosts reached over ssh also have; on macOS before
/// it had one, the macOS-only `UTF-8`.
fn default_locale_fallback() -> &'static str {
    if !cfg!(target_os = "macos") || locale_dir().join("C.UTF-8").is_dir() {
        "C.UTF-8"
    } else {
        "UTF-8"
    }
}

/// `<lang>_<REGION>.UTF-8` for a locale identifier such as `en-US`,
/// `de_AT`, `zh-Hans-CN` or `en-VN`, if `exists` knows it. A language whose
/// region has no locale of its own gets the language's main one (`en_US`,
/// `de_DE`, ...).
fn locale_name(id: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    let id = id.split(['.', '@']).next()?;
    let mut parts = id.split(['-', '_']).filter(|p| !p.is_empty());
    let lang = parts.next()?.to_ascii_lowercase();
    if !(2..=3).contains(&lang.len()) || !lang.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let region = parts
        .find(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase);
    let main = match lang.as_str() {
        "en" => "US".to_string(),
        "zh" => "CN".to_string(),
        "ja" => "JP".to_string(),
        "ko" => "KR".to_string(),
        "sv" => "SE".to_string(),
        "da" => "DK".to_string(),
        "cs" => "CZ".to_string(),
        "uk" => "UA".to_string(),
        "el" => "GR".to_string(),
        "he" => "IL".to_string(),
        "nb" | "no" => "NO".to_string(),
        "vi" => "VN".to_string(),
        other => other.to_ascii_uppercase(),
    };
    region
        .into_iter()
        .chain([main])
        .map(|region| format!("{lang}_{region}.UTF-8"))
        .find(|name| exists(name))
}

/// Where to find a program given by name: the `PATH` the child gets, then
/// what a login shell would have (`/etc/paths`, `/etc/paths.d`, as
/// `path_helper` reads them) and common install locations. Started from the
/// Dock, the app's own `PATH` is only `/usr/bin:/bin:/usr/sbin:/sbin`, which
/// misses shells installed with Homebrew or Nix.
fn program_dirs(path: Option<&OsStr>, home: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = path.map(|p| std::env::split_paths(p).collect()).unwrap_or_default();
    let mut lines = |file: &Path| {
        if let Ok(text) = std::fs::read_to_string(file) {
            dirs.extend(text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(PathBuf::from));
        }
    };
    lines(Path::new("/etc/paths"));
    if let Ok(entries) = std::fs::read_dir("/etc/paths.d") {
        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        files.sort();
        for file in files {
            lines(&file);
        }
    }
    let home = Path::new(home);
    dirs.extend(
        [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/run/current-system/sw/bin",
            "/nix/var/nix/profiles/default/bin",
            "/opt/local/bin",
        ]
        .map(PathBuf::from),
    );
    dirs.extend([".nix-profile/bin", ".local/bin", ".cargo/bin"].map(|d| home.join(d)));
    if dirs.is_empty() {
        dirs.extend(["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(PathBuf::from));
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| d.is_absolute() && seen.insert(d.clone()));
    dirs
}

/// `line` split into words as a POSIX shell would, without expansions:
/// whitespace separates words, single quotes keep everything, double quotes
/// keep everything but `\"`, `\\`, `\$` and `` \` ``, and a backslash
/// outside quotes takes the next character as it is. A quote left open
/// runs to the end of the line.
fn split_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    word.push(c);
                }
            }
            '"' => {
                in_word = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some(n @ ('"' | '\\' | '$' | '`')) => word.push(n),
                            Some('\n') => {}
                            Some(n) => {
                                word.push('\\');
                                word.push(n);
                            }
                            None => word.push('\\'),
                        },
                        c => word.push(c),
                    }
                }
            }
            '\\' => {
                in_word = true;
                match chars.next() {
                    Some('\n') => {}
                    Some(n) => word.push(n),
                    None => word.push('\\'),
                }
            }
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    if in_word {
        words.push(word);
    }
    words
}

fn cstring(s: OsString) -> io::Result<CString> {
    CString::new(s.into_vec())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL byte in command"))
}

/// A command resolved to C strings, ready for `posix_spawn`.
pub(crate) struct Prepared {
    pub path: CString,
    pub search_path: bool,
    /// Where to look for `path` when `search_path`, in order.
    pub search: Vec<PathBuf>,
    pub argv: Vec<CString>,
    pub env: Vec<CString>,
    pub cwd: CString,
    /// Where the child goes when it cannot change to `cwd`.
    pub home: CString,
}

/// The user running this process.
struct User {
    name: String,
    home: String,
    shell: String,
}

impl User {
    fn current() -> Self {
        let pw = passwd_entry();
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let name = var("USER")
            .or_else(|| pw.as_ref().map(|p| p.0.clone()))
            .unwrap_or_else(|| "root".into());
        let home = var("HOME")
            .or_else(|| pw.as_ref().map(|p| p.1.clone()))
            .unwrap_or_else(|| "/".into());
        let shell = var("SHELL")
            .or_else(|| pw.as_ref().map(|p| p.2.clone()))
            .unwrap_or_else(|| {
                if cfg!(target_os = "macos") {
                    "/bin/zsh"
                } else {
                    "/bin/sh"
                }
                .into()
            });
        Self { name, home, shell }
    }
}

/// (name, home, shell) of the current uid from the password database.
fn passwd_entry() -> Option<(String, String, String)> {
    let mut buf = vec![0 as libc::c_char; 4096];
    // SAFETY: all-zero is a valid `passwd` (null pointers, zero ids).
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: `pw`, `buf` and `out` are valid for the call; on success the
    // strings in `pw` point into `buf`, which outlives their use below.
    let ret = unsafe {
        libc::getpwuid_r(
            libc::getuid(),
            &mut pw,
            buf.as_mut_ptr(),
            buf.len(),
            &mut out,
        )
    };
    if ret != 0 || out.is_null() {
        return None;
    }
    let s = |p: *const libc::c_char| {
        // SAFETY: non-null fields of a successful getpwuid_r are NUL terminated.
        (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
    };
    Some((s(pw.pw_name)?, s(pw.pw_dir)?, s(pw.pw_shell)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(cmd: &Command) -> Vec<String> {
        cmd.prepare()
            .unwrap()
            .argv
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn direct_login_prefixes_argv0() {
        let mut cmd = Command::new("/bin/zsh");
        cmd.login(Login::Direct).arg("-f");
        assert_eq!(argv(&cmd), ["-zsh", "-f"]);
    }

    #[test]
    fn plain_command_keeps_argv0() {
        let cmd = Command::from_line("/opt/homebrew/bin/fish -l").unwrap();
        assert_eq!(argv(&cmd), ["fish", "-l"]);
    }

    #[test]
    fn wrapper_passes_shell_as_arguments() {
        let mut cmd = Command::new("/bin/zsh");
        cmd.login(Login::Wrapper).arg("-f");
        let a = argv(&cmd);
        assert_eq!(a[0], "login");
        assert!(a[1] == "-flp" || a[1] == "-qflp");
        assert_eq!(
            &a[3..],
            [
                "/bin/zsh",
                "-fc",
                r#"exec -a "$0" "$@""#,
                "-zsh",
                "/bin/zsh",
                "-f"
            ]
        );
    }

    #[test]
    fn shell_lines_are_split_like_a_shell_does() {
        let words = |line: &str| split_words(line);
        assert_eq!(words("  fish   -l "), ["fish", "-l"]);
        assert_eq!(words("zsh -c 'tmux new -A -s main'"), ["zsh", "-c", "tmux new -A -s main"]);
        assert_eq!(words(r#"sh -c "echo \"hi\" \$HOME \x""#), ["sh", "-c", r#"echo "hi" $HOME \x"#]);
        assert_eq!(words(r"/My\ Tools/sh a''b ''"), ["/My Tools/sh", "ab", ""]);
        assert_eq!(words("sh -c 'open"), ["sh", "-c", "open"]);
        assert!(words("   ").is_empty());
        assert!(Command::from_line(" ").is_none());
        assert_eq!(argv(&Command::from_argv(&["/bin/zsh", "-l"]).unwrap()), ["zsh", "-l"]);
        assert!(Command::from_argv::<&str>(&[]).is_none());
    }

    #[test]
    fn bare_program_names_are_found_where_a_login_shell_looks() {
        let dirs = program_dirs(Some(OsStr::new("/usr/bin:/bin")), "/Users/x");
        assert_eq!(&dirs[..2], [PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
        for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/Users/x/.local/bin"] {
            assert!(dirs.contains(&PathBuf::from(dir)), "{dir} in {dirs:?}");
        }
        // No duplicates, so the order of the first ones is what counts.
        let unique: std::collections::HashSet<_> = dirs.iter().collect();
        assert_eq!(unique.len(), dirs.len());
        let p = Command::new("fish").prepare().unwrap();
        assert!(p.search_path && p.search.contains(&PathBuf::from("/opt/homebrew/bin")));
        assert!(!Command::new("/bin/sh").prepare().unwrap().search_path);
    }

    #[test]
    fn system_locale_becomes_a_portable_lang() {
        let known = ["en_US.UTF-8", "en_GB.UTF-8", "de_DE.UTF-8", "de_AT.UTF-8", "zh_CN.UTF-8", "vi_VN.UTF-8"];
        let name = |id: &str| locale_name(id, |n| known.contains(&n));
        assert_eq!(name("en-US").as_deref(), Some("en_US.UTF-8"));
        assert_eq!(name("en_GB").as_deref(), Some("en_GB.UTF-8"));
        assert_eq!(name("en-VN").as_deref(), Some("en_US.UTF-8"));
        assert_eq!(name("de-CH").as_deref(), Some("de_DE.UTF-8"));
        assert_eq!(name("de-AT").as_deref(), Some("de_AT.UTF-8"));
        assert_eq!(name("zh-Hans-CN").as_deref(), Some("zh_CN.UTF-8"));
        assert_eq!(name("vi").as_deref(), Some("vi_VN.UTF-8"));
        assert_eq!(name("vi_VN.UTF-8@x").as_deref(), Some("vi_VN.UTF-8"));
        assert_eq!(name("tlh-QO"), None);
        assert_eq!(name(""), None);
        let lang = |id: Option<&str>| {
            let mut cmd = Command::new("/bin/sh");
            cmd.system_locale(id);
            cmd.locale_fallback.unwrap().into_string().unwrap()
        };
        assert_eq!(lang(Some("en-US")), "en_US.UTF-8");
        assert_eq!(lang(None), default_locale_fallback());
        assert_ne!(default_locale_fallback(), "UTF-8", "this macOS has C.UTF-8");
    }

    #[test]
    fn session_variables_are_recognised() {
        for key in ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "VSCODE_GIT_IPC_HANDLE", "NVIM_LISTEN_ADDRESS", "SHLVL", "OLDPWD", "__CFBundleIdentifier"] {
            assert!(is_session_variable(key.as_bytes()), "{key}");
        }
        for key in ["PATH", "HOME", "CLAUDE_CONFIG_DIR", "CODEX_HOME", "EDITOR", "LANG", "SSH_AUTH_SOCK", "CARGO_HOME"] {
            assert!(!is_session_variable(key.as_bytes()), "{key}");
        }
    }

    #[test]
    fn environment_defaults_and_overrides() {
        let mut cmd = Command::new("/bin/sh");
        cmd.env("NYX_TEST", "1").env_remove("PATH").term("dumb");
        let p = cmd.prepare().unwrap();
        let env: Vec<String> = p
            .env
            .iter()
            .map(|e| e.to_string_lossy().into_owned())
            .collect();
        assert!(env.contains(&"TERM=dumb".to_string()));
        assert!(env.contains(&"COLORTERM=truecolor".to_string()));
        assert!(env.contains(&"TERM_PROGRAM=Nyx".to_string()));
        assert!(env.contains(&"NYX_TEST=1".to_string()));
        assert!(!env.iter().any(|e| e.starts_with("PATH=")));
        assert!(env.iter().any(|e| e.starts_with("LANG=")
            || e.starts_with("LC_CTYPE=")
            || e.starts_with("LC_ALL=")));
    }

    #[test]
    fn malformed_environment_keys_are_left_out() {
        let mut cmd = Command::new("/bin/sh");
        cmd.env("PATH=/tmp/x:", "/evil")
            .env("", "empty")
            .env("NUL\0KEY", "v")
            .env("NYX_OK", "a=b");
        let p = cmd.prepare().expect("bad keys do not fail the spawn");
        let env: Vec<String> = p.env.iter().map(|e| e.to_string_lossy().into_owned()).collect();
        assert!(env.contains(&"NYX_OK=a=b".to_string()));
        assert!(!env.iter().any(|e| e.starts_with("PATH=/tmp/x") || e.starts_with('=') || e.contains("NUL")), "{env:?}");
    }
}
