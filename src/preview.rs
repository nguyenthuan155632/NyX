//! Previews: Markdown, images, HTML and CSV shown as web pages over a pane.
//!
//! This module only writes the pages. Markdown, CSV and image pages are
//! generated here; an HTML file is shown as itself. Generated pages need no
//! script and no network: they carry their own stylesheet, and a
//! Content-Security-Policy that allows only `file:` and `data:` images on
//! top of the native blocks. Every piece of user data put in a page (file
//! names, cell text, code, titles) is escaped.

use std::fmt::Write as _;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use pulldown_cmark::{
    CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, TextMergeStream, html,
};

pub const MAX_ROWS: usize = 5_000;
pub const MAX_COLS: usize = 200;
/// Cell text rendered, in bytes, over all cells.
pub const MAX_CELL_TEXT: usize = 2 << 20;
/// Larger Markdown files get a notice page instead.
pub const MAX_MARKDOWN: u64 = 8 << 20;

/// How much of a CSV file the delimiter is guessed from.
const SNIFF_BYTES: usize = 64 << 10;
/// How much of an SVG file is read to find its size.
const SVG_HEAD: u64 = 256 << 10;

/// The kinds of file NyX previews.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Markdown,
    Image,
    Html,
    Csv,
}

impl Kind {
    /// By extension, ignoring case. A dotfile such as `.md` has no extension.
    pub fn of(path: &Path) -> Option<Kind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "md" | "markdown" | "mdown" | "mkd" => Kind::Markdown,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tiff" | "tif" | "heic"
            | "heif" | "avif" | "svg" => Kind::Image,
            "html" | "htm" | "xhtml" => Kind::Html,
            "csv" | "tsv" => Kind::Csv,
            _ => return None,
        })
    }

    /// NyX writes the page (all but Html).
    pub fn generated(self) -> bool {
        self != Kind::Html
    }

    /// It has a text source that opens in the editor (all but Image).
    pub fn has_source(self) -> bool {
        self != Kind::Image
    }
}

/// What generated pages look like: NyX's colours and fonts.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// Text.
    pub fg: [u8; 3],
    /// The window's background. Pages stay transparent; this only fills
    /// what must hide what scrolls under it (the sticky table header).
    pub bg: [u8; 3],
    /// Secondary text: captions, row numbers, footers.
    pub dim: [u8; 3],
    /// Links, focus, task boxes.
    pub accent: [u8; 3],
    /// ANSI palette, normal then bright.
    pub palette: [[u8; 3]; 16],
    /// The mono font family, e.g. "Menlo".
    pub mono: String,
    /// In CSS px (= points).
    pub mono_size: f32,
}

/// The policy every generated page carries.
const CSP: &str = "default-src 'none'; img-src nyx-file: data:; media-src nyx-file: data:; \
font-src file: data:; style-src 'unsafe-inline'; script-src 'none'; base-uri 'none'; \
form-action 'none'";

/// The stylesheet of every generated page. Colours come from the `:root`
/// variables `root_vars` writes, as space-separated RGB triples.
const STYLE: &str = r#"* { box-sizing: border-box; }
html, body { background: transparent; margin: 0; }
body {
  color: rgb(var(--fg));
  font: 15px/1.6 Inter, system-ui, -apple-system, sans-serif;
  -webkit-font-smoothing: antialiased;
  -webkit-text-size-adjust: none;
}
a { color: rgb(var(--accent)); text-decoration: none; }
a:hover { text-decoration: underline; }
::selection { background: rgb(var(--accent) / .28); }
code, kbd, pre, samp, .grid {
  font-family: var(--mono), ui-monospace, Menlo, monospace;
  font-size: var(--mono-size);
}

/* Markdown */
.md article { max-width: 900px; margin: 0 auto; padding: 28px 40px 64px; overflow-wrap: break-word; }
.md article > :first-child { margin-top: 0; }
.md article > :last-child { margin-bottom: 0; }
.md h1, .md h2, .md h3, .md h4, .md h5, .md h6 { margin: 1.6em 0 .6em; font-weight: 600; line-height: 1.25; }
.md h1 { font-size: 2em; padding-bottom: .3em; border-bottom: 1px solid rgb(var(--fg) / .12); }
.md h2 { font-size: 1.5em; padding-bottom: .3em; border-bottom: 1px solid rgb(var(--fg) / .12); }
.md h3 { font-size: 1.25em; }
.md h4 { font-size: 1em; }
.md h5 { font-size: .875em; }
.md h6 { font-size: .85em; color: rgb(var(--dim)); }
.md p, .md ul, .md ol, .md dl, .md blockquote, .md pre, .md table, .md details { margin: 0 0 1em; }
.md ul, .md ol { padding-left: 2em; }
.md li + li { margin-top: .25em; }
.md li > p { margin: .5em 0; }
.md li > ul, .md li > ol { margin: .25em 0 0; }
.md li:has(> input[type=checkbox]) { list-style: none; }
.md input[type=checkbox] { accent-color: rgb(var(--accent)); margin: 0 .45em .2em -1.4em; vertical-align: middle; }
.md blockquote { padding: 0 1em; color: rgb(var(--dim)); border-left: .25em solid rgb(var(--fg) / .2); }
.md blockquote > :last-child { margin-bottom: 0; }
.md hr { height: 1px; border: 0; margin: 1.6em 0; background: rgb(var(--fg) / .15); }
.md img { max-width: 100%; }
.md del { color: rgb(var(--dim)); }
.md mark { color: inherit; background: rgb(var(--c11) / .25); }
.md code { padding: .15em .4em; border-radius: 5px; background: rgb(var(--fg) / .09); }
.md pre {
  padding: 14px 16px; overflow: auto; line-height: 1.45; border-radius: 8px;
  background: rgb(var(--fg) / .055); border: 1px solid rgb(var(--fg) / .08);
}
.md pre code { padding: 0; border-radius: 0; background: none; white-space: pre; }
.md pre.front-matter { color: rgb(var(--dim)); }
.md kbd {
  padding: .1em .4em; border-radius: 5px; font-size: .85em;
  border: 1px solid rgb(var(--fg) / .2); border-bottom-width: 2px;
}
.md table { display: block; width: max-content; max-width: 100%; overflow: auto; border-collapse: collapse; }
.md th, .md td { padding: 6px 13px; border: 1px solid rgb(var(--fg) / .14); }
.md th { font-weight: 600; background: rgb(var(--fg) / .05); }
.md tbody tr:nth-child(2n) td { background: rgb(var(--fg) / .03); }
.md sup { line-height: 0; }
.md .footnote-definition { display: flex; gap: .5em; font-size: .875em; color: rgb(var(--dim)); margin: .4em 0; }
.md .footnote-definition:first-of-type { margin-top: 2.4em; padding-top: 1em; border-top: 1px solid rgb(var(--fg) / .12); }
.md .footnote-definition p { margin: 0; }
.md blockquote[class^=markdown-alert] { color: inherit; border-left-color: var(--alert); }
.md blockquote[class^=markdown-alert]::before { display: block; font-weight: 600; color: var(--alert); margin-bottom: .25em; }
.md .markdown-alert-note { --alert: rgb(var(--c12)); }
.md .markdown-alert-note::before { content: "Note"; }
.md .markdown-alert-tip { --alert: rgb(var(--c10)); }
.md .markdown-alert-tip::before { content: "Tip"; }
.md .markdown-alert-important { --alert: rgb(var(--c13)); }
.md .markdown-alert-important::before { content: "Important"; }
.md .markdown-alert-warning { --alert: rgb(var(--c11)); }
.md .markdown-alert-warning::before { content: "Warning"; }
.md .markdown-alert-caution { --alert: rgb(var(--c9)); }
.md .markdown-alert-caution::before { content: "Caution"; }

