//! What the person makes of findings: their status, whether they checked
//! them, which are issues of their own, and the text that asks for a repair.
//! A key says it at once and the same key takes it back, so nothing is asked
//! first; a small menu has all of it for whoever does not know the keys.
//!
//! In the list a key is about the rows that are marked, or else the selected
//! one, and only ever about rows that show. A row, and the page of one, stand
//! for all findings that are together there: they are one issue, whoever's
//! words are read. Who thinks otherwise takes one out first.

use std::collections::HashSet;

use nyx_review::repair::{self, Pick, Repair};
use nyx_review::{Change, FindingId, Service, Status};

use super::*;
use crate::ui::Hit;
use crate::ui::git::bar::{BarKind, BarView};
use crate::ui::git::popover::{PopRow, Popover};
use crate::ui::git::{ActionView, ButtonKind, Hint, Icon, Tone};

const ASSIGN: &str = "finding_assign";
/// The entries of the menu from here on, each as the item of a click on it
/// ([`Entry::ALL`]).
const ENTRY: u32 = 0x5247_0000;

/// What the person says of some findings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Say {
    /// `to` whom, when they are assigned.
    Status { status: Status, to: Option<String> },
    /// They looked again: whether it is gone, or that they did not after all.
    Checked(Option<bool>),
    /// They are issues of their own, or not any more.
    Apart(bool),
}

impl Say {
    /// Say it to `service`, of `findings` of `review`.
    pub fn tell(&self, service: &mut Service, review: &ReviewId, findings: &[FindingId]) -> Result<Change, String> {
        match self {
            Say::Status { status, to } => service.say(review, findings, *status, to.clone()),
            Say::Checked(passed) => service.checked(review, findings, *passed),
            Say::Apart(apart) => service.set_apart(review, findings, *apart),
        }
    }
}

/// The findings an agent is asked to repair, in their order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repairs {
    pub findings: Vec<(ReviewId, FindingId)>,
    /// They are several things to fix, and not one that several reviewers found.
    pub several: bool,
}

/// Findings, each of its review.
pub(super) type Meant<'a> = Vec<(&'a Arc<Review>, usize)>;

/// An entry of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Status(Status),
    Checked(bool),
    Apart(bool),
    Repair,
    Copy,
}

impl Entry {
    const ALL: [Entry; 11] = [
        Entry::Status(Status::Open),
        Entry::Status(Status::Acknowledged),
        Entry::Status(Status::Assigned),
        Entry::Status(Status::Resolved),
        Entry::Status(Status::Dismissed),
        Entry::Checked(true),
        Entry::Checked(false),
        Entry::Apart(true),
        Entry::Apart(false),
        Entry::Repair,
        Entry::Copy,
    ];

    fn hit(self) -> Hit {
        Hit::GitItem(ENTRY + Entry::ALL.iter().position(|e| *e == self).unwrap_or(0) as u32)
    }
}

/// The findings a dialog is about, and what the menu and the marks are.
#[derive(Default)]
pub(super) struct Making {
    /// The menu is open, on this entry. Others come and go with what is
    /// found meanwhile, and it stays the one that ↩ is for.
    menu: Option<Entry>,
    /// The rows picked, by the id of one of their findings.
    marks: HashSet<String>,
    /// Whom the dialog asks about.
    assigning: Vec<(ReviewId, Vec<FindingId>)>,
}

/// A status, as an icon, a tone and a word.
pub(super) fn status(s: Status) -> (Icon, Tone, &'static str) {
    match s {
        Status::Open => (Icon::Comment, Tone::Text2, "Open"),
        Status::Acknowledged => (Icon::Check, Tone::Blue, "Acknowledged"),
        Status::Assigned => (Icon::Clock, Tone::Purple, "Assigned"),
        Status::Dismissed => (Icon::Cross, Tone::Dim, "Dismissed"),
        Status::Resolved => (Icon::Check, Tone::Mint, "Resolved"),
    }
}

/// "3 findings".
pub(super) fn findings(n: usize) -> String {
    if n == 1 { "1 finding".into() } else { format!("{n} findings") }
}

/// `of` by its reviews, as they are asked for.
fn by_review(of: &Meant) -> Vec<(ReviewId, Vec<FindingId>)> {
    let mut all: Vec<(ReviewId, Vec<FindingId>)> = Vec::new();
    for (review, i) in of {
        let id = review.items[*i].id();
        match all.iter_mut().find(|(r, _)| *r == review.id) {
            Some((_, ids)) => ids.push(id),
            None => all.push((review.id.clone(), vec![id])),
        }
    }
    all
}

