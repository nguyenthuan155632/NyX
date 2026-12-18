//! The grid cell and its rarely used side data.

use std::sync::Arc;

use crate::color::Color;

/// Cell attribute bits.
///
/// A plain `u16` newtype so the cell stays `repr(C)` and GPU friendly.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(transparent)]
pub struct Flags(pub u16);

impl Flags {
    pub const EMPTY: Flags = Flags(0);
    pub const BOLD: Flags = Flags(1 << 0);
    pub const DIM: Flags = Flags(1 << 1);
    pub const ITALIC: Flags = Flags(1 << 2);
    /// Three bits holding the [`UnderlineStyle`]; see [`Flags::underline`].
    pub const UNDERLINE_MASK: Flags = Flags(0b111 << 3);
    pub const BLINK: Flags = Flags(1 << 6);
    pub const INVERSE: Flags = Flags(1 << 7);
    pub const HIDDEN: Flags = Flags(1 << 8);
    pub const STRIKE: Flags = Flags(1 << 9);
    /// First cell of a double-width character.
    pub const WIDE: Flags = Flags(1 << 10);
    /// Second cell of a double-width character; holds no text of its own.
    pub const WIDE_SPACER: Flags = Flags(1 << 11);
    /// Last column of a row left empty because the double-width character
    /// that followed did not fit and was wrapped to the next row.
    pub const LEADING_SPACER: Flags = Flags(1 << 12);
    pub const OVERLINE: Flags = Flags(1 << 13);

    /// Bits that SGR controls (everything except the layout bits).
    pub const SGR_MASK: Flags = Flags(
        Self::BOLD.0
            | Self::DIM.0
            | Self::ITALIC.0
            | Self::UNDERLINE_MASK.0
            | Self::BLINK.0
            | Self::INVERSE.0
            | Self::HIDDEN.0
            | Self::STRIKE.0
            | Self::OVERLINE.0,
    );
    /// Bits describing how a cell takes part in a wide character.
    pub const WIDE_MASK: Flags = Flags(Self::WIDE.0 | Self::WIDE_SPACER.0 | Self::LEADING_SPACER.0);

    #[inline]
    pub const fn contains(self, other: Flags) -> bool {
        self.0 & other.0 == other.0
    }

    #[inline]
    pub const fn intersects(self, other: Flags) -> bool {
        self.0 & other.0 != 0
    }

    #[inline]
    pub fn insert(&mut self, other: Flags) {
        self.0 |= other.0;
    }

    #[inline]
    pub fn remove(&mut self, other: Flags) {
        self.0 &= !other.0;
    }

    #[inline]
    pub fn set(&mut self, other: Flags, on: bool) {
        if on {
            self.insert(other)
        } else {
            self.remove(other)
        }
    }

    #[inline]
    pub const fn underline(self) -> UnderlineStyle {
        UnderlineStyle::from_bits((self.0 >> 3) & 0b111)
    }

    #[inline]
    pub fn set_underline(&mut self, style: UnderlineStyle) {
        self.0 = (self.0 & !Self::UNDERLINE_MASK.0) | ((style as u16) << 3);
    }
}

impl std::ops::BitOr for Flags {
    type Output = Flags;
    fn bitor(self, rhs: Flags) -> Flags {
        Flags(self.0 | rhs.0)
    }
}

impl std::ops::BitAnd for Flags {
    type Output = Flags;
    fn bitand(self, rhs: Flags) -> Flags {
        Flags(self.0 & rhs.0)
    }
}

impl std::fmt::Debug for Flags {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const NAMES: [(Flags, &str); 12] = [
            (Flags::BOLD, "BOLD"),
            (Flags::DIM, "DIM"),
            (Flags::ITALIC, "ITALIC"),
            (Flags::BLINK, "BLINK"),
            (Flags::INVERSE, "INVERSE"),
            (Flags::HIDDEN, "HIDDEN"),
            (Flags::STRIKE, "STRIKE"),
            (Flags::WIDE, "WIDE"),
            (Flags::WIDE_SPACER, "WIDE_SPACER"),
            (Flags::LEADING_SPACER, "LEADING_SPACER"),
            (Flags::OVERLINE, "OVERLINE"),
            (Flags::EMPTY, ""),
        ];
        let mut parts: Vec<String> = NAMES
            .iter()
            .filter(|(fl, _)| fl.0 != 0 && self.contains(*fl))
            .map(|(_, n)| n.to_string())
            .collect();
        if self.underline() != UnderlineStyle::None {
            parts.push(format!("{:?}", self.underline()));
        }
        write!(f, "Flags({})", parts.join("|"))
    }
}

