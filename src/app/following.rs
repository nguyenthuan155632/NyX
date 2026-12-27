//! From a finding of a review to its lines in the editor, and back.
//!
//! What a finding leads to is a file of its repository, shown in the editor
//! that has it open, or in a new tab. Only NyX's own editor, while it runs in
//! the pane, is sent anything, and only the sequence that asks it to show
//! lines (`nyx_edit::reviewed`): no other program sees a byte, and that editor
//! changes no text for it. It answers whether its text has the lines as they
//! were reviewed, which the finding's page tells.
//!
//! Where the person was is kept for ⌘[, for as long as the review is there.

use nyx_edit::reviewed::{Reviewed, Said, Show};
use nyx_review::{Change, ReviewId, source};

use super::pilot::repair::make_again;
use super::*;
use crate::gitpanel::Spot;
use crate::gitpanel::findings::{Ask, At, Edit, InEditor};

/// The most places kept to go back to.
const TRAIL: usize = 32;

/// Where the person was when they followed a finding.
struct From {
    window: WindowId,
    pane: Option<u64>,
    spot: Spot,
    review: ReviewId,
    /// How the editor was that had the file open already.
    editor: Option<Was>,
}

struct Was {
    pane: u64,
    /// The file it had open.
    file: Option<PathBuf>,
    caret: Option<(usize, usize)>,
    preview: bool,
}

impl Was {
    fn new(pane: &Pane) -> Was {
        Was { pane: pane.id, file: pane.editor_file().map(Path::to_path_buf), caret: pane.edit_pos, preview: pane.preview.is_some() }
    }

    /// Whether the editor in `pane` has that file still. In another one the
    /// place says nothing.
    fn is_in(&self, pane: &Pane) -> bool {
        self.file.is_some() && pane.editor_file() == self.file.as_deref()
    }
}

/// The lines an editor was asked to show.
struct Shown {
    at: At,
    lines: Reviewed,
    /// Its answer, once it came.
    same: Option<bool>,
    /// The editor that gave it, as it names itself: whichever comes to the pane
    /// after it has not said so.
    by: Option<String>,
    /// Counts what was asked: the last one has the mark.
    turn: u64,
}

/// The lines of a place in an editor that says it has them as reviewed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) struct Marked<'a> {
    pub(in crate::app) at: &'a At,
    pub(in crate::app) pane: u64,
    /// The editor, as it names itself.
    pub(in crate::app) by: &'a str,
}

/// See the module.
#[derive(Default)]
pub(crate) struct Following {
    trail: Vec<From>,
    /// By pane.
    shown: HashMap<u64, Shown>,
    turns: u64,
}

impl Following {
    fn leave(&mut self, from: From) {
        if self.trail.len() == TRAIL {
            self.trail.remove(0);
        }
        self.trail.push(from);
    }

    /// The last place in `window` that was left.
    fn back(&mut self, window: WindowId) -> Option<From> {
        let i = self.trail.iter().rposition(|f| f.window == window)?;
        Some(self.trail.remove(i))
    }

    /// The editor in `pane` shows another place now, or `None` it can mark.
    pub(in crate::app) fn asked(&mut self, pane: u64, at: At, lines: Option<Reviewed>) {
        match lines {
            Some(lines) => {
                self.turns += 1;
                self.shown.insert(pane, Shown { at, lines, same: None, by: None, turn: self.turns });
            }
            None => drop(self.shown.remove(&pane)),
        }
    }

    /// The editor in `pane`, which names itself `by`, answered: what became of
    /// the lines asked for, or nothing, once it has none to mark any more.
    /// Whether that is new.
    pub(in crate::app) fn said(&mut self, pane: u64, by: Option<&str>, answer: &str) -> bool {
        if answer.is_empty() {
            return self.shown.remove(&pane).is_some();
        }
        let Some((said, shown)) = Said::parse(answer).zip(self.shown.get_mut(&pane)) else {
            return false;
        };
        // An answer about the lines asked for before these is late.
        if said.asked != shown.lines {
            return false;
        }
        shown.by = by.map(String::from);
        shown.same.replace(said.same) != Some(said.same)
    }

