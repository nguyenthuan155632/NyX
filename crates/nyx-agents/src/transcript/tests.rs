use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use super::notice_tests::noted;
use super::*;
use crate::hook::Agent;
use crate::text::CUT;

const CLAUDE: &str = include_str!("../../tests/fixtures/transcripts/claude.jsonl");
const CODEX: &str = include_str!("../../tests/fixtures/transcripts/codex.jsonl");

/// A file of its own for a test, gone when the test is over.
pub(crate) struct Temp(pub PathBuf);

impl Temp {
    pub fn new(name: &str, text: &str) -> Temp {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("nyx-agents-{}-{}-{name}.jsonl", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::write(&path, text).unwrap();
        Temp(path)
    }

    pub fn append(&self, text: &str) {
        OpenOptions::new().append(true).open(&self.0).unwrap().write_all(text.as_bytes()).unwrap();
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The conversation in the file, read in calls of the least size.
fn read(agent: Agent, path: &Path) -> (Conversation, usize) {
    let (mut tail, mut all, mut skipped) = (Tail::from_start(path), Conversation::new(agent), 0);
    loop {
        let batch = tail.poll(1).unwrap();
        skipped += batch.skipped;
        batch.lines.iter().for_each(|line| drop(all.feed(line)));
        if !batch.more {
            return (all, skipped);
        }
    }
}

/// Each item in a line: what it is, its id and what it says.
fn told(items: &[Item]) -> Vec<String> {
    let one = |item: &Item| match item {
        Item::Prompt { id, text, .. } => format!("prompt {id}: {text}"),
        Item::Message { id, markdown } => format!("message {id}: {markdown}"),
        Item::Thought { .. } | Item::Notice(_) => noted(item),
        Item::Step(step) => {
            let mut line = format!("{:?} {}: {}", step.kind, step.id, step.title);
            for (name, part) in [("note", &step.note), ("result", &step.result)] {
                line += &part.as_ref().map(|part| format!(" | {name} {part}")).unwrap_or_default();
            }
            if let (Some(added), Some(removed)) = (step.added, step.removed) {
                line += &format!(" | +{added} -{removed}");
            }
            for (flag, set) in [("failed", step.failed), ("pending", step.pending), ("detail", step.detail_ref.is_some())] {
                line += &if set { format!(" | {flag}") } else { String::new() };
            }
            line
        }
    };
    items.iter().map(one).collect()
}

fn step<'a>(all: &'a Conversation, id: &str) -> &'a Step {
    all.items().iter().find_map(|item| if let Item::Step(step) = item { Some(step).filter(|step| step.id == id) } else { None }).expect("the step")
}

#[test]
fn a_transcript_of_claude_is_read_as_a_conversation() {
    let file = Temp::new("claude", CLAUDE);
    let (all, skipped) = read(Agent::Claude, &file.0);
    assert_eq!(skipped, 1, "the line that is too long");
    assert_eq!(
        told(all.items()),
        [
            "prompt u1: The auth tests time out. Find out why and fix it.",
            "thought u2: The person wants the timeout found.",
            "message u3: I'll read the auth code first.",
            "Read toolu_r0: Read 3 files | note timeout.ts, session.ts, auth.test.ts",
            "message u10: The timeout is **50 ms**, which is shorter than the slowest login. I'll raise it.",
            "Edit toolu_e1: Edited timeout.ts | +2 -1 | detail",
            "Run toolu_b1: Ran pnpm test auth | note Run the auth tests | result 25 passed | detail",
            "Run toolu_b2: Ran pnpm lint --max-warnings 0 | note Lint the project | result exit 1 | failed | detail",
            "Other toolu_q1: Asked: The linter forbids 5_000. What should I do? | result Write 5000",
            "prompt u22: /model",
            "Read toolu_i1: Read login.png",
            "Edit toolu_w1: Created timeouts.md | +3 -0 | detail",
            "Search toolu_g1: Searched for TIMEOUT_MS",
            "Worked sys1: Worked for 41s | -",
            "Interrupted u29: Request interrupted by user for tool use | -",
            "prompt u30: Now build it.",
            "Run toolu_p1: Run pnpm build | note Build the project | pending",
        ]
    );
    assert_eq!(step(&all, "toolu_b1").excerpt.as_deref(), Some("> shop@1.0.0 test\n> vitest run auth\n\n ✓ test/auth.test.ts (25 tests) 412ms\n\n Test Files  1 passed (1)\n      Tests  25 passed (25)\n   Duration  1.02s"));
    assert!(step(&all, "toolu_b2").excerpt.as_deref().is_some_and(|end| end.ends_with("✖ 1 problem (1 error, 0 warnings)")));
    // Neither a picture nor the whole of a file that was changed is kept.
    let kept = format!("{all:?}");
    assert!(!kept.contains("iVBOR") && !kept.contains("filler line") && !kept.contains("TIMEOUT_MS = 50"), "only places are kept of results");
}

#[test]
fn the_detail_of_a_step_is_read_when_it_is_asked_for() {
    let file = Temp::new("detail", CLAUDE);
    let (all, _) = read(Agent::Claude, &file.0);
    let detail = |id: &str| all.detail(&file.0, id).unwrap();
    let diff = ["@@ -1,3 +1,4 @@", " import { now } from './clock';", " ", "-export const TIMEOUT_MS = 50;", "+// Long enough for the slowest login.", "+export const TIMEOUT_MS = 5_000;"];
    assert_eq!(detail("toolu_e1"), Some(StepDetail::Diff(diff.map(String::from).to_vec())));
    assert_eq!(detail("toolu_w1"), Some(StepDetail::Diff(["+# Timeouts", "+", "+Login waits five seconds."].map(String::from).to_vec())));
    assert!(matches!(detail("toolu_b1"), Some(StepDetail::Output(text)) if text.contains("Tests  25 passed (25)")));
    assert!(matches!(detail("toolu_b2"), Some(StepDetail::Output(text)) if text.starts_with("Exit code 1\n")));
    for none in ["toolu_r0", "toolu_r1", "toolu_i1", "toolu_q1", "toolu_g1", "toolu_p1", "u1", "nothing"] {
        assert_eq!(detail(none), None, "{none}");
    }
    // The line of another call is no detail of this one.
    let other = read_at(&file.0, all.place("toolu_b1").unwrap()).unwrap();
    assert_eq!(all.detail_in("toolu_e1", &other), None);
    assert_eq!(all.detail_in("toolu_e1", "not a line"), None);
}

#[test]
fn a_step_is_pending_until_its_result_changes_it() {
    let lines: Vec<&str> = CLAUDE.lines().collect();
    let mut all = Conversation::new(Agent::Claude);
    let feed = |all: &mut Conversation, text: &str| all.feed(&Line { offset: 0, text: text.to_string() });
    let at = |needle: &str| *lines.iter().find(|line| line.contains(needle)).expect("in the fixture");
    assert_eq!(feed(&mut all, at("\"name\":\"Bash\",\"input\":{\"command\":\"pnpm test auth\"")), [Update::Added(0)]);
    assert!(step(&all, "toolu_b1").pending && step(&all, "toolu_b1").result.is_none());
    // The same line again changes nothing.
    assert_eq!(feed(&mut all, at("\"name\":\"Bash\",\"input\":{\"command\":\"pnpm test auth\"")), [Update::Changed(0)]);
    assert_eq!(all.items().len(), 1);
    assert_eq!(feed(&mut all, at("\"tool_use_id\":\"toolu_b1\"")), [Update::Changed(0)]);
    assert_eq!((step(&all, "toolu_b1").pending, step(&all, "toolu_b1").result.as_deref()), (false, Some("25 passed")));
    // Files read one after another are one step, pending while one of them is.
    for (i, updates) in [[Update::Added(1)], [Update::Changed(1)], [Update::Changed(1)]].iter().enumerate() {
        assert_eq!(&feed(&mut all, at(&format!("\"id\":\"toolu_r{i}\"")))[..], updates);
    }
    assert_eq!(told(&all.items()[1..]), ["Read toolu_r0: Read 3 files | note timeout.ts, session.ts, auth.test.ts | pending"]);
    feed(&mut all, at("\"tool_use_id\":\"toolu_r0\""));
    feed(&mut all, at("\"tool_use_id\":\"toolu_r2\""));
    assert!(step(&all, "toolu_r0").pending);
    assert_eq!(feed(&mut all, at("\"tool_use_id\":\"toolu_r1\"")), [Update::Changed(1)]);
    assert!(!step(&all, "toolu_r0").pending);
    // What was said in between starts another step.
    feed(&mut all, at("I'll read the auth code first."));
    assert_eq!(feed(&mut all, at("\"id\":\"toolu_i1\"")), [Update::Added(3)]);
}

#[test]
fn older_lines_are_put_in_front_page_by_page() {
    let file = Temp::new("pages", CLAUDE);
    let (whole, _) = read(Agent::Claude, &file.0);
    // From every line on: what follows it first, then what lies before.
    let starts: Vec<usize> = CLAUDE.match_indices('\n').map(|(at, _)| at + 1).collect();
    for start in starts {
        let mut all = Conversation::new(Agent::Claude);
        let mut later = Backward::new(&file.0, CLAUDE.len() as u64);
        let mut pages = Vec::new();
        while !later.done() {
            pages.push(later.page(1 << 24).unwrap());
        }
        let lines: Vec<Line> = pages.into_iter().flatten().collect();
        lines.iter().filter(|line| line.offset >= start as u64 && line.text.len() < 4096).for_each(|line| drop(all.feed(line)));
        let mut back = Backward::new(&file.0, start as u64);
        while !back.done() {
            all.prepend(&back.page(1).unwrap());
        }
        assert_eq!(told(all.items()), told(whole.items()), "from {start}");
        for id in ["toolu_e1", "toolu_b1", "toolu_b2", "toolu_w1", "toolu_r1"] {
            assert_eq!(all.detail(&file.0, id).unwrap(), whole.detail(&file.0, id).unwrap(), "{id} from {start}");
        }
    }
}

#[test]
fn a_tail_from_the_end_shows_what_comes_and_then_what_was() {
    let cut = CLAUDE.find("{\"parentUuid\":\"u29\"").expect("the last prompt of the fixture");
    let file = Temp::new("live", &CLAUDE[..cut]);
    let mut tail = Tail::from_end(&file.0).unwrap();
    let mut all = Conversation::new(Agent::Claude);
    assert!(tail.poll(1 << 20).unwrap().lines.is_empty());
    file.append(&CLAUDE[cut..]);
    tail.poll(1 << 20).unwrap().lines.iter().for_each(|line| drop(all.feed(line)));
    assert_eq!(told(all.items()), ["prompt u30: Now build it.", "Run toolu_p1: Run pnpm build | note Build the project | pending"]);
    // The half of a line at its end is given once it is whole.
    file.append("xt\",\"text\":\"Built.\"}]}}\n");
    tail.poll(1 << 20).unwrap().lines.iter().for_each(|line| drop(all.feed(line)));
    assert_eq!(told(all.items()).last().map(String::as_str), Some("message u32: Built."));
    let mut back = tail.backward();
    all.prepend(&back.page(8 * 1024).unwrap());
    assert!(!back.done() && all.items().len() > 3 && matches!(&all.items()[all.items().len() - 3], Item::Prompt { .. }));
    all.keep_last(2);
    assert_eq!(told(all.items()), ["Run toolu_p1: Run pnpm build | note Build the project | pending", "message u32: Built."]);
    assert_eq!(all.feed(&Line { offset: 0, text: json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "toolu_p1", "content": "ok" }] }, "toolUseResult": { "stdout": "ok", "stderr": "" } }).to_string() }), [Update::Changed(0)]);
    all.clear();
    assert!(all.items().is_empty() && all.place("toolu_p1").is_none());
}

