//! The keys held to talk to NyX from any app, as the config names them and
//! as macOS takes them.

use std::fmt;

use serde::de::{Deserializer, Error, Visitor};

/// A key with its modifiers, such as `ctrl+alt+space`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo {
    /// The virtual key code: a place on the keyboard, not a letter.
    pub code: u32,
    /// As Carbon has them.
    pub modifiers: u32,
}

/// A modifier: its names, its sign, its bit for Carbon, and its bit in
/// `NSEvent.modifierFlags`. In the order macOS shows them.
type Modifier = (&'static [&'static str], char, u32, usize);
const MODIFIERS: [Modifier; 4] = [
    (&["ctrl", "control"], '⌃', 1 << 12, 1 << 18),
    (&["alt", "opt", "option"], '⌥', 1 << 11, 1 << 19),
    (&["shift"], '⇧', SHIFT, 1 << 17),
    (&["cmd", "command", "super"], '⌘', 1 << 8, 1 << 20),
];
const SHIFT: u32 = 1 << 9;

/// The keys by name; of two names for one, the first is shown. The letters
/// and signs are those of a US keyboard.
const KEYS: [(&str, u32); 74] = [
    ("space", 49), ("return", 36), ("enter", 36), ("tab", 48), ("escape", 53), ("esc", 53),
    ("a", 0), ("b", 11), ("c", 8), ("d", 2), ("e", 14), ("f", 3), ("g", 5), ("h", 4), ("i", 34),
    ("j", 38), ("k", 40), ("l", 37), ("m", 46), ("n", 45), ("o", 31), ("p", 35), ("q", 12),
    ("r", 15), ("s", 1), ("t", 17), ("u", 32), ("v", 9), ("w", 13), ("x", 7), ("y", 16), ("z", 6),
    ("0", 29), ("1", 18), ("2", 19), ("3", 20), ("4", 21), ("5", 23), ("6", 22), ("7", 26), ("8", 28), ("9", 25),
    ("`", 50), ("-", 27), ("=", 24), ("[", 33), ("]", 30), ("\\", 42), (";", 41), ("'", 39), (",", 43), (".", 47), ("/", 44),
    ("section", 10),
    ("f1", 122), ("f2", 120), ("f3", 99), ("f4", 118), ("f5", 96), ("f6", 97), ("f7", 98), ("f8", 100), ("f9", 101), ("f10", 109),
    ("f11", 103), ("f12", 111), ("f13", 105), ("f14", 107), ("f15", 113), ("f16", 106), ("f17", 64), ("f18", 79), ("f19", 80), ("f20", 90),
];

impl Combo {
    /// ⌃⌥V. Not ⌃⌥Space: macOS has that for the next input source.
    pub const DEFAULT: Combo = Combo { code: 9, modifiers: 1 << 12 | 1 << 11 };

    /// Reads `ctrl+alt+space`: modifiers and one key, in any order and case.
    pub fn parse(text: &str) -> Result<Combo, String> {
        let (mut code, mut modifiers) = (None, 0);
        for part in text.split('+') {
            let name = part.trim().to_ascii_lowercase();
            if let Some((_, _, bit, _)) = MODIFIERS.iter().find(|(names, ..)| names.contains(&name.as_str())) {
                modifiers |= bit;
            } else if let Some(&(_, key)) = KEYS.iter().find(|(key, _)| *key == name) {
                if code.replace((key, name)).is_some() {
                    return Err(format!("{text:?} has more than one key"));
                }
            } else {
                return Err(format!("{text:?}: no key is called {name:?}; write it like \"ctrl+alt+space\""));
            }
        }
        let Some((code, name)) = code else {
            return Err(format!("{text:?} has no key besides modifiers"));
        };
        // Nothing else could be typed with that key, in any app.
        let f_key = name.len() > 1 && name.starts_with('f');
        if modifiers & !SHIFT == 0 && !f_key {
            return Err(format!("{text:?} needs ctrl, alt or cmd, or an F-key"));
        }
        Ok(Combo { code, modifiers })
    }

