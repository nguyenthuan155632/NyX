//! Markdown of pull request descriptions and comments, reduced to what the
//! panel draws: paragraphs of plain text with inline code, list items,
//! code blocks and quotes. Links keep their text, images their alt text.
//! HTML, which bots write a lot of, is read as text: tags go, their text
//! stays (`html_lines`); nothing in it is loaded or run, and its links are
//! not followed. Lines are wrapped here, by an estimate of the text's
//! width, so the screen knows every row's height before drawing; the
//! estimate errs wide, and a line drawn narrower than thought is fine.

use pulldown_cmark::{BlockQuoteKind, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use unicode_width::UnicodeWidthChar;

use crate::ui::git::{Span, Tone};

/// A block of reduced markdown.
#[derive(Clone, Debug, PartialEq)]
pub struct Para {
    pub kind: ParaKind,
    pub spans: Vec<Span>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParaKind {
    Text,
    /// A heading: drawn bold.
    Heading,
    /// A list item, `depth` deep (1 for the outer list), with its marker
    /// in the spans.
    Item(usize),
    /// A line of a code block, in mono.
    Code,
    /// A quoted paragraph: dim.
    Quote,
}

/// `md` as paragraphs. Blank results (only spaces, HTML comments, empty
/// tags) are dropped, so a body may reduce to none.
pub fn reduce(md: &str) -> Vec<Para> {
    let mut out: Vec<Para> = Vec::new();
    let mut cur: Option<Para> = None;
    // The lists open: their next number, `None` for bullets.
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut quote = 0usize;
    let mut code: Option<String> = None;
    let mut heading = false;
    // The source of the HTML block being read.
    let mut html: Option<String> = None;
    let flush = |cur: &mut Option<Para>, out: &mut Vec<Para>| {
        if let Some(mut p) = cur.take() {
            trim(&mut p.spans);
            if !p.spans.is_empty() {
                out.push(p);
            }
        }
    };
    let start = |cur: &mut Option<Para>, lists: &[Option<u64>], quote: usize, heading: bool| {
        if cur.is_none() {
            let kind = if heading {
                ParaKind::Heading
            } else if !lists.is_empty() {
                ParaKind::Item(lists.len())
            } else if quote > 0 {
                ParaKind::Quote
            } else {
                ParaKind::Text
            };
            *cur = Some(Para { kind, spans: Vec::new() });
        }
    };
    for ev in Parser::new_ext(md, Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_GFM) {
        match ev {
            Event::Start(Tag::Paragraph) => {
                // A paragraph inside a list item continues the item.
                if lists.is_empty() {
                    flush(&mut cur, &mut out);
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if lists.is_empty() {
                    flush(&mut cur, &mut out);
                } else if let Some(p) = cur.as_mut() {
                    push(&mut p.spans, " ", false, Tone::Text);
                }
            }
            Event::Start(Tag::Heading { .. }) => {
                flush(&mut cur, &mut out);
                heading = true;
            }
            Event::End(TagEnd::Heading(_)) => {
                flush(&mut cur, &mut out);
                heading = false;
            }
            Event::Start(Tag::BlockQuote(kind)) => {
                flush(&mut cur, &mut out);
                quote += 1;
                // A GitHub alert (`> [!NOTE]`): its kind, as GitHub titles it.
                if let Some(kind) = kind {
                    let title = match kind {
                        BlockQuoteKind::Note => "Note",
                        BlockQuoteKind::Tip => "Tip",
                        BlockQuoteKind::Important => "Important",
                        BlockQuoteKind::Warning => "Warning",
                        BlockQuoteKind::Caution => "Caution",
                    };
                    out.push(Para { kind: ParaKind::Heading, spans: vec![Span { text: title.into(), mono: false, tone: Tone::Dim }] });
                }
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                flush(&mut cur, &mut out);
                quote = quote.saturating_sub(1);
            }
            Event::Start(Tag::List(first)) => {
                flush(&mut cur, &mut out);
                lists.push(first);
            }
            Event::End(TagEnd::List(_)) => {
                flush(&mut cur, &mut out);
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                flush(&mut cur, &mut out);
                start(&mut cur, &lists, quote, false);
                let marker = match lists.last_mut() {
                    Some(Some(n)) => {
                        let m = format!("{n}. ");
                        *n += 1;
                        m
                    }
                    _ => "• ".to_string(),
                };
                if let Some(p) = cur.as_mut() {
                    push(&mut p.spans, &marker, false, Tone::Dim);
                }
            }
            Event::End(TagEnd::Item) => flush(&mut cur, &mut out),
            Event::TaskListMarker(done) => {
                if let Some(last) = cur.as_mut().and_then(|p| p.spans.last_mut())
                    && last.text == "• "
                {
                    last.text = if done { "☑ ".into() } else { "☐ ".into() };
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                flush(&mut cur, &mut out);
                let _ = matches!(kind, CodeBlockKind::Fenced(_));
                code = Some(String::new());
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(text) = code.take() {
                    for line in text.trim_end_matches('\n').split('\n') {
                        out.push(Para { kind: ParaKind::Code, spans: vec![Span::mono(&line.replace('\t', "    "))] });
                    }
                }
            }
            Event::Text(t) => {
                if let Some(c) = code.as_mut() {
                    c.push_str(&t);
                    continue;
                }
                start(&mut cur, &lists, quote, heading);
                let tone = if quote > 0 { Tone::Dim } else { Tone::Text };
                if let Some(p) = cur.as_mut() {
                    push(&mut p.spans, &t, false, tone);
                }
            }
            Event::Code(t) => {
                start(&mut cur, &lists, quote, heading);
                if let Some(p) = cur.as_mut() {
                    p.spans.push(Span::mono(&t));
                }
            }
            Event::SoftBreak => {
                if let Some(p) = cur.as_mut() {
                    push(&mut p.spans, " ", false, Tone::Text);
                }
            }
            Event::HardBreak => hard_break(&mut cur, &mut out),
            // An HTML block (a run of lines starting with a tag, up to a
            // blank line) is read whole; markdown after the blank line is
            // markdown again.
            Event::Start(Tag::HtmlBlock) => {
                flush(&mut cur, &mut out);
                html = Some(String::new());
            }
            Event::Html(t) => match html.as_mut() {
                Some(h) => h.push_str(&t),
                None => html_paras(&t, &lists, quote, &mut out),
            },
            Event::End(TagEnd::HtmlBlock) => {
                if let Some(h) = html.take() {
                    html_paras(&h, &lists, quote, &mut out);
                }
            }
            // A tag inside a paragraph: a line break or an image's alt text;
            // other tags go and the text around them stays.
            Event::InlineHtml(t) => match inline_html(&t) {
                Some(None) => hard_break(&mut cur, &mut out),
                Some(Some(text)) => {
                    start(&mut cur, &lists, quote, heading);
                    let tone = if quote > 0 { Tone::Dim } else { Tone::Text };
                    if let Some(p) = cur.as_mut() {
                        push(&mut p.spans, &text, false, tone);
                    }
                }
                None => {}
            },
            Event::Rule => flush(&mut cur, &mut out),
            Event::End(TagEnd::TableRow | TagEnd::TableHead) => flush(&mut cur, &mut out),
            Event::End(TagEnd::TableCell) => {
                if let Some(p) = cur.as_mut() {
                    push(&mut p.spans, "  ", false, Tone::Text);
                }
            }
            // Footnotes, math: left out.
            _ => {}
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// A line break in paragraph `cur`: the rest goes on a line of its own, of
/// the same kind (the lines after a break in an item are not items of their
/// own: they are indented, without a marker).
fn hard_break(cur: &mut Option<Para>, out: &mut Vec<Para>) {
    let kind = cur.as_ref().map(|p| p.kind);
    if let Some(mut p) = cur.take() {
        trim(&mut p.spans);
        if !p.spans.is_empty() {
            out.push(p);
        }
    }
    if let Some(kind) = kind {
        *cur = Some(Para { kind, spans: Vec::new() });
        if let Some(p) = cur.as_mut().filter(|p| matches!(p.kind, ParaKind::Item(_))) {
            push(&mut p.spans, "  ", false, Tone::Dim);
        }
    }
}

/// The paragraphs of HTML block `src`, in a quote `quote` deep and inside
/// `lists`: a `<summary>` a bold line of its own after "▸", an `<li>` an
/// item, other lines plain.
fn html_paras(src: &str, lists: &[Option<u64>], quote: usize, out: &mut Vec<Para>) {
    let tone = if quote > 0 { Tone::Dim } else { Tone::Text };
    let base = if !lists.is_empty() {
        ParaKind::Item(lists.len())
    } else if quote > 0 {
        ParaKind::Quote
    } else {
        ParaKind::Text
    };
    for (kind, text) in html_lines(src) {
        let mut spans = Vec::new();
        let kind = match kind {
            HtmlLine::Summary => {
                push(&mut spans, "▸ ", false, Tone::Dim);
                ParaKind::Heading
            }
            HtmlLine::Item => {
                push(&mut spans, "• ", false, Tone::Dim);
                ParaKind::Item(lists.len() + 1)
            }
            HtmlLine::Text => base,
        };
        push(&mut spans, &text, false, tone);
        out.push(Para { kind, spans });
    }
}

/// What a line of HTML text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HtmlLine {
    Text,
    /// The text of a `<summary>`: the title of a folded section.
    Summary,
    /// A list item (`<li>`).
    Item,
}

/// Tags that start a line of their own.
const HTML_BLOCKS: &[&str] = &[
    "address", "article", "aside", "blockquote", "caption", "center", "dd", "details", "div", "dl", "dt", "figcaption", "figure", "footer", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hr", "nav", "ol", "p", "pre",
    "section", "table", "tbody", "tfoot", "thead", "tr", "ul",
];

/// Tags whose content is not text: left out with it.
pub(super) const HTML_HIDDEN: &[&str] = &["script", "style", "template", "noscript", "iframe", "object", "svg", "math"];

/// The text of HTML `src` in lines, each with its kind: tags go and their
/// text stays, comments go, entities are decoded and runs of spaces and
/// newlines are one space, as a browser shows them. `<br>` and block tags
/// end a line, table cells are set two spaces apart, an image is its alt
/// text ("[image]" without one; nothing for an empty one, which marks it
/// as decoration). Nothing is fetched.
fn html_lines(src: &str) -> Vec<(HtmlLine, String)> {
    let mut lines: Vec<(HtmlLine, String)> = Vec::new();
    let mut line = (HtmlLine::Text, String::new());
    // Inside a tag of `HTML_HIDDEN`: until its end tag.
    let mut hidden: Option<String> = None;
    // A cell ended: the next text on the line is set apart from it.
    let mut cell = false;
    let end = |line: &mut (HtmlLine, String), lines: &mut Vec<(HtmlLine, String)>, cell: &mut bool, next: HtmlLine| {
        let text = line.1.trim();
        if !text.is_empty() {
            lines.push((line.0, text.to_string()));
        }
        *line = (next, String::new());
        *cell = false;
    };
    let add = |line: &mut (HtmlLine, String), cell: &mut bool, text: &str| {
        for c in text.chars() {
            if c.is_whitespace() {
                if !line.1.is_empty() && !line.1.ends_with(' ') {
                    line.1.push(' ');
                }
                continue;
            }
            if std::mem::take(cell) && !line.1.trim().is_empty() {
                line.1 = format!("{}  ", line.1.trim_end());
            }
            line.1.push(c);
        }
    };
    let mut rest = src;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map_or("", |i| &after[i + 3..]);
            continue;
        }
        if let Some((tag, len)) = html_tag(rest) {
            rest = &rest[len..];
            if let Some(h) = &hidden {
                if tag.close && tag.name == *h {
                    hidden = None;
                }
                continue;
            }
            match (tag.name.as_str(), tag.close) {
                (name, false) if HTML_HIDDEN.contains(&name) && !tag.empty => hidden = Some(name.to_string()),
                ("br", _) => end(&mut line, &mut lines, &mut cell, HtmlLine::Text),
                ("summary", false) => end(&mut line, &mut lines, &mut cell, HtmlLine::Summary),
                ("li", false) => end(&mut line, &mut lines, &mut cell, HtmlLine::Item),
                ("summary" | "li", true) => end(&mut line, &mut lines, &mut cell, HtmlLine::Text),
                ("td" | "th", true) => cell = true,
                ("img", _) => match tag.alt.as_deref() {
                    Some("") => {}
                    Some(alt) => add(&mut line, &mut cell, &format!(" {alt} ")),
                    None => add(&mut line, &mut cell, " [image] "),
                },
                (name, _) if HTML_BLOCKS.contains(&name) => end(&mut line, &mut lines, &mut cell, HtmlLine::Text),
                _ => {}
            }
            continue;
        }
        // Text up to the next `<` (a `<` that starts no tag is text).
        let first = rest.chars().next().map_or(1, char::len_utf8);
        let n = rest[first..].find('<').map_or(rest.len(), |i| i + first);
        if hidden.is_none() {
            add(&mut line, &mut cell, &decode_entities(&rest[..n]));
        }
        rest = &rest[n..];
    }
    end(&mut line, &mut lines, &mut cell, HtmlLine::Text);
    lines
}

/// A tag read from HTML.
pub(super) struct HtmlTag {
    /// Its name, in lower case.
    pub name: String,
    /// An end tag (`</p>`).
    pub close: bool,
    /// It closes itself (`<br/>`).
    pub empty: bool,
    /// Its `alt` attribute, decoded.
    pub alt: Option<String>,
    /// Its attributes as written (`html_attr` reads one).
    pub attrs: String,
}

/// The tag at the start of `s`, with its length: `None` when `s` starts
/// with no tag (no `<`, no name after it, or no `>` to end it).
pub(super) fn html_tag(s: &str) -> Option<(HtmlTag, usize)> {
    let b = s.as_bytes();
    if b.first() != Some(&b'<') {
        return None;
    }
    let close = b.get(1) == Some(&b'/');
    let at = if close { 2 } else { 1 };
    if !b.get(at).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let name_end = at + b[at..].iter().position(|c| !(c.is_ascii_alphanumeric() || *c == b'-')).unwrap_or(b.len() - at);
    let name = s[at..name_end].to_ascii_lowercase();
    // To the `>`, past quoted values (which may hold one).
    let mut quote: Option<u8> = None;
    let mut end = None;
    for (i, &c) in b.iter().enumerate().skip(name_end) {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == b'"' || c == b'\'' => quote = Some(c),
            None if c == b'>' => {
                end = Some(i);
                break;
            }
            None => {}
        }
    }
    let end = end?;
    let attrs = &s[name_end..end];
    let tag = HtmlTag { empty: attrs.trim_end().ends_with('/'), alt: html_attr(attrs, "alt"), name, close, attrs: attrs.to_string() };
    Some((tag, end + 1))
}

/// The value of attribute `want` in a tag's attributes `attrs`, decoded.
pub(super) fn html_attr(attrs: &str, want: &str) -> Option<String> {
    let mut rest = attrs;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        let n = rest.find(|c: char| c.is_whitespace() || c == '=' || c == '/').unwrap_or(rest.len());
        let name = &rest[..n];
        rest = rest[n..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            match after.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let body = &after[1..];
                    let close = body.find(q).unwrap_or(body.len());
                    value = &body[..close];
                    rest = body.get(close + 1..).unwrap_or("");
                }
                _ => {
                    let close = after.find(char::is_whitespace).unwrap_or(after.len());
                    value = &after[..close];
                    rest = &after[close..];
                }
            }
        }
        if name.eq_ignore_ascii_case(want) {
            return Some(decode_entities(value));
        }
        if n == 0 {
            // Not an attribute name: step over the character.
            rest = rest.get(1..).unwrap_or("");
        }
    }
}

