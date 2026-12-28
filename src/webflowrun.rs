//! `nyx web flow`: saves, runs and shows workflows (`webflow`). A run sends its
//! steps to the app one by one, as `nyx web batch` does, so each has the rules
//! and the prompts it would have alone; nothing of a flow outlives the first
//! step that does not end with `ok`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::blot;
use crate::browsing;
use crate::webfind;
use crate::webflow::{MOST_TEXT, Does, Draft, Flow, Kind, Order, RECORDED, Step, Store, Wait};

/// Most characters of a step where a reply names it.
const LABEL: usize = 80;
/// A secret shorter than this could be part of any word of a reply.
const HIDDEN: usize = 4;
const USAGE: &str = "flow takes save, run, list, show or delete; nyx web help tells how";

/// Sends words to the app and waits for the reply, for as long as it is told or
/// as ever; an error when that cannot be done at all.
pub type Send<'a> = dyn FnMut(&[String], Option<Duration>) -> Result<String, String> + 'a;

/// What a command of `nyx web flow` works with besides its words.
pub struct With<'a> {
    pub store: Store,
    /// For all steps of a run together.
    pub most: Option<Duration>,
    /// Reads standard input.
    pub input: &'a mut dyn FnMut() -> Result<String, String>,
    pub cwd: PathBuf,
}

/// Carries out the `args` after `nyx web flow`: the reply, or why the app could
/// not be asked.
pub fn flow(args: &[String], with: With, send: &mut Send) -> Result<String, String> {
    let (verb, rest) = args.split_first().map_or(("", args), |(verb, rest)| (verb.as_str(), rest));
    let one = || match rest {
        [name] => Ok(name.as_str()),
        _ => Err(format!("flow {verb} takes the name of a flow")),
    };
    let said = match verb {
        "run" => return run(rest, with, send),
        "save" => save(rest, &with.store, send)?,
        "list" if rest.is_empty() => Ok(list(&with.store)),
        "list" => Err("flow list takes nothing after it".into()),
        "show" => one().and_then(|name| Ok((name, with.store.load(name)?))).map(|(name, flow)| {
            format!("ok  {name}, {}, {}\n{}\nrun  {}", steps(flow.steps.len()), flow.params(), flow.show(), command(name, &flow, 1, ""))
        }),
        "delete" => one().and_then(|name| with.store.delete(name).map(|()| format!("ok  deleted {name}"))),
        _ => Err(USAGE.into()),
    };
    Ok(said.unwrap_or_else(|why| format!("error  {why}")))
}

fn steps(n: usize) -> String {
    if n == 1 { "1 step".into() } else { format!("{n} steps") }
}

fn list(store: &Store) -> String {
    let names = store.names();
    let one = |name: &String| match store.load(name) {
        Ok(flow) => format!("\n{name}  {}, {}{}", steps(flow.steps.len()), flow.params(), flow.says()),
        Err(why) => format!("\n{name}  error: {why}"),
    };
    format!("ok  {} {}{}", names.len(), if names.len() == 1 { "flow" } else { "flows" }, names.iter().map(one).collect::<String>())
}

/// The command that runs `flow` from step `from` on, with `more` after the
/// name.
fn command(name: &str, flow: &Flow, from: usize, more: &str) -> String {
    let needs = flow.needs(from);
    let keys: String = needs.iter().map(|p| format!(" {}=…", p.key)).collect();
    let from = if from > 1 { format!(" --from {from}") } else { String::new() };
    let secret = if needs.iter().any(|p| p.kind == Kind::Secret) { " (a secret better on standard input, with - in its place)" } else { "" };
    format!("nyx web flow run {name}{more}{from}{keys}{secret}")
}

// --- Saving -------------------------------------------------------------------

