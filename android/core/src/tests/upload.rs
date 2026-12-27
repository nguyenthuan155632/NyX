//! Pictures from the phone, for an agent and for a terminal.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use super::{LONG, Mac, kind, read, result};
use crate::calls;

/// A PNG of `size` bytes, as far as its first ones say.
fn picture(size: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x03\0\0\0\x02\x08\x02\0\0\0".to_vec();
    bytes.resize(size, 7);
    bytes
}

/// A file of the phone, which goes with this.
struct OnPhone(PathBuf);

impl OnPhone {
    fn new(bytes: &[u8]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("nyx-core-upload-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::write(&path, bytes).unwrap();
        Self(path)
    }

    fn send(&self, session: i64, kind: &str, mime: &str, name: &str, goes_on: impl FnMut(usize) -> bool) -> Value {
        read(&calls::upload(session, self.0.to_str().unwrap(), kind, mime, name, LONG, goes_on))
    }
}

impl Drop for OnPhone {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn send(session: i64, bytes: &[u8], mime: &str, name: &str, goes_on: impl FnMut(usize) -> bool) -> Value {
    OnPhone::new(bytes).send(session, "image", mime, name, goes_on)
}

#[test]
fn a_picture_is_sent_and_goes_to_an_agent_and_to_a_terminal() {
    let mac = Mac::new();
    let session = mac.session();
    let size = 700 * 1024;
    let mut steps = Vec::new();
    let sent = send(session, &picture(size), "image/png", "Login", |there| {
        steps.push(there);
        true
    });
    assert_eq!(sent, json!({ "ok": true, "file": "file-1", "width": 3, "height": 2 }));
    assert_eq!((steps.first(), steps.last()), (Some(&0), Some(&size)));
    assert!(steps.is_sorted() && steps.len() > 2, "{steps:?}");
    assert_eq!(*mac.host.sent.lock().unwrap(), [size]);

    result(session, json!({ "t": "agent_reply", "pane": 7, "text": "", "files": ["file-1"] }));
    result(session, json!({ "t": "term_paste_file", "pane": 7, "file": "file-1" }));
    assert_eq!(*mac.host.done.lock().unwrap(), ["\"\" with file-1 into 7", "file-1 into 7"]);
    let gone = read(&calls::request(session, &json!({ "t": "term_paste_file", "pane": 7, "file": "gone" }).to_string(), LONG));
    assert_eq!((kind(&gone), &gone["error"]["text"]), ("refused", &json!("this picture is not kept any more: send it again")));
    calls::close(session);
}

#[test]
fn an_upload_ends_when_nobody_wants_it_any_more() {
    let mac = Mac::new();
    let session = mac.session();
    let ended = send(session, &picture(2 * 1024 * 1024), "image/png", "", |there| there < 512 * 1024);
    assert_eq!(kind(&ended), "not_sent");
    assert!(mac.host.sent.lock().unwrap().is_empty());
    // There is room for the next.
    for _ in 0..3 {
        assert_eq!(send(session, &picture(1000), "image/png", "", |_| true)["ok"], true);
    }
    calls::close(session);
}

#[test]
fn what_is_wrong_with_an_upload_is_told_apart() {
    let mac = Mac::new();
    let session = mac.session();
    let upload = |bytes: &[u8], mime: &str, name: &str| send(session, bytes, mime, name, |_| true);
    let refused = upload(&picture(100), "image/png", "no");
    assert_eq!((kind(&refused), &refused["error"]["text"]), ("refused", &json!("Phones may not send pictures")));
    assert_eq!(kind(&upload(&picture(100), "image/jpeg", "")), "refused");
    assert_eq!(kind(&upload(&picture(100), "image/heic", "")), "other");
    assert_eq!(kind(&upload(&picture(13 * 1024 * 1024), "image/png", "")), "not_sent");
    calls::close(session);
    assert_eq!(kind(&upload(&picture(100), "image/png", "")), "closed");
}

#[test]
fn any_other_file_goes_as_it_is() {
    let mac = Mac::new();
    let session = mac.session();
    // No picture, whatever it is taken for, and none is looked for in it.
    let notes = OnPhone::new(&[b'a'; 300_000]);
    let mut last = 0;
    let sent = notes.send(session, "file", "text/plain", "notes.txt", |there| {
        last = there;
        true
    });
    assert_eq!(sent, json!({ "ok": true, "file": "file-1", "kind": "file", "name": "notes.txt", "size": 300_000 }));
    assert_eq!((last, mac.host.sent.lock().unwrap().as_slice()), (300_000, &[300_000][..]));
    assert_eq!(notes.send(session, "file", "", "notes", |_| true)["ok"], true);
    assert_eq!(kind(&notes.send(session, "image", "text/plain", "", |_| true)), "other");
    assert_eq!(kind(&notes.send(session, "folder", "", "", |_| true)), "other");

    let large = OnPhone::new(&[]);
    fs::OpenOptions::new().write(true).open(&large.0).unwrap().set_len((32 << 20) + 1).unwrap();
    let refused = large.send(session, "file", "", "large", |_| true);
    assert_eq!(kind(&refused), "not_sent");
    assert!(refused["error"]["text"].as_str().unwrap().contains("the file is too large"), "{refused}");
    calls::close(session);
}

#[test]
fn a_file_that_is_gone_or_empty_ends_nothing() {
    let mac = Mac::new();
    let session = mac.session();
    let gone = read(&calls::upload(session, "/nowhere/at/all", "file", "", "x", LONG, |_| true));
    assert_eq!(kind(&gone), "other");
    let empty = OnPhone::new(&[]).send(session, "file", "", "empty", |_| true);
    assert!(empty["ok"].is_boolean(), "{empty}");
    assert_eq!(send(session, &picture(100), "image/png", "", |_| true)["ok"], true);
    calls::close(session);
}
