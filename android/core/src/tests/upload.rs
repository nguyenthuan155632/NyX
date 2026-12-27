//! Pictures from the phone, for an agent and for a terminal.

use serde_json::json;

use super::{LONG, Mac, kind, read, result};
use crate::calls;

/// A PNG of `size` bytes, as far as its first ones say.
fn picture(size: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x03\0\0\0\x02\x08\x02\0\0\0".to_vec();
    bytes.resize(size, 7);
    bytes
}

#[test]
fn a_picture_is_sent_and_goes_to_an_agent_and_to_a_terminal() {
    let mac = Mac::new();
    let session = mac.session();
    let size = 700 * 1024;
    let mut steps = Vec::new();
    let sent = read(&calls::upload(session, &picture(size), "image/png", "Login", LONG, |there| {
        steps.push(there);
        true
    }));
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
    let ended = read(&calls::upload(session, &picture(2 * 1024 * 1024), "image/png", "", LONG, |there| there < 512 * 1024));
    assert_eq!(kind(&ended), "not_sent");
    assert!(mac.host.sent.lock().unwrap().is_empty());
    // There is room for the next.
    for _ in 0..3 {
        assert_eq!(read(&calls::upload(session, &picture(1000), "image/png", "", LONG, |_| true))["ok"], true);
    }
    calls::close(session);
}

#[test]
fn what_is_wrong_with_an_upload_is_told_apart() {
    let mac = Mac::new();
    let session = mac.session();
    let upload = |bytes: &[u8], mime: &str, name: &str| read(&calls::upload(session, bytes, mime, name, LONG, |_| true));
    let refused = upload(&picture(100), "image/png", "no");
    assert_eq!((kind(&refused), &refused["error"]["text"]), ("refused", &json!("Phones may not send pictures")));
    assert_eq!(kind(&upload(&picture(100), "image/jpeg", "")), "refused");
    assert_eq!(kind(&upload(&picture(100), "image/heic", "")), "other");
    assert_eq!(kind(&upload(&picture(13 * 1024 * 1024), "image/png", "")), "not_sent");
    calls::close(session);
    assert_eq!(kind(&upload(&picture(100), "image/png", "")), "closed");
}
