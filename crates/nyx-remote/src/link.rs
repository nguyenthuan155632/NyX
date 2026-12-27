//! The text of the QR code: where the Mac is, and the pairing code.

use serde::{Deserialize, Serialize};

use crate::code;

const START: &str = "nyx://pair?";

/// What a pairing link says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingLink {
    /// Names or addresses of the Mac, the likeliest first.
    pub hosts: Vec<String>,
    pub port: u16,
    /// As the Mac shows it.
    pub code: String,
    pub mac_name: String,
}

impl PairingLink {
    /// The hosts as [`pair`](crate::pair) takes them.
    pub fn addrs(&self) -> Vec<String> {
        let port = self.port;
        self.hosts.iter().map(|host| if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }).collect()
    }
}

/// The link to pair with this Mac:
/// `nyx://pair?h=<host>,<host>&p=<port>&c=<code>&n=<name>`.
pub fn pairing_link(hosts: &[String], port: u16, code: &str, mac_name: &str) -> String {
    let hosts: Vec<String> = hosts.iter().map(|host| encode(host)).collect();
    format!("{START}h={}&p={port}&c={}&n={}", hosts.join(","), encode(code), encode(mac_name))
}

/// What `link` says, or why it is no link to pair with. Parts that this
/// version does not know are passed over.
pub fn parse_pairing_link(link: &str) -> Result<PairingLink, String> {
    let link = link.trim();
    let query = match link.split_at_checked(START.len()) {
        Some((start, query)) if start.eq_ignore_ascii_case(START) => query,
        _ => return Err("this is not a pairing code of NyX".into()),
    };
    let part = |name: &str| query.split('&').find_map(|part| part.strip_prefix(name)?.strip_prefix('='));
    let hosts = part("h").unwrap_or_default().split(',').filter(|host| !host.is_empty()).map(decode).collect::<Result<Vec<_>, _>>()?;
    if hosts.is_empty() {
        return Err("the link does not say where the Mac is".into());
    }
    let port = part("p").and_then(|port| port.parse().ok()).filter(|port| *port != 0).ok_or("the link has no port")?;
    let code = code::normalize(&decode(part("c").unwrap_or_default())?).ok_or("the link has no pairing code")?;
    let mac_name = decode(part("n").unwrap_or_default())?;
    Ok(PairingLink { hosts, port, code, mac_name })
}

/// `text` with everything as `%XX` that could mean something in a link. The
/// colons of an IPv6 address stay.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~:".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn decode(text: &str) -> Result<String, String> {
    let bad = || format!("{text:?} in the link is not written as links are");
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let mut digit = || rest.next().and_then(|b| char::from(b).to_digit(16));
        let (high, low) = (digit().ok_or_else(bad)?, digit().ok_or_else(bad)?);
        out.push((high * 16 + low) as u8);
    }
    String::from_utf8(out).map_err(|_| bad())
}
