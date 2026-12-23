//! A key of the Mac as a page knows it.

use super::tab::{KeyPress, Mods};

/// The place of the key with AppKit's `code` on the keyboard, as a page names
/// it, and its old number on a keyboard with English letters.
fn place(code: u16) -> Option<(&'static str, u32)> {
    Some(match code {
        0 => ("KeyA", 65),
        1 => ("KeyS", 83),
        2 => ("KeyD", 68),
        3 => ("KeyF", 70),
        4 => ("KeyH", 72),
        5 => ("KeyG", 71),
        6 => ("KeyZ", 90),
        7 => ("KeyX", 88),
        8 => ("KeyC", 67),
        9 => ("KeyV", 86),
        10 => ("IntlBackslash", 192),
        11 => ("KeyB", 66),
        12 => ("KeyQ", 81),
        13 => ("KeyW", 87),
        14 => ("KeyE", 69),
        15 => ("KeyR", 82),
        16 => ("KeyY", 89),
        17 => ("KeyT", 84),
        18 => ("Digit1", 49),
        19 => ("Digit2", 50),
        20 => ("Digit3", 51),
        21 => ("Digit4", 52),
        22 => ("Digit6", 54),
        23 => ("Digit5", 53),
        24 => ("Equal", 187),
        25 => ("Digit9", 57),
        26 => ("Digit7", 55),
        27 => ("Minus", 189),
        28 => ("Digit8", 56),
        29 => ("Digit0", 48),
        30 => ("BracketRight", 221),
        31 => ("KeyO", 79),
        32 => ("KeyU", 85),
        33 => ("BracketLeft", 219),
        34 => ("KeyI", 73),
        35 => ("KeyP", 80),
        36 => ("Enter", 13),
        37 => ("KeyL", 76),
        38 => ("KeyJ", 74),
        39 => ("Quote", 222),
        40 => ("KeyK", 75),
        41 => ("Semicolon", 186),
        42 => ("Backslash", 220),
        43 => ("Comma", 188),
        44 => ("Slash", 191),
        45 => ("KeyN", 78),
        46 => ("KeyM", 77),
        47 => ("Period", 190),
        48 => ("Tab", 9),
        49 => ("Space", 32),
        50 => ("Backquote", 192),
        51 => ("Backspace", 8),
        53 => ("Escape", 27),
        54 => ("MetaRight", 93),
        55 => ("MetaLeft", 91),
        56 => ("ShiftLeft", 16),
        57 => ("CapsLock", 20),
        58 => ("AltLeft", 18),
        59 => ("ControlLeft", 17),
        60 => ("ShiftRight", 16),
        61 => ("AltRight", 18),
        62 => ("ControlRight", 17),
        65 => ("NumpadDecimal", 110),
        67 => ("NumpadMultiply", 106),
        69 => ("NumpadAdd", 107),
        71 => ("NumLock", 12),
        75 => ("NumpadDivide", 111),
        76 => ("NumpadEnter", 13),
        78 => ("NumpadSubtract", 109),
        81 => ("NumpadEqual", 187),
        82 => ("Numpad0", 96),
        83 => ("Numpad1", 97),
        84 => ("Numpad2", 98),
        85 => ("Numpad3", 99),
        86 => ("Numpad4", 100),
        87 => ("Numpad5", 101),
        88 => ("Numpad6", 102),
        89 => ("Numpad7", 103),
        91 => ("Numpad8", 104),
        92 => ("Numpad9", 105),
        96 => ("F5", 116),
        97 => ("F6", 117),
        98 => ("F7", 118),
        99 => ("F3", 114),
        100 => ("F8", 119),
        101 => ("F9", 120),
        103 => ("F11", 122),
        109 => ("F10", 121),
        111 => ("F12", 123),
        115 => ("Home", 36),
        116 => ("PageUp", 33),
        117 => ("Delete", 46),
        118 => ("F4", 115),
        119 => ("End", 35),
        120 => ("F2", 113),
        121 => ("PageDown", 34),
        122 => ("F1", 112),
        123 => ("ArrowLeft", 37),
        124 => ("ArrowRight", 39),
        125 => ("ArrowDown", 40),
        126 => ("ArrowUp", 38),
        _ => return None,
    })
}

/// The modifier of the key with this `code`, and whether `mods` has it.
pub fn modifier(code: u16, mods: Mods) -> Option<bool> {
    Some(match code {
        54 | 55 => mods.cmd,
        56 | 60 => mods.shift,
        58 | 61 => mods.option,
        59 | 62 => mods.ctrl,
        _ => return None,
    })
}

/// The key with AppKit's `code` that has the characters `chars`. What it types
/// is left out: only an input method knows.
pub fn key(code: u16, chars: &str, mods: Mods, repeat: bool) -> KeyPress {
    let (name, mut number) = place(code).unwrap_or(("", 0));
    let typed = chars.chars().next().filter(|c| !c.is_control() && !('\u{f700}'..='\u{f8ff}').contains(c));
    let key = match (name, typed) {
        ("MetaLeft" | "MetaRight", _) => "Meta".to_string(),
        ("ShiftLeft" | "ShiftRight", _) => "Shift".into(),
        ("AltLeft" | "AltRight", _) => "Alt".into(),
        ("ControlLeft" | "ControlRight", _) => "Control".into(),
        ("NumpadEnter", _) => "Enter".into(),
        ("NumLock", _) => "Clear".into(),
        (_, Some(_)) => chars.to_string(),
        ("", None) => "Unidentified".into(),
        (name, None) => name.to_string(),
    };
    // On another layout a letter is where another one is in English.
    if let Some(letter) = typed.filter(|c| c.is_ascii_alphabetic() && !name.starts_with("Numpad")) {
        number = u32::from(letter.to_ascii_uppercase());
    }
    let keypad = name.starts_with("Numpad") || name == "NumLock";
    KeyPress { key, code: name, number, mods, repeat, keypad, ..KeyPress::default() }
}

