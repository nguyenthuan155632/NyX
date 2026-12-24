use std::fmt::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use pulldown_cmark::{
    CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, TextMergeStream, html,
};

use super::*;

// Markdown.

/// Full HTML document for a Markdown source.
#[cfg(test)]
pub fn markdown_page(src: &str, look: &Look) -> String {
    markdown_doc(src, "Markdown", look, None)
}

#[cfg(test)]
pub(super) fn markdown_doc(src: &str, title: &str, look: &Look, base: Option<&Path>) -> String {
    markdown_doc_until(src, title, look, base, &AtomicBool::new(false))
}

/// `base`: the folder the file is in, that relative image paths start from.
/// Gives up early, with an empty page, once `stop` is set.
pub(super) fn markdown_doc_until(src: &str, title: &str, look: &Look, base: Option<&Path>, stop: &AtomicBool) -> String {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut body = String::with_capacity(src.len() * 3 / 2 + 64);
    body.push_str("<article>\n");
    html::push_html(&mut body, markdown_events(src, base, stop).into_iter());
    body.push_str("</article>\n");
    document(title, "md", look, &body)
}

fn markdown_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
}

/// The parser's events, with heading ids, highlighted code blocks, bare
/// URLs made links and dangerous raw tags defused. None once `stop` is set.
fn markdown_events<'a>(src: &'a str, base: Option<&Path>, stop: &AtomicBool) -> Vec<Event<'a>> {
    let mut events: Vec<Event> =
        TextMergeStream::new(Parser::new_ext(src, markdown_options())).collect();
    if stop.load(Ordering::Relaxed) {
        return Vec::new();
    }
    add_heading_ids(&mut events);
    // Code highlighted so far may grow up to this.
    let mut highlight = MAX_HIGHLIGHT;

    let mut out = Vec::with_capacity(events.len());
    // A code block or front matter being collected: its info string and text.
    let mut code: Option<(Option<String>, bool, String)> = None;
    // Inside a link or an image, where text must not become a link.
    let mut linked = 0usize;
    // Raw `<a>` tags opened and not yet closed.
    let mut raw_anchors = 0usize;
    for (n, event) in events.into_iter().enumerate() {
        if n % 4096 == 0 && stop.load(Ordering::Relaxed) {
            return Vec::new();
        }
        if let Some((info, front, text)) = &mut code {
            match event {
                Event::Text(t) => text.push_str(&t),
                Event::End(TagEnd::CodeBlock | TagEnd::MetadataBlock(_)) => {
                    let block = code_block(info.as_deref(), *front, text, &mut highlight);
                    out.push(Event::Html(block.into()));
                    code = None;
                }
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let info = match kind {
                    CodeBlockKind::Fenced(info) => Some(info.to_string()),
                    CodeBlockKind::Indented => None,
                };
                code = Some((info, false, String::new()));
            }
            Event::Start(Tag::MetadataBlock(_)) => {
                code = Some((Some("yaml".into()), true, String::new()));
            }
            Event::Start(Tag::Image { link_type, dest_url, title, id }) => {
                linked += 1;
                // A local image comes through NyX's own scheme.
                let dest_url = base.and_then(|b| image_source(&dest_url, b)).map_or(dest_url, Into::into);
                out.push(Event::Start(Tag::Image { link_type, dest_url, title, id }));
            }
            Event::Start(t @ Tag::Link { .. }) => {
                linked += 1;
                out.push(Event::Start(t));
            }
            Event::End(t @ (TagEnd::Link | TagEnd::Image)) => {
                linked = linked.saturating_sub(1);
                out.push(Event::End(t));
            }
            Event::Html(h) => {
                raw_anchors = anchors(&h, raw_anchors);
                out.push(Event::Html(defuse(&h)));
            }
            Event::InlineHtml(h) => {
                raw_anchors = anchors(&h, raw_anchors);
                out.push(Event::InlineHtml(defuse(&h)));
            }
            Event::Text(t) if linked == 0 && raw_anchors == 0 => autolink(t, &mut out),
            e => out.push(e),
        }
    }
    out
}

