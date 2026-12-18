//! Control data of kitty graphics protocol commands (`ESC _ G <control> ; <payload> ESC \`).

/// One parsed command. Absent keys keep kitty's defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// `a`: t transmit, T transmit and display, p put, d delete, q query.
    pub action: u8,
    /// `q`: 1 suppresses OK replies, 2 suppresses errors too.
    pub quiet: u32,
    /// `f`: 24 RGB, 32 RGBA, 100 PNG.
    pub format: u32,
    /// `t`: d direct, f file, t temporary file, s shared memory.
    pub medium: u8,
    /// `o`: z for zlib.
    pub compression: u8,
    /// `m`: more chunks follow.
    pub more: bool,
    /// `s`, `v`: pixel size of raw data.
    pub width: u32,
    pub height: u32,
    /// `S`, `O`: bytes to read from a file and where to start.
    pub size: u32,
    pub offset: u32,
    /// `i`, `I`, `p`.
    pub id: u32,
    pub number: u32,
    pub placement: u32,
    /// `x`, `y`, `w`, `h`: source rectangle in pixels.
    pub src_x: u32,
    pub src_y: u32,
    pub src_w: u32,
    pub src_h: u32,
    /// `X`, `Y`: offset within the first cell in pixels.
    pub x_off: u32,
    pub y_off: u32,
    /// `c`, `r`: display size in cells.
    pub cols: u32,
    pub rows: u32,
    /// `C`: 1 keeps the cursor where it is.
    pub cursor_movement: u32,
    /// `z`.
    pub z: i32,
    /// `U`: 1 makes a virtual placement, shown by Unicode placeholder cells.
    pub unicode: u32,
    /// `d`: what to delete.
    pub delete: u8,
    /// `P`, `Q`: relative placement parent (unsupported).
    pub parent: u32,
    /// Keys present in the control data, as bits of `key_bit`.
    pub keys: u64,
}

impl Default for Command {
    fn default() -> Self {
        Self {
            action: b't',
            quiet: 0,
            format: 32,
            medium: b'd',
            compression: 0,
            more: false,
            width: 0,
            height: 0,
            size: 0,
            offset: 0,
            id: 0,
            number: 0,
            placement: 0,
            src_x: 0,
            src_y: 0,
            src_w: 0,
            src_h: 0,
            x_off: 0,
            y_off: 0,
            cols: 0,
            rows: 0,
            cursor_movement: 0,
            z: 0,
            unicode: 0,
            delete: b'a',
            parent: 0,
            keys: 0,
        }
    }
}

pub fn key_bit(key: u8) -> u64 {
    match key {
        b'a'..=b'z' => 1 << (key - b'a'),
        b'A'..=b'Z' => 1 << (26 + key - b'A'),
        _ => 0,
    }
}

impl Command {
    pub fn has(&self, key: u8) -> bool {
        self.keys & key_bit(key) != 0
    }

    /// Parses `key=value,key=value`. Unknown keys are ignored.
    pub fn parse(control: &[u8]) -> Result<Self, String> {
        let mut cmd = Command::default();
        for item in control.split(|&b| b == b',') {
            if item.is_empty() {
                continue;
            }
            let (&key, rest) = item.split_first().unwrap_or((&0, &[]));
            let value = match rest.split_first() {
                Some((b'=', value)) => value,
                _ => return Err(format!("EINVAL:malformed key {}", key as char)),
            };
            let num = || parse_u32(value).ok_or_else(|| format!("EINVAL:bad value for {}", key as char));
            let ch = || match value {
                [c] => Ok(*c),
                _ => Err(format!("EINVAL:bad value for {}", key as char)),
            };
            match key {
                b'a' => cmd.action = ch()?,
                b'q' => cmd.quiet = num()?,
                b'f' => cmd.format = num()?,
                b't' => cmd.medium = ch()?,
                b'o' => cmd.compression = ch()?,
                b'm' => cmd.more = num()? == 1,
                b's' => cmd.width = num()?,
                b'v' => cmd.height = num()?,
                b'S' => cmd.size = num()?,
                b'O' => cmd.offset = num()?,
                b'i' => cmd.id = num()?,
                b'I' => cmd.number = num()?,
                b'p' => cmd.placement = num()?,
                b'x' => cmd.src_x = num()?,
                b'y' => cmd.src_y = num()?,
                b'w' => cmd.src_w = num()?,
                b'h' => cmd.src_h = num()?,
                b'X' => cmd.x_off = num()?,
                b'Y' => cmd.y_off = num()?,
                b'c' => cmd.cols = num()?,
                b'r' => cmd.rows = num()?,
                b'C' => cmd.cursor_movement = num()?,
                b'z' => {
                    cmd.z = parse_i32(value)
                        .ok_or_else(|| "EINVAL:bad value for z".to_string())?
                },
                b'U' => cmd.unicode = num()?,
                b'd' => cmd.delete = ch()?,
                b'P' | b'Q' => cmd.parent = num()?,
                _ => continue,
            }
            cmd.keys |= key_bit(key);
        }
        Ok(cmd)
    }

    /// `i=..,I=..,p=..` for a reply, empty when the client gave no id.
    pub fn reply_keys(&self, id: u32) -> String {
        let mut keys = String::new();
        if id != 0 {
            keys.push_str(&format!("i={id}"));
        }
        if self.number != 0 {
            if !keys.is_empty() {
                keys.push(',');
            }
            keys.push_str(&format!("I={}", self.number));
        }
        if self.placement != 0 && !keys.is_empty() {
            keys.push_str(&format!(",p={}", self.placement));
        }
        keys
    }
}

fn parse_u32(v: &[u8]) -> Option<u32> {
    if v.is_empty() || v.len() > 10 || !v.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(v).ok()?.parse().ok()
}

fn parse_i32(v: &[u8]) -> Option<i32> {
    if v.is_empty() || v.len() > 11 {
        return None;
    }
    std::str::from_utf8(v).ok()?.parse().ok()
}
