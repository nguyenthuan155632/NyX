//! `nyx council`: what an agent says to the Council it has a seat in, what the person looks
//! at, and, until there is a window for it, what the person decides. The words are made
//! into one JSON message here; who sent it, and what it may do, NyX finds out by itself.
//!
//! Every answer is that of the app, as JSON where no person reads it. An act has an `op`,
//! so that asking again after no answer never does it twice.

pub(super) mod asking;
mod person;
mod text;
mod wake;

use std::ffi::OsString;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use nyx_council::{Code, MAX_EVIDENCE, MAX_MESSAGE, Refusal, wire};
use serde_json::{Value, json};

use super::codex_bar::clients::showing;
use super::*;
use crate::instance::council::{Said, Way};
use asking::{To, ask};

/// What is done after the words were read.
const DONE: i32 = 0;
const FILE: i32 = 1;
const WRONG_USE: i32 = 2;
const NO_ANSWER: i32 = 3;
const REFUSED: i32 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    words: Vec<String>,
    /// `--json` or `--text`. None: as standard output wants it.
    json: Option<bool>,
    /// The body is on standard input.
    stdin: bool,
}

/// The words after `nyx council`.
pub(super) fn parse(args: &[&OsString]) -> Result<Cli, String> {
    let mut words = Vec::new();
    for arg in args {
        words.push(arg.to_str().ok_or_else(|| format!("{}: not UTF-8 text", arg.to_string_lossy()))?);
    }
    Ok(Cli::Council(Command::of(&words)))
}

impl Command {
    /// Takes out what says how it goes in and comes out. `--text` is that only where no
    /// text follows, as it is a field of several verbs too.
    fn of(words: &[&str]) -> Self {
        let mut command = Self { words: Vec::new(), json: None, stdin: false };
        let mut rest = words.iter().peekable();
        while let Some(word) = rest.next() {
            match *word {
                "--json" if rest.next_if(|next| **next == "-").is_some() => command.stdin = true,
                "--json" => command.json = Some(true),
                "--text" if rest.peek().is_none_or(|next| next.starts_with("--")) => command.json = Some(false),
                word => command.words.push(word.into()),
            }
        }
        command
    }
}

/// What the words come to.
#[derive(Debug, PartialEq)]
enum Meant {
    Help(Option<String>),
    Wake,
    Send { way: Way, body: Value, to: Option<PathBuf> },
}

/// What only looks, as it is said in a shell: what may stand behind it, and its options.
const LOOKS: [(&str, &str, &[&str], &str); 6] = [
    ("panes", "", &[], "nyx council panes"),
    ("list", "", &[], "nyx council list"),
    ("status", "council", &["council", "branch"], "nyx council status [--council cn_…]"),
    ("read", "id", &["id", "council", "branch"], "nyx council read d3|e2|t1|plan [--council cn_…]"),
    ("log", "council", &["council", "branch", "from"], "nyx council log [--council cn_…] [--from N]"),
    ("export", "council", &["council", "branch", "names", "to"], "nyx council export [--council cn_…] [--to FILE|FOLDER|-] [--names]"),
];
/// What every message takes.
const COMMON: [&str; 6] = ["op", "ack", "again", "base", "help", "verb"];

fn wrong(why: String) -> Refusal {
    Refusal::new(Code::WrongUse, why)
}

/// `body`: what came on standard input. `folder`: where this runs.
fn meant(words: &[String], body: Option<Value>, folder: &Path) -> Result<Meant, Refusal> {
    let first = words.first().map(String::as_str);
    let asks_help = words.iter().any(|word| matches!(word.as_str(), "--help" | "-h"));
    match first {
        None if body.is_none() => return Ok(Meant::Help(None)),
        Some("help" | "--help" | "-h") => return Ok(Meant::Help(words.get(1).cloned())),
        Some(verb) if asks_help => return Ok(Meant::Help(Some(verb.into()))),
        Some("wake") if words.len() == 1 => return Ok(Meant::Wake),
        Some(verb) if person::is(verb) => return person::order(words, folder).map(|body| Meant::Send { way: Way::Person, body, to: None }),
        _ => {}
    }
    let mut body = wire::from_command(words, body)?;
    let look = body["verb"].as_str().and_then(|verb| LOOKS.iter().find(|(name, ..)| *name == verb));
    let Some((_, place, options, form)) = look else {
        // Words that make no message are not sent, and the right ones are told at once.
        wire::Call::parse(&body)?;
        return Ok(Meant::Send { way: Way::Command, body, to: None });
    };
    let map = body.as_object_mut().ok_or_else(|| wrong("The body is one JSON object.".into()))?;
    let args = map.remove("args").and_then(|args| args.as_array().cloned()).unwrap_or_default();
    match &args[..] {
        [] => {}
        [one] if !place.is_empty() => drop(map.entry(*place).or_insert(one.clone())),
        _ => return Err(wrong(format!("There is one word too many. Write it as: {form}"))),
    }
    if let Some(other) = map.keys().find(|key| !options.contains(&key.as_str()) && !COMMON.contains(&key.as_str())) {
        return Err(wrong(format!("It takes no `--{other}`. Write it as: {form}")));
    }
    if let Some((key, _)) = map.iter().find(|(key, value)| **value == true && options.contains(&key.as_str()) && *key != "names") {
        return Err(wrong(format!("`--{key}` needs a value. Write it as: {form}")));
    }
    let to = map.remove("to").and_then(|to| to.as_str().map(PathBuf::from));
    Ok(Meant::Send { way: Way::Command, body, to })
}

