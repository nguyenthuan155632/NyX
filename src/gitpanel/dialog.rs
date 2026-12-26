//! A confirmation over the Git panel, for what cannot be undone (delete a
//! branch, force push, merge, submit a review). Focus starts on Cancel and
//! Tab moves through the controls; the action never runs on a plain
//! Return, only on its modifier shortcut (⌘⌫, ⌥⌘P, ⌘↩, ⇧⌘↩, ⌥↩) or a
//! click. A dialog can hold a multi-line field (a review's summary): Return
//! there is a new line. One that only asks for a name has a field of one
//! line, starts in it and takes Return for yes.

use super::textarea::{Edit, TextArea};
use super::{Key, Mods};
use crate::ui::git::cards::FieldView;
use crate::ui::git::{ButtonKind, ButtonView, DialogView, Span};

/// The modifier shortcut that confirms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    /// ⌘⌫, for deletes.
    CmdBackspace,
    /// ⌥⌘P, for a force push.
    AltCmdP,
    /// ⌘↩, for merging a pull request and approving one.
    CmdEnter,
    /// ⇧⌘↩, for requesting changes.
    ShiftCmdEnter,
    /// ⌥↩, for a review that only comments.
    AltEnter,
    /// ↩, for a name that was asked for: it can be given again.
    Enter,
}

impl Confirm {
    pub fn keys(self) -> &'static str {
        match self {
            Confirm::CmdBackspace => "⌘⌫",
            Confirm::AltCmdP => "⌥⌘P",
            Confirm::CmdEnter => "⌘↩",
            Confirm::ShiftCmdEnter => "⇧⌘↩",
            Confirm::AltEnter => "⌥↩",
            Confirm::Enter => "↩",
        }
    }

    fn matches(self, key: &Key, m: Mods) -> bool {
        let only = |cmd, alt| m == Mods { cmd, shift: false, alt, ctrl: false };
        match self {
            Confirm::CmdBackspace => *key == Key::Backspace && only(true, false),
            Confirm::AltCmdP => matches!(key, Key::Char(c) if c.eq_ignore_ascii_case("p")) && only(true, true),
            Confirm::CmdEnter => *key == Key::Enter && only(true, false),
            Confirm::ShiftCmdEnter => *key == Key::Enter && m == Mods { cmd: true, shift: true, alt: false, ctrl: false },
            Confirm::AltEnter => *key == Key::Enter && only(false, true),
            Confirm::Enter => *key == Key::Enter && only(false, false),
        }
    }
}

/// One focusable control, in Tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Check,
    Radio(usize),
    /// The text field.
    Field,
    Cancel,
    Confirm,
}

/// What a key or click did to the dialog.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// Still open, maybe changed.
    Open,
    Cancelled,
    /// Confirmed, with the box ticked or not, the option chosen and what
    /// the field holds.
    Confirmed { tag: String, check: bool, radio: usize, text: String },
    /// ⌘V in the field: the clipboard's text comes with `insert`.
    Paste,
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
    /// A multi-line field and its placeholder.
    pub field: Option<Box<(TextArea, String)>>,
    pub confirm: String,
    pub shortcut: Confirm,
    /// The action is not destructive: drawn as the primary button.
    pub primary: bool,
    /// Index in `controls` of the focused one.
    pub focus: usize,
}

/// Lines of room in a dialog's field.
pub const FIELD_ROWS: usize = 4;

impl Dialog {
    pub fn new(tag: &str, title: Vec<Span>, text: Vec<Span>, confirm: &str, shortcut: Confirm) -> Self {
        let mut d = Dialog { tag: tag.into(), title, text, check: None, radios: Vec::new(), radio: 0, field: None, confirm: confirm.into(), shortcut, primary: false, focus: 0 };
        d.focus = d.index(Control::Cancel);
        d
    }

    /// A field for optional text (`placeholder` while empty), above the
    /// buttons; the focus stays on Cancel.
    pub fn with_field(mut self, placeholder: &str) -> Self {
        self.field = Some(Box::new((TextArea::default(), placeholder.into())));
        self.focus = self.index(Control::Cancel);
        self
    }

