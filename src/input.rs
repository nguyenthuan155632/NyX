//! Keyboard and mouse encoding (legacy xterm sequences).

use nyx_vt::TermMode;
use winit::event::KeyEvent;
use winit::keyboard::{Key, ModifiersState, NamedKey};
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
    let code = button
        + 4 * mods.shift_key() as u8
        + 8 * mods.alt_key() as u8
        + 16 * mods.control_key() as u8;
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if pressed { 'M' } else { 'm' };
        return Some(format!("\x1b[<{code};{};{}{end}", col + 1, row + 1).into_bytes());
    }
    // Legacy encoding cannot address cells past 223.
    if col >= 223 || row >= 223 {
        return None;
    }
    let code = if pressed { code } else { 3 };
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
        assert_eq!(
            mouse_report(0, false, 2, 3, shift, click),
            Some(b"\x1b[M##$".to_vec())
        );
        let sgr = click | TermMode::SGR_MOUSE;
        assert_eq!(
            mouse_report(0, false, 2, 3, ModifiersState::empty(), sgr),
            Some(b"\x1b[<0;3;4m".to_vec())
        );
    }
}
