//! What the person decides, from a shell of NyX, for as long as there is no window for it.
//! The words become an order that goes its own way to the app, which takes it from nobody
//! who has an agent above the command. No tool and no hook makes one.

use std::path::Path;

use nyx_council::{Code, Refusal};
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Takes {
    /// Nothing: it is there or not.
    Nothing,
    Text,
    Number,
    /// A number, or nothing for what the settings offer.
    Maybe,
    /// It can stand there several times.
    Each,
}
use Takes::{Each, Maybe, Nothing, Number, Text};

struct Act {
    name: &'static str,
    /// What stands behind it without a name. All have to be there but those after `needs`.
    places: &'static [&'static str],
    needs: usize,
    options: &'static [(&'static str, Takes)],
    form: &'static str,
    does: &'static str,
}

const ACTS: [Act; 13] = [
    Act {
        name: "new",
        places: &["objective"],
        needs: 1,
        options: &[
            ("seat", Each), ("mode", Text), ("policy", Text), ("wakes", Maybe), ("commits", Nothing), ("shared", Nothing), ("names", Nothing),
            ("alone", Nothing), ("together", Nothing), ("folder", Text), ("turns", Number), ("rounds", Number), ("minutes", Number), ("experiments", Number),
        ],
        form: "new \"OBJECTIVE\" --seat PANE|claude|codex --seat PANE|claude|codex",
        does: "begins a Council about OBJECTIVE. Each --seat, two to five, is an agent that runs (its pane, \
               see panes) or a new one, which gets a tab. Also: --mode debate|build|explore|blind, \
               --policy manual|checkpoints|adaptive|autonomous, --alone or --together for how it begins, \
               --names shows who said what, --folder DIR, and the limits --turns N, --rounds N, \
               --minutes N and --experiments N. Off unless you say so: --wakes [N] lets NyX wake them, \
               which costs tokens, N times at most; --commits has NyX commit for them; --shared has them \
               work in one folder",
    },
    Act { name: "invite", places: &["seat", "agent"], needs: 1, options: &[("pane", Number)], form: "invite b [claude|codex] [--pane PANE]", does: "offers a seat again or to another agent: to the one in PANE, or else to a new one" },
    Act { name: "vouch", places: &["id", "say"], needs: 2, options: &[], form: "vouch u1 yes|no", does: "says whether what waits under u1 is really from that agent" },
    Act { name: "open", places: &["envelope"], needs: 1, options: &[], form: "open s1", does: "shows all sealed answers of s1 to everyone, also if one is missing" },
    Act { name: "rule", places: &["decision", "say"], needs: 2, options: &[("why", Text)], form: "rule d3@2#9f2c41 yes|no [--why TEXT]", does: "decides a point, in exactly that wording" },
    Act { name: "later", places: &["decision"], needs: 1, options: &[], form: "later d3@2#9f2c41", does: "puts a point off" },
    Act { name: "confirm", places: &["decision"], needs: 1, options: &[], form: "confirm d3@2#9f2c41", does: "says that a point still holds after something under it changed" },
    Act { name: "approve", places: &["plan"], needs: 1, options: &[("without", Each)], form: "approve PLAN [--without PART]...", does: "approves the plan with that hash, as read plan shows it, and no other" },
    Act { name: "pause", places: &[], needs: 0, options: &[], form: "pause", does: "stops everything; nobody is woken" },
    Act { name: "resume", places: &[], needs: 0, options: &[], form: "resume", does: "goes on" },
    Act { name: "wakes", places: &["say"], needs: 1, options: &[("limit", Number), ("seats", Each)], form: "wakes on|off [--limit N] [--seats a]...", does: "lets NyX wake the agents, or no longer" },
    Act { name: "detach", places: &["seat"], needs: 1, options: &[], form: "detach b", does: "takes the seat from its agent, which goes on without it" },
    Act { name: "close", places: &[], needs: 0, options: &[("anyway", Nothing)], form: "close [--anyway]", does: "ends the Council; --anyway also with points that are open" },
];
/// In which Council, where more than one is open.
const WHERE: [(&str, Takes); 3] = [("council", Text), ("branch", Text), ("op", Text)];

pub fn is(name: &str) -> bool {
    ACTS.iter().any(|act| act.name == name)
}

fn wrong<T>(act: &Act, why: &str) -> Result<T, Refusal> {
    Err(Refusal::new(Code::WrongUse, format!("{why} Write it as: nyx council {}", act.form)))
}

