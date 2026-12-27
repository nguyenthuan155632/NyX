//! The way of a phone to NyX: `tailscale serve` passes one port of this Mac's
//! address in Tailscale on to the same port of 127.0.0.1, where NyX listens.
//! NyX adds that one route and takes it away again, and touches no other.
//!
//! One thread does it all, in the order it is asked to: a route that is taken
//! away late would else be the one that was just made.
//!
//! The port is written down while there is a route for it. So the route of a NyX
//! that crashed is known to be NyX's own at the next start, also when phones are
//! not to reach it any more, and one that a person made is never taken for it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use super::tailscale::{Place, Taken, Tailscale, ours, place, taken};

/// How it is with the way through Tailscale.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// Not known yet.
    #[default]
    Asking,
    /// It is there, and leads here from these hosts.
    Open(Vec<String>),
    /// There is none: why, and what to do about it.
    Closed(String),
}

const ABSENT: &str = "Phones reach NyX through Tailscale. Install it on this Mac and on the phone, and turn it on, to pair a phone.";
pub const OFF: &str = "Turn on Tailscale on this Mac to pair a phone.";
const NAMELESS: &str = "Turn on MagicDNS in the settings of your Tailscale network to pair a phone.";

enum Order {
    Open(u16),
    Close,
}

/// The thread that has the route.
pub struct Route {
    orders: Sender<Order>,
    ended: Receiver<()>,
}

impl Route {
    /// `tell` is called on that thread with what came of each `open`, and the
    /// port is written down in the file `note`.
    pub fn new(note: PathBuf, tell: impl Fn(Way) + Send + 'static) -> Self {
        let (orders, asked) = mpsc::channel();
        let (end, ended) = mpsc::channel();
        let work = move || {
            // Dropped once all is done.
            let _end: Sender<()> = end;
            keep(&asked, &note, Tailscale::find, tell);
        };
        if let Err(error) = std::thread::Builder::new().name("nyx-remote-route".into()).spawn(work) {
            eprintln!("nyx: phones cannot reach NyX: {error}");
        }
        Self { orders, ended }
    }

    /// Whether a route was left behind, as far as `note` says.
    pub fn is_left(note: &Path) -> bool {
        noted(note).is_some()
    }

    /// Makes the route for `port`, or sees that it is still there.
    pub fn open(&self, port: u16) {
        let _ = self.orders.send(Order::Open(port));
    }

    pub fn close(&self) {
        let _ = self.orders.send(Order::Close);
    }

    /// Takes the route away, as NyX quits, and waits for that a moment. One
    /// that is left leads nowhere, and is taken over or away at the next start.
    pub fn quit(self) {
        drop(self.orders);
        let _ = self.ended.recv_timeout(Duration::from_secs(2));
    }
}

/// Does what is asked until nobody can ask any more.
fn keep(asked: &Receiver<Order>, note: &Path, find: impl Fn() -> Option<Tailscale>, tell: impl Fn(Way)) {
    let mut has = noted(note);
    // It is looked for again only after it did not work, as it is asked every minute.
    let mut known: Option<Tailscale> = None;
    let leave = |has: &mut Option<u16>| {
        if has.is_some_and(|port| remove(find(), port)) {
            *has = None;
            let _ = std::fs::remove_file(note);
        }
    };
    while let Ok(order) = asked.recv() {
        // Only the last one still counts.
        match asked.try_iter().last().unwrap_or(order) {
            Order::Open(port) => {
                if has.is_some_and(|other| other != port) {
                    leave(&mut has);
                }
                let tailscale = known.take().or_else(&find);
                let way = tailscale.as_ref().map_or(Way::Closed(ABSENT.into()), |tailscale| make(tailscale, port));
                if matches!(way, Way::Open(_)) {
                    known = tailscale;
                    has = Some(port);
                    if noted(note) != has && let Err(error) = std::fs::write(note, port.to_string()) {
                        eprintln!("nyx: a crash would leave the route for phones in Tailscale: {error}");
                    }
                }
                tell(way);
            }
            Order::Close => leave(&mut has),
        }
    }
    leave(&mut has);
}

fn noted(note: &Path) -> Option<u16> {
    std::fs::read_to_string(note).ok()?.trim().parse().ok()
}

