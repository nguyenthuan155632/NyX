//! What would be lost with a pane or a tab that a phone closes, and whether the person
//! was told of just that.

use std::time::SystemTime;

use nyx_remote::Closing;

use super::repos::hashed;

/// A pane with something in it that would be lost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub pane: u64,
    /// What, where a phone may know it.
    pub what: Option<String>,
    /// When the line of the shell began that runs there, where the shell says it. All that
    /// one line runs, one process after another, is one thing.
    pub line: Option<SystemTime>,
}

/// What a phone is told in place of closing it, which `running` makes of `lost`; `None`
/// when it is to be closed: nothing would be lost, or the person wants it by `force`. With
/// the word `listed` they do only for what that stood for.
pub fn told<A>(lost: Vec<Lost>, force: bool, listed: Option<&str>, running: impl FnOnce(Vec<Option<String>>) -> A) -> Option<Closing<A>> {
    let now = word(&lost);
    if lost.is_empty() || force && listed.is_none_or(|listed| listed == now) {
        return None;
    }
    Some(Closing { answer: running(lost.into_iter().map(|lost| lost.what).collect()), listed: Some(now) })
}

/// Stands for all of `lost`. Of a pane that is kept it says no more than the list does.
fn word(lost: &[Lost]) -> String {
    let one = |lost: &Lost| match lost.line {
        Some(began) => format!("{} since {began:?}\n", lost.pane),
        None => format!("{} {:?}\n", lost.pane, lost.what),
    };
    let lines: String = lost.iter().map(one).collect();
    hashed(lines.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(pane: u64, what: &str) -> Lost {
        Lost { pane, what: Some(what.into()), line: None }
    }

    /// Something of which the phone is not told what it is.
    fn kept(pane: u64) -> Lost {
        Lost { pane, what: None, line: None }
    }

    /// What is listed, and the word for it; `None` when it is closed.
    fn ask(lost: &[Lost], force: bool, listed: Option<&str>) -> Option<(usize, String)> {
        told(lost.to_vec(), force, listed, |all| all.len()).map(|closing| (closing.answer, closing.listed.unwrap()))
    }

    #[test]
    fn what_came_up_since_it_was_listed_is_not_closed() {
        let server = [runs(1, "pnpm dev"), kept(2)];
        let (count, listed) = ask(&server, false, None).unwrap();
        assert_eq!((count, listed.len()), (2, 16));
        assert_eq!(ask(&server, true, Some(&listed)), None);
        // An editor came, another command runs, the same runs elsewhere, one is no more.
        let others = [vec![server[0].clone(), server[1].clone(), runs(3, "the editor, with unsaved changes")], vec![runs(1, "vim"), kept(2)], vec![runs(3, "pnpm dev"), kept(2)], vec![kept(2)]];
        for now in others {
            let (count, new) = ask(&now, true, Some(&listed)).unwrap();
            assert!(count == now.len() && new != listed);
            assert_eq!(ask(&now, true, Some(&new)), None, "the person knows of these now");
        }
    }

    /// `while :; do curl …; sleep 1; done`, where the shell says when a line began.
    #[test]
    fn one_line_of_the_shell_is_one_thing_whatever_it_runs() {
        let began = |secs| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        let line = |what: Option<&str>, secs| Lost { pane: 1, what: what.map(Into::into), line: Some(began(secs)) };
        let (_, listed) = ask(&[line(Some("curl"), 5)], false, None).unwrap();
        for what in [Some("sleep"), None, Some("curl")] {
            assert_eq!(ask(&[line(what, 5)], true, Some(&listed)), None, "{what:?}");
        }
        // The next line is another thing, also when it runs the same, and so is an editor
        // with unsaved changes.
        for now in [line(Some("curl"), 6), Lost { pane: 2, ..line(Some("curl"), 5) }, runs(1, "the editor, with unsaved changes")] {
            assert!(ask(&[now], true, Some(&listed)).is_some());
        }
    }

    #[test]
    fn nothing_to_lose_is_closed_and_so_is_all_that_is_forced_without_a_word() {
        for (force, listed) in [(false, None), (true, None), (true, Some("5f0c9a7be21d4408"))] {
            assert_eq!(ask(&[], force, listed), None);
        }
        assert_eq!(ask(&[runs(1, "vim")], true, None), None, "as an app from before asks");
        assert!(ask(&[runs(1, "vim")], false, Some("5f0c9a7be21d4408")).is_some());
    }
}
