//! The hosts whose loads are refused in web panes: the built-in list of ad
//! and tracker hosts, and the content rules made from it. Compiling the
//! rules and giving them to a page is the web view's part. Plain functions
//! over text, so they can be tested without a window.

use serde_json::json;

/// The built-in list: a host a line, `#` starts a comment.
pub const HOSTS: &str = include_str!("../assets/adblock-hosts.txt");

/// The hosts in `text`, in its order. A line that is not a host is skipped:
/// WebKit refuses a whole list for one filter it cannot read.
pub fn hosts(text: &str) -> Vec<&str> {
    text.lines()
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .filter(|host| is_host(host))
        .collect()
}

/// Whether `host` is a lower case host name with a dot in it. No other
/// character gets through, so only dots need escaping in a filter.
fn is_host(host: &str) -> bool {
    host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty() && label.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        })
}

/// The content rules, as the JSON WebKit compiles: a rule per host, which
/// blocks what other sites load from it and its subdomains. The host's own
/// pages still open when they are visited. Lines that are not hosts are left
/// out here too, whoever made the list.
pub fn rules(hosts: &[&str]) -> String {
    let rules: Vec<serde_json::Value> = hosts
        .iter()
        .filter(|host| is_host(host))
        .map(|host| {
            json!({
                "trigger": { "url-filter": filter(host), "load-type": ["third-party"] },
                "action": { "type": "block" },
            })
        })
        .collect();
    serde_json::Value::Array(rules).to_string()
}

/// The filter for `host`: any scheme (web sockets too), any subdomain, and
/// the end of the host, so neither `notexample.com` nor `example.com.test`
/// matches `example.com`. WebKit reads only a small part of the usual
/// regular expressions: no `|`, no lookahead, no `\b`.
fn filter(host: &str) -> String {
    format!("^[a-z]+://([^/:]+\\.)?{}[/:]", host.replace('.', "\\."))
}

/// A short name for what `text` says and how rules are made of it. It goes
/// in the compiled list's identifier, so a changed list is compiled again.
/// FNV-1a: the same in every run, unlike the std hasher.
pub fn version(text: &str) -> String {
    let hash = |hash: u64, bytes: &[u8]| {
        bytes.iter().fold(hash, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3))
    };
    // The shape of a rule counts too: a new filter over the same hosts is a
    // new list.
    let shape = rules(&["example.com"]);
    format!("{:016x}", hash(hash(0xcbf2_9ce4_8422_2325, text.as_bytes()), shape.as_bytes()))
}

