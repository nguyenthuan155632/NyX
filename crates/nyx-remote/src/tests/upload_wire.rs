//! How an upload, and what is done with one, is written.

use super::agent_wire::{both, requests};
use super::pictures::PNG;
use crate::upload::{read_sum, sum};
use crate::{AgentFile, AgentItem, Request, UploadBegun, UploadKind, UploadLimits, Uploaded, Welcome, wire};

/// The one of "foob".
const SUM: &str = "a7452118bfc838ee7b2aac14a8bc88c50a1ae4620903c4f8cdd327bb79961899";

#[test]
fn an_upload_is_written_as_the_document_says() {
    let begin = |name: Option<&str>| Request::UploadBegin { kind: UploadKind::Image, name: name.map(Into::into), mime: "image/png".into(), size: 4, sha256: SUM.into() };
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
    both(Uploaded { file: "9f3c".into(), width: Some(1080), height: Some(2400), ..Uploaded::default() }, r#"{"file":"9f3c","width":1080,"height":2400}"#);
    both(Uploaded { file: "9f3c".into(), ..Uploaded::default() }, r#"{"file":"9f3c"}"#);
    assert_eq!(crate::feature::UPLOAD, "upload");
}

#[test]
fn a_file_is_written_as_the_document_says() {
    let begin = Request::UploadBegin { kind: UploadKind::File, name: Some("Plan.pdf".into()), mime: "application/pdf".into(), size: 4, sha256: SUM.into() };
    requests(vec![(begin, &format!(r#"{{"id":4,"t":"upload_begin","kind":"file","name":"Plan.pdf","mime":"application/pdf","size":4,"sha256":"{SUM}"}}"#))]);
    let read = |rest: &str| wire::read_call(format!(r#"{{"id":4,"t":"upload_begin","size":4,"sha256":"x",{rest}}}"#).as_bytes()).unwrap().1;
    assert!(matches!(read(r#""kind":"file","name":"x""#), Ok(Request::UploadBegin { mime, .. }) if mime.is_empty()), "the phone may not know what it is");
    assert!(read(r#""kind":"folder","name":"x""#).unwrap_err().contains("folder"));
    let told = Uploaded { file: "9f3c".into(), name: Some("Plan.pdf".into()), size: Some(4), kind: Some(UploadKind::File), ..Uploaded::default() };
    both(told, r#"{"file":"9f3c","name":"Plan.pdf","size":4,"kind":"file"}"#);
    let prompt = |size| AgentItem::Prompt { id: "1".into(), text: "Sum it up".into(), pictures: vec![], files: vec![AgentFile { name: "Plan.pdf".into(), size, kind: UploadKind::File }], queued: false };
    both(prompt(Some(4)), r#"{"type":"prompt","id":"1","text":"Sum it up","files":[{"name":"Plan.pdf","size":4,"kind":"file"}]}"#);
    both(prompt(None), r#"{"type":"prompt","id":"1","text":"Sum it up","files":[{"name":"Plan.pdf","kind":"file"}]}"#);
    assert_eq!(crate::feature::UPLOAD_FILES, "upload_files");
    assert!(wire::read_call(br#"{"id":4,"t":"upload_chunk","upload":"u1","seq":0,"data":"no base64"}"#).unwrap().1.is_err());
}

/// Those that are installed say hello to a Mac that says more.
#[test]
fn what_is_taken_is_said_with_the_hello_and_may_be_missing() {
    let welcome = |features: Vec<&str>| Welcome { mac: "Studio".into(), nyx: "1".into(), proto: 1, limits: UploadLimits::of(&features), features: features.into_iter().map(Into::into).collect(), run: None };
    both(welcome(vec!["upload", "upload_files"]), r#"{"mac":"Studio","nyx":"1","proto":1,"features":["upload","upload_files"],"limits":{"picture":12582912,"file":33554432,"reply_files":4,"uploads":2}}"#);
    both(welcome(vec!["upload"]), r#"{"mac":"Studio","nyx":"1","proto":1,"features":["upload"],"limits":{"picture":12582912,"reply_files":4,"uploads":2}}"#);
    both(welcome(vec!["term"]), r#"{"mac":"Studio","nyx":"1","proto":1,"features":["term"]}"#);
    both(Welcome { run: Some("5f0c".into()), ..welcome(vec!["term"]) }, r#"{"mac":"Studio","nyx":"1","proto":1,"features":["term"],"run":"5f0c"}"#);
}

#[test]
fn a_sum_is_64_digits_in_either_case() {
    let is = sum(PNG);
    assert!(is.len() == 64 && read_sum(&is).is_some() && read_sum(&is) == read_sum(&is.to_uppercase()));
    assert_eq!(sum(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert!(["", "e3b0", &"g".repeat(64)].iter().all(|text| read_sum(text).is_none()));
}
