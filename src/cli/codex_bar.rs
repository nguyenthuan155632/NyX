//! `nyx codex-statusline`: the status line of Codex, which also shows the
//! session in NyX's status bar, as the segment `codex`.
//!
//! Codex has no command for its status line, as Claude Code has, but asks an MCP
//! server for it (its own skill `create-statusline` describes how): about once a
//! second it reads a resource, and sends along what it knows of the session on
//! the screen. `nyx setup codex` makes this program that server. What it answers
//! is the footer of Codex, with the items the person chose for it.
//!
//! Codex may run its sessions, and so this program, in a server in the
//! background that was started long ago from another pane. The pane is therefore
//! that of the Codex which shows the session, see `clients`, and not one that
//! the environment of this program names.
//!
//! When that is certain it also tells NyX which session the agent in the pane has,
//! where it is written, and whether it works: this program knows that from the
//! moment Codex is open, its hooks only from the first prompt on. The hooks go by
//! what is found out here (`showing`), as they run in the same server.
//!
//! Where Councils are on it has a second tool, `council`, with which a session speaks to
//! the Council it has a seat in (see `tool`).

pub(super) mod clients;
mod footer;
mod tool;

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use nyx_agents::limits::{Window, of_status};
use nyx_agents::{Agent, Shown};
use serde_json::{Value, json};

use super::agent::HEARS;
use crate::instance;
use clients::{Client, Finder};

pub const COMMAND: &str = "codex-statusline";
pub const USAGE: &str = "usage: nyx codex-statusline, which Codex runs (see nyx setup codex)";
/// What the tool is called that Codex finds the status line by.
pub const TOOL: &str = "statusline";
const URI: &str = "ui://nyx/statusline";
/// The segment of NyX's status bar.
const KEY: &str = "codex";
/// Where Codex puts what it knows of the session.
const STATE: &str = "com.openai/codex-statusline-state";
/// How often it is looked whether a Codex that showed a session is still there.
const TICK: Duration = Duration::from_secs(1);
/// What did not change is sent again after so long: the status bar may have
/// dropped it, as at the end of a command.
const AGAIN: Duration = Duration::from_secs(5);
/// The same for the limits: NyX may not have been there, or the pane was kept on the Mac.
const LIMITS_AGAIN: Duration = Duration::from_secs(60);

