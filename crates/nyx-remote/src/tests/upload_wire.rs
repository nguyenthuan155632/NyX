//! How an upload, and what is done with one, is written.

use super::agent_wire::{both, requests};
use super::pictures::PNG;
use crate::upload::{read_sum, sum};
use crate::{Mime, Request, UploadBegun, UploadKind, Uploaded, wire};

/// The one of "foob".
const SUM: &str = "a7452118bfc838ee7b2aac14a8bc88c50a1ae4620903c4f8cdd327bb79961899";

#[test]
fn an_upload_is_written_as_the_document_says() {
    let begin = |name: Option<&str>| Request::UploadBegin { kind: UploadKind::Image, name: name.map(Into::into), mime: Mime::Png, size: 4, sha256: SUM.into() };
    requests(vec![
        (begin(Some("Login.png")), &format!(r#"{{"id":4,"t":"upload_begin","kind":"image","name":"Login.png","mime":"image/png","size":4,"sha256":"{SUM}"}}"#)),
        (begin(None), &format!(r#"{{"id":4,"t":"upload_begin","kind":"image","mime":"image/png","size":4,"sha256":"{SUM}"}}"#)),
        (Request::UploadChunk { upload: "u1".into(), seq: 0, data: b"foob".into() }, r#"{"id":4,"t":"upload_chunk","upload":"u1","seq":0,"data":"Zm9vYg=="}"#),
        (Request::UploadEnd { upload: "u1".into() }, r#"{"id":4,"t":"upload_end","upload":"u1"}"#),
        (Request::UploadCancel { upload: "u1".into() }, r#"{"id":4,"t":"upload_cancel","upload":"u1"}"#),
        (Request::AgentReply { pane: 7, text: "Like this".into(), files: vec!["9f3c".into()] }, r#"{"id":4,"t":"agent_reply","pane":7,"text":"Like this","files":["9f3c"]}"#),
        (Request::TermPasteFile { pane: 7, file: "9f3c".into() }, r#"{"id":4,"t":"term_paste_file","pane":7,"file":"9f3c"}"#),
    ]);
    both(UploadBegun { upload: "u1".into() }, r#"{"upload":"u1"}"#);
    both(Uploaded { file: "9f3c".into(), width: Some(1080), height: Some(2400) }, r#"{"file":"9f3c","width":1080,"height":2400}"#);
    both(Uploaded { file: "9f3c".into(), width: None, height: None }, r#"{"file":"9f3c"}"#);
    assert_eq!(crate::feature::UPLOAD, "upload");
}

#[test]
fn what_is_no_picture_is_refused_by_its_name() {
    let read = |kind: &str, mime: &str| wire::read_call(format!(r#"{{"id":4,"t":"upload_begin","kind":"{kind}","mime":"{mime}","size":4,"sha256":"x"}}"#).as_bytes()).unwrap().1;
    assert!(read("image", "image/webp").is_ok());
    assert!(read("image", "image/heic").unwrap_err().contains("image/heic"));
    assert!(read("file", "image/png").unwrap_err().contains("file"));
    assert!(wire::read_call(br#"{"id":4,"t":"upload_chunk","upload":"u1","seq":0,"data":"no base64"}"#).unwrap().1.is_err());
}

#[test]
fn a_sum_is_64_digits_in_either_case() {
    let is = sum(PNG);
    assert!(is.len() == 64 && read_sum(&is).is_some() && read_sum(&is) == read_sum(&is.to_uppercase()));
    assert_eq!(sum(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert!(["", "e3b0", &"g".repeat(64)].iter().all(|text| read_sum(text).is_none()));
}