/// The lines of a call of `tool` and of its result `said`, refused in this way.
fn refused(tool: &str, input: serde_json::Value, said: &str, kind: Option<&str>) -> [Line; 2] {
    let call = json!({ "type": "assistant", "uuid": "a", "message": { "content": [{ "type": "tool_use", "id": "t1", "name": tool, "input": input }] } });
    let mut result = json!({ "type": "user", "uuid": "b", "message": { "content": [{ "type": "tool_result", "tool_use_id": "t1", "is_error": true, "content": said }] }, "toolUseResult": format!("Error: {said}") });
    if let Some(kind) = kind {
        result["toolDenialKind"] = kind.into();
    }
    [call, result].map(|line| Line { offset: 0, text: line.to_string() })
}

#[test]
fn a_step_that_was_not_let_run_does_not_say_that_it_ran() {
    let steps = |lines: [Line; 2]| {
        let mut all = Conversation::new(Agent::Claude);
        all.feed(&lines[0]);
        let asked = told(all.items());
        all.feed(&lines[1]);
        // The same line twice says the same.
        let once = told(all.items())[0].clone();
        all.feed(&lines[1]);
        assert_eq!(told(all.items())[0], once);
        (asked, once)
    };
    let bash = || json!({ "command": "touch wrong.txt" });
    let (asked, denied) = steps(refused("Bash", bash(), crate::answer::DENIED, Some("permission-rule")));
    assert_eq!((&*asked[0], &*denied), ("Run t1: Run touch wrong.txt | pending", "Run t1: Denied touch wrong.txt | result not run | failed"));
    // An older Claude Code says it with the words alone.
    assert_eq!(steps(refused("Edit", json!({ "file_path": "/w/a.ts" }), "The user doesn't want to proceed with this tool use. The tool use was rejected", None)).1, "Edit t1: Denied a.ts | result not done | failed");
    assert_eq!(steps(refused("Read", json!({ "file_path": "/w/a.ts" }), "Permission denied", Some("user-rejected"))).1, "Read t1: Denied a.ts | result not done | failed");
    assert_eq!(steps(refused("Grep", json!({ "pattern": "x" }), "no", Some("cancelled"))).1, "Search t1: Denied x | result not done | failed | detail");
    // Why a rule said no is shown. What was interrupted, or failed, did run.
    assert!(steps(refused("Bash", bash(), "Reason: it deletes", Some("automode-blocked"))).1.ends_with("failed | detail"));
    assert_eq!(steps(refused("Bash", bash(), "Exit code 1", None)).1, "Run t1: Ran touch wrong.txt | result exit 1 | failed | detail");
    assert!(steps(refused("Bash", bash(), "stopped", Some("interrupted"))).1.starts_with("Run t1: Ran touch"));
}