fn save(args: &[String], store: &Store, send: &mut Send) -> Result<Result<String, String>, String> {
    let (mut name, mut last, mut done, mut replace) = (None, String::new(), None, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let (flag, given) = arg.split_once('=').map_or((arg.as_str(), None), |(flag, text)| (flag, Some(text.to_string())));
        match flag {
            "--replace" if given.is_none() => replace = true,
            "--last" => match given.or_else(|| args.next().cloned()).filter(|n| n.parse::<usize>().is_ok_and(|n| n > 0)) {
                Some(n) => last = n,
                None => return Ok(Err("--last takes a number of steps, like 5".into())),
            },
            "--done-text" => match given.or_else(|| args.next().cloned()).filter(|t| !t.trim().is_empty()) {
                Some(text) if text.chars().count() > MOST_TEXT || text.contains(char::is_control) => {
                    return Ok(Err(format!("--done-text takes up to {MOST_TEXT} characters in one line; a few words that are only there at the end will do")));
                }
                Some(text) => done = Some(text),
                None => return Ok(Err("--done-text needs the text that is there at the end, in quotes".into())),
            },
            _ if name.is_none() && !arg.starts_with('-') => name = Some(arg.clone()),
            _ => return Ok(Err("flow save takes a name, --last N, --done-text TEXT and --replace".into())),
        }
    }
    let Some(name) = name else { return Ok(Err("flow save needs a name".into())) };
    let there = match store.exists(&name) {
        Ok(true) if !replace => return Ok(Err(format!("there is a flow {name} already; --replace takes its place"))),
        Ok(there) => there,
        Err(why) => return Ok(Err(why)),
    };
    let mut kept = "";
    if there && replace {
        let old = match store.load(&name) {
            Ok(old) => old,
            Err(why) => return Ok(Err(why)),
        };
        if done.is_none()
            && let Some(text) = old.done.text
        {
            if text.contains('{') {
                return Ok(Err(format!("the flow {name} ends with “{text}”; say with --done-text what that is now")));
            }
            done = Some(text);
            kept = "\nnote  it ends with the same text as before";
        }
    }
    let said = send(&[RECORDED.into(), last, done.clone().unwrap_or_default()], None)?;
    let Some(json) = said.strip_prefix("ok\n") else { return Ok(Ok(said)) };
    let Ok(Draft { flow, notes }) = serde_json::from_str(json) else { return Ok(Err("NyX gave steps that cannot be read".into())) };
    if let Some(text) = &done {
        let said = send(&looks_for(Some(text.clone()), None)?, Some(Duration::from_secs(1)))?;
        if word(&said) != "ok" {
            return Ok(Err(format!("“{text}” is not on the page now, so it cannot tell that the flow is done; nothing was saved")));
        }
    }
    Ok(store.save(&name, &flow, replace).map(|_| {
        let notes: String = notes.iter().map(|n| format!("\nnote  {n}")).collect();
        format!("ok  saved {name}, {}, {}{}\nrun  {}{kept}{notes}", steps(flow.steps.len()), flow.params(), flow.says(), command(&name, &flow, 1, ""))
    }))
}

// --- Running ------------------------------------------------------------------

/// What a run is given.
#[derive(Default)]
struct Given {
    name: String,
    from: usize,
    /// The prompt whose answer it waits for first.
    wait: Option<String>,
    values: Vec<(String, String)>,
    /// How the page is read at the end.
    reads: Vec<String>,
}

fn given(args: &[String], input: &mut dyn FnMut() -> Result<String, String>) -> Result<Given, String> {
    let mut given = Given { from: 1, ..Given::default() };
    let pair = |text: &str| text.split_once('=').map(|(key, value)| (key.trim().to_string(), value.to_string()));
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let (flag, text) = arg.split_once('=').map_or((arg.as_str(), None), |(flag, text)| (flag, Some(text.to_string())));
        let mut next = || text.clone().or_else(|| args.next().cloned());
        match flag {
            "-" if text.is_none() => {
                for line in input()?.lines().filter(|l| !l.trim().is_empty()) {
                    // What it says may be a secret.
                    given.values.push(pair(line).ok_or("a line on standard input is not KEY=VALUE")?);
                }
            }
            "--from" => given.from = next().and_then(|n| n.parse().ok()).filter(|n| *n > 0).ok_or("--from takes the number of a step, like 4")?,
            "--wait" => given.wait = Some(next().filter(|p| p.strip_prefix('p').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))).ok_or("--wait takes a prompt, like p2")?),
            "--read" | "--main" | "--find" if !given.reads.is_empty() => return Err("one of --read, --main and --find goes with a run".into()),
            "--read" if text.is_none() => given.reads = vec!["read".into()],
            "--main" if text.is_none() => given.reads = vec!["read".into(), "--main".into()],
            "--find" => given.reads = vec!["read".into(), "--find".into(), next().filter(|t| !t.trim().is_empty()).ok_or("--find needs the text to look for, in quotes")?],
            // A value without the name before it: a name has no `=`, and what
            // follows it may be a secret.
            _ if given.name.is_empty() && !arg.starts_with('-') && !arg.contains('=') => given.name.clone_from(arg),
            _ if !arg.starts_with('-') => given.values.push(pair(arg).ok_or("what follows the name is KEY=VALUE, in quotes when it has spaces")?),
            _ => return Err("flow run takes a name, KEY=VALUE for each parameter, - to read those from standard input, --from STEP, --wait PROMPT, and --read, --main or --find TEXT".into()),
        }
    }
    if given.name.is_empty() { Err("flow run needs the name of a flow".into()) } else { Ok(given) }
}

