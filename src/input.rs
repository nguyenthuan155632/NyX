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
    if mode.contains(TermMode::APP_KEYPAD)
        && event.location == KeyLocation::Numpad
        && !(mods.shift_key() || mods.control_key() || (mods.alt_key() && option_as_alt))
        && let PhysicalKey::Code(code) = event.physical_key
        && let Some(seq) = keypad_application(code)
    {
        return Some(seq.as_bytes().to_vec());
    }
    encode(&event.logical_key, event.text_with_all_modifiers(), mods, mode, option_as_alt)
}

/// Bytes for `key`, wherever it was pressed. `text` is what a character key
/// types with `mods`.
pub fn encode(key: &Key, text: Option<&str>, mods: ModifiersState, mode: TermMode, option_as_alt: bool) -> Option<Vec<u8>> {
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
    let app = mode.contains(TermMode::APP_CURSOR);
    let esc = |s: &str| if alt { format!("\x1b{s}") } else { s.to_string() };

    if let Some(seq) = editing_key(key, mods) {
        return Some(seq.to_vec());
    }

    let out = match key {
        Key::Named(key) => match key {
            NamedKey::Enter => enter(shift, alt, ctrl).into(),
            NamedKey::Escape => escape(alt).into(),
            NamedKey::Tab => tab(shift, alt).into(),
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
        // Ctrl + a symbol or digit sends its control byte by xterm's table,
        // whatever text macOS makes of the key. Under Ctrl the logical key
        // is the layout's character with Shift but not Ctrl or Option.
        Key::Character(c) if ctrl && !mods.super_key() && ctrl_symbol(c).is_some() => {
            esc(&ctrl_symbol(c).map(char::from)?.to_string())
        }
        _ => esc(text?),
    };
    Some(out.into_bytes())
}

/// The control byte for Ctrl + a symbol or digit key, as xterm sends it:
/// `@`, Space or `2` give NUL; `[` or `3` ESC; `\` or `4` FS; `]` or `5`
/// GS; `^` or `6` RS; `_`, `-`, `/` or `7` US; `?` or `8` DEL. Letters and
/// other keys are not here.
fn ctrl_symbol(key: &str) -> Option<u8> {
    Some(match key {
        "@" | " " | "2" => 0x00,
        "[" | "3" => 0x1b,
        "\\" | "4" => 0x1c,
        "]" | "5" => 0x1d,
        "^" | "6" => 0x1e,
        "_" | "-" | "/" | "7" => 0x1f,
        "?" | "8" => 0x7f,
        _ => return None,
    })
}

/// What Esc sends: with Option as Alt it gets the ESC prefix like any
/// other key (`ESC ESC`, as xterm's metaSendsEscape sends it).
fn escape(alt: bool) -> &'static str {
    if alt { "\x1b\x1b" } else { "\x1b" }
}

/// What Tab sends: Shift+Tab is back-tab (`ESC [ Z`); with Option as Alt
/// a plain Tab gets the ESC prefix, like Enter, Backspace and text keys.
fn tab(shift: bool, alt: bool) -> &'static str {
    match (shift, alt) {
        (true, _) => "\x1b[Z",
        (false, true) => "\x1b\t",
        (false, false) => "\t",
    }
}

/// The line-editing keys of macOS, as Terminal.app, iTerm2 and Ghostty
/// send them: bytes that readline and zle bind by default.
///
/// | Keys | Bytes | Edit |
/// |---|---|---|
/// | Option+Left / Right | `ESC b` / `ESC f` | back / forward a word |
/// | Option+Backspace | `ESC DEL` | delete the word before |
/// | Option+Delete | `ESC d` | delete the word after |
/// | Cmd+Left / Right | `^A` / `^E` | start / end of line |
/// | Cmd+Backspace | `^U` | delete to the start of the line |
/// | Cmd+Delete | `^K` | delete to the end of the line |
/// | Cmd+Enter | LF | a new line without submitting (see `enter`) |
///
/// The xterm form of Option+Left (`ESC [ 1 ; 3 D`) is unbound in a default
/// zsh, which prints its tail (`;3D`) instead. The Option keys hold whatever
/// `option_as_alt` says, since these keys have no Option character to type.
/// Only Option alone or Cmd alone counts: with Shift or Ctrl added the key
/// keeps its usual meaning.
pub fn editing_key(key: &Key, mods: ModifiersState) -> Option<&'static [u8]> {
    let Key::Named(key) = key else {
        return None;
    };
    let seq: &'static [u8] = if mods == ModifiersState::ALT {
        match key {
            NamedKey::ArrowLeft => b"\x1bb",
            NamedKey::ArrowRight => b"\x1bf",
            NamedKey::Backspace => b"\x1b\x7f",
            NamedKey::Delete => b"\x1bd",
            _ => return None,
        }
    } else if mods == ModifiersState::SUPER {
        match key {
            NamedKey::ArrowLeft => b"\x01",
            NamedKey::ArrowRight => b"\x05",
            NamedKey::Backspace => b"\x15",
            NamedKey::Delete => b"\x0b",
            NamedKey::Enter => b"\n",
            _ => return None,
        }
    } else {
        return None;
    };
    Some(seq)
}