#[test]
fn what_codex_was_not_let_do_was_not_done() {
    let one = |item: serde_json::Value| {
        let mut all = Conversation::new(Agent::Codex);
        all.feed(&Line { offset: 0, text: json!({ "payload": { "type": "item_completed", "item": item } }).to_string() });
        told(all.items()).remove(0)
    };
    assert_eq!(one(json!({ "type": "CommandExecution", "id": "i", "command": ["zsh", "-lc", "rm a"], "status": "declined" })), "Run i: Denied rm a | result not run | failed");
    let change = json!({ "type": "FileChange", "id": "i", "status": "declined", "changes": { "/w/a.ts": { "type": "add", "content": "x" } } });
    assert_eq!(one(change), "Edit i: Denied a.ts | result not done | +1 -0 | failed | detail");
}

#[test]
fn what_the_person_said_instead_is_in_the_conversation() {
    let said = format!("{}use pnpm", crate::answer::INSTEAD);
    let lines = refused("Bash", json!({ "command": "npm i" }), &said, Some("permission-rule"));
    let mut all = Conversation::new(Agent::Claude);
    all.feed(&lines[0]);
    assert_eq!(all.feed(&lines[1]), [Update::Changed(0), Update::Added(1)]);
    assert_eq!(told(all.items()), ["Run t1: Denied npm i | result not run | failed", "prompt t1:said: use pnpm"]);
    // Also where the call is found only later, further up.
    let mut late = Conversation::new(Agent::Claude);
    late.feed(&lines[1]);
    late.prepend(&lines[..1]);
    assert_eq!(told(late.items()), told(all.items()));
}

