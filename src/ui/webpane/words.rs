use super::*;

// Text ----------------------------------------------------------------------

pub(in crate::ui) type Style = (Font, f32, Rgba);
/// Pieces of one line, each in its own style.
pub(in crate::ui) type Runs = Vec<(String, Style)>;

/// `t` on one line, without the characters that hide or reorder text: a
/// page could use them to make a prompt say something else.
pub fn clean(t: &str) -> String {
    t.chars()
        .map(|c| match c as u32 {
            _ if c.is_control() => ' ',
            0x2028 | 0x2029 => ' ',
            // Turn the text around, or show as nothing or as a space. The
            // joiner of emoji (U+200D) stays.
            0x00AD | 0x034F | 0x061C | 0x180E | 0x200B | 0x200C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2060..=0x2069 => '\u{FFFD}',
            0x2800 | 0x3164 | 0xFEFF | 0xE0000..=0xE007F => '\u{FFFD}',
            _ => c,
        })
        .collect()
}

/// The first `most` characters of `t`, with "…" when there are more.
pub(in crate::ui) fn head(t: &str, most: usize) -> String {
    match t.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &t[..end]),
        None => t.to_string(),
    }
}

/// `n` things, in words.
pub(super) fn count(n: usize, thing: &str) -> String {
    format!("{n} {thing}{}", if n == 1 { "" } else { "s" })
}

/// `t` in the interface font, with references to elements (`e14`) in the
/// bold mono font. Cut when it is longer than any line holds.
pub(super) fn with_refs(t: &str, size: f32, color: Rgba) -> Runs {
    let t = head(&clean(t), LINE_CHARS);
    let (plain, bold) = ((Font::Ui, size, color), (Font::MonoBold, size * 0.95, color));
    let mut out: Runs = Vec::new();
    let mut from = 0;
    let mut before = None;
    for (i, c) in t.char_indices() {
        if c == 'e' && !before.is_some_and(char::is_alphanumeric) {
            let digits = t[i + 1..].bytes().take_while(u8::is_ascii_digit).count();
            let end = i + 1 + digits;
            if digits > 0 && !t[end..].starts_with(char::is_alphanumeric) {
                if i > from {
                    out.push((t[from..i].to_string(), plain));
                }
                out.push((t[i..end].to_string(), bold));
                from = end;
            }
        }
        before = Some(c);
    }
    if from < t.len() {
        out.push((t[from..].to_string(), plain));
    }
    out
}

pub(super) fn runs_width(ui: &mut Ui, runs: &Runs) -> f32 {
    runs.iter().map(|(t, (font, size, _))| ui.width(t, *font, *size)).sum()
}

/// Draws `runs` from `x`, the last that fits cut with "…" at `max`; the
/// width drawn.
pub(in crate::ui) fn draw_runs(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, runs: &Runs, max: f32) -> f32 {
    let mut used = 0.0;
    for (t, style) in runs {
        let room = max - used;
        if room <= 0.0 {
            break;
        }
        let whole = ui.width(t, style.0, style.1);
        used += text_cut(ui, out, x + used, cy, t, *style, room);
        if whole > room + 0.5 {
            break;
        }
    }
    used
}

