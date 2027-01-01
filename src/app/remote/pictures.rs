//! What a phone does with a picture or a file that it sent (see
//! `crate::remote::uploads`). An agent gets the path of a picture pasted, as it does
//! of a file that is dropped on a terminal, takes that for the picture and puts a
//! label in its prompt. Each path is a paste of its own, as with text around it none
//! is taken for one. Then comes what the person says of it, with the other files mentioned before that (see
//! `uploads::prompt`), and Return: with the checks of a reply (see `requests`) before
//! each of these. A terminal gets the path and no Return.

use std::collections::VecDeque;

use nyx_agents::commands::called;
use nyx_remote::TermInput;

use super::requests::{THEN, refused};
use super::*;
use crate::agents::KEPT;
use crate::agents::commands::in_parts;
use crate::agents::of_kind;
use crate::app::pilot::delivery::deliver;
use crate::pilot::Way;
use crate::pilot::destination::Agent;
use crate::pilot::payload::Payload;
use crate::remote::host::{HANDING, Reply, too_late};
use crate::remote::labels::Labels;
use crate::remote::uploads::{PICTURES_OFF, Sent, prompt};
use crate::setup::shell_word;

/// How long an agent may take to show that it has a picture. One that never does
/// has the path in its prompt, which it can read as well.
const SHOWS: Duration = Duration::from_millis(1_500);
/// How often it is looked whether it does.
const LOOKS: Duration = Duration::from_millis(50);
/// How long the panel says that a picture came, when it is opened after that.
const NEWS: Duration = Duration::from_secs(10 * 60);

const NO_AGENT: &str = "there is no agent in this pane";
const ASKS: &str = "the agent asks something now: answer that first";
pub(super) const ON_ITS_WAY: &str = "something else is on its way to this agent: try again in a moment";

/// Pictures and files on their way to an agent, with what is said of them.
pub(super) struct Handing {
    to: Agent,
    /// What they are, for a refusal: "the picture".
    what: &'static str,
    step: Step,
    /// What is pasted after that, the pictures first.
    rest: VecDeque<Part>,
    /// What the panel says once it is done.
    news: String,
    /// What the prompt of the agent has of it.
    said: String,
    asked: Instant,
    reply: Reply,
}

enum Part {
    Picture(Payload),
    Text(Payload),
}

enum Step {
    /// The agent reads what was pasted. Of a picture with the labels before.
    Reads(Way, Option<Labels>),
    /// It reads the file.
    Shows { before: Labels, until: Instant },
    /// Return is pressed then.
    Return(Instant),
}

/// What is to be done with one.
enum Next {
    Wait(Step, Instant),
    Done(Result<(), String>),
}

impl App {
    /// Whether pictures are on their way to the agent in pane `id`.
    pub(super) fn is_handing(&self, id: u64) -> bool {
        self.remote.handing.iter().any(|handing| handing.to.pane == id)
    }

    pub(super) fn pictures_from_phone(&mut self, id: u64, pictures: Vec<Sent>, text: &str, asked: Instant, reply: Reply) {
        if let Err(why) = self.hand_pictures(id, &pictures, text, asked, &reply) {
            let _ = reply.try_send(Err(why));
        }
    }

    fn hand_pictures(&mut self, id: u64, sent: &[Sent], text: &str, asked: Instant, reply: &Reply) -> Result<(), String> {
        if too_late(asked, HANDING, Instant::now()) {
            return Err(instance::BUSY.into());
        }
        if !self.config.remote.take_pictures {
            return Err(PICTURES_OFF.into());
        }
        // An answer has no room for a picture.
        if self.agents.takes(id)?.is_some() {
            return Err(ASKS.into());
        }
        // A shell would run it.
        let to = self.agent_to_answer(id)?.ok_or(NO_AGENT)?;
        if self.is_on_its_way(id) {
            return Err(ON_ITS_WAY.into());
        }
        self.end_words_to(id);
        let mut rest = parts(of_kind(to.job.kind), sent, text);
        let (news, said) = (news(sent, to.job.kind.program()), said(sent, text));
        let first = rest.pop_front().ok_or("there is no picture")?;
        let step = self.paste_part(to, first)?;
        let what = if sent.iter().all(|sent| sent.file) { "the file" } else { "the picture" };
        self.remote.handing.push(Handing { to, what, step, rest, news, said, asked, reply: reply.clone() });
        if let Some(pane) = self.panes.get(&id) {
            self.redraw(pane.window);
        }
        Ok(())
    }