/* CSV */
.grid { border-collapse: separate; border-spacing: 0; width: max-content; line-height: 1.5; }
.grid th, .grid td {
  padding: 3px 12px; text-align: left; vertical-align: top; white-space: pre;
  max-width: 36em; overflow: hidden; text-overflow: ellipsis;
  border-bottom: 1px solid rgb(var(--fg) / .07); border-right: 1px solid rgb(var(--fg) / .05);
}
.grid thead th {
  position: sticky; top: 0; z-index: 2; font-weight: 600;
  background: rgb(var(--bg) / .94); border-bottom: 1px solid rgb(var(--fg) / .2);
}
.grid tbody tr:nth-child(2n) td { background: rgb(var(--fg) / .035); }
.grid .n { text-align: right; font-variant-numeric: tabular-nums; }
.grid .row {
  position: sticky; left: 0; z-index: 1; text-align: right; color: rgb(var(--dim));
  font-variant-numeric: tabular-nums; background: rgb(var(--bg) / .94);
}
.grid tbody tr:nth-child(2n) td.row { background: rgb(var(--bg) / .94); }
.grid thead th.row { z-index: 3; }
.foot { margin: 0; padding: 10px 16px 16px; color: rgb(var(--dim)); font-size: 13px; }

/* Image */
.img { min-height: 100vh; display: flex; flex-direction: column; }
.img #zoom { display: none; }
.img label { display: block; margin: auto; padding: 16px 16px 0; line-height: 0; cursor: zoom-in; }
.img label img {
  display: block; max-width: calc(100vw - 32px); max-height: calc(100vh - 56px);
  object-fit: contain;
}
.img #zoom:checked + label { cursor: zoom-out; }
.img #zoom:checked + label img { max-width: none; max-height: none; }
.img .cap {
  margin: 0; padding: 8px 16px 12px; text-align: center; font-size: 12px;
  color: rgb(var(--dim)); white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
}

/* Notice */
.notice { min-height: 100vh; display: flex; flex-direction: column; align-items: center; justify-content: center; padding: 24px; text-align: center; }
.notice h1 { margin: 0 0 .4em; font-size: 17px; font-weight: 600; }
.notice p { margin: 0; max-width: 36em; color: rgb(var(--dim)); }
"#;

/// HTML-escape & < > " ' .
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    escape_into(&mut out, text);
    out
}

fn escape_into(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
}

/// A CSS string literal: everything but letters, digits, space, `-`, `_`
/// and `.` is written as a hex escape, so nothing can end the string or the
/// style element.
fn css_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
            out.push(c);
        } else {
            let _ = write!(out, "\\{:x} ", c as u32);
        }
    }
    out.push('"');
    out
}

/// The `:root` block of a page: the look's colours as RGB triples and its mono font.
fn root_vars(look: &Look) -> String {
    let rgb = |c: [u8; 3]| format!("{} {} {}", c[0], c[1], c[2]);
    let luma = |c: [u8; 3]| 0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32;
    let scheme = if luma(look.bg) > 140.0 {
        "light"
    } else {
        "dark"
    };
    let mono = look.mono.trim();
    let mono = if mono.is_empty() {
        "ui-monospace".to_string()
    } else {
        css_string(mono)
    };
    let size = if look.mono_size.is_finite() && look.mono_size > 0.0 {
        look.mono_size.min(200.0)
    } else {
        13.0
    };
    let mut out = String::from(":root {\n");
    let _ = writeln!(out, "  color-scheme: {scheme};");
    let _ = writeln!(out, "  --fg: {};", rgb(look.fg));
    let _ = writeln!(out, "  --bg: {};", rgb(look.bg));
    let _ = writeln!(out, "  --dim: {};", rgb(look.dim));
    let _ = writeln!(out, "  --accent: {};", rgb(look.accent));
    for (i, c) in look.palette.iter().enumerate() {
        let _ = writeln!(out, "  --c{i}: {};", rgb(*c));
    }
    let _ = writeln!(out, "  --mono: {mono};");
    let _ = writeln!(out, "  --mono-size: {size}px;");
    out.push_str("}\n");
    out
}

/// A whole generated document around `body`.
fn document(title: &str, class: &str, look: &Look, body: &str) -> String {
    let mut out = String::with_capacity(body.len() + STYLE.len() + 1024);
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    let _ = writeln!(
        out,
        "<meta http-equiv=\"Content-Security-Policy\" content=\"{CSP}\">"
    );
    out.push_str("<meta name=\"viewport\" content=\"width=device-width\">\n<title>");
    escape_into(&mut out, title);
    out.push_str("</title>\n<style>\n");
    out.push_str(&root_vars(look));
    out.push_str(STYLE);
    let _ = write!(out, "</style>\n</head>\n<body class=\"{class}\">\n");
    out.push_str(body);
    out.push_str("</body>\n</html>\n");
    out
}

/// A page that only says something (a file too large or unreadable): a title and a line of text.
#[cfg(test)]
pub fn notice_page(title: &str, text: &str, look: &Look) -> String {
    notice_doc(title, title, text, look)
}

fn notice_doc(name: &str, title: &str, text: &str, look: &Look) -> String {
    let body = format!("<h1>{}</h1>\n<p>{}</p>\n", escape(title), escape(text));
    document(name, "notice", look, &body)
}

// Markdown.

/// Full HTML document for a Markdown source.
#[cfg(test)]
pub fn markdown_page(src: &str, look: &Look) -> String {
    markdown_doc(src, "Markdown", look, None)
}