/// Underline styles of SGR 4 and its `4:n` sub-parameters.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
pub enum UnderlineStyle {
    None = 0,
    Single = 1,
    Double = 2,
    Curly = 3,
    Dotted = 4,
    Dashed = 5,
}

impl UnderlineStyle {
    const fn from_bits(v: u16) -> Self {
        match v {
            1 => Self::Single,
            2 => Self::Double,
            3 => Self::Curly,
            4 => Self::Dotted,
            5 => Self::Dashed,
            _ => Self::None,
        }
    }
}

/// One grid cell: 16 bytes, `repr(C)`, safe to copy into a GPU buffer.
///
/// | offset | field   | meaning                                       |
/// |--------|---------|-----------------------------------------------|
/// | 0      | `ch`    | Unicode scalar value (space when blank)        |
/// | 4      | `fg`    | packed [`Color`]                               |
/// | 8      | `bg`    | packed [`Color`]                               |
/// | 12     | `flags` | [`Flags`]                                      |
/// | 14     | `extra` | 0, or 1 + index into the row's side storage    |
///
/// Combining marks, hyperlinks and underline colours live in the row's side
/// storage ([`CellExtra`]) so the common cell stays small.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct Cell {
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    pub flags: Flags,
    pub(crate) extra: u16,
}

const _: () = assert!(std::mem::size_of::<Cell>() == 16);
const _: () = assert!(std::mem::align_of::<Cell>() == 4);

impl Default for Cell {
    fn default() -> Self {
        Cell::BLANK
    }
}

impl Cell {
    /// A space with default colours and no attributes.
    pub const BLANK: Cell = Cell {
        ch: ' ',
        fg: Color::DEFAULT,
        bg: Color::DEFAULT,
        flags: Flags::EMPTY,
        extra: 0,
    };

    /// A blank cell with the given background (erase operations use the
    /// current background colour, as xterm does).
    #[inline]
    pub const fn blank_with_bg(bg: Color) -> Cell {
        Cell {
            ch: ' ',
            fg: Color::DEFAULT,
            bg,
            flags: Flags::EMPTY,
            extra: 0,
        }
    }

    /// True if the cell has side data (combining marks, a hyperlink or an
    /// underline colour). Look it up with [`crate::RowRef::extra`].
    #[inline]
    pub const fn has_extra(&self) -> bool {
        self.extra != 0
    }

    /// Index into the row's side storage; only meaningful with `has_extra`.
    #[inline]
    pub const fn extra_index(&self) -> u16 {
        self.extra
    }

    /// Is this cell indistinguishable from an erased cell with this bg?
    #[inline]
    pub fn is_blank_with(&self, bg: Color) -> bool {
        self.ch == ' ' && self.bg == bg && self.flags.0 == 0 && self.extra == 0
    }
}

/// An OSC 8 hyperlink.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct Hyperlink {
    /// The `id=` parameter, if the program gave one.
    pub id: Option<String>,
    pub uri: String,
}

/// Rare per-cell data, stored next to the row.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct CellExtra {
    /// Zero-width characters (combining marks, ZWJ, variation selectors)
    /// that follow the base character.
    pub zerowidth: Vec<char>,
    pub hyperlink: Option<Arc<Hyperlink>>,
    /// SGR 58 underline colour; `None` means "same as the foreground".
    pub underline_color: Option<Color>,
}

impl CellExtra {
    pub fn is_empty(&self) -> bool {
        self.zerowidth.is_empty() && self.hyperlink.is_none() && self.underline_color.is_none()
    }
}
