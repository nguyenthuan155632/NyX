//! `nyx pilot`: an agent shows the person the target it talks about.

use std::io::ErrorKind;

use super::*;
use crate::instance::pilot::{Order, USAGE, encode};

pub const HELP: &str = "\
Point at what the person shared with you, for them to see

Usage:
  nyx pilot point REFERENCE \"LABEL\"
                             put an outline around the target, with your pointer
                             and LABEL beside it: one line, at most 80
                             characters. Another LABEL for the same target takes
                             the place of the one before
  nyx pilot clear REFERENCE  take that away again, from this target only

A request from NyX Pilot names a REFERENCE, such as p_ and 16 letters and
digits, under each target in it. It counts for that request only, in the
terminal pane that got it, for 30 minutes and as long as the person leaves
Pilot open. It does nothing but show the mark: it reads nothing, presses
nothing and moves no focus.

It prints ok, or on standard error what is wrong, and then ends with 1; with 2
when the words make no command. A reference that is unknown, another pane's
or over is refused with the same words.
";

/// The words after `nyx pilot`.
pub(super) fn parse(args: &[&OsString]) -> Result<Cli, String> {
    if let [word] = args
        && matches!(word.to_str(), Some("help" | "-h" | "--help"))
    {
        return Ok(Cli::Help(HELP));
    }
    let word = |arg: &&OsString| arg.to_str().map(String::from).ok_or_else(|| format!("{}: not UTF-8 text", arg.to_string_lossy()));
    let words = args.iter().map(word).collect::<Result<Vec<_>, _>>()?;
    let order = Order::parse(&words.iter().map(String::as_str).collect::<Vec<_>>());
    order.map(Cli::Pilot).map_err(|why| format!("{why}\n{USAGE}"))
}

/// Carries `order` out in the app this shell runs in, found from `NYX_PANE`
/// and `NYX_SOCKET` (read through `env`) and never started. Gives the exit
/// status.
pub fn run(order: &Order, env: impl Fn(&str) -> Option<OsString>) -> i32 {
    match ask(order, env) {
        Ok(()) => {
            println!("ok");
            0
        }
        Err(why) => {
            eprintln!("nyx pilot: {why}");
            1
        }
    }
}

pub(crate) fn ask(order: &Order, env: impl Fn(&str) -> Option<OsString>) -> Result<(), String> {
    const OUTSIDE: &str = "run it in a NyX pane";
    let (Some(pane), Some(socket)) = (env("NYX_PANE"), env("NYX_SOCKET")) else {
        return Err(OUTSIDE.into());
    };
    let request = encode(pane.to_str().ok_or(OUTSIDE)?, order, instance::uptime())?;
    // What the answer says besides `ok` would be a mistake: nothing is told.
    instance::ask(Path::new(&socket), &request).map(drop).map_err(|err| match err.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => instance::BUSY.into(),
        _ => err.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REF: &str = "p_0123456789abcdef";

    fn parsed(words: &[&str]) -> Result<Cli, String> {
        let args: Vec<OsString> = ["pilot"].iter().chain(words).map(OsString::from).collect();
        super::super::parse(&args, Context { tty: true, bundled: true, launched: false })
    }

    #[test]
    fn pilot_is_a_command() {
        for words in [&["point", REF, "short label"][..], &["clear", REF]] {
            assert_eq!(parsed(words), Ok(Cli::Pilot(Order::parse(words).unwrap())));
        }
        for word in ["help", "-h", "--help"] {
            assert_eq!(parsed(&[word]), Ok(Cli::Help(HELP)));
        }
        assert!(super::super::HELP.contains("nyx pilot"));
    }

    #[test]
    fn malformed_pilot_words_are_told_plainly() {
        let long = "x".repeat(81);
        for (words, says) in [
            (&[][..], "say what to do"),
            (&["read", REF], "no command \"read\""),
            (&["point"], "takes the reference"),
            (&["clear"], "takes the reference"),
            (&["point", "e4", "here"], "\"e4\" is no reference"),
            (&["point", "p_M8d2K7", "here"], "is no reference"),
            (&["point", "p_\u{1b}[31m", "here"], "\\u{1b}"),
            (&["point", REF], "a label after the reference"),
            (&["point", REF, "two", "words"], "put it in quotes"),
            (&["clear", REF, "x"], "nothing after the reference"),
            (&["point", REF, &long], "81 characters, and at most 80"),
            (&["point", REF, "two\nlines"], "control character"),
            (&["point", REF, "\u{1b}[31mred"], "control character"),
            (&["point", REF, ""], "is empty"),
            (&["point", REF, " \u{200b}\u{2800} "], "is empty"),
        ] {
            let why = parsed(words).expect_err("it is no command");
            assert!(why.contains(says) && why.contains(USAGE), "{words:?}: {why}");
        }
    }

    #[test]
    fn pilot_needs_a_pane_and_an_app() {
        let order = Order::parse(&["clear", REF]).unwrap();
        let run = |pane: Option<&str>, socket: Option<&str>| {
            let (pane, socket) = (pane.map(OsString::from), socket.map(OsString::from));
            ask(&order, |name| if name == "NYX_PANE" { pane.clone() } else { socket.clone().filter(|_| name == "NYX_SOCKET") })
        };
        let missing = "/tmp/nyx-pilot-no-such.sock";
        for (pane, socket) in [(None, None), (Some("1:2"), None), (None, Some(missing))] {
            assert_eq!(run(pane, socket), Err("run it in a NyX pane".into()));
        }
        assert_eq!(run(Some("junk"), Some(missing)), Err("bad pane".into()));
        assert!(run(Some("1:2"), Some(missing)).unwrap_err().contains("not running"));
        assert_eq!(super::run(&order, |_| None), 1);
    }
}