    /// The lines that the editors of the panes `in_view` have as reviewed, the
    /// ones asked for last first.
    pub(in crate::app) fn marked(&self, in_view: impl Fn(u64) -> bool) -> Vec<Marked<'_>> {
        let mut all: Vec<_> = self.shown.iter().filter(|(pane, s)| s.same == Some(true) && in_view(**pane)).collect();
        all.sort_by_key(|(_, s)| std::cmp::Reverse(s.turn));
        all.into_iter().filter_map(|(pane, s)| Some(Marked { at: &s.at, pane: *pane, by: s.by.as_deref()? })).collect()
    }

    /// The panes whose lines are of a place that is `over`; nothing is known
    /// of them after this.
    fn take(&mut self, over: impl Fn(&At) -> bool) -> Vec<u64> {
        self.shown.extract_if(|_, s| over(&s.at)).map(|(pane, _)| pane).collect()
    }

    /// The reviews are others by `change`: nothing is kept of one that is not
    /// `there` any more, dismissed or too old, and the places of a finding
    /// that changed may be others. The panes to unmark, as from `take`.
    fn keep(&mut self, there: impl Fn(&ReviewId) -> bool, change: &Change) -> Vec<u64> {
        self.trail.retain(|f| there(&f.review));
        let changed = match change {
            Change::Moved { review, finding } | Change::Published { review, finding, .. } => Some((review, finding)),
            _ => None,
        };
        self.take(|at| !there(&at.review) || changed == Some((&at.review, &at.finding)))
    }

    fn in_editor(&self) -> Vec<InEditor> {
        let mut all: Vec<_> = self.shown.iter().filter_map(|(pane, s)| Some((*pane, InEditor { at: s.at.clone(), same: s.same? }))).collect();
        all.sort_by_key(|(pane, _)| *pane);
        all.into_iter().map(|(_, e)| e).collect()
    }
}

/// What to ask an editor that has the file open already: the lines, if they
/// can be marked, or else only where they are.
pub(in crate::app) fn show_of(to: &Edit) -> Show {
    to.lines.map_or(Show::At(to.line, 1), Show::Lines)
}

/// How another editor opens the file. Only NyX's own can mark lines, and
/// knows the option that says which.
fn opens_at(to: &Edit, editor: startup::Editor) -> startup::At {
    startup::At { line: to.line as usize, col: None, reviewed: to.lines.filter(|_| editor != startup::Editor::External) }
}

/// Ask the editor in `pane` to `show` something. False, and nothing is
/// written, unless NyX's own editor (`own`) runs there and has asked for keys
/// no other program takes.
fn tell(pane: &Pane, own: bool, show: &Show) -> bool {
    let takes = own && !pane.ended && input::editor_mode(pane.mode());
    if takes {
        pane.write(show.sequence().into_bytes());
    }
    takes
}

impl App {
    /// Do what the person asked of a review in the panel of `wid`.
    pub(super) fn review_ask(&mut self, wid: WindowId, ask: Ask) {
        match ask {
            Ask::Edit(to) => self.follow_finding(wid, to),
            Ask::Dismiss(review) => {
                if let Some(change) = self.reviews.dismiss(&review) {
                    self.reviews_changed(&change);
                }
            }
            Ask::Terminal(review) => {
                if let Some(&pane) = self.review_panes.get(&review) {
                    self.reveal_pane(pane);
                }
            }
            Ask::Move(at, to) => match self.reviews.rebind(&at.review, &at.finding, at.location, to) {
                Ok(change) => self.reviews_changed(&change),
                Err(why) => self.say_in_git(wid, "Not moved:", &format!("{why}.")),
            },
            Ask::Repair { what, text, of } => self.ask_repair(wid, &what, &text, of),
            Ask::Say(of, say) => {
                for (review, findings) in of {
                    match say.tell(&mut self.reviews, &review, &findings) {
                        Ok(change) => self.reviews_changed(&change),
                        Err(why) => self.say_in_git(wid, "Not changed:", &format!("{why}.")),
                    }
                }
            }
        }
    }