/// `base`: the folder the file is in, that relative image paths start from.
fn markdown_doc(src: &str, title: &str, look: &Look, base: Option<&Path>) -> String {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut body = String::with_capacity(src.len() * 3 / 2 + 64);
    body.push_str("<article>\n");
    html::push_html(&mut body, markdown_events(src, base).into_iter());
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
/// URLs made links and dangerous raw tags defused.
fn markdown_events<'a>(src: &'a str, base: Option<&Path>) -> Vec<Event<'a>> {
    let mut events: Vec<Event> =
        TextMergeStream::new(Parser::new_ext(src, markdown_options())).collect();
    add_heading_ids(&mut events);

    let mut out = Vec::with_capacity(events.len());
    // A code block or front matter being collected: its info string and text.
    let mut code: Option<(Option<String>, bool, String)> = None;
    // Inside a link or an image, where text must not become a link.
    let mut linked = 0usize;
    // Raw `<a>` tags opened and not yet closed.
    let mut raw_anchors = 0usize;
    for event in events {
        if let Some((info, front, text)) = &mut code {
            match event {
                Event::Text(t) => text.push_str(&t),
                Event::End(TagEnd::CodeBlock | TagEnd::MetadataBlock(_)) => {
                    let block = code_block(info.as_deref(), *front, text);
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

/// `html` with the `<` of every tag in `DEFUSED` escaped.
fn defuse<'a>(html: &CowStr<'a>) -> CowStr<'a> {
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
        return html.clone();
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

/// A code block, highlighted when its language is known.
fn code_block(info: Option<&str>, front_matter: bool, text: &str) -> String {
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
    let lines = info
        .and_then(nyx_edit::lang::for_fence)
        .and_then(|lang| nyx_edit::highlight::highlight_text(lang, text));
    match lines {
        Some(lines) => {
            for (n, (line, spans)) in text.split('\n').zip(&lines).enumerate() {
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
        }
        None => escape_into(&mut out, text),
    }
    out.push_str("</code></pre>\n");
    out
}

// CSV.

/// Full HTML document for CSV/TSV bytes; `tab` true for .tsv (tab-separated, no sniffing).
#[cfg(test)]
pub fn csv_page(bytes: &[u8], tab: bool, look: &Look) -> String {
    let title = if tab { "TSV" } else { "CSV" };
    csv_doc(
        bytes,
        &bytes[..bytes.len().min(SNIFF_BYTES)],
        tab,
        title,
        look,
    )
}

/// What was read of a CSV file.
struct Table {
    header: Vec<String>,
    rows: Vec<Vec<String>>,
    /// Data rows in the file.
    total_rows: usize,
    /// The widest row's width, header included.
    total_cols: usize,
    text_cut: bool,
}

fn read_table(input: impl Read, delimiter: u8) -> Option<Table> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(input);
    let mut record = csv::ByteRecord::new();
    let mut budget = MAX_CELL_TEXT;
    let mut text_cut = false;
    let cells = |record: &csv::ByteRecord, budget: &mut usize, cut: &mut bool| {
        record
            .iter()
            .take(MAX_COLS)
            .map(|field| cell_text(field, budget, cut))
            .collect::<Vec<_>>()
    };
    if !matches!(reader.read_byte_record(&mut record), Ok(true)) {
        return None;
    }
    let header = cells(&record, &mut budget, &mut text_cut);
    let mut total_cols = record.len();
    let mut rows = Vec::new();
    let mut total_rows = 0;
    while let Ok(true) = reader.read_byte_record(&mut record) {
        total_rows += 1;
        total_cols = total_cols.max(record.len());
        if rows.len() < MAX_ROWS && !text_cut {
            rows.push(cells(&record, &mut budget, &mut text_cut));
        }
    }
    Some(Table {
        header,
        rows,
        total_rows,
        total_cols,
        text_cut,
    })
}

/// A cell's text, lossy UTF-8 with CRLF made LF, cut where the budget ends.
fn cell_text(field: &[u8], budget: &mut usize, cut: &mut bool) -> String {
    if *budget == 0 {
        *cut = true;
        return String::new();
    }
    let text = String::from_utf8_lossy(field);
    let text = if text.contains('\r') {
        text.replace("\r\n", "\n")
    } else {
        text.into_owned()
    };
    if text.len() <= *budget {
        *budget -= text.len();
        return text;
    }
    let mut end = *budget;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    *budget = 0;
    *cut = true;
    format!("{}…", &text[..end])
}

/// A number as spreadsheets show them: optional sign, digits with optional
/// thousands separators, optional decimals, optional exponent, optional `%`.
fn is_number(text: &str) -> bool {
    let s = text.trim();
    let s = s.strip_suffix('%').unwrap_or(s);
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    let (mantissa, exponent) = match s.find(['e', 'E']) {
        Some(at) => (&s[..at], Some(&s[at + 1..])),
        None => (s, None),
    };
    if let Some(e) = exponent {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);
        if e.is_empty() || !e.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    let (int, frac) = match mantissa.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (mantissa, None),
    };
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let int_ok = if int.contains(',') {
        let mut groups = int.split(',');
        let first = groups.next().unwrap_or("");
        digits(first) && first.len() <= 3 && groups.all(|g| g.len() == 3 && digits(g))
    } else {
        int.is_empty() || digits(int)
    };
    match frac {
        Some(f) => int_ok && digits(f),
        None => int_ok && !int.is_empty(),
    }
}

fn csv_doc(input: impl Read, sample: &[u8], tab: bool, title: &str, look: &Look) -> String {
    let delimiter = if tab { b'\t' } else { sniff_delimiter(sample) };
    let Some(table) = read_table(input, delimiter) else {
        return notice_doc(title, "Empty file", "There is nothing to show.", look);
    };
    let cols = table.total_cols.min(MAX_COLS);
    let numeric: Vec<bool> = (0..cols)
        .map(|c| {
            let mut any = false;
            let all = table.rows.iter().all(|row| match row.get(c) {
                Some(cell) if !cell.trim().is_empty() => {
                    any = true;
                    is_number(cell)
                }
                _ => true,
            });
            any && all
        })
        .collect();

    let mut body = String::with_capacity(MAX_CELL_TEXT.min(table.rows.len() * cols * 16) + 1024);
    body.push_str("<table class=\"grid\">\n<thead><tr><th class=\"row\"></th>");
    for (c, &n) in numeric.iter().enumerate() {
        cell(
            &mut body,
            "th",
            table.header.get(c).map_or("", String::as_str),
            n,
        );
    }
    body.push_str("</tr></thead>\n<tbody>\n");
    for (i, row) in table.rows.iter().enumerate() {
        let _ = write!(body, "<tr><td class=\"row\">{}</td>", i + 1);
        for (c, &n) in numeric.iter().enumerate() {
            cell(&mut body, "td", row.get(c).map_or("", String::as_str), n);
        }
        body.push_str("</tr>\n");
    }
    body.push_str("</tbody>\n</table>\n");
    if let Some(foot) = csv_footer(
        table.rows.len(),
        table.total_rows,
        cols,
        table.total_cols,
        table.text_cut,
    ) {
        let _ = writeln!(body, "<p class=\"foot\">{}</p>", escape(&foot));
    }
    document(title, "csv", look, &body)
}

/// One table cell; long text also goes in its tooltip, as the cell may cut it.
fn cell(out: &mut String, tag: &str, text: &str, numeric: bool) {
    let _ = write!(out, "<{tag}");
    if numeric {
        out.push_str(" class=\"n\"");
    }
    if text.chars().count() > 48 || text.contains('\n') {
        out.push_str(" title=\"");
        escape_into(out, text);
        out.push('"');
    }
    out.push('>');
    escape_into(out, text);
    let _ = write!(out, "</{tag}>");
}

/// The CSV delimiter of a .csv sample: comma, semicolon or tab, whichever splits the first lines (outside quotes) most consistently into more than one field; comma when unsure.
pub fn sniff_delimiter(sample: &[u8]) -> u8 {
    const CANDIDATES: [u8; 3] = *b",;\t";
    const LINES: usize = 50;
    // Fields per line for each candidate.
    let mut counts: Vec<[usize; 3]> = Vec::new();
    let mut line = [1usize; 3];
    let mut quoted = false;
    let mut blank = true;
    let mut complete = false;
    for &b in sample {
        complete = false;
        match b {
            b'"' => {
                quoted = !quoted;
                blank = false;
            }
            b'\n' if !quoted => {
                if !blank {
                    counts.push(line);
                    if counts.len() == LINES {
                        complete = true;
                        break;
                    }
                }
                line = [1; 3];
                blank = true;
                complete = true;
            }
            b'\r' => {}
            _ if !quoted => {
                if let Some(i) = CANDIDATES.iter().position(|&d| d == b) {
                    line[i] += 1;
                }
                blank = false;
            }
            _ => blank = false,
        }
    }
    // The last line counts unless the sample cut it short.
    if !complete && !blank && (counts.is_empty() || sample.len() < SNIFF_BYTES) {
        counts.push(line);
    }
    if counts.is_empty() {
        return b',';
    }
    let mut best: Option<(usize, usize, usize)> = None; // (lines agreeing, fields, candidate)
    for i in 0..CANDIDATES.len() {
        let mut tally: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        for c in &counts {
            *tally.entry(c[i]).or_insert(0) += 1;
        }
        let (fields, agree) = tally
            .into_iter()
            .max_by_key(|&(fields, n)| (n, fields))
            .unwrap_or((1, 0));
        if fields < 2 {
            continue;
        }
        if best.is_none_or(|(a, f, _)| (agree, fields) > (a, f)) {
            best = Some((agree, fields, i));
        }
    }
    best.map_or(b',', |(_, _, i)| CANDIDATES[i])
}

/// `n` with thousands separators: 81,220.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", grouped(n), if n == 1 { one } else { many })
}

/// The footer saying what was left out, e.g. "Showing the first 5,000 of 81,220 rows", with "and the first 200 of 340 columns" and/or a note that text was cut at 2 MB when those apply; None when everything is shown.
pub fn csv_footer(
    rows_shown: usize,
    rows: usize,
    cols_shown: usize,
    cols: usize,
    text_cut: bool,
) -> Option<String> {
    let mut parts = Vec::new();
    if rows_shown < rows {
        parts.push(format!(
            "the first {} of {}",
            grouped(rows_shown),
            plural(rows, "row", "rows")
        ));
    }
    if cols_shown < cols {
        parts.push(format!(
            "the first {} of {}",
            grouped(cols_shown),
            plural(cols, "column", "columns")
        ));
    }
    let cut = format!("cell text was cut at {}", format_size(MAX_CELL_TEXT as u64));
    match (parts.is_empty(), text_cut) {
        (true, false) => None,
        (true, true) => {
            let mut s = cut;
            s[..1].make_ascii_uppercase();
            Some(s)
        }
        (false, _) => {
            let mut s = format!("Showing {}", parts.join(" and "));
            if text_cut {
                let _ = write!(s, "; {cut}");
            }
            Some(s)
        }
    }
}

// Images.

/// A file size as people read it: "512 bytes", "820 KB", "1.2 MB".
fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes == 1 {
        return "1 byte".into();
    }
    if bytes < 1024 {
        return format!("{bytes} bytes");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    // KB are whole; larger units keep one decimal, dropped when it is 0.
    while unit + 1 < UNITS.len()
        && (if unit == 0 {
            value.round()
        } else {
            (value * 10.0).round() / 10.0
        }) >= 1024.0
    {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} KB", value.round())
    } else {
        let s = format!("{value:.1}");
        format!("{} {}", s.strip_suffix(".0").unwrap_or(&s), UNITS[unit])
    }
}