/// The order that `words` are, run in `folder`.
pub fn order(words: &[String], folder: &Path) -> Result<Value, Refusal> {
    let Some((act, rest)) = words.split_first().and_then(|(name, rest)| Some((ACTS.iter().find(|act| act.name == name)?, rest))) else {
        return Err(Refusal::new(Code::WrongUse, "That is nothing the person does. See: nyx council help person"));
    };
    let mut map = Map::from_iter([("do".to_string(), Value::from(act.name))]);
    let mut plain = Vec::new();
    let mut rest = rest.iter().peekable();
    while let Some(word) = rest.next() {
        let Some(option) = word.strip_prefix("--") else {
            plain.push(word.as_str());
            continue;
        };
        let (key, given) = option.split_once('=').map_or((option, None), |(key, value)| (key, Some(value.to_string())));
        let Some((key, takes)) = act.options.iter().chain(&WHERE).find(|(name, _)| *name == key).copied() else {
            return wrong(act, &format!("It takes no `--{key}`."));
        };
        let number = |text: &str| text.parse::<u32>().ok();
        let given = given.or_else(|| match takes {
            Nothing => None,
            Maybe => rest.next_if(|next| number(next).is_some()).cloned(),
            _ => rest.next_if(|next| !next.starts_with("--")).cloned(),
        });
        let value = match (takes, given) {
            (Nothing, None) | (Maybe, None) => Value::Bool(true),
            (Nothing, Some(_)) => return wrong(act, &format!("`--{key}` takes no value.")),
            (_, None) => return wrong(act, &format!("`--{key}` needs a value.")),
            (Number | Maybe, Some(text)) => match number(&text) {
                Some(number) => number.into(),
                None => return wrong(act, &format!("`--{key}` is a number.")),
            },
            (Each, Some(text)) => {
                let all = map.entry(key).or_insert_with(|| json!([]));
                all.as_array_mut().into_iter().for_each(|all| all.extend(text.split(',').map(Value::from)));
                continue;
            }
            (Text, Some(text)) => text.into(),
        };
        if map.insert(key.into(), value).is_some() {
            return wrong(act, &format!("`--{key}` is there twice."));
        }
    }
    if plain.len() > act.places.len() {
        return wrong(act, "There is one word too many; quote what belongs together.");
    }
    if plain.len() < act.needs {
        return wrong(act, &format!("`{}` is missing.", act.places[plain.len()]));
    }
    for (place, word) in act.places.iter().zip(plain) {
        map.insert((*place).into(), word.into());
    }
    if act.name == "new" {
        begins(act, &mut map, folder)?;
    }
    Ok(Value::Object(map))
}

/// What only the start has.
fn begins(act: &Act, map: &mut Map<String, Value>, folder: &Path) -> Result<(), Refusal> {
    let seats = map.remove("seat").and_then(|seats| seats.as_array().cloned()).unwrap_or_default();
    let seats: Vec<Value> = seats
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|seat| match seat {
            "claude" | "codex" => Some(json!({ "agent": seat })),
            pane => pane.parse::<u64>().ok().map(|pane| json!({ "pane": pane })),
        })
        .collect();
    if seats.len() < 2 {
        return wrong(act, "It needs two seats or more, each `claude`, `codex` or the number of a pane.");
    }
    map.insert("seats".into(), seats.into());
    match (map.remove("alone").is_some(), map.remove("together").is_some()) {
        (true, true) => return wrong(act, "It is `--alone` or `--together`."),
        (false, false) => {}
        (alone, _) => drop(map.insert("alone".into(), alone.into())),
    }
    let named = map.get("folder").and_then(Value::as_str).unwrap_or(".");
    let Ok(folder) = folder.join(named).canonicalize() else {
        return wrong(act, &format!("There is no folder {named:?}."));
    };
    map.insert("folder".into(), folder.to_string_lossy().into());
    Ok(())
}

pub fn help_of(name: &str) -> String {
    ACTS.iter().find(|act| act.name == name).map(|act| format!("nyx council {}\n{}", act.form, folded(act.does))).unwrap_or_default()
}

pub fn help() -> String {
    let acts: String = ACTS.iter().map(|act| format!("  nyx council {}\n{}\n", act.form, folded(act.does))).collect();
    format!(
        "What you decide, in a shell of NyX. No agent can run these.\n\n{acts}\n  They take --council cn_… where several are open, and --branch.\n\n\
         To look: nyx council panes, list, status, read THING, log [--from N],\n  export [--to FILE|FOLDER|-] [--names]\n\
         What the agents say: nyx council help\n"
    )
}

/// `text` in lines of a shell, set in under what it is about.
fn folded(text: &str) -> String {
    const WIDE: usize = 70;
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.len() - 1;
        if !lines[last].is_empty() && lines[last].len() + word.len() >= WIDE {
            lines.push(word.into());
        } else {
            let line = &mut lines[last];
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines.iter().map(|line| format!("      {line}")).collect::<Vec<_>>().join("\n")
}