/// What `about` is, or all of it.
fn help(about: Option<&str>) -> Result<Value, Refusal> {
    match about {
        Some("person") => Ok(json!({ "ok": true, "text": person::help() })),
        Some(verb) if person::is(verb) => Ok(json!({ "ok": true, "text": person::help_of(verb) })),
        Some("wake") => Ok(json!({ "ok": true, "text": wake::HELP })),
        Some(verb) if LOOKS.iter().any(|(name, ..)| *name == verb) && wire::help(Some(verb)).is_err() => {
            let form = LOOKS.iter().find(|(name, ..)| *name == verb).map(|(.., form)| *form);
            Ok(json!({ "ok": true, "text": form }))
        }
        about => wire::help(about),
    }
}

/// Runs it in the app that this shell is in. Gives the exit status.
pub fn run(command: &Command, env: impl Fn(&str) -> Option<OsString>) -> i32 {
    let as_json = command.json.unwrap_or_else(|| !std::io::stdout().is_terminal());
    let body = if command.stdin {
        match stdin() {
            Ok(body) => Some(body),
            Err(refusal) => return show(&refusal.json(), as_json),
        }
    } else {
        None
    };
    let folder = match current_dir() {
        Ok(folder) => folder,
        Err(why) => return file(&why),
    };
    match meant(&command.words, body, &folder) {
        Err(refusal) => show(&refusal.json(), as_json),
        Ok(Meant::Help(about)) => show(&help(about.as_deref()).unwrap_or_else(|refusal| refusal.json()), as_json),
        Ok(Meant::Wake) => wake::run(env),
        Ok(Meant::Send { way, body, to }) => {
            let exports = body["verb"] == "export";
            match ask(&reached(env), way, body) {
                Ok(answer) if exports && answer["ok"] == true => export(&answer, to.as_deref(), &folder, as_json),
                Ok(answer) => show(&answer, as_json),
                Err(why) => {
                    eprintln!("nyx council: {why}");
                    NO_ANSWER
                }
            }
        }
    }
}

/// Where NyX is, and what is said of who asks. A command in Codex may run in a server that
/// was started long ago from another pane: then the pane is the one that shows its session.
fn reached(env: impl Fn(&str) -> Option<OsString>) -> To {
    let text = |name: &str| env(name).and_then(|value| value.into_string().ok()).filter(|value| !value.is_empty());
    let thread = text("CODEX_THREAD_ID");
    if let Some(client) = thread.as_deref().and_then(showing)
        && let Some((pane, socket)) = client.pane()
    {
        let said = Said { thread, shows: Some(client.pid()), ..Said::default() };
        return To { socket: Some(socket.into()), pane: Some(pane.into()), said };
    }
    To { socket: env("NYX_SOCKET").map(PathBuf::from), pane: text("NYX_PANE"), said: Said { thread, ..Said::default() } }
}

fn stdin() -> Result<Value, Refusal> {
    let mut bytes = Vec::new();
    let most = (MAX_EVIDENCE + MAX_MESSAGE) as u64 + 1;
    std::io::stdin().take(most).read_to_end(&mut bytes).map_err(|err| wrong(format!("Standard input could not be read: {err}.")))?;
    // It may have no verb yet, and only evidence may be longer than a message. That is
    // looked at where the whole of it is.
    if bytes.len() as u64 == most {
        return Err(Refusal::new(Code::TooLarge, format!("A message has at most {MAX_MESSAGE} bytes.")));
    }
    serde_json::from_slice(&bytes).map_err(|err| wrong(format!("Standard input has no JSON: {err}.")))
}

fn file(why: &str) -> i32 {
    eprintln!("nyx council: {why}");
    FILE
}

/// Prints an answer. Refusals go where the answer would, for who reads JSON, and to
/// standard error for a person.
fn show(answer: &Value, as_json: bool) -> i32 {
    let status = match answer["ok"].as_bool() {
        Some(true) => DONE,
        _ if answer["pending"] == true || answer["error"] == Code::Busy.word() => NO_ANSWER,
        _ if answer["error"] == Code::WrongUse.word() => WRONG_USE,
        _ => REFUSED,
    };
    let text = if as_json { answer.to_string() } else { text::of(answer) };
    if status == DONE || as_json {
        // A reader that stopped early is no error.
        let mut out = std::io::stdout();
        let _ = writeln!(out, "{}", text.trim_end()).and_then(|()| out.flush());
    } else {
        eprintln!("nyx council: {}", text.trim_end());
    }
    status
}

/// Writes the Markdown to `to`: a folder, a new file, or `-` for standard output.
fn export(answer: &Value, to: Option<&Path>, folder: &Path, as_json: bool) -> i32 {
    let text = answer["text"].as_str().unwrap_or_default();
    if to == Some(Path::new("-")) {
        let mut out = std::io::stdout();
        let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
        return DONE;
    }
    let name = answer["name"].as_str().filter(|name| !name.contains('/') && !name.starts_with('.')).unwrap_or("council.md");
    let path = folder.join(to.unwrap_or(Path::new("")));
    let path = if path.is_dir() { path.join(name) } else { path };
    let made = std::fs::OpenOptions::new().write(true).create_new(true).open(&path);
    match made.and_then(|mut file| file.write_all(text.as_bytes())) {
        Ok(()) => show(&json!({ "ok": true, "council": answer["council"], "file": path }), as_json),
        Err(err) => file(&format!("{}: {err}", path.display())),
    }
}

/// How long an answer may take: what a `wait` asks for comes on top.
fn limit(body: &Value) -> Duration {
    let waits = body["verb"].as_str().is_some_and(|verb| verb.trim().starts_with("wait"));
    Duration::from_secs(if waits { wire::WAIT_MAX + 15 } else { 15 })
}

#[cfg(test)]
mod tests;
