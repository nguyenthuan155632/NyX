//! The tool `council`: how a session of Codex speaks to the Council it has a seat in.
//!
//! Codex starts one such program for each session and puts into each call which session it
//! is (`threadId`) and a name for the call (`callId`). The model writes neither. NyX takes
//! the session from there and from nowhere else, and the name keeps a call that Codex makes
//! again from being done twice. What the tool says goes to `nyx council` by the same way;
//! nothing that only the person does can be said with it.

use std::collections::BTreeMap;
use std::io::Write;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use nyx_council::{OpId, wire};
use serde_json::{Value, json};

use super::clients::showing;
use crate::cli::council::asking::{To, ask_while};
use crate::instance::council::{Said, Way};

pub const NAME: &str = "council";

/// How the tool is told to Codex. The fields are those of the verbs; `help` has them all.
pub fn listed() -> Value {
    let text = json!({"type": "string"});
    let texts = json!({"type": "array", "items": {"type": "string"}});
    let things = json!({"type": "array", "items": {"type": "object", "additionalProperties": true}});
    let mut fields = serde_json::Map::new();
    let verbs: Vec<&str> = wire::VERBS.iter().map(|verb| verb.name).collect();
    fields.insert("verb".into(), json!({"type": "string", "enum": verbs, "description": "What to do. `help` says how each is used, and `brief` what you have to do."}));
    fields.insert("args".into(), json!({"type": "array", "items": {"type": "string"}, "description": "The words behind the verb, as on a command line, where they have no name of their own."}));
    for name in ["code", "text", "title", "summary", "decision", "envelope", "say", "why", "concern", "kind", "brings", "about", "id", "branch", "ack", "do", "task", "choice", "shows", "command", "hypothesis", "outcome"] {
        fields.insert(name.into(), text.clone());
    }
    for name in ["because", "cites", "evidence", "files", "area", "checks"] {
        fields.insert(name.into(), texts.clone());
    }
    for name in ["claims", "map"] {
        fields.insert(name.into(), things.clone());
    }
    fields.insert("for".into(), json!({"type": "integer", "description": "With `wait`: how many seconds, at most 25."}));
    json!({
        "name": NAME,
        "title": "NyX Council",
        "description": "Speaks to the NyX Council that this session has a seat in, if it was invited to one. Begin with {\"verb\":\"join\",\"code\":\"…\"} from the invitation. Each answer is JSON and says what is due next. Other fields that a verb takes, such as `if_supported`, go beside these.",
        "inputSchema": {"type": "object", "properties": fields, "required": ["verb"], "additionalProperties": true},
    })
}

/// The calls that are not answered yet, by the number Codex gave them.
#[derive(Clone, Default)]
pub struct Calls(Arc<Mutex<BTreeMap<String, Call>>>);

#[derive(Default)]
struct Call {
    over: bool,
    stream: Option<UnixStream>,
}

impl Calls {
    /// Takes a message of Codex if it is for this tool, and answers it from a thread of its
    /// own.
    pub fn takes(&self, line: &str) -> bool {
        // Most messages are those of the footer.
        if !line.contains(NAME) && !line.contains("notifications/cancelled") {
            return false;
        }
        let Ok(request) = serde_json::from_str::<Value>(line) else { return false };
        let params = &request["params"];
        match request["method"].as_str() {
            Some("notifications/cancelled") => {
                self.cancel(&params["requestId"].to_string());
                true
            }
            Some("tools/call") if params["name"] == NAME && request.get("id").is_some() => {
                self.begin(request["id"].clone(), params.clone());
                true
            }
            _ => false,
        }
    }