    fn paste_part(&self, to: Agent, part: Part) -> Result<Step, String> {
        let pane = self.panes.get(&to.pane);
        let (text, labels) = match part {
            Part::Picture(path) => (path, pane.map(|pane| Labels::on(&pane.term.lock().term))),
            Part::Text(text) => (text, None),
        };
        deliver(pane, to, &text, self.went()).map(|way| Step::Reads(way, labels)).map_err(|why| refused(to, why))
    }

    /// Goes on with the pictures that are on their way. When to look again.
    pub(super) fn handing_due(&mut self, now: Instant) -> Option<Instant> {
        let mut soonest = None::<Instant>;
        for mut handing in std::mem::take(&mut self.remote.handing) {
            match self.hand_on(&mut handing, now) {
                Next::Wait(step, at) => {
                    handing.step = step;
                    soonest = Some(soonest.map_or(at, |soonest| soonest.min(at)));
                    self.remote.handing.push(handing);
                }
                Next::Done(done) => {
                    if done.is_ok() {
                        self.agent_got(handing.to.pane, handing.said);
                        self.picture_came(handing.news);
                    }
                    let _ = handing.reply.try_send(done.map_err(|why| format!("{} may be in the prompt of the agent, but was not sent: {why}", handing.what)));
                }
            }
        }
        soonest
    }

    fn hand_on(&mut self, handing: &mut Handing, now: Instant) -> Next {
        let to = handing.to;
        // The phone was told that it did not work, and may send it again.
        if too_late(handing.asked, HANDING, now) {
            return Next::Done(Err("that took too long".into()));
        }
        let end = handing.asked + HANDING;
        let step = std::mem::replace(&mut handing.step, Step::Return(end));
        match step {
            Step::Reads(way, labels) => match (way.came(), labels) {
                (None, labels) => return Next::Wait(Step::Reads(way, labels), end),
                (Some(Err(why)), _) => return Next::Done(Err(refused(to, why))),
                (Some(Ok(())), Some(before)) => return Next::Wait(Step::Shows { before, until: now + SHOWS }, now + LOOKS),
                (Some(Ok(())), None) => {}
            },
            Step::Shows { before, until } => {
                let shows = self.panes.get(&to.pane).is_none_or(|pane| Labels::on(&pane.term.lock().term).more_than(before));
                if !shows && now < until {
                    return Next::Wait(Step::Shows { before, until }, (now + LOOKS).min(until));
                }
            }
            Step::Return(at) if at > now => return Next::Wait(Step::Return(at), at),
            Step::Return(_) => return Next::Done(self.may_go_on(to).and_then(|()| self.press_return(to))),
        }
        match handing.rest.pop_front() {
            None => Next::Wait(Step::Return(now + THEN), now + THEN),
            Some(part) => match self.may_go_on(to).and_then(|()| self.paste_part(to, part)) {
                Ok(step) => Next::Wait(step, end),
                Err(why) => Next::Done(Err(why)),
            },
        }
    }

    /// What comes next would be the answer to what it asks since.
    fn may_go_on(&self, to: Agent) -> Result<(), String> {
        match self.agents.takes(to.pane)? {
            Some(_) => Err("the agent asks something now".into()),
            None => Ok(()),
        }
    }