#[test]
fn a_rollout_of_codex_is_read_as_a_conversation() {
    let file = Temp::new("codex", CODEX);
    let (all, _) = read(Agent::Codex, &file.0);
    assert_eq!(
        told(all.items()),
        [
            "prompt i1: The auth tests time out. Find out why and fix it.",
            "thought i2: -",
            "message i3: I'll look at the timeout first.",
            "Read i4: Read 2 files | note timeout.ts, session.ts",
            "Edit i6: Edited timeout.ts | +2 -1 | detail",
            "Run i7: Ran cargo test -p auth | result 25 passed | detail",
            "Run i8: Ran pnpm lint | result exit 1 | failed | detail",
            "Edit i9: Edited 2 files | note timeouts.md, README.md | +4 -0 | detail",
            "Search i10: Searched the web for vitest fake timers",
            "Read i11: Read login.png",
            "Search i12: Searched for TIMEOUT_MS | result exit 0 | detail",
            "message i13: The timeout was 50 ms. It is 5 seconds now, and the tests pass.",
            "Worked 01a2b575-466e-7301-a00a-7ec7dda09752:end: Worked for 30s | -",
        ]
    );
    let detail = |id: &str| all.detail(&file.0, id).unwrap();
    assert!(matches!(detail("i6"), Some(StepDetail::Diff(lines)) if lines.len() == 8 && lines[0] == "--- a/src/auth/timeout.ts" && lines[7] == "+export const TIMEOUT_MS = 5000;"));
    let both = ["# /Users/sam/work/shop/docs/timeouts.md", "+# Timeouts", "+", "+Login waits five seconds.", "# /Users/sam/work/shop/README.md", "@@ -1 +1,2 @@", " # Shop", "+See docs/timeouts.md."];
    assert_eq!(detail("i9"), Some(StepDetail::Diff(both.map(String::from).to_vec())));
    assert!(matches!(detail("i8"), Some(StepDetail::Output(text)) if text.contains("Unexpected numeric separator")));
    assert_eq!((detail("i4"), detail("i5"), detail("i10"), detail("i1")), (None, None, None, None));
    assert!(step(&all, "i7").excerpt.as_deref().is_some_and(|end| end.lines().count() == limits::EXCERPT_LINES && end.ends_with("finished in 0.41s")));
}

