//! Pull request descriptions and comments parsed as GitHub renders them:
//! markdown and the HTML bots write into blocks (headings, paragraphs,
//! lists, quotes and alerts, code, tables, rules, folds) of inline runs
//! that keep their style, their link and what a badge says. `flow` lays
//! the blocks out in lines for the screen.
//!
//! Nothing is fetched or run: an image is its alt text (a pill for a
//! badge, a chip for a picture), scripts, styles and frames go with their
//! content, and other tags go with their text kept.

use pulldown_cmark::{Alignment, BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use super::markdown::{HTML_HIDDEN, HtmlTag, decode_entities, html_attr, html_tag};
use crate::ui::git::Tone;

/// A block of a body.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// A heading, its level 1 to 6.
    Heading(u8, Vec<Inline>),
    Para(Vec<Inline>),
    /// A list: numbered from `start`, or bullets.
    List { start: Option<u64>, items: Vec<Item> },
    /// A quote, or a GitHub alert (`> [!NOTE]`).
    Quote { alert: Option<Alert>, blocks: Vec<Block> },
    /// A code block and its language ("suggestion" for a suggested change).
    Code { lang: String, text: String },
    /// A table: the alignment of its columns, its header row and its rows.
    Table { align: Vec<Align>, head: Vec<Vec<Inline>>, rows: Vec<Vec<Vec<Inline>>> },
    Rule,
    /// A fold (`<details>`): its summary, whether it starts open, and what
    /// it folds.
    Details { summary: Vec<Inline>, open: bool, blocks: Vec<Block> },
}

/// An item of a list: a task's box, ticked or not, and its blocks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
}

/// The kinds of GitHub's alerts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl Alert {
    pub fn title(self) -> &'static str {
        match self {
            Alert::Note => "Note",
            Alert::Tip => "Tip",
            Alert::Important => "Important",
            Alert::Warning => "Warning",
            Alert::Caution => "Caution",
        }
    }

    pub fn tone(self) -> Tone {
        match self {
            Alert::Note => Tone::Blue,
            Alert::Tip => Tone::Mint,
            Alert::Important => Tone::Purple,
            Alert::Warning => Tone::Amber,
            Alert::Caution => Tone::Danger,
        }
    }
}

/// How a table's column is aligned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// The style of a run of text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// `<sub>`, `<sup>`, `<small>`: smaller and dim.
    pub small: bool,
}

/// A run inside a block. A link is its target as written: a URL, or
/// "@login" and "#123" for a mention and a reference.
#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text { text: String, style: Style, link: Option<String> },
    Code { text: String, link: Option<String> },
    /// A key (`<kbd>`).
    Kbd(String),
    /// A badge: an image's alt text as an outlined pill in its meaning's
    /// tone.
    Pill { text: String, tone: Tone, link: Option<String> },
    /// An image that is not a badge: its alt text in a chip that opens
    /// `link` (the image, or the link around it).
    Image { alt: String, link: String },
    /// A line break.
    Break,
}

impl Inline {
    /// Its text as read.
    #[cfg(test)]
    pub fn text(&self) -> &str {
        match self {
            Inline::Text { text, .. } | Inline::Code { text, .. } | Inline::Kbd(text) | Inline::Pill { text, .. } => text,
            Inline::Image { alt, .. } => alt,
            Inline::Break => "\n",
        }
    }

    pub fn link(&self) -> Option<&str> {
        match self {
            Inline::Text { link, .. } | Inline::Code { link, .. } | Inline::Pill { link, .. } => link.as_deref(),
            Inline::Image { link, .. } => Some(link),
            _ => None,
        }
    }
}

/// The text of `inl`, on one line.
#[cfg(test)]
pub fn plain(inl: &[Inline]) -> String {
    inl.iter().map(|i| if matches!(i, Inline::Break) { " " } else { i.text() }).collect()
}

/// The blocks of body `md`.
pub fn parse(md: &str) -> Vec<Block> {
    let mut b = Builder::default();
    b.frames.push(Frame::Root(Vec::new()));
    let opts = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_GFM;
    let mut html: Option<String> = None;
    for ev in Parser::new_ext(md, opts) {
        match ev {
            Event::Start(Tag::HtmlBlock) => {
                b.flush();
                html = Some(String::new());
            }
            Event::End(TagEnd::HtmlBlock) => {
                if let Some(h) = html.take() {
                    b.html(&h, true);
                }
            }
            Event::Html(t) => match html.as_mut() {
                Some(h) => h.push_str(&t),
                None => b.html(&t, true),
            },
            Event::InlineHtml(t) => b.html(&t, false),
            Event::Start(tag) => b.start(tag),
            Event::End(tag) => b.end(tag),
            Event::Text(t) => b.text(&t, false),
            Event::Code(t) => b.code_span(&t),
            Event::SoftBreak => b.text(" ", false),
            Event::HardBreak => b.brk(),
            Event::Rule => {
                b.flush();
                b.push_block(Block::Rule);
            }
            Event::TaskListMarker(done) => {
                if let Some(Frame::Item { task, .. }) = b.frames.last_mut() {
                    *task = Some(done);
                }
            }
            Event::InlineMath(t) | Event::DisplayMath(t) => b.text(&t, false),
            Event::FootnoteReference(_) => {}
        }
    }
    b.finish()
}

/// What is open while reading.
#[derive(Debug)]
enum Frame {
    Root(Vec<Block>),
    Quote { alert: Option<Alert>, blocks: Vec<Block> },
    List { start: Option<u64>, items: Vec<Item> },
    Item { task: Option<bool>, blocks: Vec<Block> },
    Details { summary: Option<Vec<Inline>>, open: bool, blocks: Vec<Block> },
    Table { align: Vec<Align>, head: Vec<Vec<Inline>>, rows: Vec<Vec<Vec<Inline>>>, row: Option<Vec<Vec<Inline>>>, in_head: bool },
}

