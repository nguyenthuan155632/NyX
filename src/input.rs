//! Keyboard and mouse encoding (legacy xterm sequences).

use nyx_vt::TermMode;
use winit::event::KeyEvent;
use winit::keyboard::{Key, KeyCode, KeyLocation, ModifiersState, NamedKey, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

/// Bytes to send to the shell for a key press, if any.
pub fn encode_key(
    event: &KeyEvent,
    mods: ModifiersState,
    mode: TermMode,
    option_as_alt: bool,
) -> Option<Vec<u8>> {
    let shift = mods.shift_key();
    let alt = mods.alt_key() && option_as_alt;
    let ctrl = mods.control_key();
    // xterm modifier parameter: 1 + shift(1) + alt(2) + ctrl(4).
    let m = 1 + shift as u8 + 2 * alt as u8 + 4 * ctrl as u8;

    // `ESC [ 1 ; m X` style keys (arrows, Home, End, F1-F4).
    let letter = |c: char, ss3: bool| {
        if m > 1 {
            format!("\x1b[1;{m}{c}")
        } else if ss3 {
            format!("\x1bO{c}")
        } else {
            format!("\x1b[{c}")
        }
    };
    // `ESC [ n ; m ~` style keys.
    let tilde = |n: u8| {
        if m > 1 {
            format!("\x1b[{n};{m}~")
        } else {
            format!("\x1b[{n}~")
        }
    };
    if mode.contains(TermMode::APP_KEYPAD)
        && event.location == KeyLocation::Numpad
        && m == 1
        && let PhysicalKey::Code(code) = event.physical_key
        && let Some(seq) = keypad_application(code)
    {
        return Some(seq.as_bytes().to_vec());
    }
    let app = mode.contains(TermMode::APP_CURSOR);
    let esc = |s: &str| if alt { format!("\x1b{s}") } else { s.to_string() };

    let out = match &event.logical_key {
        Key::Named(key) => match key {
            NamedKey::Enter => esc("\r"),
            NamedKey::Escape => "\x1b".into(),
            NamedKey::Tab if shift => "\x1b[Z".into(),
            NamedKey::Tab => "\t".into(),
            NamedKey::Backspace if ctrl => esc("\x08"),
            NamedKey::Backspace => esc("\x7f"),
            NamedKey::Space if ctrl => esc("\0"),
            NamedKey::Space => esc(" "),
            NamedKey::ArrowUp => letter('A', app),
            NamedKey::ArrowDown => letter('B', app),
            NamedKey::ArrowRight => letter('C', app),
            NamedKey::ArrowLeft => letter('D', app),
            NamedKey::Home => letter('H', app),
            NamedKey::End => letter('F', app),
            NamedKey::Insert => tilde(2),
            NamedKey::Delete => tilde(3),
            NamedKey::PageUp => tilde(5),
            NamedKey::PageDown => tilde(6),
            NamedKey::F1 => letter('P', true),
            NamedKey::F2 => letter('Q', true),
            NamedKey::F3 => letter('R', true),
            NamedKey::F4 => letter('S', true),
            NamedKey::F5 => tilde(15),
            NamedKey::F6 => tilde(17),
            NamedKey::F7 => tilde(18),
            NamedKey::F8 => tilde(19),
            NamedKey::F9 => tilde(20),
            NamedKey::F10 => tilde(21),
            NamedKey::F11 => tilde(23),
            NamedKey::F12 => tilde(24),
            _ => return None,
        },
        _ => esc(event.text_with_all_modifiers()?),
    };
    Some(out.into_bytes())
}

/// What an unmodified keypad key sends in application keypad mode (DECKPAM,
/// DECNKM), as xterm sends it; `None` for keys that keep their usual bytes.
fn keypad_application(code: KeyCode) -> Option<&'static str> {
    Some(match code {
        KeyCode::Numpad0 => "\x1bOp",
        KeyCode::Numpad1 => "\x1bOq",
        KeyCode::Numpad2 => "\x1bOr",
        KeyCode::Numpad3 => "\x1bOs",
        KeyCode::Numpad4 => "\x1bOt",
        KeyCode::Numpad5 => "\x1bOu",
        KeyCode::Numpad6 => "\x1bOv",
        KeyCode::Numpad7 => "\x1bOw",
        KeyCode::Numpad8 => "\x1bOx",
        KeyCode::Numpad9 => "\x1bOy",
        KeyCode::NumpadEnter => "\x1bOM",
        KeyCode::NumpadAdd => "\x1bOk",
        KeyCode::NumpadComma => "\x1bOl",
        KeyCode::NumpadSubtract => "\x1bOm",
        KeyCode::NumpadDecimal => "\x1bOn",
        KeyCode::NumpadDivide => "\x1bOo",
        KeyCode::NumpadMultiply => "\x1bOj",
        KeyCode::NumpadEqual => "\x1bOX",
        _ => return None,
    })
}

/// The key a Cmd shortcut is looked up by (see `palette::shortcut`).
pub fn shortcut_key(event: &KeyEvent) -> Option<String> {
    shortcut_key_of(
        event.text_with_all_modifiers(),
        &event.key_without_modifiers(),
        event.physical_key,
    )
}

