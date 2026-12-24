//! Where a page may go, and what its addresses are taken for.

use super::*;

/// What to do with a navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Allow,
    Cancel,
    /// Cancelled by the guard, and reported.
    Block,
    /// Not shown but kept as a file.
    Download,
}

/// Whether a click with these `flags` and this `button` (see `MIDDLE`) asks
/// for a new tab: `Some(true)` for one in front.
pub(super) fn in_new_tab(flags: usize, button: isize) -> Option<bool> {
    (flags & COMMAND != 0 || button == MIDDLE).then_some(flags & SHIFT != 0)
}

/// Whether a Content-Disposition header says to keep a file, not to show it.
pub(super) fn is_attachment(header: &str) -> bool {
    header.split(';').next().unwrap_or_default().trim().eq_ignore_ascii_case("attachment")
}

/// Where a download of `url` comes from; a page makes `blob:` ones itself.
pub(in crate::webview) fn download_host(url: &str) -> String {
    host_of(url.strip_prefix("blob:").unwrap_or(url)).unwrap_or_default()
}

/// Whether two hosts are one site's: the same, or one is a part of the other,
/// as `files.a.test` is of `a.test`.
pub(in crate::webview) fn same_site(a: &str, b: &str) -> bool {
    let part = |of: &str, all: &str| of.strip_suffix(all).is_some_and(|rest| rest.ends_with('.'));
    !a.is_empty() && !b.is_empty() && (a == b || part(a, b) || part(b, a))
}

/// The first `most` bytes of `text`, or fewer: no character is cut.
pub(super) fn cut(mut text: String, most: usize) -> String {
    text.truncate(text.floor_char_boundary(most));
    text
}

/// Where a navigation goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Goes {
    /// The page itself.
    Page,
    /// A frame in it.
    Frame,
    /// A window to be made: WebKit asks for it next (see `new_window`).
    Window,
}

/// Whether a navigation to `url` goes ahead. `ours`: it is the load NyX
/// asked for. `host`: where it may go under any guard (see `home`).
/// `hosts`: the guard, if any.
pub(super) fn decide(url: &str, goes: Goes, ours: bool, host: Option<&str>, hosts: Option<&[String]>) -> Verdict {
    if !is_web(url) {
        return Verdict::Cancel;
    }
    let to = match url_scheme(url).as_str() {
        "http" | "https" => host_of(url),
        // Pages made in place (`about:blank`, `blob:`): no site to go to.
        _ => return Verdict::Allow,
    };
    let Some(hosts) = hosts.filter(|_| goes == Goes::Page && !ours) else {
        return Verdict::Allow;
    };
    let Some(to) = to else {
        return Verdict::Block;
    };
    if host == Some(to.as_str()) || hosts.iter().any(|h| plain_host(h) == to) { Verdict::Allow } else { Verdict::Block }
}

/// The host a navigation may always go to: the page's own, or for a
/// server's redirect the one the navigation `started` for. A redirect is
/// not let back to the page's host for being there: the page may be one
/// the guard would not open.
pub(super) fn home<'a>(redirect: bool, page: Option<&'a str>, started: Option<&'a str>) -> Option<&'a str> {
    if redirect { started } else { page }
}

/// Whether a navigation sends a form it may not. `kind`: its
/// `WKNavigationType`. `guarded`: an agent drives. `form`: where the form
/// goes that the person allowed.
pub(super) fn sends_unasked(url: &str, kind: isize, guarded: bool, form: Option<&str>) -> bool {
    // What a form that gets its page sends is in the address.
    let place = |u: &str| u.split(['?', '#']).next().unwrap_or_default().to_string();
    // A page may ask that what it sends goes over https instead.
    let safer = |form: &str| form.strip_prefix("http://").map(|rest| format!("https://{rest}"));
    let fits = |form: &str| place(form) == place(url) || safer(form).is_some_and(|form| place(&form) == place(url));
    guarded && kind == FORM_SUBMITTED && !form.is_some_and(fits)
}

/// Whether a navigation of the page itself would send a form again.
pub(super) fn sends_again(kind: isize, method: &str) -> bool {
    kind == FORM_RESUBMITTED || (kind == RELOAD && method.eq_ignore_ascii_case("POST"))
}

/// What is told of a load that would send a form again: the page stays as it
/// is, unless its process is `dead` and nothing of it is left to see.
pub(super) fn not_again(pane: u64, url: &str, dead: bool) -> Event {
    let why = "Loading it again would send the form again".to_string();
    if dead { Event::Failed { pane, url: url.to_string(), failure: Failure::Other(why) } } else { Event::Kept { pane, why } }
}

/// What is told of a window that has no address: a script may fill it.
pub(in crate::webview) const EMPTY_WINDOW: &str = "the page opened an empty window, which NyX does not show";

/// What comes of a window a page wants for `url`. It opens as a load of its
/// own, which cannot take along what a form sends in another way than in the
/// address.
pub(in crate::webview) fn window_wanted(pane: u64, url: String, method: &str, front: bool) -> Event {
    if method.is_empty() || method.eq_ignore_ascii_case("GET") {
        Event::NewTab { pane, url, front, asked: false }
    } else {
        Event::Unsent { pane, why: "NyX cannot send a form to a new window, so it was not sent".into() }
    }
}

/// Whether `url` is a part of the page at `page`: going there loads nothing,
/// and WebKit tells of no end. The address of that very part loads it again,
/// but leads to no other site either.
pub(super) fn is_part_of(url: &str, page: &str) -> bool {
    url.contains('#') && whole(url) == whole(page)
}

