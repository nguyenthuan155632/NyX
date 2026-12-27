//! The subagents of one conversation, as a phone is told of them: what the
//! transcript says of each, and what is known beside it. The hooks are the first
//! to say that one works or is done. How many tools one used while it works is
//! counted in its own transcript, and only while somebody looks.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nyx_agents::state::Sub;
use nyx_agents::transcript::{Item, Step, SubMeta, SubState, Tail, of_meta_name, steps_in, subagent_transcript};
use nyx_remote::{SubAgent, SubState as Told};

use crate::instance::agent::small;

/// How much of one transcript is read at once, and of all of them in one look. A
/// line that is longer is passed over: no step is so long.
const PIECE: usize = 4 * 1024 * 1024;
const LOOK: u64 = 8 * 1024 * 1024;
/// How often the number of steps is told, and how often it is looked who a subagent
/// is that has not said it.
const EVERY: Duration = Duration::from_secs(1);

/// What is known of the subagents beside the transcript.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    pub subs: Vec<Sub>,
    /// When the process of the agent began, or its session.
    pub began: Option<u64>,
    /// The agent is gone, and its subagents with it.
    pub over: bool,
}

/// What was counted in the transcript of a subagent.
struct Count {
    tail: Tail,
    steps: u32,
    /// Up to the end that there was.
    whole: bool,
    /// There is such a file.
    there: bool,
}

pub struct Subs {
    folder: PathBuf,
    heard: Heard,
    /// What stands beside the transcripts, by the ids of the subagents: of those only
    /// that somebody asked for.
    metas: HashMap<String, SubMeta>,
    counts: HashMap<String, Count>,
    /// What a phone has of each, by its step.
    told: HashMap<String, SubAgent>,
    counted: Option<Instant>,
    searched: Option<Instant>,
}

