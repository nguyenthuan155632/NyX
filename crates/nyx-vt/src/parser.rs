//! The byte-stream parser.
//!
//! The state machine follows the DEC-compatible parser described by Paul
//! Williams (vt100.net/emu/dec_ansi_parser), extended for a UTF-8 terminal:
//!
//! - In the ground state text is decoded as UTF-8. Ill-formed input is
//!   replaced with U+FFFD using the "maximal subpart" practice that both the
//!   Unicode standard (chapter 3, U+FFFD substitution) and the WHATWG
//!   Encoding standard recommend.
//! - C1 controls are recognised as the code points U+0080..U+009F (their
//!   UTF-8 encodings), as xterm does in UTF-8 mode. A raw byte 0x80..0x9F is
//!   not valid UTF-8 and becomes U+FFFD.
//! - Control strings (OSC, DCS, APC, SOS, PM) carry raw bytes; they end at
//!   BEL (OSC only), ESC (normally the first half of ST) or are aborted by
//!   CAN/SUB.
//!
//! The parser is resumable at any byte: every piece of state, including a
//! partially decoded UTF-8 sequence, lives in [`Parser`].
//!
//! Throughput matters here, so the ground state, CSI parameters and control
//! strings each have a loop that handles the common bytes in bulk and only
//! falls back to the per-byte state machine for the rest.

/// Maximum number of CSI/DCS parameters (including sub-parameters) kept.
pub const MAX_PARAMS: usize = 32;
const MAX_INTERMEDIATES: usize = 2;

/// Default limit for a buffered OSC/DCS/APC string.
pub const DEFAULT_MAX_STRING: usize = 8 << 20;

/// Limit for the encoded payload of an OSC 52 clipboard store (base64,
/// selection included): a large cut in an editor running in the terminal
/// still reaches the clipboard. Other strings keep the general limit.
pub const MAX_CLIPBOARD_STRING: usize = 256 << 20;

/// Parameters of a CSI or DCS sequence.
///
/// Parameters separated by `:` are sub-parameters of the one before them.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    vals: [u16; MAX_PARAMS],
    /// Bit `i` set: value `i` was introduced by `:` (a sub-parameter).
    sub: u32,
    len: u8,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            vals: [0; MAX_PARAMS],
            sub: 0,
            len: 0,
        }
    }
}

impl Params {
    #[inline]
    pub fn len(&self) -> usize {
        self.len as usize
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Value `i`, 0 when absent (an empty parameter also reads as 0).
    #[inline]
    pub fn get(&self, i: usize) -> u16 {
        if i < self.len as usize {
            self.vals[i]
        } else {
            0
        }
    }

    /// Value `i` with 0 or absent mapped to `default`.
    #[inline]
    pub fn get_or(&self, i: usize, default: u16) -> u16 {
        match self.get(i) {
            0 => default,
            v => v,
        }
    }

    #[inline]
    pub fn is_sub(&self, i: usize) -> bool {
        self.sub & (1 << i) != 0
    }

    #[inline]
    pub fn as_slice(&self) -> &[u16] {
        &self.vals[..self.len as usize]
    }

    #[inline]
    fn push(&mut self, v: u16, sub: bool) -> bool {
        let i = self.len as usize;
        if i >= MAX_PARAMS {
            return false;
        }
        self.vals[i] = v;
        if sub {
            self.sub |= 1 << i;
        }
        self.len += 1;
        true
    }

    #[inline]
    fn clear(&mut self) {
        self.len = 0;
        self.sub = 0;
    }
}

/// A complete CSI sequence, or the header of a DCS sequence.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sequence {
    pub params: Params,
    /// Private marker `<`, `=`, `>` or `?` that opened the parameters, or 0.
    pub private: u8,
    intermediates: [u8; MAX_INTERMEDIATES],
    n_inter: u8,
    pub final_byte: u8,
}

impl Sequence {
    #[inline]
    pub fn intermediates(&self) -> &[u8] {
        &self.intermediates[..self.n_inter as usize]
    }

    /// The single intermediate byte, or 0 if there is none (or several).
    #[inline]
    pub fn intermediate(&self) -> u8 {
        if self.n_inter == 1 {
            self.intermediates[0]
        } else {
            0
        }
    }
}

/// Kind of control string.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StringKind {
    Osc,
    Dcs,
    Apc,
}

/// What to do with a control string's payload.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StringMode {
    /// Collect it (up to the limit) and dispatch it whole at the end.
    Buffer,
    /// Hand it to [`Actor::stream_data`] in pieces as it arrives.
    Stream,
    /// Drop it.
    Discard,
}

