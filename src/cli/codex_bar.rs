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

mod clients;
mod footer;

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use clients::Finder;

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
    loop {
        match rx.recv_timeout(TICK) {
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
        "tools/list" => json!({"tools": [{
            "name": TOOL,
            "title": "NyX",
            "description": "Internal: draws the footer of the terminal. There is no reason to call it.",
            "inputSchema": {"type": "object", "properties": {}},
            "_meta": {"openai/ui": {"entrypoints": [{"type": "statusline", "resourceUri": URI}]}},
        }]}),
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

/// What the segments of the sessions say that this program was asked for.
#[derive(Default)]
struct Bar {
    finder: Finder,
    sent: BTreeMap<String, (String, Instant)>,
}

impl Bar {
    fn show(&mut self, state: &Value) {
        let Some(id) = state["thread"]["id"].as_str() else { return };
        let cwd = state["thread"]["workspace"]["cwd"].as_str().unwrap_or_default();
        let working = matches!(state["thread"]["agent"]["state"].as_str(), Some("working" | "thinking"));
        let (left, client) = self.finder.seen(id, cwd.as_ref(), working);
        if let Some(left) = left {
            left.set(KEY, "");
            self.sent.remove(id);
        }
        let Some(client) = client else { return };
        let text = footer::segment(state);
        if self.sent.get(id).is_none_or(|(sent, at)| *sent != text || at.elapsed() >= AGAIN) {
            client.set(KEY, &text);
            self.sent.insert(id.into(), (text, Instant::now()));
        }
    }

    /// Clears the segments of what is no longer on a screen.
    fn tick(&mut self) {
        for (id, client) in self.finder.ended() {
            client.set(KEY, "");
            self.sent.remove(&id);
        }
    }

    fn end(&mut self) {
        for client in self.finder.leave() {
            client.set(KEY, "");
        }
    }
}

#[cfg(test)]
mod tests;
