//! A message of an agent, and the act it comes to. No act of the person can
//! come out of here: there is no verb that makes one.

use serde_json::{Map, Value};

use crate::act::{Act, Do, Links, Point, Signature, Words, named};
use crate::claim::Proposal;
use crate::decision::{Contract, Wording};
use crate::envelope::{Answer, Asked};
use crate::evidence::Seen;
use crate::ids::{BranchId, EnvelopeId, OpId, PageId, Seq, TurnId, is_numbered};
use crate::inbox::What;
use crate::limits::{MAX_EVIDENCE, MAX_MESSAGE};
use crate::refusal::{Code, Refusal, no};
use crate::seat::Occupant;
use crate::stance::{Concern, Say};
use crate::turn::TurnKind;
use crate::visible::Visible;
use crate::wire::args::Args;
use crate::wire::verbs::Verb;

/// A message, before it is known what its words mean here.
#[derive(Clone, Debug)]
pub struct Call {
    pub args: Args,
    pub ack: Option<PageId>,
    pub op: Option<OpId>,
    pub again: bool,
    pub branch: Option<BranchId>,
    /// The number of the last event that the sender knew.
    pub base: Option<Seq>,
}

/// What a call comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum Ask {
    Do(Do),
    Look(Look),
}

/// What only reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    Help(Option<String>),
    Brief,
    Status,
    Branches,
    Tasks,
    Thing(String),
    Recall {
        words: String,
        files: Vec<String>,
    },
    /// The seat is taken already, and its binding is answered once more.
    Joined,
}

/// Reads the bytes of a message. They are counted before anything else.
pub fn read(bytes: &[u8]) -> Result<Value, Refusal> {
    let large = |max: usize| no(Code::TooLarge, format!("A message has at most {max} bytes."));
    if bytes.len() > MAX_EVIDENCE + MAX_MESSAGE {
        return large(MAX_MESSAGE);
    }
    let Ok(mut value) = serde_json::from_slice::<Value>(bytes) else {
        return no(Code::WrongUse, "That is no JSON.");
    };
    let is_evidence = value["verb"].as_str().is_some_and(|v| v.trim().starts_with("evidence"));
    if bytes.len() > MAX_MESSAGE && !is_evidence {
        return large(MAX_MESSAGE);
    }
    crate::guard::clean(&mut value);
    Ok(value)
}

impl Call {
    pub fn parse(body: &Value) -> Result<Self, Refusal> {
        let Value::Object(body) = body else {
            return no(Code::WrongUse, "A message is one JSON object with a `verb`.");
        };
        let mut map: Map<String, Value> = body.clone();
        let given = map.remove("verb");
        let given = given.as_ref().and_then(Value::as_str).unwrap_or("help");
        let mut words = given.split_whitespace();
        let first = words.next().unwrap_or("help").trim_start_matches('-').to_lowercase();
        let first = if first == "h" { "help".to_owned() } else { first };
        let verb = Verb::named(&first)?;
        // Words without a name, from a command or behind the verb.
        let mut plain: Vec<Value> = words.map(Value::from).collect();
        match map.remove("args") {
            Some(Value::Array(more)) => plain.extend(more),
            Some(Value::String(one)) => plain.push(one.into()),
            _ => {}
        }
        let asks = |v: &Value| matches!(v.as_str(), Some("--help" | "-h"));
        if plain.iter().any(asks) {
            map.insert("help".to_owned(), true.into());
            plain.clear();
        }
        for (i, value) in plain.into_iter().enumerate() {
            let is_name = value.as_str().is_some_and(|t| named(t).is_some());
            // `say "…"` is a word in the open talk.
            let shift = verb.name == "say" && i == 0 && !is_name;
            let Some(key) = verb.places.get(if shift { 1 } else { i }) else {
                return Err(verb.wrong("There is one word too many; quote what belongs together."));
            };
            map.entry(*key).or_insert(value);
        }
        let args = Args { verb, map };
        if verb.name != "help" && args.is("help")? {
            let about = Map::from_iter([("about".to_owned(), verb.name.into())]);
            let verb = Verb::named("help")?;
            let args = Args { verb, map: about };
            return Ok(Self { args, ack: None, op: None, again: false, branch: None, base: None });
        }
        let form = |text: &String| {
            text.len() <= 40 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        };
        Ok(Self {
            ack: args.opt("ack")?.filter(form).map(PageId),
            op: args.opt("op")?.map(OpId),
            again: args.is("again")?,
            branch: args.opt("branch")?.map(BranchId),
            base: args.number("base")?,
            args,
        })
    }

