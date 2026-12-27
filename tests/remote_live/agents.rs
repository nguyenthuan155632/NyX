//! The conversation with an agent, on a phone: a program stands in for the
//! agent, runs `nyx agent` with what was recorded of the hooks of the real one,
//! and writes a transcript.

use nyx_remote::{AgentAsk, AgentItem, AgentStatus, AgentView, LookTarget, StepDetail, StepKind};
use serde_json::{Value, json};

use super::*;

mod asks;
mod at_once;
mod commands;
mod files;
mod pictures;
mod real;
mod steer;
mod subs;

/// Stands in for an agent, by the name it is compiled to. It writes what it reads
/// to `log.<pane>`, and runs each script that is put at `run.<pane>`.
const STAND_IN: &str = r#"
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <termios.h>
#include <unistd.h>
int main(int n, char **args) {
    struct termios was, raw;
    char script[1024], taken[1100], log[1024], in[4096];
    char *name = strchr(getenv("NYX_PANE"), ':') + 1;
    snprintf(script, sizeof script, "%s/run.%s", getenv("HOME"), name);
    snprintf(log, sizeof log, "%s/log.%s", getenv("HOME"), name);
    signal(SIGCHLD, SIG_IGN);
    tcgetattr(0, &was);
    raw = was;
    cfmakeraw(&raw);
    tcsetattr(0, TCSANOW, &raw);
    FILE *out = fopen(log, "w");
    write(1, "\033[?2004h> ", 11);
    for (int round = 0;;) {
        struct pollfd typed = {0, POLLIN, 0};
        if (poll(&typed, 1, 30) > 0) {
            long got = read(0, in, sizeof in);
            if (got <= 0 || in[0] == 4) break;
            for (long i = 0; i < got; i++) in[i] == '\r' ? fputs("<return>", out) : in[i] == 27 ? fputs("<esc>", out) : fputc(in[i], out);
            fflush(out);
        }
        snprintf(taken, sizeof taken, "%s.%d", script, round);
        if (rename(script, taken) == 0) {
            round++;
            if (fork() == 0) {
                execl("/bin/sh", "sh", taken, (char *)0);
                _exit(127);
            }
        }
    }
    write(1, "\033[?2004l", 8);
    tcsetattr(0, TCSANOW, &was);
    return 0;
}
"#;

const WAIT: Duration = Duration::from_secs(8);

