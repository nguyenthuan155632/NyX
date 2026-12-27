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

/// Longest user variable name kept, in bytes.
pub const USER_VAR_NAME_MAX: usize = 64;
/// Longest decoded user variable value kept, in bytes.
pub const USER_VAR_VALUE_MAX: usize = 4096;
/// Most user variable events waiting to be drained; more are dropped.
/// A newer value replaces a pending one of the same name.
pub const USER_VAR_PENDING_MAX: usize = 64;
/// Longest status of a program (OSC 7501) kept, in bytes. A longer one is dropped.
pub const PROGRAM_STATUS_MAX: usize = 512;
/// The user variable in which NyX's editor tells which lines the screen it
/// draws shows. It belongs to the screen, so it is no event: it is read with
/// the rows it is about (see [`crate::Terminal::editor_view`]).
pub const EDITOR_VIEW_VAR: &str = "nyx_edit_view";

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
    /// OSC 133;C: the shell started running a command, whose output starts
    /// on absolute row `abs_row` (as [`crate::Terminal::abs_line`] counts
    /// them, on the screen the mark came on).
    CommandStarted { abs_row: u64 },
    /// OSC 133;D: a command finished with this exit status.
    CommandFinished { exit: Option<i32> },
    /// `OSC 1337 ; SetUserVar=<name>=<base64>`: a program set a user
    /// variable (iTerm2, WezTerm). `value` is the decoded text; empty
    /// clears it. Names over [`crate::USER_VAR_NAME_MAX`] bytes and values
    /// over [`crate::USER_VAR_VALUE_MAX`] are dropped, as is a value that is
    /// not base64 of UTF-8.
    UserVar { name: String, value: String },
    /// `OSC 7501 ; <text>`: a program says what it is doing, as Codex does with
    /// `state=working:app=codex`. The text is as it was written. Only the newest
    /// waits to be drained; one over [`crate::PROGRAM_STATUS_MAX`] bytes, or
    /// with a control character in it, is dropped.
    ProgramStatus(String),
    /// Synchronized output (?2026) ended or timed out: redraw now.
    SyncEnded,
}