    pub fn verb(&self) -> &'static str {
        self.args.verb.name
    }

    /// If the file of the memory has to be read for the answer.
    pub fn needs_memory(&self) -> bool {
        self.verb() == "recall"
    }

    /// How many seconds it wants to wait, at most 25 by what clients allow.
    pub fn waits(&self) -> Result<Option<u64>, Refusal> {
        if self.verb() != "wait" {
            return Ok(None);
        }
        Ok(Some(self.args.number("for")?.unwrap_or(25).min(crate::wire::WAIT_MAX)))
    }

    pub fn act(&self, what: Do, branch: &BranchId) -> Act {
        Act { branch: branch.clone(), op: self.op.clone(), again: self.again, made: None, what }
    }

    /// What it means, for who sees `seen`. None: it has no seat.
    pub fn ask(
        &self,
        seen: Option<&Visible<'_>>,
        occupant: Option<&Occupant>,
        saw: Seen,
    ) -> Result<Ask, Refusal> {
        let a = &self.args;
        if a.verb.name == "help" {
            return Ok(Ask::Look(Look::Help(a.opt("about")?)));
        }
        if a.verb.name == "join" {
            return match (a.opt("code")?, occupant) {
                (Some(code), Some(who)) => Ok(Ask::Do(Do::Join { code, occupant: who.clone() })),
                (None, _) if seen.is_some() => Ok(Ask::Look(Look::Joined)),
                (None, _) => Err(a.verb.wrong("The code is in your invitation.")),
                _ => no(Code::NotYou, "NyX cannot tell which session this is."),
            };
        }
        let Some(seen) = seen else {
            return no(
                Code::NotMember,
                "This session has no seat here. Join with your code first.",
            );
        };
        let what = match a.verb.name {
            "brief" => return Ok(Ask::Look(Look::Brief)),
            "status" => return Ok(Ask::Look(Look::Status)),
            "branches" => return Ok(Ask::Look(Look::Branches)),
            "read" => {
                let id = a.opt("id")?.filter(|t| !t.trim().is_empty());
                return Ok(Ask::Look(id.map_or(Look::Brief, Look::Thing)));
            }
            "recall" => {
                let files = [a.names("file")?, a.names("files")?].concat();
                let words = a.or_empty("words")?;
                if words.trim().is_empty() && files.is_empty() {
                    return Err(a.verb.wrong("Say what you look for."));
                }
                return Ok(Ask::Look(Look::Recall { words, files }));
            }
            "inbox" | "wait" => Do::Inbox { ack: None },
            "leave" => Do::Leave,
            "ask" => Do::Ask { text: a.text("text")?, about: a.decision("about")?.map(|d| d.0) },
            "propose" => self.propose(seen)?,
            "map" => {
                let map = if a.has("map") { a.whole("map")? } else { a.whole("relations")? };
                let map = map.ok_or_else(|| a.verb.wrong("`map` is missing."))?;
                Do::Seal {
                    envelope: self.envelope(seen, Asked::Map)?,
                    answer: Some(Answer::Map(map)),
                }
            }
            "answer" => self.answer(seen)?,
            "say" => Do::Say(self.say(seen)?),
            "stand" => self.stand()?,
            "raise" => self.raise()?,
            "reword" => self.reword()?,
            "evidence" => match a.opt("do")?.as_deref() {
                Some("add") => Do::Attach(self.evidence(saw)?),
                Some("show") => return Ok(Ask::Look(Look::Thing(a.id("id", "e")?))),
                _ => return Err(a.verb.wrong("Say `add` or `show`.")),
            },
            "experiment" => self.experiment()?,
            "task" => match a.opt("do")?.as_deref() {
                Some("list") | None => return Ok(Ask::Look(Look::Tasks)),
                Some(what) => self.task(what)?,
            },
            "contract" => {
                if a.opt("do")?.as_deref() != Some("change") {
                    return Err(a.verb.wrong("Say `change`."));
                }
                let (decision, _) = a.needs_decision("decision")?;
                let old = seen.decision(decision.as_str()).and_then(|d| d.now());
                let old = old.and_then(|r| r.wording.contract.clone()).unwrap_or_default();
                let mut wording = self.wording()?;
                wording.contract = Some(self.contract(old)?);
                Do::ChangeContract { decision, wording, why: a.text("why")? }
            }
            _ => return no(Code::WrongUse, "There is no such verb."),
        };
        Ok(Ask::Do(what))
    }

    /// The envelope that is named, or the one of this kind that waits.
    fn envelope(&self, seen: &Visible<'_>, asks: Asked) -> Result<EnvelopeId, Refusal> {
        if self.args.has("envelope") {
            return Ok(EnvelopeId(self.args.id("envelope", "s")?));
        }
        let all: Vec<_> = seen.envelopes().filter(|e| e.asks == asks && !e.dropped).collect();
        let mine = seen.seat();
        let waits = all.iter().rev().find(|e| e.is_closed());
        // One that is open takes a proposal that comes late.
        let late = all.iter().rev().find(|e| mine.is_some_and(|m| e.from.contains(&m)));
        waits.or(late).map(|e| e.id.clone()).ok_or_else(|| {
            Refusal::new(Code::Unknown, "Nothing like this is asked of you now. Look at `inbox`.")
        })
    }

    fn propose(&self, seen: &Visible<'_>) -> Result<Do, Refusal> {
        let a = &self.args;
        let envelope = self.envelope(seen, Asked::Proposal)?;
        if a.is("confirm")? {
            return Ok(Do::Seal { envelope, answer: None });
        }
        Ok(Do::Seal { envelope, answer: Some(Answer::Proposal(self.proposal()?)) })
    }

    fn proposal(&self) -> Result<Proposal, Refusal> {
        let a = &self.args;
        let claims = a.whole("claims")?;
        let claims = claims.ok_or_else(|| a.verb.wrong("`claims` is missing."))?;
        let mut p = Proposal {
            objective: a.number("objective")?.unwrap_or(0).try_into().unwrap_or(u32::MAX),
            summary: a.or_empty("summary")?,
            claims,
            validate: a.names("validate")?,
            questions: a.names("questions")?,
        };
        // Names are given when it opens.
        p.claims.iter_mut().for_each(|c| c.id = Default::default());
        Ok(p)
    }

    fn answer(&self, seen: &Visible<'_>) -> Result<Do, Refusal> {
        let a = &self.args;
        let id = EnvelopeId(a.id("envelope", "s")?);
        let found = seen.envelope(id.as_str());
        let Some(asks) = found.map(|e| e.asks) else {
            return no(Code::Unknown, "Nothing is asked of you under this name. Look at `inbox`.");
        };
        if a.is("confirm")? {
            return Ok(Do::Seal { envelope: id, answer: None });
        }
        let yes_or_no = |key: &str| {
            a.flag(key)?.ok_or_else(|| a.verb.wrong(&format!("`{key}` is `true` or `false`.")))
        };
        let why = || a.or_empty("why");
        let answer = match asks {
            Asked::Proposal => Answer::Proposal(self.proposal()?),
            Asked::Map => {
                let map = a.whole("map")?;
                Answer::Map(map.ok_or_else(|| a.verb.wrong("`map` is missing."))?)
            }
            Asked::Opinion => Answer::Opinion {
                choice: match a.opt("choice")? {
                    Some(choice) => choice,
                    None => a.text("say")?,
                },
                why: why()?,
                confidence: a.word("confidence")?,
                say: if a.has("say") { Some(self.stance()?) } else { None },
                reason: a.word("reason")?,
                because: a.refs("because")?,
            },
            Asked::Reconsider => Answer::Reconsider { same: yes_or_no("same")?, why: why()? },
            Asked::Split => {
                let pieces = a.whole("tasks")?;
                Answer::Split(pieces.ok_or_else(|| a.verb.wrong("`tasks` is missing."))?)
            }
            Asked::Review => Answer::Review { text: a.text("text")? },
            Asked::Position => Answer::Position {
                text: a.text("text")?,
                evidence: a.refs("evidence")?.into_iter().next(),
                would_change_if: a.or_empty("would_change_if")?,
                if_wrong: a.or_empty("if_wrong")?,
            },
            Asked::Fair => Answer::Fair { fair: yes_or_no("fair")?, why: why()? },
            Asked::Objection => Answer::Objection { text: a.text("text")? },
            Asked::Whose => Answer::Whose { task: a.id("task", "t")?.as_str().into(), why: why()? },
            Asked::Challenge => Answer::Found { text: a.opt("text")? },
            Asked::Sides => {
                return no(Code::WrongUse, "That is said in a turn that all can read: `say`.");
            }
            Asked::Judgement => {
                return no(Code::NeedsPerson, "Only the person judges that.");
            }
        };
        Ok(Do::Seal { envelope: id, answer: Some(answer) })
    }

    /// The item or the turn that is answered, and what that was about.
    fn answered(&self, seen: &Visible<'_>) -> Result<(Option<TurnId>, Option<String>), Refusal> {
        let Some(re) = self.args.opt("re")? else { return Ok((None, None)) };
        let about = |t: &str| seen.turn(t).and_then(|t| t.about.as_ref()).map(|d| d.0.clone());
        let item = seen.inbox().and_then(|i| i.item(&re.as_str().into()));
        match item.filter(|i| seen.may_get(i)).map(|i| &i.what) {
            Some(What::Turn(t)) => Ok((Some(t.clone()), about(t.as_str()))),
            Some(other) => Ok((None, other.decision().map(|d| d.0.clone()))),
            None if seen.turn(&re).is_some() => Ok((Some(TurnId(re.clone())), about(&re))),
            None => {
                no(Code::Unknown, "`re` names an item of your inbox or a turn, as `i31` or `d3.7`.")
            }
        }
    }

    fn say(&self, seen: &Visible<'_>) -> Result<Words, Refusal> {
        let a = &self.args;
        let text = a.text("text")?;
        let (re, about) = self.answered(seen)?;
        let named = a.decision("decision")?.map(|d| d.0);
        let kind = a.word("kind")?.unwrap_or(TurnKind::Talk);
        Ok(Words {
            about: named.or(about.map(crate::DecisionId)),
            kind,
            to: a.seat("to")?,
            re,
            text,
            cites: a.refs("cites")?,
            brings: a.word("brings")?.unwrap_or_default(),
        })
    }

    fn stance(&self) -> Result<Say, Refusal> {
        let a = &self.args;
        let concern = a.opt("concern")?;
        let text = a.text("say")?;
        Ok(match (text.trim(), concern) {
            ("agree" | "agree_but", Some(text)) => {
                let becomes = a.word("becomes")?.unwrap_or_default();
                Say::AgreeBut { concern: Concern { text, becomes } }
            }
            ("agree", None) => Say::Agree,
            ("object", None) => Say::Object { last: a.is("final")? },
            ("abstain", None) => Say::Abstain,
            ("object" | "abstain", Some(_)) => {
                return Err(a.verb.wrong("A concern is for `agree`. An objection has a `why`."));
            }
            _ => return Err(a.verb.wrong("Say `agree`, `object` or `abstain`.")),
        })
    }

    fn stand(&self) -> Result<Do, Refusal> {
        let a = &self.args;
        let (decision, revision) = a.needs_decision("decision")?;
        let signature = Signature {
            say: self.stance()?,
            why: a.or_empty("why")?,
            because: a.refs("because")?,
            reason: a.word("reason")?,
            confidence: a.word("confidence")?,
        };
        Ok(Do::Stand { decision, revision, signature })
    }

    fn contract(&self, old: Contract) -> Result<Contract, Refusal> {
        let a = &self.args;
        let check = a.checks("check")?.and_then(|c| c.into_iter().next());
        Ok(Contract {
            files: a.list("files")?.unwrap_or(old.files),
            shape: a.opt("shape")?.unwrap_or(old.shape),
            check: check.or(old.check),
        })
    }

    fn wording(&self) -> Result<Wording, Refusal> {
        let a = &self.args;
        let contract = match a.whole::<Contract>("contract")? {
            Some(contract) => Some(contract),
            None if a.has("shape") || a.has("files") => Some(self.contract(Contract::default())?),
            None => None,
        };
        Ok(Wording { text: a.text("text")?, met: a.opt("met")?, contract })
    }

    fn reword(&self) -> Result<Do, Refusal> {
        let a = &self.args;
        let (decision, revision) = a.needs_decision("decision")?;
        Ok(Do::Reword {
            decision,
            revision,
            wording: self.wording()?,
            title: a.opt("title")?,
            parents: a.names("from")?,
            idea: a.whole("idea")?,
        })
    }

    fn raise(&self) -> Result<Do, Refusal> {
        let a = &self.args;
        let Some((decision, _)) = a.decision("decision")? else {
            let turns = a.names("from")?.into_iter().map(TurnId).collect();
            let wording = if a.has("text") { Some(self.wording()?) } else { None };
            return Ok(Do::Add(Point {
                title: a.text("title")?,
                wording,
                rests_on: a.decisions("rests_on")?,
                turns,
                parents: Vec::new(),
            }));
        };
        if let Some((by, _)) = a.decision("by")? {
            return Ok(Do::ReplaceBy { decision, by });
        }
        if let Some(into) = a.whole("into")? {
            return Ok(Do::Split { decision, into });
        }
        if a.has("rests_on") || a.has("wires") {
            let rests_on = if a.has("rests_on") { Some(a.decisions("rests_on")?) } else { None };
            let links = Links { rests_on, wires: a.whole("wires")?, ..Links::default() };
            return Ok(Do::Link { decision, links });
        }
        Ok(Do::Reopen { decision, why: a.text("why")?, refs: a.refs("because")? })
    }
}

/// Which thing `read` means, and which wording of it: `d3@1#77ab01` as well.
pub fn thing(text: &str) -> (String, Option<crate::Rev>) {
    let text = text.trim();
    if let Some((id, rev)) = named(text) {
        let any = rev.n.is_some() || rev.hash.is_some();
        return (id.0, any.then_some(rev));
    }
    let low = text.to_lowercase();
    // A page names a turn or a claim with more behind it at times.
    let id = low.split(['@', '#']).next().unwrap_or("").to_owned();
    (if is_numbered(&id, "ietxswm") { id } else { low }, None)
}
