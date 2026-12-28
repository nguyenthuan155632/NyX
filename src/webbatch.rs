//! `nyx web batch`: several commands of `nyx web` in one. The command line
//! sends one after the other, each as if it had been run alone, so every rule
//! and every prompt is the app's own; what is not sent when one ends with
//! anything but `ok` is never done.

use std::time::{Duration, Instant};

use crate::browsing::{self, Command, More};

/// Most steps of a batch.
pub const MOST: usize = 20;
/// Most characters of a step where a reply names it.
const LABEL: usize = 60;

/// One command of a batch.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// The words after `nyx web`, as the app takes them.
    pub words: Vec<String>,
    /// Its own `--timeout`.
    pub timeout: Option<Duration>,
    /// How replies name it; what it types is left out.
    label: String,
    /// It was asked for the page's text, all of which is told then.
    reads: bool,
}

impl Step {
    /// `given`: the words as they were written, for the replies.
    pub fn new(given: &[String], words: Vec<String>, timeout: Option<Duration>) -> Result<Step, String> {
        if words.first().is_some_and(|w| w == "batch") {
            return Err("a batch takes no other batch".into());
        }
        if words.first().is_some_and(|w| w.starts_with("flow")) {
            return Err("a batch takes no flow".into());
        }
        let (command, more) = browsing::parse_command(&words)?.first();
        let reads = matches!(command, Command::Read(_) | Command::Part(_) | Command::Show(_) | Command::Recognise(_)) || more.reads();
        if let Command::Open(url) = &command
            && browsing::host(&browsing::address(url, browsing::SEARCH)).is_none()
        {
            return Err("only http and https addresses open here".into());
        }
        More::found(more)?;
        Ok(Step { label: label(given, &command), words, timeout, reads })
    }

    /// How long its reply is waited for.
    fn waits(&self) -> Duration {
        self.timeout.unwrap_or_else(|| browsing::waits_for_page(&self.words, None).unwrap_or(crate::cli::WEB_WAIT))
    }
}

fn label(given: &[String], command: &Command) -> String {
    if let Command::Type(id, _) = command {
        return format!("type e{id} …");
    }
    let quoted = |w: &String| if w.is_empty() || w.contains(char::is_whitespace) { format!("\"{w}\"") } else { w.clone() };
    let all = given.iter().map(quoted).collect::<Vec<_>>().join(" ");
    let all: String = all.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    match all.char_indices().nth(LABEL) {
        Some((end, _)) => format!("{}…", &all[..end]),
        None => all,
    }
}

/// The words of `line`, with quotes as a shell takes them; nothing else in it
/// means anything, such as `$` or `*`.
pub fn split(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_ascii_whitespace() => words.extend(word.take()),
            '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next().ok_or("a ' is not closed")? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next().ok_or("a \" is not closed")? {
                        '"' => break,
                        '\\' => match chars.next().ok_or("a \" is not closed")? {
                            c @ ('"' | '\\' | '$' | '`') => word.push(c),
                            '\n' => {}
                            c => word.extend(['\\', c]),
                        },
                        c => word.push(c),
                    }
                }
            }
            '\\' => match chars.next().ok_or("nothing follows the last \\")? {
                '\n' => {}
                c => word.get_or_insert_default().push(c),
            },
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    Ok(words)
}

