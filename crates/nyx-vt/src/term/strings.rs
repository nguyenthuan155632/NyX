//! OSC, DCS and APC strings, image payload routing, and the parser hookup.

use crate::cell::Hyperlink;
use crate::color::{DynamicColor, format_color_spec, parse_color_spec};
use crate::event::{
    ClipboardKind, EDITOR_VIEW_VAR, Event, PROGRAM_STATUS_MAX, Terminator, USER_VAR_NAME_MAX, USER_VAR_PENDING_MAX, USER_VAR_VALUE_MAX,
};
use crate::graphics::{GraphicsCommand, GraphicsContext, GraphicsProtocol, Placement};
use crate::grid::SemanticMark;
use crate::modes::TermMode;
use crate::parser::{Actor, Sequence, StringKind, StringMode};

use super::{StreamTarget, Terminal};

/// Longest non-image OSC 1337 kept (e.g. `CurrentDir=`, `SetUserVar=`).
const OSC1337_MAX: usize = 64 * 1024;
/// Bytes needed to tell an iTerm2 image from other OSC 1337 commands.
const OSC1337_SNIFF: usize = "1337;MultipartFile=".len();

impl Actor for Terminal {
    #[inline]
    fn print_ascii(&mut self, bytes: &[u8]) {
        self.print_ascii_run(bytes);
        self.rep_ready = true;
    }

    #[inline]
    fn print_chars(&mut self, chars: &[char]) {
        Terminal::print_chars(self, chars);
        self.rep_ready = true;
    }

    fn execute(&mut self, byte: u8) {
        self.rep_ready = false;
        self.execute_control(byte);
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], final_byte: u8) {
        self.rep_ready = false;
        self.esc(intermediates, final_byte);
    }

    fn csi_dispatch(&mut self, seq: &Sequence) {
        self.csi(seq);
        self.rep_ready = false;
    }

    fn string_mode(&mut self, kind: StringKind, head: &[u8], dcs: Option<&Sequence>) -> StringMode {
        self.rep_ready = false;
        match kind {
            StringKind::Osc if head == b"1337" => StringMode::Stream,
            // Nothing to do with a clipboard string: not kept, however long.
            StringKind::Osc if head == b"52" && !self.config.allow_clipboard_write && !self.config.allow_clipboard_read => {
                StringMode::Discard
            }
            StringKind::Osc => StringMode::Buffer,
            StringKind::Apc if head == b"G" && self.graphics.is_some() => StringMode::Stream,
            StringKind::Apc => StringMode::Discard,
            StringKind::Dcs => {
                let Some(seq) = dcs else {
                    return StringMode::Discard;
                };
                match (seq.private, seq.intermediates(), seq.final_byte) {
                    (0, b"$", b'q') | (0, b"+", b'q') => StringMode::Buffer,
                    (0, [], b'q') if self.graphics.is_some() => {
                        self.dcs_params = seq.params.as_slice().to_vec();
                        StringMode::Stream
                    }
                    _ => StringMode::Discard,
                }
            }
        }
    }

    fn osc_dispatch(&mut self, data: &[u8], bel: bool) {
        self.osc(data, if bel { Terminator::Bel } else { Terminator::St });
    }

    fn dcs_dispatch(&mut self, seq: &Sequence, data: &[u8]) {
        match seq.intermediates() {
            b"$" => self.decrqss(data),
            b"+" => self.xtgettcap(data),
            _ => {}
        }
    }

    fn apc_dispatch(&mut self, _data: &[u8]) {}

    fn stream_data(&mut self, kind: StringKind, data: &[u8]) {
        match kind {
            StringKind::Apc => {
                let mut data = data;
                if self.stream == StreamTarget::None {
                    // The first piece starts with the `G` that selected us.
                    self.begin_graphics(GraphicsProtocol::Kitty, Vec::new());
                    data = data.get(1..).unwrap_or(&[]);
                }
                self.graphics_data(data);
            }
            StringKind::Dcs => {
                if self.stream == StreamTarget::None {
                    let params = std::mem::take(&mut self.dcs_params);
                    self.begin_graphics(GraphicsProtocol::Sixel, params);
                }
                self.graphics_data(data);
            }
            StringKind::Osc => self.osc1337_data(data),
        }
    }

    fn stream_end(&mut self, _kind: StringKind, aborted: bool) {
        match self.stream {
            StreamTarget::Graphics => self.end_graphics(aborted),
            StreamTarget::Osc1337Sniff | StreamTarget::Osc1337 => {
                if !aborted {
                    let mut buf = std::mem::take(&mut self.stream_buf);
                    if self.stream == StreamTarget::Osc1337Sniff && is_iterm_image(&buf) {
                        if self.graphics.is_some() {
                            self.begin_graphics(GraphicsProtocol::Iterm2, Vec::new());
                            self.graphics_data(&buf[5..]);
                            self.end_graphics(false);
                        }
                    } else {
                        self.osc1337(&buf);
                    }
                    buf.clear();
                    self.stream_buf = buf;
                }
            }
            StreamTarget::Discard | StreamTarget::None => {}
        }
        self.stream = StreamTarget::None;
        self.stream_buf.clear();
    }
}

