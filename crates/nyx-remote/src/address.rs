//! Who may knock at all.

use std::net::IpAddr;

/// Whether `ip` is of this machine, the local network or a tailnet. Only
/// these are let in; anybody else is dropped before a byte is read.
pub(crate) fn private(ip: IpAddr) -> bool {
    // An IPv4 peer of a socket that takes both looks like ::ffff:10.0.0.7.
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unicast_link_local() || ip.is_unique_local(),
    }
}