/// GitHub-style ids for headings: lower case, punctuation dropped, spaces
/// made dashes, repeats numbered.
fn add_heading_ids(events: &mut [Event]) {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut i = 0;
    while i < events.len() {
        if let Event::Start(Tag::Heading { id: None, .. }) = &events[i] {
            let mut text = String::new();
            let mut j = i + 1;
            while j < events.len() {
                match &events[j] {
                    Event::End(TagEnd::Heading(_)) => break,
                    Event::Text(t) | Event::Code(t) => text.push_str(t),
                    _ => {}
                }
                j += 1;
            }
            let mut slug = String::new();
            for c in text.trim().chars().flat_map(char::to_lowercase) {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    slug.push(c);
                } else if c == ' ' {
                    slug.push('-');
                }
            }
            let n = seen.entry(slug.clone()).or_insert(0);
            if *n > 0 {
                slug = format!("{slug}-{n}");
            }
            *n += 1;
            if !slug.is_empty()
                && let Event::Start(Tag::Heading { id, .. }) = &mut events[i]
            {
                *id = Some(slug.into());
            }
            i = j;
        }
        i += 1;
    }
}

/// Raw HTML tags left as text: they would run code, load or embed
/// something, or move the page elsewhere.
const DEFUSED: &[&str] = &[
    "script", "iframe", "frame", "frameset", "object", "embed", "applet", "meta", "base", "link",
    "form", "portal",
];

/// `html` with the `<` of every tag in `DEFUSED` escaped, and every
/// `nyx-file:` in it made inert: only the URLs NyX writes itself load
/// through NyX (see `local_url`), never one written in the file.
fn defuse<'a>(html: &CowStr<'a>) -> CowStr<'a> {
    let html: CowStr<'a> = match find_ignore_case(html, LOCAL_SCHEME) {
        Some(_) => {
            let mut out = String::with_capacity(html.len());
            let mut rest: &str = html;
            while let Some(at) = find_ignore_case(rest, LOCAL_SCHEME) {
                out.push_str(&rest[..at]);
                out.push_str("nyx-blocked");
                rest = &rest[at + LOCAL_SCHEME.len()..];
            }
            out.push_str(rest);
            out.into()
        }
        None => html.clone(),
    };
    let lower = html.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut cuts = Vec::new();
    for (at, _) in lower.match_indices('<') {
        let name_at = at + 1 + usize::from(bytes.get(at + 1) == Some(&b'/'));
        let rest = &lower[name_at..];
        let hit = DEFUSED.iter().any(|tag| {
            rest.starts_with(tag)
                && rest[tag.len()..]
                    .bytes()
                    .next()
                    .is_none_or(|b| !b.is_ascii_alphanumeric() && b != b'-')
        });
        if hit {
            cuts.push(at);
        }
    }
    if cuts.is_empty() {
        return html;
    }
    let mut out = String::with_capacity(html.len() + cuts.len() * 3);
    let mut from = 0;
    for at in cuts {
        out.push_str(&html[from..at]);
        out.push_str("&lt;");
        from = at + 1;
    }
    out.push_str(&html[from..]);
    out.into()
}

