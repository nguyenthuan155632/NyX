//! What an agent can say, and how. The one list of it: the parser, the help
//! and the answer to `join` are all made from this.

use serde_json::{Value, json};

use crate::refusal::{Code, Refusal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verb {
    pub name: &'static str,
    /// What may stand behind it without a name, in this order.
    pub places: &'static [&'static str],
    /// As a command. Each `--word x` is the field `word` of the JSON.
    pub form: &'static str,
    pub does: &'static str,
}

const fn verb(
    name: &'static str,
    places: &'static [&'static str],
    form: &'static str,
    does: &'static str,
) -> Verb {
    Verb { name, places, form, does }
}

pub const VERBS: &[Verb] = &[
    verb("join", &["code"], "join CODE", "takes the seat you were invited to"),
    verb("brief", &[], "brief", "objective, rules, plan in short and what you have to do"),
    verb("inbox", &[], "inbox --ack PAGE", "what you have not seen yet"),
    verb("wait", &[], "wait --for 25", "the same, and waits some seconds for something"),
    verb(
        "propose",
        &[],
        "propose --json -  with {\"summary\":\"…\",\"claims\":[{\"kind\":\"solution\",\"text\":\"…\",\
         \"why\":\"…\",\"evidence\":[\"src/a.rs:12\"],\"would_change_if\":\"…\"}]}",
        "seals your proposal; once more replaces it until all are open",
    ),
    verb(
        "map",
        &[],
        "map --json -  with {\"map\":[{\"mine\":\"b.1\",\"theirs\":\"a.2\",\
         \"is\":\"same|part|conflicts\",\"title\":\"…\"}]}",
        "how the claims of the other stand to yours",
    ),
    verb(
        "answer",
        &["envelope"],
        "answer s3 --choice … --why …  (the question says which fields it takes)",
        "a sealed answer to what you were asked",
    ),
    verb(
        "say",
        &["decision", "text"],
        "say d3 \"…\" --kind counter --brings evidence --cites e2 --re i31",
        "a turn about a point, or without one in the open talk",
    ),
    verb(
        "stand",
        &["decision", "say"],
        "stand d3@2#9f2c41 agree|object|abstain --why … --concern … --because e2",
        "signs one wording",
    ),
    verb(
        "raise",
        &["decision"],
        "raise --title … --text … --from m12  or  raise d3 --why …",
        "a new point, or reopens one; with `into` splits it, with `by` puts another in its place",
    ),
    verb(
        "recall",
        &["words"],
        "recall \"polling\" --file src/app.rs",
        "what the project decided before, if the person allowed it",
    ),
    verb("branches", &[], "branches", "which branches of the discussion there are"),
    verb("reword", &["decision", "text"], "reword d3@2#9f2c41 \"…\"", "a new wording"),
    verb(
        "evidence",
        &["do", "id"],
        "evidence add --title … --shows … --about d3 --command … --text …  or  evidence show e2",
        "attaches evidence, or reads it",
    ),
    verb(
        "experiment",
        &["do", "id"],
        "experiment draft --about d3 --hypothesis … --command … --supports-if … --refutes-if …, \
         experiment sign x1 --json -  with {\"if_supported\":{\"text\":\"…\",\"moves\":true},\
         \"if_refuted\":{\"text\":\"…\",\"moves\":false}}, experiment begin x1, \
         experiment end x1 --outcome supports|refutes|neither --evidence e2",
        "a test that all agree on before its result is known",
    ),
    verb(
        "task",
        &["do", "task", "text"],
        "task list, task take t2, task progress t2 \"…\", task area t2 --area src/x, \
         task done t2 --files src/x.rs, task add --title …, task checks --checks \"cargo test\"",
        "your own work",
    ),
    verb(
        "contract",
        &["do", "decision", "text"],
        "contract change c1 --text … --why … --files … --shape …",
        "changes what several tasks use; all sign it again",
    ),
    verb("ask", &["text"], "ask \"…\" --about d3", "a question for the person only"),
    verb(
        "read",
        &["id"],
        "read d3  or  read d3@1, d3.7, a.4, e2, t1, i31, plan",
        "anything that is published, in full",
    ),
    verb("status", &[], "status", "phase, who is where, and what is left"),
    verb("leave", &[], "leave", "gives your seat up"),
    verb("help", &["about"], "help stand", "how a verb is used"),
];

/// Acts of the person. They have no form here: who sends one is told so.
const PERSON: [&str; 22] = [
    "approve", "reveal", "open", "pause", "resume", "land", "fork", "import", "merge", "rule",
    "decide", "overrule", "confirm", "close", "invite", "detach", "replace", "freeze", "policy",
    "budget", "wake", "publish",
];

/// What someone may mean by another word.
const MEANT: [(&str, &str); 9] = [
    ("vote", "stand"),
    ("agree", "stand"),
    ("object", "stand"),
    ("sign", "stand"),
    ("reply", "say"),
    ("discuss", "say"),
    ("complete", "task done"),
    ("show", "read"),
    ("list", "status"),
];

impl Verb {
    pub fn named(name: &str) -> Result<&'static Self, Refusal> {
        if let Some(verb) = VERBS.iter().find(|v| v.name == name) {
            return Ok(verb);
        }
        if PERSON.contains(&name) {
            return Err(Refusal::new(
                Code::NeedsPerson,
                "Only the person does that, in the window or on the phone. Ask for it with `ask`.",
            ));
        }
        let say = match MEANT.iter().find(|(word, _)| *word == name) {
            Some((_, verb)) => format!("There is no such verb. You may mean `{verb}`."),
            None => "There is no such verb. These are all there are.".to_owned(),
        };
        let verbs: Vec<&str> = VERBS.iter().map(|v| v.name).collect();
        Err(Refusal::new(Code::WrongUse, say).now(json!({ "verbs": verbs })))
    }

    /// Wrong use, with the right form.
    pub fn wrong(&self, why: &str) -> Refusal {
        let say = format!("{why} Write it as: nyx council {}", self.form);
        Refusal::new(Code::WrongUse, say)
    }

    fn json(&self) -> Value {
        json!({ "verb": self.name, "form": self.form, "does": self.does })
    }
}

/// The answer to `help`, `--help` and to nothing at all.
pub fn help(about: Option<&str>) -> Result<Value, Refusal> {
    if let Some(name) = about {
        let verb = Verb::named(name)?;
        return Ok(json!({ "ok": true, "help": verb.json() }));
    }
    let all: Vec<Value> = VERBS.iter().map(Verb::json).collect();
    Ok(json!({
        "ok": true,
        "say": "Call it as `nyx council VERB`, or the tool `council` with {\"verb\":\"VERB\", …}. \
                Longer bodies: `--json -` and JSON on stdin. Everything takes `--branch`, `--ack \
                PAGE` and `--op`.",
        "help": all,
    }))
}