#[derive(Default)]
struct Builder {
    frames: Vec<Frame>,
    /// The runs of the paragraph (or summary, or cell) being read.
    inl: Vec<Inline>,
    heading: Option<u8>,
    /// Reading a `<summary>`, a table's cell.
    summary: bool,
    cell: bool,
    bold: u32,
    italic: u32,
    strike: u32,
    small: u32,
    /// Inside `<code>` in HTML.
    code: u32,
    /// The links open, innermost last (`None` for an `<a>` without one).
    links: Vec<Option<String>>,
    /// A markdown image being read: its URL and alt text.
    image: Option<(String, String)>,
    /// A `<kbd>` being read.
    kbd: Option<String>,
    /// A code block being read: its language and text.
    block: Option<(String, String)>,
    /// Inside a tag whose content is not text, until its end tag.
    hidden: Option<String>,
    picture: u32,
}

impl Builder {
    fn style(&self) -> Style {
        Style { bold: self.bold > 0, italic: self.italic > 0, strike: self.strike > 0, small: self.small > 0 }
    }

    fn link(&self) -> Option<String> {
        self.links.iter().rev().find_map(|l| l.clone())
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph => self.flush(),
            Tag::Heading { level, .. } => {
                self.flush();
                self.heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                });
            }
            Tag::BlockQuote(kind) => {
                self.flush();
                let alert = kind.map(|k| match k {
                    BlockQuoteKind::Note => Alert::Note,
                    BlockQuoteKind::Tip => Alert::Tip,
                    BlockQuoteKind::Important => Alert::Important,
                    BlockQuoteKind::Warning => Alert::Warning,
                    BlockQuoteKind::Caution => Alert::Caution,
                });
                self.frames.push(Frame::Quote { alert, blocks: Vec::new() });
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info.split([' ', ',', '{']).next().unwrap_or_default().to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.block = Some((lang, String::new()));
            }
            Tag::List(start) => {
                self.flush();
                self.frames.push(Frame::List { start, items: Vec::new() });
            }
            Tag::Item => {
                self.flush();
                if !matches!(self.frames.last(), Some(Frame::List { .. })) {
                    self.frames.push(Frame::List { start: None, items: Vec::new() });
                }
                self.frames.push(Frame::Item { task: None, blocks: Vec::new() });
            }
            Tag::Table(align) => {
                self.flush();
                let align = align
                    .iter()
                    .map(|a| match a {
                        Alignment::Center => Align::Center,
                        Alignment::Right => Align::Right,
                        _ => Align::Left,
                    })
                    .collect();
                self.frames.push(Frame::Table { align, head: Vec::new(), rows: Vec::new(), row: None, in_head: false });
            }
            Tag::TableHead => self.row(true),
            Tag::TableRow => self.row(false),
            Tag::TableCell => self.open_cell(),
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.strike += 1,
            Tag::Superscript | Tag::Subscript => self.small += 1,
            Tag::Link { dest_url, .. } => self.links.push(Some(dest_url.to_string()).filter(|u| !u.is_empty())),
            Tag::Image { dest_url, .. } => self.image = Some((dest_url.to_string(), String::new())),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.flush(),
            TagEnd::Heading(_) => {
                self.flush();
                self.heading = None;
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.close_to(|f| matches!(f, Frame::Quote { .. }));
            }
            TagEnd::CodeBlock => self.end_code(),
            TagEnd::List(_) => {
                self.flush();
                self.close_to(|f| matches!(f, Frame::List { .. }));
            }
            TagEnd::Item => {
                self.flush();
                self.close_to(|f| matches!(f, Frame::Item { .. }));
            }
            TagEnd::Table => {
                self.close_cell();
                self.end_row();
                self.close_to(|f| matches!(f, Frame::Table { .. }));
            }
            TagEnd::TableHead | TagEnd::TableRow => {
                self.close_cell();
                self.end_row();
            }
            TagEnd::TableCell => self.close_cell(),
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
            TagEnd::Superscript | TagEnd::Subscript => self.small = self.small.saturating_sub(1),
            TagEnd::Link => {
                self.links.pop();
            }
            TagEnd::Image => {
                if let Some((url, alt)) = self.image.take() {
                    self.image(alt, url, None, None);
                }
            }
            _ => {}
        }
    }

    /// Text `t`; `html` when it is HTML's, whose runs of spaces and
    /// newlines are one space.
    fn text(&mut self, t: &str, html: bool) {
        if self.hidden.is_some() {
            return;
        }
        if let Some((_, text)) = self.block.as_mut() {
            text.push_str(t);
            return;
        }
        let owned;
        let t = if html {
            owned = collapse(&decode_entities(t));
            owned.as_str()
        } else {
            t
        };
        if let Some((_, alt)) = self.image.as_mut() {
            alt.push_str(t);
            return;
        }
        if let Some(k) = self.kbd.as_mut() {
            k.push_str(t);
            return;
        }
        if self.code > 0 {
            self.code_span(t);
            return;
        }
        let style = self.style();
        let link = self.link();
        let t = shortcodes(t);
        if link.is_some() {
            push_text(&mut self.inl, &t, style, link);
            return;
        }
        for (piece, link) in autolinks(&t) {
            push_text(&mut self.inl, piece, style, link);
        }
    }

    fn code_span(&mut self, t: &str) {
        if self.hidden.is_some() {
            return;
        }
        let link = self.link();
        match self.inl.last_mut() {
            Some(Inline::Code { text, link: l }) if *l == link => text.push_str(t),
            _ => self.inl.push(Inline::Code { text: t.to_string(), link }),
        }
    }

    fn brk(&mut self) {
        if let Some((_, text)) = self.block.as_mut() {
            text.push('\n');
        } else if self.hidden.is_none() {
            self.inl.push(Inline::Break);
        }
    }

    /// An image: nothing for a decorative one (no alt text), a pill for a
    /// badge (inside `<picture>`, small, or a badge service's), else a
    /// chip that opens it.
    fn image(&mut self, alt: String, src: String, w: Option<f32>, h: Option<f32>) {
        let alt = alt.trim().to_string();
        if alt.is_empty() {
            return;
        }
        let small = match (w, h) {
            (Some(w), Some(h)) => w <= 160.0 && h <= 40.0,
            (None, Some(h)) => h <= 32.0,
            (Some(w), None) => w <= 80.0,
            _ => false,
        };
        let link = self.link();
        if self.picture > 0 || small || src.contains("shields.io") || src.contains("/badge") {
            self.inl.push(Inline::Pill { text: pill_text(&alt), tone: pill_tone(&alt), link });
        } else {
            self.inl.push(Inline::Image { alt, link: link.unwrap_or(src) });
        }
    }

    /// The paragraph being read ends: a block of the container it is in,
    /// unless it is blank. A summary's or a cell's runs wait for their end.
    fn flush(&mut self) {
        if self.summary || self.cell {
            return;
        }
        let mut inl = std::mem::take(&mut self.inl);
        trim(&mut inl);
        if inl.is_empty() {
            return;
        }
        let b = match self.heading {
            Some(level) => Block::Heading(level, inl),
            None => Block::Para(inl),
        };
        self.push_block(b);
    }

    /// Add `b` to the container open: text straight in a list is an item
    /// of its own; text in a table outside its cells is dropped.
    fn push_block(&mut self, b: Block) {
        if matches!(self.frames.last(), Some(Frame::List { .. })) {
            self.frames.push(Frame::Item { task: None, blocks: Vec::new() });
        }
        if let Some(Frame::Root(bs) | Frame::Quote { blocks: bs, .. } | Frame::Item { blocks: bs, .. } | Frame::Details { blocks: bs, .. }) = self.frames.last_mut() {
            bs.push(b);
        }
    }

    /// Close the frames open down to the innermost one `is` holds (none
    /// when there is none), each a block of the one around it.
    fn close_to(&mut self, is: impl Fn(&Frame) -> bool) {
        let Some(at) = self.frames.iter().rposition(&is) else {
            return;
        };
        if at == 0 {
            return;
        }
        while self.frames.len() > at {
            self.close_top();
        }
    }

    fn close_top(&mut self) {
        if self.frames.len() <= 1 {
            return;
        }
        let f = self.frames.pop().unwrap();
        match f {
            Frame::Root(_) => {}
            Frame::Item { task, blocks } => {
                if let Some(Frame::List { items, .. }) = self.frames.last_mut() {
                    items.push(Item { task, blocks });
                }
            }
            Frame::List { start, items } => {
                if !items.is_empty() {
                    self.push_block(Block::List { start, items });
                }
            }
            Frame::Quote { alert, blocks } => {
                if !blocks.is_empty() || alert.is_some() {
                    self.push_block(Block::Quote { alert, blocks });
                }
            }
            Frame::Details { summary, open, blocks } => {
                let summary = summary.filter(|s| !s.is_empty()).unwrap_or_else(|| vec![Inline::Text { text: "Details".into(), style: Style::default(), link: None }]);
                self.push_block(Block::Details { summary, open, blocks });
            }
            Frame::Table { align, mut head, mut rows, row, .. } => {
                if let Some(r) = row.filter(|r| !r.is_empty()) {
                    rows.push(r);
                }
                if head.is_empty() && !rows.is_empty() {
                    head = rows.remove(0);
                }
                let cols = rows.iter().map(Vec::len).chain([head.len()]).max().unwrap_or(0);
                if cols > 0 {
                    let mut align = align;
                    align.resize(cols, Align::Left);
                    for r in rows.iter_mut().chain([&mut head]) {
                        r.resize(cols, Vec::new());
                    }
                    self.push_block(Block::Table { align, head, rows });
                }
            }
        }
    }

    fn table(&mut self) -> Option<&mut Frame> {
        self.frames.iter_mut().rev().find(|f| matches!(f, Frame::Table { .. }))
    }

    /// A row of the table starts (the header's when `head`).
    fn row(&mut self, head: bool) {
        self.close_cell();
        self.end_row();
        if let Some(Frame::Table { row, in_head, .. }) = self.table() {
            *row = Some(Vec::new());
            if head {
                *in_head = true;
            }
        }
    }

    fn end_row(&mut self) {
        if let Some(Frame::Table { head, rows, row, in_head, .. }) = self.table()
            && let Some(r) = row.take()
        {
            if *in_head && head.is_empty() {
                *head = r;
            } else if !r.is_empty() {
                rows.push(r);
            }
            *in_head = false;
        }
    }

    fn open_cell(&mut self) {
        self.close_cell();
        self.flush();
        if let Some(Frame::Table { row, .. }) = self.table() {
            row.get_or_insert_with(Vec::new);
            self.cell = true;
        }
    }

    fn close_cell(&mut self) {
        if !self.cell {
            return;
        }
        self.cell = false;
        let mut inl = std::mem::take(&mut self.inl);
        trim(&mut inl);
        if let Some(Frame::Table { row, .. }) = self.table() {
            row.get_or_insert_with(Vec::new).push(inl);
        }
    }

    fn end_code(&mut self) {
        if let Some((lang, text)) = self.block.take() {
            let text = text.trim_end_matches('\n').replace('\t', "    ");
            self.push_block(Block::Code { lang, text });
        }
    }

    /// HTML `src`: its tags open and close what they stand for, its text
    /// is text. `block` for an HTML block, whose spaces are as a browser
    /// shows them.
    fn html(&mut self, src: &str, block: bool) {
        let mut rest = src;
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix("<!--") {
                rest = after.find("-->").map_or("", |i| &after[i + 3..]);
                continue;
            }
            if rest.starts_with("<!") || rest.starts_with("<?") {
                rest = rest.find('>').map_or("", |i| &rest[i + 1..]);
                continue;
            }
            if let Some((tag, len)) = html_tag(rest) {
                rest = &rest[len..];
                self.tag(tag);
                continue;
            }
            let first = rest.chars().next().map_or(1, char::len_utf8);
            let n = rest[first..].find('<').map_or(rest.len(), |i| i + first);
            let t = &rest[..n];
            if self.block.is_some() {
                // In `<pre>`: as written.
                self.text(&decode_entities(t), false);
            } else if block {
                self.text(t, true);
            } else {
                self.text(&decode_entities(t), false);
            }
            rest = &rest[n..];
        }
    }

    fn tag(&mut self, tag: HtmlTag) {
        let name = tag.name.as_str();
        if let Some(h) = &self.hidden {
            if tag.close && name == h {
                self.hidden = None;
            }
            return;
        }
        // In `<pre>` only its end and line breaks count.
        if self.block.is_some() && name != "pre" && name != "br" {
            return;
        }
        let attr = |a: &str| html_attr(&tag.attrs, a);
        match (name, tag.close) {
            (n, false) if HTML_HIDDEN.contains(&n) && !tag.empty => self.hidden = Some(n.to_string()),
            ("br", _) => self.brk(),
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", close) => {
                self.flush();
                self.heading = if close { None } else { name[1..].parse().ok() };
            }
            ("details", false) => {
                self.flush();
                self.frames.push(Frame::Details { summary: None, open: attr("open").is_some(), blocks: Vec::new() });
            }
            ("details", true) => {
                self.end_summary();
                self.flush();
                self.close_to(|f| matches!(f, Frame::Details { .. }));
            }
            ("summary", false) => {
                self.flush();
                if matches!(self.frames.last(), Some(Frame::Details { .. })) {
                    self.summary = true;
                }
            }
            ("summary", true) => self.end_summary(),
            ("ul" | "ol", false) => {
                self.flush();
                let start = (name == "ol").then(|| attr("start").and_then(|s| s.trim().parse().ok()).unwrap_or(1));
                self.frames.push(Frame::List { start, items: Vec::new() });
            }
            ("ul" | "ol", true) => {
                self.flush();
                self.close_to(|f| matches!(f, Frame::List { .. }));
            }
            ("li", false) => {
                self.flush();
                if matches!(self.frames.last(), Some(Frame::Item { .. })) {
                    self.close_top();
                }
                if !matches!(self.frames.last(), Some(Frame::List { .. })) {
                    self.frames.push(Frame::List { start: None, items: Vec::new() });
                }
                self.frames.push(Frame::Item { task: None, blocks: Vec::new() });
            }
            ("li", true) => {
                self.flush();
                if matches!(self.frames.last(), Some(Frame::Item { .. })) {
                    self.close_top();
                }
            }
            ("blockquote", false) => {
                self.flush();
                self.frames.push(Frame::Quote { alert: None, blocks: Vec::new() });
            }
            ("blockquote", true) => {
                self.flush();
                self.close_to(|f| matches!(f, Frame::Quote { .. }));
            }
            ("pre", false) => {
                self.flush();
                let lang = attr("lang").unwrap_or_default();
                self.block = Some((lang, String::new()));
            }
            ("pre", true) => self.end_code(),
            ("table", false) => {
                self.flush();
                self.frames.push(Frame::Table { align: Vec::new(), head: Vec::new(), rows: Vec::new(), row: None, in_head: false });
            }
            ("table", true) => {
                self.close_cell();
                self.end_row();
                self.close_to(|f| matches!(f, Frame::Table { .. }));
            }
            ("thead", false) => {
                if let Some(Frame::Table { in_head, .. }) = self.table() {
                    *in_head = true;
                }
            }
            ("tr", false) => {
                let head = matches!(self.table(), Some(Frame::Table { in_head: true, .. }));
                self.row(head);
            }
            ("tr", true) => {
                self.close_cell();
                self.end_row();
            }
            ("th" | "td", false) => {
                let align = match attr("align").as_deref().map(str::to_ascii_lowercase).as_deref() {
                    Some("center") => Some(Align::Center),
                    Some("right") => Some(Align::Right),
                    _ => None,
                };
                if let Some(Frame::Table { align: aligns, row, rows, .. }) = self.table()
                    && let Some(a) = align
                    && rows.is_empty()
                {
                    let col = row.as_ref().map_or(0, Vec::len);
                    if aligns.len() <= col {
                        aligns.resize(col + 1, Align::Left);
                    }
                    aligns[col] = a;
                }
                self.open_cell();
            }
            ("th" | "td", true) => self.close_cell(),
            ("hr", _) => {
                self.flush();
                self.push_block(Block::Rule);
            }
            ("p" | "div" | "center" | "section" | "article" | "header" | "footer" | "figure" | "figcaption" | "dl" | "dt" | "dd" | "address" | "aside" | "nav" | "main" | "caption", _) => {
                self.flush()
            }
            ("a", false) => {
                let href = attr("href").map(|h| h.trim().to_string()).filter(|h| !h.is_empty() && !h.to_ascii_lowercase().starts_with("javascript:"));
                if !tag.empty {
                    self.links.push(href);
                }
            }
            ("a", true) => {
                self.links.pop();
            }
            ("b" | "strong", c) => bump(&mut self.bold, c),
            ("i" | "em" | "cite" | "var" | "dfn", c) => bump(&mut self.italic, c),
            ("s" | "del" | "strike", c) => bump(&mut self.strike, c),
            ("sub" | "sup" | "small", c) => bump(&mut self.small, c),
            ("code" | "tt" | "samp", c) => bump(&mut self.code, c),
            ("kbd", false) => self.kbd = Some(String::new()),
            ("kbd", true) => {
                if let Some(k) = self.kbd.take() {
                    let k = k.trim().to_string();
                    if !k.is_empty() {
                        self.inl.push(Inline::Kbd(k));
                    }
                }
            }
            ("picture", c) => bump(&mut self.picture, c),
            ("img", false) => {
                let num = |a: &str| attr(a).and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok());
                self.image(tag.alt.clone().unwrap_or_default(), attr("src").unwrap_or_default(), num("width"), num("height"));
            }
            ("input", false) => {
                if attr("type").is_some_and(|t| t.eq_ignore_ascii_case("checkbox"))
                    && let Some(Frame::Item { task, .. }) = self.frames.last_mut()
                    && task.is_none()
                {
                    *task = Some(attr("checked").is_some());
                }
            }
            _ => {}
        }
    }

    fn end_summary(&mut self) {
        if !self.summary {
            return;
        }
        self.summary = false;
        let mut inl = std::mem::take(&mut self.inl);
        trim(&mut inl);
        if let Some(Frame::Details { summary, .. }) = self.frames.last_mut() {
            *summary = Some(inl);
        }
    }

    fn finish(mut self) -> Vec<Block> {
        self.end_code();
        self.end_summary();
        self.close_cell();
        self.flush();
        while self.frames.len() > 1 {
            self.close_top();
            self.flush();
        }
        match self.frames.pop() {
            Some(Frame::Root(bs)) => bs,
            _ => Vec::new(),
        }
    }
}