/// Full HTML document showing image `file` (absolute path), named `name`, `pixels` (w, h) when known, `bytes` its file size.
pub fn image_page(
    name: &str,
    file: &Path,
    pixels: Option<(u32, u32)>,
    bytes: u64,
    look: &Look,
) -> String {
    let mut caption = name.to_string();
    if let Some((w, h)) = pixels {
        let _ = write!(caption, " · {w} × {h}");
    }
    let _ = write!(caption, " · {}", format_size(bytes));
    let body = format!(
        "<input type=\"checkbox\" id=\"zoom\">\n<label for=\"zoom\"><img src=\"{}\" alt=\"{}\"></label>\n<p class=\"cap\">{}</p>\n",
        escape(&local_url(file)),
        escape(name),
        escape(&caption),
    );
    document(name, "img", look, &body)
}

/// Width and height of an SVG from its root element's width/height attributes (px or unitless numbers, rounded), else from its viewBox; None when neither.
pub fn svg_size(text: &str) -> Option<(u32, u32)> {
    let attrs = svg_root_attrs(text)?;
    let get = |name: &str| {
        attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    let length = |v: Option<&str>| -> Option<f64> {
        let v = v?.trim();
        let v = v.strip_suffix("px").unwrap_or(v).trim_end();
        let n: f64 = v.parse().ok()?;
        (n.is_finite() && n > 0.0).then_some(n)
    };
    let view = get("viewBox").and_then(|v| {
        let nums: Vec<f64> = v
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        match nums[..] {
            [_, _, w, h] if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 => Some((w, h)),
            _ => None,
        }
    });
    let (w, h) = match (length(get("width")), length(get("height")), view) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some((vw, vh))) => (w, w * vh / vw),
        (None, Some(h), Some((vw, vh))) => (h * vw / vh, h),
        (_, _, Some(v)) => v,
        _ => return None,
    };
    let px = |n: f64| (n.round() >= 1.0 && n.round() <= u32::MAX as f64).then(|| n.round() as u32);
    Some((px(w)?, px(h)?))
}

/// The attributes of the first `<svg` element outside comments.
fn svg_root_attrs(text: &str) -> Option<Vec<(String, String)>> {
    let mut rest = text;
    let start = loop {
        let at = rest.find('<')?;
        rest = &rest[at..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = &after[after.find("-->")? + 3..];
            continue;
        }
        let name = &rest[1..];
        let is_svg = name.len() >= 3
            && name[..3].eq_ignore_ascii_case("svg")
            && name[3..]
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_whitespace() || b == b'>' || b == b'/');
        if is_svg {
            break &rest[4..];
        }
        rest = &rest[1..];
    };
    let mut attrs = Vec::new();
    let mut s = start;
    loop {
        s = s.trim_start();
        if s.is_empty() || s.starts_with('>') || s.starts_with('/') {
            break;
        }
        let name_len = s
            .find(|c: char| c.is_whitespace() || c == '=' || c == '>' || c == '/')
            .unwrap_or(s.len());
        let name = &s[..name_len];
        s = s[name_len..].trim_start();
        let mut value = String::new();
        if let Some(after) = s.strip_prefix('=') {
            let after = after.trim_start();
            match after.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let end = after[1..].find(q)?;
                    value = after[1..1 + end].to_string();
                    s = &after[end + 2..];
                }
                _ => {
                    let end = after
                        .find(|c: char| c.is_whitespace() || c == '>')
                        .unwrap_or(after.len());
                    value = after[..end].to_string();
                    s = &after[end..];
                }
            }
        }
        if name.is_empty() {
            break;
        }
        attrs.push((name.to_string(), value));
    }
    Some(attrs)
}

// URLs and rules.

