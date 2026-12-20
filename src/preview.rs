//! Previews: Markdown, images, HTML and CSV shown as web pages over a pane.
//!
//! This module only writes the pages. Markdown, CSV and image pages are
//! generated here; an HTML file is shown as itself. Generated pages need no
//! script and no network: they carry their own stylesheet, and a
//! Content-Security-Policy that allows only `file:` and `data:` images on
//! top of the native blocks. Every piece of user data put in a page (file
//! names, cell text, code, titles) is escaped.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use pulldown_cmark::{
    CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, TextMergeStream, html,
};

pub const MAX_ROWS: usize = 5_000;
pub const MAX_COLS: usize = 200;
/// Cells shown in all, row numbers left out: a wide table shows fewer
/// rows, so the page stays small enough to scroll smoothly.
pub const MAX_CELLS: usize = 50_000;
/// Cell text put in the page, in bytes as escaped, over all cells.
pub const MAX_CELL_TEXT: usize = 1 << 20;
/// Characters of a cell shown in it; the rest is in its tooltip.
const MAX_CELL_CHARS: usize = 256;
/// Characters of a cell in its tooltip.
const MAX_TITLE_CHARS: usize = 2_000;
/// Larger CSV files get a notice page instead.
pub const MAX_CSV: u64 = 256 << 20;
/// Larger Markdown files get a notice page instead.
pub const MAX_MARKDOWN: u64 = 8 << 20;
/// Code highlighted in a Markdown page, in bytes over all its blocks; the
/// rest shows as plain text.
pub const MAX_HIGHLIGHT: usize = 256 << 10;
/// Rows of a CSV page laid out together: each chunk is a table of its own,
/// which WebKit skips while it is off screen.
const CHUNK_ROWS: usize = 200;
/// Widest a CSV column is made, in characters; longer text is cut with an
/// ellipsis.
const MAX_COL_CHARS: usize = 40;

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
    /// The window's background. Markdown and image pages stay transparent;
    /// CSV pages are filled with it, so a large table scrolls without being
    /// blended over the window.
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

/* CSV: an opaque page, one sticky header, no layer per cell. Each chunk
   of rows is a table of its own with the same fixed columns, skipped while
   it is off screen. */
body.csv { background: rgb(var(--bg)); }
.sheet { width: max-content; }
.grid { border-collapse: separate; border-spacing: 0; table-layout: fixed; line-height: 1.5; }
.grid th, .grid td {
  padding: 3px 12px; text-align: left; vertical-align: top; white-space: pre;
  overflow: hidden; text-overflow: ellipsis;
  border-bottom: 1px solid rgb(var(--fg) / .07); border-right: 1px solid rgb(var(--fg) / .05);
}
.hd { position: sticky; top: 0; z-index: 1; background: rgb(var(--bg)); }
.grid thead th { font-weight: 600; border-bottom: 1px solid rgb(var(--fg) / .2); }
.grid tbody tr:nth-child(2n) td { background: rgb(var(--fg) / .035); }
.grid td:first-child, .grid th:first-child { text-align: right; color: rgb(var(--dim)); }
.ch { content-visibility: auto; }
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

#[cfg(test)]
fn markdown_doc(src: &str, title: &str, look: &Look, base: Option<&Path>) -> String {
    markdown_doc_until(src, title, look, base, &AtomicBool::new(false))
}

/// `base`: the folder the file is in, that relative image paths start from.
/// Gives up early, with an empty page, once `stop` is set.
fn markdown_doc_until(src: &str, title: &str, look: &Look, base: Option<&Path>, stop: &AtomicBool) -> String {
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
fn find_ignore_case(text: &str, needle: &str) -> Option<usize> {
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

// Text encodings.

/// How a text file is encoded, from its first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    /// UTF-8, or anything else, read as UTF-8; `bom` is its length.
    Utf8 { bom: usize },
    /// UTF-16 (Excel's "Unicode text"), little or big endian.
    Utf16 { le: bool, bom: usize },
}

/// The encoding of a file that starts with `head`: a byte order mark says;
/// without one, NUL bytes in most even or odd places and hardly any in
/// the others (mostly ASCII text in UTF-16) say UTF-16. UTF-8 otherwise.
fn encoding(head: &[u8]) -> Encoding {
    if head.starts_with(b"\xEF\xBB\xBF") {
        return Encoding::Utf8 { bom: 3 };
    }
    if head.starts_with(b"\xFF\xFE") {
        return Encoding::Utf16 { le: true, bom: 2 };
    }
    if head.starts_with(b"\xFE\xFF") {
        return Encoding::Utf16 { le: false, bom: 2 };
    }
    let pairs = head[..head.len().min(4096)].as_chunks::<2>().0;
    let n = pairs.len();
    if n >= 2 {
        let (mut even, mut odd) = (0, 0);
        for p in pairs {
            even += usize::from(p[0] == 0);
            odd += usize::from(p[1] == 0);
        }
        if even * 16 <= n && odd * 10 >= n * 7 {
            return Encoding::Utf16 { le: true, bom: 0 };
        }
        if odd * 16 <= n && even * 10 >= n * 7 {
            return Encoding::Utf16 { le: false, bom: 0 };
        }
    }
    Encoding::Utf8 { bom: 0 }
}

/// UTF-16 bytes as text; a broken pair or a lone last byte becomes U+FFFD.
fn utf16_text(bytes: &[u8], le: bool) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|&p| if le { u16::from_le_bytes(p) } else { u16::from_be_bytes(p) });
    let mut text: String = char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
    if bytes.len() % 2 == 1 {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    text
}

/// A whole text file's bytes as text, in the encoding its start says,
/// without its byte order mark.
fn file_text(bytes: &[u8]) -> Cow<'_, str> {
    match encoding(bytes) {
        Encoding::Utf8 { bom } => String::from_utf8_lossy(&bytes[bom..]),
        Encoding::Utf16 { le, bom } => utf16_text(&bytes[bom..], le).into(),
    }
}

/// Reads UTF-16 from `inner` as UTF-8, a piece at a time.
struct Utf16<R> {
    inner: R,
    le: bool,
    /// Bytes read and not yet made text: an odd byte, a high surrogate.
    raw: Vec<u8>,
    out: Vec<u8>,
    at: usize,
    done: bool,
}