fn is_iterm_image(buf: &[u8]) -> bool {
    let rest = buf.strip_prefix(b"1337;").unwrap_or(&[]);
    rest.starts_with(b"File=")
        || rest.starts_with(b"MultipartFile=")
        || rest.starts_with(b"FilePart=")
}

impl Terminal {
    // ----- graphics streams ---------------------------------------------

    fn begin_graphics(&mut self, protocol: GraphicsProtocol, dcs_params: Vec<u16>) {
        let c = &self.scr().cursor;
        let ctx = GraphicsContext {
            cursor: (c.x, c.y),
            cols: self.cols,
            lines: self.lines,
            cell_px: self.cell_px,
            alt_screen: self.active == 1,
            alt_screen_clears: self.alt_clears,
            dcs_params,
        };
        match self.graphics.as_mut() {
            Some(h) => {
                h.begin(protocol, &ctx);
                self.stream = StreamTarget::Graphics;
            }
            None => self.stream = StreamTarget::Discard,
        }
    }

    fn graphics_data(&mut self, data: &[u8]) {
        if self.stream == StreamTarget::Graphics
            && let Some(h) = self.graphics.as_mut()
        {
            h.data(data);
        }
    }

    fn end_graphics(&mut self, aborted: bool) {
        let mut cmds = Vec::new();
        if let Some(h) = self.graphics.as_mut() {
            h.end(aborted, &mut cmds);
        }
        self.stream = StreamTarget::None;
        for cmd in cmds {
            self.apply_graphics(cmd);
        }
    }

    /// Carry out one handler command.
    pub fn apply_graphics(&mut self, cmd: GraphicsCommand) {
        match cmd {
            GraphicsCommand::Place {
                image_id,
                placement_id,
                cols,
                rows,
                offset_px,
                z,
                move_cursor,
            } => {
                let (x, y) = {
                    let c = &self.scr().cursor;
                    (c.x, c.y)
                };
                let line = self.scr().grid.scrolled() + y as u64;
                self.scr_mut().placements.add(Placement {
                    image_id,
                    placement_id,
                    line,
                    col: x as u16,
                    cols,
                    rows,
                    clip_top: 0,
                    clip_bottom: 0,
                    offset_px,
                    z,
                });
                if move_cursor {
                    // Down to the image's last row (scrolling as needed),
                    // then just past its right edge.
                    for _ in 1..rows.max(1) {
                        self.index();
                    }
                    let cols_total = self.cols;
                    let c = &mut self.scr_mut().cursor;
                    let nx = x + cols as usize;
                    if nx >= cols_total {
                        c.x = cols_total - 1;
                        c.pending_wrap = true;
                    } else {
                        c.x = nx;
                    }
                }
                self.full_damage = true;
            }
            GraphicsCommand::PlaceAt {
                image_id,
                placement_id,
                col,
                line,
                cols,
                rows,
                z,
            } => {
                let abs = self.scr().grid.scrolled() + line as u64;
                self.scr_mut().placements.add(Placement {
                    image_id,
                    placement_id,
                    line: abs,
                    col,
                    cols,
                    rows,
                    clip_top: 0,
                    clip_bottom: 0,
                    offset_px: (0, 0),
                    z,
                });
                self.full_damage = true;
            }
            GraphicsCommand::Delete(target) => {
                let top = self.scr().grid.scrolled();
                self.scr_mut().placements.delete(target, top);
                self.full_damage = true;
            }
            GraphicsCommand::Reply(bytes) => self.replies.extend_from_slice(&bytes),
        }
    }

