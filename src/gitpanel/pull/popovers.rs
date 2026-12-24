use super::*;

/// An entry of the ⋯ menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MenuEntry {
    /// Check the branch out (`c`): here when the header has no room for it.
    Checkout,
    EditTitle,
    Change(PrChange),
    /// Open or shut every resolved and outdated thread (`z`).
    Threads,
}

/// An entry of the ⋯ menu: what it does, its label, its key, why it is
/// off, whether it is destructive.
type MenuRow = (MenuEntry, &'static str, Option<&'static str>, Option<String>, bool);

/// The ⋯ menu of `d`; `folded`, whether a resolved or outdated thread is
/// folded (None: there are none).
fn menu_entries(d: &PullRequestDetail, folded: Option<bool>, checkout: bool) -> Vec<MenuRow> {
    let pr = &d.summary;
    let can_update = d.body_meta.can_update;
    let mut out = vec![(MenuEntry::EditTitle, "Edit title", Some("t"), (!can_update).then(|| "Only its author and the repository's writers can.".to_string()), false)];
    match pr.state {
        PrState::Open => {
            out.push((MenuEntry::Change(PrChange::ToDraft), PrChange::ToDraft.label(), None, (!can_update).then(|| "Only its author and the repository's writers can.".to_string()), false));
        }
        PrState::Draft => {
            out.push((MenuEntry::Change(PrChange::Ready), PrChange::Ready.label(), None, (!can_update).then(|| "Only its author and the repository's writers can.".to_string()), false));
        }
        _ => {}
    }
    if pr.state.is_open() {
        out.push((MenuEntry::Change(PrChange::Close), PrChange::Close.label(), None, (!d.viewer_can_close).then(|| "This account cannot close it.".to_string()), true));
    } else if pr.state == PrState::Closed {
        out.push((MenuEntry::Change(PrChange::Reopen), PrChange::Reopen.label(), None, (!d.viewer_can_reopen).then(|| "This account cannot reopen it.".to_string()), false));
    }
    if let Some(folded) = folded {
        out.push((MenuEntry::Threads, if folded { "Show resolved threads" } else { "Hide resolved threads" }, Some("z"), None, false));
    }
    // Last: the header's Checkout, where a narrow header left it out.
    if checkout {
        out.push((MenuEntry::Checkout, "Check out branch", Some("c"), None, false));
    }
    out
}

/// The ⋯ menu's labels (tests).
#[cfg(test)]
pub fn menu_labels_for_tests(d: &PullRequestDetail, folded: Option<bool>) -> Vec<&'static str> {
    menu_entries(d, folded, true).into_iter().map(|e| e.1).collect()
}

fn change_tag(c: PrChange) -> &'static str {
    match c {
        PrChange::Close => "close",
        PrChange::Reopen => "reopen",
        PrChange::ToDraft => "draft",
        PrChange::Ready => "ready",
    }
}

fn change_of(t: &str) -> Option<PrChange> {
    [PrChange::Close, PrChange::Reopen, PrChange::ToDraft, PrChange::Ready].into_iter().find(|&c| change_tag(c) == t)
}

/// Whom the picker offers: GitHub's suggestions, then the people it found
/// for the text, whose login or name has it; never the author or someone
/// already asked or reviewing. At most ten.
fn candidates(d: &PullRequestDetail, a: &Asking) -> Vec<nyx_git::github::Person> {
    let q = a.query.trim().to_lowercase();
    let mut out: Vec<nyx_git::github::Person> = Vec::new();
    for p in d.suggested_reviewers.iter().chain(a.found.iter()) {
        let fits = q.is_empty() || p.login.to_lowercase().contains(&q) || p.name.as_deref().is_some_and(|n| n.to_lowercase().contains(&q));
        let taken = p.login == d.summary.author.login || d.reviewers.iter().any(|r| r.handle == p.login && (r.requested || r.state == ReviewState::Pending)) || out.iter().any(|o| o.login == p.login);
        if fits && !taken {
            out.push(p.clone());
        }
    }
    out.truncate(10);
    out
}

