//! What runs in the panes: shells, of which two have the name of an agent.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::nyx::{Nyx, Top};

pub const CLAUDE: u64 = 7;
pub const CODEX: u64 = 8;
pub const SHELL: u64 = 9;
pub const THREAD: &str = "thread-one-0001";
const BIN: &str = env!("CARGO_BIN_EXE_nyx");

/// A process of a pane: what it runs are its children, as with the real ones.
fn pane(program: PathBuf, top: &Top, nyx: &Nyx, pane: u64) -> Command {
    let mut command = Command::new(program);
    command
        .args(["--noprofile", "--norc"])
        .current_dir(top.path("work"))
        .env("HOME", top.path("home"))
        .env("NYX_PANE", format!("{}:{pane}", nyx.pid()))
        .env("NYX_SOCKET", &nyx.socket)
        .env("NYX_BIN", BIN)
        .env_remove("CODEX_THREAD_ID")
        .env_remove("PWD")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    command
}

/// A shell, or Claude Code: both run `nyx council` as a command.
pub struct Agent {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    /// For the files of what it runs beside.
    files: PathBuf,
    beside: usize,
}

impl Agent {
    pub fn shell(top: &Top, nyx: &Nyx) -> Self {
        Self::start("/bin/bash".into(), top, nyx, SHELL)
    }

    pub fn claude(top: &Top, nyx: &Nyx) -> Self {
        Self::start(top.path("bin/claude"), top, nyx, CLAUDE)
    }

    fn start(program: PathBuf, top: &Top, nyx: &Nyx, id: u64) -> Self {
        let mut child = pane(program, top, nyx, id).spawn().unwrap();
        let (input, output) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        Self { child, input, output, files: top.path(&format!("pane{id}-{}", nyx.pid())), beside: 0 }
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Runs a line of shell. What it printed comes back, up to its exit status.
    fn line(&mut self, line: &str) -> (i32, String) {
        writeln!(self.input, "{line}\necho \"<<$?>>\"").unwrap();
        let mut all = String::new();
        loop {
            let mut one = String::new();
            assert!(self.output.read_line(&mut one).unwrap() > 0, "the shell ended after {line}: {all}");
            if let Some(status) = one.trim().strip_prefix("<<").and_then(|end| end.strip_suffix(">>")) {
                return (status.parse().unwrap(), all);
            }
            all.push_str(&one);
        }
    }

    pub fn runs_with(&mut self, words: &str, body: Option<&str>, env: &[(&str, &str)]) -> (i32, Value) {
        let env: String = env.iter().map(|(name, value)| format!("{name}={value} ")).collect();
        let body = body.map_or_else(|| "</dev/null".to_string(), |body| format!("<<'END_OF_BODY'\n{body}\nEND_OF_BODY"));
        let (status, text) = self.line(&format!("{env}\"$NYX_BIN\" council {words} 2>/dev/null {body}"));
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// `nyx council` with these words. The status, and the answer.
    pub fn runs(&mut self, words: &str, body: Option<&str>) -> (i32, Value) {
        self.runs_with(words, body, &[])
    }

    pub fn ok(&mut self, words: &str) -> Value {
        let (status, answer) = self.runs(words, None);
        assert!(status == 0 && answer["ok"] == true, "{words}: {status} {answer}");
        answer
    }

    pub fn ok_with(&mut self, words: &str, body: &str) -> Value {
        let (status, answer) = self.runs(&format!("{words} --json -"), Some(body));
        assert!(status == 0 && answer["ok"] == true, "{words}: {status} {answer}");
        answer
    }

    pub fn wake(&mut self) -> (i32, String) {
        self.begin_wake().end()
    }

    /// Runs it beside, as Claude Code runs its hook.
    pub fn begin_wake(&mut self) -> Beside {
        let file = self.begin("\"$NYX_BIN\" council wake </dev/null");
        // It is there once it has asked; a newer one counts only after this.
        std::thread::sleep(Duration::from_millis(300));
        Beside(file)
    }

    /// Says `many` things, one after the other, while the test goes on.
    pub fn begin_talk(&mut self, name: &str, many: usize) -> Talk {
        let line = format!("for n in $(seq {many}); do \"$NYX_BIN\" council say \"word $n\" --op op_{name}_$n </dev/null 2>/dev/null | grep -q '\"ok\":true' && echo op_{name}_$n; done");
        Talk(Beside(self.begin(&line)))
    }

    fn begin(&mut self, line: &str) -> PathBuf {
        self.beside += 1;
        let file = PathBuf::from(format!("{}-{}", self.files.display(), self.beside));
        let out = file.display();
        // By another shell: a part of this one would have the name of the agent too.
        std::fs::write(file.with_extension("sh"), format!("{line}\necho \"<<$?>>\"\n")).unwrap();
        self.line(&format!("/bin/sh {} >{out} 2>&1 &", file.with_extension("sh").display()));
        file
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What runs beside, by the file that it writes.
pub struct Beside(PathBuf);

impl Beside {
    fn text(&self) -> Option<(i32, String)> {
        let text = std::fs::read_to_string(&self.0).unwrap_or_default();
        let (said, status) = text.trim_end().strip_suffix(">>")?.rsplit_once("<<")?;
        Some((status.parse().ok()?, said.trim_end().to_string()))
    }

    pub fn is_over(&self) -> bool {
        self.text().is_some()
    }

    /// The exit status, and what it wrote.
    pub fn end(&self) -> (i32, String) {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(end) = self.text() {
                return end;
            }
            assert!(Instant::now() < until, "it does not end: {:?}", std::fs::read_to_string(&self.0));
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

pub struct Talk(Beside);

impl Talk {
    /// The `op`s of those that had `ok`.
    pub fn done(&mut self) -> Vec<String> {
        self.0.end().1.lines().map(String::from).collect()
    }
}

/// Codex with its tool server, and what it sends to that.
pub struct Codex {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    pub thread: String,
    calls: usize,
}

impl Codex {
    pub fn start(top: &Top, nyx: &Nyx) -> Self {
        // The server is a child of it, and has its pipes.
        let mut child = pane(top.path("bin/codex"), top, nyx, CODEX).args(["-c", "\"$NYX_BIN\" codex-statusline; exit"]).spawn().unwrap();
        let (input, output) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        let mut codex = Self { child, input, output, thread: THREAD.into(), calls: 0 };
        let tools = codex.asks("tools/list", json!({}));
        assert!(tools["tools"].as_array().unwrap().iter().any(|tool| tool["name"] == "council"), "{tools}");
        codex
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    fn asks(&mut self, method: &str, params: Value) -> Value {
        self.calls += 1;
        writeln!(self.input, "{}", json!({ "jsonrpc": "2.0", "id": self.calls, "method": method, "params": params })).unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0, "the tool server ended");
        let answer: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(answer["id"], self.calls, "{answer}");
        answer["result"].clone()
    }

    /// A call of the tool, as Codex makes it. Null when NyX was not reached.
    pub fn says(&mut self, arguments: Value) -> Value {
        let call = format!("call_{}_{}", self.pid(), self.calls);
        let meta = json!({ "callId": call, "threadId": self.thread, "x-codex-turn-metadata": { "model": "m", "codex_version": "0.180.0", "thread_source": "user" } });
        let result = self.asks("tools/call", json!({ "_meta": meta, "name": "council", "arguments": arguments }));
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap_or(Value::Null)
    }

    pub fn ok(&mut self, arguments: Value) -> Value {
        let answer = self.says(arguments.clone());
        assert_eq!(answer["ok"], true, "{arguments}: {answer}");
        answer
    }
}

impl Drop for Codex {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