/// The ⌘ character keys an editor (`TermMode::EDITOR`, ?5522) gets instead
/// of NyX: save, undo, copy, cut, select all, find, find next, select
/// line, comment and close.
const EDITOR_CMD_KEYS: &[u8] = b"szcxafgl/w";

/// The ⌘ keys of an editor that a field over its pane (the search field,
/// the finder, a tab's name) or the sidebar passes on, closing itself:
/// save, close, find and find next. Its editing keys (⌘A, ⌘C, ⌘X, ⌘Z …)
/// stay with the field.
pub const FIELD_PASSES: &[&str] = &["s", "w", "f", "g"];

/// Whether ⌘`shortcut` goes on to the editor from a field over its pane.
pub fn field_passes(shortcut: &str) -> bool {
    FIELD_PASSES.iter().any(|k| shortcut.eq_ignore_ascii_case(k))
}

/// Whether an editor (?5522) runs in a terminal in `mode`: the mode is set
/// and the alternate screen, where an editor draws, is on.
pub fn editor_mode(mode: TermMode) -> bool {
    mode.contains(TermMode::EDITOR | TermMode::ALT_SCREEN)
}

/// What a key sends to a program that set `TermMode::EDITOR` (?5522), for
/// the keys it takes from NyX; `None` when `mode` lacks it or the key is not
/// one of them, so the key goes on as usual. The mode counts only on the
/// alternate screen, where an editor runs: set anywhere else (by `cat` of a
/// file holding the sequence, say) it would take ⌘W and the like from a
/// shell.
///
/// The bytes follow the kitty keyboard protocol, with the modifier
/// parameter m = 1 + shift(1) + alt(2) + ctrl(4) + super(8):
///
/// | Keys | Bytes |
/// |---|---|
/// | ⌘ + `s z c x a f g l / w` (Shift too, but for `f` and `l`) | `CSI code ; m u` (⌘S `CSI 115;9u`) |
/// | ⌘ or ⌥ + arrows (Shift too) | `CSI 1 ; m A/B/C/D` (⌘← `CSI 1;9D`) |
/// | ⌘ or ⌥ + Backspace | `CSI 127 ; m u` |
/// | ⌘ or ⌥ + Delete | `CSI 3 ; m ~` |
///
/// `shortcut` is the key as `shortcut_key` finds it. The ⌥ keys hold
/// whatever `option_as_alt` says, like `editing_key`'s. Every other key,
/// ⌘V, ⌘T and ⌘⌥ arrows among them, stays NyX's.
pub fn editor_key(mode: TermMode, key: &Key, shortcut: Option<&str>, mods: ModifiersState) -> Option<Vec<u8>> {
    if !editor_mode(mode) {
        return None;
    }
    let base = mods - ModifiersState::SHIFT;
    if base != ModifiersState::SUPER && base != ModifiersState::ALT {
        return None;
    }
    let m = 1 + mods.shift_key() as u8 + 2 * mods.alt_key() as u8 + 8 * mods.super_key() as u8;
    let seq = match key {
        Key::Named(NamedKey::ArrowUp) => format!("\x1b[1;{m}A"),
        Key::Named(NamedKey::ArrowDown) => format!("\x1b[1;{m}B"),
        Key::Named(NamedKey::ArrowRight) => format!("\x1b[1;{m}C"),
        Key::Named(NamedKey::ArrowLeft) => format!("\x1b[1;{m}D"),
        Key::Named(NamedKey::Backspace) => format!("\x1b[127;{m}u"),
        Key::Named(NamedKey::Delete) => format!("\x1b[3;{m}~"),
        Key::Named(_) => return None,
        _ if base == ModifiersState::SUPER => {
            let c = shortcut?.to_ascii_lowercase();
            let &[b] = c.as_bytes() else {
                return None;
            };
            // ⌘⇧F is NyX's search in files, not the editor's find, ⌘⇧L hides
            // the web pages beside it, or shows them, and ⌘⇧S lists the workers.
            if !EDITOR_CMD_KEYS.contains(&b) || (matches!(b, b'f' | b'l' | b's') && mods.shift_key()) {
                return None;
            }
            format!("\x1b[{b};{m}u")
        }
        _ => return None,
    };
    Some(seq.into_bytes())
}