/// Receiver of parsed actions. Implemented by the terminal.
pub trait Actor {
    /// A run of printable ASCII (0x20..=0x7E).
    fn print_ascii(&mut self, bytes: &[u8]);
    /// Printable characters, any of them possibly non-ASCII.
    fn print_chars(&mut self, chars: &[char]);
    /// A C0 control, or a C1 control given as its byte value 0x80..=0x9F.
    fn execute(&mut self, byte: u8);
    fn esc_dispatch(&mut self, intermediates: &[u8], final_byte: u8);
    fn csi_dispatch(&mut self, seq: &Sequence);
    /// Decide how to handle a control string once its kind is known. For
    /// OSC `head` is the text before the first `;` (or the first bytes);
    /// for APC it is the first byte.
    fn string_mode(&mut self, kind: StringKind, head: &[u8], dcs: Option<&Sequence>) -> StringMode;
    /// A buffered OSC string, without the terminator.
    fn osc_dispatch(&mut self, data: &[u8], bel_terminated: bool);
    /// A buffered DCS string.
    fn dcs_dispatch(&mut self, seq: &Sequence, data: &[u8]);
    /// A buffered APC string.
    fn apc_dispatch(&mut self, data: &[u8]);
    /// A piece of a streamed string. The first call contains the bytes the
    /// mode decision was made on.
    fn stream_data(&mut self, kind: StringKind, data: &[u8]);
    /// End of a streamed string; `aborted` if it was cancelled by CAN/SUB.
    fn stream_end(&mut self, kind: StringKind, aborted: bool);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum State {
    #[default]
    Ground,
    Escape,
    EscapeIntermediate,
    CsiEntry,
    CsiParam,
    CsiIntermediate,
    CsiIgnore,
    DcsEntry,
    DcsParam,
    DcsIntermediate,
    DcsPassthrough,
    DcsIgnore,
    OscString,
    ApcString,
    /// SOS and PM: content is ignored.
    IgnoreString,
}

/// Incremental UTF-8 decoder state (WHATWG decoder algorithm).
#[derive(Clone, Copy, Debug)]
struct Utf8 {
    cp: u32,
    needed: u8,
    seen: u8,
    lower: u8,
    upper: u8,
}

impl Default for Utf8 {
    fn default() -> Self {
        Utf8 {
            cp: 0,
            needed: 0,
            seen: 0,
            lower: 0x80,
            upper: 0xBF,
        }
    }
}

enum Step {
    /// Need more bytes.
    More,
    Char(u32),
    /// Ill-formed: emit U+FFFD; `reprocess` means the byte was not consumed.
    Invalid {
        reprocess: bool,
    },
}

impl Utf8 {
    #[inline]
    fn idle(&self) -> bool {
        self.needed == 0
    }

    fn step(&mut self, b: u8) -> Step {
        if self.needed == 0 {
            match b {
                0x00..=0x7F => return Step::Char(b as u32),
                0xC2..=0xDF => {
                    self.needed = 1;
                    self.cp = (b & 0x1F) as u32;
                }
                0xE0..=0xEF => {
                    if b == 0xE0 {
                        self.lower = 0xA0;
                    } else if b == 0xED {
                        self.upper = 0x9F;
                    }
                    self.needed = 2;
                    self.cp = (b & 0x0F) as u32;
                }
                0xF0..=0xF4 => {
                    if b == 0xF0 {
                        self.lower = 0x90;
                    } else if b == 0xF4 {
                        self.upper = 0x8F;
                    }
                    self.needed = 3;
                    self.cp = (b & 0x07) as u32;
                }
                _ => return Step::Invalid { reprocess: false },
            }
            return Step::More;
        }
        if b < self.lower || b > self.upper {
            *self = Utf8::default();
            return Step::Invalid { reprocess: true };
        }
        self.lower = 0x80;
        self.upper = 0xBF;
        self.cp = (self.cp << 6) | (b & 0x3F) as u32;
        self.seen += 1;
        if self.seen == self.needed {
            let cp = self.cp;
            *self = Utf8::default();
            return Step::Char(cp);
        }
        Step::More
    }
}

/// Length of the run of printable ASCII (0x20..=0x7E) at the start of `s`.
#[inline]
fn printable_ascii_len(s: &[u8]) -> usize {
    const LO: u64 = 0x0101_0101_0101_0101;
    const HI: u64 = 0x8080_8080_8080_8080;
    let mut i = 0;
    while i + 8 <= s.len() {
        let w = u64::from_le_bytes(s[i..i + 8].try_into().unwrap());
        // High bit set: non-ASCII. `w - 0x20` borrows into the high bit for
        // bytes below 0x20. `w + 1` carries into the high bit for 0x7F.
        // False positives can only appear after a true hit, so the lowest
        // flagged byte is exact.
        let bad = (w | w.wrapping_sub(LO * 0x20) | w.wrapping_add(LO)) & HI;
        if bad != 0 {
            return i + (bad.trailing_zeros() / 8) as usize;
        }
        i += 8;
    }
    while i < s.len() && (0x20..0x7F).contains(&s[i]) {
        i += 1;
    }
    i
}

/// Length of the run at the start of `s` with no C0 control and no DEL.
#[inline]
fn no_controls_len(s: &[u8]) -> usize {
    const LO: u64 = 0x0101_0101_0101_0101;
    const HI: u64 = 0x8080_8080_8080_8080;
    let mut i = 0;
    while i + 8 <= s.len() {
        let w = u64::from_le_bytes(s[i..i + 8].try_into().unwrap());
        // Bytes below 0x20 or equal to 0x7F, ignoring bytes >= 0x80.
        let low = w.wrapping_sub(LO * 0x20) & !w;
        let x = w ^ (LO * 0x7F);
        let del = x.wrapping_sub(LO) & !x;
        let bad = (low | del) & HI;
        if bad != 0 {
            return i + (bad.trailing_zeros() / 8) as usize;
        }
        i += 8;
    }
    while i < s.len() && s[i] >= 0x20 && s[i] != 0x7F {
        i += 1;
    }
    i
}

const CHAR_BUF: usize = 128;

/// Decoder result meaning "nothing to print" (see `drop_stray_c1`).
const SKIP: u32 = u32::MAX - 1;

/// The parser. Feed bytes with [`Parser::advance`].
#[derive(Clone, Debug)]
pub struct Parser {
    state: State,
    utf8: Utf8,
    seq: Sequence,
    /// Current parameter value and whether any digit was seen for it.
    param: u32,
    /// Something (a digit or separator) was seen, so a final parameter exists.
    param_started: bool,
    /// The current parameter was introduced by `:`.
    param_sub: bool,
    /// Too many parameters or intermediates; the sequence is dropped.
    overflow: bool,
    string: Vec<u8>,
    string_kind: StringKind,
    string_mode: Option<StringMode>,
    max_string: usize,
    /// Limit for the string being read: `max_string`, or more for OSC 52.
    string_limit: usize,
    /// Compatibility switch: drop ill-formed bytes 0x80..=0x9F silently.
    pub(crate) drop_stray_c1: bool,
    /// Compatibility switch: C1 controls (U+0080..=U+009F) do nothing.
    pub(crate) ignore_c1: bool,
}

impl Default for Parser {
    fn default() -> Self {
        Parser::new()
    }
}

impl Parser {
    pub fn new() -> Parser {
        Parser {
            state: State::Ground,
            utf8: Utf8::default(),
            seq: Sequence::default(),
            param: 0,
            param_started: false,
            param_sub: false,
            overflow: false,
            string: Vec::new(),
            string_kind: StringKind::Osc,
            string_mode: None,
            max_string: DEFAULT_MAX_STRING,
            string_limit: DEFAULT_MAX_STRING,
            drop_stray_c1: false,
            ignore_c1: false,
        }
    }

