//! The request of `nyx pilot`: an agent points at a target it was given, or
//! no longer does. What it says is checked here, for the command as it is
//! typed and for the app as it comes: anything can write to the socket.

use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use super::{MAX_PANE_REF, Timing, parse_pane_ref};
use crate::pilot::words::{Ref, Words};

pub(super) const HEADER: &str = "nyx 1 pilot ";
/// The answer to every reference that does not count, whatever the reason: it
/// never was one, is another pane's, or has ended. Who asks is not told which.
pub const UNKNOWN: &str = "this reference is not known here, or it has ended";
pub const USAGE: &str = "usage: nyx pilot point REFERENCE \"LABEL\"\n       nyx pilot clear REFERENCE";

/// The words after `nyx pilot`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub reference: Ref,
    pub does: Does,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    Point(Words),
    Clear,
}

impl Order {
    pub fn parse(words: &[&str]) -> Result<Self, String> {
        let (verb, rest) = words.split_first().ok_or("say what to do: point or clear")?;
        if !matches!(*verb, "point" | "clear") {
            return Err(format!("there is no command {verb:?}, only point and clear"));
        }
        let (word, rest) = rest.split_first().ok_or_else(|| format!("{verb} takes the reference the request came with, which begins with p_"))?;
        let reference = Ref::parse(word).ok_or_else(|| format!("{word:?} is no reference: give it as it is in the request, where it begins with p_"))?;
        let does = match (*verb, rest) {
            ("point", [label]) => Does::Point(Words::parse(label)?),
            ("point", []) => return Err("point takes a label after the reference, in quotes".into()),
            ("point", _) => return Err("the label is one argument: put it in quotes".into()),
            (_, []) => Does::Clear,
            _ => return Err("clear takes nothing after the reference".into()),
        };
        Ok(Self { reference, does })
    }

    fn words(&self) -> Vec<&str> {
        match &self.does {
            Does::Point(words) => vec!["point", self.reference.as_str(), words.text()],
            Does::Clear => vec!["clear", self.reference.as_str()],
        }
    }
}

/// An order, and where it comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The app and the pane it is for, as `NYX_PANE` of the sender says. That
    /// only finds the way: anybody can say it.
    pub pid: u32,
    pub pane: u64,
    pub order: Order,
    pub timing: Timing,
    /// The process that sent it, as the system says.
    pub from: Option<i32>,
}

impl Ask {
    /// It is for the app `pid`, which took it from the socket just now: when
    /// it was sent, for `too_late`. Another app is told no more than anybody.
    pub fn sent_to(&self, pid: u32) -> Result<Instant, String> {
        if self.pid != pid {
            return Err(UNKNOWN.into());
        }
        Ok(self.timing.asked(Instant::now(), super::uptime()))
    }
}

/// The request for `pane` (a `NYX_PANE` value), sent at `sent` (see
/// `uptime`).
pub fn encode(pane: &str, order: &Order, sent: Duration) -> Result<Vec<u8>, String> {
    parse_pane_ref(pane).ok_or("bad pane")?;
    let mut out = format!("{HEADER}{pane} sent={}\n", sent.as_millis()).into_bytes();
    out.extend(serde_json::to_vec(&order.words()).map_err(|err| err.to_string())?);
    Ok(out)
}

/// Such a request, header included.
pub(super) fn decode(bytes: &[u8]) -> Result<Ask, String> {
    let newline = bytes.iter().position(|&b| b == b'\n').ok_or("no request line")?;
    let line = bytes.get(HEADER.len()..newline).and_then(|line| std::str::from_utf8(line).ok()).ok_or("bad pane")?;
    let (pane, sent) = line.split_once(' ').map_or((line, None), |(pane, rest)| (pane, Some(rest)));
    let (pid, pane) = Some(pane).filter(|pane| pane.len() <= MAX_PANE_REF).and_then(parse_pane_ref).ok_or("bad pane")?;
    let sent = match sent {
        Some(field) => {
            let number = field.strip_prefix("sent=").filter(|n| n.bytes().all(|b| b.is_ascii_digit()));
            Some(number.and_then(|n| n.parse().ok()).map(Duration::from_millis).ok_or("bad time")?)
        }
        None => None,
    };
    let words: Vec<String> = serde_json::from_slice(&bytes[newline + 1..]).map_err(|_| "the words are not a JSON array of strings")?;
    let order = Order::parse(&words.iter().map(String::as_str).collect::<Vec<_>>())?;
    Ok(Ask { pid, pane, order, timing: Timing { sent, timeout: None }, from: None })
}