    pub(super) fn paste_picture(&mut self, id: u64, picture: &Sent, asked: Instant) -> Result<(), String> {
        if self.agents.is_kept(id) {
            return Err(KEPT.into());
        }
        if !self.config.remote.take_pictures {
            return Err(PICTURES_OFF.into());
        }
        self.input_from_phone(id, TermInput::Paste(shell_word(&picture.path)), asked)?;
        self.picture_came(news(std::slice::from_ref(picture), "a terminal"));
        Ok(())
    }

    /// The person at the Mac is to know what came there.
    fn picture_came(&mut self, news: String) {
        self.say(news.clone());
        self.remote.said = Some(news.clone());
        self.remote.news = Some((news, Instant::now()));
        self.show_phones();
    }

    /// The last of that, while it is one to be told of.
    pub(super) fn picture_news(&self) -> Option<String> {
        self.remote.news.as_ref().filter(|(_, at)| at.elapsed() < NEWS).map(|(news, _)| news.clone())
    }
}

/// What is pasted for the agent: each picture by itself, then the other files with
/// what is said of all of them.
fn parts(agent: nyx_agents::Agent, sent: &[Sent], text: &str) -> VecDeque<Part> {
    let (files, pictures): (Vec<&Sent>, Vec<&Sent>) = sent.iter().partition(|sent| sent.file);
    let paths = files.iter().map(|sent| sent.path.as_path());
    let mut parts: VecDeque<Part> = pictures.iter().map(|sent| Part::Picture(Payload::plain(&shell_word(&sent.path)))).collect();
    if called(text).is_some() {
        // It is a command only when nothing is before it.
        let end = if files.is_empty() { " " } else { "\n" };
        let (first, rest) = in_parts(agent, &format!("{}{end}{}", text.trim(), prompt::with_files(paths, "")));
        let words = [Some(first), rest].into_iter().flatten().map(|words| Part::Text(Payload::plain(&words)));
        return words.chain(parts).collect();
    }
    let mut text = prompt::with_files(paths, text.trim());
    // A mention begins a line, not right after the label of a picture.
    if !files.is_empty() && !pictures.is_empty() {
        text.insert(0, '\n');
    }
    let (text, rest) = in_parts(agent, &text);
    let words = [Some(text), rest].into_iter().flatten().map(|words| Payload::plain(&words)).filter(|words| !words.is_empty());
    parts.extend(words.map(Part::Text));
    parts
}

/// The same as the agent writes it down: with a label for each picture.
fn said(sent: &[Sent], text: &str) -> String {
    let (files, pictures): (Vec<&Sent>, Vec<&Sent>) = sent.iter().partition(|sent| sent.file);
    let labels: Vec<String> = (1..=pictures.len()).map(|n| format!("[Image #{n}]")).collect();
    let paths = || files.iter().map(|sent| sent.path.as_path());
    let text = text.trim();
    let words = if called(text).is_some() { format!("{text}\n{}", prompt::with_files(paths(), "")) } else { prompt::with_files(paths(), text) };
    // A mention begins a line.
    let gap = if labels.is_empty() { "" } else if files.is_empty() { " " } else { "\n" };
    format!("{}{gap}{words}", labels.join(" ")).trim().into()
}

