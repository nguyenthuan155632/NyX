//! Which agent a draft goes to: the programs that count as one, how one is
//! told from what runs in its pane later, and which is meant when there are
//! several.
//!
//! The badge of the status bar and the title of a tab are what was seen some
//! time ago. A choice is bound to the pane and to the process that runs in
//! it, and both are looked at again as the text goes in (`recheck`).

use std::time::Duration;

use nyx_pty::Pty;

use crate::editors;

/// The agents that take a draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentKind {
    Claude,
    Codex,
}

impl AgentKind {
    const ALL: [AgentKind; 2] = [AgentKind::Claude, AgentKind::Codex];

    /// The name of its program.
    pub fn program(self) -> &'static str {
        match self {
            AgentKind::Claude => "claude",
            AgentKind::Codex => "codex",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AgentKind::Claude => "Claude",
            AgentKind::Codex => "Codex",
        }
    }
}

/// An agent that has the terminal of a pane. Another one started there later
/// is another job: a process number that is used again comes with another
/// time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    pub kind: AgentKind,
    /// The process group in the foreground.
    group: i32,
    pid: i32,
    started: (u64, u64),
}

impl Job {
    /// It, as who is to read what is written to its terminal.
    pub fn reader(self) -> nyx_pty::Reader {
        nyx_pty::Reader { group: self.group, pid: self.pid, started: self.started }
    }
}

/// An agent and the pane it runs in. No pane gets the number of another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Agent {
    pub pane: u64,
    pub job: Job,
}

/// An agent as it is offered.
#[derive(Clone, Debug, PartialEq)]
pub struct Dest {
    pub agent: Agent,
    /// Which one it is, and of what: "Claude · api".
    pub label: String,
}

/// Why nothing was inserted. The draft is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The pane was closed, or its program ended.
    Closed,
    /// Its shell is at the prompt again.
    Ended,
    /// Something else runs in the pane now.
    Replaced,
    /// An editor or a pager it opened has the terminal.
    Editor,
    /// It is starting something, and what that is cannot be told yet: it could
    /// be an editor.
    Starting,
    /// It did not ask for pasted text to be marked as such: a line break in
    /// it would be a Return.
    Unmarked,
    /// It reads nothing of what is typed: what was typed before still waits,
    /// or nothing of this was read for a while.
    Busy,
}

impl Refused {
    /// After "Not inserted: " and the name of the agent.
    pub fn says(self) -> &'static str {
        match self {
            Refused::Closed => "is gone with its pane",
            Refused::Ended => "has ended",
            Refused::Replaced => "has ended, and something else runs there",
            Refused::Editor => "has an editor open",
            Refused::Starting => "is starting another program",
            Refused::Unmarked => "does not take pasted text safely now",
            Refused::Busy => "is not reading what is typed",
        }
    }

    /// Another try can go well.
    pub fn may_pass(self) -> bool {
        matches!(self, Refused::Editor | Refused::Starting | Refused::Unmarked | Refused::Busy)
    }
}

/// The agent whose program is `name` or was started as `args`: by its own
/// name, through a link of that name, or as a script `node` runs.
pub(super) fn kind_of(name: Option<&str>, args: &[String]) -> Option<AgentKind> {
    let of = |word: &str| {
        let file = word.rsplit('/').next().unwrap_or(word);
        let file = file.strip_suffix(".js").unwrap_or(file);
        AgentKind::ALL.into_iter().find(|kind| kind.program() == file)
    };
    let run = args.first().map(|a| a.rsplit('/').next().unwrap_or(a));
    let script = matches!(run, Some("node" | "bun")).then(|| args[1..].iter().find(|a| !a.starts_with('-'))).flatten();
    name.and_then(of).or_else(|| of(args.first()?)).or_else(|| of(script?))
}

/// The agent that has the terminal of `pty` now. A few system calls, more
/// for a job of many processes.
pub fn job_in(pty: &Pty) -> Option<Job> {
    Held::of(pty)?.job()
}

/// Who has a terminal: its shell, and the process group that reads what is
/// typed there. Only the window's thread has the terminals, and asks them this,
/// which is next to nothing. What those processes are can be seen from any
/// thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    shell: i32,
    group: i32,
}

