use super::*;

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
