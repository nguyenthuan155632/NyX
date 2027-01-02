use std::fs;
use std::io::ErrorKind;

use serde_json::json;

use super::tests::Temp;
use super::*;
use crate::hook::Agent;

const PICTURES: &str = include_str!("../../tests/fixtures/transcripts/pictures.jsonl");
const CODEX: &str = include_str!("../../tests/fixtures/transcripts/codex.jsonl");

/// The lines of `text` with their places.
fn lines(text: &str) -> Vec<Line> {
    let mut offset = 0;
    let line = |text: &str| {
        let line = Line { offset, text: text.into() };
        offset += text.len() as u64 + 1;
        line
    };
    text.lines().map(line).collect()
}

fn read(agent: Agent, text: &str) -> Conversation {
    let mut all = Conversation::new(agent);
    lines(text).iter().for_each(|line| drop(all.feed(line)));
    all
}

/// Each picture in a line, after the item it belongs to.
fn told(all: &Conversation) -> Vec<String> {
    let one = |item: &Item, picture: &Picture| format!("{}: {} {:?} {:?} {}", item.id(), picture.id, picture.source, picture.title.as_deref().unwrap_or("-"), picture.media_type);
    all.items().iter().flat_map(|item| item.pictures().iter().map(move |picture| one(item, picture))).collect()
}

const ALL: [&str; 6] = [
    "p1: p1:0 Prompt \"-\" image/png",
    "toolu_a: toolu_b:0 Read \"login.png\" image/png",
    "toolu_c: toolu_c:0 Screenshot \"-\" image/png",
    "toolu_d: toolu_d:0 Tool \"-\" image/png",
    "toolu_d: toolu_d:1 Tool \"-\" image/png",
    "p11: p11:0 Prompt \"-\" image/png",
];

/// Whether it is one of the fixture, whole: they have one pixel each.
fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.ends_with(b"IEND\xaeB`\x82") && bytes[16..24] == [0, 0, 0, 1, 0, 0, 0, 1]
}

#[test]
fn a_picture_is_kept_by_its_place_and_read_when_it_is_asked_for() {
    let file = Temp::new("pictures", PICTURES);
    let all = read(Agent::Claude, PICTURES);
    assert_eq!(told(&all), ALL);
    assert!(!format!("{all:?}").contains("iVBOR"), "no bytes are kept");
    assert!(matches!(all.items().last(), Some(Item::Prompt { text, .. }) if text.is_empty()), "a prompt that is only a picture");
    let mut seen = Vec::new();
    for id in ["p1:0", "toolu_b:0", "toolu_c:0", "toolu_d:0", "toolu_d:1"] {
        let picture = all.picture(&file.0, id).unwrap();
        assert!(is_png(&picture.bytes) && picture.media_type == "image/png", "{id}");
        assert!(!seen.contains(&picture.bytes), "{id} is another one");
        seen.push(picture.bytes);
    }
    assert_eq!(all.picture(&file.0, "p11:0").unwrap().bytes, seen[4]);
    assert_eq!(all.picture(&file.0, "p2:0").unwrap_err().kind(), ErrorKind::NotFound);
    // The file is another one now.
    fs::write(&file.0, "{\"short\":1}\n").unwrap();
    assert_eq!(all.picture(&file.0, "p1:0").unwrap_err().kind(), ErrorKind::UnexpectedEof);
    fs::write(&file.0, "{} ".repeat(PICTURES.len())).unwrap();
    assert_eq!(all.picture(&file.0, "p1:0").unwrap_err().kind(), ErrorKind::InvalidData);
}

#[test]
fn pictures_are_the_same_wherever_reading_begins() {
    let all = lines(PICTURES);
    for start in 0..=all.len() {
        let mut later = Conversation::new(Agent::Claude);
        all[start..].iter().for_each(|line| drop(later.feed(line)));
        later.prepend(&all[..start]);
        assert_eq!(told(&later), ALL, "from {start}");
        // A line that comes twice adds none.
        later.feed(&all[5]);
        assert_eq!(told(&later), ALL, "from {start}");
    }
    let mut last = read(Agent::Claude, PICTURES);
    last.keep_last(2);
    assert_eq!(told(&last), ALL[3..]);
    assert!(last.find_picture("p1:0").is_none());
}

