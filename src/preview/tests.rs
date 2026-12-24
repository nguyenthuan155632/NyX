use super::*;
use std::path::PathBuf;

mod csv_table;
mod encoding;
mod files;
mod markdown;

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

fn page_of(path: &Path, kind: Kind) -> String {
    page(path, kind, &look(), None)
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
