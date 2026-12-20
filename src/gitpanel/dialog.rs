//! A confirmation over the Git panel, for what cannot be undone (delete a
//! branch, force push). Focus starts on Cancel and Tab moves through the
//! controls; the destructive action never runs on a plain Return, only on
//! its modifier shortcut (⌘⌫, ⌥⌘P) or a click.

use super::{Key, Mods};
use crate::ui::git::{ButtonKind, ButtonView, DialogView, Span};

/// The modifier shortcut that confirms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    /// ⌘⌫, for deletes.
    // Only `confirm_delete` makes it, for the Branches screen to come.
    #[allow(dead_code)]
    CmdBackspace,
    /// ⌥⌘P, for a force push.
    AltCmdP,
    /// ⌘↩, for merging a pull request.
    CmdEnter,
}

impl Confirm {
    pub fn keys(self) -> &'static str {
        match self {
            Confirm::CmdBackspace => "⌘⌫",
            Confirm::AltCmdP => "⌥⌘P",
            Confirm::CmdEnter => "⌘↩",
        }
    }

    fn matches(self, key: &Key, m: Mods) -> bool {
        let only = |cmd, alt| m == Mods { cmd, shift: false, alt, ctrl: false };
        match self {
            Confirm::CmdBackspace => *key == Key::Backspace && only(true, false),
            Confirm::AltCmdP => matches!(key, Key::Char(c) if c.eq_ignore_ascii_case("p")) && only(true, true),
            Confirm::CmdEnter => *key == Key::Enter && only(true, false),
        }
    }
}

/// One focusable control, in Tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Check,
    Radio(usize),
    Cancel,
    Confirm,
}