    /// OSC 1337: images go to the graphics handler, the rest is buffered.
    fn osc1337_data(&mut self, data: &[u8]) {
        match self.stream {
            StreamTarget::None => {
                self.stream = StreamTarget::Osc1337Sniff;
                self.stream_buf.clear();
                self.osc1337_data(data);
            }
            StreamTarget::Osc1337Sniff => {
                self.stream_buf.extend_from_slice(data);
                if self.stream_buf.len() >= OSC1337_SNIFF {
                    let buf = std::mem::take(&mut self.stream_buf);
                    if is_iterm_image(&buf) {
                        self.begin_graphics(GraphicsProtocol::Iterm2, Vec::new());
                        self.graphics_data(&buf[5..]);
                    } else {
                        self.stream = StreamTarget::Osc1337;
                        self.stream_buf = buf;
                        if self.stream_buf.len() > OSC1337_MAX {
                            self.stream = StreamTarget::Discard;
                            self.stream_buf.clear();
                        }
                    }
                }
            }
            StreamTarget::Osc1337 => {
                if self.stream_buf.len() + data.len() > OSC1337_MAX {
                    self.stream = StreamTarget::Discard;
                    self.stream_buf.clear();
                } else {
                    self.stream_buf.extend_from_slice(data);
                }
            }
            StreamTarget::Graphics => self.graphics_data(data),
            StreamTarget::Discard => {}
        }
    }

    /// Non-image OSC 1337 commands.
    fn osc1337(&mut self, data: &[u8]) {
        let Some(rest) = data.strip_prefix(b"1337;") else {
            return;
        };
        if let Some(dir) = rest.strip_prefix(b"CurrentDir=") {
            let dir = String::from_utf8_lossy(dir).into_owned();
            if !dir.is_empty() {
                self.cwd = Some(dir.clone());
                self.events.push(Event::CwdChanged(dir));
            }
        } else if let Some(var) = rest.strip_prefix(b"SetUserVar=") {
            self.set_user_var(var);
        }
    }

    /// `SetUserVar=<name>=<base64 value>`.
    fn set_user_var(&mut self, var: &[u8]) {
        let mut it = var.splitn(2, |&b| b == b'=');
        let (Some(name), Some(value)) = (it.next(), it.next()) else {
            return;
        };
        if name == EDITOR_VIEW_VAR.as_bytes() {
            // One that cannot be read says nothing, and the last is over.
            self.editor_view = None;
        }
        // Base64 grows the text by a third; check before decoding.
        if name.is_empty()
            || name.len() > USER_VAR_NAME_MAX
            || value.len() > USER_VAR_VALUE_MAX.div_ceil(3) * 4 + 8
        {
            return;
        }
        let (Ok(name), Some(value)) = (std::str::from_utf8(name), crate::base64::decode(value))
        else {
            return;
        };
        let Ok(value) = String::from_utf8(value) else {
            return;
        };
        if value.len() > USER_VAR_VALUE_MAX {
            return;
        }
        if name == EDITOR_VIEW_VAR {
            self.editor_view = Some(value);
            return;
        }
        // Keep only the newest value of a name, and only so many names,
        // so a flood between two drains cannot grow the queue.
        let pending = self
            .events
            .iter()
            .position(|e| matches!(e, Event::UserVar { name: n, .. } if n == name));
        if let Some(i) = pending {
            self.events.remove(i);
        } else if self
            .events
            .iter()
            .filter(|e| matches!(e, Event::UserVar { .. }))
            .count()
            >= USER_VAR_PENDING_MAX
        {
            return;
        }
        self.events.push(Event::UserVar {
            name: name.to_string(),
            value,
        });
    }

    // ----- OSC ----------------------------------------------------------

