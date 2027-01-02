//! The status line of Codex in its `config.toml`: NyX as an MCP server, and that
//! server's tool as `tui.status_line_provider` (`cli::codex_bar` says what they
//! are). Up to version 0.1.0 it was three hooks that ran a script; they are
//! taken out, as Codex runs its hooks where they cannot know their pane.

use toml_edit::{Array, InlineTable, Item, Table, value};

use super::{Edit, codex_hooks_remove, council, parse_toml};
use crate::cli::codex_bar::{COMMAND, TOOL};

/// What the server is called in the file.
const SERVER: &str = "nyx";

/// Whether an entry of `mcp_servers` runs NyX's status line, of any NyX.
fn is_ours(server: &Item) -> bool {
    let args = server.get("args").and_then(Item::as_array);
    args.is_some_and(|args| args.len() == 1 && args.get(0).and_then(|arg| arg.as_str()) == Some(COMMAND))
}

fn is_chosen(provider: &Item) -> bool {
    let word = |key: &str| provider.get(key).and_then(Item::as_str);
    word("server") == Some(SERVER) && word("tool") == Some(TOOL)
}

/// The table `name`, made when it is not there.
fn table<'a>(doc: &'a mut toml_edit::DocumentMut, name: &str, implicit: bool) -> Option<&'a mut Table> {
    let made = || {
        let mut table = Table::new();
        table.set_implicit(implicit);
        Item::Table(table)
    };
    doc.entry(name).or_insert_with(made).as_table_mut()
}

/// Makes `program` (the path of `nyx`) the status line. One of somebody else is
/// kept, unless `force`. `old` tells the command of the hooks of before. `council`: its
/// other tool, with which an agent speaks to a Council, may be called without a question.
pub(super) fn install(text: &str, program: &str, old: impl Fn(&str) -> bool, force: bool, council: bool) -> Result<Edit, String> {
    let (rest, removed) = match codex_hooks_remove(text, old)? {
        Edit::Changed(rest, what) => (rest, Some(what)),
        _ => (text.to_string(), None),
    };
    let mut doc = parse_toml(&rest)?;
    let mut what = Vec::new();
    let refused = |why: &str| Ok(Edit::Refused(format!("skipped: {why}")));

    let Some(servers) = table(&mut doc, "mcp_servers", true) else {
        return refused("`mcp_servers` is not a plain table; add the status line by hand");
    };
    match servers.get_mut(SERVER) {
        Some(server) if !is_ours(server) => return refused("there is another MCP server called `nyx`"),
        Some(server) => {
            if server.get("command").and_then(Item::as_str) != Some(program) {
                server["command"] = value(program);
                what.push("update the path of nyx");
            }
        }
        None => {
            let mut server = Table::new();
            server["command"] = value(program);
            server["args"] = value(Array::from_iter([COMMAND]));
            // A blank line before it, as people write them.
            server.decor_mut().set_prefix("\n");
            servers.insert(SERVER, Item::Table(server));
            what.push("add the MCP server nyx");
        }
    }
    if council && let Some(server) = servers.get_mut(SERVER) {
        what.extend(council::allow(server));
    }

    let Some(tui) = table(&mut doc, "tui", false) else {
        return refused("`tui` is not a plain table; add the status line by hand");
    };
    if !tui.get("status_line_provider").is_some_and(is_chosen) {
        let builtin = tui.get("status_line_provider").is_none_or(|provider| provider.as_str() == Some("default"));
        if !builtin && !force {
            const OTHER: &str = "Codex has another status line provider (use --force to replace it)";
            if !council {
                return refused(OTHER);
            }
            // The Council needs the server and not the line.
            return Ok(if what.is_empty() { Edit::Unchanged("already set up, but for the status line".into()) } else { Edit::Changed(doc.to_string(), format!("{} (the status line was left: {OTHER})", what.join(", "))) });
        }
        let mut provider = InlineTable::new();
        provider.insert("server", SERVER.into());
        provider.insert("tool", TOOL.into());
        tui["status_line_provider"] = value(provider);
        tui.set_implicit(false);
        what.push("set the status line");
    }
    what.extend(removed.as_deref().map(|_| "remove the status hooks of before"));
    if what.is_empty() {
        return Ok(Edit::Unchanged("already set up".into()));
    }
    let out = doc.to_string();
    Ok(Edit::Changed(out.trim_start_matches('\n').into(), what.join(", ")))
}

