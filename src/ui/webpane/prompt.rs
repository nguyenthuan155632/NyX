use super::*;

// The prompt ----------------------------------------------------------------

/// A prompt laid out for a width, from its own top left corner.
#[derive(Default)]
pub(super) struct Sheet {
    pub(super) h: f32,
    boxes: Vec<Rect>,
    rules: Vec<Rect>,
    /// Left edge, middle, text and room.
    texts: Vec<(f32, f32, Runs, f32)>,
    buttons: Vec<(Rect, Button)>,
    /// Part of what is asked about is left out: it can only be refused.
    cut: bool,
}

/// How much of what is long a prompt shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Amount {
    /// All of it, given up past `cap` lines, which no pane this high holds.
    /// `split`: each part of an address's query starts a line.
    Whole { cap: usize, split: bool },
    /// About this many lines, and a word on what is left out.
    Cut(usize),
}

impl Amount {
    /// Lines of an address, `most` of them when it is cut, and whether its
    /// query is split.
    fn address(self, most: usize) -> (usize, bool) {
        match self {
            Amount::Whole { cap, split } => (cap, split),
            Amount::Cut(lines) => (lines.min(most), false),
        }
    }
}

/// What a prompt says, line by line.
struct Says {
    lines: Vec<(&'static str, Value)>,
    /// What to do about the part left out, if any is.
    cut: Option<&'static str>,
}

/// The value of one line of a prompt.
enum Value {
    Lines(Vec<Runs>),
    /// An address in a box, with notes under it.
    Boxed(Vec<Runs>, Vec<Runs>),
}

/// The prompt in `w`, whole if it goes in `max_h`. Else fewer lines of what
/// is long, and in a pane too short even for those only a word on that; then
/// the only button is the one that refuses, as nobody should allow what they
/// cannot read. `None` when not even that fits, or no words would.
pub(super) fn prompt_sheet(ui: &mut Ui, w: f32, max_h: f32, prompt: &Prompt, who: (&str, bool), narrow: bool) -> Option<Sheet> {
    if w < 90.0 * ui.s {
        return None;
    }
    let s = ui.s;
    let cap = (max_h / (18.0 * s)).max(0.0) as usize + 1;
    for split in [true, false] {
        let sheet = full_sheet(ui, w, prompt, who, narrow, Amount::Whole { cap, split });
        if !sheet.cut && sheet.h <= max_h {
            return Some(sheet);
        }
    }
    for lines in (LEAST_LINES..=FORM_LINES).rev() {
        let sheet = full_sheet(ui, w, prompt, who, narrow, Amount::Cut(lines));
        if sheet.h <= max_h {
            return Some(sheet);
        }
    }
    let mut sheet = Sheet { h: 6.0 * s, cut: true, ..Sheet::default() };
    let inner = (w - 30.0 * s).max(0.0);
    let note = vec![("Make this pane bigger to read what is asked".to_string(), (Font::Ui, 13.0 * s, ORANGE))];
    for line in wrap(ui, &note, inner, 3, false).0 {
        sheet.texts.push((15.0 * s, sheet.h + 10.0 * s, line, inner));
        sheet.h += 20.0 * s;
    }
    sheet.h += 4.0 * s;
    sheet.answers(ui, w, &[DENY]);
    sheet.h = (sheet.h + 6.0 * s).ceil();
    (sheet.h <= max_h).then_some(sheet)
}

/// The prompt with `amount` of its long parts. `name`: the agent's;
/// `private`: the page is a private tab's.
fn full_sheet(ui: &mut Ui, w: f32, prompt: &Prompt, (name, private): (&str, bool), narrow: bool, amount: Amount) -> Sheet {
    let s = ui.s;
    let mut sheet = Sheet { h: 13.0 * s, ..Sheet::default() };
    let pad = 15.0 * s;
    let inner = (w - 2.0 * pad).max(0.0);
    let (word, mono) = ((Font::UiMedium, 15.0 * s, TEXT), (Font::MonoBold, 15.0 * 0.94 * s, TEXT));
    let by_agent = |asks: &str| vec![("Let ".into(), word), (clean(name), mono), (asks.into(), word)];
    let title: Runs = match &prompt.ask {
        Ask::Site { .. } => by_agent(" open a new site?"),
        Ask::Submit { .. } => by_agent(" submit this form?"),
        Ask::Password { key: Some(_), .. } => by_agent(" press a key in a password field?"),
        Ask::Password { .. } => by_agent(" type into a password field?"),
        Ask::Download { host, by_page: true, .. } => {
            vec![(keep_end(ui, &clean(host), mono.0, mono.1, inner), mono), (" wants to download this file".into(), word)]
        }
        Ask::Download { .. } => by_agent(" download this file?"),
        Ask::Files { files, .. } if files.len() > 1 => by_agent(" give these files to the site?"),
        Ask::Files { .. } => by_agent(" give this file to the site?"),
        // The page asks, not an agent.
        Ask::Permission { host, what } => vec![(keep_end(ui, &clean(host), mono.0, mono.1, inner), mono), (format!(" wants to {what}"), word)],
    };
    for line in wrap(ui, &title, inner, TITLE_LINES, false).0 {
        sheet.texts.push((pad, sheet.h + 10.0 * s, line, inner));
        sheet.h += 20.0 * s;
    }
    sheet.h += 7.0 * s;

    // The names of the lines on the left, or over their values.
    let column = if narrow { 0.0 } else { 70.0 * s };
    let vw = (inner - column).max(0.0);
    let vx = pad + column;
    let says = values(ui, &prompt.ask, vw, amount);
    for (key, value) in says.lines {
        sheet.h += 3.0 * s;
        let key_w = if narrow { inner } else { 62.0 * s };
        sheet.texts.push((pad, sheet.h + 10.0 * s, vec![(key.into(), (Font::Ui, 13.0 * s, DIM_RAISED))], key_w));
        if narrow {
            sheet.h += 20.0 * s;
        }
        match value {
            Value::Lines(lines) => {
                for line in lines {
                    sheet.texts.push((vx, sheet.h + 10.0 * s, line, vw));
                    sheet.h += 20.0 * s;
                }
            }
            Value::Boxed(lines, notes) => {
                let top = sheet.h;
                let room = (vw - 24.0 * s).max(0.0);
                sheet.h += 6.0 * s;
                for line in lines {
                    sheet.texts.push((vx + 10.0 * s, sheet.h + 9.0 * s, line, room));
                    sheet.h += 18.0 * s;
                }
                sheet.h += 6.0 * s;
                if !notes.is_empty() {
                    sheet.rules.push(Rect::new(vx, sheet.h, vw, ui.hair));
                    sheet.h += 5.0 * s;
                    for note in notes {
                        sheet.texts.push((vx + 10.0 * s, sheet.h + 10.0 * s, note, room));
                        sheet.h += 20.0 * s;
                    }
                    sheet.h += 5.0 * s;
                }
                sheet.boxes.push(Rect::new(vx, top, vw, sheet.h - top));
            }
        }
    }
    sheet.h += 10.0 * s;
    // Nothing is kept of a private tab.
    let always = match prompt.ask {
        Ask::Site { .. } => true,
        Ask::Permission { .. } => !private,
        _ => false,
    };
    let mut answers: &[Button] = if always { &[DENY, ONCE, ALWAYS] } else { &[DENY, ONCE] };
    if let Some(cut) = says.cut {
        sheet.cut = true;
        answers = &[DENY];
        for line in wrap(ui, &vec![(cut.to_string(), (Font::Ui, 13.0 * s, ORANGE))], inner, TITLE_LINES, false).0 {
            sheet.texts.push((pad, sheet.h + 10.0 * s, line, inner));
            sheet.h += 20.0 * s;
        }
        sheet.h += 10.0 * s;
    }
    sheet.answers(ui, w, answers);
    sheet.h = (sheet.h + 13.0 * s).ceil();
    sheet
}

impl Sheet {
    /// The buttons, at the right, on as many rows as they need.
    fn answers(&mut self, ui: &mut Ui, w: f32, buttons: &[Button]) {
        let s = ui.s;
        let (pad, gap, h) = ((15.0 * s).min(w / 2.0), 8.0 * s, BUTTON_H * s);
        let inner = w - 2.0 * pad;
        let mut rows: Vec<(f32, Vec<(f32, Button)>)> = Vec::new();
        for b in buttons {
            let bw = b.width(ui).min(inner);
            match rows.last_mut() {
                Some((used, row)) if *used + gap + bw <= inner => {
                    *used += gap + bw;
                    row.push((bw, *b));
                }
                _ => rows.push((bw, vec![(bw, *b)])),
            }
        }
        for (k, (used, row)) in rows.into_iter().enumerate() {
            if k > 0 {
                self.h += gap;
            }
            let mut x = w - pad - used;
            for (bw, b) in row {
                self.buttons.push((Rect::new(x, self.h, bw, h), b));
                x += bw + gap;
            }
            self.h += h;
        }
    }
}

/// `e7 “Password”`, a very long name cut.
fn element(s: f32, id: u32, name: &str) -> Runs {
    let size = 13.0 * s;
    let mut out: Runs = vec![(format!("e{id}"), (Font::MonoBold, size * 0.95, TEXT))];
    let name = clean(name);
    let name = name.trim();
    if !name.is_empty() {
        out.push((format!(" “{}”", head(name, NAME_CHARS)), (Font::Ui, size, TEXT)));
    }
    out
}

/// What a prompt says, for values `vw` wide.
fn values(ui: &mut Ui, ask: &Ask, vw: f32, amount: Amount) -> Says {
    const ADDRESS: &str = "Make this pane bigger to read the whole address";
    const FILE: &str = "Make this pane bigger to read the whole name";
    const PATHS: &str = "Make this pane bigger to read where all the files are";
    const FORM: &str = "Make this pane bigger to read all that is sent";
    let s = ui.s;
    let plain = (Font::Ui, 13.0 * s, TEXT);
    let bold = (Font::MonoBold, 12.5 * s, TEXT);
    match ask {
        Ask::Site { link, from, url } => {
            let mut action: Runs = Vec::new();
            match link {
                Some((id, name)) => {
                    action.push(("Follow ".into(), plain));
                    action.extend(element(s, *id, name));
                }
                None => action.push(("Open an address".into(), plain)),
            }
            if !from.is_empty() {
                action.push((if link.is_some() { " on " } else { " from " }.into(), plain));
                action.push((clean(from), (Font::Mono, 12.5 * s, TEXT)));
            }
            let action = wrap(ui, &action, vw, FIELD_LINES + 1, false).0;
            let (cap, split) = amount.address(URL_LINES);
            let (shown, notes) = url_lines(ui, url, 12.0 * s, (vw - 24.0 * s).max(1.0), cap, split);
            let cut = (!notes.is_empty()).then_some(ADDRESS);
            Says { lines: vec![("Action", Value::Lines(action)), ("Opens", Value::Boxed(shown, notes))], cut }
        }
        Ask::Submit { id, name, key, submit } => {
            let press = key.map_or_else(|| "Press ".to_string(), |key| format!("Press {} in ", key.name()));
            let mut action: Runs = vec![(press, plain)];
            action.extend(element(s, *id, name));
            let action = wrap(ui, &action, vw, FIELD_LINES, false).0;
            let (cap, split) = amount.address(ACTION_LINES);
            let (mut to, notes) = url_lines(ui, &submit.action, 12.5 * s, vw.max(1.0), cap, split);
            let (fields, whole) = contents(ui, submit, vw, amount);
            let cut = match (whole, notes.is_empty()) {
                (true, true) => None,
                (true, false) => Some(ADDRESS),
                (false, _) => Some(FORM),
            };
            to.extend(notes);
            Says { lines: vec![("Action", Value::Lines(action)), ("Sends to", Value::Lines(to)), ("Contents", Value::Lines(fields))], cut }
        }
        Ask::Password { id, name, key, chars, host } => {
            let does = match key {
                Some(key) => format!("Press {} in ", key.name()),
                None => format!("Type {} into ", count(*chars, "hidden character")),
            };
            let mut action: Runs = vec![(does, plain)];
            action.extend(element(s, *id, name));
            let action = wrap(ui, &action, vw, FIELD_LINES, false).0;
            let host = clean(host);
            let (mut on, left) = wrap(ui, &vec![(host.clone(), bold)], vw, FIELD_LINES, true);
            if left > 0 {
                on = vec![vec![(keep_end(ui, &host, bold.0, bold.1, vw), bold)]];
            }
            Says { lines: vec![("Action", Value::Lines(action)), ("On", Value::Lines(on))], cut: None }
        }
        Ask::Download { name, host, .. } => {
            // The name's end says what kind of file it is, so all of it shows
            // or it cannot be allowed.
            let save: Runs = vec![(format!("Save “{}”", clean(name)), plain)];
            let (action, left) = wrap(ui, &save, vw, amount.address(ACTION_LINES).0, true);
            let from = vec![vec![(keep_end(ui, &clean(host), bold.0, bold.1, vw), bold)]];
            Says { lines: vec![("Action", Value::Lines(action)), ("From", Value::Lines(from))], cut: (left > 0).then_some(FILE) }
        }
        Ask::Files { id, name, at, files, host } => {
            let mut action: Runs = vec![("Click ".into(), plain)];
            match at {
                Some(at) => action.push((clean(at), plain)),
                None => action.extend(element(s, *id, name)),
            }
            let action = wrap(ui, &action, vw, FIELD_LINES, false).0;
            // Each with all of its path, or none can be given.
            let cap = amount.address(ACTION_LINES).0;
            let (mut paths, mut whole) = (Vec::new(), true);
            for file in files {
                let (lines, left) = wrap(ui, &vec![(clean(&file.to_string_lossy()), plain)], vw, cap, true);
                paths.extend(lines);
                if left > 0 || paths.len() > cap {
                    whole = false;
                    break;
                }
            }
            paths.truncate(cap);
            let to = vec![vec![(keep_end(ui, &clean(host), bold.0, bold.1, vw), bold)]];
            let lines = vec![("Action", Value::Lines(action)), (if files.len() > 1 { "Files" } else { "File" }, Value::Lines(paths)), ("To", Value::Lines(to))];
            Says { lines, cut: (!whole).then_some(PATHS) }
        }
        Ask::Permission { host, what } => {
            let action = wrap(ui, &vec![(format!("Let this site {what}"), plain)], vw, FIELD_LINES, false).0;
            let on = vec![vec![(keep_end(ui, &clean(host), bold.0, bold.1, vw), bold)]];
            Says { lines: vec![("Action", Value::Lines(action)), ("On", Value::Lines(on))], cut: None }
        }
    }
}

/// What a form would send, each field from a line of its own, and what did
/// not go in, in words; and whether everything did.
fn contents(ui: &mut Ui, submit: &Submit, vw: f32, amount: Amount) -> (Vec<Runs>, bool) {
    let s = ui.s;
    let note = (Font::Ui, 13.0 * s, ORANGE);
    if submit.fields.is_empty() {
        return (vec![vec![("Nothing".into(), (Font::Ui, 13.0 * s, DIM_RAISED))]], true);
    }
    let mut out: Vec<Runs> = Vec::new();
    let cap = match amount {
        Amount::Whole { cap, .. } => {
            for field in &submit.fields {
                let (lines, left) = wrap(ui, &field_runs(s, field), vw, cap, false);
                out.extend(lines);
                if left > 0 || out.len() > cap {
                    return (out, false);
                }
            }
            return (out, true);
        }
        Amount::Cut(lines) => lines,
    };
    let mut whole = true;
    for (i, field) in submit.fields.iter().enumerate() {
        let (mut lines, left) = wrap(ui, &field_runs(s, field), vw, FIELD_LINES, false);
        if left > 0 {
            whole = false;
            lines.push(vec![(format!("{} not shown", count(left, "more character")), note)]);
        }
        if i > 0 && out.len() + lines.len() > cap {
            let rest = &submit.fields[i..];
            let hidden = rest.iter().filter(|f| f.hidden).count();
            let mut says = format!("{} not shown", count(rest.len(), "more field"));
            if hidden > 0 {
                says.push_str(&format!(", {hidden} hidden"));
            }
            out.extend(wrap(ui, &vec![(says, note)], vw, 2, false).0);
            whole = false;
            break;
        }
        out.extend(lines);
    }
    (out, whole)
}

/// `e3 Page: “Present modes”`; a hidden field says so, and a password is
/// never spelled out.
fn field_runs(s: f32, field: &FormField) -> Runs {
    let size = 13.0 * s;
    let mut out: Runs = Vec::new();
    if let Some(id) = field.id {
        out.push((format!("e{id} "), (Font::MonoBold, size * 0.95, TEXT)));
    }
    if field.hidden {
        out.push(("hidden ".into(), (Font::UiMedium, size, ORANGE)));
    }
    let name = clean(&field.name);
    let name = if name.trim().is_empty() { "no name" } else { name.trim() };
    let value = if field.password { "a password, not shown".to_string() } else { format!("“{}”", clean(&field.value)) };
    out.push((format!("{name}: {value}"), (Font::Ui, size, TEXT)));
    out
}

/// `keys`: those of the buttons work now.
pub(super) fn prompt(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, sheet: Sheet, keys: bool, index: usize) {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, r, 0.0, SURFACE_2);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, Mood::Waiting.bar().1);
    let at = |b: Rect| Rect { x: b.x + r.x, y: b.y + r.y, ..b };
    for b in sheet.boxes {
        framed(out, at(b), 7.0 * s, WINDOW, BORDER, hair);
    }
    for b in sheet.rules {
        quad(out, at(b), 0.0, BORDER);
    }
    for (x, cy, runs, max) in &sheet.texts {
        draw_runs(ui, out, r.x + x, r.y + cy, runs, *max);
    }
    if !keys {
        keyboard_hint(ui, out, r, &sheet.buttons);
    }
    for (b, button) in sheet.buttons {
        button.draw(ui, out, at(b), index, keys);
    }
}

/// How to get to the prompt from another pane, or from the address: left of the buttons, on the
/// lowest of their rows with room, without its words when they do not fit.
fn keyboard_hint(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, buttons: &[(Rect, Button)]) {
    let s = ui.s;
    let (keys, words) = (commands::keys(Action::WaitingPage), "Answer from the keyboard");
    let style = (Font::UiMedium, 13.0 * s, TEXT);
    let kw = keycap_width(ui, keys);
    let ww = ui.width(words, style.0, style.1);
    // The leftmost button of each row, from the highest.
    let mut rows: Vec<Rect> = Vec::new();
    for (b, _) in buttons {
        if rows.last().is_none_or(|l| l.y != b.y) {
            rows.push(*b);
        }
    }
    for need in [kw + 8.0 * s + ww, kw] {
        let Some(row) = rows.iter().rev().find(|b| b.x - 27.0 * s >= need) else {
            continue;
        };
        let (x, cy) = (r.x + 15.0 * s, r.y + row.y + row.h / 2.0);
        keycap(ui, out, x, cy, keys, DIM);
        if need > kw {
            text(out, x + kw + 8.0 * s, cy, words, style, None);
        }
        return;
    }
}
