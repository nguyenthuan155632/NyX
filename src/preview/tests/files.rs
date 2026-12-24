use super::*;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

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