fn bump(n: &mut u32, close: bool) {
    if close {
        *n = n.saturating_sub(1);
    } else {
        *n += 1;
    }
}

/// Runs of spaces and newlines as one space, as a browser shows HTML.
fn collapse(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut space = false;
    for c in t.chars() {
        if c.is_whitespace() && c != '\u{a0}' {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

/// Add text to `inl`, joined to the run before when alike.
fn push_text(inl: &mut Vec<Inline>, t: &str, style: Style, link: Option<String>) {
    if t.is_empty() {
        return;
    }
    if let Some(Inline::Text { text, style: s, link: l }) = inl.last_mut()
        && *s == style
        && *l == link
    {
        // A space after a space is one, as HTML shows it.
        if text.ends_with(' ') && t.starts_with(' ') {
            text.push_str(&t[1..]);
        } else {
            text.push_str(t);
        }
        return;
    }
    inl.push(Inline::Text { text: t.to_string(), style, link });
}

/// Spaces off both ends, line breaks at the ends and empty runs out.
fn trim(inl: &mut Vec<Inline>) {
    while matches!(inl.first(), Some(Inline::Break)) {
        inl.remove(0);
    }
    while matches!(inl.last(), Some(Inline::Break)) {
        inl.pop();
    }
    if let Some(Inline::Text { text, .. }) = inl.first_mut() {
        *text = text.trim_start().to_string();
    }
    if let Some(Inline::Text { text, .. }) = inl.last_mut() {
        *text = text.trim_end().to_string();
    }
    inl.retain(|i| !matches!(i, Inline::Text { text, .. } if text.is_empty()));
    if inl.iter().all(|i| matches!(i, Inline::Break) || matches!(i, Inline::Text { text, .. } if text.trim().is_empty())) {
        inl.clear();
    }
}

/// A badge's text: its alt text without a trailing " severity".
pub fn pill_text(alt: &str) -> String {
    let t = alt.trim();
    let lower = t.to_ascii_lowercase();
    match lower.strip_suffix(" severity") {
        Some(_) => t[..t.len() - " severity".len()].trim_end().to_string(),
        None => t.to_string(),
    }
}

/// A badge's tone, by what its alt text means.
pub fn pill_tone(alt: &str) -> Tone {
    let a = alt.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| a.contains(w));
    if has(&["critical", "high", "error", "fail"]) {
        Tone::Danger
    } else if has(&["medium", "warn"]) {
        Tone::Amber
    } else if has(&["success", "pass", "resolved"]) {
        Tone::Mint
    } else if has(&["low", "info", "note"]) {
        Tone::Blue
    } else {
        Tone::Dim
    }
}

/// `t` in pieces, each with the link GitHub makes of it: "@login" for a
/// mention, "#123" for a reference, a URL for a bare one.
fn autolinks(t: &str) -> Vec<(&str, Option<String>)> {
    let mut out = Vec::new();
    let mut from = 0;
    let b = t.as_bytes();
    let mut i = 0;
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    while i < b.len() {
        let before = if i == 0 { None } else { Some(b[i - 1]) };
        let boundary = before.is_none_or(|c| !word(c) && c != b'/' && c != b'&' && c != b'@' && c != b'#' && c != b'.');
        let found = if !boundary {
            None
        } else if b[i] == b'@' {
            let n = b[i + 1..].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'-').count();
            let mut end = i + 1 + n;
            // A team: "@org/team".
            if n > 0 && b.get(end) == Some(&b'/') {
                let m = b[end + 1..].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'-' || **c == b'_').count();
                if m > 0 {
                    end += 1 + m;
                }
            }
            let ok = n > 0 && b.get(end).is_none_or(|c| !word(*c) && *c != b'@');
            ok.then(|| (end, t[i..end].to_string()))
        } else if b[i] == b'#' {
            let n = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            let end = i + 1 + n;
            (n > 0 && b.get(end).is_none_or(|c| !word(*c))).then(|| (end, t[i..end].to_string()))
        } else if t[i..].starts_with("https://") || t[i..].starts_with("http://") {
            let mut end = i + t[i..].find(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"').unwrap_or(t.len() - i);
            while end > i && t[..end].ends_with(['.', ',', ';', ':', '!', '?', ')', '\'', '*', '_']) {
                // A ")" that closes one in the URL stays.
                if t[..end].ends_with(')') && t[i..end].matches('(').count() >= t[i..end].matches(')').count() {
                    break;
                }
                end -= 1;
            }
            (end > i + 8).then(|| (end, t[i..end].to_string()))
        } else {
            None
        };
        match found {
            Some((end, link)) => {
                if from < i {
                    out.push((&t[from..i], None));
                }
                out.push((&t[i..end], Some(link)));
                from = end;
                i = end;
            }
            None => i += t[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    if from < t.len() {
        out.push((&t[from..], None));
    }
    out
}

/// GitHub's emoji shortcodes bots write most, as the emoji.
fn shortcodes(t: &str) -> std::borrow::Cow<'_, str> {
    const CODES: &[(&str, &str)] = &[
        (":white_check_mark:", "✅"),
        (":heavy_check_mark:", "✔️"),
        (":x:", "❌"),
        (":warning:", "⚠️"),
        (":umbrella:", "☂️"),
        (":rocket:", "🚀"),
        (":tada:", "🎉"),
        (":bulb:", "💡"),
        (":memo:", "📝"),
        (":mag:", "🔍"),
        (":eyes:", "👀"),
        (":+1:", "👍"),
        (":thumbsup:", "👍"),
        (":-1:", "👎"),
        (":fire:", "🔥"),
        (":bug:", "🐛"),
        (":sparkles:", "✨"),
        (":lock:", "🔒"),
        (":information_source:", "ℹ️"),
        (":red_circle:", "🔴"),
        (":green_circle:", "🟢"),
        (":yellow_circle:", "🟡"),
        (":large_blue_circle:", "🔵"),
        (":no_entry:", "⛔"),
        (":hourglass:", "⌛"),
        (":package:", "📦"),
        (":chart_with_upwards_trend:", "📈"),
        (":chart_with_downwards_trend:", "📉"),
        (":robot:", "🤖"),
        (":book:", "📖"),
        (":link:", "🔗"),
        (":clipboard:", "📋"),
    ];
    if !t.contains(':') {
        return std::borrow::Cow::Borrowed(t);
    }
    let mut s = t.to_string();
    for (code, emoji) in CODES {
        if s.contains(code) {
            s = s.replace(code, emoji);
        }
    }
    std::borrow::Cow::Owned(s)
}

/// How many folds `blocks` hold, nested ones too (`flow` numbers them in
/// this order).
pub fn count_details(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .map(|b| match b {
            Block::Details { blocks, .. } => 1 + count_details(blocks),
            Block::Quote { blocks, .. } => count_details(blocks),
            Block::List { items, .. } => items.iter().map(|i| count_details(&i.blocks)).sum(),
            _ => 0,
        })
        .sum()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn t(s: &str) -> Inline {
        Inline::Text { text: s.into(), style: Style::default(), link: None }
    }

    fn bold(s: &str) -> Inline {
        Inline::Text { text: s.into(), style: Style { bold: true, ..Style::default() }, link: None }
    }

    /// The Copilot review as GitHub sends it.
    pub(crate) const COPILOT: &str = "<!-- ccr-overview-v2 -->\n\n### 🟡 Changes recommended\n\nBlocking issues remain in the escaping.\n\n<details open>\n<summary><strong>8 open issues</strong></summary>\n\n- <picture><source media=\"(prefers-color-scheme: dark)\" srcset=\"https://github.githubassets.com/static/images/icons/copilot-code-review/high-v2-dark.svg\"><source media=\"(prefers-color-scheme: light)\" srcset=\"https://github.githubassets.com/static/images/icons/copilot-code-review/high-v2-light.svg\"><img src=\"https://github.githubassets.com/static/images/icons/copilot-code-review/high-v2-light.png\" alt=\"High severity\" width=\"62\" height=\"18\" align=\"texttop\"></picture> [Render Markdown before sanitizing GraphQL details](https://github.com/OWNER/REPO/pull/5634#discussion_r4995304641) · New\n- <picture><img src=\"https://github.githubassets.com/x/high-v2-light.png\" alt=\"High severity\" width=\"62\" height=\"18\"></picture> [Escape table cells](https://github.com/OWNER/REPO/pull/5634#discussion_r2)\n- <picture><img src=\"https://github.githubassets.com/x/medium-v2-light.png\" alt=\"Medium severity\" width=\"62\" height=\"18\"></picture> [Sanitization can exceed text column limits](https://github.com/OWNER/REPO/pull/5634#discussion_r3)\n- <picture><img src=\"m.png\" alt=\"Medium severity\" width=\"62\" height=\"18\"></picture> [Keep links](https://github.com/OWNER/REPO/pull/5634#discussion_r4)\n- <picture><img src=\"m.png\" alt=\"Medium severity\" width=\"62\" height=\"18\"></picture> [Fold long tables](https://github.com/OWNER/REPO/pull/5634#discussion_r5)\n- <picture><img src=\"m.png\" alt=\"Medium severity\" width=\"62\" height=\"18\"></picture> [Drop scripts](https://github.com/OWNER/REPO/pull/5634#discussion_r6)\n- <picture><img src=\"m.png\" alt=\"Medium severity\" width=\"62\" height=\"18\"></picture> [Decode entities](https://github.com/OWNER/REPO/pull/5634#discussion_r7)\n- <picture><img src=\"m.png\" alt=\"Medium severity\" width=\"62\" height=\"18\"></picture> [Count folds](https://github.com/OWNER/REPO/pull/5634#discussion_r8) · New\n</details>\n\n<details>\n<summary><strong>2 resolved since last review</strong></summary>\n\n- <picture><img src=\"l.png\" alt=\"Low severity\" width=\"62\" height=\"18\"></picture> [Old one](https://github.com/OWNER/REPO/pull/5634#discussion_r9)\n- <picture><img src=\"l.png\" alt=\"Low severity\" width=\"62\" height=\"18\"></picture> [Older one](https://github.com/OWNER/REPO/pull/5634#discussion_r10)\n</details>\n\n<sub>Review effort: Lite</sub>\n";

    #[test]
    fn the_copilot_review_reads_as_on_github() {
        let bs = parse(COPILOT);
        assert_eq!(bs.len(), 5, "{bs:#?}");
        assert_eq!(bs[0], Block::Heading(3, vec![t("🟡 Changes recommended")]));
        assert_eq!(bs[1], Block::Para(vec![t("Blocking issues remain in the escaping.")]));
        let Block::Details { summary, open: true, blocks } = &bs[2] else { panic!("{:?}", bs[2]) };
        assert_eq!(summary, &[bold("8 open issues")]);
        let [Block::List { start: None, items }] = &blocks[..] else { panic!("{blocks:?}") };
        assert_eq!(items.len(), 8);
        let pills: Vec<(String, Tone)> = items
            .iter()
            .map(|i| match &i.blocks[..] {
                [Block::Para(inl)] => match &inl[0] {
                    Inline::Pill { text, tone, .. } => (text.clone(), *tone),
                    other => panic!("{other:?}"),
                },
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(pills[0], ("High".to_string(), Tone::Danger));
        assert_eq!(pills[1], ("High".to_string(), Tone::Danger));
        assert!(pills[2..].iter().all(|p| *p == ("Medium".to_string(), Tone::Amber)), "{pills:?}");
        let [Block::Para(first)] = &items[0].blocks[..] else { unreachable!() };
        assert_eq!(first[2].link(), Some("https://github.com/OWNER/REPO/pull/5634#discussion_r4995304641"));
        assert_eq!(first[2].text(), "Render Markdown before sanitizing GraphQL details");
        assert_eq!(first.last().map(Inline::text), Some(" · New"));
        let Block::Details { summary, open: false, blocks } = &bs[3] else { panic!("{:?}", bs[3]) };
        assert_eq!(plain(summary), "2 resolved since last review");
        assert!(matches!(&blocks[..], [Block::List { items, .. }] if items.len() == 2));
        assert_eq!(bs[4], Block::Para(vec![Inline::Text { text: "Review effort: Lite".into(), style: Style { small: true, ..Style::default() }, link: None }]));
    }

    /// Spaces where inline elements meet are kept (inside a `<picture>`
    /// and across a line break too) and none is made up.
    #[test]
    fn spaces_between_inline_elements_are_kept() {
        let shape = |inl: &[Inline]| -> String {
            inl.iter()
                .map(|i| match i {
                    Inline::Pill { .. } => "[P]".to_string(),
                    Inline::Code { .. } => "[C]".to_string(),
                    Inline::Kbd(_) => "[K]".to_string(),
                    Inline::Image { .. } => "[I]".to_string(),
                    Inline::Break => "\n".to_string(),
                    Inline::Text { text, .. } => text.clone(),
                })
                .collect()
        };
        let md = "x <picture>  <source srcset=\"d.svg\">  <img src=\"h.png\" alt=\"High severity\">\n</picture> [l](https://e.com) <code>c</code> <kbd>K</kbd> ![shot](s.png) y";
        let [Block::Para(inl)] = &parse(md)[..] else { panic!("{:?}", parse(md)) };
        let s = shape(inl);
        let squeezed = s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        assert_eq!(squeezed, "x [P] l [C] [K] [I] y", "{s:?}");
        for (a, b) in ["x", "[P]", "l", "[C]", "[K]", "[I]"].iter().zip(["[P]", "l", "[C]", "[K]", "[I]", "y"]) {
            let at = s.find(a).unwrap() + a.len();
            let next = s[at..].find(b).unwrap();
            assert!(next > 0 && s[at..at + next].trim().is_empty(), "a space between {a} and {b}: {s:?}");
        }
        // Written without a space, none is made up.
        let [Block::Para(tight)] = &parse("<picture><img src=\"h.png\" alt=\"High severity\"></picture>[l](https://e.com)")[..] else { panic!() };
        assert_eq!(shape(tight), "[P]l");
        // A list item starts with its element, no space before it.
        let [Block::List { items, .. }] = &parse("-   <picture><img src=\"h.png\" alt=\"High severity\"></picture> [l](https://e.com)")[..] else { panic!() };
        let [Block::Para(first)] = &items[0].blocks[..] else { panic!() };
        assert!(matches!(first[0], Inline::Pill { .. }), "{first:?}");
    }

    #[test]
    fn inline_styles_links_and_references() {
        let bs = parse("A **b** _i_ ~~s~~ `c` [l](https://x.y/z) @kenji-mori fixes #12, see https://github.com/a/b/pull/3. <kbd>⌘K</kbd> a@b.c x#4");
        let [Block::Para(inl)] = &bs[..] else { panic!("{bs:?}") };
        let has = |want: &Inline| inl.contains(want);
        assert!(has(&bold("b")));
        assert!(has(&Inline::Text { text: "i".into(), style: Style { italic: true, ..Style::default() }, link: None }));
        assert!(has(&Inline::Text { text: "s".into(), style: Style { strike: true, ..Style::default() }, link: None }));
        assert!(has(&Inline::Code { text: "c".into(), link: None }));
        assert!(has(&Inline::Text { text: "l".into(), style: Style::default(), link: Some("https://x.y/z".into()) }));
        assert!(has(&Inline::Text { text: "@kenji-mori".into(), style: Style::default(), link: Some("@kenji-mori".into()) }));
        assert!(has(&Inline::Text { text: "#12".into(), style: Style::default(), link: Some("#12".into()) }));
        assert!(has(&Inline::Text { text: "https://github.com/a/b/pull/3".into(), style: Style::default(), link: Some("https://github.com/a/b/pull/3".into()) }));
        assert!(has(&Inline::Kbd("⌘K".into())));
        // An email and "x#4" are not mentions or references.
        assert_eq!(inl.iter().filter(|i| i.link().is_some()).count(), 4, "{inl:?}");
    }

    #[test]
    fn headings_lists_tasks_quotes_alerts_code_and_rules() {
        let md = "# One\n## Two\n###### Six\n\n1. a\n2. b\n   - nested\n\n- [x] done\n- [ ] todo\n\n> quoted\n\n> [!WARNING]\n> Careful.\n\n```rust\nfn a() {}\n```\n\n```suggestion\nlet x = 1;\n```\n\n---\n";
        let bs = parse(md);
        assert!(matches!(&bs[0], Block::Heading(1, _)));
        assert!(matches!(&bs[1], Block::Heading(2, _)));
        assert!(matches!(&bs[2], Block::Heading(6, _)));
        let Block::List { start: Some(1), items } = &bs[3] else { panic!("{:?}", bs[3]) };
        assert!(matches!(&items[1].blocks[1], Block::List { start: None, .. }));
        let Block::List { items, .. } = &bs[4] else { panic!() };
        assert_eq!(items.iter().map(|i| i.task).collect::<Vec<_>>(), [Some(true), Some(false)]);
        assert!(matches!(&bs[5], Block::Quote { alert: None, .. }));
        assert!(matches!(&bs[6], Block::Quote { alert: Some(Alert::Warning), blocks } if blocks.len() == 1));
        assert_eq!(bs[7], Block::Code { lang: "rust".into(), text: "fn a() {}".into() });
        assert_eq!(bs[8], Block::Code { lang: "suggestion".into(), text: "let x = 1;".into() });
        assert_eq!(bs[9], Block::Rule);
    }

    #[test]
    fn tables_from_markdown_and_html() {
        let bs = parse("| A | B |\n|:--|--:|\n| **x** | `y` |\n| z |  |\n");
        let Block::Table { align, head, rows } = &bs[0] else { panic!("{bs:?}") };
        assert_eq!(align, &[Align::Left, Align::Right]);
        assert_eq!(head, &[vec![t("A")], vec![t("B")]]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][0], vec![bold("x")]);
        assert_eq!(rows[1][1], Vec::new());
        let bs = parse("<table>\n<tr><th>Name</th><th align=\"center\">Status</th></tr>\n<tr><td><b>docs</b></td><td>✅ Ready (<a href=\"https://x.y\">Inspect</a>)</td></tr>\n</table>");
        let Block::Table { align, head, rows } = &bs[0] else { panic!("{bs:?}") };
        assert_eq!(align, &[Align::Left, Align::Center]);
        assert_eq!(plain(&head[1]), "Status");
        assert_eq!(plain(&rows[0][1]), "✅ Ready (Inspect)");
        assert!(rows[0][1].iter().any(|i| i.link() == Some("https://x.y")));
    }

    #[test]
    fn html_folds_nest_and_hidden_content_goes() {
        let md = "<details><summary>Outer</summary>\n\ntext\n\n<details>\n<summary>Inner</summary>\n\n- a\n\n</details>\n\n</details>\n\n<script>alert(1)</script><style>p{}</style><iframe src=x>frame</iframe>kept <custom-tag>text</custom-tag> &amp; &lt;b&gt;";
        let bs = parse(md);
        let Block::Details { summary, open: false, blocks } = &bs[0] else { panic!("{bs:?}") };
        assert_eq!(plain(summary), "Outer");
        assert_eq!(blocks[0], Block::Para(vec![t("text")]));
        assert!(matches!(&blocks[1], Block::Details { summary, blocks, .. } if plain(summary) == "Inner" && matches!(&blocks[..], [Block::List { .. }])));
        assert_eq!(count_details(&bs), 2);
        let Block::Para(rest) = &bs[1] else { panic!("{bs:?}") };
        assert_eq!(plain(rest), "kept text & <b>");
        // Only markup: nothing.
        assert!(parse("<!-- a -->\n<img src=\"x.png\" alt=\"\">\n<!-- unterminated").is_empty());
    }

    #[test]
    fn images_are_pills_chips_or_nothing() {
        let bs = parse("<img src=\"https://x.y/shot.png\" alt=\"Screenshot\"> ![build](https://img.shields.io/badge/build-passing-green) <img src=\"https://x.y/l.svg\" alt=\"\"> ![](x.png) [![Docs](https://x.y/big.png)](https://docs.x.y)");
        let [Block::Para(inl)] = &bs[..] else { panic!("{bs:?}") };
        let kinds: Vec<&Inline> = inl.iter().filter(|i| !matches!(i, Inline::Text { .. })).collect();
        assert_eq!(kinds, [
            &Inline::Image { alt: "Screenshot".into(), link: "https://x.y/shot.png".into() },
            &Inline::Pill { text: "build".into(), tone: Tone::Dim, link: None },
            &Inline::Image { alt: "Docs".into(), link: "https://docs.x.y".into() },
        ]);
        assert_eq!(pill_tone("Critical"), Tone::Danger);
        assert_eq!(pill_tone("build passing"), Tone::Mint);
        assert_eq!(pill_tone("Low severity"), Tone::Blue);
        assert_eq!(pill_text("Medium Severity"), "Medium");
    }

    /// Bots' bodies from the fixture: CodeRabbit's alert with a fold in
    /// it, Codecov's fold of a diff, Codex's table and nested fold.
    #[test]
    fn bots_bodies_keep_their_shape() {
        let md = "> [!IMPORTANT]\n> Reviews are off.\n> \n> <details>\n> <summary><strong><picture><img src=\"cog.svg\" alt=\"\"></picture> Run configuration</strong></summary>\n> <dl>\n> <dd>\n> <br>\n> \n> - **Mode**: Auto\n> \n> </dd>\n> </dl>\n> </details>";
        let bs = parse(md);
        let [Block::Quote { alert: Some(Alert::Important), blocks }] = &bs[..] else { panic!("{bs:#?}") };
        assert_eq!(blocks[0], Block::Para(vec![t("Reviews are off.")]));
        let Block::Details { summary, blocks: inner, .. } = &blocks[1] else { panic!("{blocks:#?}") };
        assert_eq!(plain(summary), "Run configuration");
        assert!(matches!(&inner[..], [Block::List { items, .. }] if items.len() == 1), "{inner:#?}");
        let md = ":white_check_mark: All good.\n\n<details><summary>Additional details</summary>\n\n\n\n```diff\n@@ Coverage @@\n+ a\n```\n</details>";
        let bs = parse(md);
        assert_eq!(plain(match &bs[0] { Block::Para(i) => i, _ => panic!() }), "✅ All good.");
        assert!(matches!(&bs[1], Block::Details { blocks, .. } if matches!(&blocks[..], [Block::Code { lang, .. }] if lang == "diff")), "{bs:#?}");
    }
}