/// It writes what is said within a turn as any other prompt, so it never waits here.
#[test]
fn what_is_said_to_codex_while_it_works_is_a_prompt_in_its_place() {
    let item = |item: serde_json::Value| json!({ "type": "event_msg", "payload": { "type": "item_completed", "turn_id": "t1", "item": item } }).to_string();
    let said = |id: &str, text: &str| item(json!({ "type": "UserMessage", "id": id, "client_id": id, "content": [{ "type": "text", "text": text, "text_elements": [] }] }));
    let answer = item(json!({ "type": "AgentMessage", "id": "i3", "content": [{ "type": "Text", "text": "mango" }] }));
    let mut all = Conversation::new(Agent::Codex);
    for (at, text) in [said("i1", "Go"), said("i2", "Also say mango"), answer].into_iter().enumerate() {
        assert_eq!(all.feed(&Line { offset: at as u64, text }), [Update::Added(at)]);
    }
    assert_eq!(told(all.items()), ["prompt i1: Go", "prompt i2: Also say mango", "message i3: mango"]);
    assert!(all.items().iter().all(|item| !matches!(item, Item::Prompt { queued: true, .. })));
}

#[test]
fn every_text_is_cut_to_a_length() {
    let mut all = Conversation::new(Agent::Claude);
    let feed = |all: &mut Conversation, value: serde_json::Value| all.feed(&Line { offset: 0, text: value.to_string() });
    let long = "word ".repeat(40_000);
    feed(&mut all, json!({ "type": "user", "uuid": "p", "message": { "content": long } }));
    feed(&mut all, json!({ "type": "assistant", "uuid": "m", "message": { "content": [{ "type": "text", "text": long }, { "type": "tool_use", "id": "t", "name": "Bash", "input": { "command": long, "description": long } }] } }));
    let result = json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "t", "content": long }] }, "toolUseResult": { "stdout": long, "stderr": long } }).to_string();
    feed(&mut all, serde_json::from_str(&result).unwrap());
    let [Item::Prompt { text, .. }, Item::Message { markdown, .. }, Item::Step(step)] = all.items() else { panic!("three items") };
    for (text, most) in [(text, limits::TEXT), (markdown, limits::TEXT), (step.note.as_ref().unwrap(), limits::NOTE)] {
        assert!(text.len() <= most + CUT.len() && text.ends_with(CUT));
    }
    assert!(step.title.chars().count() <= limits::TITLE && step.excerpt.as_ref().is_some_and(|end| end.len() <= limits::EXCERPT));
    let Some(StepDetail::Output(output)) = all.detail_in("t", &result) else { panic!("an output") };
    assert!(output.len() <= limits::OUTPUT + CUT.len() + 2 && output.contains(CUT));

    let lines: Vec<String> = (0..5_000).map(|i| format!("+line {i}")).collect();
    let edit = json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "e", "content": "ok" }] }, "toolUseResult": { "filePath": "/a/b.rs", "originalFile": long, "structuredPatch": [{ "oldStart": 1, "oldLines": 0, "newStart": 1, "newLines": 5000, "lines": lines }] } }).to_string();
    feed(&mut all, json!({ "type": "assistant", "uuid": "n", "message": { "content": [{ "type": "tool_use", "id": "e", "name": "Edit", "input": { "file_path": "/a/b.rs" } }] } }));
    feed(&mut all, serde_json::from_str(&edit).unwrap());
    assert_eq!(told(&all.items()[3..]), ["Edit e: Edited b.rs | +5000 -0 | detail"]);
    let Some(StepDetail::Diff(diff)) = all.detail_in("e", &edit) else { panic!("a diff") };
    assert_eq!((diff.len(), diff.last().map(String::as_str)), (limits::DIFF_LINES + 1, Some(CUT)));
}