impl Held {
    pub fn of(pty: &Pty) -> Option<Self> {
        Some(Self { shell: i32::try_from(pty.live_shell_pid()?).ok()?, group: i32::try_from(pty.foreground_pgrp()?).ok()? })
    }

    pub fn job(self) -> Option<Job> {
        let Self { shell, group } = self;
        nyx_pty::group_pids(group).into_iter().filter(|&pid| !nyx_pty::is_zombie(pid)).find_map(|pid| {
            // In the shell's own group is what it started in the background, while
            // it reads what is typed itself.
            if group == shell && pid != shell {
                return None;
            }
            let name = nyx_pty::process_name(pid);
            let kind = kind_of(name.as_deref(), &[]).or_else(|| kind_of(None, &nyx_pty::process_args(pid)?))?;
            Some(Job { kind, group, pid, started: nyx_pty::process_started(pid)? })
        })
    }

    /// The name of what has the terminal, as `Pty::foreground_name` has it;
    /// `None` when that is the shell.
    pub fn program(self) -> Option<String> {
        if self.group == self.shell { None } else { nyx_pty::group_name(self.group) }
    }

    #[cfg(test)]
    pub fn stand_in(shell: i32, group: i32) -> Self {
        Self { shell, group }
    }

    /// Where that works, as `Pty::foreground_cwd` has it.
    pub fn cwd(self) -> Option<std::path::PathBuf> {
        nyx_pty::group_pids(self.group).into_iter().find_map(nyx_pty::process_cwd).or_else(|| nyx_pty::process_cwd(self.shell))
    }
}

/// Whether `job` is over: it ended, or the shell has the terminal of `pty`
/// again. What it starts there itself, such as an editor, does not end it.
pub fn is_over(pty: &Pty, job: Job) -> bool {
    let runs = || !nyx_pty::is_zombie(job.pid) && nyx_pty::process_started(job.pid) == Some(job.started);
    pty.live_shell_pid().is_none() || job_in(pty) != Some(job) && (pty.shell_in_foreground() || !runs())
}

/// Whether process `pid` was started in the terminal of `pty`, by its shell or
/// by what that runs.
pub fn is_in(pty: &Pty, pid: i32) -> bool {
    pty.live_shell_pid().is_some_and(|shell| is_under(shell, pid))
}

/// Whether process `pid` was started by `shell`, or by what that runs, or is
/// it.
pub fn is_under(shell: u32, pid: i32) -> bool {
    let Ok(shell) = i32::try_from(shell) else {
        return false;
    };
    // Deeper than any command is nested; and 1 is the parent of all.
    std::iter::successors(Some(pid), |&p| nyx_pty::process_parent(p).filter(|&p| p > 1)).take(64).any(|p| p == shell)
}

/// What an agent has started in its own process group, which gets the keys as
/// well: an editor, for a person to write or read in, has them then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Beside {
    /// Nothing that is known to take them.
    Nothing,
    Editor,
    /// Something that cannot be told yet.
    Starting,
}

/// How long a copy of the agent, or of a shell, may be about to become another
/// program. It is one within a millisecond, unless the machine is busy; one that
/// stays a copy is taken for what it is after that.
const SOON: Duration = Duration::from_millis(250);

/// How often what is starting is looked at again, a millisecond apart: that is
/// over in less, most of the time.
const LOOKS: usize = 5;

fn is_editor(pid: i32, args: Option<&[String]>) -> bool {
    editors::is_one(nyx_pty::process_name(pid).as_deref(), nyx_pty::process_path(pid).as_deref(), args.unwrap_or_default())
}

fn beside(group: i32, soon: Duration) -> Beside {
    let pids = nyx_pty::group_pids(group);
    let mut starting = false;
    for &pid in &pids {
        let args = nyx_pty::process_args(pid);
        if is_editor(pid, args.as_deref()) {
            return Beside::Editor;
        }
        // Or it became another program while it was looked at.
        starting |= nyx_pty::is_starting(pid, soon) || nyx_pty::process_args(pid) != args;
    }
    // One that came meanwhile was not looked at.
    if starting || nyx_pty::group_pids(group).iter().any(|pid| !pids.contains(pid)) { Beside::Starting } else { Beside::Nothing }
}