impl<R: Read> Utf16<R> {
    fn new(inner: R, le: bool) -> Self {
        Utf16 { inner, le, raw: Vec::new(), out: Vec::new(), at: 0, done: false }
    }

    /// The next piece of text into `out`; false at the end.
    fn fill(&mut self) -> std::io::Result<bool> {
        self.out.clear();
        self.at = 0;
        while self.out.is_empty() {
            if self.done {
                return Ok(false);
            }
            let mut buf = [0u8; 32 << 10];
            let n = self.inner.read(&mut buf)?;
            self.raw.extend_from_slice(&buf[..n]);
            let mut keep = self.raw.len() % 2;
            if n == 0 {
                self.done = true;
            } else if self.raw.len() >= 2 + keep {
                // A high surrogate at the end waits for its pair.
                let at = self.raw.len() - keep - 2;
                let p = [self.raw[at], self.raw[at + 1]];
                let unit = if self.le { u16::from_le_bytes(p) } else { u16::from_be_bytes(p) };
                if (0xD800..0xDC00).contains(&unit) {
                    keep += 2;
                }
            }
            let ready = if self.done { self.raw.len() } else { self.raw.len() - keep };
            let text = utf16_text(&self.raw[..ready], self.le);
            self.out.extend_from_slice(text.as_bytes());
            self.raw.drain(..ready);
        }
        Ok(true)
    }
}

impl<R: Read> Read for Utf16<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.at == self.out.len() && !self.fill()? {
            return Ok(0);
        }
        let n = buf.len().min(self.out.len() - self.at);
        buf[..n].copy_from_slice(&self.out[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

// CSV.

/// Full HTML document for CSV/TSV bytes; `tab` true for .tsv (tab-separated, no sniffing).
#[cfg(test)]
pub fn csv_page(bytes: &[u8], tab: bool, look: &Look) -> String {
    let title = if tab { "TSV" } else { "CSV" };
    let sample = &bytes[..bytes.len().min(SNIFF_BYTES)];
    csv_doc(sample, &bytes[sample.len()..], tab, title, look, &AtomicBool::new(false))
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

/// Hands what it reads on, keeping the last piece: once the CSV reader
/// stops, what it read ahead and did not use is the end of that piece.
struct Feed<R> {
    inner: R,
    last: Vec<u8>,
    handed: u64,
}

impl<R: Read> Read for Feed<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.last.clear();
        self.last.extend_from_slice(&buf[..n]);
        self.handed += n as u64;
        Ok(n)
    }
}

/// Counts the CSV records in what it is given, and the fields of the
/// widest, as the CSV reader would split them (quotes, `""`, CR, LF or
/// CRLF line ends, blank lines skipped), without keeping any text.
struct Counter {
    delimiter: u8,
    state: Field,
    /// The line has anything on it.
    any: bool,
    fields: usize,
    records: usize,
    widest: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Start,
    Plain,
    Quoted,
    /// A quote in a quoted field: its end, or the first of `""`.
    Quote,
}

impl Counter {
    fn new(delimiter: u8) -> Self {
        Counter { delimiter, state: Field::Start, any: false, fields: 1, records: 0, widest: 0 }
    }

    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            match (self.state, b) {
                (Field::Quoted, b'"') => self.state = Field::Quote,
                (Field::Quoted, _) => {}
                (Field::Quote, b'"') => self.state = Field::Quoted,
                (Field::Start, b'"') => {
                    self.state = Field::Quoted;
                    self.any = true;
                }
                (_, b'\r' | b'\n') => self.end_line(),
                (_, d) if d == self.delimiter => {
                    self.state = Field::Start;
                    self.fields += 1;
                    self.any = true;
                }
                _ => {
                    self.state = Field::Plain;
                    self.any = true;
                }
            }
        }
    }

    fn end_line(&mut self) {
        if self.any {
            self.records += 1;
            self.widest = self.widest.max(self.fields);
        }
        self.state = Field::Start;
        self.any = false;
        self.fields = 1;
    }

    /// Records and the widest, the last line counted if it has no end.
    fn finish(mut self) -> (usize, usize) {
        if self.state != Field::Quoted {
            self.end_line();
        } else if self.any {
            self.records += 1;
            self.widest = self.widest.max(self.fields);
        }
        (self.records, self.widest)
    }
}

/// Reads the rows shown, then only counts the rest. `None` for an empty
/// file, or once `stop` is set.
fn read_table(input: impl Read, delimiter: u8, stop: &AtomicBool) -> Option<Table> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(Feed { inner: input, last: Vec::new(), handed: 0 });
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
    let mut shown_cells = 0;
    let mut total_rows = 0;
    // Rows are read whole while they may be shown.
    let mut full = false;
    while !full {
        if total_rows % 1024 == 0 && stop.load(Ordering::Relaxed) {
            return None;
        }
        match reader.read_byte_record(&mut record) {
            Ok(true) => {}
            _ => break,
        }
        total_rows += 1;
        total_cols = total_cols.max(record.len());
        let width = record.len().min(MAX_COLS);
        if rows.len() < MAX_ROWS && !text_cut && shown_cells + width <= MAX_CELLS {
            shown_cells += width;
            rows.push(cells(&record, &mut budget, &mut text_cut));
        } else {
            full = true;
        }
    }
    if full {
        // The rest is only counted: what the reader read ahead first,
        // then the input itself.
        let at = reader.position().byte();
        let mut feed = reader.into_inner();
        let ahead = (feed.handed - at) as usize;
        let mut counter = Counter::new(delimiter);
        if ahead <= feed.last.len() {
            counter.feed(&feed.last[feed.last.len() - ahead..]);
            let mut buf = vec![0u8; 256 << 10];
            loop {
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                match feed.inner.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => counter.feed(&buf[..n]),
                }
            }
            let (records, widest) = counter.finish();
            total_rows += records;
            total_cols = total_cols.max(widest);
        }
    }
    // Rows read before a wider one came may not all fit with its width.
    let cols = total_cols.clamp(1, MAX_COLS);
    rows.truncate((MAX_CELLS / cols).max(1));
    Some(Table {
        header,
        rows,
        total_rows,
        total_cols,
        text_cut,
    })
}

