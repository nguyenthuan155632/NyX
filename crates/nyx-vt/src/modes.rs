//! Terminal mode bits.

/// Modes that change how input is encoded or output is interpreted.
///
/// A plain `u32` newtype with bitflag-style helpers; constants are named
/// after what they do. The DEC/ANSI mode number is noted on each.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(transparent)]
pub struct TermMode(pub u32);

impl TermMode {
    /// DECTCEM (?25): the cursor is visible.
    pub const SHOW_CURSOR: TermMode = TermMode(1 << 0);
    /// DECCKM (?1): cursor keys send application sequences (`ESC O A`).
    pub const APP_CURSOR: TermMode = TermMode(1 << 1);
    /// DECKPAM / DECKPNM: keypad sends application sequences.
    pub const APP_KEYPAD: TermMode = TermMode(1 << 2);
    /// ?1000: report button presses and releases.
    pub const MOUSE_REPORT_CLICK: TermMode = TermMode(1 << 3);
    /// ?2004: bracketed paste.
    pub const BRACKETED_PASTE: TermMode = TermMode(1 << 4);
    /// ?1006: SGR mouse encoding.
    pub const SGR_MOUSE: TermMode = TermMode(1 << 5);
    /// ?1003: report all motion.
    pub const MOUSE_MOTION: TermMode = TermMode(1 << 6);
    /// DECAWM (?7): autowrap.
    pub const LINE_WRAP: TermMode = TermMode(1 << 7);
    /// LNM (20): LF also returns the carriage.
    pub const LINE_FEED_NEW_LINE: TermMode = TermMode(1 << 8);
    /// DECOM (?6): cursor addressing relative to the scroll region.
    pub const ORIGIN: TermMode = TermMode(1 << 9);
    /// IRM (4): insert mode.
    pub const INSERT: TermMode = TermMode(1 << 10);
    /// ?1004: focus in/out reports.
    pub const FOCUS_IN_OUT: TermMode = TermMode(1 << 11);
    /// ?47 / ?1047 / ?1049: the alternate screen is active.
    pub const ALT_SCREEN: TermMode = TermMode(1 << 12);
    /// ?1002: report motion while a button is held.
    pub const MOUSE_DRAG: TermMode = TermMode(1 << 13);
    /// ?1005: UTF-8 mouse encoding.
    pub const UTF8_MOUSE: TermMode = TermMode(1 << 14);
    /// ?1007: wheel sends arrow keys on the alternate screen.
    pub const ALTERNATE_SCROLL: TermMode = TermMode(1 << 15);
    /// ?1015: urxvt mouse encoding.
    pub const URXVT_MOUSE: TermMode = TermMode(1 << 16);
    /// ?1016: SGR mouse encoding with pixel coordinates.
    pub const SGR_PIXELS_MOUSE: TermMode = TermMode(1 << 17);
    /// ?9: X10 mouse (press only).
    pub const MOUSE_X10: TermMode = TermMode(1 << 18);
    /// ?2026: synchronized output is in progress.
    pub const SYNC_UPDATE: TermMode = TermMode(1 << 19);
    /// ?2048: in-band resize notifications.
    pub const IN_BAND_RESIZE: TermMode = TermMode(1 << 20);
    /// DECSCNM (?5): reverse video for the whole screen.
    pub const REVERSE_VIDEO: TermMode = TermMode(1 << 21);
    /// ?5522, NyX private: an editor that wants NyX's ⌘ keys runs here.
    /// While set, the host sends ⌘S, ⌘Z, ⌘C, ⌘/⌥ arrows and the like to
    /// the program as kitty-style key sequences instead of running its own
    /// actions. The number was picked to collide with no known private mode.
    /// Leaving the alternate screen, DECSTR and OSC 133 A, C and D clear it
    /// too.
    pub const EDITOR: TermMode = TermMode(1 << 22);
    /// ?1036/1039 style: Alt sends ESC (state only, for the host's encoder).
    pub const ALT_SENDS_ESC: TermMode = TermMode(1 << 23);

    /// Any mouse reporting mode.
    pub const MOUSE_MODE: TermMode = TermMode(
        Self::MOUSE_REPORT_CLICK.0 | Self::MOUSE_MOTION.0 | Self::MOUSE_DRAG.0 | Self::MOUSE_X10.0,
    );
    /// Any mouse encoding mode.
    pub const MOUSE_ENCODING: TermMode = TermMode(
        Self::SGR_MOUSE.0 | Self::UTF8_MOUSE.0 | Self::URXVT_MOUSE.0 | Self::SGR_PIXELS_MOUSE.0,
    );

    #[inline]
    pub const fn contains(self, other: TermMode) -> bool {
        self.0 & other.0 == other.0
    }

    #[inline]
    pub const fn intersects(self, other: TermMode) -> bool {
        self.0 & other.0 != 0
    }

    #[inline]
    pub fn insert(&mut self, other: TermMode) {
        self.0 |= other.0;
    }

    #[inline]
    pub fn remove(&mut self, other: TermMode) {
        self.0 &= !other.0;
    }

    #[inline]
    pub fn set(&mut self, other: TermMode, on: bool) {
        if on {
            self.insert(other)
        } else {
            self.remove(other)
        }
    }
}

impl std::ops::BitOr for TermMode {
    type Output = TermMode;
    fn bitor(self, rhs: TermMode) -> TermMode {
        TermMode(self.0 | rhs.0)
    }
}

impl std::fmt::Debug for TermMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TermMode({:#x})", self.0)
    }
}

/// Kitty keyboard protocol progressive-enhancement flags.
pub mod kitty {
    pub const ALL: u8 = 31;
}
