//! Discarding changes that are not staged: what is asked first, what is told
//! after it, and having them back. The files are `Repo::discard`'s.

use nyx_git::{Discard, Discarded};

use super::*;
use crate::discards;
use crate::gitpanel::dialog::{Confirm, Dialog};
use crate::gitpanel::shared::plural;

/// The answers of the dialogs.
pub(super) const DISCARD: &str = "discard";
pub(super) const UNDO: &str = "undo_discard";
pub(super) const COPY_PLACE: &str = "copy_discarded";

/// Most names that the dialog has.
const NAMED: usize = 8;

/// What is asked, and what was discarded last.
#[derive(Default)]
pub(super) struct Discarding {
    /// The files that the dialog names.
    asked: Vec<PathBuf>,
    /// The last one, which Undo takes back, and where.
    last: Option<Last>,
    /// Its banner shows.
    shown: bool,
}

struct Last {
    root: PathBuf,
    done: Discarded,
    /// Undo was chosen, and is not answered yet.
    going_back: bool,
}

/// A file with what becomes of it.
type Going<'a> = (&'a FileChange, Discard);

/// "3 files go back to the last commit; 1 new file is removed". `staged` has what
/// is staged.
fn becomes(going: &[Going], staged: &[FileChange]) -> String {
    let is_staged = |file: &FileChange| staged.iter().any(|s| s.path == file.path);
    let count = |is: &dyn Fn(&Going) -> bool| going.iter().filter(|g| is(g)).count();
    let to_index = count(&|(f, d)| *d == Discard::Restore && is_staged(f));
    let to_commit = count(&|(f, d)| *d == Discard::Restore && !is_staged(f));
    let removed = count(&|(_, d)| *d == Discard::Remove);
    let parts = [
        (to_commit, "file goes back to the last commit", "files go back to the last commit"),
        (to_index, "file goes back to what is staged of it", "files go back to what is staged of them"),
        (removed, "new file is removed", "new files are removed"),
    ];
    parts.into_iter().filter(|(n, ..)| *n > 0).map(|(n, one, many)| plural(n as u64, one, many)).collect::<Vec<_>>().join("; ")
}

/// Asks before `going` is discarded. `left` are why others are not, a sentence
/// for each.
pub(super) fn dialog(going: &[Going], staged: &[FileChange], left: &[String]) -> Dialog {
    let (mut title, mut text) = (Vec::new(), Vec::new());
    match going {
        [(file, does)] => {
            title.push(Span::plain(if *does == Discard::Remove { "Remove " } else { "Discard the changes of " }));
            title.push(Span::mono(&file.display_path()));
            title.push(Span::plain("?"));
        }
        many => {
            title.push(Span::plain(&format!("Discard {} changes?", many.len())));
            for (i, (file, _)) in many.iter().take(NAMED).enumerate() {
                text.push(Span::plain(if i > 0 { ", " } else { "" }));
                text.push(Span::mono(&file.display_path()));
            }
            text.push(Span::plain(&if many.len() > NAMED { format!(" and {} more. ", many.len() - NAMED) } else { ". ".into() }));
        }
    }
    text.push(Span::plain(&format!("{}. Kept for 14 days: Undo has it back.", becomes(going, staged))));
    match left {
        [] => {}
        [why] => text.push(Span::plain(&format!(" Not discarded: {why}."))),
        [why, more @ ..] => text.push(Span::plain(&format!(" Not discarded: {why}, and {} more.", more.len()))),
    }
    text.retain(|span| !span.text.is_empty());
    Dialog::new(DISCARD, title, text, "Discard", Confirm::CmdBackspace)
}

/// The button that asks to discard file `f` of group `g`, when it can be.
pub(super) fn discard_button(g: Group, f: &FileChange) -> Option<RowButton> {
    f.discard(g).ok()?;
    Some(RowButton { button: ButtonView { label: "Discard…".into(), keys: Some("⌫".into()), ..ButtonView::default() }, action: ACT_DISCARD })
}

/// The button on the label of group `g`, for all of its files.
pub(super) fn discard_all_button(st: &Status, g: Group) -> Option<ActionView> {
    let action = match g {
        Group::Staged => return None,
        Group::Unstaged => ACT_DISCARD_UNSTAGED,
        Group::Untracked => ACT_DISCARD_UNTRACKED,
    };
    files(st, g).iter().any(|f| f.discard(g).is_ok()).then(|| ActionView {
        button: ButtonView { label: "Discard all…".into(), kind: ButtonKind::Ghost, ..ButtonView::default() },
        action,
    })
}

impl Overview {
    /// Ask to discard the file of `group` at `path`, or say why it cannot be.
    pub(super) fn ask_discard(&mut self, group: Group, path: &std::path::Path, ctx: &Ctx) -> Reply {
        self.ask_discards(group, |file| file.path == path, ctx)
    }

