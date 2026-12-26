//! Bytes from the terminal to key, paste and mouse events.
//!
//! Besides the usual xterm sequences this reads the kitty keyboard
//! protocol's `CSI code ; mods u` form, which NyX uses for the Cmd keys it
//! hands to the editor (super is modifier bit 8): `CSI 115;9u` is Cmd+S. One
//! private sequence is NyX's own: it shows lines of the file (`reviewed`).

use crate::reviewed::{self, Show};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Mods(pub u8);

impl Mods {
    pub const NONE: Mods = Mods(0);
    pub const SHIFT: Mods = Mods(1);
    pub const ALT: Mods = Mods(2);
    pub const CTRL: Mods = Mods(4);
    pub const CMD: Mods = Mods(8);

    pub fn shift(self) -> bool {
        self.0 & 1 != 0
    }
    pub fn alt(self) -> bool {
        self.0 & 2 != 0
    }
    pub fn ctrl(self) -> bool {
        self.0 & 4 != 0
    }
    pub fn cmd(self) -> bool {
        self.0 & 8 != 0
    }
    /// The modifiers without Shift.
    pub fn base(self) -> Mods {
        Mods(self.0 & !1)
    }
}

impl std::ops::BitOr for Mods {
    type Output = Mods;
    fn bitor(self, rhs: Mods) -> Mods {
        Mods(self.0 | rhs.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    Char(char),
    Enter,
    Tab,
    Backspace,
    Delete,
    Esc,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    F(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub code: Code,
    pub mods: Mods,
}

impl Key {
    pub fn new(code: Code, mods: Mods) -> Key {
        Key { code, mods }
    }
    pub fn plain(code: Code) -> Key {
        Key { code, mods: Mods::NONE }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseKind {
    Press,
    Release,
    Drag,
    Move,
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mouse {
    pub kind: MouseKind,
    /// 0 left, 1 middle, 2 right.
    pub button: u8,
    /// Zero-based cell.
    pub col: usize,
    pub row: usize,
    pub mods: Mods,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Key(Key),
    Paste(String),
    /// A paste larger than `PASTE_MAX`, dropped.
    PasteTooLarge,
    Mouse(Mouse),
    Focus(bool),
    /// The app asks to show a place in the file.
    Show(Show),
}

const PASTE_END: &[u8] = b"\x1b[201~";

/// Largest paste taken, in bytes: the largest file the editor opens.
pub const PASTE_MAX: usize = crate::doc::MAX_SIZE as usize;

/// Turns bytes into events, keeping an unfinished sequence for the next
/// read.
#[derive(Default)]
pub struct Decoder {
    pending: Vec<u8>,
    /// Inside a bracketed paste: what it has brought so far.
    paste: Option<Vec<u8>>,
    /// The paste went past `PASTE_MAX`: the rest is dropped up to its end.
    paste_over: bool,
    /// A runaway CSI was dropped: its tail, up to the final byte, is
    /// dropped too when it arrives.
    skipping: bool,
}

impl Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// A lone Esc is held back in case the rest of a sequence follows.
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty() && self.paste.is_none()
    }

    /// Inside a bracketed paste, its end not seen yet.
    pub fn in_paste(&self) -> bool {
        self.paste.is_some()
    }

    /// Takes the paste as ended where it is (its end marker never came).
    pub fn end_paste(&mut self) -> Vec<Event> {
        let Some(paste) = self.paste.take() else {
            return Vec::new();
        };
        // What is held may only be the start of the end marker.
        self.pending.clear();
        vec![self.paste_event(paste)]
    }

    fn paste_event(&mut self, paste: Vec<u8>) -> Event {
        if std::mem::take(&mut self.paste_over) {
            Event::PasteTooLarge
        } else {
            Event::Paste(String::from_utf8_lossy(&paste).into_owned())
        }
    }

    /// Adds `bytes` to the paste, or drops it all once past `PASTE_MAX`.
    fn add_to_paste(&mut self, from: usize, to: usize) {
        let Some(paste) = self.paste.as_mut() else {
            return;
        };
        if self.paste_over {
            return;
        }
        if paste.len() + (to - from) > PASTE_MAX {
            *paste = Vec::new();
            self.paste_over = true;
            return;
        }
        paste.extend_from_slice(&self.pending[from..to]);
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Event> {
        self.pending.extend_from_slice(bytes);
        let mut out = Vec::new();
        let mut at = 0;
        loop {
            if self.paste.is_some() {
                let rest = &self.pending[at..];
                match find(rest, PASTE_END) {
                    Some(end) => {
                        self.add_to_paste(at, at + end);
                        let paste = self.paste.take().unwrap_or_default();
                        let event = self.paste_event(paste);
                        out.push(event);
                        at += end + PASTE_END.len();
                        continue;
                    }
                    None => {
                        // Keep a tail that may be the start of the end marker.
                        let keep = (1..PASTE_END.len())
                            .rev()
                            .find(|&n| rest.len() >= n && PASTE_END.starts_with(&rest[rest.len() - n..]))
                            .unwrap_or(0);
                        let to = self.pending.len() - keep;
                        self.add_to_paste(at, to);
                        at = to;
                        break;
                    }
                }
            }
            if self.skipping {
                let (n, done) = skip_tail(&self.pending[at..]);
                at += n;
                self.skipping = !done;
            }
            if at >= self.pending.len() {
                break;
            }
            match parse(&self.pending[at..]) {
                Parsed::Event(n, event) => {
                    at += n;
                    if let Some(event) = event {
                        out.push(event);
                    }
                }
                Parsed::Runaway(n) => {
                    at += n;
                    self.skipping = true;
                }
                Parsed::PasteStart(n) => {
                    at += n;
                    self.paste = Some(Vec::new());
                }
                Parsed::Incomplete => break,
            }
        }
        self.pending.drain(..at);
        out
    }

    /// No more bytes came: what is held is complete as it is (a lone Esc,
    /// or Alt and a key cut short).
    pub fn flush(&mut self) -> Vec<Event> {
        if self.paste.is_some() || self.pending.is_empty() {
            return Vec::new();
        }
        let bytes = std::mem::take(&mut self.pending);
        let mut out = Vec::new();
        let mut at = 0;
        if self.skipping {
            let (n, done) = skip_tail(&bytes);
            at = n;
            self.skipping = !done;
        }
        while at < bytes.len() {
            if bytes[at..] == [0x1b, 0x1b] {
                out.push(Event::Key(Key::new(Code::Esc, Mods::ALT)));
                break;
            }
            if bytes[at] == 0x1b {
                // The sequence never finished: Esc, then the rest as typed.
                out.push(Event::Key(Key::plain(Code::Esc)));
                at += 1;
                continue;
            }
            match parse(&bytes[at..]) {
                Parsed::Event(n, event) => {
                    at += n;
                    out.extend(event);
                }
                Parsed::Runaway(n) => {
                    at += n;
                    self.skipping = true;
                }
                // A character cut short: drop its first byte and go on.
                Parsed::Incomplete | Parsed::PasteStart(_) => at += 1,
            }
        }
        out
    }
}

/// Bytes at the start of `b` that belong to a dropped runaway CSI
/// (parameters and intermediates, and the final byte that ends it), and
/// whether it ended there.
fn skip_tail(b: &[u8]) -> (usize, bool) {
    match b.iter().position(|c| !(0x20..=0x3f).contains(c)) {
        Some(i) if (0x40..=0x7e).contains(&b[i]) => (i + 1, true),
        Some(i) => (i, true),
        None => (b.len(), false),
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

enum Parsed {
    /// Bytes used, and the event (none for sequences that mean nothing here).
    Event(usize, Option<Event>),
    PasteStart(usize),
    /// A CSI too long to be one this reads: these bytes are dropped, and
    /// the rest of it up to its final byte when it comes.
    Runaway(usize),
    Incomplete,
}

fn key(code: Code, mods: Mods) -> Option<Event> {
    Some(Event::Key(Key::new(code, mods)))
}

fn parse(b: &[u8]) -> Parsed {
    match b[0] {
        0x1b => parse_escape(b),
        _ => parse_plain(b, Mods::NONE),
    }
}

/// A key that is not an escape sequence; `mods` is Alt when it came after
/// an Esc.
fn parse_plain(b: &[u8], mods: Mods) -> Parsed {
    let c = b[0];
    let (code, extra) = match c {
        b'\r' | b'\n' => (Code::Enter, Mods::NONE),
        b'\t' => (Code::Tab, Mods::NONE),
        0x7f | 0x08 => (Code::Backspace, Mods::NONE),
        0 => (Code::Char(' '), Mods::CTRL),
        1..=26 => (Code::Char((b'a' + c - 1) as char), Mods::CTRL),
        28..=31 => (Code::Char((b'\\' + c - 28) as char), Mods::CTRL),
        0x1b => (Code::Esc, Mods::NONE),
        _ => {
            let len = match c {
                0x00..=0x7f => 1,
                0xc0..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf7 => 4,
                // A stray continuation byte.
                _ => return Parsed::Event(1, None),
            };
            // A lead byte not followed by continuation bytes is dropped
            // alone, so what follows it still counts.
            if b[1..b.len().min(len)].iter().any(|&c| c & 0xc0 != 0x80) {
                return Parsed::Event(1, None);
            }
            if b.len() < len {
                return Parsed::Incomplete;
            }
            return match std::str::from_utf8(&b[..len]).ok().and_then(|s| s.chars().next()) {
                Some(ch) => Parsed::Event(len, key(Code::Char(ch), mods)),
                None => Parsed::Event(1, None),
            };
        }
    };
    Parsed::Event(1, key(code, mods | extra))
}

fn parse_escape(b: &[u8]) -> Parsed {
    if b.len() < 2 {
        return Parsed::Incomplete;
    }
    match b[1] {
        b'[' => parse_csi(b),
        b'O' => {
            if b.len() < 3 {
                return Parsed::Incomplete;
            }
            let code = match b[2] {
                b'A' => Code::Up,
                b'B' => Code::Down,
                b'C' => Code::Right,
                b'D' => Code::Left,
                b'H' => Code::Home,
                b'F' => Code::End,
                b'M' => Code::Enter,
                b'P' => Code::F(1),
                b'Q' => Code::F(2),
                b'R' => Code::F(3),
                b'S' => Code::F(4),
                _ => return Parsed::Event(3, None),
            };
            Parsed::Event(3, key(code, Mods::NONE))
        }
        // Option+Left / Right as macOS terminals send them for readline.
        b'b' => Parsed::Event(2, key(Code::Left, Mods::ALT)),
        b'f' => Parsed::Event(2, key(Code::Right, Mods::ALT)),
        b'd' => Parsed::Event(2, key(Code::Delete, Mods::ALT)),
        0x1b => {
            // Esc Esc: Alt+Esc, or Esc and then a sequence; wait for the
            // next byte to tell (`flush` takes it as Alt+Esc).
            match b.get(2) {
                None => Parsed::Incomplete,
                Some(b'[' | b'O') => Parsed::Event(1, key(Code::Esc, Mods::NONE)),
                _ => Parsed::Event(2, key(Code::Esc, Mods::ALT)),
            }
        }
        _ => match parse_plain(&b[1..], Mods::ALT) {
            Parsed::Event(n, e) => Parsed::Event(n + 1, e),
            other => other,
        },
    }
}

fn mods_param(p: u32) -> Mods {
    Mods(p.saturating_sub(1).min(255) as u8 & 0x0f)
}

fn parse_csi(b: &[u8]) -> Parsed {
    // ESC [ private? params intermediates final
    let mut i = 2;
    let private = match b.get(i) {
        Some(&c @ (b'<' | b'=' | b'>' | b'?')) => {
            i += 1;
            Some(c)
        }
        Some(_) => None,
        None => return Parsed::Incomplete,
    };
    let start = i;
    while i < b.len() && (0x30..=0x3f).contains(&b[i]) {
        i += 1;
    }
    let params_end = i;
    while i < b.len() && (0x20..=0x2f).contains(&b[i]) {
        i += 1;
    }
    let Some(&fin) = b.get(i) else {
        // A runaway sequence is dropped rather than held forever.
        return if b.len() > 64 { Parsed::Runaway(b.len()) } else { Parsed::Incomplete };
    };
    let len = i + 1;
    if fin == 0x1b {
        // Cut short by a new sequence: drop what came before it.
        return Parsed::Event(i, None);
    }
    if fin == b'[' && i == 2 && private.is_none() {
        // The Linux console's F1 to F5: ESC [ [ A to E.
        return match b.get(3) {
            None => Parsed::Incomplete,
            Some(&c @ b'A'..=b'E') => Parsed::Event(4, key(Code::F(c - b'A' + 1), Mods::NONE)),
            Some(_) => Parsed::Event(3, None),
        };
    }
    if !(0x40..=0x7e).contains(&fin) {
        return Parsed::Event(len, None);
    }
    let text = std::str::from_utf8(&b[start..params_end]).unwrap_or("");
    // Sub-parameters (kitty's `code:shifted`) keep only the first value.
    let params: Vec<u32> = text
        .split(';')
        .map(|p| p.split(':').next().unwrap_or("").parse().unwrap_or(0))
        .collect();
    let p = |n: usize| params.get(n).copied().unwrap_or(0);

    if private == Some(b'<') && (fin == b'M' || fin == b'm') {
        return Parsed::Event(len, sgr_mouse(p(0), p(1), p(2), fin == b'M').map(Event::Mouse));
    }
    if private == Some(reviewed::PREFIX) && fin == reviewed::FINAL {
        return Parsed::Event(len, Show::of(&params).map(Event::Show));
    }
    if private.is_some() {
        return Parsed::Event(len, None);
    }
    let mods = mods_param(p(1));
    let code = match fin {
        b'A' => Code::Up,
        b'B' => Code::Down,
        b'C' => Code::Right,
        b'D' => Code::Left,
        b'H' => Code::Home,
        b'F' => Code::End,
        b'Z' => return Parsed::Event(len, key(Code::Tab, Mods::SHIFT | mods)),
        b'I' => return Parsed::Event(len, Some(Event::Focus(true))),
        b'O' => return Parsed::Event(len, Some(Event::Focus(false))),
        b'P' => Code::F(1),
        b'Q' => Code::F(2),
        b'S' => Code::F(4),
        b'~' => match p(0) {
            200 => return Parsed::PasteStart(len),
            1 | 7 => Code::Home,
            4 | 8 => Code::End,
            2 => Code::Insert,
            3 => Code::Delete,
            5 => Code::PageUp,
            6 => Code::PageDown,
            n @ 11..=15 => Code::F((n - 10) as u8),
            n @ 17..=21 => Code::F((n - 11) as u8),
            n @ 23..=24 => Code::F((n - 12) as u8),
            _ => return Parsed::Event(len, None),
        },
        b'u' => {
            let code = match p(0) {
                13 => Code::Enter,
                9 => Code::Tab,
                127 | 8 => Code::Backspace,
                27 => Code::Esc,
                // Kitty's functional keys (keypad, media, lone modifiers)
                // have private-use codes: not text.
                0xE000..=0xF8FF => return Parsed::Event(len, None),
                n => match char::from_u32(n) {
                    Some(c) if !c.is_control() => Code::Char(c),
                    _ => return Parsed::Event(len, None),
                },
            };
            return Parsed::Event(len, key(code, mods));
        }
        _ => return Parsed::Event(len, None),
    };
    Parsed::Event(len, key(code, mods))
}

fn sgr_mouse(cb: u32, x: u32, y: u32, pressed: bool) -> Option<Mouse> {
    let mods = Mods(((cb >> 2) & 1) as u8 | ((((cb >> 3) & 1) as u8) << 1) | ((((cb >> 4) & 1) as u8) << 2));
    let col = x.saturating_sub(1) as usize;
    let row = y.saturating_sub(1) as usize;
    let motion = cb & 32 != 0;
    let button = (cb & 3) as u8;
    let kind = if cb & 64 != 0 {
        match cb & 3 {
            0 => MouseKind::WheelUp,
            1 => MouseKind::WheelDown,
            2 => MouseKind::WheelLeft,
            _ => MouseKind::WheelRight,
        }
    } else if motion {
        if button == 3 { MouseKind::Move } else { MouseKind::Drag }
    } else if pressed {
        MouseKind::Press
    } else {
        MouseKind::Release
    };
    Some(Mouse { kind, button: button.min(2), col, row, mods })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(bytes: &[u8]) -> Vec<Event> {
        let mut d = Decoder::new();
        let mut out = d.feed(bytes);
        out.extend(d.flush());
        out
    }

    fn k(code: Code, mods: Mods) -> Event {
        Event::Key(Key::new(code, mods))
    }

    #[test]
    fn plain_keys_and_text() {
        assert_eq!(
            keys("aé日😀".as_bytes()),
            vec![
                k(Code::Char('a'), Mods::NONE),
                k(Code::Char('é'), Mods::NONE),
                k(Code::Char('日'), Mods::NONE),
                k(Code::Char('😀'), Mods::NONE)
            ]
        );
        assert_eq!(keys(b"\r"), vec![k(Code::Enter, Mods::NONE)]);
        // NyX sends LF for Shift+Enter.
        assert_eq!(keys(b"\n"), vec![k(Code::Enter, Mods::NONE)]);
        assert_eq!(keys(b"\t"), vec![k(Code::Tab, Mods::NONE)]);
        assert_eq!(keys(b"\x7f"), vec![k(Code::Backspace, Mods::NONE)]);
        assert_eq!(keys(b"\x07"), vec![k(Code::Char('g'), Mods::CTRL)]);
        assert_eq!(keys(b"\x13"), vec![k(Code::Char('s'), Mods::CTRL)]);
        assert_eq!(keys(b"\x1b"), vec![k(Code::Esc, Mods::NONE)]);
    }

    #[test]
    fn utf8_split_across_reads() {
        let mut d = Decoder::new();
        let bytes = "日".as_bytes();
        assert!(d.feed(&bytes[..1]).is_empty());
        assert!(d.feed(&bytes[1..2]).is_empty());
        assert_eq!(d.feed(&bytes[2..]), vec![k(Code::Char('日'), Mods::NONE)]);
    }

    #[test]
    fn cursor_keys() {
        assert_eq!(keys(b"\x1b[A\x1bOB\x1b[C\x1b[D"), vec![
            k(Code::Up, Mods::NONE),
            k(Code::Down, Mods::NONE),
            k(Code::Right, Mods::NONE),
            k(Code::Left, Mods::NONE)
        ]);
        assert_eq!(keys(b"\x1b[1;2D"), vec![k(Code::Left, Mods::SHIFT)]);
        assert_eq!(keys(b"\x1b[1;2H\x1b[1;2F"), vec![k(Code::Home, Mods::SHIFT), k(Code::End, Mods::SHIFT)]);
        assert_eq!(keys(b"\x1b[H\x1b[F\x1b[1~\x1b[4~"), vec![
            k(Code::Home, Mods::NONE),
            k(Code::End, Mods::NONE),
            k(Code::Home, Mods::NONE),
            k(Code::End, Mods::NONE)
        ]);
        assert_eq!(keys(b"\x1b[5~\x1b[6;2~\x1b[3~"), vec![
            k(Code::PageUp, Mods::NONE),
            k(Code::PageDown, Mods::SHIFT),
            k(Code::Delete, Mods::NONE)
        ]);
        assert_eq!(keys(b"\x1b[Z"), vec![k(Code::Tab, Mods::SHIFT)]);
    }

    /// Kitty's functional keys (keypad, media, a lone modifier) come with
    /// private-use codes: they type nothing.
    #[test]
    fn kitty_functional_keys_are_not_text() {
        assert_eq!(keys(b"\x1b[57441;2u"), vec![]);
        assert_eq!(keys(b"\x1b[57399u"), vec![]);
        assert_eq!(keys(b"\x1b[57441;2ux"), vec![k(Code::Char('x'), Mods::NONE)]);
        // Other code points still are.
        assert_eq!(keys(b"\x1b[233u"), vec![k(Code::Char('\u{e9}'), Mods::NONE)]);
    }

    #[test]
    fn what_nyx_sends_for_cmd_and_option() {
        // Cmd + letters, kitty style with the super bit.
        assert_eq!(keys(b"\x1b[115;9u"), vec![k(Code::Char('s'), Mods::CMD)]);
        assert_eq!(keys(b"\x1b[122;10u"), vec![k(Code::Char('z'), Mods::CMD | Mods::SHIFT)]);
        assert_eq!(keys(b"\x1b[47;9u"), vec![k(Code::Char('/'), Mods::CMD)]);
        assert_eq!(keys(b"\x1b[103;10u"), vec![k(Code::Char('g'), Mods::CMD | Mods::SHIFT)]);
        for (c, ch) in [("99", 'c'), ("120", 'x'), ("97", 'a'), ("102", 'f'), ("108", 'l'), ("119", 'w')] {
            let mut seq = b"\x1b[".to_vec();
            seq.extend_from_slice(c.as_bytes());
            seq.extend_from_slice(b";9u");
            assert_eq!(keys(&seq), vec![k(Code::Char(ch), Mods::CMD)]);
        }
        // Cmd + arrows, with and without Shift.
        assert_eq!(keys(b"\x1b[1;9D"), vec![k(Code::Left, Mods::CMD)]);
        assert_eq!(keys(b"\x1b[1;10C"), vec![k(Code::Right, Mods::CMD | Mods::SHIFT)]);
        assert_eq!(keys(b"\x1b[1;9A\x1b[1;10B"), vec![
            k(Code::Up, Mods::CMD),
            k(Code::Down, Mods::CMD | Mods::SHIFT)
        ]);
        // Cmd+Backspace, Cmd+Delete.
        assert_eq!(keys(b"\x1b[127;9u"), vec![k(Code::Backspace, Mods::CMD)]);
        assert_eq!(keys(b"\x1b[3;9~"), vec![k(Code::Delete, Mods::CMD)]);
        // Option + arrows and Backspace / Delete.
        assert_eq!(keys(b"\x1b[1;3D"), vec![k(Code::Left, Mods::ALT)]);
        assert_eq!(keys(b"\x1b[1;4C"), vec![k(Code::Right, Mods::ALT | Mods::SHIFT)]);
        assert_eq!(keys(b"\x1b[127;3u"), vec![k(Code::Backspace, Mods::ALT)]);
        assert_eq!(keys(b"\x1b[3;3~"), vec![k(Code::Delete, Mods::ALT)]);
        // The readline forms other terminals send.
        assert_eq!(keys(b"\x1bb\x1bf"), vec![k(Code::Left, Mods::ALT), k(Code::Right, Mods::ALT)]);
        assert_eq!(keys(b"\x1b\x7f"), vec![k(Code::Backspace, Mods::ALT)]);
        assert_eq!(keys(b"\x1bx"), vec![k(Code::Char('x'), Mods::ALT)]);
    }

    #[test]
    fn sequences_split_across_reads() {
        let mut d = Decoder::new();
        assert!(d.feed(b"\x1b").is_empty());
        assert!(d.has_pending());
        assert!(d.feed(b"[1;").is_empty());
        assert_eq!(d.feed(b"9Dx"), vec![k(Code::Left, Mods::CMD), k(Code::Char('x'), Mods::NONE)]);
        assert!(!d.has_pending());
    }

    #[test]
    fn bracketed_paste() {
        assert_eq!(keys(b"\x1b[200~a\x1b[Ab\r\nc\x1b[201~x"), vec![
            Event::Paste("a\x1b[Ab\r\nc".into()),
            k(Code::Char('x'), Mods::NONE)
        ]);
        // Split anywhere, the end marker included.
        let all = b"\x1b[200~hello \xe6\x97\xa5 world\x1b[201~";
        for cut in 1..all.len() {
            for cut2 in cut..all.len() {
                let mut d = Decoder::new();
                let mut out = d.feed(&all[..cut]);
                out.extend(d.feed(&all[cut..cut2]));
                out.extend(d.feed(&all[cut2..]));
                assert_eq!(out, vec![Event::Paste("hello 日 world".into())], "{cut} {cut2}");
            }
        }
        // A paste waits however long it takes: no flush mid-paste.
        let mut d = Decoder::new();
        assert!(d.feed(b"\x1b[200~abc").is_empty());
        assert!(d.flush().is_empty());
        assert_eq!(d.feed(b"\x1b[201~"), vec![Event::Paste("abc".into())]);
    }

    #[test]
    fn sgr_mouse() {
        let m = |kind, button, col, row, mods| Event::Mouse(Mouse { kind, button, col, row, mods });
        assert_eq!(keys(b"\x1b[<0;5;3M"), vec![m(MouseKind::Press, 0, 4, 2, Mods::NONE)]);
        assert_eq!(keys(b"\x1b[<0;5;3m"), vec![m(MouseKind::Release, 0, 4, 2, Mods::NONE)]);
        assert_eq!(keys(b"\x1b[<32;6;3M"), vec![m(MouseKind::Drag, 0, 5, 2, Mods::NONE)]);
        assert_eq!(keys(b"\x1b[<4;1;1M"), vec![m(MouseKind::Press, 0, 0, 0, Mods::SHIFT)]);
        assert_eq!(keys(b"\x1b[<64;10;10M"), vec![m(MouseKind::WheelUp, 0, 9, 9, Mods::NONE)]);
        assert_eq!(keys(b"\x1b[<65;10;10M"), vec![m(MouseKind::WheelDown, 1, 9, 9, Mods::NONE)]);
        assert_eq!(keys(b"\x1b[<16;2;2M"), vec![m(MouseKind::Press, 0, 1, 1, Mods::CTRL)]);
        // Split.
        let mut d = Decoder::new();
        assert!(d.feed(b"\x1b[<0;12").is_empty());
        assert_eq!(d.feed(b"0;4M"), vec![m(MouseKind::Press, 0, 119, 3, Mods::NONE)]);
    }

    #[test]
    fn unknown_sequences_are_dropped() {
        assert_eq!(keys(b"\x1b[?1;2cx"), vec![k(Code::Char('x'), Mods::NONE)]);
        assert_eq!(keys(b"\x1b[I\x1b[O"), vec![Event::Focus(true), Event::Focus(false)]);
    }

    #[test]
    fn a_paste_whose_end_never_comes_is_ended_where_it_is() {
        let mut d = Decoder::new();
        assert!(d.feed(b"\x1b[200~half a paste\x1b[20").is_empty());
        assert!(d.in_paste());
        assert_eq!(d.end_paste(), vec![Event::Paste("half a paste".into())]);
        assert!(!d.in_paste());
        // Keys work again.
        assert_eq!(d.feed(b"a"), vec![k(Code::Char('a'), Mods::NONE)]);
        assert!(d.end_paste().is_empty());
    }

    #[test]
    fn an_escape_cutting_a_csi_short_starts_anew() {
        assert_eq!(keys(b"\x1b[\x1b[A"), vec![k(Code::Up, Mods::NONE)]);
        assert_eq!(keys(b"\x1b[1;\x1b[B"), vec![k(Code::Down, Mods::NONE)]);
        // The Linux console's F1 to F5.
        assert_eq!(keys(b"\x1b[[A\x1b[[E"), vec![k(Code::F(1), Mods::NONE), k(Code::F(5), Mods::NONE)]);
    }
}