/// The key for a Cmd shortcut: what macOS maps the key to under Cmd
/// (`with_all`: Dvorak-QWERTY⌘ gives QWERTY, Russian and Greek layouts give
/// Latin letters), else the layout's own unmodified character, both when they
/// are plain ASCII; else the US key at that position, so shortcuts still work
/// on a layout with no Latin letters.
fn shortcut_key_of(with_all: Option<&str>, without: &Key, physical: PhysicalKey) -> Option<String> {
    let ascii = |s: &str| {
        let mut chars = s.chars();
        matches!((chars.next(), chars.next()), (Some(c), None) if c.is_ascii_graphic())
    };
    if let Some(s) = with_all.filter(|s| ascii(s)) {
        return Some(s.to_string());
    }
    match without {
        Key::Character(s) if ascii(s) => return Some(s.to_string()),
        // Named keys (arrows, Enter) are not character shortcuts.
        Key::Named(_) => return None,
        _ => {}
    }
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    let c = match code {
        KeyCode::KeyA => 'a',
        KeyCode::KeyB => 'b',
        KeyCode::KeyC => 'c',
        KeyCode::KeyD => 'd',
        KeyCode::KeyE => 'e',
        KeyCode::KeyF => 'f',
        KeyCode::KeyG => 'g',
        KeyCode::KeyH => 'h',
        KeyCode::KeyI => 'i',
        KeyCode::KeyJ => 'j',
        KeyCode::KeyK => 'k',
        KeyCode::KeyL => 'l',
        KeyCode::KeyM => 'm',
        KeyCode::KeyN => 'n',
        KeyCode::KeyO => 'o',
        KeyCode::KeyP => 'p',
        KeyCode::KeyQ => 'q',
        KeyCode::KeyR => 'r',
        KeyCode::KeyS => 's',
        KeyCode::KeyT => 't',
        KeyCode::KeyU => 'u',
        KeyCode::KeyV => 'v',
        KeyCode::KeyW => 'w',
        KeyCode::KeyX => 'x',
        KeyCode::KeyY => 'y',
        KeyCode::KeyZ => 'z',
        KeyCode::Digit0 => '0',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8',
        KeyCode::Digit9 => '9',
        KeyCode::Minus => '-',
        KeyCode::Equal => '=',
        KeyCode::BracketLeft => '[',
        KeyCode::BracketRight => ']',
        _ => return None,
    };
    Some(c.to_string())
}

/// Encode a mouse report. `button` is the xterm button code (0 left, 1 middle,
/// 2 right, 64/65 wheel, +32 for motion). `col` and `row` are zero-based.
pub fn mouse_report(
    button: u8,
    pressed: bool,
    col: usize,
    row: usize,
    mods: ModifiersState,
    mode: TermMode,
) -> Option<Vec<u8>> {
    // X10 compatibility mode (9) reports button presses only, without
    // modifiers.
    let x10 = !mode.intersects(TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION);
    if x10 && !pressed {
        return None;
    }
    let mods = if x10 { ModifiersState::empty() } else { mods };
    let mod_bits =
        4 * mods.shift_key() as u8 + 8 * mods.alt_key() as u8 + 16 * mods.control_key() as u8;
    let code = button + mod_bits;
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if pressed { 'M' } else { 'm' };
        return Some(format!("\x1b[<{code};{};{}{end}", col + 1, row + 1).into_bytes());
    }
    // Legacy encoding cannot address cells past 223.
    if col >= 223 || row >= 223 {
        return None;
    }
    // A legacy release has no button number (3), but keeps the modifier
    // bits, as xterm sends it.
    let code = if pressed { code } else { 3 + mod_bits };
    Some(vec![0x1b, b'[', b'M', 32 + code, 33 + col as u8, 33 + row as u8])
}