#[test]
fn lines_that_are_no_conversation_change_nothing() {
    for agent in [Agent::Claude, Agent::Codex] {
        let mut all = Conversation::new(agent);
        for odd in ["", "{", "[]", "null", "\"user\"", "{\"type\":\"user\"}", "{\"type\":\"user\",\"message\":7}", "{\"type\":\"assistant\",\"message\":{\"content\":[7,{},{\"type\":\"tool_use\"},{\"type\":\"text\"}]}}", "{\"type\":\"user\",\"message\":{\"content\":[{\"type\":\"tool_result\"}]},\"toolUseResult\":7}", "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\"}}", "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"CommandExecution\"}}}", "{\"payload\":{\"type\":\"item_completed\",\"item\":7}}"] {
            assert!(all.feed(&Line { offset: 0, text: odd.to_string() }).is_empty(), "{odd}");
        }
        assert!(all.items().is_empty());
    }
    // A result whose call was never seen is no step.
    let mut all = Conversation::new(Agent::Claude);
    let lost = CLAUDE.lines().find(|line| line.contains("\"tool_use_id\":\"toolu_b1\"")).unwrap();
    assert!(all.feed(&Line { offset: 0, text: lost.to_string() }).is_empty() && all.items().is_empty());
}

#[cfg(unix)]
#[test]
fn the_transcript_of_claude_is_found_by_its_folder_and_session() {
    let config = Path::new("/Users/sam/.claude");
    assert_eq!(claude_transcript(config, Path::new("/Users/sam/work/my_shop.v2"), "85e208aa-1068"), Some(PathBuf::from("/Users/sam/.claude/projects/-Users-sam-work-my-shop-v2/85e208aa-1068.jsonl")));
    assert_eq!(claude_transcript(config, Path::new("/Users/sam/work"), "../x"), None);
    assert_eq!(claude_transcript(config, Path::new("/Users/sam/work"), ""), None);
    assert_eq!(claude_transcript(config, Path::new(&format!("/{}", "long/".repeat(50))), "s"), None);
}

