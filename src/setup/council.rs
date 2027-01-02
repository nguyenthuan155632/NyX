//! `nyx setup … --council`: what an agent needs to take part in a Council without a question
//! at each word. It is shown with what it means before it is written, and nobody gets it
//! who did not ask.

use std::io::{BufRead, Write};

use nyx_agents::setup::{COUNCIL_RULE, WAKE_TIMEOUT, wake_command};
use toml_edit::{Item, Table, value};

use super::{Args, Env, Step, Target, plan};

/// Seconds in which a call of the tool has to be answered. One that waits for news takes up
/// to 25.
const TOOL_TIMEOUT: i64 = 120;

/// Puts the lines for the tool `council` into `server`. Whether anything was not there.
pub(super) fn allow(server: &mut Item) -> Option<&'static str> {
    let mut new = false;
    if server.get("tool_timeout_sec").and_then(number).is_none_or(|seconds| seconds < TOOL_TIMEOUT as f64) {
        server["tool_timeout_sec"] = value(TOOL_TIMEOUT);
        new = true;
    }
    let mut inner = |table: &mut Item, name: &str, implicit: bool| {
        if table.get(name).is_none_or(|item| !item.is_table_like()) {
            let mut made = Table::new();
            made.set_implicit(implicit);
            table[name] = Item::Table(made);
            new = true;
        }
    };
    inner(server, "tools", true);
    inner(&mut server["tools"], "council", false);
    let tool = &mut server["tools"]["council"];
    if tool.get("approval_mode").and_then(Item::as_str) != Some("approve") {
        tool["approval_mode"] = value("approve");
        new = true;
    }
    new.then_some("let it speak to the Council without asking")
}

fn number(item: &Item) -> Option<f64> {
    item.as_integer().map(|n| n as f64).or_else(|| item.as_float())
}

/// What is written for `target`, and what it means.
fn means(target: Target, env: &Env) -> Option<String> {
    match target {
        Target::Codex => Some(format!(
            "For Codex, in {}:\n\n  [mcp_servers.nyx]\n  tool_timeout_sec = {TOOL_TIMEOUT}\n\n  [mcp_servers.nyx.tools.council]\n  approval_mode = \"approve\"\n\n\
             Codex will not ask before it speaks to the Council. It still asks for everything else.\n",
            env.show(&env.codex.join("config.toml"))
        )),
        Target::Claude => Some(format!(
            "For Claude Code, in {}:\n\n  a hook at Stop, with asyncRewake and a timeout of {WAKE_TIMEOUT} seconds:\n    {}\n  a rule in permissions.allow:\n    {COUNCIL_RULE}\n\n\
             Claude Code will not ask before it speaks to the Council. It still asks for everything else.\n\
             The hook waits beside an agent that has a seat, and can wake it if you allow that for the Council.\n\
             Without a seat it ends at once.\n",
            env.show(&env.claude.join("settings.json")),
            wake_command()
        )),
        _ => None,
    }
}

/// Shows what `--council` writes, and asks with `answer` if it may. True: go on.
pub fn agrees(args: &Args, env: &Env, out: &mut impl Write, answer: impl FnOnce() -> Option<String>) -> bool {
    if !args.council || args.remove || args.help {
        return true;
    }
    let steps: Vec<Step> = plan(args, env);
    let writes = |target: &Target| steps.iter().any(|step| step.target == target.name() && !step.ops.is_empty());
    let all: Vec<String> = args.chosen().into_iter().filter(writes).filter_map(|target| means(target, env)).collect();
    if all.is_empty() {
        return true;
    }
    let _ = writeln!(out, "{}", all.join("\n"));
    if args.dry_run || args.yes {
        return true;
    }
    let _ = write!(out, "Write this? [y/N] ").and_then(|()| out.flush());
    let yes = answer().is_some_and(|word| matches!(word.trim(), "y" | "Y" | "yes" | "Yes"));
    if !yes {
        let _ = writeln!(out, "Nothing was written.");
    }
    yes
}

/// The answer of the person at the terminal. Nobody is there to give one where standard
/// input is none: then it takes `--yes`.
pub fn typed() -> Option<String> {
    use std::io::IsTerminal;
    let input = std::io::stdin();
    if !input.is_terminal() {
        eprintln!("nyx: nobody can be asked here; use --yes");
        return None;
    }
    let mut line = String::new();
    input.lock().read_line(&mut line).ok().map(|_| line)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::super::{parse, run};
    use super::*;

    struct Home(PathBuf, Env);

    impl Home {
        fn new(name: &str) -> Self {
            let home = std::env::temp_dir().join(format!("nyx-setup-seats-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&home);
            for agent in [".claude", ".codex"] {
                std::fs::create_dir_all(home.join(agent)).unwrap();
            }
            let mut env = Env::under(&home);
            env.exe = Some(home.join("nyx"));
            Self(home, env)
        }

        fn files(&self) -> [String; 2] {
            [".claude/settings.json", ".codex/config.toml"].map(|file| std::fs::read_to_string(self.0.join(file)).unwrap_or_default())
        }

        /// As the command does it. What was printed, and if it was asked.
        fn setup(&self, words: &str, answer: &str) -> (String, bool) {
            let words: Vec<OsString> = words.split(' ').map(OsString::from).collect();
            let args = parse(&words.iter().collect::<Vec<_>>()).unwrap();
            let (mut out, mut asked) = (Vec::new(), false);
            if agrees(&args, &self.1, &mut out, || {
                asked = true;
                Some(answer.into())
            }) {
                run(&args, &self.1, &mut out);
            }
            (String::from_utf8(out).unwrap(), asked)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn it_is_shown_and_asked_for_before_it_is_written() {
        let home = Home::new("asks");
        let (said, asked) = home.setup("claude codex --council", "n\n");
        assert!(asked && said.contains("approval_mode = \"approve\"") && said.contains("It still asks for everything else.") && said.contains(COUNCIL_RULE) && said.contains("Nothing was written"), "{said}");
        assert_eq!(home.files(), ["", ""]);
        assert!(home.setup("claude codex --council --dry-run", "y").0.contains("asyncRewake"));
        assert_eq!(home.files(), ["", ""]);
        assert!(home.setup("claude codex --council", "y\n").1);
        let [claude, codex] = home.files();
        assert!(claude.contains("council wake") && claude.contains(COUNCIL_RULE) && codex.contains("[mcp_servers.nyx.tools.council]"), "{claude}\n{codex}");
        assert!(!home.setup("claude codex --council", "n").1, "it is all there");
    }

    #[test]
    fn who_does_not_ask_gets_nothing_of_it_and_loses_nothing() {
        let home = Home::new("plain");
        assert!(!home.setup("claude codex", "").1);
        let plain = home.files();
        assert!(!plain.concat().to_lowercase().contains("council"));
        home.setup("claude codex --council --yes", "");
        let with = home.files();
        assert_ne!(with, plain);
        home.setup("claude codex", "");
        assert_eq!(home.files(), with);
        home.setup("claude codex --remove", "");
        assert!(!home.files().concat().to_lowercase().contains("council"));
        let other: Vec<OsString> = ["zsh", "--council"].map(OsString::from).to_vec();
        assert!(parse(&other.iter().collect::<Vec<_>>()).is_err());
    }
}