    /// A dialog that asks for a name.
    pub fn name(tag: &str, title: Vec<Span>, text: Vec<Span>, confirm: &str) -> Self {
        let mut d = Dialog::new(tag, title, text, confirm, Confirm::Enter).with_field("Name").primary();
        d.focus = d.index(Control::Field);
        d
    }

    /// Lines of its field.
    fn rows(&self) -> usize {
        if self.shortcut == Confirm::Enter { 1 } else { FIELD_ROWS }
    }

    /// The action is drawn as the primary button rather than a danger one.
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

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
        if self.field.is_some() {
            c.push(Control::Field);
        }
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
        let text = self.field.as_ref().map(|f| f.0.text.clone()).unwrap_or_default();
        Reply::Confirmed { tag: self.tag.clone(), check: self.check.as_ref().is_some_and(|c| c.1), radio: self.radio, text }
    }

    /// The field has the keys: text goes into it.
    pub fn editing(&self) -> bool {
        self.field.is_some() && self.focused() == Control::Field
    }

    /// Text typed, pasted or committed by an input method in the field.
    pub fn insert(&mut self, text: &str) {
        if self.editing()
            && let Some((a, _)) = self.field.as_deref_mut()
        {
            a.preedit.clear();
            a.insert(text);
        }
    }

    /// What an input method is composing in the field.
    pub fn preedit(&mut self, text: String) {
        if self.editing()
            && let Some((a, _)) = self.field.as_deref_mut()
        {
            a.preedit = text;
        }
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
            Control::Field => Reply::Open,
            Control::Cancel => Reply::Cancelled,
            Control::Confirm => self.confirmed(),
        }
    }

    pub fn key(&mut self, key: &Key, m: Mods) -> Reply {
        // Return on Cancel is for Cancel.
        if self.shortcut.matches(key, m) && (self.shortcut != Confirm::Enter || self.focused() != Control::Cancel) {
            return self.confirmed();
        }
        let n = self.controls().len();
        if self.editing()
            && !matches!(key, Key::Escape | Key::Tab)
            && let Some((a, _)) = self.field.as_deref_mut()
        {
            // Return is a new line here: only the shortcut confirms.
            return match a.key(key, m) {
                Edit::Paste => Reply::Paste,
                Edit::Handled | Edit::Ignored => Reply::Open,
            };
        }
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
            // Space ticks the box; Return leaves it be (a Return meant for
            // the action must not change what the action does).
            Key::Enter if self.focused() == Control::Check => Reply::Open,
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
            field: self.field.as_deref().map(|(a, placeholder)| FieldView {
                area: a.view(self.rows()),
                placeholder: placeholder.clone(),
                focused: self.editing(),
                rows: self.rows(),
                ..FieldView::default()
            }),
            cancel: ButtonView { label: "Cancel".into(), kind: ButtonKind::Default, icon: None, keys: Some("Esc".into()), disabled: false },
            confirm: ButtonView {
                label: self.confirm.clone(),
                kind: if self.primary { ButtonKind::Primary } else { ButtonKind::Danger },
                icon: None,
                keys: Some(self.shortcut.keys().into()),
                disabled: false,
            },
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

    /// Space ticks the box; Return on it leaves it as it is.
    #[test]
    fn only_space_ticks_the_box() {
        let mut d = delete();
        while d.focused() != Control::Check {
            d.key(&Key::Tab, NONE);
        }
        let ticked = |d: &Dialog| d.check.as_ref().is_some_and(|c| c.1);
        let was = ticked(&d);
        assert_eq!(d.key(&Key::Enter, NONE), Reply::Open);
        assert_eq!(ticked(&d), was, "Return leaves the box");
        assert_eq!(d.key(&Key::Char(" ".into()), NONE), Reply::Open);
        assert_eq!(ticked(&d), !was, "Space ticks it");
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
        assert_eq!(d.key(&Key::Backspace, CMD), Reply::Confirmed { tag: "delete".into(), check: false, radio: 0, text: String::new() });
        assert_eq!(d.press(Control::Confirm), Reply::Confirmed { tag: "delete".into(), check: false, radio: 0, text: String::new() });
        let mut f = force();
        assert_eq!(f.key(&Key::Char("p".into()), CMD), Reply::Open, "⌘P alone");
        assert_eq!(f.key(&Key::Backspace, CMD), Reply::Open, "another dialog's shortcut");
        assert_eq!(f.key(&Key::Char("p".into()), Mods { alt: true, ..CMD }), Reply::Confirmed { tag: "force".into(), check: false, radio: 0, text: String::new() });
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
        assert_eq!(d.key(&Key::Backspace, CMD), Reply::Confirmed { tag: "delete".into(), check: true, radio: 0, text: String::new() });
        let mut f = force();
        f.key(&Key::Tab, NONE);
        f.key(&Key::Tab, NONE);
        assert_eq!(f.focused(), Control::Radio(0));
        f.key(&Key::Down, NONE);
        assert_eq!((f.radio, f.focused()), (1, Control::Radio(1)));
        f.key(&Key::Down, NONE);
        assert_eq!(f.radio, 0, "round to the first");
        f.press(Control::Radio(1));
        assert_eq!(f.press(Control::Confirm), Reply::Confirmed { tag: "force".into(), check: false, radio: 1, text: String::new() });
    }

    /// A review's dialog: a summary field, focus on Cancel, Return a new
    /// line in the field, only the shortcut (or a click) submits.
    #[test]
    fn a_field_takes_text_and_return_never_submits() {
        let mut d = Dialog::new("approve", vec![Span::plain("Approve #412?")], Vec::new(), "Approve", Confirm::CmdEnter).with_field("Summary (optional)").primary();
        assert_eq!(d.controls(), [Control::Field, Control::Cancel, Control::Confirm]);
        assert_eq!(d.focused(), Control::Cancel);
        assert!(!d.editing());
        // Letters on Cancel go nowhere; Return cancels there.
        assert_eq!(d.key(&Key::Char("x".into()), NONE), Reply::Open);
        d.key(&Key::Tab, Mods { shift: true, ..NONE });
        assert!(d.editing());
        d.insert("Looks good");
        assert_eq!(d.key(&Key::Enter, NONE), Reply::Open, "Return is a new line");
        d.key(&Key::Char("!".into()), NONE);
        assert_eq!(d.field.as_ref().unwrap().0.text, "Looks good\n!");
        assert_eq!(d.key(&Key::Char("v".into()), CMD), Reply::Paste);
        assert_eq!(d.key(&Key::Enter, Mods { alt: true, ..NONE }), Reply::Open, "another review's shortcut");
        assert_eq!(d.key(&Key::Enter, CMD), Reply::Confirmed { tag: "approve".into(), check: false, radio: 0, text: "Looks good\n!".into() });
        let v = d.view();
        assert_eq!(v.confirm.kind, ButtonKind::Primary);
        assert!(v.field.is_some_and(|f| f.focused));
        // Tab to the action, then Return: nothing.
        d.key(&Key::Tab, NONE);
        d.key(&Key::Tab, NONE);
        assert_eq!(d.focused(), Control::Confirm);
        assert_eq!(d.key(&Key::Enter, NONE), Reply::Open);
        // Another review's shortcut on Cancel cancels; it never submits.
        let mut c = Dialog::new("comment", Vec::new(), Vec::new(), "Comment", Confirm::AltEnter);
        assert_eq!(c.key(&Key::Enter, CMD), Reply::Cancelled);
        let mut c = Dialog::new("comment", Vec::new(), Vec::new(), "Comment", Confirm::AltEnter);
        assert!(matches!(c.key(&Key::Enter, Mods { alt: true, ..NONE }), Reply::Confirmed { .. }));
        let mut r = Dialog::new("changes", Vec::new(), Vec::new(), "Request changes", Confirm::ShiftCmdEnter);
        assert_eq!(r.key(&Key::Enter, CMD), Reply::Cancelled);
        let mut r = Dialog::new("changes", Vec::new(), Vec::new(), "Request changes", Confirm::ShiftCmdEnter);
        assert!(matches!(r.key(&Key::Enter, Mods { shift: true, ..CMD }), Reply::Confirmed { .. }));
    }
}
