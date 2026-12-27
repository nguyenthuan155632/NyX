//! The keys of a phone, as the program in a terminal reads them: the bytes that
//! the same keys send on the Mac, with Option as Alt.

use nyx_remote::TermKey;
use nyx_vt::TermMode;
use winit::keyboard::{Key, ModifiersState, NamedKey, SmolStr};

use crate::input;

const FUNCTIONS: [NamedKey; 12] = [
    NamedKey::F1,
    NamedKey::F2,
    NamedKey::F3,
    NamedKey::F4,
    NamedKey::F5,
    NamedKey::F6,
    NamedKey::F7,
    NamedKey::F8,
    NamedKey::F9,
    NamedKey::F10,
    NamedKey::F11,
    NamedKey::F12,
];

/// What `key` sends to a program that set `mode`; `None` when there is no such
/// key.
pub fn bytes(key: TermKey, (ctrl, alt, shift): (bool, bool, bool), mode: TermMode) -> Option<Vec<u8>> {
    let mut mods = ModifiersState::empty();
    mods.set(ModifiersState::CONTROL, ctrl);
    mods.set(ModifiersState::ALT, alt);
    mods.set(ModifiersState::SHIFT, shift);
    let key = Key::Named(match key {
        TermKey::Enter => NamedKey::Enter,
        TermKey::Tab => NamedKey::Tab,
        TermKey::Esc => NamedKey::Escape,
        TermKey::Backspace => NamedKey::Backspace,
        TermKey::Delete => NamedKey::Delete,
        TermKey::Insert => NamedKey::Insert,
        TermKey::Up => NamedKey::ArrowUp,
        TermKey::Down => NamedKey::ArrowDown,
        TermKey::Left => NamedKey::ArrowLeft,
        TermKey::Right => NamedKey::ArrowRight,
        TermKey::Home => NamedKey::Home,
        TermKey::End => NamedKey::End,
        TermKey::PageUp => NamedKey::PageUp,
        TermKey::PageDown => NamedKey::PageDown,
        TermKey::Character(' ') => NamedKey::Space,
        TermKey::Function(number) => *FUNCTIONS.get(usize::from(number).checked_sub(1)?)?,
        TermKey::Character(c) => {
            let typed: String = if shift { c.to_uppercase().collect() } else { c.into() };
            // Ctrl with a letter is that letter's control byte.
            let text = if ctrl && c.is_ascii_alphabetic() { char::from(c as u8 & 0x1f).into() } else { typed.clone() };
            return input::encode(&Key::Character(SmolStr::new(typed)), Some(&text), mods, mode, true);
        }
    });
    input::encode(&key, None, mods, mode, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: (bool, bool, bool) = (false, false, false);
    const CTRL: (bool, bool, bool) = (true, false, false);
    const ALT: (bool, bool, bool) = (false, true, false);
    const SHIFT: (bool, bool, bool) = (false, false, true);

    fn sent(key: TermKey, mods: (bool, bool, bool), mode: TermMode) -> String {
        String::from_utf8(bytes(key, mods, mode).unwrap()).unwrap()
    }

    #[test]
    fn named_keys_send_what_they_do_on_the_mac() {
        let all = [
            (TermKey::Enter, "\r"),
            (TermKey::Tab, "\t"),
            (TermKey::Esc, "\x1b"),
            (TermKey::Backspace, "\x7f"),
            (TermKey::Delete, "\x1b[3~"),
            (TermKey::Insert, "\x1b[2~"),
            (TermKey::PageUp, "\x1b[5~"),
            (TermKey::PageDown, "\x1b[6~"),
            (TermKey::Function(1), "\x1bOP"),
            (TermKey::Function(5), "\x1b[15~"),
            (TermKey::Function(12), "\x1b[24~"),
        ];
        for (key, bytes) in all {
            assert_eq!(sent(key, NONE, TermMode::default()), bytes, "{key}");
            assert_eq!(sent(key, NONE, TermMode::APP_CURSOR), bytes, "{key}");
        }
        assert_eq!(bytes(TermKey::Function(13), NONE, TermMode::default()), None);
        assert_eq!(bytes(TermKey::Function(0), NONE, TermMode::default()), None);
    }

    #[test]
    fn the_arrows_are_others_for_a_program_that_asked_for_that() {
        let all = [(TermKey::Up, 'A'), (TermKey::Down, 'B'), (TermKey::Right, 'C'), (TermKey::Left, 'D'), (TermKey::Home, 'H'), (TermKey::End, 'F')];
        for (key, end) in all {
            assert_eq!(sent(key, NONE, TermMode::default()), format!("\x1b[{end}"));
            assert_eq!(sent(key, NONE, TermMode::APP_CURSOR), format!("\x1bO{end}"));
            assert_eq!(sent(key, CTRL, TermMode::APP_CURSOR), format!("\x1b[1;5{end}"));
        }
        assert_eq!(sent(TermKey::Left, ALT, TermMode::default()), "\x1bb", "a word back, as Option does");
    }

    #[test]
    fn characters_go_with_ctrl_alt_and_shift() {
        let of = |c, mods| sent(TermKey::Character(c), mods, TermMode::default());
        assert_eq!((of('c', CTRL), of('C', CTRL), of('z', CTRL)), ("\x03".into(), "\x03".into(), "\x1a".into()));
        assert_eq!((of('[', CTRL), of(' ', CTRL), of('/', CTRL)), ("\x1b".into(), "\0".into(), "\x1f".into()));
        assert_eq!((of('b', ALT), of('é', ALT), of(' ', ALT)), ("\x1bb".into(), "\x1bé".into(), "\x1b ".into()));
        assert_eq!((of('b', NONE), of('b', SHIFT), of('日', NONE)), ("b".into(), "B".into(), "日".into()));
        assert_eq!(of('c', (true, true, false)), "\x1b\x03");
    }

    #[test]
    fn shift_tab_and_shift_enter_are_keys_of_their_own() {
        assert_eq!(sent(TermKey::Tab, SHIFT, TermMode::default()), "\x1b[Z");
        assert_eq!(sent(TermKey::Enter, SHIFT, TermMode::default()), "\n");
    }
}