/// The process at the other end of `stream`. It can say what it likes of its
/// pane, but the system knows which process it is.
pub(super) fn sender(stream: &UnixStream) -> Option<i32> {
    let mut pid: libc::pid_t = 0;
    let mut size = size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: writes the number to `pid`, which is as large as told.
    let failed = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &raw mut size) };
    (failed == 0 && pid > 0).then_some(pid)
}

#[cfg(test)]
mod tests {
    use super::super::{Request, decode_request};
    use super::*;

    const REF: &str = "p_0123456789abcdef";

    fn order(words: &[&str]) -> Order {
        Order::parse(words).unwrap_or_else(|why| panic!("{words:?}: {why}"))
    }

    #[test]
    fn pilot_requests_round_trip() {
        for words in [&["point", REF, "The request was “unauthorized”: xem dòng này"][..], &["clear", REF]] {
            let order = order(words);
            let bytes = encode("123:7", &order, Duration::from_millis(4500)).unwrap();
            let timing = Timing { sent: Some(Duration::from_millis(4500)), timeout: None };
            assert_eq!(decode_request(&bytes), Ok(Request::Pilot(Ask { pid: 123, pane: 7, order, timing, from: None })));
        }
        let bytes = encode("1:2", &order(&["clear", REF]), Duration::from_millis(5)).unwrap();
        assert_eq!(bytes, format!("nyx 1 pilot 1:2 sent=5\n[\"clear\",\"{REF}\"]").into_bytes());
        // The time may be left out.
        assert!(decode_request(format!("nyx 1 pilot 1:2\n[\"clear\",\"{REF}\"]").as_bytes()).is_ok());
        assert_eq!(encode("junk", &order(&["clear", REF]), Duration::ZERO), Err("bad pane".into()));
    }

    #[test]
    fn malformed_pilot_requests_are_refused() {
        let line = "nyx 1 pilot 1:2 sent=5\n";
        let long = "x".repeat(81);
        for bad in [
            "nyx 1 pilot ".to_string(),
            "nyx 1 pilot 1:2".into(),
            format!("nyx 1 pilot \n[\"clear\",\"{REF}\"]"),
            format!("nyx 1 pilot 1\n[\"clear\",\"{REF}\"]"),
            format!("nyx 1 pilot 1:x\n[\"clear\",\"{REF}\"]"),
            format!("nyx 1 pilot 1:{}\n[\"clear\",\"{REF}\"]", "2".repeat(40)),
            format!("nyx 1 pilot 1:2 sent=\n[\"clear\",\"{REF}\"]"),
            format!("nyx 1 pilot 1:2 sent=-1\n[\"clear\",\"{REF}\"]"),
            format!("nyx 1 pilot 1:2 focus=1\n[\"clear\",\"{REF}\"]"),
            line.into(),
            format!("{line}clear {REF}"),
            format!("{line}[]"),
            format!("{line}[\"clear\",7]"),
            format!("{line}[\"read\",\"{REF}\"]"),
            format!("{line}[\"point\",\"{REF}\"]"),
            // What the command would not send.
            format!("{line}[\"point\",\"{REF}\",\"{long}\"]"),
            format!("{line}[\"point\",\"{REF}\",\"a\\u001b[31mb\"]"),
            format!("{line}[\"point\",\"{REF}\",\"\\u200b\"]"),
        ] {
            assert!(decode_request(bad.as_bytes()).is_err(), "{bad:?}");
        }
        assert!(decode_request(b"nyx 1 pilot \xff\n[]").is_err());
    }

    #[test]
    fn the_system_tells_who_sent_a_pilot_request() {
        let (here, _there) = UnixStream::pair().unwrap();
        assert_eq!(sender(&here), Some(std::process::id() as i32));
    }
}