#[test]
fn the_newest_lines_say_what_it_runs_with() {
    let said = |model: &str, effort: &str| json!({ "type": "assistant", "uuid": "m", "effort": effort, "message": { "model": model, "content": [{ "type": "text", "text": "x" }] } }).to_string();
    let line = |text: String| Line { offset: 0, text };
    let mut all = Conversation::new(Agent::Claude);
    all.feed(&line(said("claude-opus-5-6", "medium")));
    all.feed(&line(json!({ "type": "permission-mode", "permissionMode": "acceptEdits" }).to_string()));
    all.feed(&line(said("<synthetic>", "")));
    let info = all.info().clone();
    assert_eq!((info.model.as_deref(), info.effort.as_deref(), info.mode.as_deref()), (Some("Opus 5.6"), Some("medium"), Some("accept edits")));
    // An older page says it only where nothing newer did.
    let mut later = Conversation::new(Agent::Claude);
    later.feed(&line(json!({ "type": "permission-mode", "permissionMode": "plan" }).to_string()));
    later.prepend(&[line(said("claude-fable-5-2", "low")), line(json!({ "type": "permission-mode", "permissionMode": "default" }).to_string())]);
    let info = later.info();
    assert_eq!((info.model.as_deref(), info.effort.as_deref(), info.mode.as_deref()), (Some("Fable 5.2"), Some("low"), Some("plan")));
}

#[test]
fn codex_says_how_hard_it_thinks_and_how_full_its_context_is() {
    let file = Temp::new("codex-info", CODEX);
    let (all, _) = read(Agent::Codex, &file.0);
    println!("{:?}", all.info());
    assert_eq!(all.info().context_pct, Some(5));
    let mut all = Conversation::new(Agent::Codex);
    let turn = json!({ "type": "turn_context", "payload": { "model": "gpt-6.3-astra", "effort": "max", "approval_policy": "never" } });
    all.feed(&Line { offset: 0, text: turn.to_string() });
    assert_eq!((all.info().model.as_deref(), all.info().effort.as_deref()), (Some("gpt-6.3-astra"), Some("max")));
}