/// Such as "Pixel 9 sent a picture to claude · 2.0 MB".
fn news(sent: &[Sent], to: &str) -> String {
    let from = sent.first().map_or("A phone", |sent| sent.from.as_str());
    let files = sent.iter().filter(|sent| sent.file).count();
    let some = |count: usize, one: &str| match count {
        0 => None,
        1 => Some(format!("a {one}")),
        _ => Some(format!("{count} {one}s")),
    };
    let what: Vec<String> = [some(sent.len() - files, "picture"), some(files, "file")].into_iter().flatten().collect();
    format!("{from} sent {} to {to} · {}", what.join(" and "), crate::cli::file_size(sent.iter().map(|sent| sent.bytes).sum()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_came_is_said_with_who_sent_it_and_how_much() {
        let sent = |bytes| Sent { path: "/x.png".into(), from: "Pixel 9".into(), bytes, file: false };
        let file = |bytes| Sent { file: true, ..sent(bytes) };
        assert_eq!(news(&[sent(2_000_000)], "claude"), "Pixel 9 sent a picture to claude · 2.0 MB");
        assert_eq!(news(&[sent(400_000), sent(420_000)], "codex"), "Pixel 9 sent 2 pictures to codex · 820 KB");
        assert_eq!(news(&[file(400_000)], "a terminal"), "Pixel 9 sent a file to a terminal · 400 KB");
        assert_eq!(news(&[sent(1_000_000), file(500_000), file(500_000)], "claude"), "Pixel 9 sent a picture and 2 files to claude · 2.0 MB");
    }

    #[test]
    fn pictures_come_by_themselves_and_files_with_the_text() {
        let sent = |path: &str, file| Sent { path: path.into(), from: String::new(), bytes: 1, file };
        let pasted_for = |agent, sent: &[Sent], text: &str| -> Vec<String> {
            let part = |part| match part {
                Part::Picture(path) => format!("picture {}", path.text()),
                Part::Text(text) => format!("text {}", text.text()),
            };
            parts(agent, sent, text).into_iter().map(part).collect()
        };
        let pasted = |sent: &[Sent], text: &str| pasted_for(nyx_agents::Agent::Claude, sent, text);
        let (one, two, pdf, doc) = (sent("/a.png", false), sent("/b c.png", false), sent("/c.pdf", true), sent("/d.docx", true));
        // As it was before there were files.
        assert_eq!(pasted(&[one.clone(), two.clone()], " Both "), ["picture /a.png", "picture '/b c.png'", "text Both"]);
        assert_eq!(pasted(std::slice::from_ref(&one), ""), ["picture /a.png"]);
        assert_eq!(pasted(&[one, pdf.clone(), two], "Compare\nthem"), ["picture /a.png", "picture '/b c.png'", "text \n@/c.pdf\nCompare\nthem"]);
        assert_eq!(pasted(&[pdf.clone(), doc], "Sum up"), ["text @/c.pdf\n@/d.docx\nSum up"]);
        assert_eq!(pasted(std::slice::from_ref(&pdf), ""), ["text @/c.pdf\n"], "the line ends, so that Return sends it");
        // A command is one only when it comes first.
        let one = sent("/a.png", false);
        assert_eq!(pasted(&[one.clone(), pdf.clone()], " /fix it"), ["text /fix ", "text it\n@/c.pdf\n", "picture /a.png"]);
        assert_eq!(pasted(&[one], "/fix it"), ["text /fix it ", "picture /a.png"]);
        // The menu of the skills of Codex is not left open.
        let skill = |agent| pasted_for(agent, std::slice::from_ref(&pdf), "$tidy-up");
        assert_eq!((skill(nyx_agents::Agent::Codex), skill(nyx_agents::Agent::Claude)), (vec!["text @/c.pdf\n$tidy-up ".into()], vec!["text @/c.pdf\n$tidy-up".into()]));
        assert_eq!(pasted(&[pdf], "/tmp/x is it"), ["text @/c.pdf\n/tmp/x is it"]);
    }

    #[test]
    fn what_was_sent_reads_as_the_agent_writes_it_down() {
        let sent = |path: &str, file| Sent { path: path.into(), from: String::new(), bytes: 1, file };
        let (picture, pdf) = (sent("/a.png", false), sent("/c.pdf", true));
        assert_eq!(said(&[picture.clone(), picture.clone()], " Both "), "[Image #1] [Image #2] Both");
        assert_eq!(said(std::slice::from_ref(&picture), ""), "[Image #1]");
        assert_eq!(said(std::slice::from_ref(&pdf), "Sum up"), "@/c.pdf\nSum up");
        assert_eq!(said(&[picture, pdf], "Compare"), "[Image #1]\n@/c.pdf\nCompare");
    }
}