    fn all<T>(&self, work: impl FnOnce(&mut BTreeMap<String, Call>) -> T) -> T {
        work(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Codex does not want the answer any more: NyX hears it by the end of the connection.
    fn cancel(&self, id: &str) {
        self.all(|calls| {
            if let Some(call) = calls.get_mut(id) {
                call.over = true;
                call.stream.take().map(|stream| stream.shutdown(Shutdown::Both));
            }
        });
    }

    fn begin(&self, id: Value, params: Value) {
        let (calls, key, own) = (self.clone(), id.to_string(), id.clone());
        self.all(|calls| calls.insert(key.clone(), Call::default()));
        let run = move || {
            let said = result(reach(&params), &params, |stream| {
                calls.all(|calls| match calls.get_mut(&key) {
                    Some(call) if !call.over => {
                        call.stream = stream.try_clone().ok();
                        true
                    }
                    _ => false,
                })
            });
            let over = calls.all(|calls| calls.remove(&key)).is_none_or(|call| call.over);
            if !over {
                reply(&own, &said);
            }
        };
        if let Err(err) = std::thread::Builder::new().name("nyx-council-call".into()).spawn(run) {
            self.all(|calls| calls.remove(&id.to_string()));
            reply(&id, &failed(&err.to_string()));
        }
    }
}

/// One line at once: the lock of standard output is held for all of it.
fn reply(id: &Value, result: &Value) {
    let line = json!({"jsonrpc": "2.0", "id": id, "result": result});
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

fn failed(why: &str) -> Value {
    json!({"content": [{"type": "text", "text": format!("The Council was not reached: {why}.")}], "isError": true})
}

/// The name of a call, for good. Codex counts them within a session.
fn op(call: &str, thread: &str) -> Option<String> {
    let clean = |text: &str| text.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).collect::<String>();
    let (call, thread) = (clean(call), clean(thread));
    let last = |text: &str, n: usize| text[text.len().saturating_sub(n)..].to_string();
    let op = format!("{}.{}", last(&call, 60), last(&thread, 12));
    Some(op).filter(|op| !call.is_empty() && !thread.is_empty() && OpId::from(op.as_str()).is_form())
}

/// Who calls, as Codex puts it beside the words of the model.
fn said(meta: &Value) -> Said {
    let turn = &meta["x-codex-turn-metadata"];
    let text = |value: &Value| value.as_str().map(String::from);
    Said { thread: text(&meta["threadId"]), shows: None, model: text(&turn["model"]), version: text(&turn["codex_version"]), helper: turn["thread_source"] == "subagent" }
}

/// The NyX of the Codex that shows the session; before that can be told, the one that this
/// program was started in.
fn reach(params: &Value) -> To {
    let mut said = said(&params["_meta"]);
    let client = said.thread.as_deref().and_then(showing);
    if let Some(client) = &client
        && let Some((pane, socket)) = client.pane()
    {
        said.shows = Some(client.pid());
        return To { socket: Some(socket.into()), pane: Some(pane.into()), said };
    }
    To { socket: std::env::var_os("NYX_SOCKET").map(PathBuf::from), pane: std::env::var("NYX_PANE").ok(), said }
}

/// What Codex gets. A refusal is an answer as any other: the model can read it, and mend it.
fn result(to: To, params: &Value, goes_on: impl Fn(&UnixStream) -> bool) -> Value {
    let mut body = params["arguments"].clone();
    let Some(map) = body.as_object_mut() else { return answered(&wire::help(None).unwrap_or_default()) };
    let call = params["_meta"]["callId"].as_str().unwrap_or_default();
    if map.get("op").is_none_or(Value::is_null)
        && let Some(op) = op(call, to.said.thread.as_deref().unwrap_or_default())
    {
        map.insert("op".into(), op.into());
    }
    match ask_while(&to, Way::Tool, body, goes_on) {
        Ok(answer) => answered(&answer),
        Err(why) => failed(&why),
    }
}

fn answered(answer: &Value) -> Value {
    json!({"content": [{"type": "text", "text": answer.to_string()}]})
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::os::unix::net::UnixListener;

    use super::*;

    fn params() -> Value {
        json!({"_meta": {"callId": "call_42", "threadId": "01a2d43d-b7b6-7f53-95ae-d50cd3865427", "x-codex-turn-metadata": {"model": "gpt-5.2-codex", "codex_version": "0.180.0", "thread_source": "user"}}, "name": "council", "arguments": {"verb": "say", "text": "x"}})
    }

    #[test]
    fn who_calls_is_what_codex_says_and_not_the_model() {
        let mut lies = params();
        lies["arguments"]["threadId"] = "another".into();
        let of = said(&lies["_meta"]);
        assert_eq!((of.thread.as_deref(), of.model.as_deref(), of.version.as_deref(), of.helper), (Some("01a2d43d-b7b6-7f53-95ae-d50cd3865427"), Some("gpt-5.2-codex"), Some("0.180.0"), false));
        lies["_meta"]["x-codex-turn-metadata"]["thread_source"] = "subagent".into();
        assert!(said(&lies["_meta"]).helper);
        assert_eq!(said(&Value::Null), Said::default());
    }

    #[test]
    fn a_call_has_the_same_op_when_it_is_made_again_and_no_other_has() {
        assert_eq!(op("call_42", "01a2-d50cd3865427").unwrap(), "call_42.d50cd3865427");
        assert_ne!(op("call_42", "a-111111111111"), op("call_42", "a-222222222222"));
        assert!(op(&"x y/".repeat(90), "t-1").is_some_and(|op| op.len() <= 80));
        assert_eq!((op("", "t"), op("c", "")), (None, None));
    }

    #[test]
    fn it_is_listed_with_every_verb_and_no_act_of_the_person() {
        let tool = listed();
        let verbs = tool["inputSchema"]["properties"]["verb"]["enum"].as_array().unwrap();
        assert_eq!(verbs.len(), wire::VERBS.len());
        for act in ["approve", "open", "rule", "close", "wakes", "vouch", "new"] {
            assert!(!verbs.iter().any(|verb| verb == act), "{act}");
        }
        assert_eq!(super::super::tools(false).len(), 1);
        assert_eq!(super::super::tools(true)[1]["name"], NAME);
    }

    #[test]
    fn the_answer_of_nyx_comes_back_and_a_nyx_that_is_gone_is_an_error() {
        let socket = PathBuf::from(format!("/tmp/nyx-council-tool-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let app = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = [0; 4096];
            let n = stream.read(&mut bytes).unwrap();
            stream.write_all(b"ok\n{\"ok\":false,\"error\":\"sealed\",\"say\":\"Not yet.\"}").unwrap();
            String::from_utf8_lossy(&bytes[..n]).into_owned()
        });
        let to = || To { socket: Some(socket.clone()), pane: Some("1:2".into()), said: said(&params()["_meta"]) };
        let said = result(to(), &params(), |_| true);
        assert!(said["isError"].is_null() && said["content"][0]["text"].as_str().unwrap().contains("Not yet."), "{said}");
        let sent = app.join().unwrap();
        assert!(sent.starts_with("nyx 1 council 1:2 tool ") && sent.contains(" thread=01a2d43d-") && sent.contains("\"op\":\"call_42.d50cd3865427\""), "{sent}");
        std::fs::remove_file(&socket).unwrap();
        assert_eq!(result(to(), &params(), |_| true)["isError"], true);
    }

    #[test]
    fn one_that_is_given_up_is_let_go() {
        let calls = Calls::default();
        for other in ["{\"method\":\"tools/list\",\"id\":1}", "council nonsense", "{\"method\":\"tools/call\",\"id\":1,\"params\":{\"name\":\"statusline\",\"x\":\"council\"}}"] {
            assert!(!calls.takes(other), "{other}");
        }
        let (here, mut there) = UnixStream::pair().unwrap();
        calls.all(|calls| calls.insert("7".into(), Call { over: false, stream: Some(here) }));
        assert!(calls.takes("{\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":7}}"));
        assert_eq!(there.read(&mut [0; 8]).unwrap(), 0, "NyX sees that nobody waits");
        assert!(calls.all(|calls| calls["7"].over));
    }
}