/// What Chrome calls the editing command AppKit names `selector`; `None` for
/// what the key itself does in a page.
pub fn command(selector: &str) -> Option<String> {
    let name = selector.trim_end_matches(':');
    match name {
        "noop" | "insertNewline" | "insertTab" | "insertBacktab" | "cancelOperation" | "insertLineBreak" | "" => None,
        // Of a page, not of a text in it: those keys move it by themselves.
        "scrollPageUp" | "scrollPageDown" | "scrollToBeginningOfDocument" | "scrollToEndOfDocument" => None,
        name => Some(name.to_string()),
    }
}

/// A key an agent presses, by the name it has in `browsing`, with what it does
/// in a text on a Mac.
pub fn named(name: &str) -> Option<KeyPress> {
    let (code, text, command) = match name {
        "Return" => (36, "\r", ""),
        "Escape" => (53, "", ""),
        "Space" => (49, " ", ""),
        "Backspace" => (51, "", "deleteBackward"),
        "Delete" => (117, "", "deleteForward"),
        "Up" => (126, "", "moveUp"),
        "Down" => (125, "", "moveDown"),
        "Left" => (123, "", "moveLeft"),
        "Right" => (124, "", "moveRight"),
        _ => return None,
    };
    let commands = if command.is_empty() { vec![] } else { vec![command.to_string()] };
    Some(KeyPress { text: text.into(), commands, ..key(code, text, Mods::default(), false) })
}

/// The key a text ends with, for a page that listens to keys. The text itself
/// comes apart from it.
pub fn typed(key: String, code: &str, number: u32) -> KeyPress {
    let code = (0..=126).filter_map(place).map(|(name, _)| name).find(|name| *name == code).unwrap_or_default();
    KeyPress { key, code, number, ..KeyPress::default() }
}

/// Ends a line in an editor, and is none of the keys a page knows.
pub fn line() -> KeyPress {
    KeyPress { key: "Unidentified".into(), commands: vec!["insertNewline".into()], ..KeyPress::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agents_keys_are_those_of_a_mac() {
        let of = |name| named(name).map(|k| (k.key, k.code, k.text, k.commands.join(" ")));
        let is = |key: &str, code, text: &str, command: &str| Some((key.into(), code, text.into(), command.into()));
        assert_eq!(of("Return"), is("Enter", "Enter", "\r", ""));
        assert_eq!(of("Backspace"), is("Backspace", "Backspace", "", "deleteBackward"));
        assert_eq!(of("Space"), is(" ", "Space", " ", ""));
        assert_eq!((of("Tab"), of("PageDown"), of("q")), (None, None, None));
        // The key after a text puts nothing in by itself, and a code that is
        // none is left out.
        let key = typed("a".into(), "KeyA", 65);
        assert_eq!((&*key.key, key.code, &*key.text), ("a", "KeyA", ""));
        assert_eq!(typed("é".into(), "Nothing", 0).code, "");
        assert_eq!(line().commands, ["insertNewline"]);
        assert_ne!(line().key, "Enter");
    }

    #[test]
    fn a_page_gets_the_names_it_knows() {
        let of = |code, chars| {
            let k = key(code, chars, Mods::default(), false);
            (k.key, k.code, k.number, k.keypad)
        };
        assert_eq!(of(0, "a"), ("a".into(), "KeyA", 65, false));
        // On a French keyboard the same key is a Q.
        assert_eq!(of(0, "q"), ("q".into(), "KeyA", 81, false));
        assert_eq!(of(36, "\r"), ("Enter".into(), "Enter", 13, false));
        assert_eq!(of(76, "\u{3}"), ("Enter".into(), "NumpadEnter", 13, true));
        assert_eq!(of(51, "\u{7f}"), ("Backspace".into(), "Backspace", 8, false));
        assert_eq!(of(123, "\u{f702}"), ("ArrowLeft".into(), "ArrowLeft", 37, false));
        assert_eq!(of(49, " "), (" ".into(), "Space", 32, false));
        assert_eq!(of(83, "1"), ("1".into(), "Numpad1", 97, true));
        assert_eq!(of(56, ""), ("Shift".into(), "ShiftLeft", 16, false));
        assert_eq!(of(200, ""), ("Unidentified".into(), "", 0, false));
    }

    #[test]
    fn editing_goes_by_chromes_names() {
        assert_eq!(command("moveWordLeft:").as_deref(), Some("moveWordLeft"));
        assert_eq!(command("deleteBackward:").as_deref(), Some("deleteBackward"));
        assert_eq!((command("insertNewline:"), command("noop:")), (None, None));
    }
}