/// What a key or click did to the dialog.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// Still open, maybe changed.
    Open,
    Cancelled,
    /// Confirmed, with the box ticked or not and the option chosen.
    Confirmed { tag: String, check: bool, radio: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dialog {
    /// What the screen that asked does when it is confirmed.
    pub tag: String,
    /// The question, its subject (a branch name) in the mono font.
    pub title: Vec<Span>,
    pub text: Vec<Span>,
    /// A checkbox row ("Also delete origin/…") and whether it is ticked.
    pub check: Option<(String, bool)>,
    /// A pair of options (label, line under it), one chosen.
    pub radios: Vec<(String, Option<String>)>,
    pub radio: usize,
    pub confirm: String,
    pub shortcut: Confirm,
    /// Index in `controls` of the focused one.
    pub focus: usize,
}

impl Dialog {
    pub fn new(tag: &str, title: Vec<Span>, text: Vec<Span>, confirm: &str, shortcut: Confirm) -> Self {
        let mut d = Dialog { tag: tag.into(), title, text, check: None, radios: Vec::new(), radio: 0, confirm: confirm.into(), shortcut, focus: 0 };
        d.focus = d.index(Control::Cancel);
        d
    }

    // Only `confirm_delete` asks it, for the Branches screen to come.
    #[allow(dead_code)]
    pub fn with_check(mut self, label: &str, on: bool) -> Self {
        self.check = Some((label.into(), on));
        self.focus = self.index(Control::Cancel);
        self
    }

    pub fn with_radios(mut self, radios: Vec<(String, Option<String>)>, chosen: usize) -> Self {
        self.radio = chosen.min(radios.len().saturating_sub(1));
        self.radios = radios;
        self.focus = self.index(Control::Cancel);
        self
    }

    /// The controls in Tab order: the box, the options, Cancel, the action.
    pub fn controls(&self) -> Vec<Control> {
        let mut c = Vec::new();
        if self.check.is_some() {
            c.push(Control::Check);
        }
        c.extend((0..self.radios.len()).map(Control::Radio));
        c.extend([Control::Cancel, Control::Confirm]);
        c
    }

    fn index(&self, control: Control) -> usize {
        self.controls().iter().position(|&c| c == control).unwrap_or(0)
    }

    pub fn focused(&self) -> Control {
        let c = self.controls();
        c[self.focus.min(c.len() - 1)]
    }

    fn confirmed(&self) -> Reply {
        Reply::Confirmed { tag: self.tag.clone(), check: self.check.as_ref().is_some_and(|c| c.1), radio: self.radio }
    }

    /// Act on `control` as a click or Space does.
    pub fn press(&mut self, control: Control) -> Reply {
        if let Some(i) = self.controls().iter().position(|&c| c == control) {
            self.focus = i;
        }
        match control {
            Control::Check => {
                if let Some(c) = self.check.as_mut() {
                    c.1 = !c.1;
                }
                Reply::Open
            }
            Control::Radio(i) => {
                self.radio = i.min(self.radios.len().saturating_sub(1));
                Reply::Open
            }
            Control::Cancel => Reply::Cancelled,
            Control::Confirm => self.confirmed(),
        }
    }

    pub fn key(&mut self, key: &Key, m: Mods) -> Reply {
        if self.shortcut.matches(key, m) {
            return self.confirmed();
        }
        let n = self.controls().len();
        match key {
            Key::Escape => Reply::Cancelled,
            Key::Tab if m.shift => {
                self.focus = (self.focus + n - 1) % n;
                Reply::Open
            }
            Key::Tab => {
                self.focus = (self.focus + 1) % n;
                Reply::Open
            }
            // Up and down choose between the options while one has focus.
            Key::Up | Key::Down if matches!(self.focused(), Control::Radio(_)) => {
                let k = self.radios.len();
                let i = if *key == Key::Up { (self.radio + k - 1) % k } else { (self.radio + 1) % k };
                self.press(Control::Radio(i))
            }
            // Return and Space press what has focus, but for the action:
            // that takes its shortcut or a click.
            Key::Enter | Key::Char(_) if self.focused() != Control::Confirm && (*key == Key::Enter || *key == Key::Char(" ".into())) => {
                self.press(self.focused())
            }
            _ => Reply::Open,
        }
    }

    pub fn view(&self) -> DialogView {
        DialogView {
            title: self.title.clone(),
            text: self.text.clone(),
            check: self.check.clone(),
            radios: self.radios.clone(),
            radio: self.radio,
            cancel: ButtonView { label: "Cancel".into(), kind: ButtonKind::Default, icon: None, keys: Some("Esc".into()), disabled: false },
            confirm: ButtonView { label: self.confirm.clone(), kind: ButtonKind::Danger, icon: None, keys: Some(self.shortcut.keys().into()), disabled: false },
            focus: self.focused(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delete() -> Dialog {
        Dialog::new("delete", vec![Span::plain("Delete "), Span::mono("perf/glyph"), Span::plain("?")], vec![Span::plain("Loses a commit.")], "Delete", Confirm::CmdBackspace)
            .with_check("Also delete origin/perf/glyph", false)
    }

    fn force() -> Dialog {
        Dialog::new("force", vec![Span::plain("Force push?")], Vec::new(), "Force push", Confirm::AltCmdP)
            .with_radios(vec![("With lease".into(), Some("Stops if origin changed.".into())), ("Force".into(), None)], 0)
    }

    const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };
    const CMD: Mods = Mods { cmd: true, shift: false, alt: false, ctrl: false };

    #[test]
    fn focus_starts_on_cancel_and_tab_cycles() {
        let mut d = delete();
        assert_eq!(d.focused(), Control::Cancel);
        let mut seen = vec![d.focused()];
        for _ in 0..3 {
            assert_eq!(d.key(&Key::Tab, NONE), Reply::Open);
            seen.push(d.focused());
        }
        assert_eq!(seen, [Control::Cancel, Control::Confirm, Control::Check, Control::Cancel]);
        d.key(&Key::Tab, Mods { shift: true, ..NONE });
        assert_eq!(d.focused(), Control::Check);
        let f = force();
        assert_eq!(f.controls(), [Control::Radio(0), Control::Radio(1), Control::Cancel, Control::Confirm]);
        assert_eq!(f.focused(), Control::Cancel);
    }

    /// Return on the action does nothing: only its shortcut or a click.
    #[test]
    fn the_action_ignores_a_plain_return() {
        let mut d = delete();
        d.key(&Key::Tab, NONE);
        assert_eq!(d.focused(), Control::Confirm);
        assert_eq!(d.key(&Key::Enter, NONE), Reply::Open);
        assert_eq!(d.key(&Key::Char(" ".into()), NONE), Reply::Open);
        assert_eq!(d.key(&Key::Backspace, NONE), Reply::Open, "⌫ alone");
        assert_eq!(d.key(&Key::Backspace, Mods { alt: true, ..CMD }), Reply::Open, "⌥⌘⌫ is not it");
        assert_eq!(d.key(&Key::Backspace, CMD), Reply::Confirmed { tag: "delete".into(), check: false, radio: 0 });
        assert_eq!(d.press(Control::Confirm), Reply::Confirmed { tag: "delete".into(), check: false, radio: 0 });
        let mut f = force();
        assert_eq!(f.key(&Key::Char("p".into()), CMD), Reply::Open, "⌘P alone");
        assert_eq!(f.key(&Key::Backspace, CMD), Reply::Open, "another dialog's shortcut");
        assert_eq!(f.key(&Key::Char("p".into()), Mods { alt: true, ..CMD }), Reply::Confirmed { tag: "force".into(), check: false, radio: 0 });
    }

    #[test]
    fn return_cancels_on_cancel_and_escape_always() {
        let mut d = delete();
        assert_eq!(d.key(&Key::Enter, NONE), Reply::Cancelled);
        let mut d = delete();
        d.key(&Key::Tab, NONE);
        assert_eq!(d.key(&Key::Escape, NONE), Reply::Cancelled);
    }

    #[test]
    fn the_box_and_the_options() {
        let mut d = delete();
        d.key(&Key::Tab, Mods { shift: true, ..NONE });
        assert_eq!(d.focused(), Control::Check);
        d.key(&Key::Char(" ".into()), NONE);
        assert_eq!(d.key(&Key::Backspace, CMD), Reply::Confirmed { tag: "delete".into(), check: true, radio: 0 });
        let mut f = force();
        f.key(&Key::Tab, NONE);
        f.key(&Key::Tab, NONE);
        assert_eq!(f.focused(), Control::Radio(0));
        f.key(&Key::Down, NONE);
        assert_eq!((f.radio, f.focused()), (1, Control::Radio(1)));
        f.key(&Key::Down, NONE);
        assert_eq!(f.radio, 0, "round to the first");
        f.press(Control::Radio(1));
        assert_eq!(f.press(Control::Confirm), Reply::Confirmed { tag: "force".into(), check: false, radio: 1 });
    }
}