    /// Limit for buffered control strings; longer ones are dropped. OSC 52
    /// may be longer, up to [`MAX_CLIPBOARD_STRING`].
    pub fn set_max_string_len(&mut self, n: usize) {
        self.max_string = n.max(64);
    }

    /// Feed bytes to the parser.
    pub fn advance<A: Actor>(&mut self, actor: &mut A, bytes: &[u8]) {
        let mut i = 0;
        let len = bytes.len();
        while i < len {
            i = match self.state {
                State::Ground if self.utf8.idle() => self.ground(actor, bytes, i),
                State::CsiEntry | State::CsiParam => self.csi_params(actor, bytes, i),
                State::OscString
                | State::ApcString
                | State::DcsPassthrough
                | State::IgnoreString => self.string_bulk(actor, bytes, i),
                _ => {
                    self.byte(actor, bytes[i]);
                    i + 1
                }
            };
        }
        if self.string.capacity() > 1 << 20 && self.state == State::Ground {
            // Give back memory after a large payload.
            self.string = Vec::new();
        }
    }

    fn ground<A: Actor>(&mut self, actor: &mut A, bytes: &[u8], mut i: usize) -> usize {
        let len = bytes.len();
        while i < len {
            let run = printable_ascii_len(&bytes[i..]);
            let next = i + run;
            if next < len && bytes[next] >= 0x80 {
                // Mixed text: decode everything up to the next control.
                i = self.ground_utf8(actor, bytes, i);
                if self.state != State::Ground || !self.utf8.idle() {
                    return i;
                }
                continue;
            }
            if run > 0 {
                actor.print_ascii(&bytes[i..next]);
                i = next;
                if i == len {
                    break;
                }
            }
            let b = bytes[i];
            i += 1;
            match b {
                0x1B => {
                    self.enter_escape();
                    return i;
                }
                0x7F => {}
                _ => actor.execute(b),
            }
        }
        i
    }

    /// Decode printable text (ASCII and multi-byte) starting at `i` until a
    /// control, buffering characters so the terminal sees them in batches.
    fn ground_utf8<A: Actor>(&mut self, actor: &mut A, bytes: &[u8], mut i: usize) -> usize {
        let mut buf = ['\0'; CHAR_BUF];
        let mut n = 0;
        let len = bytes.len();
        macro_rules! flush {
            () => {
                if n > 0 {
                    actor.print_chars(&buf[..n]);
                    #[allow(unused_assignments)]
                    {
                        n = 0;
                    }
                }
            };
        }
        while i < len {
            if n == CHAR_BUF {
                flush!();
            }
            let b = bytes[i];
            if b < 0x80 {
                if (0x20..0x7F).contains(&b) {
                    buf[n] = b as char;
                    n += 1;
                    i += 1;
                    continue;
                }
                break;
            }
            // Fast path: a complete, well-formed sequence.
            let cp = match b {
                0xC2..=0xDF if i + 1 < len && bytes[i + 1] & 0xC0 == 0x80 => {
                    let cp = ((b as u32 & 0x1F) << 6) | (bytes[i + 1] as u32 & 0x3F);
                    i += 2;
                    cp
                }
                0xE0..=0xEF if i + 2 < len => {
                    let (b1, b2) = (bytes[i + 1], bytes[i + 2]);
                    let (lo, hi) = match b {
                        0xE0 => (0xA0, 0xBF),
                        0xED => (0x80, 0x9F),
                        _ => (0x80, 0xBF),
                    };
                    if (lo..=hi).contains(&b1) && b2 & 0xC0 == 0x80 {
                        i += 3;
                        ((b as u32 & 0x0F) << 12) | ((b1 as u32 & 0x3F) << 6) | (b2 as u32 & 0x3F)
                    } else {
                        u32::MAX
                    }
                }
                0xF0..=0xF4 if i + 3 < len => {
                    let (b1, b2, b3) = (bytes[i + 1], bytes[i + 2], bytes[i + 3]);
                    let (lo, hi) = match b {
                        0xF0 => (0x90, 0xBF),
                        0xF4 => (0x80, 0x8F),
                        _ => (0x80, 0xBF),
                    };
                    if (lo..=hi).contains(&b1) && b2 & 0xC0 == 0x80 && b3 & 0xC0 == 0x80 {
                        i += 4;
                        ((b as u32 & 0x07) << 18)
                            | ((b1 as u32 & 0x3F) << 12)
                            | ((b2 as u32 & 0x3F) << 6)
                            | (b3 as u32 & 0x3F)
                    } else {
                        u32::MAX
                    }
                }
                _ => u32::MAX,
            };
            let cp = if cp != u32::MAX {
                cp
            } else {
                // Slow path: ill-formed or cut off by the end of the input.
                match self.utf8_slow(bytes, &mut i) {
                    Some(cp) => cp,
                    None => break,
                }
            };
            if cp == SKIP {
                continue;
            }
            if (0x80..0xA0).contains(&cp) {
                flush!();
                self.c1(actor, cp as u8);
                return i;
            }
            // The decoders only produce scalar values; the fallback is never taken.
            buf[n] = char::from_u32(cp).unwrap_or('\u{FFFD}');
            n += 1;
        }
        flush!();
        i
    }