fn make(tailscale: &Tailscale, port: u16) -> Way {
    let hosts = match tailscale.run(&["status", "--json", "--peers=false"]).map_or(Place::Off, |status| place(&status)) {
        Place::Off => return Way::Closed(OFF.into()),
        Place::Nameless => return Way::Closed(NAMELESS.into()),
        Place::At(hosts) => hosts,
    };
    let (flag, to) = (format!("--tcp={port}"), format!("tcp://{}", ours(port)));
    let mut now = served(tailscale, port);
    if now == Some(Taken::Free) {
        tailscale.run(&["serve", "--bg", &flag, &to]);
        now = served(tailscale, port);
    }
    match now {
        Some(Taken::Ours) => Way::Open(hosts),
        Some(Taken::Other(to)) => Way::Closed(format!("Tailscale passes port {port} on to something else already ({to}), which NyX leaves as it is. Set another port under [remote] in the config file.")),
        Some(Taken::Free) | None => Way::Closed(format!("Tailscale does not pass port {port} on to NyX. To see why, run in a terminal: tailscale serve --bg {flag} {to}")),
    }
}

fn served(tailscale: &Tailscale, port: u16) -> Option<Taken> {
    taken(&tailscale.run(&["serve", "status", "--json"])?, port)
}

/// Takes the route for `port` away, if it is still the one NyX made. Whether it is
/// gone: while Tailscale does not say so, it may be there.
fn remove(tailscale: Option<Tailscale>, port: u16) -> bool {
    let Some(tailscale) = tailscale else { return false };
    if served(&tailscale, port) == Some(Taken::Ours) {
        tailscale.run(&["serve", &format!("--tcp={port}"), "off"]);
    }
    served(&tailscale, port).is_some_and(|now| now != Taken::Ours)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::sync::Mutex;

    use super::super::tailscale::tests::{SERVE, STATUS};
    use super::*;

    /// A command that does what Tailscale does with the files of a folder, and
    /// writes down what it was asked to change.
    struct Fake(PathBuf);

    impl Fake {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("nyx-route-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let fake = Self(dir);
            fake.has("status", STATUS);
            fake.has("with", SERVE);
            fake.has("without", &SERVE.replace("47600", "47699"));
            fake.has("serve", &SERVE.replace("47600", "47699"));
            fake.has("asked", "");
            let script = r#"#!/bin/sh
cd "$(dirname "$0")"
[ "$TERM" = dumb ] || exit 1
case "$*" in
  --version) echo 1.106.7 ;;
  "status --json --peers=false") cat status ;;
  "serve status --json") cat serve ;;
  "serve --bg --tcp=47600 tcp://127.0.0.1:47600") echo made >> asked; [ -e refuses ] || cp with serve ;;
  "serve --tcp=47600 off") echo removed >> asked; cp without serve ;;
  *) echo "$*" >> asked; exit 1 ;;