/// Where `needle` (ASCII) first is in `text`, in any case.
pub(super) fn find_ignore_case(text: &str, needle: &str) -> Option<usize> {
    let (t, n) = (text.as_bytes(), needle.as_bytes());
    (0..(t.len() + 1).saturating_sub(n.len())).find(|&i| t[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// The count of open raw `<a>` tags after `html`.
fn anchors(html: &str, mut open: usize) -> usize {
    let lower = html.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for (at, _) in lower.match_indices('<') {
        let tag_end = |i: usize| {
            bytes
                .get(i)
                .is_none_or(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        };
        if bytes.get(at + 1) == Some(&b'a') && tag_end(at + 2) {
            open += 1;
        } else if lower[at..].starts_with("</a") && tag_end(at + 3) {
            open = open.saturating_sub(1);
        }
    }
    open
}

/// Pushes `text`, with bare `http://`, `https://` and `www.` URLs made
/// links, as GitHub does.
fn autolink<'a>(text: CowStr<'a>, out: &mut Vec<Event<'a>>) {
    let urls = find_urls(&text);
    if urls.is_empty() {
        out.push(Event::Text(text));
        return;
    }
    let mut from = 0;
    for (start, end) in urls {
        if start > from {
            out.push(Event::Text(text[from..start].to_string().into()));
        }
        let url = &text[start..end];
        let href = if url.len() >= 4 && url[..4].eq_ignore_ascii_case("www.") {
            format!("https://{url}")
        } else {
            url.to_string()
        };
        out.push(Event::Start(Tag::Link {
            link_type: LinkType::Autolink,
            dest_url: href.into(),
            title: "".into(),
            id: "".into(),
        }));
        out.push(Event::Text(url.to_string().into()));
        out.push(Event::End(TagEnd::Link));
        from = end;
    }
    if from < text.len() {
        out.push(Event::Text(text[from..].to_string().into()));
    }
}

/// Byte ranges of the bare URLs in `text`, by GitHub's rules: at the start
/// or after a space or `*_~(`, up to a space or `<`, without trailing
/// punctuation or an unmatched `)`.
fn find_urls(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let prefix = ["https://", "http://", "www."].into_iter().find(|p| {
            rest.len() >= p.len() && rest.as_bytes()[..p.len()].eq_ignore_ascii_case(p.as_bytes())
        });
        let starts = text[..i]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || matches!(c, '*' | '_' | '~' | '('));
        if let (Some(p), true) = (prefix, starts) {
            let len = rest
                .find(|c: char| c.is_whitespace() || c == '<')
                .unwrap_or(rest.len());
            let mut url = &rest[..len];
            loop {
                let before = url.len();
                url =
                    url.trim_end_matches(['?', '!', '.', ',', ':', '*', '_', '~', '\'', '"', ';']);
                if url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
                    url = &url[..url.len() - 1];
                }
                if url.len() == before {
                    break;
                }
            }
            let host = url.get(p.len()..).and_then(|h| h.chars().next());
            if host.is_some_and(|c| c.is_alphanumeric()) {
                found.push((i, i + url.len()));
                i += url.len();
                continue;
            }
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    found
}

/// The language class of a fence's info string: its first word, with only
/// `[A-Za-z0-9_+-.#]` kept.
fn fence_class(info: &str) -> String {
    info.split(|c: char| c.is_whitespace() || c == ',')
        .next()
        .unwrap_or("")
        .trim_start_matches(['{', '.'])
        .trim_end_matches('}')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-' | '.' | '#'))
        .collect()
}

/// A code block, highlighted when its language is known, as far as
/// `budget` (bytes, used up by this block) goes: past that, on a line
/// boundary, plain text.
fn code_block(info: Option<&str>, front_matter: bool, text: &str, budget: &mut usize) -> String {
    let text = text.strip_suffix('\n').unwrap_or(text);
    let mut out = String::with_capacity(text.len() * 2 + 64);
    out.push_str(if front_matter {
        "<pre class=\"front-matter\"><code"
    } else {
        "<pre><code"
    });
    let class = info.map(fence_class).unwrap_or_default();
    if !class.is_empty() {
        let _ = write!(out, " class=\"language-{}\"", escape(&class));
    }
    out.push('>');
    let lang = info.and_then(nyx_edit::lang::for_fence);
    // The part highlighted: all of it, or the lines that fit the budget.
    let head = match lang {
        Some(_) if text.len() <= *budget => text,
        Some(_) => text.as_bytes()[..*budget].iter().rposition(|&b| b == b'\n').map_or("", |at| &text[..at]),
        None => "",
    };
    // A block cut short uses up the rest.
    *budget = if lang.is_some() && head.len() < text.len() { 0 } else { budget.saturating_sub(head.len()) };
    let lines = lang.filter(|_| !head.is_empty()).and_then(|lang| nyx_edit::highlight::highlight_text(lang, head));
    let tail = match &lines {
        Some(_) if head.len() < text.len() => Some(&text[head.len()..]),
        _ => None,
    };
    match lines {
        Some(lines) => {
            for (n, (line, spans)) in head.split('\n').zip(&lines).enumerate() {
                if n > 0 {
                    out.push('\n');
                }
                let line = line.strip_suffix('\r').unwrap_or(line);
                let mut at = 0;
                for span in spans {
                    let (Some(styled), Some(before)) =
                        (line.get(span.start..span.end), line.get(at..span.start))
                    else {
                        continue;
                    };
                    escape_into(&mut out, before);
                    out.push_str("<span style=\"");
                    let mut sep = "";
                    if let Some([r, g, b]) = span.style.fg {
                        let _ = write!(out, "color:#{r:02x}{g:02x}{b:02x}");
                        sep = ";";
                    }
                    if span.style.bold {
                        let _ = write!(out, "{sep}font-weight:600");
                        sep = ";";
                    }
                    if span.style.italic {
                        let _ = write!(out, "{sep}font-style:italic");
                    }
                    out.push_str("\">");
                    escape_into(&mut out, styled);
                    out.push_str("</span>");
                    at = span.end;
                }
                escape_into(&mut out, line.get(at..).unwrap_or(""));
            }
            if let Some(tail) = tail {
                escape_into(&mut out, &tail.replace('\r', ""));
            }
        }
        None => escape_into(&mut out, text),
    }
    out.push_str("</code></pre>\n");
    out
}