/// Whether an auto-repeat of a key `editor_key` sends goes to the editor
/// too: moves and deletes, and ⌘Z / ⌘⇧Z, do; other ⌘ character keys (⌘W,
/// ⌘S, ⌘/ …) act once per press.
pub fn editor_key_repeats(key: &Key, shortcut: Option<&str>) -> bool {
    match key {
        Key::Named(_) => true,
        _ => shortcut.is_some_and(|s| s.eq_ignore_ascii_case("z")),
    }
}

/// What Enter sends. Shift+Enter sends LF (what Ctrl+J types): Claude
/// Code, Codex and similar tell it from Enter and start a new line instead
/// of submitting, while shells and editors take it as Enter, so a command
/// typed with Shift still down (after a `"` or `)`) runs as usual. Option
/// with `option_as_alt` sends `ESC CR`; with Ctrl it stays CR.
fn enter(shift: bool, alt: bool, ctrl: bool) -> &'static str {
    if alt {
        "\x1b\r"
    } else if shift && !ctrl {
        "\n"
    } else {
        "\r"
    }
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

/// The key a Cmd shortcut is looked up by (see `actions::shortcut`), with
/// `mods` held.
pub fn shortcut_key(event: &KeyEvent, mods: ModifiersState) -> Option<String> {
    shortcut_key_of(
        event.text_with_all_modifiers(),
        &event.key_without_modifiers(),
        event.physical_key,
        mods.alt_key(),
    )
}

/// The key for a Cmd shortcut: what macOS maps the key to under Cmd
/// (`with_all`: Dvorak-QWERTY⌘ gives QWERTY, Russian and Greek layouts give
/// Latin letters), else the layout's own unmodified character, both when they
/// are plain ASCII; else the US key at that position, so shortcuts still work
/// on a layout with no Latin letters. With Option down (`option`) a key can
/// type a symbol of its own that is plain ASCII: ⌥⌘N is "~" and ⌥⌘I "^" on
/// a US keyboard, ⌥⌘L "@" on a German one. So `with_all` counts then only
/// where it is the US key at that position, as the layouts that change under
/// Cmd have it.
pub fn shortcut_key_of(with_all: Option<&str>, without: &Key, physical: PhysicalKey, option: bool) -> Option<String> {
    let ascii = |s: &str| {
        let mut chars = s.chars();
        matches!((chars.next(), chars.next()), (Some(c), None) if c.is_ascii_graphic())
    };
    let us = us_key(physical);
    let typed = |s: &str| option && !us.is_some_and(|c| s.eq_ignore_ascii_case(c.encode_utf8(&mut [0; 4])));
    if let Some(s) = with_all.filter(|s| ascii(s) && !typed(s)) {
        return Some(s.to_string());
    }
    match without {
        Key::Character(s) if ascii(s) => return Some(s.to_string()),
        // Named keys (arrows, Enter) are not character shortcuts.
        Key::Named(_) => return None,
        _ => {}
    }
    us.map(String::from)
}

/// Whether the period typed by this key is one that needs Shift, as on a
/// French keyboard. Not a key at the period's own place, which ⌘ can make
/// one on a layout without Latin letters. `without`: the key with no
/// modifiers.
pub fn shifted_period(without: &Key, physical: PhysicalKey) -> bool {
    physical != PhysicalKey::Code(KeyCode::Period) && !matches!(without, Key::Character(c) if c == ".")
}

/// Whether Option makes the key found as `key` type plain ASCII of its own,
/// `text`: ⌥W is "|" on a Croatian keyboard.
pub fn types_symbol(text: Option<&str>, key: &str) -> bool {
    text.is_some_and(|t| t.len() == 1 && t.as_bytes()[0].is_ascii_graphic() && !t.eq_ignore_ascii_case(key))
}

/// The character of the key at `physical` on a US keyboard, unshifted.
fn us_key(physical: PhysicalKey) -> Option<char> {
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
        KeyCode::Period => '.',
        _ => return None,
    };
    Some(c)
}

