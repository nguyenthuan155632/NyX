//! `nyx remote`: the phones that are paired with the running app.

use std::io::Write;
use std::time::{Duration, Instant};

use super::*;
use crate::instance::remote::{Order, Pairing, encode};
use crate::remote::spaced;

pub const HELP: &str = "\
Follow and answer the agents of this Mac from a phone

Usage:
  nyx remote                 say whether phones can reach NyX, at which addresses
                             and port, and which phones are paired: a line for
                             each, its parts separated by tabs
  nyx remote pair            let a phone pair for two minutes: prints the code
                             to type on it and a link that says the same, which
                             can be sent to it, and waits until it paired or the
                             time is over. Turns the remote on when it is off
  nyx remote remove PHONE    unpair a phone, by its name or by its id as
                             nyx remote prints it. It is cut off at once

NyX and Tailscale have to be running. The Phone button in its title bar does the same.
Exits with 1 when it did not work, and says why on standard error.
";

/// The words after `nyx remote`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Status,
    Pair,
    Remove(String),
}

pub(super) fn parse(args: &[&OsString]) -> Result<Cli, String> {
    let words = args.iter().map(|arg| arg.to_str().ok_or_else(|| format!("{}: not UTF-8 text", arg.to_string_lossy())));
    let words = words.collect::<Result<Vec<_>, _>>()?;
    Ok(Cli::Remote(match words[..] {
        [] | ["status"] => Command::Status,
        ["pair"] => Command::Pair,
        ["remove", phone] if !phone.trim().is_empty() => Command::Remove(phone.into()),
        ["help" | "-h" | "--help"] => return Ok(Cli::Help(HELP)),
        ["remove", ..] => return Err("usage: nyx remote remove PHONE (its name in quotes, or its id)".into()),
        _ => return Err("usage: nyx remote [pair | remove PHONE]".into()),
    }))
}

/// Gives the exit status.
pub fn run(command: &Command) -> i32 {
    let done = match command {
        Command::Status => ask(&Order::Status).map(|told| print!("{told}")),
        Command::Remove(phone) => ask(&Order::Remove(phone.clone())).map(|told| print!("{told}")),
        Command::Pair => pair(),
    };
    match done {
        Ok(()) => 0,
        Err(why) => {
            eprintln!("nyx remote: {why}");
            1
        }
    }
}

/// How often it is asked how a pairing goes.
const EVERY: Duration = Duration::from_millis(500);

/// Shows the code until a phone paired with it. The app ends it by itself soon
/// after this stops asking.
fn pair() -> Result<(), String> {
    let mut shown = None;
    let mut told = ask(&Order::Pair)?;
    let mut answered = Instant::now();
    loop {
        let ticket = match Pairing::parse(&told).ok_or("NyX answered something else")? {
            Pairing::Asks(ticket) => ticket,
            Pairing::Open { ticket, code, link } => {
                if shown.as_ref() != Some(&code) {
                    if shown.is_some() {
                        println!("That code is used up. The next one:");
                    }
                    println!("Code: {}\nLink: {link}", spaced(&code));
                    if shown.is_none() {
                        println!("On the phone, with Tailscale on: open the link, or open NyX and type this code. Waiting for two minutes …");
                    }
                    let _ = std::io::stdout().flush();
                    shown = Some(code);
                }
                ticket
            }
            Pairing::Paired(name) => {
                println!("Paired with {name}");
                return Ok(());
            }
            Pairing::Over => return Err("no phone paired in time".into()),
        };
        std::thread::sleep(EVERY);
        told = match ask(&Order::Wait(ticket)) {
            // It has time to answer until it takes this command for gone.
            Err(why) if why == instance::BUSY && answered.elapsed() < instance::remote::GONE => told.clone(),
            Err(why) => return Err(why),
            Ok(told) => {
                answered = Instant::now();
                told
            }
        };
    }
}

fn ask(order: &Order) -> Result<String, String> {
    let state = instance::state_dir().ok_or("no application support directory")?;
    let request = encode(order, instance::uptime());
    instance::ask(&instance::socket_path(&state), &request).map_err(|err| match err.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => instance::BUSY.into(),
        _ => err.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(words: &[&str]) -> Result<Cli, String> {
        let args: Vec<OsString> = ["remote"].iter().chain(words).map(OsString::from).collect();
        super::super::parse(&args, Context { tty: true, bundled: true, launched: false })
    }

    #[test]
    fn remote_is_a_command() {
        assert_eq!(parsed(&[]), Ok(Cli::Remote(Command::Status)));
        assert_eq!(parsed(&["pair"]), Ok(Cli::Remote(Command::Pair)));
        assert_eq!(parsed(&["remove", "Pixel 9"]), Ok(Cli::Remote(Command::Remove("Pixel 9".into()))));
        assert_eq!(parsed(&["--help"]), Ok(Cli::Help(HELP)));
        for bad in [&["remove"][..], &["remove", ""], &["remove", "Pixel", "9"], &["pair", "x"], &["add"]] {
            assert!(parsed(bad).is_err_and(|why| why.starts_with("usage: nyx remote")), "{bad:?}");
        }
    }
}