impl Subs {
    /// Of the session whose subagents have their files in `folder`. Reads nothing.
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, heard: Heard::default(), metas: HashMap::new(), counts: HashMap::new(), told: HashMap::new(), counted: None, searched: None }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn hear(&mut self, heard: &Heard) {
        if self.heard != *heard {
            self.heard.clone_from(heard);
        }
    }

    /// Whether the agent is gone.
    pub fn is_over(&self) -> bool {
        self.heard.over
    }

    /// The subagent that the step `item` started, by what was heard or read.
    fn id_of(&self, item: &str) -> Option<&str> {
        let heard = self.heard.subs.iter().find(|sub| sub.item.as_deref() == Some(item)).map(|sub| &*sub.id);
        heard.or_else(|| self.metas.iter().find(|(_, meta)| meta.item.as_deref() == Some(item)).map(|(id, _)| &**id))
    }

    /// What a phone is told of the subagent that `step` started.
    pub fn told_of(&self, step: &Step) -> Option<SubAgent> {
        let agent = step.agent.as_deref()?;
        let id = agent.id.as_deref().or_else(|| self.id_of(&step.id));
        let heard = self.heard.subs.iter().find(|sub| id == Some(&*sub.id));
        let (mut state, mut ended, mut said) = (agent.state, agent.ended, agent.said);
        // Whoever said something last is right.
        if let Some(heard) = heard.filter(|heard| heard.since > said) {
            said = heard.since;
            if heard.running {
                (state, ended) = (SubState::Running, None);
            } else if state == SubState::Running {
                (state, ended) = (SubState::Done, Some(heard.since));
            }
        }
        if state == SubState::Running && self.is_gone(said) {
            state = SubState::Failed;
        }
        let meta = id.and_then(|id| self.metas.get(id));
        let of_meta = |field: fn(&SubMeta) -> &Option<String>| meta.and_then(|meta| field(meta).clone());
        let model = heard.and_then(|heard| heard.model.clone()).or_else(|| of_meta(|meta| &meta.model)).or_else(|| agent.model.clone());
        Some(SubAgent {
            id: id.map(String::from),
            name: agent.name.clone(),
            agent_type: agent.agent_type.clone().or_else(|| heard.and_then(|heard| heard.agent_type.clone())).or_else(|| of_meta(|meta| &meta.agent_type)),
            model: if agent.id.is_some() { agent.model.clone().or(model) } else { model },
            state: told(state),
            steps: agent.steps.filter(|_| state != SubState::Running).or_else(|| self.counts.get(id?).filter(|count| count.there).map(|count| count.steps)),
            started: agent.started.map(|at| at / 1000),
            ended: ended.map(|at| at / 1000),
            report: step.detail_ref.is_some() && state != SubState::Running,
        })
    }

    /// Whether one that worked at `said` went with the process of the agent.
    fn is_gone(&self, said: u64) -> bool {
        self.heard.over || self.heard.began.is_some_and(|began| began > said)
    }

    /// How many work now. With `all` also those that have no step in `items`, as they
    /// were started by others of them, or long ago.
    pub fn running(&self, items: &[Item], all: bool) -> u32 {
        let (mut ids, mut running) = (HashSet::new(), 0);
        for agent in steps(items).filter_map(|(_, step)| self.told_of(step)) {
            running += u32::from(agent.state == Told::Running);
            ids.extend(agent.id);
        }
        let others = self.heard.subs.iter().filter(|sub| all && !self.heard.over && sub.running && !ids.contains(&sub.id));
        running + others.count() as u32
    }

    /// How the subagent is that the step `item` started, which need not be one of
    /// `items`.
    pub fn state_of(&self, items: &[Item], item: &str) -> Told {
        if let Some(agent) = steps(items).find(|(_, step)| step.id == item).and_then(|(_, step)| self.told_of(step)) {
            return agent.state;
        }
        let id = self.id_of(item);
        if let Some(heard) = self.heard.subs.iter().find(|sub| id == Some(&*sub.id)) {
            return if heard.running { Told::Running } else { Told::Done };
        }
        match id.and_then(|id| self.metas.get(id)) {
            Some(meta) if meta.finished => Told::Done,
            _ if self.heard.over => Told::Failed,
            _ => Told::Running,
        }
    }

    /// Where the transcript of the subagent is that the step `item` started.
    pub fn transcript(&mut self, items: &[Item], item: &str) -> Option<PathBuf> {
        let said = steps(items).find(|(_, step)| step.id == item).and_then(|(_, step)| step.agent.as_ref()?.id.clone());
        let known = said.or_else(|| self.id_of(item).map(String::from));
        let id = known.or_else(|| {
            self.search();
            self.id_of(item).map(String::from)
        })?;
        // Whether it is done may be known only from there. Of one that another subagent
        // started nothing else says it.
        let told = steps(items).any(|(_, step)| step.id == item) || self.heard.subs.iter().any(|sub| sub.id == id);
        if self.metas.get(&id).is_none_or(|meta| !told && !meta.finished) {
            self.read_meta(&id);
        }
        // One that only began has none yet.
        let runs = self.state_of(items, item) == Told::Running;
        self.file(&id).filter(|path| runs || path.exists())
    }

    /// Where the subagent `id` writes. A link there leads somewhere else: nothing of
    /// that is for a phone.
    fn file(&self, id: &str) -> Option<PathBuf> {
        subagent_transcript(&self.folder, id).filter(|path| !path.is_symlink())
    }

    fn read_meta(&mut self, id: &str) {
        let path = nyx_agents::transcript::subagent_meta(&self.folder, id);
        if let Some(meta) = path.and_then(|path| small(&path)).and_then(|text| SubMeta::parse(&text)) {
            self.metas.insert(id.into(), meta);
        }
    }

    /// Reads which step each subagent is of, where that was not read before.
    fn search(&mut self) {
        self.searched = Some(Instant::now());
        let names = std::fs::read_dir(&self.folder).into_iter().flatten().flatten().map(|entry| entry.file_name());
        let new: Vec<String> = names.filter_map(|name| of_meta_name(name.to_str()?).map(String::from)).filter(|id| !self.metas.contains_key(id)).collect();
        new.iter().for_each(|id| self.read_meta(id));
    }

    /// A phone is given these items as they are now.
    pub fn show(&mut self, items: &[Item]) {
        let told: Vec<(String, SubAgent)> = steps(items).filter_map(|(_, step)| Some((step.id.clone(), self.told_of(step)?))).collect();
        self.told.extend(told);
    }

    /// Finds out more of the subagents in `items`, which a phone has. The places of
    /// those that are to be told anew.
    pub fn look(&mut self, items: &[Item]) -> Vec<usize> {
        let due = |last: Option<Instant>| last.is_none_or(|last| last.elapsed() >= EVERY);
        let now = |subs: &Self| -> Vec<(usize, String, SubAgent)> { steps(items).filter_map(|(at, step)| Some((at, step.id.clone(), subs.told_of(step)?))).collect() };
        let mut agents = now(self);
        if due(self.searched) && agents.iter().any(|(_, _, agent)| agent.id.is_none() && agent.state == Told::Running) {
            self.search();
            agents = now(self);
        }
        let counts = due(self.counted);
        if counts {
            let steps = |at: usize| if let Item::Step(Step { agent: Some(agent), .. }) = &items[at] { agent.steps } else { None };
            let open: Vec<(String, bool)> = agents.iter().filter(|(at, _, agent)| agent.state == Told::Running || steps(*at).is_none()).filter_map(|(_, _, agent)| Some((agent.id.clone()?, agent.state == Told::Running))).collect();
            self.count(&open);
            self.counted = Some(Instant::now());
            agents = now(self);
        }
        let mut places = Vec::new();
        for (at, item, agent) in agents {
            if self.told.get(&item) != Some(&agent) {
                places.push(at);
                self.told.insert(item, agent);
            }
        }
        places
    }

    /// Reads on in the transcripts of `agents`, each with whether it works.
    fn count(&mut self, agents: &[(String, bool)]) {
        let mut left = LOOK;
        for (id, runs) in agents {
            let Some(path) = self.file(id).filter(|_| *runs || self.counts.get(id).is_none_or(|count| !count.whole)) else { continue };
            let there = path.exists();
            let count = self.counts.entry(id.clone()).or_insert_with(|| Count { tail: Tail::from_start(path), steps: 0, whole: false, there });
            // One that is done without a file gets none any more.
            (count.whole, count.there) = (!there, count.there || there);
            if !there {
                continue;
            }
            while left > 0 {
                let before = count.tail.offset();
                let Ok(batch) = count.tail.poll(PIECE) else { break };
                if batch.restarted {
                    count.steps = 0;
                }
                count.steps += batch.lines.iter().map(|line| steps_in(&line.text)).sum::<u32>();
                left = left.saturating_sub(count.tail.offset().saturating_sub(before));
                if !batch.more {
                    count.whole = true;
                    break;
                }
            }
        }
    }

    /// How many files were read.
    #[cfg(test)]
    pub fn files(&self) -> usize {
        self.metas.len() + self.counts.len()
    }
}

/// The steps that started a subagent, with their places.
fn steps(items: &[Item]) -> impl Iterator<Item = (usize, &Step)> {
    items.iter().enumerate().filter_map(|(at, item)| match item {
        Item::Step(step) if step.agent.is_some() => Some((at, step)),
        _ => None,
    })
}

fn told(state: SubState) -> Told {
    match state {
        SubState::Running => Told::Running,
        SubState::Done => Told::Done,
        SubState::Failed => Told::Failed,
    }
}

#[cfg(test)]
pub(super) mod tests;
