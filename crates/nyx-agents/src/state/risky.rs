//! Which shell commands are hard to take back, so that the person looks twice
//! before they allow one from afar.
//!
//! The list is short and each entry is spelled out: a command that is not on it
//! is not risky, also when it could do harm. The person sees the command either
//! way.

use super::ask::is_shell;

/// How deep a command given to a shell (`sh -c '…'`) is looked into.
const DEPTH: usize = 3;

/// Whether `command`, which `tool` is about to run, is one of these:
///
/// - anything under `sudo` or `doas`;
/// - `rm` that is both recursive and forced;
/// - `git push` with `--force`, `--force-with-lease`, `-f` or `--mirror`,
///   `git reset --hard`, `git clean` with `-f`, and any `git` command with
///   `--no-verify`;
/// - `curl` or `wget` piped into a shell;
/// - `dd` that writes somewhere (`of=`), and `mkfs`;
/// - a database client (`psql`, `mysql`, `mariadb`, `sqlite3`, `sqlcmd`,
///   `clickhouse-client`) given `DROP` or `TRUNCATE`;
/// - a command that deploys or migrates and names `prod`, `production` or
///   `staging`.
///
/// A tool that runs no shell command is never risky.
pub fn risky(tool: &str, command: &str) -> bool {
    is_shell(tool) && risky_at(command, DEPTH)
}

fn risky_at(command: &str, depth: usize) -> bool {
    pipelines(command).iter().any(|pipeline| {
        let commands: Vec<Vec<String>> = pipeline.iter().map(|part| words(part)).collect();
        let fetched = |i: usize| i > 0 && matches!(program(&commands[i - 1]).0, "curl" | "wget");
        let one = |(i, all): (usize, &Vec<String>)| {
            let (name, args, elevated) = program(all);
            let inside = || depth > 0 && given_to_shell(args).is_some_and(|inner| risky_at(inner, depth - 1));
            elevated || risky_one(name, args) || is_shell_program(name) && (fetched(i) || inside())
        };
        commands.iter().enumerate().any(one) || deploys(&commands)
    })
}

fn risky_one(name: &str, args: &[String]) -> bool {
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    // `-rf`, `-fr`, `-Rf` and the like: one dash, then letters.
    let short = |letters: &[char]| args.iter().any(|arg| arg.starts_with('-') && !arg.starts_with("--") && arg.chars().any(|c| letters.contains(&c)));
    // The command of git, past what git itself is given: `git -C repo push`.
    let valued = |i: usize| i > 0 && matches!(args[i - 1].as_str(), "-C" | "-c" | "--git-dir" | "--work-tree");
    let sub = args.iter().enumerate().find(|(i, arg)| !arg.starts_with('-') && !valued(*i)).map(|(_, arg)| arg.as_str());
    match name {
        "rm" => (short(&['r', 'R']) || has("--recursive")) && (short(&['f']) || has("--force")),
        "git" => {
            has("--no-verify")
                || match sub {
                    Some("push") => has("--force") || has("-f") || has("--mirror") || args.iter().any(|arg| arg.starts_with("--force-with-lease")),
                    Some("reset") => has("--hard"),
                    Some("clean") => short(&['f']) || has("--force"),
                    _ => false,
                }
        }
        "dd" => args.iter().any(|arg| arg.starts_with("of=")),
        "psql" | "mysql" | "mariadb" | "sqlite3" | "sqlcmd" | "clickhouse-client" => args.iter().any(|arg| drops(arg)),
        _ => name == "mkfs" || name.starts_with("mkfs."),
    }
}

/// Whether a statement in `sql` drops or empties something.
fn drops(sql: &str) -> bool {
    let words: Vec<String> = sql.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').filter(|word| !word.is_empty()).map(str::to_ascii_lowercase).collect();
    words.windows(2).any(|pair| pair[0] == "drop" && matches!(pair[1].as_str(), "table" | "database" | "schema" | "index" | "view" | "role" | "user")) || words.iter().any(|word| word == "truncate")
}

/// Whether the commands of a pipeline deploy or migrate, and name where real
/// people are served, or the step before it.
fn deploys(commands: &[Vec<String>]) -> bool {
    let pieces = |word: &String| word.split(|c: char| !c.is_ascii_alphanumeric()).map(str::to_ascii_lowercase).collect::<Vec<_>>();
    let all: Vec<String> = commands.iter().flatten().flat_map(pieces).collect();
    let verb = all.iter().any(|piece| matches!(piece.as_str(), "deploy" | "migrate"));
    verb && all.iter().any(|piece| matches!(piece.as_str(), "prod" | "production" | "staging"))
}

fn is_shell_program(name: &str) -> bool {
    matches!(name, "sh" | "bash" | "zsh" | "dash" | "fish" | "ksh")
}

/// What follows `-c`, as a shell is given a command.
fn given_to_shell(args: &[String]) -> Option<&str> {
    let at = args.iter().position(|arg| arg.starts_with('-') && !arg.starts_with("--") && arg.ends_with('c'))?;
    args.get(at + 1).map(String::as_str)
}

/// The name of a program without where it is.
fn base(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// The program that `words` run, what it is given, and whether it runs as
/// another user: past the variables set for it and past `sudo`, `env` and the
/// like.
fn program(words: &[String]) -> (&str, &[String], bool) {
    let (mut at, mut elevated) = (0, false);
    while let Some(word) = words.get(at) {
        let assignment = word.split_once('=').is_some_and(|(name, _)| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
        let wrapper = matches!(base(word), "sudo" | "doas" | "env" | "nohup" | "time" | "command" | "exec" | "nice");
        // What a wrapper is given before the program: `sudo -u root`, `nice -n 5`.
        let flag = at > 0 && word.starts_with('-');
        if !(assignment || wrapper || flag) {
            return (base(word), &words[at + 1..], elevated);
        }
        elevated |= matches!(base(word), "sudo" | "doas");
        at += if flag && matches!(word.as_str(), "-u" | "-g" | "-n" | "-C" | "-D" | "-h" | "-p" | "-R" | "-T" | "-U") { 2 } else { 1 };
    }
    ("", &[], elevated)
}

/// `command` cut where one command ends and the next begins, and each of
/// those where it pipes into the next. Quotes hold a text together.
fn pipelines(command: &str) -> Vec<Vec<String>> {
    fn part(all: &mut [Vec<String>]) -> &mut String {
        all.last_mut().and_then(|pipeline| pipeline.last_mut()).expect("never empty")
    }
    let mut all = vec![vec![String::new()]];
    let mut quote = None;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), _) if c == q => {
                quote = None;
                part(&mut all).push(c);
            }
            (None, '\'' | '"') => {
                quote = Some(c);
                part(&mut all).push(c);
            }
            (None, '\\') => {
                part(&mut all).push(c);
                part(&mut all).extend(chars.next());
            }
            (None, ';' | '\n') => all.push(vec![String::new()]),
            (None, '&' | '|') if chars.peek() == Some(&c) => {
                chars.next();
                all.push(vec![String::new()]);
            }
            (None, '|') => {
                chars.next_if_eq(&'&');
                all.last_mut().expect("never empty").push(String::new());
            }
            // One that goes on behind the next, and not a part of `2>&1` or `&>`.
            (None, '&') if chars.peek() != Some(&'>') && !part(&mut all).ends_with(['>', '<']) => all.push(vec![String::new()]),
            _ => part(&mut all).push(c),
        }
    }
    all
}

/// The words of one command, without their quotes.
fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, '\\') => word.get_or_insert_default().extend(chars.next()),
            (None, _) if c.is_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests;