    fn osc(&mut self, data: &[u8], term: Terminator) {
        let mut parts = data.splitn(2, |&b| b == b';');
        let num = parts.next().unwrap_or(&[]);
        let rest = parts.next();
        let Some(num) = std::str::from_utf8(num)
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            return;
        };
        match (num, rest) {
            (0 | 2, Some(t)) => {
                let title = String::from_utf8_lossy(t).trim().to_string();
                // An empty title resets it (as documented on `Event::ResetTitle`).
                self.set_title((!title.is_empty()).then_some(title));
            }
            (1, Some(t)) => {
                let name = String::from_utf8_lossy(t).trim().to_string();
                self.events.push(Event::IconName(name));
            }
            (4, Some(r)) => self.osc_palette(r, term),
            (7, Some(r)) => self.osc_cwd(r),
            (8, Some(r)) => self.osc_hyperlink(r),
            (9, Some(r)) => {
                // `9;4;...` is a progress report (ConEmu), not a notification.
                if !r.starts_with(b"4;") {
                    let body = String::from_utf8_lossy(r).into_owned();
                    self.events.push(Event::Notification {
                        title: String::new(),
                        body,
                    });
                }
            }
            (10..=12, Some(r)) => self.osc_dynamic(num, r, term),
            (52, Some(r)) => self.osc_clipboard(r, term),
            (104, r) => {
                match r {
                    None | Some(b"") => self.palette.reset_all_indexed(),
                    Some(r) => {
                        for idx in r.split(|&b| b == b';') {
                            if let Some(i) = parse_index(idx) {
                                self.palette.set_indexed(i, None);
                            }
                        }
                    }
                }
                self.colors_changed();
            }
            (110, _) => {
                self.palette.set_dynamic(DynamicColor::Foreground, None);
                self.colors_changed();
            }
            (111, _) => {
                self.palette.set_dynamic(DynamicColor::Background, None);
                self.colors_changed();
            }
            (112, _) => {
                self.palette.set_dynamic(DynamicColor::Cursor, None);
                self.colors_changed();
            }
            (133, Some(r)) => self.osc_semantic(r),
            (777, Some(r)) => {
                let mut it = r.splitn(3, |&b| b == b';');
                if it.next() == Some(b"notify") {
                    let title = String::from_utf8_lossy(it.next().unwrap_or(&[])).into_owned();
                    let body = String::from_utf8_lossy(it.next().unwrap_or(&[])).into_owned();
                    self.events.push(Event::Notification { title, body });
                }
            }
            (7501, Some(r)) => self.osc_program_status(r),
            _ => {}
        }
    }

    /// Only the newest counts, so a flood of them cannot grow the queue.
    fn osc_program_status(&mut self, text: &[u8]) {
        let text = std::str::from_utf8(text).ok().filter(|text| !text.is_empty() && text.len() <= PROGRAM_STATUS_MAX && !text.contains(char::is_control));
        let Some(text) = text else { return };
        self.events.retain(|event| !matches!(event, Event::ProgramStatus(_)));
        self.events.push(Event::ProgramStatus(text.into()));
    }

    fn colors_changed(&mut self) {
        self.full_damage = true;
        self.events.push(Event::ColorsChanged);
    }

    fn osc_palette(&mut self, r: &[u8], term: Terminator) {
        let fields: Vec<&[u8]> = r.split(|&b| b == b';').collect();
        let mut changed = false;
        for pair in fields.chunks(2) {
            let [idx, spec] = pair else { break };
            let Some(i) = parse_index(idx) else { continue };
            if *spec == b"?" {
                let c = self.palette.indexed(i);
                let s = format!("\x1b]4;{i};{}{}", format_color_spec(c), term.as_str());
                self.replies.extend_from_slice(s.as_bytes());
            } else if let Some(c) = parse_color_spec(spec) {
                self.palette.set_indexed(i, Some(c));
                changed = true;
            }
        }
        if changed {
            self.colors_changed();
        }
    }

    fn osc_dynamic(&mut self, first: u32, r: &[u8], term: Terminator) {
        let mut changed = false;
        for (code, spec) in (first..).zip(r.split(|&b| b == b';')) {
            let which = match code {
                10 => DynamicColor::Foreground,
                11 => DynamicColor::Background,
                12 => DynamicColor::Cursor,
                _ => break,
            };
            if spec == b"?" {
                let c = self.palette.dynamic(which);
                let s = format!("\x1b]{code};{}{}", format_color_spec(c), term.as_str());
                self.replies.extend_from_slice(s.as_bytes());
            } else if let Some(c) = parse_color_spec(spec) {
                self.palette.set_dynamic(which, Some(c));
                changed = true;
            }
        }
        if changed {
            self.colors_changed();
        }
    }

    fn osc_cwd(&mut self, r: &[u8]) {
        let s = String::from_utf8_lossy(r);
        // file://host/path, with the path percent-encoded.
        let path = match s.strip_prefix("file://") {
            Some(rest) => match rest.find('/') {
                Some(i) => &rest[i..],
                None => return,
            },
            None if s.starts_with('/') => &s[..],
            None => return,
        };
        let path = percent_decode(path);
        if path.is_empty() {
            return;
        }
        self.cwd = Some(path.clone());
        self.events.push(Event::CwdChanged(path));
    }

    fn osc_hyperlink(&mut self, r: &[u8]) {
        let mut it = r.splitn(2, |&b| b == b';');
        let params = it.next().unwrap_or(&[]);
        let Some(uri) = it.next() else {
            return;
        };
        if uri.is_empty() {
            self.set_hyperlink(None);
            return;
        }
        let id = params
            .split(|&b| b == b':')
            .find_map(|kv| kv.strip_prefix(b"id="))
            .map(|v| String::from_utf8_lossy(v).into_owned());
        let uri = String::from_utf8_lossy(uri).into_owned();
        self.set_hyperlink(Some(Hyperlink { id, uri }));
    }

    fn osc_clipboard(&mut self, r: &[u8], term: Terminator) {
        let mut it = r.splitn(2, |&b| b == b';');
        let sel = it.next().unwrap_or(&[]);
        let Some(data) = it.next() else {
            return;
        };
        let kind = ClipboardKind::from_byte(sel.first().copied().unwrap_or(b'c'));
        if data == b"?" {
            if self.config.allow_clipboard_read {
                self.events.push(Event::ClipboardLoad {
                    clipboard: kind,
                    terminator: term,
                });
            }
            return;
        }
        if !self.config.allow_clipboard_write {
            return;
        }
        if let Some(bytes) = crate::base64::decode(data)
            && let Ok(text) = String::from_utf8(bytes)
        {
            self.events.push(Event::ClipboardStore {
                clipboard: kind,
                text,
            });
        }
    }

    fn osc_semantic(&mut self, r: &[u8]) {
        let mut it = r.split(|&b| b == b';');
        let mark = match it.next() {
            Some(b"A") => {
                // The shell is back at its prompt: no editor runs.
                self.mode.remove(TermMode::EDITOR);
                self.prompt_open = true;
                // Whether it redraws the prompt for a new width.
                self.prompt_redraw = super::PromptRedraw::All;
                for opt in it.by_ref() {
                    match opt {
                        b"redraw=0" => self.prompt_redraw = super::PromptRedraw::Off,
                        b"redraw=last" => self.prompt_redraw = super::PromptRedraw::Last,
                        _ => {}
                    }
                }
                SemanticMark::PromptStart
            }
            Some(b"B") => SemanticMark::InputStart,
            Some(b"C") => {
                // A command starts or ends: whatever editor ran before is
                // gone (a shell integration may send only C and D).
                self.mode.remove(TermMode::EDITOR);
                if self.prompt_open {
                    self.finish_prompt(false);
                }
                self.prompt_open = false;
                self.command_marks = true;
                let abs_row = self.scr().grid.scrolled() + self.scr().cursor.y as u64;
                self.events.push(Event::CommandStarted { abs_row });
                SemanticMark::OutputStart
            }
            Some(b"D") => {
                let exit = it
                    .next()
                    .and_then(|v| std::str::from_utf8(v).ok())
                    .and_then(|v| v.parse::<i32>().ok());
                self.mode.remove(TermMode::EDITOR);
                // Right after a prompt, with a shell that marks command
                // starts, no command ran (an empty line, ^C): the prompt is
                // finished. Without those marks (a shell that sends none, or
                // one that has run no command yet) the rows since the prompt
                // may be a command's output: only the prompt's first lines
                // are taken.
                if self.prompt_open {
                    self.finish_prompt(!self.command_marks);
                }
                self.prompt_open = false;
                self.events.push(Event::CommandFinished { exit });
                SemanticMark::CommandEnd(exit)
            }
            _ => return,
        };
        let y = self.scr().cursor.y;
        let row = self.scr_mut().grid.row_mut(y);
        // A prompt start is the most useful mark to keep on a row. A command
        // end replaces an output start: a command without output leaves both
        // on the row its next prompt is drawn on, and the end says so.
        let replace = match mark {
            SemanticMark::PromptStart => true,
            SemanticMark::CommandEnd(_) => {
                matches!(row.mark, SemanticMark::None | SemanticMark::OutputStart)
            }
            _ => row.mark == SemanticMark::None,
        };
        if replace {
            row.mark = mark;
        }
    }

    // ----- DCS ----------------------------------------------------------

    fn decrqss(&mut self, data: &[u8]) {
        let pen = &self.scr().cursor.pen;
        let body = match data {
            b"m" => Some(format!("{}m", sgr_string(pen))),
            b"r" => Some(format!("{};{}r", self.top + 1, self.bottom)),
            b" q" => {
                let shape = self.cursor_shape.unwrap_or(self.config.cursor_shape);
                let blink = self.cursor_blink.unwrap_or(self.config.cursor_blinking);
                let n = match shape {
                    super::CursorShape::Underline => 3,
                    super::CursorShape::Beam => 5,
                    _ => 1,
                } + u8::from(!blink);
                Some(format!("{n} q"))
            }
            b"\"q" => Some("0\"q".to_string()),
            b"\"p" => Some("62;1\"p".to_string()),
            _ => None,
        };
        let s = match body {
            Some(b) => format!("\x1bP1$r{b}\x1b\\"),
            None => "\x1bP0$r\x1b\\".to_string(),
        };
        self.replies.extend_from_slice(s.as_bytes());
    }

    fn xtgettcap(&mut self, data: &[u8]) {
        for name_hex in data.split(|&b| b == b';') {
            let Some(name) = hex_decode(name_hex) else {
                self.replies.extend_from_slice(b"\x1bP0+r\x1b\\");
                continue;
            };
            let value = match name.as_slice() {
                b"TN" | b"name" => Some("xterm-256color"),
                b"Co" | b"colors" => Some("256"),
                b"RGB" => Some("8/8/8"),
                _ => None,
            };
            let s = match value {
                Some(v) => format!(
                    "\x1bP1+r{}={}\x1b\\",
                    String::from_utf8_lossy(name_hex),
                    hex_encode(v.as_bytes())
                ),
                None => format!("\x1bP0+r{}\x1b\\", String::from_utf8_lossy(name_hex)),
            };
            self.replies.extend_from_slice(s.as_bytes());
        }
    }
}