/// How many bytes of `t` fit in `max`, whole characters as seen.
fn prefix(ui: &mut Ui, t: &str, font: Font, size: f32, max: f32) -> usize {
    let ends: Vec<usize> = t.grapheme_indices(true).map(|(i, g)| i + g.len()).collect();
    let (mut lo, mut hi) = (0, ends.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if ui.width(&t[..ends[mid]], font, size) <= max + 0.5 {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == 0 { 0 } else { ends[lo - 1] }
}

/// `t` cut at its start when it is wider than `max`: the end of a host says
/// whose site it is, so that is what stays.
pub(in crate::ui) fn keep_end(ui: &mut Ui, t: &str, font: Font, size: f32, max: f32) -> String {
    if ui.width(t, font, size) <= max + 0.5 {
        return t.to_string();
    }
    let starts: Vec<usize> = t.grapheme_indices(true).map(|(i, _)| i).skip(1).collect();
    let (mut lo, mut hi) = (0, starts.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if ui.width(&format!("…{}", &t[starts[mid]..]), font, size) <= max + 0.5 {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    starts.get(lo).map_or("…".to_string(), |&i| format!("…{}", &t[i..]))
}

/// `runs` in at most `cap` lines `max` wide, broken between words, or
/// `anywhere`; and how many characters did not go in.
pub(in crate::ui) fn wrap(ui: &mut Ui, runs: &Runs, max: f32, cap: usize, anywhere: bool) -> (Vec<Runs>, usize) {
    // More than any line holds; keeps the measuring of a huge value short.
    const LONGEST: usize = 512;
    let mut lines: Vec<Runs> = vec![Vec::new()];
    let (mut used, mut left, mut full) = (0.0, 0, false);
    for (t, style) in runs {
        let (font, size, _) = *style;
        let mut rest = t.as_str();
        while !rest.is_empty() {
            if full {
                left += rest.chars().count();
                break;
            }
            let mut end = if anywhere { rest.len() } else { rest.find(' ').map_or(rest.len(), |i| i + 1) };
            if let Some((i, _)) = rest[..end].char_indices().nth(LONGEST) {
                end = i;
            }
            let piece = &rest[..end];
            let word = if anywhere { piece } else { piece.trim_end_matches(' ') };
            let w = ui.width(word, font, size);
            let mut n = end;
            let mut ends_line = false;
            if used + w > max + 0.5 {
                ends_line = true;
                n = if !anywhere && used > 0.0 && w <= max { 0 } else { prefix(ui, word, font, size, max - used) };
                if n == 0 && used == 0.0 {
                    n = word.graphemes(true).next().map_or(end, str::len);
                }
            }
            if n > 0 {
                // A space that goes past the edge is left out: with it the
                // line would be too wide, and its last word cut.
                let (mut add, mut aw) = (&rest[..n], ui.width(&rest[..n], font, size));
                if !ends_line && used + aw > max + 0.5 {
                    (add, aw) = (word, w);
                }
                let line = lines.last_mut().expect("there is always a line");
                match line.last_mut() {
                    Some((t, last)) if *last == *style => t.push_str(add),
                    _ => line.push((add.to_string(), *style)),
                }
                used += aw;
                rest = &rest[n..];
            }
            if ends_line {
                if lines.len() >= cap {
                    full = true;
                } else {
                    lines.push(Vec::new());
                    used = 0.0;
                }
            }
        }
    }
    if lines.last().is_some_and(Vec::is_empty) {
        lines.pop();
    }
    (lines, left)
}

// Addresses -----------------------------------------------------------------

/// An address in the parts that are drawn differently.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::ui) struct Parts<'a> {
    /// `https://`, and a user name if there is one.
    pub(in crate::ui) before: &'a str,
    /// The host with its port.
    pub(in crate::ui) host: &'a str,
    pub(in crate::ui) path: &'a str,
}

/// Only a web address has a host, also inside a `blob:` one: the `://` in
/// `about:blank?://bank.test/` names no site.
pub(in crate::ui) fn parts(url: &str) -> Parts<'_> {
    let starts = |p: &&str| url.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
    let Some(scheme) = ["https://", "http://", "blob:https://", "blob:http://"].iter().find(|p| starts(p)).map(|p| p.len()) else {
        return Parts { path: url, ..Parts::default() };
    };
    let end = url[scheme..].find(['/', '?', '#', '\\']).map_or(url.len(), |i| scheme + i);
    let host = url[scheme..end].rfind('@').map_or(scheme, |i| scheme + i + 1);
    Parts { before: &url[..host], host: &url[host..end], path: &url[end..] }
}

/// A host and its port, apart.
pub(super) fn port(host: &str) -> (&str, Option<&str>) {
    match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => (name, Some(port)),
        _ => (host, None),
    }
}

/// Whether `host` (with or without a port) is this Mac.
pub(super) fn is_local(host: &str) -> bool {
    let name = port(host).0.to_ascii_lowercase();
    name == "localhost" || name.ends_with(".localhost") || name == "[::1]" || name.parse::<std::net::Ipv4Addr>().is_ok_and(|a| a.is_loopback())
}

/// An address in lines `max` wide with nothing left out but what is past
/// `cap` lines, the host in bold; then what to say about the part left out,
/// nothing when it is whole. `split`: each part of the query starts a line.
pub(super) fn url_lines(ui: &mut Ui, url: &str, size: f32, max: f32, cap: usize, split: bool) -> (Vec<Runs>, Vec<Runs>) {
    let url = clean(url);
    let p = parts(&url);
    let (mono, bold, quiet) = ((Font::Mono, size, TEXT), (Font::MonoBold, size, TEXT), (Font::Mono, size, TEXT_2));
    let at = p.path.find('?').unwrap_or(p.path.len());
    let query = &p.path[at..];
    let mut head: Runs = vec![(p.before.into(), mono), (p.host.into(), bold), (p.path[..at].into(), mono)];
    if !split {
        head.push((query.to_string(), quiet));
    }
    let (mut lines, mut left) = wrap(ui, &head, max, cap, true);
    for part in query_parts(query).into_iter().filter(|_| split) {
        if left > 0 || lines.len() >= cap {
            left += part.chars().count();
            continue;
        }
        let more = wrap(ui, &vec![(part.to_string(), quiet)], max, cap - lines.len(), true);
        lines.extend(more.0);
        left += more.1;
    }
    let mut notes = Vec::new();
    if left > 0 {
        let note = (Font::Ui, 12.5 * ui.s, ORANGE);
        // A long user name or subdomain must not push the real site out.
        let shown = url.chars().count() - left;
        if shown < p.before.chars().count() + p.host.chars().count() {
            let says = "The site is ";
            let room = max - ui.width(says, note.0, note.1);
            let host = keep_end(ui, p.host, Font::MonoBold, size, room);
            notes.push(vec![(says.to_string(), note), (host, (Font::MonoBold, size, ORANGE))]);
        }
        notes.push(vec![(format!("{} not shown", count(left, "more character")), note)]);
    }
    (lines, notes)
}

/// A query cut before each `&`: `?from=a`, `&show=b`.
fn query_parts(query: &str) -> Vec<&str> {
    let mut cuts: Vec<usize> = query.match_indices('&').map(|(i, _)| i).filter(|&i| i > 0).collect();
    cuts.insert(0, 0);
    cuts.push(query.len());
    cuts.windows(2).map(|w| &query[w[0]..w[1]]).filter(|p| !p.is_empty()).collect()
}
