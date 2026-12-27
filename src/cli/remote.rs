//! `nyx remote`: the phones that are paired with the running app.

mod show;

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
  nyx remote show [--title TEXT] [--text TEXT] [--pane] [--page | FILE | -]
                             show something on the phones: the picture in FILE or
                             on standard input (PNG, JPEG, WebP or GIF, at most
                             20 MiB), the page beside this terminal with --page,
                             or only TEXT. It says which pane it is from when it
                             runs in one; --pane has it fail elsewhere. Prints
                             nothing, unless no phone is there to see it yet

NyX and Tailscale have to be running. The Phone button in its title bar does the
same but for show.
Exits with 1 when it did not work, and says why on standard error.
";

/// The words after `nyx remote`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Status,
    Pair,
    Remove(String),
    Show(show::Note),
}

pub(super) fn parse(args: &[&OsString]) -> Result<Cli, String> {
    let words = args.iter().map(|arg| arg.to_str().ok_or_else(|| format!("{}: not UTF-8 text", arg.to_string_lossy())));
    let words = words.collect::<Result<Vec<_>, _>>()?;
    Ok(Cli::Remote(match words[..] {
        [] | ["status"] => Command::Status,
        ["pair"] => Command::Pair,
        ["remove", phone] if !phone.trim().is_empty() => Command::Remove(phone.into()),
        ["help" | "-h" | "--help"] => return Ok(Cli::Help(HELP)),
        ["show", "help" | "-h" | "--help"] => return Ok(Cli::Help(HELP)),
        ["show", ref words @ ..] => Command::Show(show::parse(words)?),
        ["remove", ..] => return Err("usage: nyx remote remove PHONE (its name in quotes, or its id)".into()),
        _ => return Err("usage: nyx remote [pair | remove PHONE | show ...]".into()),
    }))
}

/// Gives the exit status.
pub fn run(command: &Command) -> i32 {
    let done = match command {
        Command::Status => ask(&Order::Status).map(|told| print!("{told}")),
        Command::Remove(phone) => ask(&Order::Remove(phone.clone())).map(|told| print!("{told}")),
        Command::Pair => pair(),
        // Not on standard output: it is no result.
        Command::Show(note) => show::send(note, |name| std::env::var_os(name), shoot, ask_here).map(|told| eprint!("{told}")),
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

/// Saves the page beside this terminal, as `nyx web shot` does.
fn shoot(to: &Path) -> Result<(), String> {
    let env = |name: &str| std::env::var_os(name);
    let session = web_session(None, &env)?;
    let words = vec!["shot".to_string(), to.to_str().ok_or("the folder for temporary files has no name in UTF-8")?.into()];
    let reply = web_reply(words, None, session.as_deref(), env)?;
    if to.is_file() { Ok(()) } else { Err(reply.trim_start_matches("error").trim().into()) }
}

fn ask(order: &Order) -> Result<String, String> {
    let state = instance::state_dir().ok_or("no application support directory")?;
    ask_at(&instance::socket_path(&state), order)
}

/// Asks the app this shell runs in, or without one the app there is.
fn ask_here(order: &Order) -> Result<String, String> {
    match std::env::var_os("NYX_SOCKET").filter(|socket| !socket.is_empty()) {
        Some(socket) => ask_at(Path::new(&socket), order),
        None => ask(order),
    }
}

fn ask_at(socket: &Path, order: &Order) -> Result<String, String> {
    let request = encode(order, instance::uptime());
    if request.len() > instance::MAX_REQUEST {
        return Err("the text is too long".into());
    }
    instance::ask(socket, &request).map_err(|err| match err.kind() {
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
        assert!(matches!(parsed(&["show", "--text", "Done"]), Ok(Cli::Remote(Command::Show(_)))));
        assert_eq!((parsed(&["--help"]), parsed(&["show", "--help"])), (Ok(Cli::Help(HELP)), Ok(Cli::Help(HELP))));
        for bad in [&["remove"][..], &["remove", ""], &["remove", "Pixel", "9"], &["pair", "x"], &["add"]] {
            assert!(parsed(bad).is_err_and(|why| why.starts_with("usage: nyx remote")), "{bad:?}");
        }
    }
}