/// A cell's text, lossy UTF-8 with CRLF made LF, its cost (its length as
/// escaped) taken from the budget; cut where the budget ends.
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
    // What the page holds of it: shown, and in the tooltip.
    let mut text = text;
    if let Some((at, _)) = text.char_indices().nth(MAX_TITLE_CHARS) {
        text.truncate(at);
        text.push('…');
    }
    let cost = |t: &str| t.len() + t.bytes().filter(|b| matches!(b, b'&' | b'<' | b'>' | b'"' | b'\'')).count() * 5;
    let shown_cost = cost(&text) * if text.chars().nth(MAX_CELL_CHARS).is_some() { 2 } else { 1 };
    if shown_cost <= *budget {
        *budget -= shown_cost;
        return text;
    }
    let mut end = (*budget).min(text.len());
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

/// The CSV page of a file that starts with `sample` and goes on with
/// `rest`, in UTF-8 or UTF-16 (see `encoding`). Gives up early once `stop`
/// is set.
fn csv_doc(sample: &[u8], rest: impl Read, tab: bool, title: &str, look: &Look, stop: &AtomicBool) -> String {
    let (text, input): (Cow<[u8]>, Box<dyn Read + '_>) = match encoding(sample) {
        Encoding::Utf8 { bom } => (Cow::Borrowed(&sample[bom..]), Box::new((&sample[bom..]).chain(rest))),
        Encoding::Utf16 { le, bom } => {
            let raw = &sample[bom..];
            let text = utf16_text(&raw[..raw.len() & !1], le).into_bytes();
            (Cow::Owned(text), Box::new(Utf16::new(raw.chain(rest), le)))
        }
    };
    // A sample cut short loses its last line, which may be cut too.
    let text = match text.iter().rposition(|&b| b == b'\n') {
        Some(at) if sample.len() == SNIFF_BYTES => &text[..=at],
        _ => &text[..],
    };
    let delimiter = if tab { b'\t' } else { sniff_delimiter(text) };
    let Some(table) = read_table(input, delimiter, stop) else {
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
    // Column widths in characters, from what is shown in them.
    let width = |text: &str| text.split('\n').map(|l| l.chars().take(MAX_COL_CHARS).count()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..cols)
        .map(|c| {
            let head = table.header.get(c).map_or(0, |h| width(h));
            table.rows.iter().filter_map(|r| r.get(c)).map(|t| width(t)).fold(head, usize::max).clamp(1, MAX_COL_CHARS)
        })
        .collect();
    let number_width = table.rows.len().max(1).to_string().len();

    let mut body = String::with_capacity((table.rows.len() * (cols + 1) * 12).min(MAX_CELL_TEXT * 3) + 4096);
    // The columns, once for every table of the page: widths, and numbers
    // to the right.
    body.push_str("<style>\n");
    // One character of room in each column: the font's `ch` and the width
    // its glyphs really take differ by a fraction, which would cut the
    // longest cell.
    let all: usize = widths.iter().sum::<usize>() + number_width + cols + 1;
    let _ = writeln!(body, ".grid {{ width: calc({all}ch + {}px); }}", (cols + 1) * 25);
    let _ = writeln!(body, ".grid col:first-child {{ width: calc({}ch + 25px); }}", number_width + 1);
    for (c, (w, n)) in widths.iter().zip(&numeric).enumerate() {
        let _ = writeln!(body, ".grid col:nth-child({}) {{ width: calc({}ch + 25px); }}", c + 2, w + 1);
        if *n {
            let _ = writeln!(body, ".grid td:nth-child({0}), .grid th:nth-child({0}) {{ text-align: right; font-variant-numeric: tabular-nums; }}", c + 2);
        }
    }
    body.push_str("</style>\n");
    let mut colgroup = String::from("<colgroup><col>");
    for _ in 0..cols {
        colgroup.push_str("<col>");
    }
    colgroup.push_str("</colgroup>");
    let _ = write!(body, "<div class=\"sheet\">\n<div class=\"hd\"><table class=\"grid\">{colgroup}<thead><tr><th></th>");
    for c in 0..cols {
        cell(&mut body, "th", table.header.get(c).map_or("", String::as_str));
    }
    body.push_str("</tr></thead></table></div>\n");
    // The height of a row of `lines` lines, in CSS px: its text, padding
    // and border; for chunks not laid out yet.
    let line_h = f64::from(if look.mono_size.is_finite() && look.mono_size > 0.0 { look.mono_size.min(200.0) } else { 13.0 }) * 1.5;
    for (k, chunk) in table.rows.chunks(CHUNK_ROWS).enumerate() {
        let height: f64 = chunk
            .iter()
            .map(|row| {
                let lines = row.iter().map(|t| t.chars().take(MAX_CELL_CHARS).filter(|&c| c == '\n').count() + 1).max().unwrap_or(1);
                lines as f64 * line_h + 7.0
            })
            .sum();
        let _ = writeln!(body, "<div class=\"ch\" style=\"contain-intrinsic-size: auto {}px\"><table class=\"grid\">{colgroup}<tbody>", height.ceil());
        for (i, row) in chunk.iter().enumerate() {
            let _ = write!(body, "<tr><td>{}</td>", k * CHUNK_ROWS + i + 1);
            for c in 0..cols {
                cell(&mut body, "td", row.get(c).map_or("", String::as_str));
            }
            body.push_str("</tr>\n");
        }
        body.push_str("</tbody></table></div>\n");
    }
    body.push_str("</div>\n");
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

/// One table cell, up to `MAX_CELL_CHARS` of its text; long text also goes
/// in its tooltip, as the cell may cut it.
fn cell(out: &mut String, tag: &str, text: &str) {
    let _ = write!(out, "<{tag}");
    let cut = text.char_indices().nth(MAX_CELL_CHARS).map(|(at, _)| at);
    if cut.is_some() || text.contains('\n') || text.chars().nth(48).is_some() {
        out.push_str(" title=\"");
        escape_into(out, text);
        out.push('"');
    }
    out.push('>');
    match cut {
        Some(at) => {
            escape_into(out, &text[..at]);
            out.push('…');
        }
        None => escape_into(out, text),
    }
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
        escape(&local_url(&resolve(file))),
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

/// The `nyx-file:` URL of an absolute path, encoded as `file_url` does,
/// signed: `?k=` and a keyed hash of the path that only this run of NyX
/// can make. A URL written in a file, or changed, is refused (see
/// `local_path`), so a page loads only the files NyX put in it. Callers
/// pass a path made canonical (`resolve`), so one file is one URL.
pub fn local_url(path: &Path) -> String {
    format!("{LOCAL_SCHEME}{}?k={}", &file_url(path)["file".len()..], sign(path))
}

/// The keyed hash `local_url` signs a path with: two SipHash keys drawn
/// at random for this run.
fn sign(path: &Path) -> String {
    use std::hash::BuildHasher;
    use std::os::unix::ffi::OsStrExt;
    static KEYS: std::sync::OnceLock<(std::hash::RandomState, std::hash::RandomState)> = std::sync::OnceLock::new();
    let (a, b) = KEYS.get_or_init(|| (std::hash::RandomState::new(), std::hash::RandomState::new()));
    let bytes = path.as_os_str().as_bytes();
    format!("{:016x}{:016x}", a.hash_one(bytes), b.hash_one(bytes))
}

/// The path a `nyx-file:` URL names, its bytes percent-decoded, if NyX
/// signed it (see `local_url`); the fragment is left out. `None` for
/// another scheme, a URL that is not an absolute path, or one without the
/// right signature.
pub fn local_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix(LOCAL_SCHEME)?.strip_prefix("://")?;
    // An empty host only.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let rest = rest.split('#').next()?;
    let (path, key) = rest.split_once('?')?;
    let path = path.starts_with('/').then(|| decode_path(path))??;
    (key.strip_prefix("k=")? == sign(&path)).then_some(path)
}

/// `path` as the file system has it: symlinks and `..` worked out for the
/// part of it that exists, the rest (a file not made yet) added by name.
pub fn resolve(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut head = path;
    let mut tail = Vec::new();
    let real = loop {
        if let Ok(real) = head.canonicalize() {
            break real;
        }
        match (head.parent(), head.components().next_back()) {
            (Some(parent), Some(last)) => {
                tail.push(last);
                head = parent;
            }
            _ => break PathBuf::from("/"),
        }
    };
    let mut out = real;
    for part in tail.into_iter().rev() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(p) => out.push(p),
            _ => {}
        }
    }
    out
}