/// Whether an editor that the agent `job` opened has the terminal by now, for
/// a draft that is on its way. What is still starting is looked at the next time.
pub fn has_editor(job: Job) -> bool {
    nyx_pty::group_pids(job.group).into_iter().any(|pid| is_editor(pid, nyx_pty::process_args(pid).as_deref()))
}

/// Whether `job` still has the terminal of `pty`, and would be the one to
/// read what is written there now. What cannot be told is a no.
pub fn recheck(pty: &Pty, job: Job) -> Result<(), Refused> {
    match job_in(pty) {
        Some(now) if now == job => {}
        Some(_) => return Err(Refused::Replaced),
        None if pty.live_shell_pid().is_none() => return Err(Refused::Closed),
        // Its shell may not have the terminal back yet.
        None if pty.shell_in_foreground() || pty.foreground_pgrp() == u32::try_from(job.group).ok() => return Err(Refused::Ended),
        None => return Err(Refused::Replaced),
    }
    let mut looks = 1;
    loop {
        match beside(job.group, SOON) {
            Beside::Nothing => break,
            Beside::Editor => return Err(Refused::Editor),
            Beside::Starting if looks == LOOKS => return Err(Refused::Starting),
            Beside::Starting => std::thread::sleep(Duration::from_millis(1)),
        }
        looks += 1;
    }
    if pty.writer().pending() > 0 {
        return Err(Refused::Busy);
    }
    Ok(())
}

/// The agent a draft goes to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum To<'a> {
    /// No agent runs.
    Nobody,
    /// Several could be meant: the person says which.
    Ask,
    One(&'a Dest),
    /// The one that was chosen, which is not there any more. No other takes
    /// its place unasked.
    Gone(&'a Dest),
}

/// Where a draft goes of the agents `live`: to the one `chosen`, else to the
/// one its targets are from, else to the only one there is.
pub(super) fn to<'a>(live: &'a [Dest], chosen: Option<&'a Dest>, origins: impl Iterator<Item = u64>) -> To<'a> {
    if let Some(chosen) = chosen {
        return live.iter().find(|d| d.agent == chosen.agent).map_or(To::Gone(chosen), To::One);
    }
    let mut from: Vec<&Dest> = Vec::new();
    for pane in origins {
        from.extend(live.iter().find(|d| d.agent.pane == pane && !from.contains(d)));
    }
    match (from.as_slice(), live) {
        (&[one], _) | (&[], [one]) => To::One(one),
        (_, []) => To::Nobody,
        _ => To::Ask,
    }
}

/// An agent and where it is, all counted from 1.
pub struct Place {
    pub agent: Agent,
    /// The name the person gave its tab, else that of its directory.
    pub project: String,
    /// The one of the draft is the first, and the others follow as they lie, from
    /// the front to the back.
    pub window: usize,
    pub tab: usize,
    pub pane: usize,
}

/// What each agent is called. One in another window than the draft says so first,
/// where nothing cuts it off. Those that would be called the same are told apart
/// by their tabs, or by all of where they are.
pub fn labelled(places: &[Place]) -> Vec<Dest> {
    let plain = |p: &Place| {
        let window = (p.window > 1).then(|| format!("window {}", p.window));
        let project = Some(p.project.clone()).filter(|project| !project.is_empty());
        let parts: Vec<String> = std::iter::once(p.agent.job.kind.name().into()).chain(window).chain(project).collect();
        parts.join(" · ")
    };
    let tab = |p: &Place| format!("{} · tab {}", plain(p), p.tab);
    let all = |p: &Place| format!("{} · tab {}, pane {}", plain(p), p.tab, p.pane);
    let alone = |name: &dyn Fn(&Place) -> String, p: &Place| places.iter().filter(|q| name(q) == name(p)).count() == 1;
    let label = |p: &Place| if alone(&plain, p) { plain(p) } else if alone(&tab, p) { tab(p) } else { all(p) };
    places.iter().map(|p| Dest { agent: p.agent, label: label(p) }).collect()
}

#[cfg(test)]
impl Job {
    /// One that runs nowhere.
    pub fn stand_in(kind: AgentKind, pid: i32) -> Self {
        Self { kind, group: pid, pid, started: (1, 0) }
    }

    /// Its process, for a test to end.
    pub fn pid(self) -> i32 {
        self.pid
    }
}

#[cfg(test)]
mod tests;
