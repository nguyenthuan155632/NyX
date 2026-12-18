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

    /// Parses a configured shell line such as `"/opt/homebrew/bin/fish -l"`:
    /// split on whitespace, the first word is the program. The program is run
    /// as written, not made a login shell (pass `-l` for that).
    pub fn from_line(line: &str) -> Option<Self> {
        let mut words = line.split_whitespace();
        let mut cmd = Self::new(words.next()?);
        cmd.args.extend(words.map(OsString::from));
        Some(cmd)
    }

    pub fn arg(&mut self, arg: impl Into<OsString>) -> &mut Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I: IntoIterator<Item = S>, S: Into<OsString>>(&mut self, args: I) -> &mut Self {
        self.args.extend(args.into_iter().map(Into::into));
        self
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

    /// Locale for `LANG` when none of `LC_ALL`, `LC_CTYPE` and `LANG` is set
    /// (an app started from Finder gets no locale at all, and shells then
    /// fall back to ASCII). The default sets only `LC_CTYPE=UTF-8`; pass a
    /// full locale such as `en_US.UTF-8` to set `LANG` instead, or `None` to
    /// leave the environment alone.
    pub fn locale_fallback(&mut self, locale: Option<&str>) -> &mut Self {
        self.locale_fallback = locale.map(Into::into);
        self
    }

    pub fn get_login(&self) -> Login {
        self.login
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

        let cwd = self
            .cwd
            .clone()
            .filter(|d| d.is_dir())
            .unwrap_or_else(|| PathBuf::from(&user.home));

        let env = self.environment(&user);
        Ok(Prepared {
            search_path: !path.as_bytes().contains(&b'/'),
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
        })
    }

    fn environment(&self, user: &User) -> BTreeMap<OsString, OsString> {
        let mut env: BTreeMap<OsString, OsString> = std::env::vars_os().collect();
        // When Nyx itself was started from a terminal (or tmux), sizes and
        // that terminal's identity would mislead programs and shell
        // integrations running in ours.
        for key in [
            "LINES",
            "COLUMNS",
            "TERM_SESSION_ID",
            "TERM_PROGRAM_VERSION",
            "WINDOWID",
            "VTE_VERSION",
            "TMUX",
            "TMUX_PANE",
            "STY",
        ] {
            env.remove(OsStr::new(key));
        }
        const FOREIGN: [&str; 6] = [
            "GHOSTTY_",
            "ITERM_",
            "KITTY_",
            "ALACRITTY_",
            "WEZTERM_",
            "LC_TERMINAL",
        ];
        env.retain(|k, _| {
            !FOREIGN
                .iter()
                .any(|p| k.as_bytes().starts_with(p.as_bytes()))
        });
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
        env
    }
}

/// `LC_CTYPE` value that selects UTF-8 without choosing a language: on macOS
/// the locale named `UTF-8` exists for exactly this; elsewhere `C.UTF-8`.
fn default_locale_fallback() -> &'static str {
    if cfg!(target_os = "macos") {
        "UTF-8"
    } else {
        "C.UTF-8"
    }
}

fn cstring(s: OsString) -> io::Result<CString> {
    CString::new(s.into_vec())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL byte in command"))
}

/// A command resolved to C strings, ready for `posix_spawn`.
pub(crate) struct Prepared {
    pub path: CString,
    pub search_path: bool,
    pub argv: Vec<CString>,
    pub env: Vec<CString>,
    pub cwd: CString,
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
}
