use std::fmt::Write as _;

use super::*;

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

pub(super) fn escape_into(out: &mut String, text: &str) {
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
pub(super) fn document(title: &str, class: &str, look: &Look, body: &str) -> String {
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

pub(super) fn notice_doc(name: &str, title: &str, text: &str, look: &Look) -> String {
    let body = format!("<h1>{}</h1>\n<p>{}</p>\n", escape(title), escape(text));
    document(name, "notice", look, &body)
}