/// The values of a run, once they are known to be what the flow needs.
struct Values {
    texts: Vec<(String, Kind, String)>,
    files: Vec<(String, PathBuf)>,
}

impl Values {
    fn of(flow: &Flow, given: &Given, cwd: &std::path::Path) -> Result<Values, String> {
        let mut values = Values { texts: Vec::new(), files: Vec::new() };
        for (key, value) in &given.values {
            // The key can be a piece of a secret that has a `=` in it.
            let param = flow.params.iter().find(|p| p.key == *key).ok_or_else(|| format!("a value is for no parameter of it; it has {}", flow.params()))?;
            if values.texts.iter().any(|v| v.0 == *key) || values.files.iter().any(|v| v.0 == *key) {
                return Err(format!("{key} is given twice"));
            }
            match param.kind {
                Kind::File => values.files.push((key.clone(), browsing::sendable(&cwd.join(value)).map_err(|why| format!("{key}: {why}"))?)),
                kind => values.texts.push((key.clone(), kind, value.clone())),
            }
        }
        let has = |key: &str| values.text(key).is_some() || values.files.iter().any(|f| f.0 == key);
        let missing: Vec<String> = flow.needs(given.from).into_iter().filter(|p| !has(&p.key)).map(|p| if p.kind == Kind::Text { p.key.clone() } else { format!("{} ({})", p.key, if p.kind == Kind::Secret { "secret" } else { "file" }) }).collect();
        if missing.is_empty() { Ok(values) } else { Err(format!("missing {}", missing.join(", "))) }
    }

    fn text(&self, key: &str) -> Option<String> {
        self.texts.iter().find(|v| v.0 == key).map(|v| v.2.clone())
    }

    /// `text` without the secrets.
    fn hide(&self, text: &str) -> String {
        let secrets = self.texts.iter().filter(|(_, kind, value)| *kind == Kind::Secret && value.trim().chars().count() >= HIDDEN).map(|(.., value)| value.trim());
        // Both in small or capital letters: as an address, JSON or a page has it, and
        // as it is read, over the ends of lines and with its accents apart.
        let found = secrets.flat_map(|s| blot::find(text, s, true).into_iter().chain(webfind::exactly(text, s)));
        blot::over(text, found.collect(), "•••")
    }
}

fn word(reply: &str) -> &str {
    reply.split_whitespace().next().unwrap_or_default()
}

/// The words that do `step`, and how long that may take when it says so.
fn words(step: &Step, values: &Values) -> Result<(Vec<String>, Option<Duration>), String> {
    let resolved = step.resolved(&|key| values.text(key));
    resolved.check(None)?;
    let time = step.until.as_ref().and_then(|u| u.seconds).map(Duration::from_secs);
    if let Some(url) = &resolved.url {
        let mut words = vec!["open".to_string(), url.clone()];
        match resolved.until {
            Some(Wait { text: Some(text), .. }) => words.extend(["--until-text".into(), text]),
            Some(Wait { gone: Some(text), .. }) => words.extend(["--until-gone".into(), text]),
            _ => {}
        }
        return Ok((words, time));
    }
    let text = step.value.as_ref().and_then(|key| values.text(key));
    let files = step.files.iter().filter_map(|key| values.files.iter().find(|f| f.0 == *key).map(|f| f.1.clone())).collect();
    let words = Order { step: resolved, text, files, looks: false }.words()?;
    Ok((words, time))
}

/// The words that look whether a text or a page is there, which is no step.
fn looks_for(text: Option<String>, page: Option<String>) -> Result<Vec<String>, String> {
    let until = text.map(|text| Wait { text: Some(text), ..Wait::default() });
    Order { step: Step { page, until, ..Step::new(Does::Wait) }, text: None, files: Vec::new(), looks: true }.words()
}

/// Steps of a run and what became of them.
struct Ran<'a> {
    name: &'a str,
    flow: &'a Flow,
    from: usize,
    replies: Vec<String>,
}