/// Whether a navigation of the page at `page` to `url` is one `Forms` is to
/// know of. Going to a part of the page is not: it ends no form on its way.
/// A reload is, also at the address of a part. Going back to one is left out:
/// WebKit may load nothing for it, and a form on its way must stay known.
pub(super) fn goes_on(url: &str, page: &str, kind: isize) -> bool {
    matches!(kind, FORM_SUBMITTED | RELOAD) || !is_part_of(url, page)
}

/// `url` without the part of the page it names.
pub(super) fn whole(url: &str) -> &str {
    url.split('#').next().unwrap_or_default()
}

/// Whether `to` is on the site of `page`, at the same port and no less
/// protected: a form may not leave https.
pub(super) fn same_origin(to: &str, page: &str) -> bool {
    let port = |url: &str| {
        let authority = url.split_once("://")?.1.split(['/', '?', '#']).next()?;
        let (_, port) = authority.rsplit_once(':')?;
        port.parse::<u16>().ok()
    };
    let host = host_of(to);
    let safe = url_scheme(to) == "https" || url_scheme(page) != "https";
    host.is_some() && host == host_of(page) && port(to) == port(page) && safe
}

/// Why a navigation to `url` is refused, by its scheme.
pub(in crate::webview) fn not_opened(url: &str) -> String {
    match url_scheme(url).as_str() {
        "" => "NyX does not open this address".into(),
        "file" => "NyX does not open files as web pages".into(),
        scheme => format!("NyX does not open {scheme}: links"),
    }
}

/// Whether WebKit put an empty page (`url`) where an address was to load.
pub(super) fn is_lost(url: &str, started: Option<&Started>) -> bool {
    started.is_some() && matches!(url, "" | "about:blank")
}

/// The address to show. `url`: the view's own, which during a load is where
/// it goes. `ours`: NyX asked for that load. `item`: the history's entry,
/// `at`: the page's address when it got here. A page that starts a load does
/// not get to name the site before it is there.
pub(super) fn shown_url(url: String, ours: bool, loading: bool, item: Option<String>, at: &str) -> String {
    if ours || !loading {
        return url;
    }
    // Going back moves the history first; the page is still the old one.
    match item {
        Some(item) if at.is_empty() || host_of(&item) == host_of(at) => item,
        _ if !at.is_empty() => at.to_string(),
        _ => url,
    }
}

/// `url` as WebKit writes it, its host in ASCII (`xn--…`), so that what the
/// person is asked, what is kept and what the guard compares are the same.
/// `None` for what is no address, or has a host that stays unclear.
pub fn plain_url(url: &str) -> Option<String> {
    // SAFETY: Foundation's messages; `URLWithString:` answers nil for what
    // is not a URL.
    let text = unsafe {
        let address: Option<Retained<AnyObject>> = msg_send_id![class!(NSURL), URLWithString: &*nsstring(url)];
        url_parts(Retained::as_ptr(&address?).cast_mut())?.0
    };
    match url_scheme(&text).as_str() {
        "http" | "https" => {}
        "" => return None,
        _ => return Some(text),
    }
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':');
    host_of(&text).is_some_and(|h| h.chars().all(plain)).then_some(text)
}

pub(in crate::webview) fn url_scheme(url: &str) -> String {
    url.split_once(':').map(|(s, _)| s.to_ascii_lowercase()).unwrap_or_default()
}

/// Whether the browser goes to `url` at all: not to mail, files or other
/// apps.
pub(super) fn is_web(url: &str) -> bool {
    matches!(url_scheme(url).as_str(), "http" | "https" | "about" | "blob" | "data")
}

/// The host of an http or https URL as WebKit writes it, in the form hosts
/// are compared in (see `plain_host`).
pub(in crate::webview) fn host_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    let address = authority.rsplit('@').next()?;
    let host = match address.find(']') {
        // An IPv6 address, whose colons are not a port's.
        Some(end) if address.starts_with('[') => &address[..=end],
        _ => address.split(':').next()?,
    };
    let host = plain_host(host);
    (!host.is_empty()).then_some(host)
}

/// A host as it is compared: lower case, without `www.`, the brackets of an
/// IPv6 address or a final dot.
pub(super) fn plain_host(host: &str) -> String {
    let host = host.trim().to_ascii_lowercase();
    let host = host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.');
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

/// What an error WebKit reports means; `None` when nothing went wrong: the
/// load was stopped or replaced, or NyX refused it and said so already.
pub(super) fn failure(domain: &str, code: isize, text: &str) -> Option<Failure> {
    match (domain, code) {
        ("NSURLErrorDomain", -999) => None,
        // Cancelled by the policy, or handed to a media player.
        ("WebKitErrorDomain", 102 | 204) => None,
        // No such name, or the lookup failed.
        ("NSURLErrorDomain", -1003 | -1006) => Some(Failure::HostNotFound),
        ("NSURLErrorDomain", -1009) => Some(Failure::Offline),
        ("NSURLErrorDomain", -1004) => Some(Failure::Refused),
        ("NSURLErrorDomain", -1204..=-1201) => Some(Failure::Certificate(text.to_string())),
        ("WebKitBlobResource", _) => Some(Failure::Other("What the page had made is gone".into())),
        _ => Some(Failure::Other(text.to_string())),
    }
}
