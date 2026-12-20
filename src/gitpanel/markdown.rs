//! Markdown of pull request descriptions and comments, reduced to what the
//! panel draws: paragraphs of plain text with inline code, list items,
//! code blocks and quotes. Links keep their text, images their alt text;
//! HTML is left out. Lines are wrapped here, by an estimate of the text's
//! width, so the screen knows every row's height before drawing; the
//! estimate errs wide, and a line drawn narrower than thought is fine.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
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

/// `md` as paragraphs. Blank results (only HTML, only spaces) are dropped.
pub fn reduce(md: &str) -> Vec<Para> {
    let mut out: Vec<Para> = Vec::new();
    let mut cur: Option<Para> = None;
    // The lists open: their next number, `None` for bullets.
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut quote = 0usize;
    let mut code: Option<String> = None;
    let mut heading = false;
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
    for ev in Parser::new_ext(md, Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS) {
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
            Event::Start(Tag::BlockQuote(_)) => {
                flush(&mut cur, &mut out);
                quote += 1;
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
            Event::HardBreak => {
                let kind = cur.as_ref().map(|p| p.kind);
                flush(&mut cur, &mut out);
                // The lines after a break in an item are not items of their own.
                if let Some(kind) = kind {
                    cur = Some(Para { kind: if let ParaKind::Item(d) = kind { ParaKind::Item(d) } else { kind }, spans: Vec::new() });
                    if let Some(p) = cur.as_mut().filter(|p| matches!(p.kind, ParaKind::Item(_))) {
                        push(&mut p.spans, "  ", false, Tone::Dim);
                    }
                }
            }
            Event::Rule => flush(&mut cur, &mut out),
            Event::End(TagEnd::TableRow | TagEnd::TableHead) => flush(&mut cur, &mut out),
            Event::End(TagEnd::TableCell) => {
                if let Some(p) = cur.as_mut() {
                    push(&mut p.spans, "  ", false, Tone::Text);
                }
            }
            // HTML, footnotes, math: left out.
            _ => {}
        }
    }
    flush(&mut cur, &mut out);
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
/// and erring wide: wrapping by it never makes a line too long to draw.
pub const UI_ADVANCE: f32 = 0.56;

/// Room the code background takes around an inline code span.
pub const CODE_PAD: f32 = 10.0;

/// Width of `text` at `size`, in points, by estimate: `mono` is the mono
/// font's advance per point (`Ctx::mono`).
pub fn width(text: &str, size: f32, mono: Option<f32>) -> f32 {
    let cols: usize = text.chars().map(cols).sum();
    cols as f32 * (mono.unwrap_or(UI_ADVANCE) * size)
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

/// `spans` in lines at most `max` points wide at `size` (mono spans a
/// point smaller, with room for their background). Words longer than a
/// line are cut into pieces that fit.
pub fn wrap(spans: &[Span], size: f32, max: f32, mono: f32) -> Vec<Vec<Span>> {
    let mut lines: Vec<(Vec<Span>, f32)> = vec![(Vec::new(), 0.0)];
    for sp in spans {
        let (adv, pad, at) = if sp.mono { (Some(mono), CODE_PAD, size - 1.0) } else { (None, 0.0, size) };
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
            // The word is measured once; what is left of it after each cut
            // by the columns cut off, so a long word costs its length, not
            // its length times its lines.
            let unit = adv.unwrap_or(UI_ADVANCE) * at;
            let mut left: usize = word.chars().map(cols).sum();
            let mut start = 0;
            let mut lead = lead;
            while start < word.len() {
                let rest = &word[start..];
                let gap = if lead && lines.last().unwrap().1 > 0.0 { space } else { 0.0 };
                let w = left as f32 * unit + pad;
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
                let mut taken = 0;
                for (i, c) in rest.char_indices() {
                    let n = cols(c);
                    let w = n as f32 * unit;
                    if cw + w > max && cut > 0 {
                        break;
                    }
                    cw += w;
                    taken += n;
                    cut = i + c.len_utf8();
                }
                let line = lines.last_mut().unwrap();
                add(&mut line.0, &rest[..cut], sp);
                line.1 = cw;
                start += cut;
                left -= taken;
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

    #[test]
    fn wrapping_fits_and_keeps_code_whole() {
        let spans = vec![Span::plain("History lives in SQLite under "), Span::mono("~/Library/Application Support/NyX"), Span::plain(". Nothing leaves the machine.")];
        let max = 300.0;
        let lines = wrap(&spans, 13.0, max, 0.6);
        assert!(lines.len() >= 2);
        for l in &lines {
            let w: f32 = l.iter().map(|s| width(&s.text, if s.mono { 12.0 } else { 13.0 }, s.mono.then_some(0.6)) + if s.mono { CODE_PAD } else { 0.0 }).sum();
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