/// `file:` URL of an absolute path, percent-encoded byte by byte (keep A-Z a-z 0-9 - . _ ~ and /; encode everything else, so spaces, #, ?, %, quotes, non-ASCII and non-UTF-8 bytes are safe), e.g. file:///Users/a/My%20File%23.md
pub fn file_url(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let bytes = path.as_os_str().as_bytes();
    let mut out = String::with_capacity(bytes.len() + 16);
    out.push_str("file://");
    if bytes.first() != Some(&b'/') {
        out.push('/');
    }
    for &b in bytes {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// The scheme generated pages load local files through: NyX serves them
/// itself (see `webview`), only from the previewed file's folder and below.
pub const LOCAL_SCHEME: &str = "nyx-file";

/// The `nyx-file:` URL of an absolute path, encoded as `file_url` does.
pub fn local_url(path: &Path) -> String {
    format!("{LOCAL_SCHEME}{}", &file_url(path)["file".len()..])
}

/// The path a `nyx-file:` URL names, its bytes percent-decoded; the query
/// and fragment are left out. `None` for another scheme or a URL that is
/// not an absolute path.
pub fn local_path(url: &str) -> Option<std::path::PathBuf> {
    let rest = url.strip_prefix(LOCAL_SCHEME)?.strip_prefix("://")?;
    // An empty host only.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let path = rest.split(['?', '#']).next()?;
    path.starts_with('/').then(|| decode_path(path))?
}

/// `%XX` decoded to bytes; `None` for a broken escape or a NUL.
fn decode_path(text: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            i += 2;
            u8::from_str_radix(hex, 16).ok()?
        } else {
            bytes[i]
        };
        if b == 0 {
            return None;
        }
        out.push(b);
        i += 1;
    }
    Some(std::path::PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// Where an image of a Markdown file in folder `base` loads from: a
/// relative path, an absolute one or a `file:` URL becomes a `nyx-file:`
/// URL; `None` (left as it is) for any other URL.
fn image_source(dest: &str, base: &Path) -> Option<String> {
    let scheme = dest.split_once(':').filter(|(s, _)| !s.is_empty() && !s.contains(['/', '?', '#']));
    let path = match scheme {
        Some((s, rest)) if s.eq_ignore_ascii_case("file") => {
            let rest = rest.strip_prefix("//")?;
            let rest = rest.strip_prefix("localhost").unwrap_or(rest);
            decode_path(rest.split(['?', '#']).next()?)?
        }
        Some(_) => return None,
        None => {
            let path = decode_path(dest.split(['?', '#']).next()?)?;
            if path.as_os_str().is_empty() {
                return None;
            }
            base.join(path)
        }
    };
    path.is_absolute().then(|| local_url(&path))
}

/// The MIME type of what NyX serves to a page, by extension: images only.
pub fn image_mime(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "tif" | "tiff" => "image/tiff",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// The same for a directory, always ending with `/` (the base URL generated pages are loaded with).
#[cfg(test)]
pub fn dir_url(dir: &Path) -> String {
    let mut url = file_url(dir);
    if !url.ends_with('/') {
        url.push('/');
    }
    url
}

/// JSON for WKContentRuleListStore: block every load, then let file:, data:, about: and blob: URLs through (first rule url-filter ".*" action block, then one "ignore-previous-rules" rule per allowed scheme, url-filter anchored like "^file:"). Must be valid JSON WebKit accepts.
pub fn content_rules() -> String {
    let mut out = String::from(r#"[{"trigger":{"url-filter":".*"},"action":{"type":"block"}}"#);
    for scheme in ["file", "data", "about", "blob", LOCAL_SCHEME] {
        let _ = write!(
            out,
            r#",{{"trigger":{{"url-filter":"^{scheme}:"}},"action":{{"type":"ignore-previous-rules"}}}}"#
        );
    }
    out.push(']');
    out
}

// Pages from files.

/// The page for `path` of `kind` (not Html: for Html return a notice page saying it is shown as itself): reads the file itself with the caps below; an unreadable/missing file gives a notice page. `pixels` is for images (the caller measures them).
pub fn page(path: &Path, kind: Kind, look: &Look, pixels: Option<(u32, u32)>) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let unreadable =
        |e: std::io::Error| notice_doc(&name, &format!("Can't open {name}"), &e.to_string(), look);
    let meta = match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => {
            return notice_doc(
                &name,
                &format!("Can't open {name}"),
                "It is a folder.",
                look,
            );
        }
        Ok(m) => m,
        Err(e) => return unreadable(e),
    };
    match kind {
        Kind::Html => notice_doc(&name, &name, "An HTML file is shown as itself.", look),
        Kind::Markdown => {
            if meta.len() > MAX_MARKDOWN {
                let text = format!(
                    "It is {}; Markdown is previewed up to {}.",
                    format_size(meta.len()),
                    format_size(MAX_MARKDOWN)
                );
                return notice_doc(&name, "Too large to preview", &text, look);
            }
            match std::fs::read(path) {
                Ok(bytes) => markdown_doc(&String::from_utf8_lossy(&bytes), &name, look, path.parent()),
                Err(e) => unreadable(e),
            }
        }
        Kind::Csv => {
            let mut file = match File::open(path) {
                Ok(f) => f,
                Err(e) => return unreadable(e),
            };
            let mut sample = Vec::with_capacity(SNIFF_BYTES);
            if let Err(e) = (&mut file)
                .take(SNIFF_BYTES as u64)
                .read_to_end(&mut sample)
            {
                return unreadable(e);
            }
            let tab = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("tsv"));
            let input = std::io::BufReader::new((&sample[..]).chain(file));
            csv_doc(input, &sample, tab, &name, look)
        }
        Kind::Image => {
            let svg = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
            let pixels = pixels.or_else(|| {
                if !svg {
                    return None;
                }
                let mut head = Vec::new();
                File::open(path)
                    .and_then(|f| f.take(SVG_HEAD).read_to_end(&mut head))
                    .ok()?;
                svg_size(&String::from_utf8_lossy(&head))
            });
            image_page(&name, path, pixels, meta.len(), look)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;

    fn look() -> Look {
        let mut palette = [[0u8; 3]; 16];
        for (i, c) in palette.iter_mut().enumerate() {
            *c = [i as u8 * 16, 128, 255 - i as u8 * 16];
        }
        Look {
            fg: [0xD8, 0xDE, 0xE9],
            bg: [0x10, 0x12, 0x18],
            dim: [0x8D, 0x93, 0xA3],
            accent: [0x7F, 0xD6, 0xB0],
            palette,
            mono: "JetBrains Mono".into(),
            mono_size: 13.0,
        }
    }

    fn md(src: &str) -> String {
        markdown_page(src, &look())
    }

    /// The page between `<body ...>` and `</body>`.
    fn body(page: &str) -> &str {
        let start = page.find("<body").unwrap();
        let start = start + page[start..].find('>').unwrap() + 1;
        &page[start..page.rfind("</body>").unwrap()]
    }

    fn csv(text: &str) -> String {
        csv_page(text.as_bytes(), false, &look())
    }

    /// The text of each `<td>`/`<th>` of a CSV page, row by row, row numbers left out.
    fn grid(page: &str) -> Vec<Vec<String>> {
        let b = body(page);
        b.split("<tr>")
            .skip(1)
            .map(|row| {
                let row = &row[..row.find("</tr>").unwrap()];
                let mut cells = Vec::new();
                let mut rest = row;
                while let Some(at) = rest.find("<t") {
                    let open_end = at + rest[at..].find('>').unwrap() + 1;
                    let close = open_end + rest[open_end..].find("</t").unwrap();
                    if !rest[at..open_end].contains("class=\"row\"") {
                        cells.push(rest[open_end..close].to_string());
                    }
                    rest = &rest[close + 5..];
                }
                cells
            })
            .collect()
    }

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn kinds() {
        let cases: &[(&[&str], Kind)] = &[
            (&["md", "markdown", "mdown", "mkd"], Kind::Markdown),
            (
                &[
                    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tiff", "tif", "heic",
                    "heif", "avif", "svg",
                ],
                Kind::Image,
            ),
            (&["html", "htm", "xhtml"], Kind::Html),
            (&["csv", "tsv"], Kind::Csv),
        ];
        for (exts, kind) in cases {
            for ext in *exts {
                assert_eq!(
                    Kind::of(Path::new(&format!("/a/b.{ext}"))),
                    Some(*kind),
                    "{ext}"
                );
                let upper = ext.to_ascii_uppercase();
                assert_eq!(
                    Kind::of(Path::new(&format!("x.{upper}"))),
                    Some(*kind),
                    "{upper}"
                );
            }
        }
        assert_eq!(Kind::of(Path::new("README.Md")), Some(Kind::Markdown));
        assert_eq!(Kind::of(Path::new("a.tar.md")), Some(Kind::Markdown));
        for p in [
            "README", ".md", "/a/.csv", "a.rs", "a.mdx", "a.txt", "a.", "", "/", "md",
        ] {
            assert_eq!(Kind::of(Path::new(p)), None, "{p}");
        }
        assert!(Kind::Markdown.generated() && Kind::Image.generated() && Kind::Csv.generated());
        assert!(!Kind::Html.generated());
        assert!(Kind::Markdown.has_source() && Kind::Html.has_source() && Kind::Csv.has_source());
        assert!(!Kind::Image.has_source());
    }

    #[test]
    fn markdown_gfm() {
        let page = md(
            "# Title\n\n| a | b |\n|:--|--:|\n| 1 | 2 |\n\n- [x] done\n- [ ] todo\n\n~~gone~~\n\nNote[^1].\n\n[^1]: The note.\n",
        );
        let b = body(&page);
        assert!(b.contains("<h1 id=\"title\">Title</h1>"), "{b}");
        assert!(
            b.contains("<table>") && b.contains("<th style=\"text-align: left\">a</th>"),
            "{b}"
        );
        assert!(b.contains("<td style=\"text-align: right\">2</td>"), "{b}");
        assert!(
            b.contains("<input disabled=\"\" type=\"checkbox\" checked=\"\"/>"),
            "{b}"
        );
        assert!(
            b.contains("<input disabled=\"\" type=\"checkbox\"/>"),
            "{b}"
        );
        assert!(b.contains("<del>gone</del>"), "{b}");
        assert!(
            b.contains("class=\"footnote-reference\"")
                && b.contains("class=\"footnote-definition\""),
            "{b}"
        );
        // Smart punctuation stays off.
        assert!(body(&md("\"quoted\" -- dash")).contains("<p>\"quoted\" -- dash</p>"));
        // Alerts.
        assert!(body(&md("> [!NOTE]\n> Careful.\n")).contains("markdown-alert-note"));
    }

    #[test]
    fn heading_ids() {
        let b = md(
            "# Hello, World!\n## Hello, World!\n### `code` and _more_\n#### Ünïcode Title\n# !!!\n",
        );
        assert!(b.contains("<h1 id=\"hello-world\">"), "{b}");
        assert!(b.contains("<h2 id=\"hello-world-1\">"), "{b}");
        assert!(b.contains("<h3 id=\"code-and-more\">"), "{b}");
        assert!(b.contains("<h4 id=\"ünïcode-title\">"), "{b}");
        assert!(b.contains("<h1>!!!</h1>"), "{b}");
        // An id from hostile text stays inside its attribute.
        let b = md("# a\"b &lt;c&gt;\n");
        assert!(b.contains("<h1 id=\"ab-c\">a\"b &lt;c&gt;</h1>"), "{b}");
    }

    #[test]
    fn fenced_code() {
        let b = md("```rust\nfn main() { let x = \"<b>\"; }\n```\n");
        assert!(b.contains("<pre><code class=\"language-rust\">"), "{b}");
        assert!(b.contains("<span style=\"color:#"), "{b}");
        assert!(b.contains("&lt;b&gt;") && !b.contains("<b>"), "{b}");
        // Every span closes and the text reads the same without the spans.
        let code = &b[b.find("<code").unwrap()..b.find("</code>").unwrap()];
        assert_eq!(
            code.matches("<span").count(),
            code.matches("</span>").count()
        );
        let mut plain = String::new();
        let mut inside = false;
        for c in code[code.find('>').unwrap() + 1..].chars() {
            match c {
                '<' => inside = true,
                '>' if inside => inside = false,
                c if !inside => plain.push(c),
                _ => {}
            }
        }
        assert_eq!(plain, "fn main() { let x = &quot;&lt;b&gt;&quot;; }");

        let b = md("```nonsense\na < b\n```\n");
        assert!(
            b.contains("<pre><code class=\"language-nonsense\">a &lt; b</code></pre>"),
            "{b}"
        );
        let b = md("```\nplain <i>\n```\n");
        assert!(b.contains("<pre><code>plain &lt;i&gt;</code></pre>"), "{b}");
        let b = md("    indented <x>\n");
        assert!(
            b.contains("<pre><code>indented &lt;x&gt;</code></pre>"),
            "{b}"
        );
        // Many lines, CRLF.
        let b = md("```py\r\nx = 1\r\ny = 'a'\r\n```\r\n");
        assert!(
            b.contains("language-py") && b.contains("<span") && !b.contains('\r'),
            "{b}"
        );
        // Front matter shows as YAML.
        let b = md("---\ntitle: <T>\n---\n# Doc\n");
        assert!(
            b.contains("<pre class=\"front-matter\"><code class=\"language-yaml\">"),
            "{b}"
        );
        assert!(
            b.contains("&lt;T&gt;") && b.contains("<h1 id=\"doc\">"),
            "{b}"
        );
    }

    #[test]
    fn hostile_markdown() {
        // Code spans and blocks are text.
        let b =
            md("`</td><script>alert(1)</script>`\n\n```\n\"><img src=x onerror=alert(1)>\n```\n");
        assert!(!b.contains("<script") && !b.contains("<img"), "{b}");
        assert!(
            b.contains("&lt;/td&gt;&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{b}"
        );
        // A hostile info string only gives a cleaned class.
        let b = md("```\"><script>alert(1)</script>\nx\n```\n");
        assert!(!b.contains("<script"), "{b}");
        assert!(
            b.contains("<code class=\"language-scriptalert1script\">"),
            "{b}"
        );
        let b = md("```rust\"onmouseover=x\nfn f() {}\n```\n");
        assert!(b.contains("class=\"language-rustonmouseoverx\""), "{b}");
        // Text is escaped.
        let b = md("a &lt;script&gt; 5 > 3 & \"q\" 'a'\n");
        // Quotes need no escaping in text; pulldown-cmark leaves them.
        assert!(
            b.contains("<p>a &lt;script&gt; 5 &gt; 3 &amp; \"q\" 'a'</p>"),
            "{b}"
        );
        // Raw HTML passes, but tags that run, embed or navigate are defused.
        let page = md(
            "<div align=\"center\"><b>hi</b></div>\n\n<script>alert(1)</script>\n\nx <iframe src=\"a.html\"></iframe> <META http-equiv=refresh content=0> <scripts>\n",
        );
        let b = body(&page);
        assert!(b.contains("<div align=\"center\"><b>hi</b></div>"), "{b}");
        assert!(!b.to_ascii_lowercase().contains("<script>"), "{b}");
        assert!(!b.contains("<iframe") && !b.contains("<META"), "{b}");
        assert!(b.contains("&lt;script>alert(1)&lt;/script>"), "{b}");
        assert!(b.contains("<scripts>"), "{b}");
    }

    #[test]
    fn bare_urls() {
        let b = md(
            "See https://example.com/a_b?x=1. Or www.rust-lang.org, (http://x.org/p(1)) and <https://auto.link>.\n",
        );
        assert!(
            b.contains("<a href=\"https://example.com/a_b?x=1\">https://example.com/a_b?x=1</a>."),
            "{b}"
        );
        assert!(
            b.contains("<a href=\"https://www.rust-lang.org\">www.rust-lang.org</a>,"),
            "{b}"
        );
        assert!(
            b.contains("<a href=\"http://x.org/p(1)\">http://x.org/p(1)</a>)"),
            "{b}"
        );
        assert!(
            b.contains("<a href=\"https://auto.link\">https://auto.link</a>"),
            "{b}"
        );
        // Never inside code, links or raw anchors, nor mid-word.
        let b = md(
            "`https://code.example` [https://text.example](https://dest.example) <a href=\"#\">https://raw.example</a> xhttps://no.example https:// www.\n\n```\nhttps://block.example\n```\n",
        );
        assert_eq!(b.matches("<a ").count(), 2, "{b}");
        assert!(
            !b.contains("href=\"https://code") && !b.contains("href=\"https://block"),
            "{b}"
        );
        assert!(!b.contains("href=\"https://no.example"), "{b}");
        // Escaped like any link.
        let b = md("https://x.example/\"onmouseover=alert(1)\n");
        assert!(
            b.contains("<a href=\"https://x.example/%22onmouseover=alert(1)\">"),
            "{b}"
        );
    }

    #[test]
    fn sniffing() {
        assert_eq!(sniff_delimiter(b"a,b,c\n1,2,3\n"), b',');
        assert_eq!(sniff_delimiter(b"a;b;c\n1,5;2,5;3\n"), b';');
        assert_eq!(sniff_delimiter(b"a\tb\tc\n1\t2\t3"), b'\t');
        assert_eq!(sniff_delimiter(b"\"a;b;c\",d\n\"1;2;3\",4\n"), b',');
        assert_eq!(sniff_delimiter(b"\"x,y\";z\r\n\"1,\n2\";3\r\n"), b';');
        assert_eq!(sniff_delimiter(b"one\ntwo\nthree\n"), b',');
        assert_eq!(sniff_delimiter(b""), b',');
        assert_eq!(
            sniff_delimiter(b"name;note\nann;hi, there\nbob;a, b, c\n"),
            b';'
        );
    }

    #[test]
    fn csv_quoting_and_newlines() {
        let page = csv("name,note\n\"Smith, J\",\"line 1\nline 2\"\n\"say \"\"hi\"\"\",x\r\n");
        let g = grid(&page);
        assert_eq!(g[0], ["name", "note"]);
        assert_eq!(g[1][0], "Smith, J");
        assert_eq!(g[1][1], "line 1\nline 2");
        assert_eq!(g[2], ["say &quot;hi&quot;", "x"]);
        assert!(page.contains("<thead><tr><th class=\"row\"></th>"));
        assert!(page.contains("<td class=\"row\">2</td>"));
        // Ragged rows and invalid UTF-8.
        let page = csv_page(b"a,b,c\n1\n\xff,2,3,4\n", false, &look());
        let g = grid(&page);
        assert_eq!(g[0], ["a", "b", "c", ""]);
        assert_eq!(g[1], ["1", "", "", ""]);
        assert_eq!(g[2], ["\u{fffd}", "2", "3", "4"]);
        // TSV, semicolons.
        let g = grid(&csv_page(b"a\tb,c\n1\t2,3\n", true, &look()));
        assert_eq!(g[1], ["1", "2,3"]);
        let g = grid(&csv("a;b\n1;2\n"));
        assert_eq!(g[1], ["1", "2"]);
        // Header only, empty.
        assert_eq!(grid(&csv("a,b\n")).len(), 1);
        for empty in ["", "\n\n"] {
            let page = csv(empty);
            assert!(page.contains("<h1>Empty file</h1>"), "{page}");
        }
    }

    #[test]
    fn numbers() {
        for n in [
            "1",
            "-2",
            "+3.5",
            "1,234",
            "12,345,678.9",
            ".5",
            "1e9",
            "2.5E-3",
            "45%",
            "-0.5%",
            " 7 ",
        ] {
            assert!(is_number(n), "{n}");
        }
        for n in [
            "", "-", "1,23", "12,3456", "1.2.3", "abc", "1e", "e5", "1.", "1 000", "$5", "0x1F",
            "%",
        ] {
            assert!(!is_number(n), "{n}");
        }
        let page = csv("id,name,price,code\n1,a,\"1,200.50\",A1\n2,b,,7\n10,c,-3%,8\n");
        let head = &page[page.find("<thead>").unwrap()..page.find("</thead>").unwrap()];
        assert!(
            head.contains(
                "<th class=\"n\">id</th><th>name</th><th class=\"n\">price</th><th>code</th>"
            ),
            "{head}"
        );
        assert!(page.contains("<td class=\"n\">1,200.50</td>"));
        // Only an empty column is not numeric.
        let page = csv("a,b\n1,\n2,\n");
        assert!(page.contains("<th class=\"n\">a</th><th>b</th>"), "{page}");
    }

    #[test]
    fn caps() {
        let mut text = String::from("h\n");
        for i in 0..MAX_ROWS + 123 {
            let _ = writeln!(text, "{i}");
        }
        let page = csv(&text);
        assert_eq!(grid(&page).len(), MAX_ROWS + 1);
        assert!(
            page.contains("<p class=\"foot\">Showing the first 5,000 of 5,123 rows</p>"),
            "footer"
        );

        let wide: Vec<String> = (0..MAX_COLS + 40).map(|i| format!("c{i}")).collect();
        let page = csv(&format!("{}\n{}\n", wide.join(","), wide.join(",")));
        let g = grid(&page);
        assert_eq!(g[0].len(), MAX_COLS);
        assert_eq!(g[0][MAX_COLS - 1], format!("c{}", MAX_COLS - 1));
        assert!(page.contains("<p class=\"foot\">Showing the first 200 of 240 columns</p>"));

        let cell = "x".repeat(100_000);
        let mut text = String::from("h\n");
        for _ in 0..30 {
            let _ = writeln!(text, "{cell}");
        }
        let page = csv(&text);
        let g = grid(&page);
        let shown: usize = g.iter().flatten().map(String::len).sum();
        assert!(
            shown <= MAX_CELL_TEXT + 3 && shown > MAX_CELL_TEXT - 100_000,
            "{shown}"
        );
        assert!(g.last().unwrap()[0].ends_with('…'));
        assert_eq!(g.len() - 1, 21);
        assert!(page.contains("Showing the first 21 of 30 rows; cell text was cut at 2 MB"));

        assert!(!csv("a\n1\n").contains("class=\"foot\""));
    }

    #[test]
    fn footers() {
        assert_eq!(csv_footer(10, 10, 3, 3, false), None);
        assert_eq!(
            csv_footer(5_000, 81_220, 3, 3, false).unwrap(),
            "Showing the first 5,000 of 81,220 rows"
        );
        assert_eq!(
            csv_footer(5_000, 81_220, 200, 340, false).unwrap(),
            "Showing the first 5,000 of 81,220 rows and the first 200 of 340 columns"
        );
        assert_eq!(
            csv_footer(10, 10, 200, 340, false).unwrap(),
            "Showing the first 200 of 340 columns"
        );
        assert_eq!(
            csv_footer(10, 10, 3, 3, true).unwrap(),
            "Cell text was cut at 2 MB"
        );
        assert_eq!(
            csv_footer(900, 1_234_567, 200, 201, true).unwrap(),
            "Showing the first 900 of 1,234,567 rows and the first 200 of 201 columns; cell text was cut at 2 MB"
        );
        assert_eq!(
            csv_footer(0, 1, 1, 1, false).unwrap(),
            "Showing the first 0 of 1 row"
        );
    }

    #[test]
    fn hostile_csv_and_names() {
        let page =
            csv("</td><script>alert(1)</script>,\"\"\"><img src=x onerror=alert(1)>\"\n1,2\n");
        let b = body(&page);
        assert!(!b.contains("<script") && !b.contains("<img"), "{b}");
        assert!(b.contains("&lt;/td&gt;&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(b.contains("&quot;&gt;&lt;img src=x onerror=alert(1)&gt;"));

        let file = Path::new("/tmp/a\"<b>.png");
        let page = image_page("a\"<b>.png", file, Some((2, 3)), 10, &look());
        assert!(!page.contains("a\"<b>"), "{page}");
        assert!(page.contains("<title>a&quot;&lt;b&gt;.png</title>"));
        assert!(page.contains("alt=\"a&quot;&lt;b&gt;.png\""));
        assert!(page.contains("src=\"nyx-file:///tmp/a%22%3Cb%3E.png\""));
        let page = notice_page("<x>", "\"y\" & 'z'", &look());
        assert!(
            page.contains("<h1>&lt;x&gt;</h1>")
                && page.contains("<p>&quot;y&quot; &amp; &#39;z&#39;</p>")
        );
        // A hostile font name stays inside its CSS string and the style element.
        let mut l = look();
        l.mono = "x\"; } </style><script>alert(1)</script>".into();
        let page = markdown_page("hi", &l);
        assert!(
            !page.contains("<script") && page.matches("</style>").count() == 1,
            "{page}"
        );
    }

    #[test]
    fn images() {
        let page = image_page(
            "cat.png",
            Path::new("/Users/a/My Pics/cat.png"),
            Some((1920, 1080)),
            1_258_291,
            &look(),
        );
        assert!(
            page.contains("<p class=\"cap\">cat.png · 1920 × 1080 · 1.2 MB</p>"),
            "{page}"
        );
        assert!(page.contains("<img src=\"nyx-file:///Users/a/My%20Pics/cat.png\" alt=\"cat.png\">"));
        assert!(page.contains("<input type=\"checkbox\" id=\"zoom\">\n<label for=\"zoom\">"));
        assert!(page.contains("<title>cat.png</title>"));
        let page = image_page("x.svg", Path::new("/x.svg"), None, 512, &look());
        assert!(
            page.contains("<p class=\"cap\">x.svg · 512 bytes</p>"),
            "{page}"
        );

        assert_eq!(format_size(0), "0 bytes");
        assert_eq!(format_size(1), "1 byte");
        assert_eq!(format_size(512), "512 bytes");
        assert_eq!(format_size(1023), "1023 bytes");
        assert_eq!(format_size(1024), "1 KB");
        assert_eq!(format_size(820 * 1024), "820 KB");
        assert_eq!(format_size(1024 * 1024 - 1), "1 MB");
        assert_eq!(format_size(2 << 20), "2 MB");
        assert_eq!(format_size(1_258_291), "1.2 MB");
        assert_eq!(format_size(5 << 30), "5 GB");
    }

    #[test]
    fn urls() {
        assert_eq!(
            file_url(Path::new("/Users/a/My File#.md")),
            "file:///Users/a/My%20File%23.md"
        );
        assert_eq!(
            file_url(Path::new("/a/b?c%d.png")),
            "file:///a/b%3Fc%25d.png"
        );
        assert_eq!(
            file_url(Path::new("/a/\"q'\\&.png")),
            "file:///a/%22q%27%5C%26.png"
        );
        assert_eq!(
            file_url(Path::new("/tmp/ảnh mèo.jpg")),
            "file:///tmp/%E1%BA%A3nh%20m%C3%A8o.jpg"
        );
        assert_eq!(file_url(Path::new("/x/a-b_c.d~e")), "file:///x/a-b_c.d~e");
        let raw = Path::new(OsStr::from_bytes(b"/tmp/bad\xffname.csv"));
        assert_eq!(file_url(raw), "file:///tmp/bad%FFname.csv");
        assert_eq!(
            dir_url(Path::new("/Users/a/My Docs")),
            "file:///Users/a/My%20Docs/"
        );
        assert_eq!(dir_url(Path::new("/Users/a/")), "file:///Users/a/");
        assert_eq!(dir_url(Path::new("/")), "file:///");
    }

    #[test]
    fn rules() {
        let v: serde_json::Value = serde_json::from_str(&content_rules()).unwrap();
        let rules = v.as_array().unwrap();
        assert_eq!(rules.len(), 6);
        assert_eq!(rules[0]["trigger"]["url-filter"], ".*");
        assert_eq!(rules[0]["action"]["type"], "block");
        let allowed: Vec<&str> = rules[1..]
            .iter()
            .map(|r| {
                assert_eq!(r["action"]["type"], "ignore-previous-rules");
                r["trigger"]["url-filter"].as_str().unwrap()
            })
            .collect();
        assert_eq!(allowed, ["^file:", "^data:", "^about:", "^blob:", "^nyx-file:"]);
    }

    #[test]
    fn svg_sizes() {
        assert_eq!(
            svg_size("<svg width=\"100\" height=\"50\"></svg>"),
            Some((100, 50))
        );
        assert_eq!(
            svg_size(
                "<?xml version=\"1.0\"?>\n<!-- <svg width=\"1\" height=\"1\"> -->\n<svg xmlns=\"http://www.w3.org/2000/svg\" width='24.6px' height='12.4px'>"
            ),
            Some((25, 12))
        );
        assert_eq!(
            svg_size("<svg viewBox=\"0 0 300 150\" stroke-width=\"2\">"),
            Some((300, 150))
        );
        assert_eq!(
            svg_size("<svg viewBox=\"0,0,300,150\" width=\"100%\" height=\"100%\">"),
            Some((300, 150))
        );
        assert_eq!(
            svg_size("<svg width=\"600\" viewBox=\"0 0 300 150\">"),
            Some((600, 300))
        );
        assert_eq!(
            svg_size("<SVG\n  height=\"75\"\n  viewBox=\"0 0 300 150\"/>"),
            Some((150, 75))
        );
        assert_eq!(svg_size("<svg width=\"2em\" height=\"2em\">"), None);
        assert_eq!(svg_size("<svg>"), None);
        assert_eq!(svg_size("<svgx width=\"1\" height=\"1\">"), None);
        assert_eq!(svg_size("not svg"), None);
        assert_eq!(svg_size("<svg width=\"0\" height=\"10\">"), None);
        assert_eq!(svg_size("<svg width=10 height=20>"), Some((10, 20)));
    }

    /// Every generated page: a doctype, UTF-8, the policy, no network URL.
    fn check_page(page: &str) {
        assert!(page.starts_with("<!DOCTYPE html>\n"), "{page}");
        assert!(page.contains("<meta charset=\"utf-8\">"));
        let csp = format!("<meta http-equiv=\"Content-Security-Policy\" content=\"{CSP}\">");
        assert!(page.contains(&csp));
        assert!(page.contains("script-src 'none'") && page.contains("default-src 'none'"));
        assert!(
            !page.contains("http://") && !page.contains("https://"),
            "{page}"
        );
        assert!(!page.contains("@import") && !page.contains("url("));
        assert!(page.contains("html, body { background: transparent; margin: 0; }"));
        assert!(
            page.contains("--mono: \"JetBrains Mono\";") && page.contains("--mono-size: 13px;")
        );
    }

    #[test]
    fn every_page_is_locked_down() {
        let l = look();
        check_page(&markdown_page(
            "# Hi\n\n```rust\nfn x() {}\n```\n| a |\n|---|\n| b |\n",
            &l,
        ));
        check_page(&csv_page(b"a,b\n1,2\n", false, &l));
        check_page(&csv_page(b"", false, &l));
        check_page(&image_page("a.png", Path::new("/a.png"), None, 3, &l));
        check_page(&notice_page("Too large", "Big.", &l));

        let dir = tmp("pages");
        std::fs::create_dir_all(&dir).unwrap();
        let mdp = dir.join("doc.md");
        std::fs::write(&mdp, "# Doc\n").unwrap();
        let page_md = page(&mdp, Kind::Markdown, &l, None);
        check_page(&page_md);
        assert!(page_md.contains("<title>doc.md</title>") && page_md.contains("<h1 id=\"doc\">"));
        let csvp = dir.join("t.tsv");
        std::fs::write(&csvp, "a\tb\n1\t2\n").unwrap();
        let page_csv = page(&csvp, Kind::Csv, &l, None);
        check_page(&page_csv);
        assert_eq!(grid(&page_csv)[1], ["1", "2"]);
        let svg = dir.join("i.svg");
        std::fs::write(&svg, "<svg width=\"30\" height=\"20\"/>").unwrap();
        let page_svg = page(&svg, Kind::Image, &l, None);
        check_page(&page_svg);
        assert!(
            page_svg.contains("i.svg · 30 × 20 · 29 bytes"),
            "{page_svg}"
        );
        let page_png = page(&svg, Kind::Image, &l, Some((7, 8)));
        assert!(page_png.contains("7 × 8"));
        let missing = page(&dir.join("gone.md"), Kind::Markdown, &l, None);
        check_page(&missing);
        assert!(
            missing.contains("<h1>Can&#39;t open gone.md</h1>"),
            "{missing}"
        );
        let html = page(&mdp, Kind::Html, &l, None);
        check_page(&html);
        assert!(html.contains("shown as itself"));
        let folder = page(&dir, Kind::Csv, &l, None);
        assert!(folder.contains("It is a folder."));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn large_markdown_is_a_notice() {
        let p = tmp("big.md");
        let f = File::create(&p).unwrap();
        f.set_len(MAX_MARKDOWN + 1).unwrap();
        let page = page(&p, Kind::Markdown, &look(), None);
        assert!(page.contains("Too large to preview"), "{page}");
        assert!(page.contains("Markdown is previewed up to 8 MB."));
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn root_and_light_scheme() {
        let page = md("x");
        assert!(page.contains("--fg: 216 222 233;") && page.contains("--c15: 240 128 15;"));
        assert!(page.contains("color-scheme: dark;"));
        let mut l = look();
        l.bg = [250, 250, 250];
        l.mono = String::new();
        l.mono_size = f32::NAN;
        let page = markdown_page("x", &l);
        assert!(
            page.contains("color-scheme: light;")
                && page.contains("--mono: ui-monospace;")
                && page.contains("--mono-size: 13px;")
        );
    }

    #[test]
    fn local_images_go_through_nyx_file() {
        for p in ["/Users/a/My Shot #1?.png", "/tmp/ảnh mèo 100%.jpg", "/a/\"q'&<.svg"] {
            let url = local_url(Path::new(p));
            assert!(url.starts_with("nyx-file:///"), "{url}");
            assert!(!url.contains([' ', '#', '?', '"', '\'', '<']), "{url}");
            assert_eq!(local_path(&url).as_deref(), Some(Path::new(p)));
        }
        use std::os::unix::ffi::OsStrExt;
        let raw = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/bad\xFFname.png"));
        assert_eq!(local_path(&local_url(raw)).as_deref(), Some(raw));
        assert_eq!(local_path("nyx-file:///a/b.png?x#y").as_deref(), Some(Path::new("/a/b.png")));
        assert_eq!(local_path("nyx-file://localhost/a.png").as_deref(), Some(Path::new("/a.png")));
        for bad in ["file:///a.png", "nyx-file://host/a.png", "nyx-file:a.png", "nyx-file:///a%2", "nyx-file:///a%00b", "nyx-file:///a%zz"] {
            assert_eq!(local_path(bad), None, "{bad}");
        }
        let base = Path::new("/w/docs");
        assert_eq!(image_source("img/a b.png", base).as_deref(), Some("nyx-file:///w/docs/img/a%20b.png"));
        assert_eq!(image_source("img/a%20b.png?v=1#x", base).as_deref(), Some("nyx-file:///w/docs/img/a%20b.png"));
        assert_eq!(image_source("../up.png", base).as_deref(), Some("nyx-file:///w/docs/../up.png"));
        assert_eq!(image_source("/abs/c.gif", base).as_deref(), Some("nyx-file:///abs/c.gif"));
        assert_eq!(image_source("file:///abs/c%23.gif", base).as_deref(), Some("nyx-file:///abs/c%23.gif"));
        for keep in ["https://x/y.png", "data:image/png;base64,AA", "javascript:alert(1)", "", "#top"] {
            assert_eq!(image_source(keep, base), None, "{keep}");
        }
        // In a page: the image of the image page, and Markdown's.
        let l = look();
        let img = image_page("a b.png", Path::new("/w/a b.png"), None, 3, &l);
        assert!(img.contains("src=\"nyx-file:///w/a%20b.png\""), "{img}");
        let md = markdown_doc("![s](shot.png) ![w](https://e.test/x.png)", "t", &l, Some(base));
        assert!(md.contains("src=\"nyx-file:///w/docs/shot.png\""), "{md}");
        assert!(md.contains("src=\"https://e.test/x.png\""), "{md}");
        assert!(md.contains("img-src nyx-file: data:"));
        assert!(content_rules().contains("^nyx-file:"));
        assert_eq!(image_mime(Path::new("/a/B.SVG")), Some("image/svg+xml"));
        assert_eq!(image_mime(Path::new("/a/b.HEIC")), Some("image/heic"));
        assert_eq!(image_mime(Path::new("/a/b.gif")), Some("image/gif"));
        assert_eq!(image_mime(Path::new("/a/b.html")), None);
        assert_eq!(image_mime(Path::new("/a/b")), None);
    }
}