impl Ran<'_> {
    fn lines(&self) -> String {
        let mut out = String::new();
        for (n, reply) in self.replies.iter().enumerate() {
            let at = self.from + n;
            let label = self.flow.steps[at - 1].label();
            let label = label.char_indices().nth(LABEL).map_or(label.clone(), |(end, _)| format!("{}…", &label[..end]));
            out.push_str(&format!("\nstep {at}  {label}: {}", word(reply)));
            // Which engine it is the agent knows, and `open` says it.
            let notes = reply.lines().filter(|l| l.starts_with("note  ") && !l.starts_with("note  this page is in "));
            if word(reply) == "ok" {
                out.extend(notes.map(|l| format!("\n{l}")));
            }
        }
        // The last one can be one more than there are: the look at the end.
        let next = self.from + self.replies.len();
        match self.flow.steps.len() {
            all if next == all => out.push_str(&format!("\nstep {all}: not run")),
            all if next < all => out.push_str(&format!("\nsteps {next}-{all}: not run")),
            _ => {}
        }
        out
    }

    /// The reply of a run that ends with `reply`, and how to go on.
    fn stops(&self, reply: &str, onward: &str) -> String {
        let (head, rest) = reply.split_once('\n').unwrap_or((reply, ""));
        // How to go on says it already.
        let rest = rest.lines().filter(|l| *l != browsing::NOT_DONE).collect::<Vec<_>>().join("\n");
        let rest = if rest.is_empty() { String::new() } else { format!("\n{rest}") };
        let onward = if onward.is_empty() { String::new() } else { format!("\nnote  {onward}") };
        format!("{head}{}{rest}{onward}", self.lines())
    }

    /// How to go on after step `at` ended with `reply`.
    fn onward(&self, at: usize, reply: &str) -> String {
        let run = |from: usize, more: &str| command(self.name, self.flow, from, more);
        // With an `open` on the way, the steps since that one are not all.
        let opens = self.flow.steps.iter().skip(1).any(|s| s.does == Does::Open);
        let last = if opens { format!(" --last {}", self.flow.steps.len()) } else { String::new() };
        let sends = if self.flow.steps[at - 1].submits.is_some() { ", which sends a form," } else { "" };
        match word(reply) {
            "needs-permission" => {
                let prompt = reply.split_whitespace().nth(1).unwrap_or_default();
                // An older prompt was in its way: the step is still to do.
                let from = if browsing::undone(reply) { at } else { at + 1 };
                format!("the rest never runs by itself; to wait for the person and go on: {}", run(from, &format!(" --wait {prompt}")))
            }
            "denied" => String::new(),
            "paused" if browsing::undone(reply) => format!("step {at} was not begun, and nothing goes on by itself; nyx web wait until the page is back, then {}", run(at, "")),
            "paused" => format!("nothing goes on by itself; nyx web wait until the page is back, read whether step {at}{sends} was done, then {} or --from {}", run(at, ""), at + 1),
            _ if reply.contains("\nnote  the step itself was done") => format!("step {at}{sends} was done: do not repeat it; read the page, then {}", run(at + 1, "")),
            "stale-ref" => format!("step {at} was not done; {} tries it again", run(at, "")),
            _ if reply.starts_with(browsing::NOTHING) => {
                format!("do step {at} by hand, then {}; nyx web flow save {} --replace{last} after that keeps it as it is now", run(at + 1, ""), self.name)
            }
            _ if browsing::undone(reply) => format!("step {at} was not begun; once the page is as it should be: {}", run(at, "")),
            _ => format!("read whether step {at}{sends} was done; if so {}, else --from {at}", run(at + 1, "")),
        }
    }
}

fn run(args: &[String], with: With, send: &mut Send) -> Result<String, String> {
    let mut ready = || -> Result<_, String> {
        let given = given(args, with.input)?;
        let flow = with.store.load(&given.name)?;
        // One more than there are: only its end is looked at.
        if given.from > flow.steps.len() + 1 {
            return Err(format!("{} has {}", given.name, steps(flow.steps.len())));
        }
        let values = Values::of(&flow, &given, &with.cwd)?;
        let all: Vec<_> = flow.steps.iter().enumerate().skip(given.from - 1).map(|(n, step)| words(step, &values).map_err(|why| format!("step {}: {why}", n + 1))).collect::<Result<_, _>>()?;
        Ok((given, flow, values, all))
    };
    let (given, flow, values, all) = match ready() {
        Ok(ready) => ready,
        Err(why) => return Ok(format!("error  {why}; nothing was run")),
    };
    let said = steps_of(&given, &flow, &values, all, with.most, send)?;
    Ok(values.hide(&said))
}

