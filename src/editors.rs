//! The editors and pagers that are known by name: what each takes the line of
//! a file as, and whether a process is one that a person writes or reads in.
//!
//! A name is all there is to go by. One that is not here, a script of another
//! name, and an editor inside tmux or on another machine are not recognised.

use std::path::Path;

/// How an editor is told the line to open a file at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// `+LINE FILE`: these count columns in cells or bytes.
    Plus,
    /// `FILE:LINE:COLUMN`, in characters.
    Colon,
    /// `--goto FILE:LINE:COLUMN`, in UTF-16 units.
    Goto,
}

struct Known {
    name: &'static str,
    at: Option<At>,
}

const fn known(name: &'static str, at: At) -> Known {
    Known { name, at: Some(at) }
}

const fn only(name: &'static str) -> Known {
    Known { name, at: None }
}

/// Those that draw in a terminal, clients that wait for an editor elsewhere,
/// and pagers.
const KNOWN: &[Known] = &[
    known("vi", At::Plus),
    known("vim", At::Plus),
    known("nvim", At::Plus),
    known("mvim", At::Plus),
    known("gvim", At::Plus),
    known("mg", At::Plus),
    known("joe", At::Plus),
    known("jed", At::Plus),
    known("pico", At::Plus),
    known("nano", At::Plus),
    known("ne", At::Plus),
    known("emacs", At::Plus),
    known("emacsclient", At::Plus),
    known("micro", At::Plus),
    known("kak", At::Plus),
    known("hx", At::Colon),
    known("helix", At::Colon),
    known("zed", At::Colon),
    known("subl", At::Colon),
    known("code", At::Goto),
    known("code-insiders", At::Goto),
    known("codium", At::Goto),
    known("vscodium", At::Goto),
    known("cursor", At::Goto),
    known("windsurf", At::Goto),
    // Others of the family of vi.
    only("view"),
    only("ex"),
    only("rvim"),
    only("rview"),
    only("vimdiff"),
    only("nvimdiff"),
    only("nvi"),
    only("elvis"),
    only("vile"),
    only("vis"),
    only("nvr"),
    // Of Emacs, of Pico and of Joe.
    only("jove"),
    only("zile"),
    only("qe"),
    only("rnano"),
    only("jmacs"),
    only("jstar"),
    only("jpico"),
    only("rjoe"),
    only("ed"),
    only("red"),
    only("amp"),
    only("dte"),
    only("edit"),
    only("msedit"),
    only("mcedit"),
    only("tilde"),
    only("mate"),
    only("bbedit"),
    only("less"),
    only("more"),
    only("most"),
    only("moar"),
    only("moor"),
    only("lv"),
    only("ov"),
    only("pg"),
    only("vimpager"),
    only("nvimpager"),
];

/// What follows the name of a program that is packaged in several ways.
const FLAVOURS: &[&str] = &[
    "aarch64", "appimage", "arm64", "athena", "basic", "bin", "gtk", "gtk2", "gtk3", "huge", "lucid", "motif", "nightly", "nox", "orig", "pgtk", "real", "small", "tiny", "wrapped", "x11",
];

/// Programs that run another one, or a script, which is named after them.
const RUNNERS: &[&str] = &["bash", "busybox", "dash", "env", "fish", "ksh", "node", "perl", "python", "python3", "ruby", "sh", "toybox", "zsh"];

/// The one that `file` is the program of: with its directory or the dash of a
/// login shell, and with a version or a flavour (`nvim-0.10`, `vim.basic`).
fn find(file: &str) -> Option<&'static Known> {
    let name = file_name(file).trim_start_matches(['-', '.']).to_ascii_lowercase();
    let is = |name: &str| KNOWN.iter().find(|k| k.name == name);
    let version = |part: &str| {
        let digits = part.strip_prefix('v').unwrap_or(part);
        digits.starts_with(|c: char| c.is_ascii_digit()) || matches!(part, "" | "x86")
    };
    is(&name).or_else(|| {
        let mut parts = name.split(['-', '.', '_']);
        let first = parts.next()?;
        let same = parts.all(|part| version(part) || FLAVOURS.contains(&part));
        is(first).or_else(|| is(first.trim_end_matches(|c: char| c.is_ascii_digit()))).filter(|_| same)
    })
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// How the editor whose program is `file` is told a line, when that is known.
pub fn at(file: &str) -> Option<At> {
    find(file)?.at
}

/// Whether a process is an editor, a pager or the client of one, by the
/// `name` the system has for it, its executable `path` and how it was
/// started.
pub fn is_one(name: Option<&str>, path: Option<&Path>, args: &[String]) -> bool {
    let path = path.and_then(|p| p.to_str());
    let run = args.first().map(String::as_str);
    let script = run.filter(|run| RUNNERS.contains(&file_name(run).trim_start_matches('-'))).and_then(|_| args[1..].iter().find(|a| !a.starts_with('-')));
    [name, path, run, script.map(String::as_str)].into_iter().flatten().any(|file| find(file).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split(' ').map(String::from).collect()
    }

    #[test]
    fn one_is_known_however_it_was_started() {
        for name in [
            "vim", "emacsclient", "kak", "joe", "mg", "jed", "ne", "less", "most", "/usr/bin/vim.basic", "vim.tiny", "nvim-0.10", "nvim-0.10.4", "nvim-v0.11", "nvim-nightly", "emacs29", "emacs-29.4-nox",
            "Emacs-arm64-11", "nvim.appimage", ".nvim-wrapped", "..kak-wrapped", "-vi", "vim9", "less_633", "/opt/a b/hx", "emacs-x86_64-10_14", "code-insiders",
        ] {
            assert!(is_one(Some(name), None, &[]), "{name}");
            assert!(is_one(None, None, &args(&name.replace(' ', "_"))) && is_one(None, Some(Path::new(name)), &[]), "{name}");
        }
        // What other programs are called.
        for name in ["", "-", "claude", "codex", "node", "code-server", "view-server", "micro-service", "vim-mcp", "more-itertools", "nemo", "vimeo", "lessc", "edits", "29", "cat", "0.10", "joey", "cursor-agent"] {
            assert!(!is_one(Some(name), Some(Path::new(name)), &args(name)), "{name}");
        }
        for line in ["bash /usr/local/bin/code --wait a.rs", "busybox vi a", "/bin/sh -e /opt/bin/nvim-0.10 a", "python3 -u /usr/bin/mg", "/usr/bin/env emacsclient -t a"] {
            assert!(is_one(None, None, &args(line)), "{line}");
        }
        // A file that is only worked on, and what a shell is told to run.
        for line in ["node server.js vim", "cat vim", "claude vim", "bash", "bash -c"] {
            assert!(!is_one(None, None, &args(line)), "{line}");
        }
        assert!(!is_one(None, None, &["sh".into(), "-c".into(), "vim a".into()]), "the program it runs is one, not the shell");
        // Another name on the outside does not hide it.
        assert!(is_one(Some("vim"), Some(Path::new("/usr/bin/vim")), &args("git-editor a")));
    }

    #[test]
    fn each_is_listed_once() {
        for (i, one) in KNOWN.iter().enumerate() {
            assert!(!KNOWN[i + 1..].iter().any(|k| k.name == one.name), "{}", one.name);
        }
    }
}
