//! The part of it that is about the work: evidence, experiments and tasks.

use crate::act::Do;
use crate::evidence::{BodyRef, CheckRun, Evidence, Experiment, Limits, Ran, Seen, Source};
use crate::refs::Ref;
use crate::refusal::Refusal;
use crate::task::Task;
use crate::wire::parse::Call;

impl Call {
    /// The whole text of evidence that is attached. It lies in a file of its
    /// own, and only the first lines are in the log.
    pub fn attached(&self) -> Result<Option<String>, Refusal> {
        let adds = self.verb() == "evidence" && self.args.opt("do")?.as_deref() == Some("add");
        if adds { self.args.opt("text") } else { Ok(None) }
    }

    pub(super) fn evidence(&self, saw: Seen) -> Result<Evidence, Refusal> {
        let a = &self.args;
        let text = self.attached()?.unwrap_or_default();
        let commit = a.opt("commit")?;
        let checks = match (commit, a.flag("passed")?) {
            (Some(commit), Some(passed)) => {
                let files = a.names("files")?;
                Some(CheckRun { commit: commit.as_str().into(), passed, files })
            }
            (_, None) => None,
            (None, _) => return Err(a.verb.wrong("Of checks name the `commit` as well.")),
        };
        let body = BodyRef { hash: crate::canon::hash_text(&text), bytes: text.len() as u64 };
        Ok(Evidence {
            id: Default::default(),
            title: a.text("title")?,
            shows: a.or_empty("shows")?,
            about: a.decisions("about")?,
            from: a.word("source")?.unwrap_or(Source::Command),
            command: a.opt("command")?,
            head: text.clone(),
            body: (!text.is_empty()).then_some(body),
            seen: saw,
            repeats: if a.has("repeats") {
                Some(a.id("repeats", "e")?.as_str().into())
            } else {
                None
            },
            partial: a.is("partial")?,
            private: a.is("private")?,
            checks,
            by: None,
            own_word: false,
            at: 0,
        })
    }

    pub(super) fn experiment(&self) -> Result<Do, Refusal> {
        let a = &self.args;
        let what = a.opt("do")?.unwrap_or_default();
        if what == "draft" {
            let most = |n: Option<u64>, or: u32| n.map_or(or, |n| n.min(1440) as u32);
            return Ok(Do::Draft(Experiment {
                id: Default::default(),
                about: a.needs_decision("about")?.0,
                hypothesis: a.text("hypothesis")?,
                setup: a.or_empty("setup")?,
                command: a.command("command")?,
                collect: a.names("collect")?,
                supports_if: a.text("supports_if")?,
                refutes_if: a.text("refutes_if")?,
                limits: Limits {
                    minutes: most(a.number("minutes")?, 10),
                    threads: most(a.number("threads")?, 0),
                    network: a.is("network")?,
                },
                signed: Default::default(),
                running: None,
                results: Default::default(),
            }));
        }
        let id = || a.id("id", "x").map(|id| id.as_str().into());
        match what.as_str() {
            "sign" => {
                let side = |key: &str| {
                    let odd = format!("`{key}` is {{\"text\":\"…\",\"moves\":true|false}}.");
                    a.whole(key)?.ok_or_else(|| a.verb.wrong(&odd))
                };
                let would = crate::evidence::Would {
                    if_supported: side("if_supported")?,
                    if_refuted: side("if_refuted")?,
                };
                Ok(Do::SignExperiment { id: id()?, would })
            }
            "begin" => Ok(Do::BeginExperiment { id: id()? }),
            "end" => {
                let outcome = a.word("outcome")?;
                let partial = a.is("partial")?;
                let outcome = match outcome {
                    Some(outcome) => outcome,
                    None if partial => crate::evidence::Outcome::Neither,
                    None => {
                        return Err(a
                            .verb
                            .wrong("`outcome` is `supports`, `refutes` or `neither`."));
                    }
                };
                let evidence = a.refs("evidence")?.into_iter().next();
                let evidence = match evidence {
                    None => None,
                    Some(Ref::Evidence(e)) => Some(e),
                    Some(_) => return Err(a.verb.wrong("`evidence` is the name of one, as `e2`.")),
                };
                Ok(Do::EndExperiment { id: id()?, ran: Ran { outcome, evidence, partial } })
            }
            _ => Err(a.verb.wrong("Say `draft`, `sign`, `begin` or `end`.")),
        }
    }

    pub(super) fn task(&self, what: &str) -> Result<Do, Refusal> {
        let a = &self.args;
        match what {
            "add" => {
                let title = match a.opt("title")? {
                    Some(title) => title,
                    None => a.text("text")?,
                };
                let needs = a.ids("needs", "t")?.iter().map(|t| t.as_str().into()).collect();
                return Ok(Do::AddTask(Task {
                    title,
                    owner: a.seat("owner")?,
                    carries_out: a.decisions("carries_out")?,
                    contracts: a.decisions("contracts")?,
                    needs,
                    area: a.names("area")?,
                    done_when: a.names("done_when")?,
                    ..Task::default()
                }));
            }
            "checks" => {
                let checks = a.checks("checks")?;
                return Ok(Do::SetChecks {
                    checks: checks.ok_or_else(|| a.verb.wrong("`checks` is missing."))?,
                });
            }
            _ => {}
        }
        let id = || a.id("task", "t").map(|id| id.as_str().into());
        match what {
            "take" => Ok(Do::Take { task: id()? }),
            "progress" => Ok(Do::Progress { task: id()?, text: a.text("text")? }),
            "area" => {
                let area = match a.list("area")? {
                    Some(area) => area,
                    None => vec![a.text("text")?],
                };
                Ok(Do::Area { task: id()?, area: Some(area), owner: None })
            }
            "done" => Ok(Do::Done { task: id()?, files: a.names("files")? }),
            _ => Err(a.verb.wrong("There is no such thing to do with a task.")),
        }
    }
}