    /// The same for all files of `group`.
    pub(super) fn ask_discard_all(&mut self, group: Group, ctx: &Ctx) -> Reply {
        self.ask_discards(group, |_| true, ctx)
    }

    fn ask_discards(&mut self, group: Group, is: impl Fn(&FileChange) -> bool, ctx: &Ctx) -> Reply {
        // Of a status kept from last time nothing is known.
        let Some(st) = Self::status(ctx).filter(|_| !ctx.git.kept) else {
            return Reply::Handled;
        };
        let (mut going, mut left) = (Vec::new(), Vec::new());
        for file in files(st, group).iter().filter(|file| is(file)) {
            match file.discard(group) {
                Ok(does) => going.push((file, does)),
                Err(why) => left.push(why.to_string()),
            }
        }
        if going.is_empty() {
            self.problem = left.into_iter().next().map(not_discarded);
            return Reply::Handled;
        }
        self.discarding.asked = going.iter().map(|(file, _)| file.path.clone()).collect();
        Reply::Confirm(dialog(&going, &st.staged, &left))
    }

    /// The dialog was confirmed.
    pub(super) fn discard(&mut self, ctx: &Ctx) -> Reply {
        let paths = std::mem::take(&mut self.discarding.asked);
        if paths.is_empty() {
            return Reply::Handled;
        }
        self.problem = None;
        let job = Job::on_repo(INDEX, DISCARD, move |repo| {
            let paths: Vec<&std::path::Path> = paths.iter().map(PathBuf::as_path).collect();
            repo.discard(&paths, &discards::needed()?)
        });
        ctx.run(job.changing());
        Reply::Handled
    }

    pub(super) fn discarded(&mut self, done: Done, ctx: &Ctx) -> Reply {
        match done.take::<Discarded>() {
            Ok(done) => {
                self.discarding.last = Some(Last { root: Self::root(ctx), done, going_back: false });
                self.discarding.shown = true;
            }
            Err(why) => self.problem = Some(not_discarded(why.to_string())),
        }
        Reply::Handled
    }

    /// Have the last discard back.
    pub(super) fn undo_discard(&mut self, ctx: &Ctx) -> Reply {
        let Some(last) = self.discarding.last.as_mut().filter(|last| !last.going_back) else {
            return Reply::Handled;
        };
        last.going_back = true;
        self.problem = None;
        let id = last.done.id.clone();
        ctx.run(Job::on_repo(INDEX, UNDO, move |repo| repo.undo_discard(&id, &discards::needed()?)).changing());
        Reply::Handled
    }

    pub(super) fn discard_undone(&mut self, done: Done) -> Reply {
        let Err(why) = done.take::<usize>() else {
            self.discarding.last = None;
            return Reply::Handled;
        };
        let Some(last) = self.discarding.last.as_mut() else {
            return Reply::Handled;
        };
        last.going_back = false;
        // It names a folder, which a banner would cut.
        let text = vec![Span::plain(&format!("{why}."))];
        Reply::Confirm(Dialog::new(COPY_PLACE, vec![Span::plain("Nothing was put back")], text, "Copy the folder's path", Confirm::CmdEnter).primary())
    }

    /// Where the last discard is kept, for the clipboard.
    pub(super) fn copy_place(&self) -> Reply {
        let place = self.discarding.last.as_ref().zip(discards::folder()).map(|(last, kept)| nyx_git::kept_copy(&kept, &last.root, &last.done.id));
        place.map_or(Reply::Handled, |place| Reply::Command(Command::Copy(place.display().to_string())))
    }

    /// Esc puts the banner away; `z` still has it back.
    pub(super) fn hide_discarded(&mut self) -> bool {
        std::mem::take(&mut self.discarding.shown) && self.discarding.last.is_some()
    }

    /// The banner after a discard, with Undo.
    pub(super) fn discarded_banner(&self) -> Option<BannerView> {
        let last = self.discarding.last.as_ref().filter(|_| self.discarding.shown)?;
        let (restored, removed) = (last.done.restored, last.done.removed);
        let parts = [(restored, "file went back", "files went back"), (removed, "new file was removed", "new files were removed")];
        let parts: Vec<String> = parts.into_iter().filter(|(n, ..)| *n > 0).map(|(n, one, many)| plural(n as u64, one, many)).collect();
        let label = if last.going_back { "Undoing…" } else { "Undo" };
        Some(BannerView {
            strong: "Discarded.".into(),
            text: format!("{}. Kept for 14 days.", parts.join(", ")),
            action: Some(ButtonView { label: label.into(), keys: Some("z".into()), disabled: last.going_back, ..ButtonView::default() }),
        })
    }
}

fn not_discarded(why: String) -> Problem {
    Problem { strong: "Not discarded.".into(), text: format!("{why}."), retry: None }
}

#[cfg(test)]
#[path = "discarding_tests.rs"]
mod tests;
