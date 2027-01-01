//! What can be typed after a `/` to an agent, or after a `$` to Codex: the commands it has
//! built in, and what the file of one that the person made says of itself. The files are found by the app;
//! nothing is opened here.

mod builtin;
mod front;
mod skill;

pub use front::Front;
pub use skill::{ends_in_skill, is_skill, part_of_skill};

use crate::Agent;

/// A command that the agent has built in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Builtin {
    /// Without the `/`.
    pub name: &'static str,
    /// Other names that do the same.
    pub aliases: &'static [&'static str],
    pub about: &'static str,
    /// What can come after it, as `[instructions]`.
    pub args: Option<&'static str>,
    /// Without anything after it, it opens something in the terminal that is answered
    /// with keys there.
    pub menu: bool,
}

/// Those of `agent`. They are of the versions that the tables name: another one can
/// have more, or lack some, and some are only there for some accounts.
pub fn builtin(agent: Agent) -> &'static [Builtin] {
    match agent {
        Agent::Claude => builtin::CLAUDE,
        Agent::Codex => builtin::CODEX,
    }
}

/// The command that `text` begins with, without its `/`, and what comes after it.
/// `None` for a path such as `/tmp/a.txt`, and for what is no name.
pub fn called(text: &str) -> Option<(&str, &str)> {
    let rest = text.trim_start().strip_prefix('/')?;
    let (name, args) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    is_name(name).then(|| (name, args.trim_start()))
}

/// Most characters of a name.
const LONGEST: usize = 100;

/// Whether `name` can be typed as the name of a command: letters of any script,
/// digits, and what stands between words. So there is nothing in it that ends it, does
/// something to a terminal, or cannot be seen.
pub fn is_name(name: &str) -> bool {
    name.chars().count() <= LONGEST && name.starts_with(|c: char| c.is_alphanumeric() || c == '_') && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
}

/// The one of `known` that the agent would take for `name`, which is none of them: on
/// Return it runs what its menu has lit, and that is what begins with the letters
/// typed, or has a word that does. `None` when it would say that it does not know it,
/// and for the whole of what comes after a `:`, as who types that means that one.
pub fn mistaken<'a>(name: &str, known: impl Iterator<Item = &'a str> + Clone) -> Option<&'a str> {
    if known.clone().any(|other| other == name || other.rsplit_once(':').is_some_and(|(_, last)| last == name)) {
        return None;
    }
    nearest(name, known)
}

/// The one of `known` that begins with the letters of `name`, or has a word that does.
fn nearest<'a>(name: &str, known: impl Iterator<Item = &'a str> + Clone) -> Option<&'a str> {
    let typed = joined(name);
    let words = |other: &str| other.char_indices().filter(|&(at, _)| at == 0 || other[..at].ends_with(BETWEEN)).any(|(at, _)| joined(&other[at..]).starts_with(&typed));
    let nearest = |is: &dyn Fn(&str) -> bool| known.clone().filter(|other| is(other)).min_by_key(|other| other.len());
    nearest(&|other| joined(other).starts_with(&typed)).or_else(|| nearest(&words))
}

const BETWEEN: [char; 3] = ['-', '_', ':'];

fn joined(name: &str) -> String {
    name.chars().filter(|c| !BETWEEN.contains(c)).flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests;