    /// Run the incremental decoder from `bytes[*i]` until it yields a code
    /// point (returned), or the input ends mid-character (None).
    fn utf8_slow(&mut self, bytes: &[u8], i: &mut usize) -> Option<u32> {
        while *i < bytes.len() {
            let b = bytes[*i];
            match self.utf8.step(b) {
                Step::More => *i += 1,
                Step::Char(cp) => {
                    *i += 1;
                    return Some(cp);
                }
                Step::Invalid { reprocess } => {
                    if !reprocess {
                        *i += 1;
                        if self.drop_stray_c1 && (0x80..0xA0).contains(&b) {
                            return Some(SKIP);
                        }
                    }
                    return Some(0xFFFD);
                }
            }
        }
        None
    }

    #[inline]
    fn enter_escape(&mut self) {
        self.state = State::Escape;
        self.seq.n_inter = 0;
        self.overflow = false;
    }

    fn clear_seq(&mut self) {
        self.seq.params.clear();
        self.seq.private = 0;
        self.seq.n_inter = 0;
        self.param = 0;
        self.param_started = false;
        self.param_sub = false;
        self.overflow = false;
    }

    #[inline]
    fn push_param(&mut self) {
        let v = self.param.min(u16::MAX as u32) as u16;
        if !self.seq.params.push(v, self.param_sub) {
            self.overflow = true;
        }
        self.param = 0;
    }

    fn collect(&mut self, b: u8) {
        let n = self.seq.n_inter as usize;
        if n < MAX_INTERMEDIATES {
            self.seq.intermediates[n] = b;
            self.seq.n_inter += 1;
        } else {
            self.overflow = true;
        }
    }

    fn finish_params(&mut self) {
        if self.param_started {
            self.push_param();
        }
    }

    /// Tight loop over CSI parameter bytes.
    fn csi_params<A: Actor>(&mut self, actor: &mut A, bytes: &[u8], mut i: usize) -> usize {
        while i < bytes.len() {
            let b = bytes[i];
            match b {
                b'0'..=b'9' => {
                    self.param = (self.param * 10 + (b - b'0') as u32).min(0x1_0000);
                    self.param_started = true;
                    self.state = State::CsiParam;
                }
                b';' | b':' => {
                    self.param_started = true;
                    self.push_param();
                    self.param_sub = b == b':';
                    self.state = State::CsiParam;
                }
                0x40..=0x7E => {
                    self.finish_params();
                    self.state = State::Ground;
                    if !self.overflow {
                        self.seq.final_byte = b;
                        actor.csi_dispatch(&self.seq);
                    }
                    return i + 1;
                }
                _ => {
                    self.byte(actor, b);
                    return i + 1;
                }
            }
            i += 1;
        }
        i
    }

    /// Bulk handling of control-string payloads.
    fn string_bulk<A: Actor>(&mut self, actor: &mut A, bytes: &[u8], mut i: usize) -> usize {
        let run = no_controls_len(&bytes[i..]);
        if run > 0 {
            self.string_put(actor, &bytes[i..i + run]);
            i += run;
            if i == bytes.len() {
                return i;
            }
        }
        let b = bytes[i];
        match b {
            0x1B => {
                self.string_end(actor, false, false);
                self.enter_escape();
            }
            0x18 | 0x1A => {
                self.string_end(actor, true, false);
                actor.execute(b);
                self.state = State::Ground;
            }
            0x07 if self.state == State::OscString => {
                self.string_end(actor, false, true);
                self.state = State::Ground;
            }
            0x7F => {}
            _ if self.state == State::DcsPassthrough => self.string_put(actor, &[b]),
            _ => {}
        }
        i + 1
    }

    fn string_start(&mut self, kind: StringKind) {
        self.string.clear();
        self.string_kind = kind;
        self.string_mode = None;
        self.string_limit = self.max_string;
    }

    /// Append payload, deciding the mode once enough is known.
    fn string_put<A: Actor>(&mut self, actor: &mut A, data: &[u8]) {
        if self.state == State::IgnoreString {
            return;
        }
        match self.string_mode {
            Some(StringMode::Discard) => {}
            Some(StringMode::Stream) => actor.stream_data(self.string_kind, data),
            Some(StringMode::Buffer) => {
                let need = self.string.len() + data.len();
                if need > self.string_limit {
                    self.string_mode = Some(StringMode::Discard);
                    self.string = Vec::new();
                } else {
                    if need > self.string.capacity() {
                        // Grown as the data comes, never past the limit.
                        let cap = (self.string.capacity() * 2).clamp(need, self.string_limit);
                        self.string.reserve_exact(cap - self.string.len());
                    }
                    self.string.extend_from_slice(data);
                }
            }
            None => {
                // Undecided: buffer a small head, then decide.
                let kind = self.string_kind;
                let mut data = data;
                while !data.is_empty() && self.string_mode.is_none() {
                    let room = 32usize.saturating_sub(self.string.len()).max(1);
                    let take = data.len().min(room);
                    self.string.extend_from_slice(&data[..take]);
                    data = &data[take..];
                    let head_end = match kind {
                        StringKind::Osc => self.string.iter().position(|&c| c == b';'),
                        _ => Some(1.min(self.string.len())),
                    };
                    let head_end = match head_end {
                        Some(e) => Some(e),
                        None if self.string.len() >= 32 => Some(self.string.len()),
                        None => None,
                    };
                    if let Some(e) = head_end {
                        let mode = actor.string_mode(kind, &self.string[..e], None);
                        self.decide(actor, mode);
                    }
                }
                if !data.is_empty() {
                    self.string_put(actor, data);
                }
            }
        }
    }

