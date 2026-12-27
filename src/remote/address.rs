//! What a phone is told of the address of a page.

use crate::{browsing, webflow};

/// What of `url` can be told outside of this Mac: where the site is, and the rest only
/// of one that is on this Mac or in its network. Elsewhere a path can be as good as a
/// password, such as that of a link to choose a new one. Never a query or a fragment,
/// nor a name and password. `None` for what is not of the web.
pub fn told(url: &str) -> Option<String> {
    let site = webflow::origin(url)?;
    if !browsing::authority(url).is_some_and(|(host, _)| is_near(&host)) {
        return Some(site);
    }
    let whole = url.split(['?', '#']).next()?;
    let path = whole.split_once("://")?.1.split_once('/').map_or(String::new(), |(_, path)| format!("/{path}"));
    Some(site + &path)
}

/// Whether `host`, in small letters, is this Mac or something in a private network.
fn is_near(host: &str) -> bool {
    use std::net::{Ipv4Addr, Ipv6Addr};
    let v4 = |ip: Ipv4Addr| {
        let [a, b, ..] = ip.octets();
        // The last one is of Tailscale, and of others that share an address.
        ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified() || (a == 100 && (64..128).contains(&b))
    };
    if let Some(ip) = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')) {
        let v6 = |ip: Ipv6Addr| ip.to_ipv4_mapped().map_or(ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(), v4);
        return ip.parse().is_ok_and(v6);
    }
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return host.parse().is_ok_and(v4);
    }
    let host = host.trim_end_matches('.');
    // No name with a dot is missing one in the internet, and nobody can have these.
    !host.contains('.') || [".localhost", ".local", ".internal", ".test", ".home.arpa"].iter().any(|end| host.ends_with(end))
}