/// `%XX` decoded to bytes; `None` for a broken escape or a NUL.
fn decode_path(text: &str) -> Option<PathBuf> {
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
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// Where an image of a Markdown file in folder `base` loads from: a
/// relative path, an absolute one or a `file:` URL becomes the signed
/// `nyx-file:` URL of the file it leads to; `None` (left as it is) for
/// any other URL.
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
    path.is_absolute().then(|| local_url(&resolve(&path)))
}

/// The MIME type of an image file, from its first bytes; `None` for
/// anything that is not an image WebKit shows (SVG: text whose first tag
/// is markup and that holds an `<svg` element).
pub fn sniff_image(head: &[u8]) -> Option<&'static str> {
    let brand = head.get(4..8).filter(|b| b == b"ftyp").and_then(|_| head.get(8..12));
    Some(match head {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [b'B', b'M', _, _, _, _, _, _, _, _, _, _, _, _, ..] => "image/bmp",
        [0, 0, 1 | 2, 0, ..] => "image/x-icon",
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => "image/tiff",
        _ => match brand {
            Some(b"avif" | b"avis") => "image/avif",
            Some(b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx") => "image/heic",
            Some(b"mif1" | b"msf1" | b"heif") => "image/heif",
            Some(_) => return None,
            None => {
                let text = String::from_utf8_lossy(head);
                let text = text.trim_start_matches('\u{feff}').trim_start();
                if !text.starts_with('<') || find_ignore_case(text, "<svg").is_none() {
                    return None;
                }
                "image/svg+xml"
            }
        },
    })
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

/// JSON for WKContentRuleListStore: block every load, then let file:, data:, about:, blob: and nyx-file: URLs through (first rule url-filter ".*" action block, then one "ignore-previous-rules" rule per allowed scheme, url-filter anchored like "^file:"), then block WebSockets by name once more. Must be valid JSON WebKit accepts.
pub fn content_rules() -> String {
    let mut out = String::from(r#"[{"trigger":{"url-filter":".*"},"action":{"type":"block"}}"#);
    for scheme in ["file", "data", "about", "blob", LOCAL_SCHEME] {
        let _ = write!(
            out,
            r#",{{"trigger":{{"url-filter":"^{scheme}:"}},"action":{{"type":"ignore-previous-rules"}}}}"#
        );
    }
    out.push_str(r#",{"trigger":{"url-filter":"^wss?:"},"action":{"type":"block"}}"#);
    out.push(']');
    out
}

/// The script run first in every frame of an HTML file's page, before its
/// own: it takes away WebRTC, which talks to the network past the content
/// rules, and without `network`, WebSockets, server-sent events and
/// beacons too (the content rules block those already; this is a second
/// lock). Frames a script makes and reaches into at once may miss it,
/// so each frame's window is cleaned too when a script asks for it.
pub fn guard_script(network: bool) -> String {
    let mut names = vec!["RTCPeerConnection", "webkitRTCPeerConnection", "RTCDataChannel", "RTCSessionDescription", "RTCIceCandidate", "RTCRtpSender", "RTCRtpReceiver", "RTCRtpTransceiver"];
    if !network {
        names.extend(["WebSocket", "EventSource", "WebTransport"]);
    }
    let names = names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(",");
    let beacon = if network { "" } else { "try { delete w.Navigator.prototype.sendBeacon; } catch (e) {}" };
    format!(
        r#"(() => {{
  const names = [{names}];
  const clean = (w) => {{
    if (!w) return;
    for (const n of names) {{
      try {{ delete w[n]; }} catch (e) {{}}
      try {{ Object.defineProperty(w, n, {{ value: undefined, writable: false, configurable: false }}); }} catch (e) {{}}
    }}
    {beacon}
  }};
  clean(window);
  for (const key of ["contentWindow", "contentDocument"]) {{
    const d = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, key);
    if (!d || !d.get) continue;
    const get = d.get;
    Object.defineProperty(HTMLIFrameElement.prototype, key, {{
      get() {{
        const v = get.call(this);
        try {{ clean(key === "contentWindow" ? v : v && v.defaultView); }} catch (e) {{}}
        return v;
      }},
      configurable: false,
    }});
  }}
}})();
"#
    )
}