#[test]
fn a_file_that_was_read_is_taken_from_beside_the_result_too() {
    let data = "iVBORw0KGgo=";
    let call = json!({ "type": "assistant", "uuid": "a", "message": { "content": [{ "type": "tool_use", "id": "t", "name": "Read", "input": { "file_path": "/a/b.png" } }] } });
    let result = json!({ "type": "user", "uuid": "b", "message": { "content": [{ "type": "tool_result", "tool_use_id": "t", "content": "ok" }] }, "toolUseResult": { "type": "image", "file": { "base64": data, "type": "image/png" } } });
    let text = format!("{call}\n{result}\n");
    let all = read(Agent::Claude, &text);
    assert_eq!(told(&all), ["t: t:0 Read \"b.png\" image/png"]);
    let file = Temp::new("beside", &text);
    assert_eq!(all.picture(&file.0, "t:0").unwrap().bytes, b"\x89PNG\r\n\x1a\n");
}

#[test]
fn what_has_no_bytes_in_the_transcript_is_no_picture() {
    let odd = [json!({ "type": "image" }), json!({ "type": "image", "source": { "type": "url", "url": "https://example.com/a.png" } }), json!({ "type": "image", "source": { "type": "base64", "data": "" } }), json!({ "type": "image", "source": { "data": "a\nb" } })];
    for block in odd {
        let line = json!({ "type": "user", "uuid": "u", "message": { "content": [{ "type": "text", "text": "Look" }, block] } }).to_string();
        let all = read(Agent::Claude, &line);
        assert!(all.items().len() == 1 && told(&all).is_empty(), "{line}");
    }
}

#[test]
fn a_picture_that_is_too_large_is_not_read() {
    let file = Temp::new("large", "");
    let place = |bytes: usize| Picture { id: "p".into(), source: PictureSource::Tool, title: None, media_type: "image/png".into(), place: PicturePlace::Inline(DetailRef { offset: 0, len: (bytes / 3 * 4) as u64 }) };
    let error = read_picture(&file.0, &place(limits::PICTURE + 3)).unwrap_err();
    assert!(error.to_string().contains("too large") && error.to_string().contains("20 MiB at most"), "{error}");
    // One that is not is looked for, and is not there.
    assert_eq!(read_picture(&file.0, &place(300)).unwrap_err().kind(), ErrorKind::UnexpectedEof);

    let big = Temp::new("big", "");
    fs::File::options().write(true).open(&big.0).unwrap().set_len(limits::PICTURE as u64 + 1).unwrap();
    let named = Picture { place: PicturePlace::File(big.0.clone()), ..place(3) };
    assert!(read_picture(&file.0, &named).unwrap_err().to_string().contains("too large"));
}

#[test]
fn codex_names_the_file_of_a_picture() {
    let all = read(Agent::Codex, CODEX);
    assert_eq!(told(&all), ["i11: i11:0 Read \"login.png\" image/png"]);
    let source = Temp::new("source", PICTURES);
    let png = read(Agent::Claude, PICTURES).picture(&source.0, "p1:0").unwrap().bytes;
    let named = Temp::new("named", "");
    let rollout = CODEX.replace("/Users/sam/work/shop/docs/login.png", named.0.to_str().unwrap());
    let all = read(Agent::Codex, &rollout);
    let picture = || all.picture(Path::new("/nowhere"), "i11:0");
    assert_eq!(picture().unwrap_err().to_string(), "the file is no picture");
    fs::write(&named.0, "root:x:0:0").unwrap();
    assert_eq!(picture().unwrap_err().to_string(), "the file is no picture", "whatever the transcript names");
    fs::write(&named.0, &png).unwrap();
    // Its name says nothing of what it is. The bytes do.
    assert_eq!((all.find_picture("i11:0").unwrap().media_type.as_str(), picture().unwrap()), ("image/*", PictureBytes { media_type: "image/png".into(), bytes: png }));
    let folder = Picture { place: PicturePlace::File(std::env::temp_dir()), ..all.find_picture("i11:0").unwrap().clone() };
    assert_eq!(read_picture(Path::new("/nowhere"), &folder).unwrap_err().to_string(), "the picture is no file");
}

#[test]
fn codex_names_the_file_of_a_picture_by_a_url_too() {
    let source = Temp::new("url-source", PICTURES);
    let png = read(Agent::Claude, PICTURES).picture(&source.0, "p1:0").unwrap().bytes;
    let named = Temp::new("my shot", "");
    fs::write(&named.0, &png).unwrap();
    // As Codex 0.180 writes it.
    let url = format!("file://{}", named.0.to_str().unwrap().replace(' ', "%20"));
    let all = read(Agent::Codex, &CODEX.replace("/Users/sam/work/shop/docs/login.png", &url));
    assert_eq!(all.find_picture("i11:0").unwrap().place, PicturePlace::File(named.0.clone()));
    assert_eq!(all.picture(Path::new("/nowhere"), "i11:0").unwrap().bytes, png);
    fs::remove_file(&named.0).unwrap();
    assert_eq!(all.picture(Path::new("/nowhere"), "i11:0").unwrap_err().kind(), ErrorKind::NotFound);
}