/// Runs `steps` until one is not answered with `ok`, or `most` is over, and
/// gives the reply of the batch: that of the last step that ran, with what
/// became of each after its first line. `send` runs one and waits for its reply
/// as long as it is told, or as ever; an error when it cannot be sent at all.
pub fn run(steps: &[Step], most: Option<Duration>, mut send: impl FnMut(&Step, Option<Duration>) -> Result<String, String>) -> Result<String, String> {
    let start = Instant::now();
    let mut replies: Vec<String> = Vec::new();
    let mut over = false;
    for step in steps {
        let left = most.map(|most| most.saturating_sub(start.elapsed()));
        over = !replies.is_empty() && left.is_some_and(|left| left.is_zero());
        if over {
            break;
        }
        let timeout = if left.is_some_and(|left| left < step.waits()) { left } else { step.timeout };
        let reply = match send(step, timeout) {
            Ok(reply) => reply.trim_end().to_string(),
            Err(why) if replies.is_empty() => return Err(why),
            Err(why) => format!("error  {why}"),
        };
        let good = word(&reply) == "ok";
        replies.push(reply);
        if !good {
            break;
        }
    }
    let ran = replies.len();
    let last = if over { "timed-out  the time for the batch is over" } else { replies.last().map_or("ok", String::as_str) };
    let (head, rest) = last.split_once('\n').unwrap_or((last, ""));
    // An older prompt was in its way: the last one that was sent is still to do.
    let waits = !over && word(head) == "needs-permission" && browsing::undone(last);
    let mut out = format!("{head}\n");
    for (n, step) in steps.iter().enumerate() {
        let became = match replies.get(n) {
            None => "not run".into(),
            Some(_) if n + 1 == ran && waits => "not run".into(),
            Some(reply) if n + 1 == ran && !over => word(reply).into(),
            Some(reply) => brief(step, reply),
        };
        out.push_str(&format!("step {}  {}: {became}\n", n + 1, step.label));
    }
    out.push_str(rest);
    out.truncate(out.trim_end().len());
    if let Some(prompt) = head.strip_prefix("needs-permission ").and_then(|r| r.split_whitespace().next()) {
        out.push_str(&if waits || ran < steps.len() {
            format!("\nnote  the steps not run never run by themselves; once the person answered: nyx web batch \"wait {prompt}\" and those steps")
        } else {
            format!("\nnote  nyx web wait {prompt} tells what became of step {ran}")
        });
    }
    Ok(out)
}

/// The first word of a reply, which is its result.
fn word(reply: &str) -> &str {
    reply.split_whitespace().next().unwrap_or_default()
}

