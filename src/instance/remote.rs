//! The request of `nyx remote`: which phones are paired, pair another, remove
//! one, show them something. The words are checked here, for the command as it is
//! typed and for the app as it comes.

mod note;

use std::time::Duration;

use super::Timing;

pub use note::Show;

pub(super) const HEADER: &str = "nyx 1 remote ";
/// Longest name or id of a phone that is looked for.
const MAX_WORD: usize = 256;
/// How long the app lets a phone pair for a command that does not ask how it
/// went any more.
pub const GONE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Status,
    /// Let a phone pair.
    Pair,
    /// What became of that, by the ticket its answer began with.
    Wait(u64),
    /// Unpair a phone, by its id or its name.
    Remove(String),
    /// Send the phones a note.
    Show(Show),
}

/// How it goes with a pairing, as `Wait` and `Pair` are answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pairing {
    /// Tailscale is asked for the way first. With the ticket.
    Asks(u64),
    /// The code to type now, and the link that says the same.
    Open { ticket: u64, code: String, link: String },
    /// With the phone of this name.
    Paired(String),
    /// Its time is over.
    Over,
}

impl Order {
    fn parse(words: &[&str]) -> Result<Self, String> {
        match *words {
            ["status"] => Ok(Order::Status),
            ["pair"] => Ok(Order::Pair),
            ["wait", ticket] if ticket.bytes().all(|b| b.is_ascii_digit()) => ticket.parse().map(Order::Wait).map_err(|_| "bad ticket".into()),
            ["remove", phone] if !phone.trim().is_empty() && phone.len() <= MAX_WORD => Ok(Order::Remove(phone.into())),
            ["show", ref words @ ..] => Show::parse(words).map(Order::Show).ok_or_else(|| "bad note".into()),
            _ => Err("bad remote request".into()),
        }
    }

    fn words(&self) -> Vec<String> {
        match self {
            Order::Status => vec!["status".into()],
            Order::Pair => vec!["pair".into()],
            Order::Wait(ticket) => vec!["wait".into(), ticket.to_string()],
            Order::Remove(phone) => vec!["remove".into(), phone.clone()],
            Order::Show(show) => show.words(),
        }
    }
}

impl Pairing {
    /// The body of an answer: a line, its parts separated by tabs.
    pub fn line(&self) -> String {
        match self {
            Pairing::Asks(ticket) => format!("asks\t{ticket}\n"),
            Pairing::Open { ticket, code, link } => format!("open\t{ticket}\t{code}\t{link}\n"),
            Pairing::Paired(name) => format!("paired\t{name}\n"),
            Pairing::Over => "over\n".into(),
        }
    }

    pub fn parse(line: &str) -> Option<Self> {
        let parts: Vec<&str> = line.trim_end_matches('\n').split('\t').collect();
        Some(match parts[..] {
            ["asks", ticket] => Pairing::Asks(ticket.parse().ok()?),
            ["open", ticket, code, link] => Pairing::Open { ticket: ticket.parse().ok()?, code: code.into(), link: link.into() },
            ["paired", name] => Pairing::Paired(name.into()),
            ["over"] => Pairing::Over,
            _ => return None,
        })
    }
}

/// An order, and when it was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub order: Order,
    pub timing: Timing,
}

/// The request, sent at `sent` (see `uptime`).
pub fn encode(order: &Order, sent: Duration) -> Vec<u8> {
    let words = serde_json::Value::from(order.words());
    format!("{HEADER}sent={}\n{words}", sent.as_millis()).into_bytes()
}

/// Such a request, header included.
pub(super) fn decode(bytes: &[u8]) -> Result<Ask, String> {
    let newline = bytes.iter().position(|&b| b == b'\n').ok_or("no request line")?;
    let field = bytes.get(HEADER.len()..newline).and_then(|line| std::str::from_utf8(line).ok()).and_then(|line| line.strip_prefix("sent="));
    let sent = field.filter(|n| n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok()).map(Duration::from_millis).ok_or("bad time")?;
    let words: Vec<String> = serde_json::from_slice(&bytes[newline + 1..]).map_err(|_| "the words are not a JSON array of strings")?;
    let order = Order::parse(&words.iter().map(String::as_str).collect::<Vec<_>>())?;
    Ok(Ask { order, timing: Timing { sent: Some(sent), timeout: None } })
}

#[cfg(test)]
mod tests {
    use super::super::{Request, decode_request};
    use super::*;

    #[test]
    fn what_is_asked_comes_as_it_was_sent() {
        let words = Show { title: "a=b".into(), text: Some("page\n=".into()), ..Show::default() };
        let picture = Show { title: "The cart".into(), pane: Some("12:3".into()), file: Some("/tmp/a b=.png".into()), page: true, ..Show::default() };
        assert_eq!((picture.pane_of(12), picture.pane_of(13), words.pane_of(12)), (Some(3), None, None));
        for order in [Order::Status, Order::Pair, Order::Wait(7), Order::Remove("Pixel \"9\"\nof Lan".into()), Order::Show(words), Order::Show(picture)] {
            let sent = Duration::from_millis(1234);
            match decode_request(&encode(&order, sent)) {
                Ok(Request::Remote(ask)) => assert_eq!((ask.order, ask.timing.sent), (order, Some(sent))),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_bad_request_is_refused() {
        for bad in [
            "nyx 1 remote sent=1",
            "nyx 1 remote \n[\"pair\"]",
            "nyx 1 remote sent=x\n[\"pair\"]",
            "nyx 1 remote sent=1\npair",
            "nyx 1 remote sent=1\n[]",
            "nyx 1 remote sent=1\n[\"pair\",\"x\"]",
            "nyx 1 remote sent=1\n[\"wait\",\"+1\"]",
            "nyx 1 remote sent=1\n[\"wait\",\"\"]",
            "nyx 1 remote sent=1\n[\"remove\",\" \"]",
            "nyx 1 remote sent=1\n[\"show\"]",
            "nyx 1 remote sent=1\n[\"show\",\"title= \"]",
            "nyx 1 remote sent=1\n[\"show\",\"title=a\",\"file=a.png\"]",
            "nyx 1 remote sent=1\n[\"show\",\"title=a\",\"pane=3\"]",
            "nyx 1 remote sent=1\n[\"show\",\"title=a\",\"x\"]",
        ] {
            assert!(decode_request(bad.as_bytes()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn how_a_pairing_goes_is_read_as_it_was_told() {
        let open = Pairing::Open { ticket: 3, code: "ABC234".into(), link: "nyx://pair?h=studio.tail1234.ts.net&p=47600&c=ABC234&n=Studio".into() };
        for told in [Pairing::Asks(3), open, Pairing::Paired("Pixel 9".into()), Pairing::Over] {
            assert_eq!(Pairing::parse(&told.line()), Some(told));
        }
        assert_eq!(Pairing::parse("something\telse\n"), None);
    }
}