/// What a tag inside a paragraph shows: `Some(None)` for a line break,
/// `Some(Some(text))` for an image's alt text, `None` for nothing.
fn inline_html(t: &str) -> Option<Option<String>> {
    let (tag, _) = html_tag(t.trim())?;
    match tag.name.as_str() {
        "br" => Some(None),
        "img" => match tag.alt {
            Some(alt) if alt.is_empty() => None,
            Some(alt) => Some(Some(alt)),
            None => Some(Some("[image]".into())),
        },
        _ => None,
    }
}

/// `s` with its HTML entities decoded: the named ones bots use and numeric
/// ones; an unknown one is kept as written.
pub(super) fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let semi = rest[1..].find(';').map(|j| j + 1).filter(|&j| j <= 32);
        let decoded = semi.and_then(|j| {
            let name = &rest[1..j];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                "ndash" => '–',
                "mdash" => '—',
                "hellip" => '…',
                "middot" => '·',
                "bull" => '•',
                "rarr" => '→',
                "larr" => '←',
                "times" => '×',
                "copy" => '©',
                "reg" => '®',
                "trade" => '™',
                _ => {
                    let n = name.strip_prefix('#')?;
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(code).filter(|c| *c != '\0')?
                }
            };
            Some((c, j + 1))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Add `text` to `spans`, joined to the last span when it is alike.
fn push(spans: &mut Vec<Span>, text: &str, mono: bool, tone: Tone) {
    match spans.last_mut() {
        Some(last) if last.mono == mono && last.tone == tone => last.text.push_str(text),
        _ => spans.push(Span { text: text.into(), mono, tone }),
    }
}

/// Spaces off both ends, and empty spans out.
fn trim(spans: &mut Vec<Span>) {
    if let Some(first) = spans.first_mut()
        && !first.mono
    {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = spans.last_mut()
        && !last.mono
    {
        last.text = last.text.trim_end().to_string();
    }
    spans.retain(|s| !s.text.is_empty());
}

/// The text of `md` reduced to one line of plain text (a commit's body in
/// a row): inline code kept as its text.
#[cfg(test)]
pub fn plain(md: &str) -> String {
    reduce(md).iter().map(|p| p.spans.iter().map(|s| s.text.as_str()).collect::<String>()).collect::<Vec<_>>().join(" ")
}

/// How wide the panel's interface font is per point of size, on average
/// and erring wide, until the GPU measures the font (`set_ui_advance`).
pub const UI_ADVANCE: f32 = 0.56;

/// The interface font's advance as measured, as f32 bits; 0 until then.
static MEASURED_UI: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The advance the panel lays text out by: the font's measured one (a
/// little wide, so a line is never too long to draw), else `UI_ADVANCE`.
/// Tests never set it, so their layouts stay the same.
pub fn ui_advance() -> f32 {
    match MEASURED_UI.load(std::sync::atomic::Ordering::Relaxed) {
        0 => UI_ADVANCE,
        bits => f32::from_bits(bits),
    }
}

/// The interface font's average advance per point of size, as the GPU
/// measures it on running text: bodies then wrap at the card's real width
/// rather than well short of it.
pub fn set_ui_advance(advance: f32) {
    if advance.is_finite() && (0.3..0.8).contains(&advance) {
        let a = (advance * 1.04).min(UI_ADVANCE);
        MEASURED_UI.store(a.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
}

thread_local! {
    /// The interface font's advance per point of size for each printable
    /// ASCII character (space to `~`), as the GPU measures them
    /// (`set_ui_advances`); empty until then. The panel lays out text on
    /// the window's thread, where it is set.
    static ADVANCES: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The interface font's advance for each printable ASCII character, per
/// point of size, from space to `~` (95 of them): text is then measured
/// as it is drawn, character by character, not by an average, so a line
/// wraps where its last word still fits.
pub fn set_ui_advances(table: Vec<f32>) {
    // Empty: back to the average (tests).
    if table.is_empty() || (table.len() == 95 && table.iter().all(|a| a.is_finite() && (0.0..1.5).contains(a))) {
        ADVANCES.with(|t| *t.borrow_mut() = table);
    }
}

/// Measured ASCII advances: a line drawn is at most this much wider than
/// the sum of its characters' (kerning, rounding to pixels).
const MEASURE_SLACK: f32 = 1.01;

/// Width of `text` in the interface font at `size`: by the characters'
/// measured advances where known, else by the average advance per column.
pub fn ui_width(text: &str, size: f32) -> f32 {
    ADVANCES.with(|t| if t.borrow().is_empty() { ui_width_exact(text, size) } else { ui_width_exact(text, size) * MEASURE_SLACK })
}

/// `ui_width` without the slack: the sum of the characters' advances.
/// Kerning only ever takes room off a line of the interface font, so a
/// field that wraps by this keeps a row's next word whenever it truly
/// fits (a field's rows are drawn with room to their right to spare).
pub fn ui_width_exact(text: &str, size: f32) -> f32 {
    ADVANCES.with(|t| {
        let t = t.borrow();
        if t.is_empty() {
            let cols: usize = text.chars().map(cols).sum();
            return cols as f32 * ui_advance() * size;
        }
        let w: f32 = text
            .chars()
            .map(|c| match c as u32 {
                0x20..=0x7E => {
                    #[cfg(test)]
                    MEASURED.with(|m| m.set(m.get() + 1));
                    t[(c as u32 - 0x20) as usize]
                }
                _ => cols(c) as f32 * ui_advance(),
            })
            .sum();
        w * size
    })
}

/// Room the code background takes around an inline code span.
pub const CODE_PAD: f32 = 2.0 * crate::ui::git::widgets::CODE_PAD_X;

/// Width of `text` at `size`, in points, by estimate: `mono` is the mono
/// font's advance per point (`Ctx::mono`).
pub fn width(text: &str, size: f32, mono: Option<f32>) -> f32 {
    match mono {
        Some(adv) => text.chars().map(cols).sum::<usize>() as f32 * adv * size,
        None => ui_width(text, size),
    }
}

/// Columns of `c`; counted in tests, which check wrapping measures each
/// character a bounded number of times.
fn cols(c: char) -> usize {
    #[cfg(test)]
    MEASURED.with(|m| m.set(m.get() + 1));
    c.width().unwrap_or(0)
}

#[cfg(test)]
thread_local! {
    static MEASURED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `spans` in lines at most `max` points wide at `size` (mono spans
/// `CODE_EM` of it, with room for their chip). Words longer than a
/// line are cut into pieces that fit.
pub fn wrap(spans: &[Span], size: f32, max: f32, mono: f32) -> Vec<Vec<Span>> {
    let mut lines: Vec<(Vec<Span>, f32)> = vec![(Vec::new(), 0.0)];
    for sp in spans {
        let (adv, pad, at) = if sp.mono { (Some(mono), CODE_PAD, size * crate::ui::git::widgets::CODE_EM) } else { (None, 0.0, size) };
        let space = width(" ", at, adv);
        // A code span is kept whole where it fits; else broken like text.
        let words: Vec<&str> = if sp.mono && width(&sp.text, at, adv) + pad <= max { vec![sp.text.as_str()] } else { sp.text.split(' ').collect() };
        let mut first_word = true;
        for word in words {
            let lead = !first_word;
            first_word = false;
            if word.is_empty() {
                if lead {
                    let line = lines.last_mut().unwrap();
                    if line.1 > 0.0 {
                        add(&mut line.0, " ", sp);
                        line.1 += space;
                    }
                }
                continue;
            }
            // The word is measured once (by its characters' measured
            // widths in the interface font); what is left of it after each
            // cut by what was cut off, so a long word costs its length,
            // not its length times its lines.
            let char_w = |c: char| match adv {
                Some(a) => cols(c) as f32 * a * at,
                None => ui_width(c.encode_utf8(&mut [0; 4]), at),
            };
            let mut left = width(word, at, adv);
            let mut start = 0;
            let mut lead = lead;
            while start < word.len() {
                let rest = &word[start..];
                let gap = if lead && lines.last().unwrap().1 > 0.0 { space } else { 0.0 };
                let w = left + pad;
                let used = lines.last().unwrap().1;
                if used + gap + w <= max {
                    let line = lines.last_mut().unwrap();
                    if gap > 0.0 {
                        add(&mut line.0, " ", sp);
                    }
                    add(&mut line.0, rest, sp);
                    line.1 += gap + w;
                    break;
                }
                if used > 0.0 {
                    lines.push((Vec::new(), 0.0));
                    lead = false;
                    continue;
                }
                // Longer than a line: as much as fits, the rest on the next.
                let mut cut = 0;
                let mut cw = pad;
                let mut taken = 0.0;
                for (i, c) in rest.char_indices() {
                    let w = char_w(c);
                    if cw + w > max && cut > 0 {
                        break;
                    }
                    cw += w;
                    taken += w;
                    cut = i + c.len_utf8();
                }
                let line = lines.last_mut().unwrap();
                add(&mut line.0, &rest[..cut], sp);
                line.1 = cw;
                start += cut;
                left = (left - taken).max(0.0);
                lines.push((Vec::new(), 0.0));
                lead = false;
            }
        }
    }
    let mut out: Vec<Vec<Span>> = lines.into_iter().map(|(spans, _)| spans).collect();
    while out.last().is_some_and(Vec::is_empty) {
        out.pop();
    }
    out
}

/// Add `text` of span `like` to a line: plain text joined to the plain
/// text before it, each piece of code a span of its own.
fn add(line: &mut Vec<Span>, text: &str, like: &Span) {
    match (like.mono, text) {
        // A space between code words stays outside their backgrounds.
        (true, " ") => push(line, " ", false, Tone::Text),
        (true, _) => line.push(Span { text: text.into(), mono: true, tone: like.tone }),
        (false, _) => push(line, text, false, like.tone),
    }
}

/// Plain `text` in lines at most `max` points wide at `size`.
pub fn wrap_plain(text: &str, size: f32, max: f32) -> Vec<String> {
    wrap(&[Span::plain(text)], size, max, 0.6).into_iter().map(|l| l.into_iter().map(|s| s.text).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(p: &Para) -> Vec<(&str, bool)> {
        p.spans.iter().map(|s| (s.text.as_str(), s.mono)).collect()
    }

    #[test]
    fn paragraphs_keep_inline_code() {
        let ps = reduce("Ranks by `cargo test -p nyx-ui` first.\nThen by recency.\n\nSecond <b>para</b>.");
        assert_eq!(ps.len(), 2);
        assert_eq!(texts(&ps[0]), [("Ranks by ", false), ("cargo test -p nyx-ui", true), (" first. Then by recency.", false)]);
        // HTML tags are left out; their text stays.
        assert_eq!(plain("Second <b>para</b>."), "Second para.");
    }

    #[test]
    fn lists_links_code_blocks_and_quotes() {
        let ps = reduce("- one [link](https://x.y)\n- two ![alt](i.png)\n\n1. first\n2. second\n\n```\nfn a() {}\n\tb\n```\n\n> quoted\n\n# Title");
        let kinds: Vec<ParaKind> = ps.iter().map(|p| p.kind).collect();
        assert_eq!(
            kinds,
            [ParaKind::Item(1), ParaKind::Item(1), ParaKind::Item(1), ParaKind::Item(1), ParaKind::Code, ParaKind::Code, ParaKind::Quote, ParaKind::Heading]
        );
        assert_eq!(plain("- one [link](https://x.y)"), "• one link");
        assert_eq!(texts(&ps[2])[0], ("1. ", false));
        assert_eq!(texts(&ps[3])[0], ("2. ", false));
        assert_eq!(texts(&ps[5]), [("    b", true)]);
        assert_eq!(ps[6].spans[0].tone, Tone::Dim);
        // A raw HTML block alone leaves nothing.
        assert!(reduce("<!-- template -->\n<details></details>").is_empty());
    }

    fn lines(md: &str) -> Vec<(ParaKind, String)> {
        reduce(md).iter().map(|p| (p.kind, p.spans.iter().map(|s| s.text.as_str()).collect())).collect()
    }

    /// A bot's summary: comments with state, a folded section whose title
    /// is a `<summary>` and whose content is markdown, a table of cells
    /// with inline HTML, and a nested fold.
    #[test]
    fn html_folds_and_tables_read_as_text() {
        let md = "<!-- codex-pull-request-review-summary -->\n<!-- state {\"a\":1} -->\n\n<details>\n<summary><strong>Review Summary</strong>: ✅ Completed</summary>\n\nThis comment shows the latest **review**.\n\n| Review | Status |\n| --- | --- |\n| Code | ✅ <relative-time datetime=\"2026-12-21\">today</relative-time> |\n\n<details> <summary>ℹ️ About</summary>\n<br/>\n\nReviews run when you\n- open a pull request\n\n</details>\n\n</details>";
        assert_eq!(
            lines(md),
            [
                (ParaKind::Heading, "▸ Review Summary: ✅ Completed".to_string()),
                (ParaKind::Text, "This comment shows the latest review.".to_string()),
                (ParaKind::Text, "Review  Status".to_string()),
                (ParaKind::Text, "Code  ✅ today".to_string()),
                (ParaKind::Heading, "▸ ℹ️ About".to_string()),
                (ParaKind::Text, "Reviews run when you".to_string()),
                (ParaKind::Item(1), "• open a pull request".to_string()),
            ]
        );
    }

    #[test]
    fn html_blocks_keep_their_text() {
        // Only HTML: a table, cells two spaces apart, a row a line.
        let md = "<table>\n<tr><th>Name</th><th>Status</th></tr>\n<tr><td><b>docs</b></td><td>✅ Ready (<a href=\"https://x.y\">Inspect</a>)</td></tr>\n</table>";
        assert_eq!(lines(md), [(ParaKind::Text, "Name  Status".to_string()), (ParaKind::Text, "docs  ✅ Ready (Inspect)".to_string())]);
        // Images: alt text, "[image]" without one, nothing for decoration.
        assert_eq!(plain("<p align=\"center\"><img src=\"https://x.y/l.png\" alt=\"Logo &amp; name\"><img src=a.png><img alt=\"\" src=b.svg></p>"), "Logo & name [image]");
        // Entities, spaces as a browser shows them, a `<br>` a new line.
        assert_eq!(lines("<div>a &amp; b &lt;c&gt; &quot;d&quot; &#39;e&#39; &#x2713; &#10003;\n   f&nbsp;g &bogus; &amp</div><div>h<br>i</div>"), [
            (ParaKind::Text, "a & b <c> \"d\" 'e' ✓ ✓ f g &bogus; &amp".to_string()),
            (ParaKind::Text, "h".to_string()),
            (ParaKind::Text, "i".to_string()),
        ]);
        // List items, scripts and styles left out with their content, and
        // text that is not ASCII.
        assert_eq!(lines("<ul><li>één</li><li>two <code>x</code></li></ul><script>alert(1)</script><style>p{}</style>"), [
            (ParaKind::Item(1), "• één".to_string()),
            (ParaKind::Item(1), "• two x".to_string()),
        ]);
        // A `<` that starts no tag is text.
        assert_eq!(plain("<div>a < b, 3<4 </div>"), "a < b, 3<4");
        // Only comments and empty tags: nothing.
        assert!(reduce("<!-- a -->\n<details><summary></summary></details>\n<!-- unterminated").is_empty());
    }

    /// A fold in a quote (CodeRabbit's notes), and inline tags in a
    /// paragraph: a break, an image, others dropped with their text kept.
    #[test]
    fn html_in_quotes_and_paragraphs() {
        let md = "> [!IMPORTANT]\n> Reviews are off.\n> \n> <details>\n> <summary><strong><picture><source srcset=\"x.svg\"><img src=\"cog.svg\" alt=\"\"></picture> Run configuration</strong></summary>\n> <dl>\n> <dd>\n> <br>\n> \n> - **Mode**: Auto\n> \n> </dd>\n> </dl>\n> </details>";
        let ls = lines(md);
        assert!(ls.contains(&(ParaKind::Heading, "▸ Run configuration".to_string())), "{ls:?}");
        assert!(ls.contains(&(ParaKind::Item(1), "• Mode: Auto".to_string())), "{ls:?}");
        assert_eq!(ls[..2], [(ParaKind::Heading, "Important".to_string()), (ParaKind::Quote, "Reviews are off.".to_string())]);
        assert_eq!(lines("one<br>two <img src=\"b.svg\" alt=\"badge\"> <sub>three</sub>"), [(ParaKind::Text, "one".to_string()), (ParaKind::Text, "two badge three".to_string())]);
    }

    #[test]
    fn wrapping_fits_and_keeps_code_whole() {
        let spans = vec![Span::plain("History lives in SQLite under "), Span::mono("~/Library/Application Support/NyX"), Span::plain(". Nothing leaves the machine.")];
        let max = 300.0;
        let lines = wrap(&spans, 13.0, max, 0.6);
        assert!(lines.len() >= 2);
        for l in &lines {
            let w: f32 = l.iter().map(|s| width(&s.text, if s.mono { 13.0 * crate::ui::git::widgets::CODE_EM } else { 13.0 }, s.mono.then_some(0.6)) + if s.mono { CODE_PAD } else { 0.0 }).sum();
            assert!(w <= max + 0.5, "{l:?} is {w}");
        }
        // The code span is in one piece on a line.
        assert!(lines.iter().any(|l| l.iter().any(|s| s.mono && s.text == "~/Library/Application Support/NyX")));
        let all: String = lines.iter().flatten().map(|s| s.text.as_str()).collect();
        assert_eq!(all.replace(' ', ""), "HistorylivesinSQLiteunder~/Library/ApplicationSupport/NyX.Nothingleavesthemachine.");
    }

    #[test]
    fn long_words_are_cut() {
        let lines = wrap_plain(&"x".repeat(100), 10.0, 56.0);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| width(l, 10.0, None) <= 56.0));
        assert_eq!(lines.concat(), "x".repeat(100));
    }

    /// A 65,000-character token (a bot's comment, a minified line) is
    /// measured a bounded number of times per character, not once per
    /// line it fills: wrapping it is linear.
    #[test]
    fn a_long_word_is_measured_in_one_pass() {
        let word = "é".repeat(65_000);
        MEASURED.with(|m| m.set(0));
        let lines = wrap(&[Span::plain(&word)], 13.0, 300.0, 0.6);
        let measured = MEASURED.with(|m| m.get());
        assert!(lines.len() > 1000, "{}", lines.len());
        assert!(measured <= 3 * 65_000, "{measured} characters measured for 65,000");
        assert_eq!(lines.iter().flatten().map(|s| s.text.as_str()).collect::<String>(), word);
        assert!(lines.iter().all(|l| l.iter().map(|s| width(&s.text, 13.0, None)).sum::<f32>() <= 300.0 + 0.01));
        // In mono, and after other words on the line.
        let spans = [Span::plain("see "), Span::mono(&"x".repeat(5_000))];
        let lines = wrap(&spans, 13.0, 300.0, 0.6);
        assert_eq!(lines.iter().flatten().map(|s| s.text.as_str()).collect::<String>().replace(' ', ""), format!("see{}", "x".repeat(5_000)));
    }
}