esac
"#;
            let _ = std::fs::remove_file(fake.0.join("note"));
            fake.has("tailscale", script);
            std::fs::set_permissions(fake.0.join("tailscale"), std::fs::Permissions::from_mode(0o755)).unwrap();
            fake
        }

        fn has(&self, file: &str, text: &str) {
            std::fs::write(self.0.join(file), text).unwrap();
        }

        fn asked(&self) -> String {
            std::fs::read_to_string(self.0.join("asked")).unwrap().replace('\n', " ")
        }

        /// A start at which phones are not to reach NyX.
        fn closes(&self) {
            let (send, asked) = mpsc::channel();
            send.send(Order::Close).unwrap();
            drop(send);
            keep(&asked, &self.0.join("note"), || Tailscale::at(&self.0.join("tailscale")), |way| panic!("{way:?}"));
        }

        /// What came of `orders`, one after the other, and of the end.
        fn after(&self, orders: Vec<Order>) -> Vec<Way> {
            let told = Mutex::new(Vec::new());
            let mut orders = orders.into_iter();
            let (send, asked) = mpsc::channel();
            send.send(orders.next().unwrap()).unwrap();
            let send = Mutex::new(Some((send, orders)));
            // The next is asked for once the last one was answered.
            keep(&asked, &self.0.join("note"), || Tailscale::at(&self.0.join("tailscale")), |way| {
                told.lock().unwrap().push(way);
                let mut send = send.lock().unwrap();
                match send.as_mut().and_then(|(send, orders)| Some(send.send(orders.next()?))) {
                    Some(sent) => sent.unwrap(),
                    None => *send = None,
                }
            });
            told.into_inner().unwrap()
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn open() -> Way {
        Way::Open(vec!["studio.tail1234.ts.net".into(), "100.101.102.103".into()])
    }

    #[test]
    fn the_route_is_made_once_and_taken_away_at_the_end() {
        let fake = Fake::new("made");
        assert_eq!(fake.after(vec![Order::Open(47600), Order::Open(47600)]), [open(), open()]);
        assert_eq!(fake.asked(), "made removed ");
    }

    /// Somebody ran `tailscale serve reset` while NyX runs.
    #[test]
    fn a_route_that_was_taken_away_is_made_again() {
        let fake = Fake::new("reset");
        let (send, asked) = mpsc::channel();
        send.send(Order::Open(47600)).unwrap();
        let (send, times) = (Mutex::new(Some(send)), std::cell::Cell::new(0));
        keep(&asked, &fake.0.join("note"), || Tailscale::at(&fake.0.join("tailscale")), |way| {
            assert_eq!(way, open());
            fake.has("serve", &SERVE.replace("47600", "47699"));
            times.set(times.get() + 1);
            match times.get() {
                1 => send.lock().unwrap().as_ref().unwrap().send(Order::Open(47600)).unwrap(),
                _ => *send.lock().unwrap() = None,
            }
        });
        assert_eq!(fake.asked(), "made made ");
    }

    #[test]
    fn the_route_of_a_nyx_that_crashed_is_its_own_again() {
        let fake = Fake::new("left");
        fake.has("serve", SERVE);
        assert_eq!(fake.after(vec![Order::Open(47600)]), [open()]);
        assert_eq!(fake.asked(), "removed ");
    }

    #[test]
    fn the_route_of_a_nyx_that_crashed_goes_when_phones_are_not_to_reach_it() {
        let fake = Fake::new("swept");
        fake.has("serve", SERVE);
        // Nobody wrote it down: a person may have made it.
        assert!(!Route::is_left(&fake.0.join("note")));
        fake.closes();
        assert_eq!(fake.asked(), "");
        fake.has("note", "47600");
        assert!(Route::is_left(&fake.0.join("note")));
        fake.closes();
        assert_eq!(fake.asked(), "removed ");
        assert!(!Route::is_left(&fake.0.join("note")), "only once");
        // It leads somewhere else by now, and so is not NyX's.
        fake.has("asked", "");
        fake.has("note", "47600");
        fake.has("serve", &SERVE.replace("127.0.0.1:47600", "127.0.0.1:22"));
        fake.closes();
        assert_eq!((fake.asked().as_str(), Route::is_left(&fake.0.join("note"))), ("", false));
        // Tailscale does not say, so it is looked at again the next time.
        fake.has("note", "47600");
        fake.has("serve", "something new");
        fake.closes();
        assert_eq!((fake.asked().as_str(), Route::is_left(&fake.0.join("note"))), ("", true));
    }

    #[test]
    fn the_port_is_written_down_while_there_is_a_route() {
        let fake = Fake::new("noted");
        let (send, asked) = mpsc::channel();
        send.send(Order::Open(47600)).unwrap();
        let (note, send) = (fake.0.join("note"), Mutex::new(Some(send)));
        keep(&asked, &note, || Tailscale::at(&fake.0.join("tailscale")), |_| {
            // It is told once it is done.
            assert_eq!(noted(&note), Some(47600));
            send.lock().unwrap().take();
        });
        assert_eq!((noted(&note), fake.asked().as_str()), (None, "made removed "));
    }

    #[test]
    fn the_route_of_somebody_else_is_left_alone() {
        let fake = Fake::new("other");
        fake.has("serve", &SERVE.replace("127.0.0.1:47600", "127.0.0.1:22"));
        let told = fake.after(vec![Order::Open(47600)]);
        assert!(matches!(&told[..], [Way::Closed(why)] if why.contains("127.0.0.1:22") && why.contains("47600")), "{told:?}");
        fake.has("serve", "something new");
        assert!(matches!(fake.after(vec![Order::Open(47600)])[..], [Way::Closed(_)]));
        assert_eq!(fake.asked(), "", "nothing is changed");
    }

    #[test]
    fn it_says_what_is_missing() {
        let fake = Fake::new("off");
        fake.has("status", &STATUS.replace("Running", "Stopped"));
        assert_eq!(fake.after(vec![Order::Open(47600)]), [Way::Closed(OFF.into())]);
        fake.has("status", &STATUS.replace("studio.tail1234.ts.net.", ""));
        assert_eq!(fake.after(vec![Order::Open(47600)]), [Way::Closed(NAMELESS.into())]);
        assert_eq!(fake.asked(), "");
        fake.has("status", STATUS);
        fake.has("refuses", "");
        let told = fake.after(vec![Order::Open(47600)]);
        assert!(matches!(&told[..], [Way::Closed(why)] if why.ends_with("tailscale serve --bg --tcp=47600 tcp://127.0.0.1:47600")), "{told:?}");
        assert_eq!(fake.asked(), "made ", "and there is nothing to take away");
    }
}
