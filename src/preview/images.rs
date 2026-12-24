use std::fmt::Write as _;
use std::path::Path;

use super::*;

// Images.

/// A file size as people read it: "512 bytes", "820 KB", "1.2 MB".
pub(super) fn format_size(bytes: u64) -> String {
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
