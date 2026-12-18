//! Events the terminal reports to its host.

/// Which clipboard an OSC 52 sequence names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClipboardKind {
    /// `c`: the system clipboard.
    Clipboard,
    /// `p`: the primary selection.
    Primary,
    /// `s`, `0`–`7` and anything else xterm accepts: the host decides.
    Other(u8),
}

impl ClipboardKind {
    pub(crate) fn from_byte(b: u8) -> ClipboardKind {
        match b {
            b'c' => ClipboardKind::Clipboard,
            b'p' => ClipboardKind::Primary,
            other => ClipboardKind::Other(other),
        }
    }

    pub(crate) fn to_byte(self) -> u8 {
        match self {
            ClipboardKind::Clipboard => b'c',
            ClipboardKind::Primary => b'p',
            ClipboardKind::Other(b) => b,
        }
    }
}

/// How the program ended a string request, so the reply can match.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Terminator {
    Bel,
    St,
}

impl Terminator {
    pub fn as_str(self) -> &'static str {
        match self {
            Terminator::Bel => "\x07",
            Terminator::St => "\x1b\\",
        }
    }
}

/// Something the host should act on. Drain with
/// [`crate::Terminal::drain_events`] after each [`crate::Terminal::advance`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Event {
    /// OSC 0/2 set the window title.
    Title(String),
    /// The title was reset (empty OSC 0/2, or popped to nothing).
    ResetTitle,
    /// OSC 1 set the icon name.
    IconName(String),
    /// BEL.
    Bell,
    /// OSC 52: put `text` on a clipboard.
    ClipboardStore {
        clipboard: ClipboardKind,
        text: String,
    },
    /// OSC 52 query (only when [`crate::Config::allow_clipboard_read`]):
    /// answer with [`crate::Terminal::clipboard_reply`].
    ClipboardLoad {
        clipboard: ClipboardKind,
        terminator: Terminator,
    },
    /// OSC 7: the shell reported its working directory (a decoded path).
    CwdChanged(String),
    /// OSC 9 / OSC 777 desktop notification.
    Notification { title: String, body: String },
    /// A mouse reporting mode or encoding changed; the host may want a
    /// different pointer shape.
    MouseModeChanged,
    /// Cursor shape or blinking changed (DECSCUSR, ?12).
    CursorStyleChanged,
    /// Palette or dynamic colours changed (OSC 4/10/11/12 and resets).
    ColorsChanged,
    /// The alternate screen was entered or left.
    ScreenChanged { alternate: bool },
    /// OSC 133;D: a command finished with this exit status.
    CommandFinished { exit: Option<i32> },
    /// Synchronized output (?2026) ended or timed out: redraw now.
    SyncEnded,
}