    fn decide<A: Actor>(&mut self, actor: &mut A, mode: StringMode) {
        self.string_mode = Some(mode);
        match mode {
            StringMode::Stream => {
                let head = std::mem::take(&mut self.string);
                actor.stream_data(self.string_kind, &head);
                self.string = head;
                self.string.clear();
            }
            StringMode::Discard => self.string.clear(),
            StringMode::Buffer => {
                if self.string_kind == StringKind::Osc && self.string.starts_with(b"52;") {
                    self.string_limit = self.max_string.max(MAX_CLIPBOARD_STRING);
                }
                if self.string.len() > self.string_limit {
                    self.string_mode = Some(StringMode::Discard);
                    self.string.clear();
                }
            }
        }
    }

    fn string_end<A: Actor>(&mut self, actor: &mut A, aborted: bool, bel: bool) {
        let kind = self.string_kind;
        if self.state == State::IgnoreString {
            return;
        }
        if self.string_mode.is_none() && !aborted {
            let head_end = match kind {
                StringKind::Osc => self
                    .string
                    .iter()
                    .position(|&c| c == b';')
                    .unwrap_or(self.string.len()),
                _ => 1.min(self.string.len()),
            };
            let dcs = (kind == StringKind::Dcs).then_some(&self.seq);
            let mode = actor.string_mode(kind, &self.string[..head_end], dcs);
            self.decide(actor, mode);
        }
        match self.string_mode {
            Some(StringMode::Stream) => actor.stream_end(kind, aborted),
            Some(StringMode::Buffer) if !aborted => match kind {
                StringKind::Osc => actor.osc_dispatch(&self.string, bel),
                StringKind::Dcs => actor.dcs_dispatch(&self.seq, &self.string),
                StringKind::Apc => actor.apc_dispatch(&self.string),
            },
            _ => {}
        }
        self.string.clear();
        self.string_mode = None;
    }

    /// C1 control received as a code point.
    fn c1<A: Actor>(&mut self, actor: &mut A, b: u8) {
        if self.ignore_c1 {
            return;
        }
        match b {
            0x90 => {
                self.clear_seq();
                self.state = State::DcsEntry;
            }
            0x9B => {
                self.clear_seq();
                self.state = State::CsiEntry;
            }
            0x9D => {
                self.string_start(StringKind::Osc);
                self.state = State::OscString;
            }
            0x9F => {
                self.string_start(StringKind::Apc);
                self.state = State::ApcString;
            }
            0x98 | 0x9E => self.state = State::IgnoreString,
            0x9C => self.state = State::Ground,
            _ => {
                actor.execute(b);
                self.state = State::Ground;
            }
        }
    }