/// Encode a mouse report. `button` is the xterm button code (0 left, 1 middle,
/// 2 right, 64/65 wheel, +32 for motion). `cell` is the zero-based (column,
/// row); `pixel` the zero-based pointer position in pixels within the pane's
/// text area, used by SGR pixel reports (1016).
///
/// The encodings, by xterm's precedence when several are set: SGR (1006)
/// and SGR pixels (1016) `CSI < b ; x ; y M/m`; urxvt (1015) `CSI b ; x ; y
/// M` with b offset by 32; UTF-8 (1005), the legacy bytes with each
/// coordinate above 127 written as a UTF-8 code point; else the legacy
/// `CSI M b x y` bytes.
pub fn mouse_report(
    button: u8,
    pressed: bool,
    cell: (usize, usize),
    pixel: (usize, usize),
    mods: ModifiersState,
    mode: TermMode,
) -> Option<Vec<u8>> {
    let (col, row) = cell;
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
    if mode.intersects(TermMode::SGR_MOUSE | TermMode::SGR_PIXELS_MOUSE) {
        let end = if pressed { 'M' } else { 'm' };
        // Pixel positions are one-based like cells, as xterm sends them.
        let (x, y) = if mode.contains(TermMode::SGR_PIXELS_MOUSE) { pixel } else { cell };
        return Some(format!("\x1b[<{code};{};{}{end}", x + 1, y + 1).into_bytes());
    }
    // The other encodings have no release button number (3), but keep the
    // modifier bits, as xterm sends them.
    let code = if pressed { code } else { 3 + mod_bits };
    if mode.contains(TermMode::URXVT_MOUSE) {
        return Some(format!("\x1b[{};{};{}M", 32 + u32::from(code), col + 1, row + 1).into_bytes());
    }
    if mode.contains(TermMode::UTF8_MOUSE) {
        // Each value is 32 + the one-based coordinate; UTF-8 reaches 2047.
        let mut out = String::from("\x1b[M");
        for value in [32 + usize::from(code), 33 + col, 33 + row] {
            if value > 0x7ff {
                return None;
            }
            out.push(char::from_u32(value as u32)?);
        }
        return Some(out.into_bytes());
    }
    // Legacy encoding cannot address cells past 223.
    if col >= 223 || row >= 223 {
        return None;
    }
    Some(vec![0x1b, b'[', b'M', 32 + code, 33 + col as u8, 33 + row as u8])
}

/// `count` of the same report, one after another (wheel notches).
pub fn mouse_reports(
    button: u8,
    pressed: bool,
    count: usize,
    cell: (usize, usize),
    pixel: (usize, usize),
    mods: ModifiersState,
    mode: TermMode,
) -> Option<Vec<u8>> {
    mouse_report(button, pressed, cell, pixel, mods, mode).map(|r| r.repeat(count))
}

/// What ends a pasted text that is marked as such.
pub const PASTE_END: &str = "\x1b[201~";

