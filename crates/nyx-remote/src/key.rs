//! The keys of a phone's keyboard that are not text.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A key, pressed by itself or with Ctrl, Alt or Shift. As JSON it is its name,
/// such as `"PageUp"` or `"F5"`, or for a character that character. `"Space"` is read
/// as the character that it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum TermKey {
    Enter,
    Tab,
    Esc,
    Backspace,
    Delete,
    Insert,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    /// F1 to F12.
    Function(u8),
    /// One character, as it is typed without Ctrl or Alt.
    Character(char),
}

const NAMED: [(TermKey, &str); 14] = [
    (TermKey::Enter, "Enter"),
    (TermKey::Tab, "Tab"),
    (TermKey::Esc, "Esc"),
    (TermKey::Backspace, "Backspace"),
    (TermKey::Delete, "Delete"),
    (TermKey::Insert, "Insert"),
    (TermKey::Up, "Up"),
    (TermKey::Down, "Down"),
    (TermKey::Left, "Left"),
    (TermKey::Right, "Right"),
    (TermKey::Home, "Home"),
    (TermKey::End, "End"),
    (TermKey::PageUp, "PageUp"),
    (TermKey::PageDown, "PageDown"),
];

impl fmt::Display for TermKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TermKey::Function(number) => write!(f, "F{number}"),
            TermKey::Character(character) => write!(f, "{character}"),
            named => f.write_str(NAMED.iter().find(|(key, _)| key == named).map_or("", |(_, name)| name)),
        }
    }
}

impl From<TermKey> for String {
    fn from(key: TermKey) -> String {
        key.to_string()
    }
}

impl TryFrom<String> for TermKey {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        name.parse()
    }
}

impl std::str::FromStr for TermKey {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        let mut characters = name.chars();
        if let (Some(one), None) = (characters.next(), characters.next()) {
            return if one.is_control() { Err("a control character is no key".into()) } else { Ok(TermKey::Character(one)) };
        }
        if let Some((key, _)) = NAMED.iter().find(|(_, known)| *known == name) {
            return Ok(*key);
        }
        if name == "Space" {
            return Ok(TermKey::Character(' '));
        }
        let function = (1..=12).map(TermKey::Function).find(|key| key.to_string() == name);
        function.ok_or_else(|| "there is no key with this name".into())
    }
}