/// Takes the status line out, and the tables that this leaves empty.
pub(super) fn remove(text: &str, old: impl Fn(&str) -> bool) -> Result<Edit, String> {
    if text.is_empty() {
        return Ok(Edit::Unchanged("not set up".into()));
    }
    let rest = match codex_hooks_remove(text, old)? {
        Edit::Changed(rest, _) => rest,
        _ => text.to_string(),
    };
    let mut doc = parse_toml(&rest)?;
    if let Some(tui) = doc.get_mut("tui").and_then(Item::as_table_mut)
        && tui.get("status_line_provider").is_some_and(is_chosen)
    {
        tui.remove("status_line_provider");
        if tui.is_empty() {
            doc.remove("tui");
        } else if tui.iter().all(|(_, item)| item.is_table()) {
            // Only `[tui.…]` is left: that needs no `[tui]` before it.
            tui.set_implicit(true);
        }
    }
    if let Some(servers) = doc.get_mut("mcp_servers").and_then(Item::as_table_mut)
        && servers.get(SERVER).is_some_and(is_ours)
    {
        servers.remove(SERVER);
        if servers.is_empty() {
            doc.remove("mcp_servers");
        }
    }
    let out = doc.to_string();
    if out == text {
        return Ok(Edit::Unchanged("not set up".into()));
    }
    Ok(Edit::Changed(out, "remove the status line".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NYX: &str = "/Applications/NyX.app/Contents/MacOS/nyx";
    const OLD: &str = "/s/codex-nyx-hook.sh";
    const CONFIG: &str = r#"# My Codex settings
model = "gpt-5" # inline comment

[tui.model_availability_nux]
"gpt-5" = 2

[[hooks.Stop]]
# someone else's hook
[[hooks.Stop.hooks]]
type = "command"
command = "notify-send done"

[mcp_servers.docs]
command = "docs-mcp"
"#;

    fn install(text: &str, force: bool) -> Edit {
        super::install(text, NYX, |c| c == OLD, force, false).unwrap()
    }

    fn remove(text: &str) -> Edit {
        super::remove(text, |c| c == OLD).unwrap()
    }

    fn changed(edit: Edit) -> (String, String) {
        match edit {
            Edit::Changed(text, what) => (text, what),
            other => panic!("{other:?}"),
        }
    }

    fn assert_set(text: &str) {
        let doc: toml::Table = text.parse().unwrap();
        assert_eq!(doc["tui"]["status_line_provider"], toml::toml! { server = "nyx" tool = "statusline" }.into(), "{text}");
        assert_eq!(doc["mcp_servers"]["nyx"], toml::toml! { command = "/Applications/NyX.app/Contents/MacOS/nyx" args = ["codex-statusline"] }.into(), "{text}");
    }

    #[test]
    fn it_is_added_once_and_keeps_the_rest() {
        let (text, what) = changed(install(CONFIG, false));
        assert_eq!(what, "add the MCP server nyx, set the status line");
        assert_set(&text);
        let mut rest = text.as_str();
        for line in CONFIG.lines() {
            let at = rest.find(line).unwrap_or_else(|| panic!("lost {line:?} in\n{text}"));
            rest = &rest[at + line.len()..];
        }
        assert_eq!(install(&text, false), Edit::Unchanged("already set up".into()));
        assert_eq!(changed(remove(&text)).0, CONFIG);
        assert_eq!(remove(CONFIG), Edit::Unchanged("not set up".into()));
    }

    #[test]
    fn an_empty_file() {
        let (text, _) = changed(install("", false));
        assert_set(&text);
        assert!(!text.starts_with('\n'), "{text}");
        assert_eq!(changed(remove(&text)).0.trim(), "");
    }

    #[test]
    fn the_hooks_of_before_go() {
        let old = ["SessionStart", "Stop", "SessionEnd"].map(|e| format!("\n[[hooks.{e}]]\n[[hooks.{e}.hooks]]\ntype = \"command\"\ncommand = \"{OLD}\"\n")).concat();
        let (text, what) = changed(install(&format!("{CONFIG}{old}"), false));
        assert_eq!(what, "add the MCP server nyx, set the status line, remove the status hooks of before");
        assert!(!text.contains(OLD) && text.contains("notify-send done"), "{text}");
        assert_eq!(changed(remove(&format!("{CONFIG}{old}"))).0, CONFIG);
    }

    #[test]
    fn a_nyx_somewhere_else_is_brought_up_to_date() {
        let (text, _) = changed(install(CONFIG, false));
        let (new, what) = changed(install(&text.replace("/Applications/", "/old/"), false));
        assert_eq!((new, what.as_str()), (text, "update the path of nyx"));
    }

    #[test]
    fn what_a_council_needs_is_added_when_asked_for_and_stays() {
        let with = |text: &str| super::install(text, NYX, |c| c == OLD, false, true).unwrap();
        let (text, what) = changed(with(CONFIG));
        assert!(what.contains("without asking"), "{what}");
        let doc: toml::Table = text.parse().unwrap();
        let server = &doc["mcp_servers"]["nyx"];
        assert_eq!((server["tool_timeout_sec"].as_integer(), server["tools"]["council"]["approval_mode"].as_str()), (Some(120), Some("approve")));
        assert!(text.contains("[mcp_servers.nyx.tools.council]\napproval_mode = \"approve\"") && !text.contains("[mcp_servers.nyx.tools]\n"), "{text}");
        assert!(matches!(with(&text), Edit::Unchanged(_)));
        assert_eq!(install(&text, false), Edit::Unchanged("already set up".into()), "who sets the status line up again keeps it");
        assert_eq!(changed(remove(&text)).0, CONFIG);
        // What was there before, and a longer time, are left.
        let (plain, _) = changed(install(CONFIG, false));
        let longer = plain.replace("args = [\"codex-statusline\"]\n", "args = [\"codex-statusline\"]\ntool_timeout_sec = 600\n");
        assert!(changed(with(&longer)).0.contains("tool_timeout_sec = 600"));
        // Another status line stays, and the Council has its server.
        let other = "[tui]\nstatus_line_provider = { server = \"mine\", tool = \"bar\" }\n";
        let (text, what) = changed(with(other));
        assert!(text.contains("server = \"mine\"") && text.contains("[mcp_servers.nyx.tools.council]") && what.contains("--force"), "{what}: {text}");
        assert!(matches!(with(&text), Edit::Unchanged(_)));
    }

    #[test]
    fn what_is_of_somebody_else_stays() {
        let other = "[tui]\nstatus_line_provider = { server = \"mine\", tool = \"bar\" }\n";
        assert!(matches!(install(other, false), Edit::Refused(why) if why.contains("--force")));
        assert_set(&changed(install(other, true)).0);
        assert_eq!(remove(other), Edit::Unchanged("not set up".into()));
        let server = "[mcp_servers.nyx]\ncommand = \"mine\"\n";
        assert!(matches!(install(server, true), Edit::Refused(_)));
        assert_eq!(remove(server), Edit::Unchanged("not set up".into()));
        assert!(matches!(install("mcp_servers = 1\n", true), Edit::Refused(_)));
        assert!(super::install("[[broken", NYX, |_| false, false, false).is_err());
    }
}
