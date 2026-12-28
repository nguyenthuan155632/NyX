//! What a step of an agent answers when the page asks something in an alert, a
//! confirm or a prompt. That is Cancel, unless the step itself says OK.

use serde::{Deserialize, Serialize};

use super::*;
use crate::webview::browser::Answer as Says;
use crate::webview::composed;

/// The commands that can say what is answered.
const ASKED: [&str; 3] = ["click", "press", "type"];
const ACCEPT: &str = "--accept-dialog";
const ANSWER: &str = "--dialog-answer";

/// What a step says to the dialogs that open while it is under way.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dialogs {
    /// OK to what the page asks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub accept: bool,
    /// Only when this is in its message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<String>,
    /// What is entered in a prompt, which is OK for that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

/// Whether the word `next`, which follows `flag`, is the text of that. The text
/// of the one can be left out, so what looks like an option is none.
pub(super) fn takes(flag: &str, next: Option<&String>) -> bool {
    match flag {
        ACCEPT => next.is_some_and(|word| !word.starts_with("--")),
        flag => flag == ANSWER,
    }
}

/// Whether `word` is one of the two options, with its text in it or not.
pub(super) fn is_option(word: &str) -> bool {
    [ACCEPT, ANSWER].contains(&word.split_once('=').map_or(word, |(name, _)| name))
}

/// Whether `verb` can have them.
pub(super) fn can_ask(verb: &str) -> bool {
    ASKED.contains(&verb)
}

impl Dialogs {
    /// Adds the option `name` of the command `verb`. `given`: the text after its
    /// `=`; `next`: that in the word after it.
    ///
    /// An option in the wrong place could take the element for its text, and
    /// leave a key to go where the focus is: that is refused.
    pub(super) fn option(dialogs: Option<Dialogs>, verb: &str, name: &str, given: Option<String>, next: Option<String>) -> Result<Dialogs, String> {
        if !can_ask(verb) {
            return Err(format!("{ACCEPT} and {ANSWER} go with click, press and type only"));
        }
        if let Some(word) = next.as_deref().filter(|word| numbered(word, 'e').is_some()) {
            return Err(format!("{name} comes after the element it is for; when {word} is its text, write {name}={word}"));
        }
        if let Some(word) = next.as_deref().filter(|word| word.starts_with("--")) {
            return Err(format!("{name} needs its text, in quotes; when {word} is that, write {name}={word}"));
        }
        let mut dialogs = dialogs.unwrap_or_default();
        let text = given.or(next);
        if text.as_ref().is_some_and(|text| text.chars().count() > webflow::MOST_TEXT || text.contains(char::is_control)) {
            return Err(format!("{name} takes up to {} characters in one line", webflow::MOST_TEXT));
        }
        if name == ACCEPT {
            // An empty one is a mistake, such as a variable that is not set: it
            // would be in every message.
            if text.as_ref().is_some_and(|text| tidy(text).is_empty()) {
                return Err(format!("the text of {ACCEPT} is empty; leave it out to say OK to all that this step is asked"));
            }
            if std::mem::replace(&mut dialogs.accept, true) {
                return Err(format!("{ACCEPT} goes with a command once"));
            }
            dialogs.only = text;
        } else {
            let text = text.ok_or_else(|| format!("{ANSWER} needs the text to enter, in quotes"))?;
            if dialogs.answer.replace(text).is_some() {
                return Err(format!("{ANSWER} goes with a command once"));
            }
        }
        Ok(dialogs)
    }

    /// Whether it says something, and only what it can say.
    pub fn check(&self) -> Result<(), String> {
        let empty = self.only.as_ref().is_some_and(|text| tidy(text).is_empty());
        if empty || !self.accept && (self.only.is_some() || self.answer.is_none()) { Err("what it says to a dialog is not right".into()) } else { Ok(()) }
    }

    /// The texts in it that may name parameters of a flow.
    pub fn texts(&mut self) -> impl Iterator<Item = &mut String> {
        self.only.iter_mut().chain(&mut self.answer)
    }

    /// `--accept-dialog and --dialog-answer`
    pub fn names(&self) -> String {
        let names = [self.accept.then_some(ACCEPT), self.answer.as_ref().map(|_| ANSWER)];
        names.into_iter().flatten().collect::<Vec<_>>().join(" and ")
    }

    /// `--accept-dialog “Sure?” --dialog-answer “abc”`
    pub fn words(&self) -> String {
        let with = |name: &str, text: Option<&String>| text.map_or(name.to_string(), |text| format!("{name} {}", quoted(text)));
        let words = [self.accept.then(|| with(ACCEPT, self.only.as_ref())), self.answer.as_ref().map(|text| with(ANSWER, Some(text)))];
        words.into_iter().flatten().collect::<Vec<_>>().join(" ")
    }