#[test]
fn codex_says_what_it_may_do_unasked() {
    let turn = |approval: &str, reviewer: &str, sandbox: Value| json!({ "type": "turn_context", "payload": { "model": "gpt-6.2-sol", "effort": "low", "approval_policy": approval, "approvals_reviewer": reviewer, "sandbox_policy": sandbox } });
    let changed = |approval: &str, reviewer: &str, profile: Value, active: Value| {
        let all = json!({ "model": "gpt-6-luna", "reasoning_effort": "high", "approval_policy": approval, "approvals_reviewer": reviewer, "permission_profile": profile, "active_permission_profile": active });
        json!({ "type": "event_msg", "payload": { "type": "thread_settings_applied", "thread_id": "t", "thread_settings": all } })
    };
    let files = |entries: Value| json!({ "type": "managed", "network": "restricted", "file_system": { "type": "restricted", "entries": entries } });
    let root = json!({ "path": { "type": "special", "value": { "kind": "root" } }, "access": "read" });
    let shop = json!({ "path": { "type": "path", "path": "/Users/sam/work/shop" }, "access": "write" });
    let (never, asks) = (Some("never"), Some("on-request"));
    // One conversation: whatever was said last counts, and nothing is left of what was before.
    let mut all = Conversation::new(Agent::Codex);
    for (line, mode, approval, sandbox) in [
        (turn("on-request", "user", json!({ "type": "read-only" })), "on-request, read-only", asks, Some("read-only")),
        (turn("never", "user", json!({ "mode": "danger-full-access" })), "bypass permissions", never, Some("danger-full-access")),
        (turn("on-request", "auto_review", json!({ "type": "workspace-write", "network_access": false })), "auto-review, workspace-write", asks, Some("workspace-write")),
        (changed("never", "user", json!({ "type": "disabled" }), Value::Null), "bypass permissions", never, Some("danger-full-access")),
        (changed("on-request", "user", files(json!([root, shop])), json!({ "id": ":workspace" })), "on-request, workspace-write", asks, Some("workspace-write")),
        (changed("on-request", "user", files(json!([root])), Value::Null), "on-request, read-only", asks, Some("read-only")),
        (changed("never", "user", json!({ "type": "disabled" }), Value::Null), "bypass permissions", never, Some("danger-full-access")),
        // Rules of its own are none of the three.
        (changed("on-request", "user", files(json!([root, shop])), json!({ "id": "mine" })), "on-request", asks, None),
        (turn("untrusted", "user", json!({ "type": "external-sandbox" })), "untrusted, external-sandbox", None, None),
    ] {
        all.feed(&Line { offset: 0, text: line.to_string() });
        let (info, changes) = (all.info(), line["type"] == "event_msg");
        let rights = info.rights.unwrap();
        assert_eq!((info.mode.as_deref(), rights.approval, rights.sandbox), (Some(mode), approval, sandbox), "{line}");
        assert_eq!((info.model.as_deref(), info.effort.as_deref()), if changes { (Some("gpt-6-luna"), Some("high")) } else { (Some("gpt-6.2-sol"), Some("low")) });
    }
    // How full its context is takes nothing of it away, and an older page neither.
    let count = json!({ "type": "event_msg", "payload": { "type": "token_count", "info": { "model_context_window": 100, "last_token_usage": { "total_tokens": 7 } } } });
    let before = all.info().clone();
    all.feed(&Line { offset: 0, text: count.to_string() });
    all.prepend(&[Line { offset: 0, text: turn("never", "user", json!({ "type": "read-only" })).to_string() }]);
    assert_eq!(all.info(), &crate::Info { context_pct: Some(7), ..before });
}

/// As Codex 0.180 writes them, with other fields than the ones that are read.
#[test]
fn codex_asks_meanwhile_and_is_given_a_skill() {
    let line = |item: Value| Line { offset: 0, text: json!({ "timestamp": "2026-12-28T01:00:00Z", "type": "event_msg", "payload": { "type": "item_completed", "thread_id": "s", "turn_id": "t", "started_at_ms": 1, "completed_at_ms": 2, "item": item } }).to_string() };
    let mut all = Conversation::new(Agent::Codex);
    let skill = json!({ "type": "skill", "name": "tidy", "path": "/Users/sam/.codex/skills/tidy/SKILL.md" });
    all.feed(&line(json!({ "type": "UserMessage", "id": "u", "client_id": "c", "content": [{ "type": "text", "text": "$tidy the cart", "text_elements": [{}] }, skill] })));
    // What it asks is in the text, too.
    let questions = json!([{ "title": "Which cart?", "options": ["The old one", "Both"] }]);
    all.feed(&line(json!({ "type": "AgentMessage", "id": "a", "phase": "final_answer", "delivery": "async", "questions": questions, "content": [{ "type": "Text", "text": "Which cart?\n- The old one\n- Both" }] })));
    assert!(all.feed(&line(json!({ "type": "Extension", "id": "z", "kind": "clock.sleep", "durationMs": 5 }))).is_empty());
    let [Item::Prompt { text, .. }, Item::Message { markdown, .. }] = all.items() else { panic!("{:?}", all.items()) };
    assert_eq!((text.as_str(), markdown.as_str()), ("$tidy the cart", "Which cart?\n- The old one\n- Both"));
}
