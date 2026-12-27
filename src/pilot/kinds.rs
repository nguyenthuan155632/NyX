//! The programs that count as an agent, and how a process is told to be one.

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

/// Process `pid`, what started it, and so on.
pub fn ancestors(pid: i32) -> impl Iterator<Item = i32> {
    // Deeper than any command is nested; and 1 is the parent of all.
    std::iter::successors(Some(pid), |&p| nyx_pty::process_parent(p).filter(|&p| p > 1)).take(64)
}

/// The agent that process `pid` is.
pub fn kind_of_process(pid: i32) -> Option<AgentKind> {
    kind_of(nyx_pty::process_name(pid).as_deref(), &[]).or_else(|| kind_of(None, &nyx_pty::process_args(pid)?))
}