/// Whether `host` or one of its parents is in `hosts`. Case and the dot a
/// full name may end with are ignored.
#[cfg(test)]
pub fn blocks(hosts: &[&str], host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    let mut rest = host.as_str();
    loop {
        if hosts.contains(&rest) {
            return true;
        }
        match rest.split_once('.') {
            Some((_, parent)) => rest = parent,
            None => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Hosts ordinary sites need: none may be blocked, by name or by parent.
    const NEEDED: &[&str] = &[
        "google.com",
        "www.google.com",
        "accounts.google.com",
        "apis.google.com",
        "maps.google.com",
        "gstatic.com",
        "fonts.gstatic.com",
        "googleapis.com",
        "fonts.googleapis.com",
        "ajax.googleapis.com",
        "imasdk.googleapis.com",
        "googleusercontent.com",
        "www.googletagmanager.com",
        "cdn.privacy-mgmt.com",
        "sourcepoint.mgr.consensu.org",
        "quantcast.mgr.consensu.org",
        "recaptcha.net",
        "hcaptcha.com",
        "challenges.cloudflare.com",
        "cloudflare.com",
        "cdnjs.cloudflare.com",
        "akamai.net",
        "akamaihd.net",
        "akamaized.net",
        "edgekey.net",
        "fastly.net",
        "cdn.jsdelivr.net",
        "unpkg.com",
        "cloudfront.net",
        "amazonaws.com",
        "azureedge.net",
        "use.typekit.net",
        "code.jquery.com",
        "www.youtube.com",
        "i.ytimg.com",
        "googlevideo.com",
        "player.vimeo.com",
        "players.brightcove.net",
        "cdn.jwplayer.com",
        "js.stripe.com",
        "www.paypal.com",
        "login.microsoftonline.com",
        "appleid.apple.com",
        "connect.facebook.net",
        "www.facebook.com",
        "platform.twitter.com",
        "www.linkedin.com",
        "github.com",
        "s.yimg.com",
        "s.yimg.jp",
        "www.yahoo.co.jp",
        "yandex.ru",
        "www.baidu.com",
        "www.naver.com",
    ];

    /// What WebKit does with a filter of the shape `filter` makes, for that
    /// shape only: takes the host back out of it and matches by hand.
    fn matches(filter: &str, url: &str) -> bool {
        let host = filter
            .strip_prefix("^[a-z]+://([^/:]+\\.)?")
            .and_then(|rest| rest.strip_suffix("[/:]"))
            .expect("a filter of the known shape");
        // A dot with no `\` before it would match any character.
        assert!(!host.replace("\\.", "").contains(['.', '\\']), "{filter}");
        let host = host.replace("\\.", ".");
        let Some((scheme, rest)) = url.split_once("://") else {
            return false;
        };
        if scheme.is_empty() || !scheme.bytes().all(|b| b.is_ascii_lowercase()) {
            return false;
        }
        // The filter needs the `/` or `:` after the host.
        let Some(end) = rest.find(['/', ':']) else {
            return false;
        };
        match rest[..end].strip_suffix(host.as_str()) {
            Some("") => true,
            Some(sub) => sub.len() > 1 && sub.ends_with('.'),
            None => false,
        }
    }

    #[test]
    fn the_built_in_list_reads_whole() {
        let lines = HOSTS.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).count();
        let hosts = hosts(HOSTS);
        assert_eq!(hosts.len(), lines, "a line is not a host");
        assert!((300..=600).contains(&hosts.len()), "{}", hosts.len());
    }

    #[test]
    fn the_built_in_list_names_a_host_once() {
        let hosts = hosts(HOSTS);
        let mut seen = HashSet::new();
        for host in &hosts {
            assert!(seen.insert(*host), "{host} is listed twice");
            let (_, parent) = host.split_once('.').expect("a dot");
            assert!(!blocks(&hosts, parent), "{host} is under a listed host");
        }
    }

    #[test]
    fn the_built_in_list_leaves_what_sites_need() {
        let hosts = hosts(HOSTS);
        for host in NEEDED {
            assert!(!blocks(&hosts, host), "{host} is blocked");
        }
        assert!(blocks(&hosts, "securepubads.g.doubleclick.net"));
        assert!(blocks(&hosts, "www.google-analytics.com"));
    }

    #[test]
    fn hosts_skips_comments_blanks_and_what_is_not_a_host() {
        let text = "# ads\n\n  a.test  \r\nb.test # why\nUpper.test\nnodot\n.c.test\nd..test\ne.test.\nf.test/x\ng_h.test\n*.i.test\nj-1.test";
        assert_eq!(hosts(text), ["a.test", "b.test", "j-1.test"]);
        assert!(hosts("").is_empty());
    }

    #[test]
    fn rules_are_block_rules_for_other_sites_loads() {
        let hosts = hosts(HOSTS);
        let parsed: serde_json::Value = serde_json::from_str(&rules(&hosts)).expect("JSON");
        let list = parsed.as_array().expect("a list");
        assert_eq!(list.len(), hosts.len());
        for (rule, host) in list.iter().zip(&hosts) {
            assert_eq!(rule["action"], json!({ "type": "block" }));
            assert_eq!(rule["trigger"]["load-type"], json!(["third-party"]));
            let filter = rule["trigger"]["url-filter"].as_str().expect("a filter");
            // WebKit takes ASCII only, and no alternatives.
            assert!(filter.is_ascii() && !filter.contains('|'), "{filter}");
            assert!(matches(filter, &format!("https://{host}/x.js")), "{filter}");
        }
    }

    #[test]
    fn rules_escape_dots_and_leave_out_what_is_not_a_host() {
        let parsed: serde_json::Value =
            serde_json::from_str(&rules(&["ads.example.com", "a|b.test", "(.test", ""])).expect("JSON");
        assert_eq!(parsed.as_array().map(Vec::len), Some(1));
        assert_eq!(parsed[0]["trigger"]["url-filter"], r"^[a-z]+://([^/:]+\.)?ads\.example\.com[/:]");
        assert_eq!(rules(&[]), "[]");
    }

    #[test]
    fn a_filter_takes_subdomains_and_not_look_alikes() {
        let filter = filter("doubleclick.net");
        for url in [
            "https://doubleclick.net/",
            "http://ad.doubleclick.net/x?y=1",
            "https://a.b.doubleclick.net:8443/x",
            "wss://ws.doubleclick.net/live",
        ] {
            assert!(matches(&filter, url), "{url}");
        }
        for url in [
            "https://notdoubleclick.net/",
            "https://doubleclick.net.evil.test/",
            "https://doubleclickxnet/",
            "https://example.com/doubleclick.net/",
            "https://example.com/?u=https://doubleclick.net/",
        ] {
            assert!(!matches(&filter, url), "{url}");
        }
    }

    #[test]
    fn blocks_a_host_and_what_is_under_it() {
        let hosts = ["doubleclick.net", "ads.example.com"];
        for host in ["doubleclick.net", "g.doubleclick.net", "a.b.DoubleClick.net", "doubleclick.net.", "x.ads.example.com"] {
            assert!(blocks(&hosts, host), "{host}");
        }
        for host in ["notdoubleclick.net", "doubleclick.net.evil.test", "example.com", "net", "", "."] {
            assert!(!blocks(&hosts, host), "{host}");
        }
    }

    #[test]
    fn a_changed_list_has_another_version() {
        let version = version(HOSTS);
        assert_eq!(version.len(), 16);
        assert!(version.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(version, super::version(HOSTS));
        assert_ne!(version, super::version("a.test"));
        assert_ne!(super::version("a.test"), super::version("b.test"));
    }
}
