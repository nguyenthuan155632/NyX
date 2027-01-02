//! The path in a `file://` URL. Codex names some files as paths and, since a later
//! version, as URLs.

use std::borrow::Cow;

/// The path that `name` stands for: of a `file://` URL of this computer the path in it,
/// percent-decoded, and else `name` as it is.
pub(super) fn path_of(name: &str) -> Cow<'_, str> {
    decoded(name).map_or(Cow::Borrowed(name), Cow::Owned)
}

fn decoded(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let hex = |byte: Option<&u8>| byte.and_then(|&byte| char::from(byte).to_digit(16));
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match (bytes[at], hex(bytes.get(at + 1)), hex(bytes.get(at + 2))) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::path_of;

    #[test]
    fn a_url_of_a_file_is_its_path() {
        for (name, path) in [
            ("/a/b.png", "/a/b.png"),
            ("/a/100%25.png", "/a/100%25.png"),
            ("file:///a/b.png", "/a/b.png"),
            ("file://localhost/a/b.png", "/a/b.png"),
            ("file:///a/my%20shot%23.png", "/a/my shot#.png"),
            ("file:///tmp/%E1%BA%A3nh.jpg", "/tmp/ảnh.jpg"),
            ("file:///a/b%2", "/a/b%2"),
            ("file:///a/%zz%", "/a/%zz%"),
            // None of this computer, or none that can be told.
            ("file://other/a/b.png", "file://other/a/b.png"),
            ("file:///a/%ff.png", "file:///a/%ff.png"),
            ("https://example.com/a.png", "https://example.com/a.png"),
        ] {
            assert_eq!(path_of(name), path, "{name}");
        }
    }
}