/// Runs the steps `all`, as they are sent.
fn steps_of(given: &Given, flow: &Flow, values: &Values, all: Vec<(Vec<String>, Option<Duration>)>, most: Option<Duration>, send: &mut Send) -> Result<String, String> {
    let start = Instant::now();
    let left = || most.map(|most| most.saturating_sub(start.elapsed()));
    let mut ran = Ran { name: &given.name, flow, from: given.from, replies: Vec::new() };
    let mut first = true;
    let mut ask = |words: &[String], time: Option<Duration>| {
        let time = match (left(), time) {
            (Some(left), Some(time)) => Some(left.min(time)),
            (left, time) => left.or(time),
        };
        match send(words, time) {
            Ok(reply) => Ok(reply.trim_end().to_string()),
            Err(why) if first => Err(why),
            Err(why) => Ok(format!("error  {why}")),
        }
        .inspect(|_| first = false)
    };
    if let Some(prompt) = &given.wait {
        let reply = ask(&["wait".into(), prompt.clone()], None)?;
        if word(&reply) != "ok" {
            let onward = match word(&reply) {
                "timed-out" => format!("no answer yet; the same command waits again, with --timeout as long as you like: {}", command(&given.name, flow, given.from, &format!(" --wait {prompt}"))),
                // What it allowed led to another question.
                "needs-permission" => {
                    let next = reply.split_whitespace().nth(1).unwrap_or_default();
                    format!("to wait for that one: {}", command(&given.name, flow, given.from, &format!(" --wait {next}")))
                }
                _ => String::new(),
            };
            return Ok(ran.stops(&reply, &onward));
        }
    }
    for (n, (words, time)) in all.iter().enumerate() {
        let at = given.from + n;
        if left().is_some_and(|left| left.is_zero()) && !ran.replies.is_empty() {
            return Ok(ran.stops("timed-out  the time for the flow is over", &format!("step {at} was not begun: {}", command(&given.name, flow, at, ""))));
        }
        let reply = ask(words, *time)?;
        let good = word(&reply) == "ok";
        if word(&reply) != "needs-permission" || !browsing::undone(&reply) {
            ran.replies.push(reply.clone());
        }
        if !good {
            let onward = ran.onward(at, &reply);
            return Ok(ran.stops(&reply, &onward));
        }
    }
    // Every step was done: is it where that is to lead?
    let text = flow.done_text(&|key| values.text(key));
    // As it was saved: with the names of what was typed, not with that.
    let what = flow.done.text.as_ref().map_or("it is to end on that page".to_string(), |text| format!("“{text}” is to be there"));
    let page = flow.done.page.clone().filter(|_| text.is_none());
    let after = flow.steps.len() + 1;
    let look = |more: &str| command(&given.name, flow, after, more);
    if left().is_some_and(|left| left.is_zero()) && !ran.replies.is_empty() {
        return Ok(ran.stops("timed-out  the time for the flow is over", &format!("all steps were done, but not whether the end is as it was saved: {} looks", look(""))));
    }
    let end = ask(&looks_for(text, page)?, None)?;
    if let ("needs-permission", Some(prompt)) = (word(&end), end.split_whitespace().nth(1)) {
        return Ok(ran.stops(&end, &format!("all steps were done; to wait for the person and see whether the end is as it was saved: {}", look(&format!(" --wait {prompt}")))));
    }
    if browsing::undone(&end) || word(&end) == "paused" {
        return Ok(ran.stops(&end, &format!("all steps were done; once the page is back, {} looks whether the end is as it was saved", look(""))));
    }
    if word(&end) != "ok" {
        return Ok(ran.stops(&end, &format!("all steps were done, but the end is not as it was saved: {what}; read the page, and repeat nothing before you know")));
    }
    let head = ran.replies.last().and_then(|r| r.lines().next()).unwrap_or("ok").strip_prefix("ok  ").map(|h| format!("{h}, ")).unwrap_or_default();
    let did = match flow.steps.len() + 1 - given.from {
        0 => format!("the end of {} is as it was saved", given.name),
        n => format!("{} of {} done", steps(n), given.name),
    };
    let mut out = format!("ok  {head}{did}{}", ran.lines());
    if !given.reads.is_empty() {
        let read = ask(&given.reads, None)?;
        out.push_str(&match read.strip_prefix("ok  ") {
            Some(read) => format!("\n{read}"),
            None => format!("\nnote  the page was not read: {}", read.lines().next().unwrap_or_default()),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webflow::tests::{login, upload};

    /// Runs `args` on a folder with the flow `login`, against these replies:
    /// what is said, and what was sent.
    fn against(args: &[&str], input: &str, most: Option<Duration>, replies: &[&str]) -> (String, Vec<Vec<String>>) {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("nyx-flowrun-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        Store::new(&dir).save("login", &login(), false).unwrap();
        let (mut sent, mut replies) = (Vec::new(), replies.iter());
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let with = With { store: Store::new(&dir), most, input: &mut || Ok(input.into()), cwd: dir.clone() };
        let said = flow(&args, with, &mut |words, _| {
            sent.push(words.to_vec());
            Ok(replies.next().expect("one more was sent").to_string())
        });
        std::fs::remove_dir_all(dir).unwrap();
        (said.unwrap(), sent)
    }

    const ALL: [&str; 6] = ["run", "login", "next=/orders", "token=t0ken!", "email=a b", "password=hunter2!"];

    #[test]
    fn nothing_is_sent_before_all_is_known() {
        for (args, why) in [
            (&["run", "login"][..], "missing next, token (secret), email, password (secret)"),
            (&["run", "login", "--from", "3"], "missing password (secret)"),
            (&["run", "login", "--from", "6"], "login has 4 steps"),
            (&["run", "other"], "there is no flow other"),
            (&["run", "login", "a=1"], "a value is for no parameter"),
            (&["run", "login", "email=1", "email=2"], "email is given twice"),
            (&["run", "login", "hello"], "KEY=VALUE"),
            (&["run", "login", "--from", "x"], "--from takes"),
            (&["run", "login", "--chrome"], "flow run takes"),
            (&["run"], "needs the name"),
            (&["run", "password=hunter2!"], "needs the name"),
        ] {
            let (said, sent) = against(args, "", None, &[]);
            assert!(said.starts_with("error  ") && said.contains(why) && said.ends_with("; nothing was run") && sent.is_empty(), "{said}");
        }
        let long = "x".repeat(MOST_TEXT + 1);
        for text in [long.as_str(), "a\nb"] {
            assert!(against(&["save", "it", "--done-text", text], "", None, &[]).0.starts_with("error  --done-text takes up to"));
        }
        for args in [&["walk"][..], &[], &["save"], &["save", "login"], &["save", "../x"], &["show"], &["delete", "nobody"], &["list", "x"]] {
            assert!(against(args, "", None, &[]).0.starts_with("error  "), "{args:?}");
        }
    }

    #[test]
    fn a_run_sends_each_step_and_tells_no_secret() {
        let replies = ["ok  “In”, 1 form\ne1  field  Email\nnote  this page is in Chrome: act", "ok", "ok", "ok  “hunter2! t0ken%21”\nnote  the page said “x”", "ok  “Orders”", "ok  1 match for “x”\nx hunter2!"];
        let (said, sent) = against(&[&ALL[..], &["--find", "x"]].concat(), "", None, &replies);
        assert_eq!(
            said,
            "ok  “••• •••”, 4 steps of login done\nstep 1  open a.test/login: ok\nstep 2  type {email} into field “Email”: ok\n\
             step 3  type {password} into field “Password”: ok\nstep 4  click button “Sign in”: ok\nnote  the page said “x”\n1 match for “x”\nx •••"
        );
        assert_eq!(sent[0], ["open", "https://a.test/login?next=%2Forders&token=t0ken%21"]);
        assert!(sent[1][1].contains("\"text\":\"a b\"") && sent[2][1].contains("hunter2!") && !sent[3][1].contains("hunter2!"));
        assert_eq!(sent[5], ["read", "--find", "x"]);
        // The same from standard input.
        let (_, piped) = against(&["run", "login", "-"], "next=/orders\n\ntoken=t0ken!\nemail=a b\r\npassword=hunter2!\n", None, &replies[..5]);
        assert_eq!(piped[..], sent[..5]);
    }

    #[test]
    fn a_run_ends_with_the_first_step_that_is_not_ok() {
        let run = |reply: &str| against(&ALL, "", None, &["ok  “In”", "ok", reply]);
        let cases = [
            ("needs-permission p2  type into a password field", "--wait p2 --from 4"),
            ("paused  the person took over, nothing was typed into e4", "nyx web wait until the page is back, read whether step 3 was done"),
            ("timed-out  no\nnote  the step itself was done: typed into e4", "step 3 was done: do not repeat it; read the page, then nyx web flow run login --from 4"),
            ("timed-out  no answer yet", "read whether step 3 was done; if so nyx web flow run login --from 4, else --from 3"),
            ("stale-ref  e4 has left the page; read it again", "step 3 was not done; nyx web flow run login --from 3 password=…"),
            ("error  nothing was done: there is no field\nnearest  e9 field “Pass”", "do step 3 by hand, then nyx web flow run login --from 4; nyx web flow save login --replace"),
            ("error  e4 is disabled", "read whether step 3 was done"),
        ];
        for (reply, onward) in cases {
            let (said, sent) = run(reply);
            assert_eq!(sent.len(), 3);
            assert!(said.starts_with(&format!("{}\nstep 1  ", reply.lines().next().unwrap())), "{said}");
            assert!(said.contains("\nstep 4: not run") && said.contains(onward), "{said}");
        }
        // It was never begun: it is asked for again, and is not one that was done.
        for reply in ["needs-permission p2  download “a.pdf” from a.test\nnote  this step was not done; it has to be asked for again", "needs-permission p2  open b.test\nnote  this step was not done; it has to be asked for again"] {
            let (said, _) = run(reply);
            assert!(said.contains("\nsteps 3-4: not run\nnote  the rest") && said.contains("--wait p2 --from 3 password=…"), "{said}");
        }
        for reply in ["paused  the person has the page", "error  the page shows a dialog that only the person can answer: “x”\nnote  this step was not done; it has to be asked for again"] {
            let (said, _) = run(reply);
            assert!(said.contains("run login --from 3") && !said.contains("--from 4") && !said.contains("read whether"), "{said}");
        }
        assert!(run("denied  the person chose Don’t allow").0.ends_with("\nstep 4: not run"));
        // All was done, and led elsewhere.
        let (said, _) = against(&ALL, "", None, &["ok", "ok", "ok", "ok", "error  the page is “Login”"]);
        assert!(said.starts_with("error  the page is “Login”\nstep 1") && said.contains("all steps were done, but the end is not as it was saved"), "{said}");
        let (said, sent) = against(&ALL, "", Some(Duration::ZERO), &["ok"]);
        assert!(said.starts_with("timed-out  the time for the flow is over") && sent.len() == 1, "{said}");
        // The time ran out before the end was looked at: nothing says that it differs.
        let (said, sent) = against(&["run", "login", "password=hunter2!", "--from", "4"], "", Some(Duration::ZERO), &["ok"]);
        assert!(said.starts_with("timed-out  ") && said.contains("run login --from 5 looks") && !said.contains("is not as it was saved") && sent.len() == 1, "{said}");
        let (said, _) = against(&ALL, "", None, &["ok", "ok", "ok", "ok", "needs-permission p4  download “a.pdf” from a.test\nnote  this step was not done; it has to be asked for again"]);
        assert!(said.contains("run login --wait p4 --from 5") && !said.contains("is not as it was saved"), "{said}");
    }

    #[test]
    fn a_secret_is_hidden_however_the_page_writes_it() {
        let texts = [("a", "hunter"), ("b", "hunter2 pass"), ("c", "abc")].map(|(key, value)| (key.to_string(), Kind::Secret, value.to_string()));
        let values = Values { texts: texts.into(), files: Vec::new() };
        assert_eq!(values.hide("x hunter2 pass, HUNTER2\nPASS; hunter2%20pass hunter2+pass Hunter abc"), "x •••, •••; ••• ••• ••• abc");
    }

    #[test]
    fn a_secret_is_hidden_whichever_of_its_letters_are_written_otherwise() {
        let hide = |secret: &str, text: &str| Values { texts: vec![("a".into(), Kind::Secret, secret.into())], files: Vec::new() }.hide(text);
        for (secret, written) in [
            ("P@ssw0rd!", &["P@ssw0rd!", "P%40ssw0rd!", "p%40SSW0RD%21", "%50%40ssw0rd!", "P%2540ssw0rd!", r"P\u0040ssw0rd!", "P&#64;ssw0rd!"][..]),
            ("a/b?c*9", &["a%2fb%3fc*9", "a%2Fb?c%2a9", r"a\/b?c*9"]),
            ("my p&ss", &["my+p%26ss", "my%20p&amp;ss", "my\n  p&ss"]),
            ("mật khẩu", &["m%e1%ba%adt+kh%e1%ba%a9u", "MẬT\nKHẨU", "ma\u{323}\u{302}t kha\u{302}\u{309}u"]),
        ] {
            for written in written {
                assert_eq!(hide(secret, &format!("ok  a.test/?k={written}&next=1")), "ok  a.test/?k=•••&next=1", "{secret} in {written}");
            }
        }
        // Too short to be told from a word, and what only looks like one.
        assert_eq!(hide(" a@b ", "a@b a%40b"), "a@b a%40b");
        assert_eq!(hide("P@ssw0rd!", "P%40ssw0rd P%4ssw0rd!"), "P%40ssw0rd P%4ssw0rd!");
    }

    #[test]
    fn a_file_is_looked_at_before_anything_runs() {
        let dir = std::env::temp_dir().join(format!("nyx-flowfile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Store::new(&dir).save("up", &upload(), false).unwrap();
        std::fs::write(dir.join("a.png"), "x").unwrap();
        let key = upload().params[0].key.clone();
        let run = |value: &str| {
            let mut sent = Vec::new();
            let args = ["run".to_string(), "up".into(), format!("{key}={value}")];
            let with = With { store: Store::new(&dir), most: None, input: &mut || Ok(String::new()), cwd: dir.clone() };
            let said = flow(&args, with, &mut |words, _| {
                sent.push(words.to_vec());
                Ok("ok".into())
            });
            (said.unwrap(), sent)
        };
        let (said, sent) = run("b.png");
        assert!(said.starts_with(&format!("error  {key}: ")) && said.ends_with("nothing was run") && sent.is_empty(), "{said}");
        let (said, sent) = run("a.png");
        assert!(said.starts_with("ok  2 steps of up done"), "{said}");
        let order = Order::parse(&sent[1][1]).unwrap();
        assert!(order.files.len() == 1 && order.files[0].is_absolute() && order.files[0].ends_with("a.png"), "{order:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_run_goes_on_after_the_answer_of_the_person() {
        let go = ["run", "login", "--wait", "p2", "--from", "4"];
        let (said, sent) = against(&go, "", None, &["ok", "ok  “Home”", "ok  “Home”"]);
        assert_eq!(said, "ok  “Home”, 1 step of login done\nstep 4  click button “Sign in”: ok");
        assert_eq!(sent[0], ["wait", "p2"]);
        for reply in ["denied  no", "timed-out  no answer yet", "needs-permission p3  submit form", "error  the form changed"] {
            let (said, sent) = against(&go, "", None, &[reply]);
            assert!(said.starts_with(&format!("{reply}\nstep 4: not run")) && sent.len() == 1, "{said}");
        }
        // The last step was asked about: only the end is left.
        let (said, sent) = against(&["run", "login", "--wait", "p2", "--from", "5"], "", None, &["ok", "ok  “Home”"]);
        assert!(said == "ok  the end of login is as it was saved" && sent.len() == 2, "{said}");
    }

    #[test]
    fn the_list_tells_which_flows_say_ok_to_the_page() {
        let mut flow = login();
        flow.steps[3].dialogs = Some(browsing::Dialogs { accept: true, ..browsing::Dialogs::default() });
        let draft = serde_json::to_string(&Draft { flow: flow.clone(), notes: Vec::new() }).unwrap();
        let (said, _) = against(&["save", "again"], "", None, &[&format!("ok\n{draft}")]);
        assert!(said.starts_with("ok  saved again, 4 steps, next, token (secret), email, password (secret), with --accept-dialog\nrun  "), "{said}");
        let dir = std::env::temp_dir().join(format!("nyx-flowlist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Store::new(&dir).save("login", &login(), false).unwrap();
        Store::new(&dir).save("pay", &flow, false).unwrap();
        let said = list(&Store::new(&dir));
        std::fs::remove_dir_all(dir).unwrap();
        let params = "4 steps, next, token (secret), email, password (secret)";
        assert_eq!(said, format!("ok  2 flows\nlogin  {params}\npay  {params}, with --accept-dialog"));
    }

    #[test]
    fn a_step_that_webkit_does_not_do_was_not_begun() {
        let (said, _) = against(&ALL, "", None, &["ok", "ok", "ok", "error  --accept-dialog works in a Chrome page only: in WebKit the person answers what the page asks"]);
        assert!(said.contains("note  step 4 was not begun; once the page is as it should be: nyx web flow run login --from 4"), "{said}");
    }

    #[test]
    fn what_is_saved_is_what_the_page_recorded() {
        let flow = login();
        let draft = serde_json::to_string(&Draft { flow, notes: vec!["look".into()] }).unwrap();
        let (said, sent) = against(&["save", "again", "--last", "3", "--done-text", "Welcome"], "", None, &[&format!("ok\n{draft}"), "ok  there"]);
        assert!(said.starts_with("ok  saved again, 4 steps, next, token (secret), email, password (secret)\nrun  nyx web flow run again next=…") && said.ends_with("note  look"), "{said}");
        assert_eq!(sent[0], ["flow-recorded", "3", "Welcome"]);
        let (said, _) = against(&["save", "again", "--done-text", "Welcome"], "", None, &[&format!("ok\n{draft}"), "timed-out  no"]);
        assert!(said.contains("nothing was saved"), "{said}");
        assert_eq!(against(&["save", "again"], "", None, &["paused  the person has the page"]).0, "paused  the person has the page");
    }
}