    /// Its modifiers in `NSEvent.modifierFlags`; 0 when it has none.
    pub fn flags(self) -> usize {
        MODIFIERS.iter().filter(|(_, _, bit, _)| self.modifiers & bit != 0).map(|m| m.3).sum()
    }
}

/// As macOS shows a shortcut: `⌃⌥Space`.
impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (_, sign, bit, _) in MODIFIERS {
            if self.modifiers & bit != 0 {
                write!(f, "{sign}")?;
            }
        }
        let name = KEYS.iter().find(|(_, code)| *code == self.code).map_or("?", |(name, _)| name);
        let (first, rest) = name.split_at(1);
        write!(f, "{}{rest}", first.to_ascii_uppercase())
    }
}

/// Reads the setting: keys, or `""` or `false` for none.
pub fn setting<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Combo>, D::Error> {
    struct Setting;
    impl Visitor<'_> for Setting {
        type Value = Option<Combo>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("keys such as \"ctrl+alt+space\", or \"\" for none")
        }

        fn visit_bool<E: Error>(self, on: bool) -> Result<Option<Combo>, E> {
            Ok(on.then_some(Combo::DEFAULT))
        }

        fn visit_str<E: Error>(self, text: &str) -> Result<Option<Combo>, E> {
            if text.trim().is_empty() { Ok(None) } else { Combo::parse(text).map(Some).map_err(E::custom) }
        }
    }
    from.deserialize_any(Setting)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_as_they_are_written() {
        assert_eq!(Combo::parse("ctrl+alt+v"), Ok(Combo::DEFAULT));
        assert_eq!(Combo::parse("ctrl+alt+space"), Ok(Combo { code: 49, modifiers: 1 << 12 | 1 << 11 }));
        assert_eq!(Combo::parse(" Option + CONTROL+V "), Ok(Combo::DEFAULT));
        assert_eq!(Combo::parse("cmd+shift+j"), Ok(Combo { code: 38, modifiers: 0x300 }));
        assert_eq!(Combo::parse("f13"), Ok(Combo { code: 105, modifiers: 0 }));
        for (wrong, why) in [
            ("ctrl+alt", "no key besides"),
            ("ctrl+a+b", "more than one key"),
            ("ctrl+spacebar", "no key is called \"spacebar\""),
            ("ctrl++a", "no key is called \"\""),
            ("space", "needs ctrl"),
            ("shift+a", "needs ctrl"),
            ("f", "needs ctrl"),
        ] {
            let err = Combo::parse(wrong).unwrap_err();
            assert!(err.contains(why), "{wrong}: {err}");
        }
    }

    #[test]
    fn keys_are_shown_as_macos_does() {
        assert_eq!(Combo::DEFAULT.to_string(), "⌃⌥V");
        assert_eq!(Combo::parse("cmd+shift+esc").unwrap().to_string(), "⇧⌘Escape");
        assert_eq!(Combo::parse("f13").unwrap().to_string(), "F13");
        // Each name is a key of its own but for the second names.
        for (name, code) in KEYS {
            let combo = Combo::parse(&format!("ctrl+{name}")).unwrap();
            assert_eq!(combo.code, code);
            assert!(!combo.to_string().contains('?'), "{name}");
        }
        let mut codes: Vec<u32> = KEYS.iter().map(|(_, code)| *code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), KEYS.len() - 2, "enter and esc");
    }

    #[test]
    fn appkit_has_other_bits_for_the_modifiers() {
        assert_eq!(Combo::DEFAULT.flags(), 1 << 18 | 1 << 19);
        assert_eq!(Combo::parse("shift+cmd+a").unwrap().flags(), 1 << 17 | 1 << 20);
        assert_eq!(Combo::parse("f13").unwrap().flags(), 0);
    }
}
