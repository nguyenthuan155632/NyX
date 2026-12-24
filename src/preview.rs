//! Previews: Markdown, images, HTML and CSV shown as web pages over a pane.
//!
//! This module only writes the pages. Markdown, CSV and image pages are
//! generated here; an HTML file is shown as itself. Generated pages need no
//! script and no network: they carry their own stylesheet, and a
//! Content-Security-Policy that allows only `file:` and `data:` images on
//! top of the native blocks. Every piece of user data put in a page (file
//! names, cell text, code, titles) is escaped.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicBool;

mod csv_table;
mod document;
mod encoding;
mod images;
mod markdown;
mod urls;

pub use csv_table::*;
pub use document::*;
use encoding::*;
pub use images::*;
use markdown::*;
#[cfg(test)]
pub use markdown::markdown_page;
pub use urls::*;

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
mod tests;