fn parse_index(s: &[u8]) -> Option<u8> {
    std::str::from_utf8(s).ok()?.trim().parse::<u8>().ok()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex_val(b[i + 1]), hex_val(b[i + 2]))
        {
            out.push(h << 4 | l);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn hex_decode(s: &[u8]) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    s.chunks(2)
        .map(|p| Some(hex_val(p[0])? << 4 | hex_val(p[1])?))
        .collect()
}

fn hex_encode(s: &[u8]) -> String {
    s.iter().map(|b| format!("{b:02X}")).collect()
}

/// The SGR parameters that recreate a pen (for DECRQSS).
fn sgr_string(pen: &super::Pen) -> String {
    use crate::cell::{Flags, UnderlineStyle};
    use crate::color::ColorKind;
    let mut p: Vec<String> = vec!["0".into()];
    let f = pen.flags;
    for (flag, code) in [
        (Flags::BOLD, "1"),
        (Flags::DIM, "2"),
        (Flags::ITALIC, "3"),
        (Flags::BLINK, "5"),
        (Flags::INVERSE, "7"),
        (Flags::HIDDEN, "8"),
        (Flags::STRIKE, "9"),
        (Flags::OVERLINE, "53"),
    ] {
        if f.contains(flag) {
            p.push(code.into());
        }
    }
    match f.underline() {
        UnderlineStyle::None => {}
        UnderlineStyle::Single => p.push("4".into()),
        s => p.push(format!("4:{}", s as u8)),
    }
    let color = |c: crate::color::Color, base: u8, ext: u8| -> Option<String> {
        match c.kind() {
            ColorKind::Default => None,
            ColorKind::Indexed(i) if i < 8 => Some(format!("{}", base + i)),
            ColorKind::Indexed(i) if i < 16 => Some(format!("{}", base + 60 + i - 8)),
            ColorKind::Indexed(i) => Some(format!("{ext}:5:{i}")),
            ColorKind::Rgb(c) => Some(format!("{ext}:2::{}:{}:{}", c.r, c.g, c.b)),
        }
    };
    p.extend(color(pen.fg, 30, 38));
    p.extend(color(pen.bg, 40, 48));
    if let Some(u) = pen.underline_color {
        match u.kind() {
            ColorKind::Indexed(i) => p.push(format!("58:5:{i}")),
            ColorKind::Rgb(c) => p.push(format!("58:2::{}:{}:{}", c.r, c.g, c.b)),
            ColorKind::Default => {}
        }
    }
    p.join(";")
}
