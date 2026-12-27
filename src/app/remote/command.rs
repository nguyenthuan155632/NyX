//! `nyx remote`: the same as the panel, from a terminal.

use super::*;
use crate::instance::remote::{GONE, Order, Pairing};
use crate::remote::panel;
use nyx_remote::pairing_link;

/// How long `nyx remote pair` lets a phone pair.
const FOR: Duration = Duration::from_secs(120);

/// A command that waits for a phone.
pub(super) struct Ticket {
    id: u64,
    until: Instant,
    /// When it last asked how it goes.
    asked: Instant,
    /// The name of the phone that paired.
    pub(super) paired: Option<String>,
}

impl Ticket {
    /// When it ends if it does not ask again; `None` once it did.
    pub(super) fn ends(&self, now: Instant) -> Option<Instant> {
        Some(self.until.min(self.asked + GONE)).filter(|&at| at > now && self.paired.is_none())
    }
}

impl App {
    pub(super) fn remote_command_asks(&mut self, order: Order) -> instance::Answer {
        match order {
            Order::Status => Ok(self.remote_told()),
            Order::Pair => {
                self.turn_remote_on()?;
                // It is asked about once more: Tailscale may be on by now.
                if !matches!(self.remote.way, Way::Open(_)) {
                    self.remote.way = Way::Asking;
                    self.see_way();
                }
                let now = Instant::now();
                self.remote.tickets += 1;
                let id = self.remote.tickets;
                self.remote.ticket = Some(Ticket { id, until: now + FOR, asked: now, paired: None });
                self.sync_pairing(now);
                self.pairing_told(id)
            }
            Order::Wait(id) => {
                let now = Instant::now();
                match &mut self.remote.ticket {
                    Some(ticket) if ticket.id == id && ticket.paired.is_some() => {
                        let name = ticket.paired.take().unwrap_or_default();
                        self.remote.ticket = None;
                        Ok(Pairing::Paired(one_line(&name)).line())
                    }
                    Some(ticket) if ticket.id == id && ticket.ends(now).is_some() => {
                        ticket.asked = now;
                        self.pairing_told(id)
                    }
                    _ => Ok(Pairing::Over.line()),
                }
            }
            Order::Remove(word) => {
                let running = self.remote.running.as_ref().ok_or_else(|| self.why_no_phones())?;
                let phones = running.server.devices();
                let phone = crate::remote::meant(&phones, &word)?;
                self.remove_phone(phone.id)?;
                Ok(format!("Removed {}\n", one_line(&phone.name)))
            }
            Order::Show(show) => self.show_note(show),
        }
    }

    pub(super) fn why_no_phones(&self) -> String {
        match self.remote_status() {
            Status::Failed(why) => why,
            Status::Elsewhere => "another NyX runs, which has the phones".into(),
            Status::Waiting(why) => why,
            Status::Off | Status::On | Status::Asking => "the remote is off: turn it on with nyx remote pair, or with Phone in the title bar".into(),
        }
    }

    fn pairing_told(&mut self, ticket: u64) -> instance::Answer {
        let running = self.remote.running.as_ref().ok_or_else(|| self.why_no_phones())?;
        let hosts = match &self.remote.way {
            Way::Asking => return Ok(Pairing::Asks(ticket).line()),
            Way::Open(hosts) => hosts,
            Way::Closed(why) => return Err(why.clone()),
        };
        if let Some(left) = running.server.pairing_pauses() {
            return Err(panel::paused(left));
        }
        let code = running.server.pairing().ok_or_else(|| self.why_no_phones())?.code;
        let link = pairing_link(hosts, running.server.port(), &code, &running.mac);
        self.remote.printed = Some(code.clone());
        Ok(Pairing::Open { ticket, code, link }.line())
    }

    /// A line for each thing there is to say, its parts separated by tabs.
    fn remote_told(&self) -> String {
        let Some(running) = &self.remote.running else {
            return match self.remote_status() {
                Status::Off | Status::On | Status::Asking => "remote\toff\n".into(),
                Status::Failed(_) | Status::Elsewhere | Status::Waiting(_) => format!("remote\toff\t{}\n", one_line(&self.why_no_phones())),
            };
        };
        let (on, hosts) = match &self.remote.way {
            Way::Asking => ("asking Tailscale".into(), &[][..]),
            Way::Open(hosts) => ("on".into(), &hosts[..]),
            Way::Closed(why) => (format!("waiting\t{}", one_line(why)), &[][..]),
        };
        let mut told = format!("remote\t{on}\nname\t{}\nport\t{}\n", one_line(&running.mac), running.server.port());
        for address in hosts {
            told.push_str(&format!("address\t{address}\n"));
        }
        let now = SystemTime::now();
        let offset = history::local_offset(crate::remote::unix(now));
        for phone in running.server.devices() {
            let phone = panel::phone(&phone, now, offset);
            told.push_str(&format!("phone\t{}\t{}\t{}\n", phone.id, one_line(&phone.name), phone.seen));
        }
        told
    }
}

fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_control()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_that_stops_asking_ends_its_pairing() {
        let now = Instant::now();
        let mut ticket = Ticket { id: 1, until: now + FOR, asked: now, paired: None };
        assert_eq!(ticket.ends(now), Some(now + GONE));
        assert_eq!(ticket.ends(now + GONE), None);
        ticket.asked = now + FOR - Duration::from_secs(1);
        assert_eq!(ticket.ends(ticket.asked), Some(now + FOR), "not longer than two minutes");
        ticket.paired = Some("Pixel 9".into());
        assert_eq!(ticket.ends(now), None);
    }
}