impl Pull {
    /// The ⋯ menu, the reaction picker or the reviewer picker, open over
    /// the page by the button that opened it.
    pub(super) fn popover(&self, laid: &Laid, ctx: &Ctx) -> Option<Popover> {
        use crate::ui::Hit;
        let d = self.detail()?;
        if let Some(sel) = self.menu {
            let rows = self
                .menu_now(d, ctx)
                .into_iter()
                .enumerate()
                .map(|(k, (_, label, keys, off, danger))| PopRow::Item { label: label.into(), keys: keys.map(String::from), selected: k == sel, off: off.is_some(), note: off, danger, current: false, hit: Hit::GitItem(MENU_CODE + k as u32) })
                .collect();
            return Some(Popover { anchor: Hit::GitAction(MORE), rows, width: 220.0 });
        }
        if let Some(id) = &self.picker {
            let k = laid.stops.iter().position(|(s, _)| matches!(s, Stop::Comment { id: c, .. } if c == id))?;
            let meta = find_comment(d, id)?.2.clone();
            let pills = ReactionContent::ALL
                .into_iter()
                .enumerate()
                .map(|(i, c)| (c.emoji().to_string(), self.reaction_of(id, &meta, c).1, (i + 1).to_string(), Hit::GitItem(item_code(k, C_REACT + i as u32))))
                .collect();
            return Some(Popover { anchor: Hit::GitItem(item_code(k, C_PICK)), rows: vec![PopRow::Reactions(pills)], width: 0.0 });
        }
        let a = self.asking.as_ref()?;
        let typed = if a.query.is_empty() { "Type a name or login…".to_string() } else { format!("{}▏", a.query) };
        let mut rows = vec![PopRow::Text(vec![Span::plain("Ask: ").tone(Tone::Dim), Span::mono(&typed)])];
        let people = candidates(d, a);
        if people.is_empty() {
            rows.push(PopRow::Text(vec![Span::plain("No one found yet.").tone(Tone::Dim)]));
        }
        for (i, who) in people.iter().enumerate() {
            let name = if who.display_name() == who.login { who.login.clone() } else { format!("{} ({})", who.display_name(), who.login) };
            let busy = self.requesting.contains(&who.login);
            rows.push(PopRow::Item {
                label: name,
                keys: (i == a.selected).then(|| "⌘↩".to_string()),
                note: busy.then(|| "Requesting…".to_string()),
                selected: i == a.selected,
                off: busy,
                danger: false,
                current: false,
                hit: Hit::GitItem(PICK_CODE + i as u32),
            });
        }
        Some(Popover { anchor: Hit::GitItem(ASK_CODE), rows, width: 260.0 })
    }

    /// The ⋯ menu, the reaction picker or the reviewer picker is open.
    pub fn menu_open(&self) -> bool {
        self.menu.is_some() || self.picker.is_some() || self.asking.is_some()
    }

    /// A click on `hit` is on what is open: the ⋯ menu's entries or ⋯;
    /// the picker's reactions or what opened it (☺); the reviewer
    /// picker's people or its button.
    pub fn menu_owns(&self, hit: &crate::ui::Hit) -> bool {
        use crate::ui::Hit;
        match *hit {
            Hit::GitAction(MORE) => self.menu.is_some(),
            Hit::GitItem(code) if code >= MENU_CODE => self.menu.is_some(),
            Hit::GitItem(code) if code == ASK_CODE || (PICK_CODE..PICK_CODE + 10).contains(&code) => self.asking.is_some(),
            Hit::GitItem(code) if code < PICK_CODE => {
                let c = code & 0xFF;
                self.picker.is_some() && (c == C_PICK || c == C_UNPICK || (C_REACT..C_REACT + 8).contains(&c))
            }
            _ => false,
        }
    }

    /// Close the ⋯ menu and the pickers.
    pub fn close_menu(&mut self) {
        if self.menu_open() {
            self.menu = None;
            self.picker = None;
            self.asking = None;
            self.rev += 1;
        }
    }

    /// ⇧A, or Request a review: the picker of people, with the keys; again,
    /// it closes.
    pub(super) fn toggle_asking(&mut self, ctx: &Ctx) -> Reply {
        let Some(d) = self.detail() else {
            return Reply::Handled;
        };
        if self.asking.is_some() {
            self.asking = None;
        } else if !d.viewer_can_triage {
            let n = d.summary.number;
            self.fail(n, "You can't request reviews on this repository.", "Asking for a review takes triage or write access to it.".into());
        } else if !d.summary.state.is_open() {
            let n = d.summary.number;
            self.fail(n, "No review requested.", format!("#{n} is {}.", d.summary.state.label().to_lowercase()));
        } else {
            self.asking = Some(Asking { typing: true, ..Asking::default() });
            self.search(ctx);
        }
        self.rev += 1;
        Reply::Handled
    }

