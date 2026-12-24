use super::*;

/// ⌘ actions that edit text, which do nothing while the sidebar has the
/// keys rather than reach the pane behind it.
pub(crate) fn sidebar_ignores(action: Action) -> bool {
    matches!(action, Action::Paste | Action::SelectAll | Action::Copy)
}

/// `cmd_action` while a pane's search field has the keys: ⇧⌘G is the
/// previous match there (see `actions::in_search`), held down or not.
pub(super) fn find_action(event: &KeyEvent, mods: ModifiersState) -> Option<Action> {
    let mut first = event.clone();
    first.repeat = false;
    let action = actions::in_search(cmd_action(&first, mods)?);
    (!event.repeat || action.repeats()).then_some(action)
}

/// The Git panel's own hits (its chip in the title bar is not one).
pub(super) fn on_git(hit: Hit) -> bool {
    matches!(
        hit,
        Hit::Git
            | Hit::GitSection(_)
            | Hit::GitHelp
            | Hit::GitExpand
            | Hit::GitFetch
            | Hit::GitField(_)
            | Hit::GitRow(_)
            | Hit::GitRowAction(..)
            | Hit::GitAction(_)
            | Hit::GitItem(_)
            | Hit::GitLink(_)
            | Hit::GitDialog(_)
            | Hit::GitSheet
            | Hit::GitScrim
            | Hit::GitPopover
            | Hit::GitMore
    )
}

/// A key as the Git panel takes it. With ⌘ a letter is the key without
/// its modifiers, as shortcuts read it; else what the key types ("G").
pub(super) fn git_key_of(event: &KeyEvent, mods: ModifiersState) -> gitpanel::Key {
    use gitpanel::Key as K;
    match &event.logical_key {
        Key::Named(named) => match named {
            NamedKey::Enter => K::Enter,
            NamedKey::Escape => K::Escape,
            NamedKey::Tab => K::Tab,
            NamedKey::ArrowUp => K::Up,
            NamedKey::ArrowDown => K::Down,
            NamedKey::ArrowLeft => K::Left,
            NamedKey::ArrowRight => K::Right,
            NamedKey::Home => K::Home,
            NamedKey::End => K::End,
            NamedKey::PageUp => K::PageUp,
            NamedKey::PageDown => K::PageDown,
            NamedKey::Backspace => K::Backspace,
            NamedKey::Delete => K::Delete,
            NamedKey::Space => K::Char(" ".into()),
            _ => K::Other,
        },
        Key::Character(_) if mods.super_key() => input::shortcut_key(event, mods).map_or(K::Other, K::Char),
        Key::Character(c) => K::Char(c.to_string()),
        _ => K::Other,
    }
}

/// The action for a key pressed with Cmd, if any. An auto-repeat only
/// repeats actions where that makes sense (see `Action::repeats`).
pub(super) fn cmd_action(event: &KeyEvent, mods: ModifiersState) -> Option<Action> {
    let action = match (&event.logical_key, mods.alt_key()) {
        (Key::Named(key), true) => match key {
            NamedKey::ArrowLeft => Some(Action::Focus(Dir::Left)),
            NamedKey::ArrowRight => Some(Action::Focus(Dir::Right)),
            NamedKey::ArrowUp => Some(Action::Focus(Dir::Up)),
            NamedKey::ArrowDown => Some(Action::Focus(Dir::Down)),
            _ => None,
        },
        (Key::Named(key), false) => actions::named_shortcut(*key, mods.shift_key()),
        _ => char_action(&input::shortcut_key(event, mods)?, mods),
    }?;
    (!event.repeat || action.repeats()).then_some(action)
}

/// The action for Cmd + a character key. With Option down it is one of
/// Option's own (`actions::option_shortcut`), never the command of the
/// same key without it (⌘⌥W).
pub(crate) fn char_action(key: &str, mods: ModifiersState) -> Option<Action> {
    if mods.alt_key() {
        return actions::option_shortcut(key).filter(|_| !mods.shift_key() && !mods.control_key());
    }
    actions::shortcut(key, mods.shift_key(), mods.control_key())
}