    /// The per-byte state machine for everything the bulk loops do not take.
    fn byte<A: Actor>(&mut self, actor: &mut A, b: u8) {
        // Non-ASCII outside control strings: decode to find C1 controls;
        // anything else is not meaningful inside a sequence.
        if b >= 0x80 || !self.utf8.idle() {
            match self.utf8.step(b) {
                Step::More => return,
                Step::Char(cp) => {
                    if (0x80..0xA0).contains(&cp) {
                        self.c1(actor, cp as u8);
                    } else if self.state == State::Ground {
                        if let Some(c) = char::from_u32(cp) {
                            actor.print_chars(&[c]);
                        }
                    } else {
                        self.non_ascii_in_sequence();
                    }
                    return;
                }
                Step::Invalid { reprocess } => {
                    if !reprocess && self.drop_stray_c1 && (0x80..0xA0).contains(&b) {
                        // Compatibility: the byte is dropped.
                    } else if self.state == State::Ground {
                        actor.print_chars(&['\u{FFFD}']);
                    } else {
                        self.non_ascii_in_sequence();
                    }
                    if !reprocess {
                        return;
                    }
                    if b >= 0x80 {
                        // The decoder is idle again; start over with this byte.
                        return self.byte(actor, b);
                    }
                }
            }
        }

        // Transitions from anywhere.
        match b {
            0x18 | 0x1A => {
                actor.execute(b);
                self.state = State::Ground;
                return;
            }
            0x1B => {
                self.enter_escape();
                return;
            }
            _ => {}
        }

        match self.state {
            State::Ground => match b {
                0x20..=0x7E => actor.print_ascii(&[b]),
                0x7F => {}
                _ => actor.execute(b),
            },
            State::Escape => match b {
                0x00..=0x1F => actor.execute(b),
                0x20..=0x2F => {
                    self.collect(b);
                    self.state = State::EscapeIntermediate;
                }
                b'P' => {
                    self.clear_seq();
                    self.state = State::DcsEntry;
                }
                b'[' => {
                    self.clear_seq();
                    self.state = State::CsiEntry;
                }
                b']' => {
                    self.string_start(StringKind::Osc);
                    self.state = State::OscString;
                }
                b'_' => {
                    self.string_start(StringKind::Apc);
                    self.state = State::ApcString;
                }
                b'X' | b'^' => self.state = State::IgnoreString,
                0x30..=0x7E => {
                    self.state = State::Ground;
                    actor.esc_dispatch(&[], b);
                }
                _ => {}
            },
            State::EscapeIntermediate => match b {
                0x00..=0x1F => actor.execute(b),
                0x20..=0x2F => self.collect(b),
                0x30..=0x7E => {
                    self.state = State::Ground;
                    if !self.overflow {
                        let n = self.seq.n_inter as usize;
                        let inter = self.seq.intermediates;
                        actor.esc_dispatch(&inter[..n], b);
                    }
                }
                _ => {}
            },
            State::CsiEntry | State::CsiParam => match b {
                0x00..=0x1F => actor.execute(b),
                0x3C..=0x3F if self.state == State::CsiEntry => {
                    self.seq.private = b;
                    self.state = State::CsiParam;
                }
                0x3C..=0x3F => self.state = State::CsiIgnore,
                0x20..=0x2F => {
                    self.finish_params();
                    self.collect(b);
                    self.state = State::CsiIntermediate;
                }
                // Digits, separators and finals are handled by `csi_params`;
                // reaching here means a split call landed on one.
                b'0'..=b'9' | b';' | b':' | 0x40..=0x7E => {
                    self.csi_params(actor, &[b], 0);
                }
                _ => {}
            },
            State::CsiIntermediate => match b {
                0x00..=0x1F => actor.execute(b),
                0x20..=0x2F => self.collect(b),
                0x30..=0x3F => self.state = State::CsiIgnore,
                0x40..=0x7E => {
                    self.state = State::Ground;
                    if !self.overflow {
                        self.seq.final_byte = b;
                        actor.csi_dispatch(&self.seq);
                    }
                }
                _ => {}
            },
            State::CsiIgnore => match b {
                0x00..=0x1F => actor.execute(b),
                0x40..=0x7E => self.state = State::Ground,
                _ => {}
            },
            State::DcsEntry | State::DcsParam => match b {
                b'0'..=b'9' => {
                    self.param = (self.param * 10 + (b - b'0') as u32).min(0x1_0000);
                    self.param_started = true;
                    self.state = State::DcsParam;
                }
                b';' | b':' => {
                    self.param_started = true;
                    self.push_param();
                    self.param_sub = b == b':';
                    self.state = State::DcsParam;
                }
                0x3C..=0x3F if self.state == State::DcsEntry => {
                    self.seq.private = b;
                    self.state = State::DcsParam;
                }
                0x3C..=0x3F => self.state = State::DcsIgnore,
                0x20..=0x2F => {
                    self.finish_params();
                    self.collect(b);
                    self.state = State::DcsIntermediate;
                }
                0x40..=0x7E => self.hook(actor, b),
                _ => {}
            },
            State::DcsIntermediate => match b {
                0x20..=0x2F => self.collect(b),
                0x30..=0x3F => self.state = State::DcsIgnore,
                0x40..=0x7E => self.hook(actor, b),
                _ => {}
            },
            State::DcsIgnore => {}
            // Strings are handled by `string_bulk`.
            State::DcsPassthrough | State::OscString | State::ApcString | State::IgnoreString => {
                self.string_bulk(actor, &[b], 0);
            }
        }
    }

    fn non_ascii_in_sequence(&mut self) {
        match self.state {
            State::CsiEntry | State::CsiParam | State::CsiIntermediate => {
                self.state = State::CsiIgnore
            }
            State::DcsEntry | State::DcsParam | State::DcsIntermediate => {
                self.state = State::DcsIgnore
            }
            // An escape sequence interrupted by text is abandoned.
            State::Escape | State::EscapeIntermediate => self.state = State::Ground,
            _ => {}
        }
    }

    fn hook<A: Actor>(&mut self, actor: &mut A, b: u8) {
        if self.state == State::DcsEntry || self.state == State::DcsParam {
            self.finish_params();
        }
        self.seq.final_byte = b;
        if self.overflow {
            self.state = State::DcsIgnore;
            return;
        }
        self.string_start(StringKind::Dcs);
        self.state = State::DcsPassthrough;
        let mode = actor.string_mode(StringKind::Dcs, &[], Some(&self.seq));
        self.decide(actor, mode);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default, Debug)]
    struct Log {
        out: Vec<String>,
        stream: Vec<u8>,
    }

