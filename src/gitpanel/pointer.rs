//! Clicks and the wheel.

use super::*;

impl Panel {
    /// A click anywhere on the panel that is not a control: it gets the
    /// keys, and a field lets go of them.
    pub fn click(&mut self) {
        self.focused = true;
        self.pending = false;
        self.leave_field();
    }

    pub fn click_section(&mut self, section: Section) {
        self.click();
        self.sheet = None;
        self.go(section);
    }

    pub fn click_help(&mut self) {
        self.click();
        self.sheet = if self.sheet.is_some() { None } else { Some(0.0) };
    }

    pub fn click_field(&mut self, field: Field) {
        self.click();
        if self.screen_view().filter.is_some() {
            self.field = Some(field);
        }
    }

    /// A click on row `row` of the list at `now`: it is selected, and the
    /// second click of a double-click opens it.
    pub fn click_row(&mut self, row: usize, now: Instant) -> Outcome {
        let out = self.click_row_inner(row, now);
        self.sync_full();
        out
    }

    fn click_row_inner(&mut self, row: usize, now: Instant) -> Outcome {
        self.click();
        if !stops(&self.screen_view()).get(row).copied().unwrap_or(true) {
            return Outcome::Handled;
        }
        self.on_list(1, |l, h, v| l.select(row, h, v));
        // An entry of a menu shown as the list is chosen by one click.
        let i = self.section.index();
        if self.screens[i].click_chooses(&self.stacks[i].top().page, row) {
            self.last_click = None;
            return self.open_selected();
        }
        let depth = self.stacks[self.section.index()].depth();
        let here = (self.section, depth, row);
        let double = self.last_click.take().is_some_and(|(at, s, d, r)| (s, d, r) == here && now.saturating_duration_since(at) < DOUBLE_CLICK);
        // A double-click is ↩ on the row: a page whose rows are not pages
        // (a pull request's commit, check or file) acts on it the same.
        if double {
            return self.open_selected();
        }
        self.last_click = Some((now, here.0, here.1, here.2));
        Outcome::Handled
    }

    /// A click on a button of the screen's view (see `Screen::action`).
    pub fn click_action(&mut self, index: u8) -> Outcome {
        self.click();
        let reply = self.with_screen(|s, page, _, ctx| s.action(page, index, ctx));
        #[cfg(test)]
        {
            self.click_ignored = matches!(reply, Reply::Ignored);
        }
        let out = self.apply(reply);
        self.sync_full();
        out
    }

    /// A click on control `code` of an item of the page (`Hit::GitItem`).
    pub fn click_item(&mut self, code: u32) -> Outcome {
        self.click();
        let reply = self.with_screen(|s, page, _, ctx| s.item(page, code, ctx));
        #[cfg(test)]
        {
            self.click_ignored = matches!(reply, Reply::Ignored);
        }
        let out = self.apply(reply);
        self.sync_full();
        out
    }

    /// A click on a link or a fold of a body (`Hit::GitLink`).
    pub fn click_link(&mut self, index: u32) -> Outcome {
        self.click();
        let reply = self.with_screen(|s, page, _, ctx| s.link(page, index, ctx));
        #[cfg(test)]
        {
            self.click_ignored = matches!(reply, Reply::Ignored);
        }
        let out = self.apply(reply);
        self.sync_full();
        out
    }

    /// A click on a control of the dialog.
    pub fn click_dialog(&mut self, control: Control) -> Outcome {
        self.focused = true;
        let Some(d) = self.dialog.as_mut() else {
            return Outcome::Handled;
        };
        let out = match d.press(control) {
            DialogReply::Open | DialogReply::Paste => Outcome::Handled,
            DialogReply::Cancelled => {
                self.dialog = None;
                Outcome::Handled
            }
            DialogReply::Confirmed { tag, check, radio, text } => self.confirm(tag, check, radio, text),
        };
        self.sync_full();
        out
    }

    /// A left press on the panel's hit `hit` at `now`: what the control
    /// under the pointer does, as its key would. With a dialog open only
    /// its own controls act, so a click never reaches what lies under
    /// the scrim. Hits that are not the panel's only give it the keys.
    /// Whether ⇧ is held for the next press (a click that extends a range
    /// of lines in a review).
    pub fn set_shift(&mut self, on: bool) {
        self.env.shift = on;
    }

    pub fn press(&mut self, hit: crate::ui::Hit, now: Instant) -> Outcome {
        use crate::ui::Hit;
        self.dismiss();
        if self.dialog.is_some() && !matches!(hit, Hit::GitDialog(_)) {
            self.focused = true;
            return Outcome::Handled;
        }
        // A click on a popover's body, between its entries, does nothing:
        // the popover stays.
        if hit == Hit::GitPopover {
            self.focused = true;
            return Outcome::Handled;
        }
        // The action bar's "⋯" opens or closes the popover of the buttons
        // it had no room for; any other click closes it (one on an entry
        // of it then acts as the button would).
        if hit == Hit::GitMore {
            self.click();
            self.bar_more = !self.bar_more;
            return Outcome::Handled;
        }
        self.bar_more = false;
        // A click outside an open menu closes it, then does what it does
        // there; one on the menu (an entry, what opened it) is the menu's.
        let i = self.section.index();
        let page = &self.stacks[i].top().page;
        if self.screens[i].menu_open(page) && !self.screens[i].menu_owns(page, &hit) {
            self.screens[i].close_menu();
        }
        match hit {
            Hit::GitSection(section) => self.click_section(section),
            Hit::GitHelp => self.click_help(),
            Hit::GitExpand => {
                self.click();
                self.toggle_expanded();
            }
            Hit::GitFetch => {
                self.click();
                self.sheet = None;
                let out = self.fetch();
                self.sync_full();
                return out;
            }
            Hit::GitField(field) => self.click_field(field),
            Hit::GitRow(row) => return self.click_row(row, now),
            Hit::GitRowAction(row, index) => {
                // The row is selected first: the action is on it.
                self.click();
                if stops(&self.screen_view()).get(row).copied().unwrap_or(false) {
                    self.on_list(1, |l, h, v| l.select(row, h, v));
                    return self.click_action(index);
                }
            }
            Hit::GitAction(index) => return self.click_action(index),
            Hit::GitItem(code) => return self.click_item(code),
            Hit::GitLink(index) => return self.click_link(index),
            Hit::GitDialog(control) => return self.click_dialog(control),
            _ => self.click(),
        }
        Outcome::Handled
    }

    /// The wheel over the panel with the pointer `from_right` points from
    /// its right edge.
    pub fn scroll_at(&mut self, points: f32, from_right: f32) {
        self.env.wheel = Some(from_right);
        self.scroll(points);
        self.env.wheel = None;
    }

    /// The wheel over the panel: `points` down the list, or the sheet.
    pub fn scroll(&mut self, points: f32) {
        if self.sheet.is_some() {
            self.scroll_sheet(points);
        } else if self.dialog.is_none() {
            if has_list(&self.screen_view()) {
                self.on_list(0, |l, h, v| l.scroll_by(points, h, v));
            } else {
                self.with_screen(|s, page, _, ctx| s.scroll(page, points, ctx));
            }
        }
    }
}