/// What was recorded of a hook.
fn recorded(file: &str) -> Value {
    let path = format!("{}/crates/nyx-agents/tests/fixtures/hooks/{file}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))).unwrap()
}

/// An agent that runs in a pane, and a phone that looks at it.
struct Desk {
    session: Session,
    pane: u64,
    agent: &'static str,
    transcript: std::path::PathBuf,
    hooks: usize,
    seen: Option<Pane>,
    view: AgentView,
    /// The subagents that are open, by their steps.
    subs: std::collections::BTreeMap<String, AgentView>,
    /// The conversation came anew so often.
    resets: usize,
    /// What was asked last, which may still be what was seen last.
    asked: Option<String>,
    /// How long it may take.
    patience: Duration,
}

/// A hook that was run: where what it printed goes, and its end.
struct Hook(std::path::PathBuf, std::path::PathBuf);

impl Hook {
    fn is_over(&self) -> bool {
        self.1.exists()
    }

    /// What it printed, once it is over. It always ends well.
    fn printed(&self) -> String {
        let end = Instant::now() + WAIT;
        while !self.is_over() {
            assert!(Instant::now() < end, "the hook goes on");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(std::fs::read_to_string(&self.1).unwrap().trim(), "0");
        std::fs::read_to_string(&self.0).unwrap()
    }

    fn decides(&self) -> Value {
        let printed: Value = serde_json::from_str(&self.printed()).expect("a decision");
        printed["hookSpecificOutput"]["decision"].clone()
    }
}

impl Desk {
    fn new(session: Session, pane: u64, agent: &'static str) -> Self {
        let source = home("stand-in.c");
        std::fs::write(&source, STAND_IN).unwrap();
        std::fs::create_dir_all(home("bin")).unwrap();
        assert!(Command::new("cc").arg("-o").arg(home(&format!("bin/{agent}"))).arg(&source).status().unwrap().success());
        let _ = std::fs::remove_file(home(&format!("log.{pane}")));
        let transcript = home(&format!("{agent}-{pane}.jsonl"));
        let _ = std::fs::remove_file(&transcript);
        let mut desk = Self { session, pane, agent, transcript, hooks: 0, seen: None, view: AgentView::default(), subs: Default::default(), resets: 0, asked: None, patience: WAIT };
        desk.hands(&format!("~/bin/{agent}\r"));
        desk.pane_is("the agent", |pane| pane.kind == Kind::Agent && pane.name == agent);
        desk
    }

    /// Types `keys` at the Mac (see `remote_live/hands.zsh`).
    fn hands(&self, keys: &str) {
        let to = home(&format!("hands.{}", self.pane));
        std::fs::write(to.with_extension("new"), keys).unwrap();
        std::fs::rename(to.with_extension("new"), &to).unwrap();
        let end = Instant::now() + WAIT;
        while to.exists() {
            assert!(Instant::now() < end, "nobody types: is hands.zsh in ~/.zshrc?");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Has the agent run a hook that is given `file` as it was recorded, with
    /// `change` made to it. It may go on.
    fn runs(&mut self, file: &str, change: impl FnOnce(&mut Value)) -> Hook {
        let mut given = recorded(&format!("{}/{file}", self.agent));
        given["transcript_path"] = json!(self.transcript);
        change(&mut given);
        self.hooks += 1;
        let at = |what: &str| home(&format!("hook-{}-{}.{what}", self.pane, self.hooks));
        let event = given["hook_event_name"].as_str().unwrap().to_string();
        std::fs::write(at("json"), given.to_string()).unwrap();
        let [json, out, over] = ["json", "out", "over"].map(|what| at(what).display().to_string());
        let _ = std::fs::remove_file(&over);
        let script = format!("\"$NYX_BIN\" agent {} {event} < '{json}' > '{out}'\necho $? > '{over}.new'; mv '{over}.new' '{over}'\n", self.agent);
        let run = home(&format!("run.{}", self.pane));
        std::fs::write(run.with_extension("new"), script).unwrap();
        while run.exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::rename(run.with_extension("new"), run).unwrap();
        Hook(out.into(), over.into())
    }

    /// Has the agent run `command`, and gives all that it printed.
    fn has_run(&mut self, command: &str) -> String {
        self.hooks += 1;
        let at = |what: &str| home(&format!("ran-{}-{}.{what}", self.pane, self.hooks)).display().to_string();
        let (out, over) = (at("out"), at("over"));
        let run = home(&format!("run.{}", self.pane));
        std::fs::write(run.with_extension("new"), format!("{command} > '{out}' 2>&1\necho 0 > '{over}'\n")).unwrap();
        std::fs::rename(run.with_extension("new"), run).unwrap();
        Hook(out.into(), over.into()).printed()
    }

    /// The same for one that only tells, which is over soon and says nothing.
    fn tells(&mut self, file: &str) {
        let (hook, began) = (self.runs(file, |_| {}), Instant::now());
        assert_eq!(hook.printed(), "", "{file}");
        assert!(began.elapsed() < SECS(1), "{file} took {:?}", began.elapsed());
    }

    fn writes(&self, lines: &str) {
        use std::io::Write;
        std::fs::OpenOptions::new().create(true).append(true).open(&self.transcript).unwrap().write_all(lines.as_bytes()).unwrap();
    }

    /// Takes in what comes until `is` holds.
    fn wait(&mut self, what: &str, is: impl Fn(&Self) -> bool) {
        let end = Instant::now() + self.patience;
        while !is(self) {
            assert!(Instant::now() < end, "{what} never came: {:#?}\n{:#?}", self.seen, self.view);
            self.hears(what);
        }
    }

    /// Takes in what comes next, if it comes soon.
    fn hears(&mut self, what: &str) {
        match self.session.next_event(Duration::from_millis(200)) {
            Some(Event::Workspace { workspace }) => self.seen = pane(&workspace, self.pane),
            Some(Event::Agent { pane, view, reset }) if pane == self.pane => {
                self.view = view;
                self.resets += usize::from(reset);
            }
            Some(Event::AgentSub { pane, item, view, .. }) if pane == self.pane => drop(self.subs.insert(item, view)),
            Some(Event::Closed { reason }) => panic!("{what}: closed, {reason}"),
            _ => {}
        }
    }

    fn pane_is(&mut self, what: &str, is: impl Fn(&Pane) -> bool) -> Pane {
        self.wait(what, |desk| desk.seen.as_ref().is_some_and(&is));
        self.seen.clone().unwrap()
    }

    fn state_is(&mut self, state: State) -> Pane {
        self.pane_is(&format!("{state:?}"), |pane| pane.state == state)
    }

    /// The id of what the agent asks, which the pane and the conversation say alike.
    fn asks(&mut self) -> String {
        self.wait("the question", |desk| {
            let pane = desk.seen.as_ref().filter(|pane| pane.state == State::Waiting).and_then(|pane| pane.ask.as_ref());
            let new = pane.is_some_and(|ask| Some(ask.id()) != desk.asked.as_deref());
            new && pane == desk.view.ask.as_ref() && desk.view.status == AgentStatus::Waiting
        });
        self.asked = self.view.ask.as_ref().map(|ask| ask.id().to_string());
        self.asked.clone().unwrap()
    }

    fn opens(&mut self) -> AgentView {
        self.view = self.session.agent_open(self.pane, WAIT).unwrap();
        self.view.clone()
    }

    /// The same once its transcript is known: a hook does not wait until what it
    /// said is taken in.
    fn opens_with(&mut self, items: usize) -> AgentView {
        self.opens();
        self.wait("its transcript", |desk| desk.view.status == AgentStatus::Ready && desk.view.items.len() == items);
        self.view.clone()
    }

    /// All that the agent read of what was typed is `keys`.
    fn has_read(&self, keys: &str) {
        let (log, end) = (home(&format!("log.{}", self.pane)), Instant::now() + SECS(2));
        while std::fs::read_to_string(&log).unwrap() != keys && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(std::fs::read_to_string(&log).unwrap(), keys);
    }
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let bits = (0..3).fold(0u32, |bits, at| (bits << 8) | u32::from(three.get(at).copied().unwrap_or(0)));
        (0..4).for_each(|at| text.push(if at <= three.len() { DIGITS[(bits >> (18 - 6 * at)) as usize & 63] as char } else { '=' }));
    }
    text
}

fn said(n: usize) -> String {
    let line = json!({ "type": "assistant", "uuid": format!("m{n}"), "message": { "role": "assistant", "content": [{ "type": "text", "text": format!("Message {n}") }] } });
    format!("{line}\n")
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_phone_answers_what_an_agent_asks() {
    let (addr, paired) = paired("Answering phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    assert!(session.welcome().features.iter().any(|name| name == feature::AGENT));
    let mut desk = Desk::new(session, id, "claude");
    desk.writes(&said(1));
    desk.tells("session_start");
    desk.state_is(State::Idle);
    desk.opens_with(1);
    desk.tells("user_prompt_submit");
    desk.state_is(State::Working);
    desk.tells("pre_tool_use_bash");
    let works = desk.pane_is("what it does", |pane| pane.detail.is_some());
    println!("{works:?}");
    assert_eq!(works.detail.as_deref(), Some("Running touch hello.txt"));

    // Approved.
    let hook = desk.runs("permission_request_bash", |_| {});
    let ask = desk.asks();
    println!("{:#?}", desk.view.ask);
    assert!(matches!(&desk.view.ask, Some(AgentAsk::Permission(ask)) if ask.command.as_deref() == Some("touch hello.txt") && ask.tool == "Bash"));
    assert_eq!(desk.seen.as_ref().unwrap().question.as_deref(), Some("Run this command?"));
    std::thread::sleep(SECS(1));
    assert!(!hook.is_over(), "it waits for the person");
    let stale = desk.session.agent_approve(id, "toolu_of_before", WAIT).unwrap_err().to_string();
    println!("an old question: {stale}");
    assert!(stale.contains("not asked any more") && !hook.is_over());
    let began = Instant::now();
    desk.session.agent_approve(id, &ask, WAIT).unwrap();
    println!("approved, and fetched after {:?}", began.elapsed());
    assert_eq!(hook.decides(), json!({ "behavior": "allow" }));
    desk.state_is(State::Working);
    desk.wait("no question", |desk| desk.view.ask.is_none() && desk.seen.as_ref().unwrap().ask.is_none());
    assert!(desk.session.agent_approve(id, &ask, WAIT).is_err(), "only once");

    // Denied.
    desk.tells("post_tool_use_bash");
    let hook = desk.runs("permission_request_bash", |_| {});
    let next = desk.asks();
    assert_ne!(next, ask);
    desk.session.agent_deny(id, &next, WAIT).unwrap();
    assert_eq!(hook.decides()["behavior"], "deny");

    // One of the options, and one in the person's own words.
    let hook = desk.runs("permission_request_question", |_| {});
    let ask = desk.asks();
    assert!(desk.session.agent_choose(id, &ask, 9, WAIT).is_err() && desk.session.agent_approve(id, &ask, WAIT).is_err());
    desk.session.agent_choose(id, &ask, 1, WAIT).unwrap();
    assert_eq!(hook.decides()["updatedInput"]["answers"], json!({ "Which color do you want?": "Green" }));
    let hook = desk.runs("permission_request_question", |_| {});
    desk.asks();
    desk.session.agent_reply(id, "Purple, if there is any", WAIT).unwrap();
    assert_eq!(hook.decides()["updatedInput"]["answers"], json!({ "Which color do you want?": "Purple, if there is any" }));
    // As a phone does that knows only the question.
    let hook = desk.runs("permission_request_bash", |_| {});
    desk.asks();
    answer(&desk.session, id, "yes").unwrap();
    assert_eq!(hook.decides(), json!({ "behavior": "allow" }));

    // Answered at the Mac meanwhile.
    for ends in ["post_tool_use_bash", "interrupt", "stop", "session_end"] {
        // Each call of a tool has an id of its own.
        desk.runs("pre_tool_use_bash", |given| given["tool_use_id"] = json!(format!("toolu_{ends}"))).printed();
        let hook = desk.runs("permission_request_bash", |_| {});
        let ask = desk.asks();
        desk.runs(ends, |given| given["tool_use_id"] = json!(format!("toolu_{ends}"))).printed();
        assert_eq!(hook.printed(), "", "{ends}");
        desk.wait("no question", |desk| desk.view.ask.is_none());
        assert!(desk.session.agent_approve(id, &ask, WAIT).is_err());
        println!("after {ends}: {:?}", desk.view.status);
    }

    // Several questions at once: only the terminal can do that.
    let hook = desk.runs("permission_request_question", |given| {
        let first = given["tool_input"]["questions"][0].clone();
        given["tool_input"]["questions"].as_array_mut().unwrap().push(first);
    });
    assert_eq!(hook.printed(), "");
    let waits = desk.pane_is("the first question", |pane| pane.question.as_deref() == Some("Which color do you want?"));
    assert_eq!((waits.state, waits.ask), (State::Waiting, None));
    // Return after a "no" would pick the first answer.
    for why in [answer(&desk.session, id, "no").unwrap_err(), desk.session.agent_reply(id, "no", WAIT).unwrap_err().to_string()] {
        assert!(why.contains("only be answered in the terminal"), "{why}");
    }

    // A request goes into its prompt, as text and Return after it.
    desk.tells("stop");
    desk.state_is(State::Finished);
    desk.session.agent_reply(id, "now build it", WAIT).unwrap();
    desk.has_read("<esc>[200~now build it<esc>[201~<return>");

    // The agent ends without a word, and with it the question.
    let hook = desk.runs("permission_request_bash", |_| {});
    desk.asks();
    desk.session.term_type(id, "\x04", WAIT).unwrap();
    assert_eq!(hook.printed(), "");
    let ended = desk.state_is(State::Finished);
    println!("{ended:?}");
    desk.wait("its end", |desk| matches!(desk.view.status, AgentStatus::Stopped { .. }));
    let refused = desk.session.agent_reply(id, "rm -rf nothing", WAIT).unwrap_err().to_string();
    assert!(refused.contains("no agent"), "a shell would run it: {refused}");
    assert!(desk.session.agent_restart(id, WAIT).is_err());
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_phone_reads_the_conversation_as_it_goes_on() {
    let (addr, paired) = paired("Reading phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::new(session, id, "claude");
    let long: String = (0..600).map(said).collect();
    desk.writes(&long);
    desk.tells("session_start");
    desk.state_is(State::Idle);
    let first = desk.opens_with(200);
    assert_eq!(first.items.last().unwrap().id(), "m599");

    // What comes is told.
    let recorded = std::fs::read_to_string(format!("{}/crates/nyx-agents/tests/fixtures/transcripts/claude.jsonl", env!("CARGO_MANIFEST_DIR"))).unwrap();
    // Its last line is only half written.
    let (whole, half) = recorded.rsplit_once('\n').unwrap();
    let began = Instant::now();
    desk.writes(&format!("{whole}\n"));
    desk.wait("the steps", |desk| desk.view.items.iter().any(|item| matches!(item, AgentItem::Step(step) if step.title.contains("pnpm build"))));
    println!("{} bytes more, shown after {:?}", whole.len(), began.elapsed());
    for item in desk.view.items.iter().skip_while(|item| item.id().starts_with('m')) {
        println!("{item:?}");
    }
    let step = |view: &AgentView, kind: StepKind| view.items.iter().find_map(|item| if let AgentItem::Step(step) = item { (step.kind == kind).then(|| step.clone()) } else { None }).expect("a step");
    let edit = step(&desk.view, StepKind::Edit);
    assert!(edit.added.is_some() && edit.detail.is_none());
    match desk.session.agent_detail(id, &edit.id, WAIT).unwrap() {
        StepDetail::Diff { lines } => assert!(lines.iter().any(|line| line.number.is_some()), "{lines:?}"),
        other => panic!("{other:?}"),
    }
    let run = desk.view.items.iter().find_map(|item| if let AgentItem::Step(step) = item { step.excerpt.is_some().then(|| step.id.clone()) } else { None }).expect("a command");
    assert!(matches!(desk.session.agent_detail(id, &run, WAIT).unwrap(), StepDetail::Output { text } if !text.is_empty()));
    assert!(desk.session.agent_detail(id, "no such", WAIT).is_err());
    // A picture as large as an agent reads, made as small as is asked for.
    let mut png = Vec::new();
    let mut file = png::Encoder::new(&mut png, 1600, 1000);
    file.set_color(png::ColorType::Rgb);
    let noise: Vec<u8> = (0..1600 * 1000 * 3u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 21) as u8).collect();
    file.write_header().unwrap().write_image_data(&noise).unwrap();
    let data = base64(&png);
    let shown = json!({ "type": "user", "uuid": "shown", "message": { "role": "user", "content": [{ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": data } }] } });
    desk.writes(&format!("{shown}\n"));
    desk.wait("the picture", |desk| matches!(desk.view.items.last(), Some(AgentItem::Prompt { pictures, .. }) if pictures.len() == 1));
    let Some(AgentItem::Prompt { id: item, pictures, .. }) = desk.view.items.last().cloned() else { unreachable!() };
    let began = Instant::now();
    let small = desk.session.agent_picture(id, &item, &pictures[0].id, 800, WAIT).unwrap();
    println!("{} bytes of a PNG, sent as {} of a {:?} of {} × {} after {:?}", png.len(), small.data.len(), small.mime, small.width, small.height, began.elapsed());
    assert_eq!((small.width, small.height), (800, 500));
    assert!(desk.session.agent_picture(id, "m599", &pictures[0].id, 800, WAIT).is_err(), "it is of another item");
    // A line is taken in once it is whole.
    let had = desk.view.items.len();
    desk.writes(half);
    std::thread::sleep(SECS(1));
    assert_eq!(desk.opens().items.len(), had);

    // Page by page to the beginning.
    let mut all: Vec<String> = Vec::new();
    let mut before = first.items[0].id().to_string();
    loop {
        let page = desk.session.agent_older(id, &before, 150, WAIT).unwrap();
        before = page.items.first().map_or(before, |item| item.id().to_string());
        all.splice(0..0, page.items.iter().map(|item| item.id().to_string()));
        if !page.more {
            break;
        }
    }
    assert_eq!(all, (0..400).map(|n| format!("m{n}")).collect::<Vec<_>>());

    // Another session is another conversation.
    let (resets, other) = (desk.resets, home("other.jsonl"));
    std::fs::write(&other, said(7)).unwrap();
    desk.transcript = other;
    desk.runs("session_start", |given| given["session_id"] = json!("another")).printed();
    desk.wait("the other one", |desk| desk.resets > resets && desk.view.items.len() == 1);
    // Nothing is read for a phone that closed it.
    desk.session.agent_close(id, WAIT).unwrap();
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn codex_is_answered_with_keys() {
    let (addr, paired) = paired("Codex phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::new(session, id, "codex");
    desk.tells("session_start");
    desk.tells("user_prompt_submit");
    desk.state_is(State::Working);
    desk.opens();
    // Its hook does not wait: it shows its question only then.
    desk.tells("permission_request");
    let ask = desk.asks();
    println!("{:#?}", desk.view.ask);
    desk.session.agent_approve(id, &ask, WAIT).unwrap();
    desk.has_read("y");
    desk.state_is(State::Working);
    assert!(desk.session.agent_approve(id, &ask, WAIT).is_err());
    desk.has_read("y");
    desk.tells("post_tool_use");
    desk.tells("permission_request");
    desk.asks();
    desk.session.agent_reply(id, "use the other folder", WAIT).unwrap();
    desk.has_read("y<esc><esc>[200~use the other folder<esc>[201~<return>");
    desk.tells("stop");
    desk.state_is(State::Finished);
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

/// The pane of the tab that `remote_live/session.toml` opens.
#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_conversation_that_is_kept_stays_on_the_mac() {
    let (addr, paired) = paired("Curious phone");
    let session = Session::connect(&addr, &paired.credentials(), "test", SECS(5)).unwrap();
    session.request(Request::Watch, SECS(5)).unwrap().outcome().unwrap();
    let (window, id) = until(&session, "the tab", |w| w.windows.iter().find_map(|w| Some((w.id, w.tabs.iter().find(|tab| tab.title.contains("kept"))?.panes[0].id))));
    let mut desk = Desk::new(session, id, "claude");
    desk.writes(&said(1));
    desk.tells("user_prompt_submit");
    desk.tells("pre_tool_use_bash");
    let works = desk.state_is(State::Working);
    assert_eq!(works.detail.as_deref(), Some("Kept on the Mac"), "not what it does");
    let hook = desk.runs("permission_request_bash", |_| {});
    assert_eq!(hook.printed(), "", "the hook does not wait");
    let waits = desk.state_is(State::Waiting);
    assert_eq!((waits.question, waits.ask), (None, None));
    let view = desk.opens();
    assert_eq!(view, AgentView { status: AgentStatus::Unavailable, ..AgentView::default() });
    assert!(desk.session.agent_older(id, "m1", 5, WAIT).is_err() && desk.session.agent_detail(id, "m1", WAIT).is_err());
    let refused = |what: &str, why: Result<(), nyx_remote::RequestError>| {
        let why = why.unwrap_err().to_string();
        println!("{what}: {why}");
        assert!(why.contains("kept on the Mac"), "{what}: {why}");
    };
    // Neither while it waits nor while it rests: nothing is typed, and nothing seen.
    for rests in [false, true] {
        if rests {
            desk.tells("stop");
            desk.state_is(State::Finished);
        }
        refused("a word", desk.session.agent_reply(id, "yes", WAIT));
        assert!(answer(&desk.session, id, "yes").unwrap_err().contains("kept on the Mac"));
        refused("its commands", desk.session.agent_commands(id, WAIT).map(drop));
        refused("the terminal", desk.session.term_open(id, WAIT).map(drop));
        refused("its history", desk.session.term_history(id, 99, 9, WAIT).map(drop));
        refused("keys", desk.session.term_type(id, "x", WAIT));
        refused("Return", desk.session.term_key(id, TermKey::Enter, false, false, false, WAIT));
        refused("a paste", desk.session.term_paste(id, "x", WAIT));
        refused("a review", desk.session.findings_ask_review(Some(id), None, WAIT));
        refused("its window", desk.session.look_shot(LookTarget::window(window), 400, WAIT).map(drop));
        refused("a look at it", desk.session.look_shot(LookTarget::pane(id), 400, WAIT).map(drop));
    }
    assert!(desk.session.findings_agents(WAIT).unwrap().iter().all(|agent| agent.pane != Some(id)));
    desk.has_read("");
    // A note from there says why it does not go.
    let note = desk.has_run("\"$NYX_BIN\" remote show --text secret");
    assert!(note.contains("kept on the Mac"), "{note}");
    desk.session.notes_watch(WAIT).unwrap();
    assert!(!std::iter::from_fn(|| desk.session.next_event(Duration::from_millis(300))).any(|event| matches!(event, Event::Note { note } if note.pane == Some(id))));
    // Its shell is there for the next time.
    desk.hands("\x04");
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