    /// What is answered to a dialog of `kind` with this `message`, or the text
    /// that is not in it. `default`: what a prompt has in its field.
    fn says(&self, kind: Dialog, message: &str, default: &str) -> Result<Says, &str> {
        // An alert asks nothing.
        let asks = matches!(kind, Dialog::Confirm | Dialog::Prompt);
        if let Some(only) = self.only.as_deref().filter(|_| asks)
            && !tidy(&composed(message)).contains(&tidy(&composed(only)))
        {
            return Err(only);
        }
        Ok(match (kind, &self.answer) {
            (Dialog::Prompt, Some(text)) => Says::Text(text.clone()),
            (Dialog::Prompt, None) if self.accept => Says::Text(default.into()),
            (Dialog::Confirm, _) if self.accept => Says::Ok,
            _ => Says::Cancel,
        })
    }

    /// Why it does nothing in a page where the person answers.
    pub(super) fn not_here(&self) -> String {
        let both = self.accept && self.answer.is_some();
        format!("error  {} {} {ONLY_CHROME}", self.names(), if both { "work" } else { "works" })
    }
}

/// How that ends.
pub(super) const ONLY_CHROME: &str = "in a Chrome page only: in WebKit the person answers what the page asks";

impl Page {
    /// The page says or asks `says` in a dialog of `kind`, which holds it up
    /// until it is answered: what is answered at once, where the person is asked
    /// nothing and an agent drives. The agent hears of it. That is Cancel unless
    /// the step under way says OK. `None`: the person is to answer.
    pub fn answers(&mut self, kind: Dialog, says: &str, default: &str, now: Instant) -> Option<(Says, Vec<Effect>)> {
        if !self.free() || !matches!(self.driver, Driver::Agent(_)) || kind == Dialog::Leave {
            return None;
        }
        let shown = quoted(&tidy(says).chars().take(MOST_DIALOG).collect::<String>());
        // Only from when it reached the page: what that asks before is not its
        // doing.
        let step = self.job.as_ref().filter(|job| !self.theirs && job.begun()).and_then(|job| job.dialogs.as_ref());
        let said = step.map_or(Ok(Says::Cancel), |dialogs| dialogs.says(kind, says, default));
        let lacks = said.as_ref().err().map(|only| format!("the page asked {shown}, which does not have {} in it; cancelled", awaited(only)));
        let answer = said.unwrap_or(Says::Cancel);
        let (note, told) = match (kind, &answer) {
            (Dialog::Alert, _) => ("closed", format!("the page said {shown}")),
            (_, Says::Cancel) => ("answered Cancel", format!("the page asked {shown}; cancelled")),
            _ => ("answered OK", format!("the page asked {shown}; answered OK")),
        };
        self.write(Verb::Ask, shown, note);
        // The first is what the step is answered with, so it is no note.
        if !lacks.is_some_and(|lacks| self.goes_wrong(lacks, now)) && !self.theirs {
            if self.asks.len() >= TOLD {
                self.asks.pop_front();
            }
            self.asks.push_back(told);
        }
        Some((answer, self.settle(vec![Effect::Redraw], now)))
    }

    /// The step under way was asked something it says no OK to, as `lacks`
    /// tells: whether that is the first.
    fn goes_wrong(&mut self, lacks: String, now: Instant) -> bool {
        let Some(job) = &mut self.job else { return false };
        // What it was to lead to does not come, so it is not waited for.
        job.expects = None;
        let first = job.wrong.is_none();
        job.wrong.get_or_insert(lacks);
        if job.stage == Stage::Expect {
            self.watching = None;
            self.settles(now);
        }
        first
    }

    /// Adds what the page said and asked to a reply, right after its first line:
    /// after the text of a page nobody would see it who reads the start of that.
    pub(super) fn tell_asked(&mut self, text: &mut String) {
        let notes: String = std::mem::take(&mut self.asks).iter().map(|asked| format!("\nnote  {asked}")).collect();
        text.insert_str(text.find('\n').unwrap_or(text.len()), &notes);
    }

    /// The same for one that is cut off, with what it said no OK to.
    pub(super) fn tell_cut(&mut self, job: &Job, text: &mut String) {
        self.asks.extend(job.wrong.clone());
        self.tell_asked(text);
    }
}

/// The reply of a step that was asked something it did not say OK to: `wrong`
/// says what, and `text` is what it would have been answered with.
pub(super) fn wronged(wrong: &str, text: &str) -> String {
    let (head, rest) = text.split_once('\n').unwrap_or((text, ""));
    let head = if head.split_whitespace().next() == Some("ok") { String::new() } else { format!("\nnote  {}", tidy(head)) };
    let notes: String = rest.lines().filter(|line| line.starts_with("note  ")).map(|line| format!("\n{line}")).collect();
    format!("error  {wrong}{head}{notes}")
}