    /// The reviews are others by `change`: every panel has them, and what was
    /// kept for what is gone goes.
    pub(super) fn reviews_changed(&mut self, change: &Change) {
        let reviews = self.reviews.reviews();
        let over = self.following.keep(|id| reviews.iter().any(|r| r.id == *id), change);
        self.unmark(over);
        self.review_panes.retain(|id, _| reviews.iter().any(|r| r.id == *id));
        if matches!(change, Change::Started(_)) {
            // With the first review, the title bars begin to tell of them.
            for wid in self.windows.keys().copied().collect::<Vec<_>>() {
                self.sync_sidebar(wid);
            }
        }
        for win in self.windows.values_mut() {
            win.git.show_reviews(&reviews, Some(change));
            make_again(&mut win.pilot, &win.git);
            win.window.request_redraw();
        }
        self.reviews_came(&reviews);
    }

    /// Show the place `to` in the editor.
    fn follow_finding(&mut self, wid: WindowId, to: Edit) {
        // The file may have gone since the panel looked, or be a link out of
        // the repository by now.
        let file = match source::inside(&to.root, &to.path) {
            Ok(file) => file,
            Err(why) => return self.say_in_git(wid, "Not opened:", &format!("{}: {why}.", to.path)),
        };
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let mut from = From { window: wid, pane: self.focused_pane(wid), spot: win.git.spot(), review: to.at.review.clone(), editor: None };
        if !self.select_open_file(wid, &file) {
            return self.open_finding(wid, from, to);
        }
        // Also when its pane had the focus all along.
        self.git_lets_go(wid, true);
        let Some(pane) = self.focused(wid) else {
            return;
        };
        let was = Was::new(pane);
        let (id, preview) = (was.pane, was.preview);
        from.editor = Some(was);
        self.following.leave(from);
        if preview {
            self.toggle_preview(id);
        }
        if self.tell_editor(id, &show_of(&to)) {
            self.following.asked(id, to.at, to.lines);
            self.tell_panels();
        } else {
            self.say_in_git(wid, &format!("Line {}:", to.line), "the file is open in an editor that NyX cannot ask to go there, or to mark it.");
        }
    }

    /// `follow_finding` to a file that no editor in the window has open.
    fn open_finding(&mut self, wid: WindowId, from: From, to: Edit) {
        let editor = startup::editor(&self.config);
        let at = opens_at(&to, editor);
        let lines = at.reviewed;
        let before = self.focused_pane(wid);
        if let Err(err) = self.add_tab_at(wid, Some(to.root), Some((&to.path, editor)), Some(at)) {
            eprintln!("nyx: cannot open tab: {err}");
            return self.say_in_git(wid, "Not opened:", &format!("{err}."));
        }
        self.following.leave(from);
        if let Some(id) = self.focused_pane(wid).filter(|&id| Some(id) != before) {
            self.following.asked(id, to.at, lines);
        }
        if editor == startup::Editor::External {
            self.say_in_git(wid, "Not marked:", "only NyX's own editor marks lines, and [finder] editor names another.");
        }
        self.tell_panels();
    }