/// Text to send for a paste.
pub fn paste(text: &str, mode: TermMode) -> Vec<u8> {
    if mode.contains(TermMode::BRACKETED_PASTE) {
        // Strip ESC so pasted text cannot end the bracket early.
        format!("\x1b[200~{}{PASTE_END}", text.replace('\x1b', "")).into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three wheel notches down, as a mouse notch over a pane sends them:
    /// the three reports as one string, for one write.
    #[test]
    fn wheel_reports_go_together() {
        let none = ModifiersState::empty();
        let sgr = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        assert_eq!(
            mouse_reports(65, true, 3, (29, 9), (0, 0), none, sgr),
            Some(b"\x1b[<65;30;10M\x1b[<65;30;10M\x1b[<65;30;10M".to_vec())
        );
        assert_eq!(
            mouse_reports(64, true, 1, (0, 0), (0, 0), none, sgr),
            mouse_report(64, true, (0, 0), (0, 0), none, sgr)
        );
        // Legacy encoding past cell 223 reports nothing, not empty bytes.
        assert_eq!(mouse_reports(64, true, 2, (300, 0), (0, 0), none, TermMode::MOUSE_REPORT_CLICK), None);
    }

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
    fn macos_editing_keys() {
        let named = Key::Named;
        let alt = ModifiersState::ALT;
        let cmd = ModifiersState::SUPER;
        let key = |k, mods| editing_key(&named(k), mods);
        assert_eq!(key(NamedKey::ArrowLeft, alt), Some(&b"\x1bb"[..]));
        assert_eq!(key(NamedKey::ArrowRight, alt), Some(&b"\x1bf"[..]));
        assert_eq!(key(NamedKey::Backspace, alt), Some(&b"\x1b\x7f"[..]));
        assert_eq!(key(NamedKey::Delete, alt), Some(&b"\x1bd"[..]));
        assert_eq!(key(NamedKey::ArrowLeft, cmd), Some(&b"\x01"[..]));
        assert_eq!(key(NamedKey::ArrowRight, cmd), Some(&b"\x05"[..]));
        assert_eq!(key(NamedKey::Backspace, cmd), Some(&b"\x15"[..]));
        assert_eq!(key(NamedKey::Delete, cmd), Some(&b"\x0b"[..]));
        assert_eq!(key(NamedKey::Enter, cmd), Some(&b"\n"[..]));
        assert_eq!(key(NamedKey::Enter, alt), None);
        // Other keys and other modifier sets keep their usual meaning:
        // Cmd+Option+arrows move focus between panes.
        assert_eq!(key(NamedKey::ArrowUp, alt), None);
        assert_eq!(key(NamedKey::ArrowUp, cmd), None);
        assert_eq!(key(NamedKey::ArrowLeft, ModifiersState::empty()), None);
        assert_eq!(key(NamedKey::ArrowLeft, alt | ModifiersState::SHIFT), None);
        assert_eq!(key(NamedKey::ArrowLeft, alt | ModifiersState::CONTROL), None);
        assert_eq!(key(NamedKey::ArrowLeft, alt | cmd), None);
        assert_eq!(editing_key(&ch("b"), alt), None);
    }

    #[test]
    fn editor_keys() {
        let on = TermMode::EDITOR | TermMode::ALT_SCREEN;
        let cmd = ModifiersState::SUPER;
        let shift = ModifiersState::SHIFT;
        let alt = ModifiersState::ALT;
        let named = Key::Named;
        let key = |k: &Key, s: Option<&str>, mods| editor_key(on, k, s, mods).map(|b| String::from_utf8(b).unwrap());
        for (s, code) in [("s", 115), ("z", 122), ("c", 99), ("x", 120), ("a", 97), ("f", 102), ("g", 103), ("l", 108), ("/", 47), ("w", 119)] {
            assert_eq!(key(&ch(s), Some(s), cmd), Some(format!("\x1b[{code};9u")), "{s}");
            // With Shift the shortcut key may be the capital.
            let up = s.to_ascii_uppercase();
            if matches!(s, "f" | "l" | "s") {
                // ⌘⇧F searches the files instead, ⌘⇧L is for the web pages, and
                // ⌘⇧S for the browser workers.
                assert_eq!(key(&ch(&up), Some(&up), cmd | shift), None);
                continue;
            }
            assert_eq!(key(&ch(&up), Some(&up), cmd | shift), Some(format!("\x1b[{code};10u")), "{s}");
        }
        assert_eq!(key(&ch("s"), Some("s"), cmd).as_deref(), Some("\x1b[115;9u"));
        assert_eq!(key(&ch("Z"), Some("Z"), cmd | shift).as_deref(), Some("\x1b[122;10u"));
        assert_eq!(key(&ch("/"), Some("/"), cmd).as_deref(), Some("\x1b[47;9u"));
        assert_eq!(key(&ch("G"), Some("G"), cmd | shift).as_deref(), Some("\x1b[103;10u"));
        // The shortcut key decides, not the layout's character.
        assert_eq!(key(&ch("ы"), Some("s"), cmd).as_deref(), Some("\x1b[115;9u"));
        for (k, c) in [(NamedKey::ArrowUp, 'A'), (NamedKey::ArrowDown, 'B'), (NamedKey::ArrowRight, 'C'), (NamedKey::ArrowLeft, 'D')] {
            assert_eq!(key(&named(k), None, cmd), Some(format!("\x1b[1;9{c}")));
            assert_eq!(key(&named(k), None, cmd | shift), Some(format!("\x1b[1;10{c}")));
            assert_eq!(key(&named(k), None, alt), Some(format!("\x1b[1;3{c}")));
            assert_eq!(key(&named(k), None, alt | shift), Some(format!("\x1b[1;4{c}")));
        }
        assert_eq!(key(&named(NamedKey::ArrowLeft), None, cmd).as_deref(), Some("\x1b[1;9D"));
        assert_eq!(key(&named(NamedKey::ArrowRight), None, cmd | shift).as_deref(), Some("\x1b[1;10C"));
        assert_eq!(key(&named(NamedKey::Backspace), None, cmd).as_deref(), Some("\x1b[127;9u"));
        assert_eq!(key(&named(NamedKey::Delete), None, cmd).as_deref(), Some("\x1b[3;9~"));
        assert_eq!(key(&named(NamedKey::Backspace), None, alt).as_deref(), Some("\x1b[127;3u"));
        assert_eq!(key(&named(NamedKey::Delete), None, alt).as_deref(), Some("\x1b[3;3~"));

        // NyX keeps the rest: paste, tabs, windows, the finder, font size,
        // ⌘⌥ arrows (pane focus), ⌘Enter, and keys without ⌘ or ⌥.
        for s in ["v", "t", "n", "k", "d", "q", "1", "=", "-", "K", "o"] {
            assert_eq!(key(&ch(s), Some(s), cmd), None, "{s}");
        }
        assert_eq!(key(&ch("k"), Some("k"), cmd | shift), None);
        assert_eq!(key(&named(NamedKey::ArrowLeft), None, cmd | alt), None);
        assert_eq!(key(&named(NamedKey::Enter), None, cmd), None);
        assert_eq!(key(&named(NamedKey::ArrowLeft), None, ModifiersState::empty()), None);
        assert_eq!(key(&named(NamedKey::ArrowLeft), None, shift), None);
        assert_eq!(key(&named(NamedKey::ArrowLeft), None, ModifiersState::CONTROL), None);
        assert_eq!(key(&ch("s"), Some("s"), cmd | ModifiersState::CONTROL), None);
        assert_eq!(key(&ch("s"), Some("s"), alt), None);
        assert_eq!(key(&ch("s"), Some("s"), ModifiersState::empty()), None);
        assert_eq!(key(&ch("s"), None, cmd), None);
    }

    /// Only the pane's mode decides: without ?5522, even in a full-screen
    /// program, every key keeps what it did before.
    #[test]
    fn editor_keys_need_the_mode() {
        let cmd = ModifiersState::SUPER;
        let alt = ModifiersState::ALT;
        let left = Key::Named(NamedKey::ArrowLeft);
        let all = TermMode(!TermMode::EDITOR.0);
        // Set on the main screen it does nothing either: a file holding the
        // sequence, printed by `cat`, takes no keys from the shell.
        let all_but_alt = TermMode(!TermMode::ALT_SCREEN.0);
        for mode in [TermMode::default(), TermMode::ALT_SCREEN, all, TermMode::EDITOR, all_but_alt] {
            assert_eq!(editor_key(mode, &ch("s"), Some("s"), cmd), None);
            assert_eq!(editor_key(mode, &ch("z"), Some("z"), cmd), None);
            assert_eq!(editor_key(mode, &left, None, cmd), None);
            assert_eq!(editor_key(mode, &left, None, alt), None);
        }
        // So ⌘← and ⌥← edit the shell's line as before, and ⌘S runs NyX's
        // action (none).
        assert_eq!(editing_key(&left, cmd), Some(&b"\x01"[..]));
        assert_eq!(editing_key(&left, alt), Some(&b"\x1bb"[..]));
        assert!(editor_key(TermMode::EDITOR | TermMode::ALT_SCREEN, &left, None, cmd).is_some());
    }

    #[test]
    fn only_moves_deletes_and_undo_repeat_in_an_editor() {
        for k in [NamedKey::ArrowLeft, NamedKey::ArrowDown, NamedKey::Backspace, NamedKey::Delete] {
            assert!(editor_key_repeats(&Key::Named(k), None));
        }
        assert!(editor_key_repeats(&ch("z"), Some("z")));
        assert!(editor_key_repeats(&ch("Z"), Some("Z")));
        for s in ["w", "s", "a", "f", "l", "/", "c", "x", "g"] {
            assert!(!editor_key_repeats(&ch(s), Some(s)), "{s}");
        }
    }

    #[test]
    fn shift_enter_sends_lf() {
        assert_eq!(enter(false, false, false), "\r");
        assert_eq!(enter(true, false, false), "\n");
        // Option+Enter (with `option_as_alt`) is unchanged.
        assert_eq!(enter(false, true, false), "\x1b\r");
        assert_eq!(enter(true, true, false), "\x1b\r");
        assert_eq!(enter(true, false, true), "\r");
        assert_eq!(enter(false, false, true), "\r");
    }

    #[test]
    fn x10_mode_reports_presses_only() {
        let x10 = TermMode::MOUSE_X10;
        let shift = ModifiersState::SHIFT;
        assert_eq!(
            mouse_report(0, true, (2, 3), (0, 0), shift, x10),
            Some(b"\x1b[M #$".to_vec())
        );
        assert_eq!(mouse_report(0, false, (2, 3), (0, 0), shift, x10), None);
        let click = TermMode::MOUSE_REPORT_CLICK;
        assert_eq!(
            mouse_report(0, true, (2, 3), (0, 0), shift, click),
            Some(b"\x1b[M$#$".to_vec())
        );
        // The release keeps Shift (3 + 4), like xterm.
        assert_eq!(
            mouse_report(0, false, (2, 3), (0, 0), shift, click),
            Some(b"\x1b[M'#$".to_vec())
        );
        let sgr = click | TermMode::SGR_MOUSE;
        assert_eq!(
            mouse_report(0, false, (2, 3), (0, 0), ModifiersState::empty(), sgr),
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
        assert_eq!(shortcut_key_of(Some("t"), &ch("t"), code(KeyCode::KeyT), false).as_deref(), Some("t"));
        assert_eq!(shortcut_key_of(Some("}"), &ch("]"), code(KeyCode::BracketRight), false).as_deref(), Some("}"));
        // Dvorak-QWERTY⌘: the layout types "y" at QWERTY's T, Cmd maps it to "t".
        assert_eq!(shortcut_key_of(Some("t"), &ch("y"), code(KeyCode::KeyT), false).as_deref(), Some("t"));
        // Plain Dvorak: Cmd keeps the Dvorak letter, wherever the key is.
        assert_eq!(shortcut_key_of(Some("w"), &ch("w"), code(KeyCode::Comma), false).as_deref(), Some("w"));
        // Dvorak's "'" sits on QWERTY's Q: Cmd+' must not quit.
        assert_eq!(shortcut_key_of(Some("'"), &ch("'"), code(KeyCode::KeyQ), false).as_deref(), Some("'"));
        // Russian: Cmd maps to Latin.
        assert_eq!(shortcut_key_of(Some("t"), &ch("е"), code(KeyCode::KeyT), false).as_deref(), Some("t"));
        // Russian, Greek, Hebrew, Arabic without a Latin Cmd mapping: the key's position.
        assert_eq!(shortcut_key_of(Some("й"), &ch("й"), code(KeyCode::KeyQ), false).as_deref(), Some("q"));
        assert_eq!(shortcut_key_of(Some("ς"), &ch("ς"), code(KeyCode::KeyW), false).as_deref(), Some("w"));
        assert_eq!(shortcut_key_of(None, &ch("ש"), code(KeyCode::KeyA), false).as_deref(), Some("a"));
        assert_eq!(shortcut_key_of(Some("ة"), &ch("ة"), code(KeyCode::KeyT), false).as_deref(), Some("t"));
        assert_eq!(shortcut_key_of(None, &ch("х"), code(KeyCode::BracketLeft), false).as_deref(), Some("["));
        // Ctrl gives a control character: the unmodified key is used.
        assert_eq!(shortcut_key_of(Some("\u{14}"), &ch("t"), code(KeyCode::KeyT), false).as_deref(), Some("t"));
        // Option characters are not ASCII: the unmodified key is used.
        assert_eq!(shortcut_key_of(Some("†"), &ch("t"), code(KeyCode::KeyT), false).as_deref(), Some("t"));
        // Named keys are not character shortcuts.
        let enter = Key::Named(NamedKey::Enter);
        assert_eq!(shortcut_key_of(Some("\r"), &enter, code(KeyCode::Enter), false), None);
        assert_eq!(shortcut_key_of(None, &ch("ö"), code(KeyCode::Semicolon), false), None);
        // Without a Latin mapping the period is found by its place too.
        assert_eq!(shortcut_key_of(None, &ch("ץ"), code(KeyCode::Period), false).as_deref(), Some("."));
    }

    #[test]
    fn a_period_that_needs_shift_is_known() {
        let shifted = |without: &str, key| shifted_period(&ch(without), PhysicalKey::Code(key));
        // French, against US, Dvorak and Russian.
        assert!(shifted(";", KeyCode::Comma));
        assert!(!shifted(".", KeyCode::Period) && !shifted(".", KeyCode::KeyE) && !shifted("ю", KeyCode::Period));
    }

    #[test]
    fn an_ascii_symbol_of_option_is_told_from_a_letter() {
        // Croatian and Turkish.
        assert!(types_symbol(Some("|"), "w") && types_symbol(Some("^"), "r"));
        // US, Option as Alt, and a dead key.
        assert!(!types_symbol(Some("∑"), "w") && !types_symbol(Some("W"), "w") && !types_symbol(None, "w"));
    }

    /// What macOS gives for ⌥⌘ and a key, read with `UCKeyTranslate`: on
    /// some keys the symbol Option types is plain ASCII.
    #[test]
    fn option_shortcuts_are_the_key_not_the_symbol_it_types() {
        let key = |with_all: &str, without: &str, key| shortcut_key_of(Some(with_all), &ch(without), PhysicalKey::Code(key), true);
        // US: ⌥N and ⌥I are dead keys as ⌥U is, but only ⌥U is not ASCII.
        for (with_all, without, code) in [("~", "n", KeyCode::KeyN), ("^", "i", KeyCode::KeyI), ("¨", "u", KeyCode::KeyU), ("π", "p", KeyCode::KeyP)] {
            assert_eq!(key(with_all, without, code).as_deref(), Some(without));
        }
        // German, ABC Extended, Greek and Colemak.
        assert_eq!(key("@", "l", KeyCode::KeyL).as_deref(), Some("l"));
        assert_eq!(key(",", "p", KeyCode::KeyP).as_deref(), Some("p"));
        assert_eq!(key("~", "ν", KeyCode::KeyN).as_deref(), Some("n"));
        assert_eq!(key("~", "k", KeyCode::KeyN).as_deref(), Some("k"));
        // Dvorak with QWERTY under ⌘, and Russian: ⌘ still says which key.
        assert_eq!(key("n", "b", KeyCode::KeyN).as_deref(), Some("n"));
        assert_eq!(key(".", "v", KeyCode::Period).as_deref(), Some("."));
        assert_eq!(key("N", "т", KeyCode::KeyN).as_deref(), Some("N"));
        assert_eq!(key(".", "ю", KeyCode::Period).as_deref(), Some("."));
    }

    /// xterm normal tracking (1000) keeps the modifier bits on a release:
    /// Cb = 3 + shift(4) + meta(8) + ctrl(16).
    #[test]
    fn repro_legacy_release_keeps_modifiers() {
        let click = TermMode::MOUSE_REPORT_CLICK;
        assert_eq!(
            mouse_report(0, false, (2, 3), (0, 0), ModifiersState::CONTROL, click),
            Some(vec![0x1b, b'[', b'M', 32 + 3 + 16, 33 + 2, 33 + 3])
        );
    }

    #[test]
    fn sgr_pixel_reports_pixels() {
        let none = ModifiersState::empty();
        let pixels = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_PIXELS_MOUSE;
        assert_eq!(
            mouse_report(0, true, (2, 3), (157, 412), none, pixels),
            Some(b"\x1b[<0;158;413M".to_vec())
        );
        assert_eq!(
            mouse_report(2, false, (2, 3), (0, 0), ModifiersState::SHIFT, pixels),
            Some(b"\x1b[<6;1;1m".to_vec())
        );
        // With 1006 also set, pixels still win.
        assert_eq!(
            mouse_report(0, true, (2, 3), (157, 412), none, pixels | TermMode::SGR_MOUSE),
            Some(b"\x1b[<0;158;413M".to_vec())
        );
    }

    #[test]
    fn urxvt_reports_decimal_with_offset_button() {
        let none = ModifiersState::empty();
        let urxvt = TermMode::MOUSE_REPORT_CLICK | TermMode::URXVT_MOUSE;
        assert_eq!(
            mouse_report(0, true, (2, 3), (0, 0), none, urxvt),
            Some(b"\x1b[32;3;4M".to_vec())
        );
        // A release is button 3, with the modifier bits.
        assert_eq!(
            mouse_report(0, false, (299, 3), (0, 0), ModifiersState::CONTROL, urxvt),
            Some(b"\x1b[51;300;4M".to_vec())
        );
        // SGR wins over urxvt.
        assert_eq!(
            mouse_report(0, true, (2, 3), (0, 0), none, urxvt | TermMode::SGR_MOUSE),
            Some(b"\x1b[<0;3;4M".to_vec())
        );
    }

    #[test]
    fn utf8_reports_encode_large_coordinates() {
        let none = ModifiersState::empty();
        let utf8 = TermMode::MOUSE_REPORT_CLICK | TermMode::UTF8_MOUSE;
        // Small values are the legacy bytes.
        assert_eq!(
            mouse_report(0, true, (2, 3), (0, 0), none, utf8),
            Some(b"\x1b[M #$".to_vec())
        );
        // Column 100 is 132, past ASCII: a two-byte code point.
        let bytes = mouse_report(0, true, (99, 3), (0, 0), none, utf8).unwrap();
        assert_eq!(bytes, "\x1b[M \u{84}$".as_bytes());
        assert!(std::str::from_utf8(&bytes).is_ok());
        // Beyond 2047 there is no encoding.
        assert_eq!(mouse_report(0, true, (2015, 3), (0, 0), none, utf8), None);
        assert!(mouse_report(0, true, (2014, 3), (0, 0), none, utf8).is_some());
        // urxvt wins over UTF-8.
        assert_eq!(
            mouse_report(0, true, (2, 3), (0, 0), none, utf8 | TermMode::URXVT_MOUSE),
            Some(b"\x1b[32;3;4M".to_vec())
        );
    }

    #[test]
    fn option_tab_gets_the_esc_prefix() {
        assert_eq!(tab(false, false), "\t");
        assert_eq!(tab(false, true), "\x1b\t");
        assert_eq!(tab(true, false), "\x1b[Z");
        assert_eq!(tab(true, true), "\x1b[Z");
    }

    #[test]
    fn option_esc_gets_the_esc_prefix() {
        assert_eq!(escape(false), "\x1b");
        assert_eq!(escape(true), "\x1b\x1b");
    }

    #[test]
    fn ctrl_symbols_follow_xterm() {
        for (keys, byte) in [
            (&["@", " ", "2"][..], 0x00),
            (&["[", "3"], 0x1b),
            (&["\\", "4"], 0x1c),
            (&["]", "5"], 0x1d),
            (&["^", "6"], 0x1e),
            (&["_", "-", "/", "7"], 0x1f),
            (&["?", "8"], 0x7f),
        ] {
            for key in keys {
                assert_eq!(ctrl_symbol(key), Some(byte), "{key:?}");
            }
        }
        // Letters keep their usual bytes, and keys outside the table send
        // their text.
        for key in ["a", "A", "c", "1", "9", "0", "=", ";", "'", ",", "."] {
            assert_eq!(ctrl_symbol(key), None, "{key:?}");
        }
    }
}

/// The key press logic of NyX's winit patch (`vendor/winit`), built here so
/// its tests run with NyX's: a path dependency's own tests do not.
#[cfg(test)]
#[path = "../vendor/winit/src/platform_impl/macos/ime_press.rs"]
mod winit_ime_press;
