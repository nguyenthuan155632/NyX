use super::*;

/// A URL as the chrome names it: without `https://` and a last `/`.
pub(super) fn short(url: &str) -> &str {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    rest.strip_suffix('/').unwrap_or(rest)
}

/// What the person typed in the address row as a URL to load: an address as
/// it is, a bare host with `https://`, `localhost:3000` with `http://`,
/// anything else as a web search, with `search` before the words.
pub fn address(text: &str, search: &str) -> String {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    if ["http://", "https://", "file://"].iter().any(|s| lower.starts_with(s)) || lower == "about:blank" {
        return text.to_string();
    }
    let place = text.split(['/', '?', '#']).next().unwrap_or_default();
    if !text.contains(char::is_whitespace)
        && !place.contains('@')
        && let Some((host, _)) = authority(&format!("http://{text}"))
    {
        if LOOPBACK.contains(&host.as_str()) {
            return format!("http://{text}");
        }
        if site_name(&host) {
            return format!("https://{text}");
        }
    }
    let mut url = search.to_string();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            url.push(char::from(b));
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// Whether `host` reads as a site's name (`docs.rs`) or an IPv4 address, not
/// as words with a full stop or a number (`3.14`).
fn site_name(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    let label = |l: &&str| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    let numeric = |l: &&str| l.bytes().all(|b| b.is_ascii_digit());
    labels.len() > 1 && labels.iter().all(label) && (!labels.last().is_some_and(numeric) || host.parse::<std::net::Ipv4Addr>().is_ok())
}

/// The host of an http or https URL, lower case, and its port. `None` also
/// when the host could be read in more than one way.
pub fn authority(url: &str) -> Option<(String, Option<u16>)> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let whole = &rest[..end];
    if whole.contains(|c: char| c == '\\' || c.is_whitespace() || c.is_control()) {
        return None;
    }
    let place = whole.rsplit_once('@').map_or(whole, |(_, place)| place);
    let (host, port) = if place.starts_with('[') {
        let (host, after) = place.split_at(place.find(']')? + 1);
        (host, if after.is_empty() { "" } else { after.strip_prefix(':')? })
    } else {
        place.split_once(':').unwrap_or((place, ""))
    };
    if host.is_empty() || host.contains('%') {
        return None;
    }
    let port = if port.is_empty() { None } else { Some(port.parse().ok()?) };
    Some((host.to_lowercase(), port))
}

/// Whether a link leads to an app of the person's that writes mail or calls.
pub(super) fn for_another_app(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| ["mailto", "tel"].iter().any(|s| scheme.eq_ignore_ascii_case(s)))
}

/// Whether `url` leads to something a page made itself.
pub(super) fn is_blob(url: &str) -> bool {
    url.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("blob:"))
}

/// The host of the page that made what is at `url`.
pub(super) fn made_by(url: &str) -> Option<String> {
    host(&maker(url)?)
}

/// The address of the site whose page made what is at `url`.
pub fn maker(url: &str) -> Option<String> {
    let page = url.get(5..).filter(|_| is_blob(url))?;
    let (scheme, rest) = page.split_once("://")?;
    host(page).map(|_| format!("{scheme}://{}/", rest.split(['/', '?', '#']).next().unwrap_or_default()))
}

/// The host of a URL, lower case, without `www.`.
pub fn host(url: &str) -> Option<String> {
    let (host, _) = authority(url)?;
    let host = host.strip_suffix('.').unwrap_or(&host).to_string();
    match host.strip_prefix("www.") {
        Some(rest) if rest.contains('.') => Some(rest.to_string()),
        _ => Some(host),
    }
}

/// Which key presses NyX takes from a focused page (see
/// `browser::set_key_filter`): its own shortcuts with ⌘. Copying, pasting,
/// undoing and moving in a text stay the page's, with all else NyX has no
/// use for there, and so do ⌘↩ and ⌘⌫: they answer a prompt, and whether
/// one is open is not known here. ⇧⌘↩ is NyX's either way: with no prompt
/// it makes the pane bigger.
pub fn takes_key(chars: &str, cmd: bool, shift: bool, option: bool, ctrl: bool) -> bool {
    if !cmd {
        return false;
    }
    let key = chars.to_lowercase();
    // The arrows, as AppKit names them: ⌥⌘ moves the focus between panes.
    if matches!(key.as_str(), "\u{f700}" | "\u{f701}" | "\u{f702}" | "\u{f703}") {
        return option;
    }
    match (key.as_str(), shift, option, ctrl) {
        // Take over, hand back, go to the prompt.
        ("." | ">", _, _, false) => true,
        // Edit the address, back and forward.
        ("l" | "[" | "]", false, false, false) => true,
        // Open in the system's browser.
        ("o", false, true, false) => true,
        ("\r" | "\u{3}", true, false, false) => true,
        (_, shift, true, ctrl) => !shift && !ctrl && actions::option_shortcut(&key).is_some(),
        _ => actions::shortcut(&key, shift, ctrl).is_some_and(webpanes::acts_on_page),
    }
}