    /// Ask GitHub for the people who match what is typed.
    pub(super) fn search(&mut self, ctx: &Ctx) {
        let (Some(a), Some(gh)) = (self.asking.as_ref(), ctx.github.handle().cloned()) else {
            return;
        };
        let q = a.query.trim().to_string();
        ctx.run(Job::new(PULL_LANE, "pr-who", move |_| Ok::<_, Error>((q.clone(), gh.assignable_users(&q)))).coalesced());
    }

    /// The keys of the picker: text, ↑ ↓, ⌘↩ asks, Esc closes.
    pub(super) fn asking_key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        let n = self.detail().zip(self.asking.as_ref()).map_or(0, |(d, a)| candidates(d, a).len());
        let Some(a) = self.asking.as_mut() else {
            return Reply::Handled;
        };
        if m.cmd {
            return match key {
                Key::Enter if !m.shift && !m.alt && !m.ctrl => self.request_selected(ctx),
                Key::Char(c) if c.eq_ignore_ascii_case("v") => Reply::Paste,
                _ => Reply::Handled,
            };
        }
        let mut changed = false;
        match key {
            Key::Escape => {
                self.asking = None;
            }
            Key::Down => a.selected = (a.selected + 1).min(n.saturating_sub(1)),
            Key::Up => a.selected = a.selected.saturating_sub(1),
            Key::Backspace => {
                changed = a.query.pop().is_some();
            }
            Key::Char(c) if !m.ctrl => {
                a.query.push_str(c);
                changed = true;
            }
            _ => {}
        }
        if changed && let Some(a) = self.asking.as_mut() {
            a.selected = 0;
        }
        self.rev += 1;
        if changed {
            self.search(ctx);
        }
        Reply::Handled
    }

    /// The person selected in the picker is asked for a review.
    pub(super) fn request_selected(&mut self, ctx: &Ctx) -> Reply {
        let who = self.detail().zip(self.asking.as_ref()).and_then(|(d, a)| candidates(d, a).into_iter().nth(a.selected));
        match who {
            Some(p) => {
                let r = self.request(&p.login, ctx);
                self.asking = None;
                self.rev += 1;
                r
            }
            None => Reply::Handled,
        }
    }

    /// Ask `handle` (a login, or a team's `org/slug`) for a review, again
    /// if they gave one: once while on its way.
    pub(super) fn request(&mut self, handle: &str, ctx: &Ctx) -> Reply {
        let (Some(d), Some(gh)) = (self.detail().cloned(), ctx.github.handle().cloned()) else {
            return Reply::Handled;
        };
        let n = d.summary.number;
        if !d.viewer_can_triage {
            self.fail(n, "You can't request reviews on this repository.", "Asking for a review takes triage or write access to it.".into());
            return Reply::Handled;
        }
        if handle.is_empty() || !self.requesting.insert(handle.to_string()) {
            return Reply::Handled;
        }
        self.clear_failed();
        self.rev += 1;
        let h = handle.to_string();
        let (users, teams) = if h.contains('/') { (Vec::new(), vec![h.clone()]) } else { (vec![h.clone()], Vec::new()) };
        ctx.run(Job::new(WRITE_LANE, "pr-request", move |_| Ok::<_, Error>((n, h.clone(), gh.request_reviews(&d.summary.id, &users, &teams)))));
        Reply::Handled
    }

    /// ⌫ on a reviewer, or Remove request: asks first.
    pub(super) fn ask_unrequest(&mut self, handle: &str) -> Reply {
        let Some(d) = self.detail() else {
            return Reply::Handled;
        };
        let n = d.summary.number;
        let Some(r) = d.reviewers.iter().find(|r| r.handle == handle && r.requested) else {
            return Reply::Handled;
        };
        if !d.viewer_can_triage || self.requesting.contains(handle) {
            return Reply::Handled;
        }
        let title = vec![Span::plain("Stop asking "), Span::mono(r.who.display_name()), Span::plain(" for a review?")];
        let text = vec![Span::plain(&format!("The request on #{n} goes; you can ask again later."))];
        Reply::Confirm(Dialog::new(&format!("unrequest:{n}:{handle}"), title, text, "Remove request", Confirm::CmdBackspace))
    }

    /// `.`, or ⋯: the menu of the pull request's other actions.
    pub(super) fn toggle_menu(&mut self, ctx: &Ctx) {
        let first = self.detail().map(|d| self.menu_now(d, ctx).iter().position(|e| e.3.is_none()).unwrap_or(0));
        self.menu = match (self.menu, first) {
            (Some(_), _) | (None, None) => None,
            (None, Some(k)) => {
                // Its button shows: the menu opens under it. The first
                // entry that is on is lit.
                self.scroll = 0.0;
                Some(k)
            }
        };
        self.rev += 1;
    }

    /// The ⋯ menu's entries at this width.
    pub(super) fn menu_now(&self, d: &PullRequestDetail, ctx: &Ctx) -> Vec<MenuRow> {
        menu_entries(d, self.any_folded(), !header_keeps_checkout(ctx.width))
    }

    /// Entry `k` of the ⋯ menu: the title in the field, or a question
    /// before a change of state.
    pub(super) fn menu_pick(&mut self, k: usize, ctx: &Ctx) -> Reply {
        let Some(d) = self.detail().cloned() else {
            return Reply::Handled;
        };
        let Some((entry, _, _, off, _)) = self.menu_now(&d, ctx).into_iter().nth(k) else {
            return Reply::Handled;
        };
        self.menu = None;
        self.rev += 1;
        if let Some(why) = off {
            self.fail(d.summary.number, "Not available.", why);
            return Reply::Handled;
        }
        match entry {
            MenuEntry::Checkout => {
                self.checkout_asked = true;
                Reply::Handled
            }
            MenuEntry::EditTitle => self.compose(Target::Title),
            MenuEntry::Threads => self.toggle_all_threads(),
            MenuEntry::Change(c) => self.ask_change(&d, c),
        }
    }

    /// Ask before closing, reopening, converting to draft or marking
    /// ready; the dialog names the pull request and the state it was in.
    pub(super) fn ask_change(&mut self, d: &PullRequestDetail, change: PrChange) -> Reply {
        let pr = &d.summary;
        if self.changing.is_some() {
            return Reply::Handled;
        }
        let number = vec![Span::mono(&format!("#{}", pr.number))];
        let (verb, text) = match change {
            PrChange::Close => ("Close", "It stays on GitHub with its conversation, and can be reopened."),
            PrChange::Reopen => ("Reopen", "It is open again for reviews and merging."),
            PrChange::ToDraft => ("Convert to draft", "It cannot be merged until it is marked ready, and reviewers are no longer notified of pushes."),
            PrChange::Ready => ("Mark ready", "Its reviewers are asked for their review, and it can be merged."),
        };
        let mut title = vec![Span::plain(&format!("{verb} "))];
        title.extend(number);
        title.push(Span::plain("?"));
        let text = vec![Span::plain(&format!("“{}”. {text}", pr.title))];
        let tag = format!("state:{}:{}:{}", pr.number, change_tag(change), state_tag(pr.state));
        let dialog = Dialog::new(&tag, title, text, change.label(), Confirm::CmdEnter);
        Reply::Confirm(if change == PrChange::Close { dialog } else { dialog.primary() })
    }

    /// "N:change:state" was confirmed: pull request N changes state, only
    /// when it is still in the state the dialog showed.
    pub(super) fn confirmed_change(&mut self, rest: &str, ctx: &Ctx) -> Reply {
        let mut it = rest.splitn(3, ':');
        let (Some(n), Some(change), Some(was)) = (it.next().and_then(|n| n.parse::<u32>().ok()), it.next().and_then(change_of), it.next()) else {
            return Reply::Handled;
        };
        if self.number != Some(n) || self.changing.is_some() {
            return Reply::Handled;
        }
        let Some(d) = self.details.get(&n).map(|l| Arc::clone(&l.detail)) else {
            return Reply::Handled;
        };
        if state_tag(d.summary.state) != was {
            self.fail(n, "Not changed.", format!("#{n} is {} now; look again before you change it.", d.summary.state.label()));
            self.load(ctx);
            return Reply::Handled;
        }
        let Some(gh) = ctx.github.handle().cloned() else {
            self.fail(n, "Not changed.", "GitHub can't be reached from here now.".into());
            return Reply::Handled;
        };
        self.changing = Some(n);
        self.changing_to = Some(match change {
            PrChange::Close => PrState::Closed,
            PrChange::ToDraft => PrState::Draft,
            PrChange::Reopen | PrChange::Ready => PrState::Open,
        });
        self.clear_failed();
        ctx.run(Job::new(WRITE_LANE, "pr-state", move |_| Ok::<_, Error>((n, gh.change_pull_request(&d.summary.id, change)))).changing());
        Reply::Handled
    }
}
