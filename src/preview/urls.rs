use std::fmt::Write as _;
use std::path::{Path, PathBuf};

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
pub(super) fn image_source(dest: &str, base: &Path) -> Option<String> {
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