/// What is asked for with `made`, in a few words.
fn what(of: &Meant, several: bool, made: &Repair) -> String {
    let title = of.first().map(|(review, i)| review.items[*i].finding.title.clone()).filter(|_| !several);
    title.unwrap_or_else(|| findings(made.asked))
}

fn ask(of: Vec<(ReviewId, Vec<FindingId>)>, say: Say) -> Reply {
    if of.is_empty() { Reply::Handled } else { Reply::Command(Command::Review(Ask::Say(of, say))) }
}

impl Findings {
    /// The findings a key is about: those of the page, or of the rows
    /// marked, or of row `row`.
    fn meant<'a>(&self, page: &Page, row: Option<usize>, ctx: &Ctx<'a>) -> Meant<'a> {
        let rows = match page {
            Page::Detail(id) => return find(id, ctx).map(|(r, i)| self.together(r, i, ctx).into_iter().map(|m| (r, m)).collect()).unwrap_or_default(),
            Page::List => Some(self.marked(ctx)).filter(|m| !m.is_empty()).unwrap_or_else(|| row.into_iter().collect()),
        };
        let of = |row: usize| self.finding(row, ctx).map(|(r, i)| self.together(r, i, ctx).into_iter().map(move |m| (r, m)));
        rows.into_iter().filter_map(of).flatten().collect()
    }

    /// The rows that are marked and show, from the top.
    pub(super) fn marked(&self, ctx: &Ctx) -> Vec<usize> {
        self.rows_with(&self.making.marks, ctx)
    }

    /// Nothing is picked of the findings `of` any more: something was said of
    /// them. What else is picked stays, as a filter may hide it now.
    fn unmark(&mut self, of: &[(ReviewId, Vec<FindingId>)]) {
        for (review, ids) in of {
            for id in ids {
                self.making.marks.remove(&format!("{review}/{id}"));
            }
        }
    }

    /// Space: row `row` is picked, or not any more.
    fn mark_row(&mut self, row: Option<usize>, ctx: &Ctx) -> Reply {
        let Some((row, id)) = row.filter(|&row| self.finding(row, ctx).is_some()).and_then(|row| Some((row, self.id(row, ctx)?))) else {
            return Reply::Handled;
        };
        if self.marked(ctx).contains(&row) {
            let marks = std::mem::take(&mut self.making.marks);
            self.making.marks = marks.into_iter().filter(|m| self.row(m, ctx) != Some(row)).collect();
        } else {
            self.making.marks.insert(id);
        }
        // With the bar there, there is less room for the list.
        Reply::Select(row)
    }

    /// The reviews are others: marks of what is gone go, and the menu when
    /// what it is about did.
    pub(super) fn keep_making(&mut self, page: &Page, row: Option<usize>, ctx: &Ctx) {
        self.making.marks.retain(|id| find(id, ctx).is_some());
        if self.has_menu() && self.meant(page, row, ctx).is_empty() {
            self.shut_menu();
        }
    }

    /// The findings meant are `status`, or open again when all are.
    fn say_status(&mut self, of: &Meant, status: Status) -> Reply {
        if of.is_empty() {
            return Reply::Handled;
        }
        if status == Status::Assigned {
            return self.ask_assign(of);
        }
        let all = of.iter().all(|(r, i)| r.items[*i].status() == status);
        self.said(by_review(of), Say::Status { status: if all { Status::Open } else { status }, to: None })
    }

    fn say_checked(&mut self, of: &Meant, passed: bool) -> Reply {
        let all = of.iter().all(|(r, i)| r.items[*i].verification.as_ref().is_some_and(|v| v.passed == passed));
        self.said(by_review(of), Say::Checked(if all { None } else { Some(passed) }))
    }

    fn said(&mut self, of: Vec<(ReviewId, Vec<FindingId>)>, say: Say) -> Reply {
        self.unmark(&of);
        ask(of, say)
    }

    fn ask_assign(&mut self, of: &Meant) -> Reply {
        self.making.assigning = by_review(of);
        let title = vec![Span::plain(&format!("Assign {} to", if of.len() == 1 { "this finding".into() } else { findings(of.len()) }))];
        let text = vec![Span::plain("Whoever works on it: a person, an agent, a terminal. It is only written down here.")];
        Reply::Confirm(Dialog::name(ASSIGN, title, text, "Assign"))
    }

    /// The dialog's answer, if it is one of these.
    pub(super) fn assigned(&mut self, tag: &str, text: &str) -> Option<Reply> {
        if tag != ASSIGN {
            return None;
        }
        let of = std::mem::take(&mut self.making.assigning);
        // One line, as long as a name may be.
        let mut to = text.split_whitespace().collect::<Vec<_>>().join(" ");
        while to.len() > nyx_review::limits::MAX_AGENT {
            to.pop();
        }
        if to.is_empty() {
            return Some(Reply::Handled);
        }
        Some(self.said(of, Say::Status { status: Status::Assigned, to: Some(to) }))
    }

    /// `b`: the finding of page `id` is an issue of its own, or may be shown
    /// with others again.
    fn turn_apart(&self, id: &str, ctx: &Ctx) -> Reply {
        let Some((review, i)) = find(id, ctx) else {
            return Reply::Handled;
        };
        let apart = review.items[i].apart;
        if !apart && self.together(review, i, ctx).len() < 2 {
            return Reply::Handled;
        }
        ask(by_review(&vec![(review, i)]), Say::Apart(!apart))
    }

    /// The text that asks for a repair, and what of: the finding whose page
    /// shows, or all that a key in the list is about.
    fn request<'a>(&self, page: &Page, row: Option<usize>, ctx: &Ctx<'a>) -> Option<(Meant<'a>, Repair)> {
        let of = match page {
            Page::Detail(id) => find(id, ctx).into_iter().collect(),
            Page::List => self.meant(page, row, ctx),
        };
        let made = self.request_of(&of)?;
        Some((of, made))
    }

    fn request_of(&self, of: &Meant) -> Option<Repair> {
        let picks: Vec<Pick> = of.iter().map(|(review, item)| Pick { review, item: *item, places: self.places(review, *item) }).collect();
        (!picks.is_empty()).then(|| repair::request(&picks))
    }

    /// The request to repair the findings `of` as it is made now, with what they
    /// are. `None` when one of them is gone, or it is not known where it is.
    pub(super) fn repair_again(&self, of: &Repairs, ctx: &Ctx) -> Option<(String, String)> {
        let find = |(id, finding): &(ReviewId, FindingId)| {
            let review = ctx.reviews.iter().find(|r| r.id == *id)?;
            let item = review.items.iter().position(|i| i.is(finding))?;
            self.is_read(review, item).then_some((review, item))
        };
        let meant: Meant = of.findings.iter().map(find).collect::<Option<_>>()?;
        let made = self.request_of(&meant)?;
        Some((what(&meant, of.several, &made), made.text))
    }

    /// It goes in a draft of Pilot, for the person to send to an agent.
    fn ask_repair(&self, page: &Page, row: Option<usize>, ctx: &Ctx) -> Reply {
        let Some((of, made)) = self.request(page, row, ctx) else {
            return Reply::Handled;
        };
        // Reviewers who found the same are one row, and so one thing to fix.
        let several = *page == Page::List && self.marked(ctx).len() > 1;
        let what = what(&of, several, &made);
        let findings = of.iter().map(|(review, i)| (review.id.clone(), review.items[*i].id())).collect();
        Reply::Command(Command::Review(Ask::Repair { what, text: made.text, of: Repairs { findings, several } }))
    }

    pub(super) fn repair_clicked(&self, page: &Page, ctx: &Ctx) -> Reply {
        self.ask_repair(page, ctx.selected, ctx)
    }

    /// It goes to the clipboard.
    fn copy_request(&self, page: &Page, row: Option<usize>, ctx: &Ctx) -> Reply {
        let Some((_, made)) = self.request(page, row, ctx) else {
            return Reply::Handled;
        };
        let left = if made.left > 0 { format!("; {} more did not fit", made.left) } else { String::new() };
        Reply::Command(Command::CopyLines(made.text, format!("the request to repair {}{left}.", findings(made.asked))))
    }

    /// A key of this file, on a page or on row `row`; `None` for any other.
    pub(super) fn making_key(&mut self, page: &Page, row: Option<usize>, letter: &str, ctx: &Ctx) -> Option<Reply> {
        let of = |s: &Self| s.meant(page, row, ctx);
        let status = match letter {
            "a" => Status::Acknowledged,
            "t" => Status::Assigned,
            "x" => Status::Dismissed,
            "v" => Status::Resolved,
            "y" => return Some(self.say_checked(&of(self), true)),
            "c" => return Some(self.copy_request(page, row, ctx)),
            "F" => return Some(self.ask_repair(page, row, ctx)),
            "s" => return Some(self.toggle_menu(page, row, ctx)),
            " " if *page == Page::List => return Some(self.mark_row(row, ctx)),
            "b" => {
                let Page::Detail(id) = page else { return None };
                return Some(self.turn_apart(id, ctx));
            }
            _ => return None,
        };
        Some(self.say_status(&of(self), status))
    }

    // The menu.

    pub(super) fn has_menu(&self) -> bool {
        self.making.menu.is_some()
    }

    /// Whether there was one.
    pub(super) fn shut_menu(&mut self) -> bool {
        self.making.menu.take().is_some()
    }

    /// Esc: the menu goes, or else the marks; whether there was either.
    pub(super) fn let_go(&mut self, page: &Page) -> bool {
        self.shut_menu() || (*page == Page::List && !std::mem::take(&mut self.making.marks).is_empty())
    }

    /// The entries of the menu, and which of them is how it is now.
    fn entries(&self, page: &Page, of: &Meant, ctx: &Ctx) -> Vec<(Entry, bool)> {
        let all = |is: &dyn Fn(&Item) -> bool| of.iter().all(|(r, i)| is(&r.items[*i]));
        let mut entries: Vec<(Entry, bool)> = [Status::Open, Status::Acknowledged, Status::Assigned, Status::Resolved, Status::Dismissed].map(|s| (Entry::Status(s), all(&|i| i.status() == s))).into();
        entries.extend([true, false].map(|passed| (Entry::Checked(passed), all(&|i| i.verification.as_ref().is_some_and(|v| v.passed == passed)))));
        if let Page::Detail(id) = page
            && let Some((review, i)) = find(id, ctx)
        {
            if review.items[i].apart {
                entries.push((Entry::Apart(false), false));
            } else if of.len() > 1 {
                entries.push((Entry::Apart(true), false));
            }
        }
        entries.extend([(Entry::Repair, false), (Entry::Copy, false)]);
        entries
    }

    pub(super) fn toggle_menu(&mut self, page: &Page, row: Option<usize>, ctx: &Ctx) -> Reply {
        let of = self.meant(page, row, ctx);
        if !self.shut_menu() && !of.is_empty() {
            self.making.menu = self.entries(page, &of, ctx).iter().find(|(_, now)| *now).map(|(entry, _)| *entry).or(Some(Entry::Status(Status::Open)));
        }
        Reply::Handled
    }

    /// A key while the menu is open: `None` for one that is not its own,
    /// which closes it and then does what it does.
    pub(super) fn menu_key(&mut self, page: &Page, row: Option<usize>, key: &Key, m: Mods, ctx: &Ctx) -> Option<Reply> {
        let on = self.making.menu?;
        let entries = self.entries(page, &self.meant(page, row, ctx), ctx);
        let (n, at) = (entries.len(), entries.iter().position(|(entry, _)| *entry == on).unwrap_or(0));
        let to = match key {
            Key::Down => at + 1,
            Key::Up => at + n - 1,
            Key::Home | Key::PageUp => 0,
            Key::End | Key::PageDown => n - 1,
            Key::Char(c) => match (c.as_str(), m.ctrl) {
                ("j", false) | ("n" | "N", true) => at + 1,
                ("k", false) | ("p" | "P", true) => at + n - 1,
                ("G", false) => n - 1,
                (" ", _) => at,
                ("s", false) => {
                    self.shut_menu();
                    return Some(Reply::Handled);
                }
                _ => {
                    self.shut_menu();
                    return None;
                }
            },
            _ => return None,
        };
        self.making.menu = Some(entries[to % n].0);
        Some(Reply::Handled)
    }

    /// ↩ in the menu, when it is open.
    pub(super) fn menu_enter(&mut self, page: &Page, row: Option<usize>, ctx: &Ctx) -> Option<Reply> {
        let on = self.making.menu?;
        Some(self.choose_entry(page, row, on, ctx))
    }

    /// A click on item `code`, if it is one of the menu.
    pub(super) fn menu_item(&mut self, page: &Page, code: u32, ctx: &Ctx) -> Option<Reply> {
        let entry = self.entry_of(code)?;
        Some(self.choose_entry(page, ctx.selected, entry, ctx))
    }

    fn entry_of(&self, code: u32) -> Option<Entry> {
        let k = code.checked_sub(ENTRY).filter(|_| self.has_menu())?;
        Entry::ALL.get(k as usize).copied()
    }

    pub(super) fn menu_has(&self, hit: &Hit) -> bool {
        matches!(*hit, Hit::GitItem(code) if self.entry_of(code).is_some()) || *hit == Hit::GitAction(ACT_STATUS)
    }

    /// Do what `chosen` says, if it is still there. That a status is so already is said by its
    /// tick, so choosing it again changes nothing, as in any menu; a check
    /// is taken back.
    fn choose_entry(&mut self, page: &Page, row: Option<usize>, chosen: Entry, ctx: &Ctx) -> Reply {
        let of = self.meant(page, row, ctx);
        let entry = self.entries(page, &of, ctx).into_iter().find(|(entry, _)| *entry == chosen);
        self.shut_menu();
        match (entry, page) {
            (Some((Entry::Status(status), now)), _) if !now || status == Status::Assigned => self.say_status(&of, status),
            (Some((Entry::Checked(passed), _)), _) => self.say_checked(&of, passed),
            (Some((Entry::Apart(_), _)), Page::Detail(id)) => self.turn_apart(id, ctx),
            (Some((Entry::Repair, _)), _) => self.ask_repair(page, row, ctx),
            (Some((Entry::Copy, _)), _) => self.copy_request(page, row, ctx),
            _ => Reply::Handled,
        }
    }

    /// The menu, under what it is about.
    pub(super) fn menu_view(&self, page: &Page, row: Option<usize>, ctx: &Ctx) -> Option<Popover> {
        let on = self.making.menu?;
        let entries = self.entries(page, &self.meant(page, row, ctx), ctx);
        let rows = entries.into_iter().map(|(entry, current)| {
            let (label, key) = match entry {
                Entry::Status(Status::Assigned) => ("Assigned…", "t"),
                Entry::Status(Status::Acknowledged) => ("Acknowledged", "a"),
                Entry::Status(Status::Resolved) => ("Resolved", "v"),
                Entry::Status(Status::Dismissed) => ("Dismissed", "x"),
                Entry::Status(Status::Open) => ("Open", ""),
                Entry::Checked(true) => ("Verified", "y"),
                Entry::Checked(false) => ("Check failed", ""),
                Entry::Apart(true) => ("Not a duplicate", "b"),
                Entry::Apart(false) => ("May be a duplicate", "b"),
                Entry::Repair => ("Ask an agent to fix it", "⇧F"),
                Entry::Copy => ("Copy repair request", "c"),
            };
            let keys = Some(if entry == on { "↩" } else { key }).filter(|k| !k.is_empty()).map(String::from);
            PopRow::Item { label: label.into(), keys, note: None, selected: entry == on, off: false, danger: false, current, hit: entry.hit() }
        });
        let anchor = match row {
            Some(row) if *page == Page::List && self.marked(ctx).is_empty() => Hit::GitRow(row),
            _ => Hit::GitAction(ACT_STATUS),
        };
        Some(Popover { anchor, rows: rows.collect(), width: 220.0 })
    }

    pub(super) fn menu_hints() -> Vec<Hint> {
        vec![Hint::new(&["j", "k"], "move"), Hint::new(&["↩"], "choose"), Hint::new(&["Esc"], "close")]
    }

    /// Under the list, once rows are marked: what can be done with them.
    pub(super) fn marks_bar(&self, ctx: &Ctx) -> Option<BarView> {
        let n = self.marked(ctx).len();
        if n == 0 {
            return None;
        }
        let button = |label: &str, kind, keys: &str, action| ActionView { button: page::button(label, kind, keys), action };
        let buttons = vec![
            button("Fix…", ButtonKind::Default, "⇧F", ACT_REPAIR),
            button("Copy repair request", ButtonKind::Default, "c", ACT_COPY),
            button("Status", ButtonKind::Default, "s", ACT_STATUS),
            button("Clear", ButtonKind::Ghost, "Esc", ACT_CLEAR),
        ];
        Some(BarView { line: Vec::new(), kind: BarKind::Item { icon: Icon::Check, name: format!("{n} selected"), buttons } })
    }

    pub(super) fn copy_clicked(&self, page: &Page, ctx: &Ctx) -> Reply {
        self.copy_request(page, ctx.selected, ctx)
    }
}