    impl Actor for Log {
        fn print_ascii(&mut self, bytes: &[u8]) {
            for &b in bytes {
                self.print_chars(&[b as char]);
            }
        }
        fn print_chars(&mut self, chars: &[char]) {
            for &c in chars {
                match self.out.last_mut() {
                    Some(s) if s.starts_with("P:") => s.push(c),
                    _ => self.out.push(format!("P:{c}")),
                }
            }
        }
        fn execute(&mut self, byte: u8) {
            self.out.push(format!("X:{byte:02x}"));
        }
        fn esc_dispatch(&mut self, inter: &[u8], f: u8) {
            self.out
                .push(format!("E:{}{}", String::from_utf8_lossy(inter), f as char));
        }
        fn csi_dispatch(&mut self, seq: &Sequence) {
            let p: Vec<String> = seq
                .params
                .as_slice()
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    if seq.params.is_sub(i) {
                        format!(":{v}")
                    } else {
                        format!(";{v}")
                    }
                })
                .collect();
            self.out.push(format!(
                "C:{}{}{}{}",
                if seq.private != 0 {
                    (seq.private as char).to_string()
                } else {
                    String::new()
                },
                p.concat(),
                String::from_utf8_lossy(seq.intermediates()),
                seq.final_byte as char
            ));
        }
        fn string_mode(
            &mut self,
            kind: StringKind,
            head: &[u8],
            _: Option<&Sequence>,
        ) -> StringMode {
            if kind == StringKind::Osc && head == b"1337" || kind == StringKind::Apc && head == b"G"
            {
                StringMode::Stream
            } else {
                StringMode::Buffer
            }
        }
        fn osc_dispatch(&mut self, data: &[u8], bel: bool) {
            self.out
                .push(format!("O:{}:{bel}", String::from_utf8_lossy(data)));
        }
        fn dcs_dispatch(&mut self, seq: &Sequence, data: &[u8]) {
            self.out.push(format!(
                "D:{}{}:{}",
                String::from_utf8_lossy(seq.intermediates()),
                seq.final_byte as char,
                String::from_utf8_lossy(data)
            ));
        }
        fn apc_dispatch(&mut self, data: &[u8]) {
            self.out
                .push(format!("A:{}", String::from_utf8_lossy(data)));
        }
        fn stream_data(&mut self, _: StringKind, data: &[u8]) {
            self.stream.extend_from_slice(data);
        }
        fn stream_end(&mut self, kind: StringKind, aborted: bool) {
            self.out.push(format!(
                "S:{kind:?}:{}:{aborted}",
                String::from_utf8_lossy(&std::mem::take(&mut self.stream))
            ));
        }
    }

    fn run(input: &[u8]) -> Vec<String> {
        let mut p = Parser::new();
        let mut log = Log::default();
        p.advance(&mut log, input);
        let whole = log.out;
        // Byte at a time must give the same result.
        let mut p = Parser::new();
        let mut log = Log::default();
        for b in input {
            p.advance(&mut log, std::slice::from_ref(b));
        }
        assert_eq!(whole, log.out, "byte-at-a-time differs for {input:?}");
        // And every split point.
        for k in 0..input.len() {
            let mut p = Parser::new();
            let mut log = Log::default();
            p.advance(&mut log, &input[..k]);
            p.advance(&mut log, &input[k..]);
            assert_eq!(whole, log.out, "split at {k} differs for {input:?}");
        }
        whole
    }

    #[test]
    fn swar_scanners() {
        for len in 0..40 {
            for pos in 0..len {
                for bad in [0x00u8, 0x07, 0x1B, 0x1F, 0x7F, 0x80, 0xC3, 0xFF] {
                    let mut v = vec![b'a'; len];
                    v[pos] = bad;
                    assert_eq!(printable_ascii_len(&v), pos, "{bad:#x} at {pos}");
                    let expect = if bad >= 0x80 { len } else { pos };
                    assert_eq!(no_controls_len(&v), expect, "{bad:#x} at {pos}");
                }
                let v = vec![b'~'; len];
                assert_eq!(printable_ascii_len(&v), len);
            }
        }
        let all: Vec<u8> = (0x20..0x7F).collect();
        assert_eq!(printable_ascii_len(&all), all.len());
    }

    #[test]
    fn text_and_controls() {
        assert_eq!(run(b"ab\ncd\x7fe"), ["P:ab", "X:0a", "P:cde"]);
        assert_eq!(run("héllo €𝄞".as_bytes()), ["P:héllo €𝄞"]);
    }

    #[test]
    fn invalid_utf8_maximal_subpart() {
        // Examples from the Unicode standard, table 3-8 and friends.
        assert_eq!(run(b"a\xC0\xAFb"), ["P:a\u{FFFD}\u{FFFD}b"]);
        assert_eq!(run(b"a\xE0\x80b"), ["P:a\u{FFFD}\u{FFFD}b"]);
        assert_eq!(
            run(b"a\xF4\x90\x80\x80b"),
            ["P:a\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}b"]
        );
        assert_eq!(run(b"a\xE1\x80b"), ["P:a\u{FFFD}b"]);
        assert_eq!(
            run(b"a\xF1\x80\x80\xE1\x80\xC2b"),
            ["P:a\u{FFFD}\u{FFFD}\u{FFFD}b"]
        );
        assert_eq!(run(b"\xED\xA0\x80"), ["P:\u{FFFD}\u{FFFD}\u{FFFD}"]);
        assert_eq!(run(b"\xE2\x82\n"), ["P:\u{FFFD}", "X:0a"]);
        assert_eq!(run(b"\xE2\x82\x1b[m"), ["P:\u{FFFD}", "C:m"]);
        assert_eq!(run(b"\x80\xBF"), ["P:\u{FFFD}\u{FFFD}"]);
    }

    #[test]
    fn csi() {
        assert_eq!(run(b"\x1b[1;2H"), ["C:;1;2H"]);
        assert_eq!(run(b"\x1b[?1049h"), ["C:?;1049h"]);
        assert_eq!(run(b"\x1b[4:3m"), ["C:;4:3m"]);
        assert_eq!(run(b"\x1b[38:2::1:2:3m"), ["C:;38:2:0:1:2:3m"]);
        assert_eq!(run(b"\x1b[;5H"), ["C:;0;5H"]);
        assert_eq!(run(b"\x1b[ q"), ["C: q"]);
        assert_eq!(run(b"\x1b[2 q"), ["C:;2 q"]);
        assert_eq!(run(b"\x1b[>c"), ["C:>c"]);
        assert_eq!(run(b"\x1b[99999999m"), ["C:;65535m"]);
        assert_eq!(run(b"\x1b[1\n2H"), ["X:0a", "C:;12H"]);
        assert_eq!(run(b"\x1b[1?2Hx"), ["P:x"]);
        assert_eq!(run(b"\x1b[1\x18x"), ["X:18", "P:x"]);
        // Too many parameters: the sequence is dropped.
        let mut s = b"\x1b[".to_vec();
        for _ in 0..40 {
            s.extend_from_slice(b"1;");
        }
        s.extend_from_slice(b"mz");
        assert_eq!(run(&s), ["P:z"]);
    }

    #[test]
    fn esc() {
        assert_eq!(run(b"\x1b(0\x1b7\x1bM"), ["E:(0", "E:7", "E:M"]);
        assert_eq!(run(b"\x1b#8"), ["E:#8"]);
    }

    #[test]
    fn c1_controls() {
        // CSI as U+009B, then IND as U+0084.
        assert_eq!(run("\u{9b}2Jx\u{84}".as_bytes()), ["C:;2J", "P:x", "X:84"]);
        assert_eq!(run("\u{9d}0;t\u{7}".as_bytes()), ["O:0;t:true"]);
    }

    #[test]
    fn osc() {
        assert_eq!(run(b"\x1b]0;title\x07"), ["O:0;title:true"]);
        assert_eq!(
            run(b"\x1b]2;t\xc3\xa9\x1b\\"),
            ["O:2;t\u{e9}:false", "E:\\"]
        );
        assert_eq!(run(b"\x1b]2;a\x18b"), ["X:18", "P:b"]);
        assert_eq!(run(b"\x1b]2;a\x03b\x07"), ["O:2;ab:true"]);
        assert_eq!(
            run(b"\x1b]1337;File=:AAAA\x07"),
            ["S:Osc:1337;File=:AAAA:false"]
        );
        assert_eq!(run(b"\x1b]1337\x07"), ["S:Osc:1337:false"]);
    }

    #[test]
    fn dcs_apc() {
        assert_eq!(run(b"\x1bP$qm\x1b\\"), ["D:$q:m", "E:\\"]);
        assert_eq!(
            run(b"\x1b_Gf=24;AAAA\x1b\\"),
            ["S:Apc:Gf=24;AAAA:false", "E:\\"]
        );
        assert_eq!(run(b"\x1b_Hx\x1b\\"), ["A:Hx", "E:\\"]);
        assert_eq!(run(b"\x1bXsos\x1b\\a"), ["E:\\", "P:a"]);
        assert_eq!(run(b"\x1b_Gabc\x18"), ["S:Apc:Gabc:true", "X:18"]);
    }

    #[test]
    fn string_limit() {
        let mut p = Parser::new();
        p.set_max_string_len(100);
        let mut log = Log::default();
        let mut s = b"\x1b]2;".to_vec();
        s.extend(std::iter::repeat_n(b'x', 1000));
        s.extend_from_slice(b"\x07ok");
        p.advance(&mut log, &s);
        assert_eq!(log.out, ["P:ok"]);
    }

    /// An OSC 52 store of `encoded` bytes of payload, sent in 1 MiB reads.
    fn clipboard_store(p: &mut Parser, log: &mut Log, encoded: usize) {
        p.advance(log, b"\x1b]52;c;");
        let chunk = vec![b'A'; 1 << 20];
        let mut left = encoded;
        while left > 0 {
            let n = left.min(chunk.len());
            p.advance(log, &chunk[..n]);
            left -= n;
        }
        p.advance(log, b"\x07ok");
    }

    #[test]
    fn clipboard_strings_may_be_longer_than_others() {
        let mut p = Parser::new();
        p.set_max_string_len(1 << 20);
        // Other strings keep the general limit.
        let mut log = Log::default();
        let mut s = b"\x1b]2;".to_vec();
        s.extend(std::iter::repeat_n(b'x', 2 << 20));
        s.extend_from_slice(b"\x07ok");
        p.advance(&mut log, &s);
        assert_eq!(log.out, ["P:ok"]);
        // OSC 52 of 20 MB comes through whole.
        let mut log = Log::default();
        clipboard_store(&mut p, &mut log, 20 << 20);
        assert_eq!(log.out.len(), 2, "{:?}", log.out.last());
        assert!(log.out[0].starts_with("O:52;c;AAAA"));
        assert_eq!(log.out[0].len(), "O:52;c;".len() + (20 << 20) + ":true".len());
        assert_eq!(log.out[1], "P:ok");
    }

    /// Takes a few seconds in a debug build: run with `--ignored`.
    #[test]
    #[ignore]
    fn clipboard_strings_past_the_limit_are_dropped() {
        let mut p = Parser::new();
        let mut log = Log::default();
        p.advance(&mut log, b"\x1b]52;c;");
        let chunk = vec![b'A'; 1 << 20];
        let mut peak = 0;
        for _ in 0..300 {
            p.advance(&mut log, &chunk);
            peak = peak.max(p.string.capacity());
        }
        p.advance(&mut log, b"\x07ok");
        assert_eq!(log.out, ["P:ok"]);
        assert!(peak <= MAX_CLIPBOARD_STRING, "buffered {peak} bytes");
        assert_eq!(p.string.capacity(), 0);
    }

    #[test]
    fn garbage_never_panics() {
        let mut seed = 0x1234_5678_u64;
        let mut p = Parser::new();
        let mut log = Log::default();
        for _ in 0..2000 {
            let mut buf = [0u8; 64];
            for b in buf.iter_mut() {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                *b = seed as u8;
            }
            p.advance(&mut log, &buf);
            log.out.clear();
        }
    }
}