/// Answers Codex until it closes the input. Always gives 0.
pub fn run() -> i32 {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut bar = Bar::default();
    let mut out = std::io::stdout();
    let calls = tool::Calls::default();
    loop {
        match rx.recv_timeout(TICK) {
            // One can wait for news, while the footer is drawn on.
            Ok(line) if calls.takes(&line) => {}
            Ok(line) => {
                let (reply, state) = answer(&line);
                if let Some(reply) = reply
                    && writeln!(out, "{reply}").and_then(|()| out.flush()).is_err()
                {
                    break;
                }
                // After the answer, so that Codex does not wait for it.
                if let Some(state) = state {
                    bar.show(&state);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        bar.tick();
    }
    bar.end();
    0
}

/// The reply to a message of Codex, and what the message says of the session
/// on the screen. A notification has no reply.
fn answer(line: &str) -> (Option<Value>, Option<Value>) {
    let error = |id: Value, code: i32, why: &str| Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": why}}));
    let Ok(request) = serde_json::from_str::<Value>(line) else {
        return (error(Value::Null, -32700, "Parse error"), None);
    };
    let Some(id) = request.get("id").cloned() else { return (None, None) };
    let params = &request["params"];
    let mut state = None;
    let result = match request["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {"tools": {}, "resources": {}},
            "serverInfo": {"name": "nyx", "version": env!("CARGO_PKG_VERSION")},
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools(crate::config::council_preview())}),
        "tools/call" => json!({"content": [{"type": "text", "text": "Codex reads the status line by itself."}]}),
        "resources/list" => json!({"resources": [{"name": "footer", "uri": URI, "mimeType": "application/json"}]}),
        "resources/templates/list" => json!({"resourceTemplates": []}),
        "resources/read" if params["uri"] == URI => {
            let known = params["_meta"][STATE].clone();
            let tree = footer::tree(&known, dirs::home_dir().as_deref()).to_string();
            state = Some(known);
            json!({"contents": [{"uri": URI, "mimeType": "application/json", "text": tree}]})
        }
        "resources/read" => return (error(id, -32602, "Unknown resource"), None),
        _ => return (error(id, -32601, "Method not found"), None),
    };
    (Some(json!({"jsonrpc": "2.0", "id": id, "result": result})), state)
}

/// The tools there are. `council`: also the one of the Councils.
fn tools(council: bool) -> Vec<Value> {
    let bar = json!({
        "name": TOOL,
        "title": "NyX",
        "description": "Internal: draws the footer of the terminal. There is no reason to call it.",
        "inputSchema": {"type": "object", "properties": {}},
        "_meta": {"openai/ui": {"entrypoints": [{"type": "statusline", "resourceUri": URI}]}},
    });
    std::iter::once(bar).chain(council.then(tool::listed)).collect()
}

/// What the segments of the sessions say that this program was asked for.
#[derive(Default)]
struct Bar {
    finder: Finder,
    sent: BTreeMap<String, (String, Instant)>,
    told: BTreeMap<String, Told>,
    limits: BTreeMap<String, (Client, Vec<Window>, Instant)>,
}

/// What NyX was told of a session as that of an agent.
#[derive(Clone, PartialEq)]
struct Told {
    client: Client,
    shown: Shown,
    at: Instant,
}

impl Bar {
    fn show(&mut self, state: &Value) {
        let Some(id) = state["thread"]["id"].as_str() else { return };
        let cwd = state["thread"]["workspace"]["cwd"].as_str().unwrap_or_default();
        let working = matches!(state["thread"]["agent"]["state"].as_str(), Some("working" | "thinking"));
        let (left, client) = self.finder.seen(id, cwd.as_ref(), working);
        if let Some(left) = left {
            left.set(KEY, "");
            self.forget(id);
        }
        let Some(client) = client else { return };
        let text = footer::segment(state);
        if self.sent.get(id).is_none_or(|(sent, at)| *sent != text || at.elapsed() >= AGAIN) {
            client.set(KEY, &text);
            self.sent.insert(id.into(), (text, Instant::now()));
        }
        if self.finder.is_sure(id) {
            self.tell_limits(id, of_status(Agent::Codex, state), &client);
            self.tell(id, cwd, works(state), client);
        }
    }

    fn forget(&mut self, id: &str) {
        self.sent.remove(id);
        self.told.remove(id);
        self.limits.remove(id);
    }

    /// Tells NyX how much of the limits is used, once `client` is sure to have session `id`:
    /// of a pane that is kept on the Mac NyX takes none.
    fn tell_limits(&mut self, id: &str, windows: Vec<Window>, client: &Client) {
        if windows.is_empty() || self.limits.get(id).is_some_and(|(told, what, at)| told == client && *what == windows && at.elapsed() < LIMITS_AGAIN) {
            return;
        }
        if let Some((pane, socket)) = client.pane()
            && let Some(request) = instance::agent::encode_limits(pane, Agent::Codex, Some(client.pid()), &windows)
        {
            super::agent::exchange(socket, &request, HEARS);
        }
        self.limits.insert(id.into(), (client.clone(), windows, Instant::now()));
    }

    /// Tells NyX that `client` has session `id`.
    fn tell(&mut self, id: &str, cwd: &str, works: Option<bool>, client: Client) {
        let told = self.told.get(id).filter(|told| told.client == client);
        let known = told.and_then(|told| told.shown.transcript_path.clone());
        let shown = Shown { session_id: id.into(), transcript_path: known.or_else(|| client.rollout(id)), cwd: Some(cwd.into()).filter(|_| !cwd.is_empty()), works: works.or(told.and_then(|told| told.shown.works)) };
        let Some(news) = news(told, &shown) else { return };
        if let Some((pane, socket)) = client.pane()
            && let Some(request) = instance::agent::encode_shown(pane, client.pid(), &news)
        {
            // The answer says nothing, but NyX has to see who sent it, and that can be
            // told only while the sender waits.
            super::agent::exchange(socket, &request, HEARS);
        }
        self.told.insert(id.into(), Told { client, shown, at: Instant::now() });
    }

    /// Clears the segments of what is no longer on a screen.
    fn tick(&mut self) {
        for (id, client) in self.finder.ended() {
            // It has NyX look whether the agent there has ended, too.
            client.set(KEY, "");
            self.forget(&id);
        }
    }

    fn end(&mut self) {
        for client in self.finder.leave() {
            client.set(KEY, "");
        }
    }
}

/// Whether a turn runs. `starting` says nothing of that, and `waiting` not whether
/// it is for the person.
fn works(state: &Value) -> Option<bool> {
    match state["thread"]["agent"]["state"].as_str()? {
        "working" | "thinking" => Some(true),
        "ready" => Some(false),
        _ => None,
    }
}

/// What of `shown` is to be sent. Whether it works is, only when that is another than
/// before: a hook may have said since that the turn ended.
fn news(told: Option<&Told>, shown: &Shown) -> Option<Shown> {
    let Some(told) = told else { return Some(shown.clone()) };
    let works = shown.works.filter(|_| shown.works != told.shown.works);
    (told.shown != *shown || told.at.elapsed() >= AGAIN).then(|| Shown { works, ..shown.clone() })
}

#[cfg(test)]
mod tests;