/// The reply of a step that was not the last: its first line and its notes, and
/// the text of the page when it was asked for that.
fn brief(step: &Step, reply: &str) -> String {
    if step.reads {
        return reply.into();
    }
    let kept = reply.lines().enumerate().filter(|(n, line)| *n == 0 || line.starts_with("note  "));
    kept.map(|(_, line)| line).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(list: &[&str]) -> Vec<Step> {
        list.iter()
            .map(|line| {
                let words = split(line).unwrap();
                Step::new(&words, words.clone(), None).unwrap()
            })
            .collect()
    }

    /// Runs `list` against these replies: what is said, and the steps sent.
    fn against(list: &[&str], most: Option<Duration>, replies: &[&str]) -> (String, Vec<String>) {
        let (mut sent, mut replies) = (Vec::new(), replies.iter());
        let said = run(&steps(list), most, |step, _| {
            sent.push(step.words.join(" "));
            Ok(replies.next().expect("one more was sent").to_string())
        });
        (said.unwrap(), sent)
    }

    #[test]
    fn a_line_is_split_as_a_shell_does_it() {
        for (line, words) in [
            (r#"type e2 "Hà Nội""#, vec!["type", "e2", "Hà Nội"]),
            (r#"  type   e2 'a "b" $c' "#, vec!["type", "e2", r#"a "b" $c"#]),
            (r#"type e2 "a \"b\" \n \\ $x *""#, vec!["type", "e2", r#"a "b" \n \ $x *"#]),
            (r"type e2 a\ b\'c", vec!["type", "e2", "a b'c"]),
            (r#"type e2 """#, vec!["type", "e2", ""]),
            (r#"click e2 --find="3 results"x"#, vec!["click", "e2", "--find=3 resultsx"]),
            ("type e2 'two\nlines'", vec!["type", "e2", "two\nlines"]),
            ("", vec![]),
        ] {
            assert_eq!(split(line).unwrap(), words, "{line}");
        }
        for bad in ["type e2 \"a", "type e2 'a", "type e2 a\\", "it's"] {
            assert!(split(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn what_a_step_reads_is_told_also_when_it_is_recognised() {
        let reads = |line: &str| {
            let words = split(line).unwrap();
            Step::new(&words, words.clone(), None).unwrap().reads
        };
        assert!(reads("read") && reads("read --ocr") && reads("read --ocr e4") && reads("click e4 --read"));
        assert!(reads("read --changes=3") && reads("click e4 --changes=3"));
        assert!(!reads("shot --changes /a.png") && !reads("shot --changes=3 /a.png") && !reads("wait --changed") && !reads("click e4"));
    }

    #[test]
    fn a_step_that_cannot_be_is_known_before() {
        let step = |line: &str| {
            let words = split(line).unwrap();
            Step::new(&words, words.clone(), None)
        };
        for (line, why) in [
            ("batch 'click e1'", "no other batch"),
            ("click", "click needs one reference"),
            ("help", "there is no command"),
            ("result 7", "there is no command"),
            ("", "no command given"),
            ("open file:///etc/hosts", "only http and https"),
            ("click e1 --file /no/such/file", "there is no such file"),
            ("press Return --accept-dialog e5", "comes after the element"),
            ("back --accept-dialog", "go with click, press and type only"),
        ] {
            let e = step(line).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
        assert!(step("open localhost:3000").is_ok());
        assert_eq!(step("click e1 --accept-dialog 'Are you sure?'").unwrap().words, ["click", "e1", "--accept-dialog", "Are you sure?"]);
    }

    #[test]
    fn a_batch_is_answered_as_its_last_step() {
        let list = ["open a.test", "type e2 \"my secret\"", "click e6 --find \"3 results\""];
        let (said, sent) = against(&list, None, &["ok  “A”, 2 references\ne1  link  x\nnote  this page is in WebKit\n", "ok\n", "ok  “B”, 1 match for “3 results”\n3 results\n"]);
        assert_eq!(sent.len(), 3);
        assert_eq!(
            said,
            "ok  “B”, 1 match for “3 results”\nstep 1  open a.test: ok  “A”, 2 references\nnote  this page is in WebKit\n\
             step 2  type e2 …: ok\nstep 3  click e6 --find \"3 results\": ok\n3 results"
        );
        // Text that was asked for on the way is told, as it was given.
        let (said, _) = against(&["read --find x", "click e1"], None, &["ok  1 match for “x”\nx [e1 y]", "ok  “A”"]);
        assert_eq!(said, "ok  “A”\nstep 1  read --find x: ok  1 match for “x”\nx [e1 y]\nstep 2  click e1: ok");
    }

    #[test]
    fn nothing_runs_after_a_step_that_is_not_ok() {
        for reply in ["stale-ref  e3 has left the page; read it again", "paused  the person took over", "timed-out  no answer yet", "denied  no", "loading  x", "resumed  nothing changed", "error  e3 is covered by e9", ""] {
            let (said, sent) = against(&["type e2 a", "click e3", "click e4", "read"], None, &["ok", reply]);
            assert_eq!(sent, ["type e2 a", "click e3"]);
            assert!(said.starts_with(reply), "{said}");
            assert!(said.ends_with("\nstep 3  click e4: not run\nstep 4  read: not run"), "{said}");
        }
        let (said, _) = against(&["type e2 a", "click e3", "read"], None, &["ok", "needs-permission p2  submit form"]);
        assert_eq!(
            said,
            "needs-permission p2  submit form\nstep 1  type e2 …: ok\nstep 2  click e3: needs-permission\nstep 3  read: not run\n\
             note  the steps not run never run by themselves; once the person answered: nyx web batch \"wait p2\" and those steps"
        );
        // NyX went away after the first.
        let mut first = true;
        let said = run(&steps(&["click e1", "click e2"]), None, |_, _| if std::mem::take(&mut first) { Ok("ok".into()) } else { Err("gone".into()) });
        assert!(said.unwrap().starts_with("error  gone\nstep 1  click e1: ok\nstep 2"));
        assert_eq!(run(&steps(&["click e1"]), None, |_, _| Err("gone".into())), Err("gone".into()));
    }

    #[test]
    fn the_time_of_a_batch_is_that_of_all_its_steps() {
        let (said, sent) = against(&["click e1", "click e2"], Some(Duration::ZERO), &["ok  “A”"]);
        assert_eq!(sent, ["click e1"]);
        assert_eq!(said, "timed-out  the time for the batch is over\nstep 1  click e1: ok  “A”\nstep 2  click e2: not run");
        // Each has what it has alone, but no more than is left.
        let mut given = Vec::new();
        let mut list = steps(&["wait --text x", "click e2", "click e3"]);
        list[2].timeout = Some(Duration::from_secs(5));
        run(&list, Some(Duration::from_secs(20)), |_, timeout| {
            given.push(timeout);
            Ok("ok".into())
        })
        .unwrap();
        assert_eq!((given[0], given[2]), (None, Some(Duration::from_secs(5))));
        assert!(given[1].is_some_and(|t| t <= Duration::from_secs(20)));
    }
}
