//! The hooks that tell NyX what an agent does, beside what the status bar has in
//! the same file. `nyx_agents::setup` knows what they are; here both edits of a
//! file are made one, as it is written once.

use nyx_agents::setup::{self, CODEX_BEGIN};

use super::Edit;

/// The status bar's `edit` of a file that says `text`, and then `agents` on what
/// that leaves. One that is refused does not keep the other from being done.
pub(super) fn both(text: Option<&str>, edit: Result<Edit, String>, agents: impl Fn(Option<&str>) -> setup::Edit) -> Result<Edit, String> {
    Ok(match edit? {
        Edit::Changed(text, what) => match agents(Some(&text)) {
            setup::Edit::Unchanged => Edit::Changed(text, what),
            setup::Edit::Changed(text, more) => Edit::Changed(text, format!("{what}, {more}")),
            setup::Edit::Refused(why) => Edit::Changed(text, format!("{what} (the agent hooks were {why})")),
        },
        Edit::Unchanged(why) => match agents(text) {
            setup::Edit::Unchanged => Edit::Unchanged(why),
            setup::Edit::Changed(text, what) => Edit::Changed(text, what),
            setup::Edit::Refused(why) => Edit::Refused(why),
        },
        Edit::Refused(why) => match agents(text) {
            setup::Edit::Unchanged => Edit::Refused(why),
            setup::Edit::Changed(text, what) => Edit::Changed(text, format!("{what} (the status bar was {why})")),
            setup::Edit::Refused(also) => Edit::Refused(format!("{why}; {also}")),
        },
    })
}

/// The same for Codex, whose agent hooks are a block at the end of the file. An
/// edit by tables could put something into it, which would go with it later: so
/// it is taken out first, and `edit` is made of the rest.
pub(super) fn codex(text: &str, edit: impl Fn(&str) -> Result<Edit, String>, remove: bool) -> Result<Edit, String> {
    let rest = match setup::codex_remove(Some(text)) {
        setup::Edit::Changed(rest, _) => rest,
        setup::Edit::Unchanged => text.to_string(),
        setup::Edit::Refused(why) => return Ok(Edit::Refused(why)),
    };
    if remove {
        let had = rest != text;
        return Ok(match edit(&rest)? {
            Edit::Changed(text, what) if had => Edit::Changed(text, format!("{what}, remove the agent hooks")),
            Edit::Unchanged(_) | Edit::Refused(_) if had => Edit::Changed(rest, "remove the agent hooks".into()),
            other => other,
        });
    }
    let had = text.contains(CODEX_BEGIN);
    Ok(match both(Some(&rest), edit(&rest), setup::codex_install)? {
        Edit::Changed(new, _) if new == text => Edit::Unchanged("already set up".into()),
        // They were there, and are written anew at the end.
        Edit::Changed(new, what) if had => Edit::Changed(new, what.replace("add the agent hooks", "keep the agent hooks")),
        other => other,
    })
}

#[cfg(test)]
mod tests {
    use nyx_agents::setup::{claude_install, claude_remove};

    use super::super::codex_bar;
    use super::*;

    const OWN: &str = "model = \"o\"\n\n[[hooks.Stop]]\n\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"mine\"\n";

    fn install(text: &str) -> Edit {
        codex(text, |text| codex_bar::install(text, "/n/nyx", |_| false, false, false), false).unwrap()
    }

    fn remove(text: &str) -> Edit {
        codex(text, |text| codex_bar::remove(text, |_| false), true).unwrap()
    }

    fn changed(edit: Edit) -> (String, String) {
        match edit {
            Edit::Changed(text, what) => (text, what),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn codex_gets_both_and_loses_both() {
        let (text, what) = changed(install(OWN));
        assert!(what.contains("status line") && what.contains("agent hooks"), "{what}");
        assert!(text.starts_with(OWN), "what was there keeps its place: {text}");
        assert_eq!(install(&text), Edit::Unchanged("already set up".into()));
        assert_eq!(changed(remove(&text)).0.trim_end(), OWN.trim_end());
        assert!(matches!(remove(OWN), Edit::Unchanged(_)));
    }

    #[test]
    fn a_status_line_that_comes_later_does_not_get_into_the_block() {
        let setup::Edit::Changed(only, _) = setup::codex_install(Some(OWN)) else { panic!("not added") };
        let (text, what) = changed(install(&only));
        assert!(what.contains("keep the agent hooks"), "{what}");
        assert_eq!(text, changed(install(OWN)).0, "as if both came at once");
        let setup::Edit::Changed(rest, _) = setup::codex_remove(Some(&text)) else { panic!("not removed") };
        assert!(rest.contains("status_line_provider") && rest.contains("[mcp_servers.nyx]"), "{rest}");
    }

    #[test]
    fn a_status_line_of_somebody_else_does_not_keep_the_agent_hooks_out() {
        let edit = both(Some("{}"), Ok(Edit::Refused("skipped: there is one".into())), claude_install).unwrap();
        let (text, what) = changed(edit);
        assert!(text.contains("PermissionRequest") && what.contains("skipped: there is one"), "{what}");
        assert_eq!(both(Some(&text), Ok(Edit::Unchanged("already set up".into())), claude_install), Ok(Edit::Unchanged("already set up".into())));
        let gone = both(Some(&text), Ok(Edit::Unchanged("not set up".into())), claude_remove).unwrap();
        assert_eq!(changed(gone).0, "{}\n");
        assert_eq!(both(None, Err("not JSON".into()), claude_install), Err("not JSON".into()));
    }
}
