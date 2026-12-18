//! Character sets designated into G0–G3 (SCS) and shifted into GL.

/// A 94-character set that can be designated with `ESC ( F` and friends.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Charset {
    #[default]
    Ascii,
    /// DEC Special Graphics (`0`): line drawing.
    DecSpecialGraphics,
    /// United Kingdom (`A`): `#` is the pound sign.
    Uk,
}

impl Charset {
    /// Map a printable ASCII character through the set.
    #[inline]
    pub fn map(self, c: char) -> char {
        match self {
            Charset::Ascii => c,
            Charset::Uk => {
                if c == '#' {
                    '£'
                } else {
                    c
                }
            }
            Charset::DecSpecialGraphics => match c {
                '_' => ' ',
                '`' => '◆',
                'a' => '▒',
                'b' => '␉',
                'c' => '␌',
                'd' => '␍',
                'e' => '␊',
                'f' => '°',
                'g' => '±',
                'h' => '␤',
                'i' => '␋',
                'j' => '┘',
                'k' => '┐',
                'l' => '┌',
                'm' => '└',
                'n' => '┼',
                'o' => '⎺',
                'p' => '⎻',
                'q' => '─',
                'r' => '⎼',
                's' => '⎽',
                't' => '├',
                'u' => '┤',
                'v' => '┴',
                'w' => '┬',
                'x' => '│',
                'y' => '≤',
                'z' => '≥',
                '{' => 'π',
                '|' => '≠',
                '}' => '£',
                '~' => '·',
                _ => c,
            },
        }
    }

    /// From the final byte of an SCS sequence for a 94-character set.
    pub fn from_final(b: u8) -> Option<Charset> {
        match b {
            b'B' => Some(Charset::Ascii),
            b'0' => Some(Charset::DecSpecialGraphics),
            b'A' => Some(Charset::Uk),
            _ => None,
        }
    }
}

/// G0–G3 plus the shift state.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Charsets {
    pub g: [Charset; 4],
    /// Which of G0–G3 is invoked into GL (SI, SO, LS2, LS3).
    pub gl: u8,
    /// A single shift (SS2/SS3) pending for the next character.
    pub single: Option<u8>,
}

impl Charsets {
    /// True when printing needs no translation at all.
    #[inline]
    pub fn is_plain(&self) -> bool {
        self.single.is_none() && self.g[self.gl as usize & 3] == Charset::Ascii
    }

    /// Translate one character, consuming a pending single shift.
    #[inline]
    pub fn map(&mut self, c: char) -> char {
        let set = match self.single.take() {
            Some(g) => self.g[g as usize & 3],
            None => self.g[self.gl as usize & 3],
        };
        if (c as u32) < 0x80 { set.map(c) } else { c }
    }
}
