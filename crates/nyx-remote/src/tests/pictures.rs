//! Pictures: how they are written, what their first bytes say, and those of a
//! conversation.

use super::agent_wire::{both, requests};
use super::mac::{LONG, Mac, refused};
use super::talk::Office;
use crate::limits::{MAX_ID, MAX_ITEM_PICTURES, MAX_LINE, MAX_MESSAGE, MAX_PICTURE, MAX_PICTURE_SIDE};
use crate::{AgentItem, AgentPicture, AgentStep, Mime, Picture, PictureSource, Request, StepKind, base64};

/// The beginning of a PNG of 3 by 2 pixels, which is all that is looked at.
pub(super) const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x03\0\0\0\x02\x08\x02\0\0\0";

fn picture(id: &str) -> AgentPicture {
    AgentPicture { id: id.into(), title: None, source: PictureSource::Tool, width: None, height: None }
}

#[test]
fn base64_is_as_everywhere() {
    for (plain, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")] {
        assert_eq!(base64::encode(plain.as_bytes()), coded);
        assert_eq!(base64::decode(coded).as_deref(), Some(plain.as_bytes()));
    }
    let all: Vec<u8> = (0..=255).collect();
    assert_eq!(base64::decode(&base64::encode(&all)), Some(all));
    assert_eq!(base64::encode(&[0xfb, 0xff, 0xfe]), "+//+");
    for odd in ["Z", "Zg", "Zg=", "Zm9-", "Zm 9", "=", "====", "Zg==Zg=="] {
        assert_eq!(base64::decode(odd), None, "{odd}");
    }
}

#[test]
fn the_pictures_of_a_conversation_are_written_as_the_document_says() {
    let full = AgentPicture { title: Some("login.png".into()), source: PictureSource::Read, width: Some(800), height: Some(600), ..picture("t1:0") };
    both(full, r#"{"id":"t1:0","title":"login.png","source":"Read","width":800,"height":600}"#);
    both(vec![PictureSource::Prompt, PictureSource::Read, PictureSource::Tool, PictureSource::Screenshot], r#"["Prompt","Read","Tool","Screenshot"]"#);
    both(
        AgentItem::Prompt { id: "1".into(), text: "Like this".into(), pictures: vec![AgentPicture { source: PictureSource::Prompt, ..picture("1:0") }], files: vec![], queued: false },
        r#"{"type":"prompt","id":"1","text":"Like this","pictures":[{"id":"1:0","source":"Prompt"}]}"#,
    );
    let step = AgentStep { id: "2".into(), kind: StepKind::Other, title: "Used computer".into(), pictures: vec![picture("2:0")], ..AgentStep::default() };
    both(AgentItem::Step(step), r#"{"type":"step","id":"2","kind":"Other","title":"Used computer","pictures":[{"id":"2:0","source":"Tool"}]}"#);
    requests(vec![(Request::AgentPicture { pane: 7, item: "i9".into(), picture: "i9:0".into(), max: 1200, sub: None }, r#"{"id":4,"t":"agent_picture","pane":7,"item":"i9","picture":"i9:0","max":1200}"#)]);
    both(Picture { mime: Mime::Jpeg, data: b"foob".into(), width: 4, height: 3 }, r#"{"mime":"image/jpeg","data":"Zm9vYg==","width":4,"height":3}"#);
    both(vec![Mime::Jpeg, Mime::Png, Mime::Webp, Mime::Gif], r#"["image/jpeg","image/png","image/webp","image/gif"]"#);
    assert!(serde_json::from_str::<Picture>(r#"{"mime":"image/png","data":"no base64","width":4,"height":3}"#).is_err());
}

#[test]
fn a_picture_of_a_conversation_is_sent_when_it_is_asked_for() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    session.agent_open(7, LONG).unwrap();
    mac.follow(&session, 7);
    let step = AgentStep { id: "s".into(), title: "Read login.png".into(), pictures: vec![picture("s:0")], ..AgentStep::default() };
    mac.say(7, AgentItem::Step(step));
    mac.follow(&session, 7);
    let got = session.agent_picture(7, "s", "s:0", 1200, LONG).unwrap();
    assert_eq!((got.data.as_slice(), got.mime, got.width, got.height), (PNG, Mime::Png, 3, 2));
    assert_eq!(*mac.host.done.lock().unwrap(), ["s:0 of s in 7 at 1200"]);

    // As much as may be, and one byte more.
    mac.talk.picture.lock().unwrap().data = vec![7; MAX_PICTURE];
    assert_eq!(session.agent_picture(7, "s", "s:0", 1200, LONG).unwrap().data.len(), MAX_PICTURE);
    const { assert!(MAX_PICTURE / 3 * 4 == 3 * 1024 * 1024 && MAX_PICTURE / 3 * 4 < MAX_MESSAGE) };
    mac.talk.picture.lock().unwrap().data.push(7);
    assert_eq!(refused(session.agent_picture(7, "s", "s:0", 1200, LONG)), "the picture is too large to send: 2359297 bytes, and 2359296 at most");

    let done = mac.host.done.lock().unwrap().len();
    let long = "x".repeat(MAX_ID + 1);
    assert!(refused(session.agent_picture(7, &long, "s:0", 1200, LONG)).contains("too long"));
    assert!(refused(session.agent_picture(7, "s", &long, 1200, LONG)).contains("too long"));
    for max in [0, MAX_PICTURE_SIDE + 1] {
        assert!(refused(session.agent_picture(7, "s", "s:0", max, LONG)).contains("from 1 to 8192 pixels"));
    }
    assert_eq!(mac.host.done.lock().unwrap().len(), done, "none of these reached the app");
    *mac.host.refusal.lock().unwrap() = Some("that picture is gone".into());
    assert_eq!(refused(session.agent_picture(7, "s", "s:0", 1200, LONG)), "that picture is gone");
}

#[test]
fn too_many_pictures_of_an_item_are_cut() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    let mut pictures = vec![picture(&"x".repeat(MAX_ID + 1))];
    pictures.extend((0..=MAX_ITEM_PICTURES).map(|i| AgentPicture { title: Some("t".repeat(MAX_LINE + 1)), ..picture(&i.to_string()) }));
    mac.say(7, AgentItem::Prompt { id: "p".into(), text: String::new(), pictures, files: vec![], queued: false });
    let view = session.agent_open(7, LONG).unwrap();
    let AgentItem::Prompt { pictures, .. } = &view.items[0] else { panic!("a prompt") };
    assert_eq!((pictures.len(), pictures[0].id.as_str()), (MAX_ITEM_PICTURES, "0"));
    assert!(pictures.iter().all(|picture| picture.title.as_ref().is_some_and(|title| title.len() <= MAX_LINE && title.ends_with('…'))));
}

#[test]
fn an_app_without_conversations_has_no_pictures_of_them() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    assert_eq!(refused(session.agent_picture(7, "s", "s:0", 1200, LONG)), "this NyX does not show the conversations of agents");
}
