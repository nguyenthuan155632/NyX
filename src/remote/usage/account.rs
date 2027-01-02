//! Asks Anthropic and OpenAI how much of the limits is used, as Claude Code and Codex do for
//! their own `/usage` and `/status`, with the login that these keep on the Mac.
//!
//! The rules for that login hold whatever happens:
//!
//! - It is read only here, when a vendor is asked, and is gone once that is done. It is in no
//!   file, no log, no error and no `Debug`, and no phone gets it.
//! - It goes to the host of its vendor and to no other: the addresses are written here, no
//!   redirect is followed, and only TLS is spoken.
//! - It is never renewed or written. One that is over is for its agent to renew.
//!
//! Both programs that are run for it are of macOS: `security` reads the keychain, as Claude
//! Code itself does, and can be stopped when nobody answers the question of macOS; `curl`
//! gets the login on its input, as anybody can see the words that a program is started with.

use std::path::Path;
use std::time::{Duration, SystemTime};

use nyx_agents::Agent;
use nyx_agents::limits::Window;
use serde_json::Value;

use super::answers;
use super::run::{Call, Said, Unsaid, run};
use crate::remote::codex;

const ANTHROPIC: &str = "https://api.anthropic.com/api/oauth/usage";
const OPENAI: &str = "https://chatgpt.com/backend-api/wham/usage";
/// What Claude Code calls its login in the keychain.
const KEPT_AS: &str = "Claude Code-credentials";
/// `errSecItemNotFound`, as `security` ends with it.
const NOT_THERE: i32 = 44;
/// How long macOS may ask the person whether the login may be read.
const ALLOWS: Duration = Duration::from_secs(30);
/// How long a vendor has. `curl` keeps to it by itself.
const ANSWERS: Duration = Duration::from_secs(10);
/// The file with the login of Codex is far smaller.
const LARGEST: u64 = 1 << 20;

/// What a vendor says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub windows: Vec<Window>,
    /// What it calls the subscription.
    pub plan: Option<String>,
}

/// Why there is none. Only that: what a program or a vendor said is in none of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    SignedOut,
    /// The login cannot be read: macOS or the person does not let NyX.
    Shut,
    /// It is over.
    Over,
    /// The vendor does not take it.
    Refused,
    Unreachable,
    /// The vendor wants to be asked less, and maybe not for so many seconds.
    Often(Option<u64>),
    Unclear,
    /// Nobody waited for it any more: it was given up, and nothing is known of it.
    Gone,
}

/// The agent and its vendor, as a person calls them.
pub fn names(agent: Agent) -> (&'static str, &'static str) {
    match agent {
        Agent::Claude => ("Claude Code", "Anthropic"),
        Agent::Codex => ("Codex", "OpenAI"),
    }
}

impl No {
    /// For the person, on the phone.
    pub fn words(self, agent: Agent) -> String {
        let (name, vendor) = names(agent);
        match (self, agent) {
            (No::SignedOut, Agent::Claude) => "Claude Code is not signed in on the Mac with a subscription: run claude there, and /login in it".into(),
            (No::SignedOut, Agent::Codex) => "Codex is not signed in on the Mac with a ChatGPT account: run codex login there".into(),
            (No::Shut, Agent::Claude) => "macOS did not let NyX read the login of Claude Code: refresh, and allow it on the Mac".into(),
            (No::Shut, Agent::Codex) => "NyX cannot read the login of Codex on the Mac".into(),
            (No::Over, _) => format!("the login of {name} on the Mac is over: use {name} there once, which renews it"),
            (No::Refused, _) => format!("{vendor} does not take the login of {name} on the Mac: use {name} there once, which renews it"),
            (No::Unreachable, _) => format!("the Mac could not reach {vendor}"),
            (No::Often(_), _) => format!("{vendor} wants to be asked less often: try again later"),
            (No::Unclear, _) => format!("NyX does not understand what {vendor} answered"),
            (No::Gone, _) => format!("NyX gave up asking {vendor}"),
        }
    }
}

/// A login. It shows itself nowhere, and can only be put into a header.
struct Secret(String);

