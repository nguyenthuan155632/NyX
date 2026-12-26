//! What the keys do while Pilot is open, and who has them.

use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::actions::Action;

/// Who has the keys while Pilot is open. It takes them as it opens, and
/// again with a pick, a click on its field or ⇧⌘P.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keys {
    /// The instruction.
    Held,
    /// The search field, the sidebar or the Git panel, until it lets go.
    Beside,
    /// The focused pane, and whatever else is under Pilot.
    Pane,
}

/// A change of the instruction.
#[derive(Clone, PartialEq, Eq)]
pub enum Edit {
    Insert(String),
    Left,
    Right,
    Home,
    End,
    Backspace,
    Delete,
    DeleteToStart,
    SelectAll,
}

/// Not what is typed: that is in no log.
impl std::fmt::Debug for Edit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Edit::Insert(text) => return write!(f, "Insert({} bytes)", text.len()),
            Edit::Left => "Left",
            Edit::Right => "Right",
            Edit::Home => "Home",
            Edit::End => "End",
            Edit::Backspace => "Backspace",
            Edit::Delete => "Delete",
            Edit::DeleteToStart => "DeleteToStart",
            Edit::SelectAll => "SelectAll",
        })
    }
}

/// What a key does while the instruction has the keys.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyUse {
    Edit(Edit),
    /// The clipboard goes into the instruction.
    Paste,
    /// What is selected of the instruction goes to the clipboard.
    Copy,
    /// What is being said is dropped, or what lies over the panes closes, or
    /// the pick that waits is dropped, else the whole draft.
    Cancel,
    /// Return: all of the draft is shown, and once it is, inserted.
    Next,
    /// The review moves by so many rows.
    Scroll(isize),
    /// A shortcut of NyX's, which does what it does anywhere.
    Run(Action),
    Nothing,
}

/// Rows ⇞ and ⇟ move the review by.
const PAGE: isize = 12;

/// What `key` does, with the shortcut `action` it is while ⌘ is held and the
/// `text` it types. Nothing goes on to the pane underneath.
pub fn key_use(key: &Key, mods: ModifiersState, action: Option<Action>, text: Option<&str>) -> KeyUse {
    if mods.super_key() {
        return match (key, action) {
            (Key::Named(NamedKey::ArrowLeft), _) => KeyUse::Edit(Edit::Home),
            (Key::Named(NamedKey::ArrowRight), _) => KeyUse::Edit(Edit::End),
            (Key::Named(NamedKey::Backspace), _) => KeyUse::Edit(Edit::DeleteToStart),
            (Key::Named(NamedKey::Enter), _) => KeyUse::Next,
            (_, Some(Action::Paste)) => KeyUse::Paste,
            (_, Some(Action::Copy)) => KeyUse::Copy,
            (_, Some(Action::SelectAll)) => KeyUse::Edit(Edit::SelectAll),
            (_, Some(action)) => KeyUse::Run(action),
            (_, None) => KeyUse::Nothing,
        };
    }
    let ctrl = mods.control_key();
    let edit = match key {
        Key::Named(NamedKey::Escape) => return KeyUse::Cancel,
        // It never submits anything: the person does that in the agent.
        Key::Named(NamedKey::Enter) if mods.is_empty() => return KeyUse::Next,
        Key::Named(NamedKey::Enter | NamedKey::Tab) => return KeyUse::Nothing,
        Key::Named(NamedKey::ArrowUp) => return KeyUse::Scroll(-1),
        Key::Named(NamedKey::ArrowDown) => return KeyUse::Scroll(1),
        Key::Named(NamedKey::PageUp) => return KeyUse::Scroll(-PAGE),
        Key::Named(NamedKey::PageDown) => return KeyUse::Scroll(PAGE),
        Key::Named(NamedKey::ArrowLeft) => Edit::Left,
        Key::Named(NamedKey::ArrowRight) => Edit::Right,
        Key::Named(NamedKey::Home) => Edit::Home,
        Key::Named(NamedKey::End) => Edit::End,
        Key::Named(NamedKey::Backspace) => Edit::Backspace,
        Key::Named(NamedKey::Delete) => Edit::Delete,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("a") => Edit::Home,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("e") => Edit::End,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("u") => Edit::DeleteToStart,
        _ => match text.filter(|t| !ctrl && t.chars().any(|c| !c.is_control())) {
            Some(text) => Edit::Insert(text.into()),
            None => return KeyUse::Nothing,
        },
    };
    KeyUse::Edit(edit)
}

/// What an action does with the keys Pilot has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lends {
    Nothing,
    /// A panel beside the panes gets them, when it shows after it.
    Beside,
    /// A pane gets them, or a field in it.
    Pane,
}

/// Whether `action` is there to give the keys to something: typing then goes
/// there and not into the instruction. What only shows something, or goes to
/// a tab to point at things in, leaves them to Pilot.
pub fn lends(action: Action) -> Lends {
    use Action::*;
    match action {
        ToggleGit | ExpandGit | FocusSidebar => Lends::Beside,
        NewTab | SplitRight | SplitDown | Focus(_) | Find | FindNext | FindPrev | WebPage | ToggleWebPanes | WebHistory | Bookmarks | Downloads | PrivateTab
        | ChromePage | WaitingPage => Lends::Pane,
        _ => Lends::Nothing,
    }
}