// Pages from files.

/// The page for `path` of `kind` (not Html: for Html return a notice page saying it is shown as itself): reads the file itself with the caps below; an unreadable/missing file gives a notice page. `pixels` is for images (the caller measures them). Once `stop` is set, it gives up as soon as it can: what it returns then is of no use.
pub fn page(path: &Path, kind: Kind, look: &Look, pixels: Option<(u32, u32)>, stop: &AtomicBool) -> String {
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
                Ok(bytes) => markdown_doc_until(&file_text(&bytes), &name, look, path.parent(), stop),
                Err(e) => unreadable(e),
            }
        }
        Kind::Csv => {
            if meta.len() > MAX_CSV {
                let text = format!(
                    "It is {}; CSV is previewed up to {}.",
                    format_size(meta.len()),
                    format_size(MAX_CSV)
                );
                return notice_doc(&name, "Too large to preview", &text, look);
            }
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
            csv_doc(&sample, std::io::BufReader::with_capacity(256 << 10, file), tab, &name, look, stop)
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
                    cells.push(rest[open_end..close].to_string());
                    rest = &rest[close + 5..];
                }
                // The first is the row's number.
                cells.remove(0);
                cells
            })
            .collect()
    }

    fn page(path: &Path, kind: Kind, look: &Look, pixels: Option<(u32, u32)>) -> String {
        super::page(path, kind, look, pixels, &AtomicBool::new(false))
    }

    /// The numbered columns (from 1, row numbers first) a CSV page aligns
    /// as numbers.
    fn numeric_cols(page: &str) -> Vec<usize> {
        (1..=MAX_COLS + 1).filter(|n| page.contains(&format!(".grid td:nth-child({n}), .grid th:nth-child({n}) {{ text-align: right"))).collect()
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
        assert!(page.contains("<thead><tr><th></th>"));
        assert!(page.contains("<tr><td>2</td>"));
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
        // id and price, after the row numbers.
        assert_eq!(numeric_cols(&page), [2, 4]);
        assert!(page.contains("<th>id</th><th>name</th><th>price</th><th>code</th>"));
        assert!(page.contains("<td>1,200.50</td>"));
        // Only an empty column is not numeric.
        let page = csv("a,b\n1,\n2,\n");
        assert_eq!(numeric_cols(&page), [2], "{page}");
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

        // A long cell shows its start, and up to 2,000 characters in its
        // tooltip.
        let long = "x".repeat(100_000);
        let page = csv(&format!("h\n{long}\n"));
        let g = grid(&page);
        assert_eq!(g[1][0], format!("{}…", "x".repeat(MAX_CELL_CHARS)));
        assert!(page.contains(&format!("title=\"{}…\"", "x".repeat(MAX_TITLE_CHARS))));
        assert!(page.len() < 16 << 10, "{}", page.len());
        // Text past the budget is cut, and the rows after it left out.
        let cell = "x".repeat(3_000);
        let mut text = String::from("h\n");
        for _ in 0..400 {
            let _ = writeln!(text, "{cell}");
        }
        let page = csv(&text);
        let g = grid(&page);
        let shown = g.len() - 1;
        assert!((200..400).contains(&shown), "{shown}");
        assert!(g.last().unwrap()[0].ends_with('…'));
        assert!(page.contains(&format!("Showing the first {shown} of 400 rows; cell text was cut at 1 MB")));
        assert!(page.len() < (MAX_CELL_TEXT + (100 << 10)), "{}", page.len());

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
            "Cell text was cut at 1 MB"
        );
        assert_eq!(
            csv_footer(900, 1_234_567, 200, 201, true).unwrap(),
            "Showing the first 900 of 1,234,567 rows and the first 200 of 201 columns; cell text was cut at 1 MB"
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
        assert!(page.contains("src=\"nyx-file:///private/tmp/a%22%3Cb%3E.png?k="), "{page}");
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
        assert!(page.contains("<img src=\"nyx-file:///Users/a/My%20Pics/cat.png?k="));
        assert!(page.contains("\" alt=\"cat.png\">"));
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
        assert_eq!(rules.len(), 7);
        assert_eq!(rules[0]["trigger"]["url-filter"], ".*");
        assert_eq!(rules[0]["action"]["type"], "block");
        // WebSockets are blocked by name too.
        assert_eq!(rules[6]["trigger"]["url-filter"], "^wss?:");
        assert_eq!(rules[6]["action"]["type"], "block");
        let allowed: Vec<&str> = rules[1..6]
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
            let (path_part, key) = url.split_once("?k=").unwrap();
            assert!(!path_part.contains([' ', '#', '?', '"', '\'', '<']), "{url}");
            assert_eq!(key.len(), 32, "{url}");
            assert_eq!(local_path(&url).as_deref(), Some(Path::new(p)));
            assert_eq!(local_path(&format!("{url}#frag")).as_deref(), Some(Path::new(p)));
        }
        use std::os::unix::ffi::OsStrExt;
        let raw = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/bad\xFFname.png"));
        assert_eq!(local_path(&local_url(raw)).as_deref(), Some(raw));
        // Only what NyX signed: not a URL without its key, with another
        // file's key, or with a key changed.
        let a = local_url(Path::new("/a/b.png"));
        let b = local_url(Path::new("/a/c.png"));
        let b_key = b.split_once("?k=").unwrap().1;
        assert_eq!(local_path(&a.replace("localhost", "")).as_deref(), Some(Path::new("/a/b.png")));
        assert_eq!(local_path(&a.replacen("nyx-file:///", "nyx-file://localhost/", 1)).as_deref(), Some(Path::new("/a/b.png")));
        for bad in [
            "nyx-file:///a/b.png".to_string(),
            "nyx-file:///a/b.png?x#y".to_string(),
            format!("nyx-file:///a/b.png?k={b_key}"),
            format!("{a}0"),
            a.replace("?k=", "?k=0"),
            a.replace("nyx-file:///", "nyx-file://host/"),
        ] {
            assert_eq!(local_path(&bad), None, "{bad}");
        }
        for bad in ["file:///a.png", "nyx-file:a.png", "nyx-file:///a%2", "nyx-file:///a%00b", "nyx-file:///a%zz"] {
            assert_eq!(local_path(bad), None, "{bad}");
        }
        let base = Path::new("/w/docs");
        let src = |dest| image_source(dest, base).map(|u| u.split_once("?k=").unwrap().0.to_string());
        assert_eq!(src("img/a b.png").as_deref(), Some("nyx-file:///w/docs/img/a%20b.png"));
        assert_eq!(src("img/a%20b.png?v=1#x").as_deref(), Some("nyx-file:///w/docs/img/a%20b.png"));
        assert_eq!(src("../up.png").as_deref(), Some("nyx-file:///w/up.png"));
        assert_eq!(src("/abs/c.gif").as_deref(), Some("nyx-file:///abs/c.gif"));
        assert_eq!(src("file:///abs/c%23.gif").as_deref(), Some("nyx-file:///abs/c%23.gif"));
        for keep in ["https://x/y.png", "data:image/png;base64,AA", "javascript:alert(1)", "", "#top"] {
            assert_eq!(image_source(keep, base), None, "{keep}");
        }
        // In a page: the image of the image page, and Markdown's.
        let l = look();
        let img = image_page("a b.png", Path::new("/w/a b.png"), None, 3, &l);
        assert!(img.contains("src=\"nyx-file:///w/a%20b.png?k="), "{img}");
        let md = markdown_doc("![s](shot.png) ![w](https://e.test/x.png)", "t", &l, Some(base));
        assert!(md.contains("src=\"nyx-file:///w/docs/shot.png?k="), "{md}");
        assert!(md.contains("src=\"https://e.test/x.png\""), "{md}");
        assert!(md.contains("img-src nyx-file: data:"));
        assert!(content_rules().contains("^nyx-file:"));
        assert_eq!(image_mime(Path::new("/a/B.SVG")), Some("image/svg+xml"));
        assert_eq!(image_mime(Path::new("/a/b.HEIC")), Some("image/heic"));
        assert_eq!(image_mime(Path::new("/a/b.gif")), Some("image/gif"));
        assert_eq!(image_mime(Path::new("/a/b.html")), None);
        assert_eq!(image_mime(Path::new("/a/b")), None);
    }

    /// Raw HTML in Markdown may name any `nyx-file:` URL, with a query
    /// that changes the URL but not the file: each copy would be one more
    /// read of the file. Such URLs are made inert, and could not be signed.
    #[test]
    fn raw_html_cannot_ask_nyx_for_files() {
        let src: String = (0..3).map(|i| format!("<img src=\"nyx-file:///w/docs/big.png?{i}\">\n<IMG SRC=\"NYX-FILE:///w/docs/big.png\">\n")).collect();
        let page = markdown_doc(&src, "t", &look(), Some(Path::new("/w/docs")));
        assert!(find_ignore_case(body(&page), "nyx-file:").is_none(), "raw HTML loads through NyX: {page}");
        // Written out with entities it reaches WebKit as such, unsigned.
        assert_eq!(local_path("nyx-file:///w/docs/big.png?1"), None);
        assert_eq!(local_path("nyx-file:///w/docs/big.png?k=00000000000000000000000000000000"), None);
    }

    /// Path forms WebKit keeps apart that are one file are one URL.
    #[test]
    fn markdown_images_of_one_file_are_one_url() {
        let base = Path::new("/w/docs");
        let a = image_source("big.png", base).unwrap();
        let b = image_source(".//big.png", base).unwrap();
        let c = image_source("img/../big.png", base).unwrap();
        assert_eq!((a.as_str(), a.as_str()), (b.as_str(), c.as_str()));
        // Through a symlink, on disk.
        let dir = tmp("one-url");
        std::fs::create_dir_all(dir.join("real")).unwrap();
        std::fs::write(dir.join("real/i.png"), b"x").unwrap();
        let _ = std::os::unix::fs::symlink(dir.join("real"), dir.join("link"));
        assert_eq!(image_source("link/i.png", &dir), image_source("real/i.png", &dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A UTF-8 BOM must not end up in the first header cell.
    #[test]
    fn csv_bom_is_dropped() {
        let page = csv_page(b"\xef\xbb\xbfname,age\nann,3\n", false, &look());
        assert!(page.contains("<th>name</th>"), "{}", &page[page.find("<thead>").unwrap()..page.find("</thead>").unwrap()]);
    }

    fn utf16(text: &str, le: bool, bom: bool) -> Vec<u8> {
        let mut bytes = match (bom, le) {
            (false, _) => vec![],
            (true, true) => vec![0xff, 0xfe],
            (true, false) => vec![0xfe, 0xff],
        };
        for u in text.encode_utf16() {
            bytes.extend_from_slice(&if le { u.to_le_bytes() } else { u.to_be_bytes() });
        }
        bytes
    }

    /// Excel's "Unicode text" export: UTF-16LE with a BOM, tab-separated.
    #[test]
    fn utf16_csv_is_read_as_text() {
        let text = "name\tage\r\nann\t3\r\n";
        let page = csv_page(&utf16(text, true, true), true, &look());
        assert!(page.contains(">name</th>") && page.contains(">ann</td>"), "{}", &page[page.find("<table").unwrap()..]);
        // Big endian, the separator guessed; letters past the BMP.
        let page = csv_page(&utf16("名前;emoji\n\u{1F600};x\n", false, true), false, &look());
        assert_eq!(grid(&page), [["名前", "emoji"], ["\u{1F600}", "x"]]);
        // Without a BOM, mostly ASCII.
        let page = csv_page(&utf16("name;note\nann;hi \u{1F600}\nbob;x\n", true, false), false, &look());
        assert_eq!(grid(&page), [["name", "note"], ["ann", "hi \u{1F600}"], ["bob", "x"]]);
        // Markdown too.
        let dir = tmp("utf16");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("u.md");
        std::fs::write(&p, utf16("# Tiêu đề\n", true, true)).unwrap();
        assert!(page_of(&p, Kind::Markdown).contains("<h1 id=\"tiêu-đề\">Tiêu đề</h1>"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn page_of(path: &Path, kind: Kind) -> String {
        page(path, kind, &look(), None)
    }

    #[test]
    fn encodings_are_told_by_their_start() {
        assert_eq!(encoding(b"\xEF\xBB\xBFa"), Encoding::Utf8 { bom: 3 });
        assert_eq!(encoding(b"\xFF\xFEa\0"), Encoding::Utf16 { le: true, bom: 2 });
        assert_eq!(encoding(b"\xFE\xFF\0a"), Encoding::Utf16 { le: false, bom: 2 });
        assert_eq!(encoding(&utf16("a,b\n1,2\n", true, false)), Encoding::Utf16 { le: true, bom: 0 });
        assert_eq!(encoding(&utf16("a,b\n1,2\n", false, false)), Encoding::Utf16 { le: false, bom: 0 });
        for utf8 in [&b"a,b\n1,2\n"[..], b"", b"a", "ảnh,mèo\n".as_bytes(), b"a\0b,c,d,e\n"] {
            assert_eq!(encoding(utf8), Encoding::Utf8 { bom: 0 }, "{utf8:?}");
        }
        assert_eq!(file_text(&utf16("hi \u{1F600}", false, true)), "hi \u{1F600}");
        // A broken pair and a lone byte.
        assert_eq!(utf16_text(&[0x3D, 0xD8, b'a', 0, b'b'], true), "\u{FFFD}a\u{FFFD}");
    }

    /// Streamed a few bytes at a time, pairs split anywhere.
    #[test]
    fn utf16_streams_as_utf8() {
        struct Drip<'a>(&'a [u8], usize);
        impl Read for Drip<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = self.1.min(self.0.len()).min(buf.len());
                buf[..n].copy_from_slice(&self.0[..n]);
                self.0 = &self.0[n..];
                Ok(n)
            }
        }
        let text: String = (0..500).map(|i| format!("{i},ả,\u{1F600}\n")).collect();
        for le in [true, false] {
            let bytes = utf16(&text, le, false);
            for step in [1, 2, 3, 5, 4096] {
                let mut out = String::new();
                Utf16::new(Drip(&bytes, step), le).read_to_string(&mut out).unwrap();
                assert_eq!(out, text, "{le} {step}");
            }
        }
    }

    /// The rows past those shown are counted without reading them as CSV,
    /// and come out as the CSV reader counts them.
    #[test]
    fn rows_past_the_caps_are_counted_right() {
        let tails = [
            "a,b\n",
            "\"q,\nuoted\",2\r\n",
            "\n\n",
            "x,\"say \"\"hi\"\"\n\",z,w\n",
            "5\" pipe,b\n",
            "\r",
            "last,no,end",
        ];
        for skip in 0..tails.len() {
            let mut text = String::from("h1,h2\n");
            for i in 0..MAX_ROWS * 2 + 777 {
                text.push_str(tails[(i + skip) % tails.len()]);
            }
            let mut reader = csv::ReaderBuilder::new().has_headers(false).flexible(true).from_reader(text.as_bytes());
            let mut want_cols = 0;
            let want = reader.byte_records().map(|r| want_cols = want_cols.max(r.unwrap().len())).count() - 1;
            let table = read_table(text.as_bytes(), b',', &AtomicBool::new(false)).unwrap();
            assert_eq!(table.rows.len(), MAX_ROWS, "{skip} {} {} {}", table.total_rows, table.total_cols, table.text_cut);
            assert_eq!((table.total_rows, table.total_cols), (want, want_cols), "{skip}");
        }
    }

    #[test]
    fn wide_tables_show_fewer_rows() {
        let row: Vec<String> = (0..100).map(|i| i.to_string()).collect();
        let row = row.join(",");
        let text: String = std::iter::repeat_n(format!("{row}\n"), 2_001).collect();
        let page = csv(&text);
        assert_eq!(grid(&page).len() - 1, MAX_CELLS / 100);
        assert!(page.contains("Showing the first 500 of 2,000 rows"), "footer");
        // A wide row late in the shown part counts for the rows before.
        let mut text = String::from("h\n");
        for _ in 0..1_000 {
            text.push_str("1\n");
        }
        text.push_str(&format!("{}\n", vec!["x"; 200].join(",")));
        let page = csv(&text);
        assert_eq!(grid(&page).len() - 1, MAX_CELLS / 200);
        assert!(page.contains("Showing the first 250 of 1,001 rows"));
    }

    /// What makes a CSV page cheap to scroll: one sticky header, nothing
    /// sticky per row, chunks WebKit may skip, an opaque page.
    #[test]
    fn csv_pages_are_cheap_to_scroll() {
        let mut text = String::from("a,b\n");
        for i in 0..1_000 {
            let _ = writeln!(text, "{i},x");
        }
        let page = csv(&text);
        let b = body(&page);
        assert_eq!(b.matches("class=\"hd\"").count(), 1);
        assert_eq!(page.matches("position: sticky").count(), 1, "one sticky rule");
        assert!(!b.contains("class=\"row\""));
        assert_eq!(b.matches("<div class=\"ch\"").count(), 1_000_usize.div_ceil(CHUNK_ROWS));
        assert!(b.contains("contain-intrinsic-size: auto "));
        assert!(page.contains("body.csv { background: rgb(var(--bg)); }"));
        assert!(page.contains("table-layout: fixed"));
        // Row numbers go on across chunks.
        assert!(b.contains("<tr><td>201</td>") && b.contains("<tr><td>1000</td>"));
    }

    #[test]
    fn huge_csv_is_a_notice() {
        let p = tmp("big.csv");
        let f = File::create(&p).unwrap();
        f.set_len(MAX_CSV + 1).unwrap();
        let page = page_of(&p, Kind::Csv);
        assert!(page.contains("Too large to preview") && page.contains("CSV is previewed up to 256 MB."), "{page}");
        std::fs::remove_file(&p).unwrap();
    }

    /// A stopped render gives up instead of making the whole page.
    #[test]
    fn a_stopped_render_gives_up() {
        let stop = AtomicBool::new(true);
        let src = format!("```rust\n{}```\n", "fn main() {}\n".repeat(10_000));
        let page = markdown_doc_until(&src, "t", &look(), None, &stop);
        assert!(!page.contains("fn main"));
        let text: String = (0..MAX_ROWS * 2).map(|i| format!("{i}\n")).collect();
        assert!(read_table(text.as_bytes(), b',', &stop).is_none());
    }

    /// Code past the highlight budget shows as plain text, all of it.
    #[test]
    fn long_code_is_highlighted_only_so_far() {
        let line = "fn main() { let x = 1; }\n";
        let n = MAX_HIGHLIGHT / line.len() * 2;
        let page = md(&format!("```rust\n{}```\n\n```rust\nfn after() {{}}\n```\n", line.repeat(n)));
        let b = body(&page);
        let code = &b[b.find("<code").unwrap()..b.find("</code>").unwrap()];
        let plain: String = {
            let mut out = String::new();
            let mut tag = false;
            for c in code[code.find('>').unwrap() + 1..].chars() {
                match c {
                    '<' => tag = true,
                    '>' if tag => tag = false,
                    c if !tag => out.push(c),
                    _ => {}
                }
            }
            out
        };
        assert_eq!(plain, line.repeat(n).trim_end());
        let spans = code.matches("<span").count();
        assert!(spans > 1000, "{spans}");
        // The second half has none, nor the next block.
        let plain_tail = &code[code.rfind("</span>").unwrap()..];
        assert!(plain_tail.matches('\n').count() >= n / 2 - 2, "{}", plain_tail.matches('\n').count());
        let next = &b[b.rfind("<code").unwrap()..];
        assert!(!next.contains("<span"), "{next}");
    }

    #[test]
    fn images_are_told_by_their_bytes() {
        let cases: &[(&[u8], &str)] = &[
            (b"\x89PNG\r\n\x1a\n....", "image/png"),
            (b"\xFF\xD8\xFF\xE0", "image/jpeg"),
            (b"GIF89a..", "image/gif"),
            (b"GIF87a..", "image/gif"),
            (b"RIFF\0\0\0\0WEBPVP8 ", "image/webp"),
            (b"BM\0\0\0\0\0\0\0\0\x36\0\0\0", "image/bmp"),
            (b"\0\0\x01\0\x01\0", "image/x-icon"),
            (b"II*\0", "image/tiff"),
            (b"MM\0*", "image/tiff"),
            (b"\0\0\0\x18ftypheic\0\0", "image/heic"),
            (b"\0\0\0\x18ftypmif1\0\0", "image/heif"),
            (b"\0\0\0\x1cftypavif\0\0", "image/avif"),
            (b"<svg xmlns='http://www.w3.org/2000/svg'/>", "image/svg+xml"),
            (b"\xEF\xBB\xBF <?xml version='1.0'?>\n<!-- x -->\n<SVG>", "image/svg+xml"),
        ];
        for (head, mime) in cases {
            assert_eq!(sniff_image(head), Some(*mime), "{head:?}");
        }
        for head in [&b"not an image"[..], b"", b"BM", b"<html><body>", b"\0\0\0\x18ftypmp42", b"{\"svg\": \"<svg>\"}"] {
            assert_eq!(sniff_image(head), None, "{head:?}");
        }
    }

    #[test]
    fn html_files_lose_webrtc_and_without_network_websockets() {
        let off = guard_script(false);
        let on = guard_script(true);
        for name in ["RTCPeerConnection", "webkitRTCPeerConnection", "RTCDataChannel"] {
            assert!(off.contains(&format!("\"{name}\"")) && on.contains(&format!("\"{name}\"")), "{name}");
        }
        for name in ["WebSocket", "EventSource", "sendBeacon"] {
            assert!(off.contains(name) && !on.contains(name), "{name}");
        }
        assert!(off.contains("contentWindow"));
    }

    /// Size of the page of a CSV at the caps, and what it costs to make.
    /// Prints; asserts only that the page stays small.
    #[test]
    #[ignore = "measurement: run with --ignored --nocapture"]
    fn csv_at_the_caps_size_and_time() {
        use std::time::Instant;
        for cols in [10usize, 50, 200] {
            let mut text = String::new();
            for r in 0..=MAX_ROWS {
                let row: Vec<String> = (0..cols).map(|c| if r == 0 { format!("col{c}") } else { format!("{}", r * c) }).collect();
                text.push_str(&row.join(","));
                text.push('\n');
            }
            let t = Instant::now();
            let page = csv_page(text.as_bytes(), false, &look());
            let cells = page.matches("<td").count();
            eprintln!(
                "csv {cols} cols: source {} KB, page {} KB, {} cells, sticky elements {}, made in {:?}",
                text.len() >> 10,
                page.len() >> 10,
                cells,
                page.matches("class=\"hd\"").count(),
                t.elapsed()
            );
            assert!(page.len() < 2_500 << 10);
        }
    }

    /// Pathological Markdown: time to make the page.
    #[test]
    #[ignore = "measurement: run with --ignored --nocapture"]
    fn pathological_markdown_time() {
        use std::time::Instant;
        let cases: Vec<(&str, String)> = vec![
            ("nested quotes 50k", ">".repeat(50_000) + " x\n"),
            ("nested lists 5k", (0..5_000).map(|i| format!("{}- x\n", "  ".repeat(i))).collect()),
            ("brackets 200k", "[".repeat(200_000)),
            ("emphasis 200k", "*a ".repeat(200_000)),
            ("links refs 50k", (0..50_000).map(|i| format!("[a{i}]: http://x/{i}\n[a{i}]\n")).collect()),
            ("raw html 1MB", "<div><span>".repeat(90_000)),
            ("lt 1MB", "<".repeat(1 << 20)),
            ("code 4MB", format!("```rust\n{}```\n", "fn main() { let x = 1; }\n".repeat(160_000))),
            ("urls 1MB", "https://a.b/c ".repeat(75_000)),
            ("table 4MB", format!("|a|b|c|\n|-|-|-|\n{}", "|1|2|3|\n".repeat(500_000))),
        ];
        for (name, src) in cases {
            let t = Instant::now();
            let page = markdown_page(&src, &look());
            eprintln!("md {name}: source {} KB, page {} KB, {:?}", src.len() >> 10, page.len() >> 10, t.elapsed());
        }
    }
}