impl Secret {
    /// `None` when it cannot be one, or would end the header that it is in.
    fn new(text: &str) -> Option<Self> {
        let fits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\');
        fits.then(|| Self(text.into()))
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

/// Asks the vendor of `agent`. Waits for it, and for the person where macOS asks whether the
/// login may be read, until `gone` says that nobody waits any more.
pub fn ask(agent: Agent, gone: &dyn Fn() -> bool) -> Result<Reading, No> {
    let run = |call| run(call, gone);
    match agent {
        Agent::Claude => claude(&run, super::super::unix(SystemTime::now())),
        Agent::Codex => codex(&run, &codex::home().ok_or(No::SignedOut)?),
    }
}

type Run<'a> = &'a dyn Fn(Call) -> Result<Said, Unsaid>;

/// Runs `call`, and says `no` when that fails. That it was given up is no refusal.
fn said(run: Run, call: Call, no: No) -> Result<Said, No> {
    run(call).map_err(|unsaid| if unsaid == Unsaid::Gone { No::Gone } else { no })
}

fn claude(run: Run, now: u64) -> Result<Reading, No> {
    let call = Call { program: "/usr/bin/security", args: vec!["find-generic-password", "-s", KEPT_AS, "-w"], input: None, limit: ALLOWS };
    let said = said(run, call, No::Shut)?;
    match said.code {
        Some(0) => {}
        Some(NOT_THERE) => return Err(No::SignedOut),
        _ => return Err(No::Shut),
    }
    let kept: Value = serde_json::from_str(&plain(said.text.trim())).map_err(|_| No::SignedOut)?;
    let login = &kept["claudeAiOauth"];
    let token = login["accessToken"].as_str().and_then(Secret::new).ok_or(No::SignedOut)?;
    // In milliseconds. Its agent renews it, and NyX never does.
    if login["expiresAt"].as_u64().is_some_and(|at| at / 1000 <= now) {
        return Err(No::Over);
    }
    let answer = get(run, ANTHROPIC, &token, &["anthropic-beta: oauth-2025-04-20"])?;
    Ok(Reading { windows: answers::claude(&answer).ok_or(No::Unclear)?, plan: answers::plan(&login["subscriptionType"]) })
}

/// `security` writes in hex what has more than ASCII in it.
fn plain(text: &str) -> String {
    let pair = |pair: &[u8]| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
    let hex = || text.as_bytes().chunks(2).map(pair).collect::<Option<Vec<u8>>>().and_then(|bytes| String::from_utf8(bytes).ok());
    if text.starts_with('{') { text.into() } else { hex().unwrap_or_default() }
}

fn codex(run: Run, home: &Path) -> Result<Reading, No> {
    let file = home.join("auth.json");
    match std::fs::metadata(&file) {
        Ok(meta) if meta.is_file() && meta.len() <= LARGEST => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(No::SignedOut),
        _ => return Err(No::Shut),
    }
    let kept: Value = std::fs::read_to_string(file).ok().and_then(|text| serde_json::from_str(&text).ok()).ok_or(No::Shut)?;
    let tokens = &kept["tokens"];
    let token = tokens["access_token"].as_str().and_then(Secret::new).ok_or(No::SignedOut)?;
    let account = tokens["account_id"].as_str().and_then(Secret::new).map(|id| format!("chatgpt-account-id: {}", id.0));
    let answer = get(run, OPENAI, &token, &account.as_deref().into_iter().collect::<Vec<_>>())?;
    let (plan, windows) = answers::codex(&answer).ok_or(No::Unclear)?;
    Ok(Reading { windows, plan })
}

/// What `url` has for whoever has `token`.
fn get(run: Run, url: &'static str, token: &Secret, headers: &[&str]) -> Result<Value, No> {
    let agent = concat!("User-Agent: NyX/", env!("CARGO_PKG_VERSION"));
    let bearer = format!("Authorization: Bearer {}", token.0);
    let config: String = [bearer.as_str(), "Accept: application/json", agent].iter().chain(headers).map(|header| format!("header = \"{header}\"\n")).collect();
    let args = vec![
        // No settings of the person, which could send it elsewhere. Has to be the first.
        "--disable", "--config", "-", "--silent", "--proto", "=https", "--tlsv1.2", "--max-redirs", "0", "--max-time", "10", "--max-filesize", "262144",
        "--write-out", "\n%{http_code} %header{retry-after}", "--url", url,
    ];
    let call = Call { program: "/usr/bin/curl", args, input: Some(config), limit: ANSWERS + Duration::from_secs(2) };
    let said = said(run, call, No::Unreachable)?;
    if said.code != Some(0) {
        return Err(No::Unreachable);
    }
    let (body, end) = said.text.rsplit_once('\n').ok_or(No::Unclear)?;
    let (status, wait) = end.split_once(' ').unwrap_or((end, ""));
    match status {
        "200" => serde_json::from_str(body).map_err(|_| No::Unclear),
        "401" | "403" => Err(No::Refused),
        "429" => Err(No::Often(wait.trim().parse().ok())),
        _ => Err(No::Unclear),
    }
}

#[cfg(test)]
mod tests;