/// Text to send for a paste.
pub fn paste(text: &str, mode: TermMode) -> Vec<u8> {
    if mode.contains(TermMode::BRACKETED_PASTE) {
        // Strip ESC so pasted text cannot end the bracket early.
        format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keypad_application_sequences() {
        let digits = [
            KeyCode::Numpad0,
            KeyCode::Numpad1,
            KeyCode::Numpad2,
            KeyCode::Numpad3,
            KeyCode::Numpad4,
            KeyCode::Numpad5,
            KeyCode::Numpad6,
            KeyCode::Numpad7,
            KeyCode::Numpad8,
            KeyCode::Numpad9,
        ];
        for (code, last) in digits.into_iter().zip("pqrstuvwxy".chars()) {
            assert_eq!(keypad_application(code), Some(format!("\x1bO{last}").as_str()));
        }
        let others = [
            (KeyCode::NumpadEnter, "\x1bOM"),
            (KeyCode::NumpadAdd, "\x1bOk"),
            (KeyCode::NumpadSubtract, "\x1bOm"),
            (KeyCode::NumpadDecimal, "\x1bOn"),
            (KeyCode::NumpadDivide, "\x1bOo"),
            (KeyCode::NumpadMultiply, "\x1bOj"),
            (KeyCode::NumpadEqual, "\x1bOX"),
        ];
        for (code, seq) in others {
            assert_eq!(keypad_application(code), Some(seq));
        }
        // Keys off the keypad are not touched.
        assert_eq!(keypad_application(KeyCode::Digit1), None);
        assert_eq!(keypad_application(KeyCode::Enter), None);
    }

    #[test]
    fn x10_mode_reports_presses_only() {
        let x10 = TermMode::MOUSE_X10;
        let shift = ModifiersState::SHIFT;
        assert_eq!(
            mouse_report(0, true, 2, 3, shift, x10),
            Some(b"\x1b[M #$".to_vec())
        );
        assert_eq!(mouse_report(0, false, 2, 3, shift, x10), None);
        let click = TermMode::MOUSE_REPORT_CLICK;
        assert_eq!(
            mouse_report(0, true, 2, 3, shift, click),
            Some(b"\x1b[M$#$".to_vec())
        );
        // The release keeps Shift (3 + 4), like xterm.
        assert_eq!(
            mouse_report(0, false, 2, 3, shift, click),
            Some(b"\x1b[M'#$".to_vec())
        );
        let sgr = click | TermMode::SGR_MOUSE;
        assert_eq!(
            mouse_report(0, false, 2, 3, ModifiersState::empty(), sgr),
            Some(b"\x1b[<0;3;4m".to_vec())
        );
    }

    fn ch(s: &str) -> Key {
        Key::Character(s.into())
    }

    #[test]
    fn shortcut_keys_on_any_layout() {
        let code = PhysicalKey::Code;
        // US.
        assert_eq!(shortcut_key_of(Some("t"), &ch("t"), code(KeyCode::KeyT)).as_deref(), Some("t"));
        assert_eq!(shortcut_key_of(Some("}"), &ch("]"), code(KeyCode::BracketRight)).as_deref(), Some("}"));
        // Dvorak-QWERTY⌘: the layout types "y" at QWERTY's T, Cmd maps it to "t".
        assert_eq!(shortcut_key_of(Some("t"), &ch("y"), code(KeyCode::KeyT)).as_deref(), Some("t"));
        // Plain Dvorak: Cmd keeps the Dvorak letter, wherever the key is.
        assert_eq!(shortcut_key_of(Some("w"), &ch("w"), code(KeyCode::Comma)).as_deref(), Some("w"));
        // Dvorak's "'" sits on QWERTY's Q: Cmd+' must not quit.
        assert_eq!(shortcut_key_of(Some("'"), &ch("'"), code(KeyCode::KeyQ)).as_deref(), Some("'"));
        // Russian: Cmd maps to Latin.
        assert_eq!(shortcut_key_of(Some("t"), &ch("е"), code(KeyCode::KeyT)).as_deref(), Some("t"));
        // Russian, Greek, Hebrew, Arabic without a Latin Cmd mapping: the key's position.
        assert_eq!(shortcut_key_of(Some("й"), &ch("й"), code(KeyCode::KeyQ)).as_deref(), Some("q"));
        assert_eq!(shortcut_key_of(Some("ς"), &ch("ς"), code(KeyCode::KeyW)).as_deref(), Some("w"));
        assert_eq!(shortcut_key_of(None, &ch("ש"), code(KeyCode::KeyA)).as_deref(), Some("a"));
        assert_eq!(shortcut_key_of(Some("ة"), &ch("ة"), code(KeyCode::KeyT)).as_deref(), Some("t"));
        assert_eq!(shortcut_key_of(None, &ch("х"), code(KeyCode::BracketLeft)).as_deref(), Some("["));
        // Ctrl gives a control character: the unmodified key is used.
        assert_eq!(shortcut_key_of(Some("\u{14}"), &ch("t"), code(KeyCode::KeyT)).as_deref(), Some("t"));
        // Option characters are not ASCII: the unmodified key is used.
        assert_eq!(shortcut_key_of(Some("†"), &ch("t"), code(KeyCode::KeyT)).as_deref(), Some("t"));
        // Named keys are not character shortcuts.
        let enter = Key::Named(NamedKey::Enter);
        assert_eq!(shortcut_key_of(Some("\r"), &enter, code(KeyCode::Enter)), None);
        assert_eq!(shortcut_key_of(None, &ch("ö"), code(KeyCode::Semicolon)), None);
    }

    /// xterm normal tracking (1000) keeps the modifier bits on a release:
    /// Cb = 3 + shift(4) + meta(8) + ctrl(16).
    #[test]
    fn repro_legacy_release_keeps_modifiers() {
        let click = TermMode::MOUSE_REPORT_CLICK;
        assert_eq!(
            mouse_report(0, false, 2, 3, ModifiersState::CONTROL, click),
            Some(vec![0x1b, b'[', b'M', 32 + 3 + 16, 33 + 2, 33 + 3])
        );
    }
}

/// The key press logic of Nyx's winit patch (`vendor/winit`), built here so
/// its tests run with Nyx's: a path dependency's own tests do not.
#[cfg(test)]
#[path = "../vendor/winit/src/platform_impl/macos/ime_press.rs"]
mod winit_ime_press;