    /// ⌘[ where it is not a web page's: back to where the last finding was
    /// followed from, the tab, the pane, the page of the panel and how far it
    /// was scrolled. False when there is nowhere to go back to.
    pub(super) fn back_from_finding(&mut self, wid: WindowId) -> bool {
        let on_page = self.focused(wid).is_some_and(|p| p.web.is_some()) && !self.windows.get(&wid).is_some_and(Win::git_keys);
        let Some(from) = (!on_page).then(|| self.following.back(wid)).flatten() else {
            return false;
        };
        if let Some(was) = from.editor.filter(|was| self.panes.get(&was.pane).is_some_and(|pane| was.is_in(pane))) {
            // The caret goes back too, and with it the mark.
            if let Some((line, col)) = was.caret
                && self.tell_editor(was.pane, &Show::At(line as u32, col as u32))
            {
                self.following.shown.remove(&was.pane);
            }
            if was.preview && self.panes.get(&was.pane).is_some_and(|p| p.preview.is_none()) {
                self.toggle_preview(was.pane);
            }
        }
        // A pane closed since leaves the person where they are.
        let tab = from.pane.and_then(|id| Some((self.windows.get(&wid)?.tabs.iter().position(|t| t.tree.contains(id))?, id)));
        if let Some((index, id)) = tab {
            self.select_tab(wid, index);
            self.focus_pane(wid, id);
        }
        // The panel is with that pane's repository first: following it after
        // would take the page away again.
        self.sync_sidebar(wid);
        let (there, open) = self.windows.get(&wid).map_or((false, false), |w| (w.git.has(&from.spot), w.git.open));
        if there {
            if !open {
                self.toggle_git(wid);
            }
            self.git_takes_keys(wid);
            // Also from a draft of Pilot, as ⇧⌘G has them.
            self.lend_keys(wid, crate::pilot::Lends::Beside);
            if let Some(win) = self.windows.get_mut(&wid) {
                win.git.return_to(&from.spot);
            }
        } else {
            self.say_in_git(wid, "Not shown:", &format!("the finding is in {}, and this pane is not.", from.spot.place()));
        }
        self.tell_panels();
        self.relayout(wid);
        self.mark_session();
        self.update_ime_area(wid);
        self.redraw(wid);
        true
    }

    /// `tell` the editor in pane `id`.
    fn tell_editor(&mut self, id: u64, show: &Show) -> bool {
        let own = self.own_editor(id);
        self.panes.get(&id).is_some_and(|pane| tell(pane, own, show))
    }

    /// The editor in pane `id`, NyX's own, says what became of the lines.
    pub(super) fn editor_said(&mut self, id: u64, answer: &str) {
        let by = self.panes.get(&id).and_then(|p| p.edit_door.as_ref()).map(|door| door.key.clone());
        if self.following.said(id, by.as_deref(), answer) {
            self.tell_panels();
        }
    }

    /// No lines are marked in the editors of `panes` any more.
    fn unmark(&mut self, panes: Vec<u64>) {
        if panes.is_empty() {
            return;
        }
        for id in panes {
            self.tell_editor(id, &Show::Nothing);
        }
        self.tell_panels();
    }

    /// The panel of `wid` read something: lines that it knows not to be there
    /// any more are not marked in an editor either, and a request to repair them
    /// says how they are now. Only that one is asked, as another can have read the
    /// same place before it was as it is now.
    pub(super) fn see_places(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if make_again(&mut win.pilot, &win.git) {
            win.window.request_redraw();
        }
        let lost = self.following.take(|at| win.git.lost(at));
        self.unmark(lost);
    }

    /// Panes closed: nothing is known of their editors, and there is no way
    /// back in a window that is gone.
    pub(super) fn editors_closed(&mut self) {
        self.following.trail.retain(|f| self.windows.contains_key(&f.window));
        let before = self.following.shown.len();
        self.following.shown.retain(|id, _| self.panes.contains_key(id));
        if self.following.shown.len() != before {
            self.tell_panels();
        }
    }

    fn tell_panels(&mut self) {
        let all = self.following.in_editor();
        for win in self.windows.values_mut() {
            win.git.show_in_editor(&all);
            win.window.request_redraw();
        }
    }

    /// Say it over the panel of `wid`, or in the status bar when that is
    /// closed, as it is by itself in a narrow window once an editor shows.
    fn say_in_git(&mut self, wid: WindowId, strong: &str, text: &str) {
        match self.windows.get_mut(&wid).filter(|w| w.git.open) {
            Some(win) => {
                win.git.notify(strong, text);
                win.window.request_redraw();
            }
            None => self.say(format!("{strong} {text}")),
        }
    }
}

#[cfg(test)]
#[path = "following_tests.rs"]
mod tests;
