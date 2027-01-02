use std::fmt::Write as _;
use std::io::Write as _;

use nyx_remote::{AgentNotice, AgentNoticeKind, AgentStep, PictureSource};

use super::*;

pub(super) fn said(n: usize) -> String {
    format!(r#"{{"type":"assistant","uuid":"m{n}","message":{{"role":"assistant","content":[{{"type":"text","text":"Message {n}"}}]}}}}"#) + "\n"
}

fn reads(n: usize) -> String {
    format!(r#"{{"type":"assistant","uuid":"u{n}","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"r{n}","name":"Read","input":{{"file_path":"/w/f{n}.rs"}}}}]}}}}"#) + "\n"
}

fn done(n: usize) -> String {
    format!(r#"{{"type":"user","uuid":"d{n}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"r{n}","content":"x"}}]}}}}"#) + "\n"
}

struct File(PathBuf);

impl File {
    fn new(name: &str, text: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nyx-convo-{}-{name}.jsonl", std::process::id()));
        std::fs::write(&path, text).unwrap();
        Self(path)
    }

    fn add(&self, text: &str) {
        std::fs::OpenOptions::new().append(true).create(true).open(&self.0).unwrap().write_all(text.as_bytes()).unwrap();
    }

    fn open(&self) -> Convo {
        Convo::open(Agent::Claude, &self.0, &Heard::default())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn many(range: std::ops::Range<usize>) -> String {
    range.fold(String::new(), |mut text, n| {
        let _ = write!(text, "{}", said(n));
        text
    })
}

fn ids(items: &[AgentItem]) -> Vec<&str> {
    items.iter().map(AgentItem::id).collect()
}

#[test]
fn the_end_is_shown_and_then_what_comes() {
    let file = File::new("end", &many(0..500));
    let mut convo = file.open();
    let view = convo.view();
    assert_eq!((view.len(), view.last().map(AgentItem::id)), (MAX_AGENT_ITEMS, convo.view().last().map(AgentItem::id)));
    assert_eq!(convo.look(&[]).unwrap(), News::default());
    file.add(&(said(500) + &reads(1)));
    let news = convo.look(&[]).unwrap();
    assert_eq!((news.reset, news.items.len()), (false, 2));
    let pending = |item: &AgentItem| matches!(item, AgentItem::Step(step) if step.pending);
    assert_eq!(news.items.iter().map(pending).collect::<Vec<_>>(), [false, true]);
    file.add(&done(1));
    let items = convo.look(&[]).unwrap().items;
    assert_eq!(ids(&items), ["r1"], "the same step, with its result");
    assert!(!pending(&items[0]));
}

fn waits(operation: &str, text: &str) -> String {
    format!(r#"{{"type":"queue-operation","operation":"{operation}","timestamp":"2026-12-27T15:20:01.000Z","content":"{text}"}}"#) + "\n"
}

fn queued(items: &[AgentItem]) -> Vec<(&str, bool)> {
    items.iter().filter_map(|item| if let AgentItem::Prompt { text, queued, .. } = item { Some((&**text, *queued)) } else { None }).collect()
}

#[test]
fn what_waits_is_told_and_what_is_taken_back_goes() {
    let file = File::new("waits", &many(0..500));
    let mut convo = file.open();
    convo.view();
    file.add(&(waits("enqueue", "one") + &waits("enqueue", "two") + &said(500)));
    let news = convo.look(&[]).unwrap();
    assert_eq!((news.reset, news.items.len(), queued(&news.items)), (false, 3, vec![("one", true), ("two", true)]));
    let id = news.items[1].id().to_string();
    // Read by the agent: only that item is told, and it is the same one.
    file.add(&(r#"{"type":"attachment","uuid":"a","timestamp":"2026-12-27T15:20:01.000Z","attachment":{"type":"queued_command","prompt":"two","commandMode":"prompt","origin":{"kind":"human"}}}"#.to_string() + "\n"));
    let news = convo.look(&[]).unwrap();
    assert_eq!((news.reset, ids(&news.items), queued(&news.items)), (false, vec![&*id], vec![("two", false)]));
    // Taken back, with something said in the same look: all is told anew.
    file.add(&(said(501) + &waits("popAll", "one") + &said(502)));
    let news = convo.look(&[]).unwrap();
    assert_eq!((news.reset, news.items.len(), queued(&news.items)), (true, MAX_AGENT_ITEMS, vec![("two", false)]));
    assert_eq!(ids(&news.items)[MAX_AGENT_ITEMS - 4..], [&*id, "m500", "m501", "m502"]);
    assert_eq!(convo.view(), news.items);
    assert_eq!(convo.look(&[]).unwrap(), News::default());
}

#[test]
fn what_was_not_done_goes_with_the_agent() {
    let file = File::new("gone", &(said(1) + &reads(1)));
    let mut convo = file.open();
    convo.view();
    let is = |item: &AgentItem| if let AgentItem::Step(step) = item { (step.pending, step.failed, step.result.clone()) } else { panic!("{item:?}") };
    convo.hear(&Heard { over: true, ..Heard::default() });
    let items = convo.look(&[]).unwrap().items;
    assert_eq!((ids(&items), is(&items[0])), (vec!["r1"], (false, true, Some("stopped".into()))));
    assert_eq!(convo.look(&[]).unwrap(), News::default(), "it is told once");
    assert_eq!(is(&convo.view()[1]), (false, true, Some("stopped".into())));
}

/// Every phone waits for its conversation meanwhile.
#[test]
fn a_long_file_that_is_another_one_is_read_in_a_moment() {
    let file = File::new("replaced", &many(0..10));
    let mut convo = file.open();
    let other = file.0.with_extension("other");
    std::fs::write(&other, many(0..60_000)).unwrap();
    std::fs::rename(&other, &file.0).unwrap();
    let began = std::time::Instant::now();
    let news = convo.look(&[]).unwrap();
    assert_eq!((news.reset, news.items.len(), news.items.last().map(AgentItem::id)), (true, MAX_AGENT_ITEMS, Some("m59999")));
    assert!(began.elapsed() < std::time::Duration::from_secs(4), "{:?}", began.elapsed());
}

#[test]
fn a_file_with_nothing_to_show_in_its_end_is_no_panic() {
    let mut convo = File::new("nothing", &"{\"type\":\"noise\"}\n".repeat(9)).open();
    convo.forget();
    assert_eq!(convo.view(), []);
}

#[test]
fn what_lies_before_is_read_page_by_page() {
    // More than one page of the file, most of which says nothing.
    let noise = format!(r#"{{"type":"noise","text":"{}"}}"#, "x".repeat(20_000)) + "\n";
    let text: String = (0..500).map(|n| said(n) + &noise).collect();
    let file = File::new("older", &text);
    let mut convo = file.open();
    let view = convo.view();
    let mut all: Vec<AgentItem> = view.clone();
    loop {
        let (mut items, more) = convo.older(all[0].id(), 70).unwrap();
        assert!(items.len() <= 70);
        items.append(&mut all);
        all = items;
        if !more {
            break;
        }
    }
    assert_eq!(all.len(), 500);
    let texts: Vec<String> = all.iter().map(|item| if let AgentItem::Message { markdown, .. } = item { markdown.clone() } else { String::new() }).collect();
    assert_eq!(texts, (0..500).map(|n| format!("Message {n}")).collect::<Vec<_>>());
    assert_eq!(convo.view(), view, "what a phone has first is as it was");
    assert!(convo.older("no such", 5).is_err());
}

#[test]
fn an_older_item_that_changes_is_not_told_as_new() {
    // Its result comes when 200 others were said since.
    let file = File::new("late", &(reads(1) + &many(0..300)));
    let mut convo = file.open();
    file.add(&done(1));
    assert_eq!(convo.look(&[]).unwrap(), News::default());
    let first = convo.view()[0].id().to_string();
    let (items, more) = convo.older(&first, 200).unwrap();
    assert_eq!((items.len(), items[0].id(), more), (101, "r1", false));
}

#[test]
fn a_file_that_starts_again_is_another_conversation() {
    let file = File::new("again", &many(0..9));
    let mut convo = file.open();
    std::fs::write(&file.0, said(77)).unwrap();
    let news = convo.look(&[]).unwrap();
    assert_eq!((news.reset, news.items.len()), (true, 1));
    assert_eq!(convo.view(), news.items);
}

#[test]
fn a_picture_is_read_when_it_is_asked_for_and_only_of_its_item() {
    let recorded = concat!(env!("CARGO_MANIFEST_DIR"), "/crates/nyx-agents/tests/fixtures/transcripts/pictures.jsonl");
    let file = File::new("pictures", &(many(0..3) + &std::fs::read_to_string(recorded).unwrap()));
    let mut convo = file.open();
    let mut seen = Vec::new();
    for item in convo.view() {
        let (AgentItem::Prompt { id, pictures, .. } | AgentItem::Step(AgentStep { id, pictures, .. })) = item else { continue };
        for picture in pictures {
            assert!(convo.picture(&id, &picture.id).unwrap().starts_with(b"\x89PNG"), "{picture:?}");
            assert!(convo.picture("m1", &picture.id).is_err() && convo.picture(&id, "no such").is_err());
            seen.push(picture.source);
        }
    }
    assert_eq!(seen, [PictureSource::Prompt, PictureSource::Read, PictureSource::Screenshot, PictureSource::Tool, PictureSource::Tool, PictureSource::Prompt]);
}

#[test]
fn a_picture_whose_file_was_deleted_is_gone() {
    let shot = File::new("shot", "no picture");
    let line = serde_json::json!({ "type": "event_msg", "payload": { "type": "item_completed", "item": { "type": "ImageView", "id": "v1", "path": format!("file://{}", shot.0.display()) } } });
    let file = File::new("viewed", &format!("{line}\n"));
    let convo = Convo::open(Agent::Codex, &file.0, &Heard::default());
    assert_eq!(convo.picture("v1", "v1:0").unwrap_err(), "the picture cannot be read: the file is no picture");
    std::fs::remove_file(&shot.0).unwrap();
    assert_eq!(convo.picture("v1", "v1:0").unwrap_err(), "this picture is not there any more");
}

#[test]
fn a_transcript_that_is_not_there_yet_is_waited_for() {
    let file = File::new("later", "");
    std::fs::remove_file(&file.0).unwrap();
    let mut convo = file.open();
    assert!(convo.look(&[]).is_err() && convo.view().is_empty());
    file.add(&said(1));
    assert_eq!(convo.look(&[]).unwrap().items.len(), 1);
}

#[test]
fn a_long_one_is_kept_only_at_its_end() {
    let file = File::new("long", &many(0..10));
    let mut convo = file.open();
    let first = convo.view()[0].clone();
    let noise = format!(r#"{{"type":"noise","text":"{}"}}"#, "x".repeat(2_000_000)) + "\n";
    file.add(&(many(10..MOST) + &noise + &many(MOST..MOST + 100 + MAX_AGENT_ITEMS)));
    assert_eq!(convo.look(&[]).unwrap().items.len(), MOST + 90 + MAX_AGENT_ITEMS);
    assert!(convo.items.items().len() < MOST);
    file.add(&said(9_999));
    assert_eq!(convo.look(&[]).unwrap().items.len(), 1);
    // What is not kept is read again.
    let newest = convo.view().last().unwrap().id().to_string();
    let (items, _) = convo.older(&newest, 2 * MOST).unwrap();
    assert_eq!(items[0], first);
}

#[test]
fn files_read_across_two_pages_are_one_item() {
    let noise = format!(r#"{{"type":"noise","text":"{}"}}"#, "x".repeat(600_000)) + "\n";
    // Two pages, with a read on both sides of where they meet.
    let file = File::new("seam", &(said(0) + &reads(1) + &done(1) + &noise + &noise + &reads(2) + &done(2) + &many(1..MAX_AGENT_ITEMS)));
    let mut convo = file.open();
    assert_eq!(convo.view()[0].id(), "r2");
    let (items, more) = convo.older("r2", 50).unwrap();
    assert_eq!((ids(&items).last(), items.len(), more), (Some(&"r1"), 2, false));
    assert_eq!(convo.older("r2", 50).unwrap().0, items, "it is still known by the id it had");
}

fn thinks(n: usize) -> String {
    format!(r#"{{"type":"assistant","uuid":"t{n}","thinkingDurationMs":4200,"message":{{"role":"assistant","content":[{{"type":"thinking","thinking":""}}]}}}}"#) + "\n"
}

#[test]
fn what_it_thinks_and_what_its_terminal_says_is_told() {
    let file = File::new("notes", &(thinks(1) + &said(1)));
    let mut convo = file.open();
    assert_eq!(convo.view()[0], AgentItem::Thought { id: "t1".into(), text: None, seconds: Some(4) });
    file.add("{\"type\":\"system\",\"subtype\":\"turn_duration\",\"uuid\":\"w\",\"durationMs\":51000}\n");
    let worked = AgentNotice { id: "w".into(), kind: AgentNoticeKind::Worked, title: Some("Worked for 51s".into()), text: None };
    assert_eq!(convo.look(&[]).unwrap(), News { reset: false, items: vec![AgentItem::Notice(worked)] });
}

/// A phone that does not know the notes has as many items as ever.
#[test]
fn the_notes_are_not_counted() {
    let text: String = (0..500).map(|n| thinks(n) + &thinks(n + 1000) + &said(n)).collect();
    let file = File::new("counted", &text);
    let mut convo = file.open();
    let rest = |items: &[AgentItem]| items.iter().filter(|item| !item.is_note()).count();
    let view = convo.view();
    assert_eq!((view.len(), rest(&view), view[0].id()), (3 * MAX_AGENT_ITEMS - 2, MAX_AGENT_ITEMS, "m300"));
    let (items, more) = convo.older("m300", 4).unwrap();
    assert_eq!((ids(&items), more), (vec!["t1299", "m299", "t300", "t1300"], true));
    std::fs::write(&file.0, many(0..3) + &thinks(1)).unwrap();
    let news = convo.look(&[]).unwrap();
    assert_eq!((news.reset, ids(&news.items)), (true, vec!["m0", "m1", "m2", "t1"]));
}

#[test]
fn files_read_across_two_pages_are_one_item_whatever_was_thought_between() {
    let noise = format!(r#"{{"type":"noise","text":"{}"}}"#, "x".repeat(600_000)) + "\n";
    let text = said(0) + &reads(1) + &done(1) + &thinks(1) + &noise + &noise + &thinks(2) + &reads(2) + &done(2) + &thinks(3) + &many(1..MAX_AGENT_ITEMS);
    let file = File::new("seam-notes", &text);
    let mut convo = file.open();
    assert_eq!(ids(&convo.view())[..3], ["r2", "t3", "m1"]);
    let (items, more) = convo.older("r2", 50).unwrap();
    assert_eq!((ids(&items), more), (vec!["m0", "r1", "t1", "t2"], false));
    let AgentItem::Step(step) = &items[1] else { panic!("{items:?}") };
    assert_eq!(step.title, "Read 2 files");
    assert_eq!(convo.older("r2", 50).unwrap().0, items, "it is still known by the id it had");
    assert_eq!(ids(&convo.older("t3", 2).unwrap().0), ["t1", "t2"]);
    assert_eq!(ids(&convo.view())[..2], ["t3", "m1"]);
}

/// Two reads are one once what the person said between them is taken back. A phone that read
/// back to the second has not heard of that.
#[test]
fn files_read_around_what_is_taken_back_are_known_by_the_ids_they_had() {
    let text = said(0) + &reads(1) + &done(1) + &thinks(1) + &waits("enqueue", "one") + &reads(2) + &done(2) + &waits("enqueue", "two") + &many(1..MAX_AGENT_ITEMS + 50);
    let file = File::new("taken-back", &text);
    let mut convo = file.open();
    let first = convo.view()[0].id().to_string();
    let (items, _) = convo.older(&first, 51).unwrap();
    assert_eq!((items[0].id(), items.len()), ("r2", 51));
    file.add(&waits("popAll", "one"));
    assert_eq!(convo.look(&[]).unwrap(), News::default());
    let older = ["m0", "r1", "t1"];
    assert_eq!(ids(&convo.older("r2", 50).unwrap().0), older);
    // What came after it goes too.
    file.add(&waits("popAll", "two"));
    assert_eq!(convo.look(&[]).unwrap(), News::default());
    assert_eq!(ids(&convo.older("r2", 50).unwrap().0), older);
}
