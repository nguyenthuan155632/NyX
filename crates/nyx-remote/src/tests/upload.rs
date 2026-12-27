//! Pictures that a phone sends, and every way in which one is not taken.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::mac::{Fake, Folder, Hand, LONG, Mac, refused, times, until};
use super::pictures::PNG;
use crate::limits::{MAX_ID, MAX_REPLY_FILES, MAX_UPLOAD, MAX_UPLOAD_CHUNK, MAX_UPLOADS_IN_ALL};
use crate::timing::Timing;
use crate::upload::sum;
use crate::{Host, Mime, Notice, Request, RequestError, Session, Size, Upload, UploadBegun, UploadIs, UploadKind, Uploaded, Workspace, feature};

/// Keeps what is uploaded.
pub(super) struct Album {
    usual: Arc<Fake>,
    pub kept: Mutex<Vec<Upload>>,
    /// Why nothing may be uploaded, if so.
    pub closed: Mutex<Option<String>>,
    /// Takes other files too.
    files: bool,
}

impl Host for Album {
    fn workspace(&self) -> Result<Workspace, String> {
        self.usual.workspace()
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        self.usual.new_tab(window)
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        self.usual.answer(pane, text)
    }

    fn features(&self) -> &'static [&'static str] {
        if self.files { &[feature::AGENT, feature::TERM, feature::UPLOAD, feature::UPLOAD_FILES] } else { &[feature::AGENT, feature::TERM, feature::UPLOAD] }
    }

    fn upload_begins(&self) -> Result<(), String> {
        self.closed.lock().unwrap().clone().map_or(Ok(()), Err)
    }

    fn upload_store(&self, upload: Upload) -> Result<String, String> {
        self.usual.act(format!("store {} bytes", upload.data.len()))?;
        let mut kept = self.kept.lock().unwrap();
        kept.push(upload);
        Ok(format!("file-{}", kept.len()))
    }

    fn agent_reply(&self, pane: u64, text: &str) -> Result<(), String> {
        self.usual.act(format!("{text:?} for {pane}"))
    }

    fn agent_reply_with(&self, pane: u64, text: &str, files: &[String]) -> Result<(), String> {
        self.usual.act(format!("{text:?} for {pane} with {files:?}"))
    }

    fn term_paste_file(&self, pane: u64, file: &str) -> Result<(), String> {
        self.usual.act(format!("{file} into {pane}"))
    }

    fn notice(&self, what: Notice) {
        self.usual.notice(what);
    }
}

pub(super) fn album(timing: Timing, files: bool) -> (Mac, Arc<Album>) {
    let mut made = None;
    let clock = Arc::new(Hand::new());
    let mac = Mac::hosted(Folder::new(), Timing { clock: clock.clone(), ..timing }, clock, |usual| {
        let album = Arc::new(Album { usual, kept: Mutex::default(), closed: Mutex::default(), files });
        made = Some(album.clone());
        album
    });
    (mac, made.unwrap())
}

/// A PNG of `size` bytes, as far as its first ones say.
fn picture(size: usize) -> Vec<u8> {
    let mut bytes = PNG.to_vec();
    bytes.extend((PNG.len()..size).map(|i| (i * 31 % 251) as u8));
    bytes
}

fn begin(session: &Session, bytes: &[u8]) -> Result<String, RequestError> {
    begin_as(session, Request::UploadBegin { kind: UploadKind::Image, name: None, mime: "image/png".into(), size: bytes.len() as u64, sha256: sum(bytes) })
}

pub(super) fn begin_as(session: &Session, request: Request) -> Result<String, RequestError> {
    let result = session.request(request, LONG)?.outcome().map_err(RequestError::Refused)?;
    Ok(serde_json::from_value::<UploadBegun>(result).unwrap().upload)
}

pub(super) fn chunk(session: &Session, upload: &str, seq: u32, data: &[u8]) -> Result<(), RequestError> {
    let request = Request::UploadChunk { upload: upload.into(), seq, data: data.into() };
    session.request(request, LONG)?.outcome().map(drop).map_err(RequestError::Refused)
}

pub(super) fn end(session: &Session, upload: &str) -> Result<Uploaded, RequestError> {
    let result = session.request(Request::UploadEnd { upload: upload.into() }, LONG)?.outcome().map_err(RequestError::Refused)?;
    Ok(serde_json::from_value(result).unwrap())
}

const OVER: &str = "there is no such upload any more: send it again";

#[test]
fn a_picture_comes_whole_and_is_used_by_its_word() {
    let (mac, album) = album(times(), false);
    let session = mac.session(&mac.pair("Pixel 9"));
    assert!(session.welcome().has(feature::UPLOAD));
    let bytes = picture(MAX_UPLOAD);
    let mut seen = Vec::new();
    let sent = session.upload_while(&bytes, Mime::Png, Some(" ../../etc/\npasswd "), LONG, |there| {
        seen.push(there);
        true
    });
    assert_eq!(sent, Ok(Uploaded { file: "file-1".into(), width: Some(3), height: Some(2), ..Uploaded::default() }));
    assert!(seen.is_sorted() && seen.len() > 10 && (seen[0], seen[seen.len() - 1]) == (0, MAX_UPLOAD), "{seen:?}");
    {
        let kept = album.kept.lock().unwrap();
        assert!(kept[0].data == bytes, "every byte in its place");
        assert_eq!((kept[0].from.as_str(), kept[0].name.as_deref(), kept[0].is), ("Pixel 9", Some("../../etc/ passwd"), UploadIs::Picture { mime: Mime::Png, size: Size { width: 3, height: 2 } }), "the name is one line, and only a name");
    }
    assert_eq!(mac.server.shared.uploads.held(), (0, 0));

    let files = ["file-1".to_string()];
    session.agent_reply_with(7, "Look", &files, LONG).unwrap();
    session.agent_reply_with(7, "", &files, LONG).unwrap();
    session.agent_reply(7, "plain", LONG).unwrap();
    session.term_paste_file(8, "file-1", LONG).unwrap();
    let done = mac.host.done.lock().unwrap()[1..].to_vec();
    assert_eq!(done, [r#""Look" for 7 with ["file-1"]"#, r#""" for 7 with ["file-1"]"#, r#""plain" for 7"#, "file-1 into 8"]);
    // What cannot be the word of a file does not reach the app.
    assert_eq!(refused(session.agent_reply_with(7, "", &vec!["x".into(); MAX_REPLY_FILES + 1], LONG)), "only 4 pictures or files can go with one text, not 5");
    assert!(refused(session.term_paste_file(8, &"x".repeat(MAX_ID + 1), LONG)).contains("too long"));
    *mac.host.refusal.lock().unwrap() = Some("the disk is full".into());
    assert_eq!(refused(session.upload(PNG, Mime::Png, None, LONG)), "the disk is full");
    assert_eq!(mac.server.shared.uploads.held(), (0, 0));
}

#[test]
fn an_upload_that_breaks_a_rule_is_over() {
    let (mac, album) = album(times(), false);
    let session = mac.session(&mac.pair("Phone"));
    let bytes = picture(100);
    let held = || mac.server.shared.uploads.held();
    let broken = |parts: &[(u32, &[u8])]| {
        let upload = begin(&session, &bytes).unwrap();
        let (last, first) = parts.split_last().unwrap();
        first.iter().for_each(|(seq, data)| chunk(&session, &upload, *seq, data).unwrap());
        let why = refused(chunk(&session, &upload, last.0, last.1));
        assert_eq!(held(), (0, 0), "{why}");
        assert_eq!(refused(chunk(&session, &upload, last.0, last.1)), OVER);
        assert_eq!(refused(end(&session, &upload)), OVER);
        why
    };
    assert_eq!(broken(&[(1, &bytes)]), "part 1 of the picture came where part 0 was to come");
    assert_eq!(broken(&[(0, &bytes[..9]), (0, &bytes[..9])]), "part 0 of the picture came where part 1 was to come");
    assert_eq!(broken(&[(0, &bytes[..9]), (2, &bytes[9..])]), "part 2 of the picture came where part 1 was to come");
    assert_eq!(broken(&[(0, b"")]), "a part of a picture has from 1 to 524288 bytes, not 0");
    assert_eq!(broken(&[(0, &vec![1; MAX_UPLOAD_CHUNK + 1])]), "a part of a picture has from 1 to 524288 bytes, not 524289");
    assert_eq!(broken(&[(0, &bytes), (1, b"x")]), "more of the picture came than the 100 bytes it was said to have");

    let ends = |mime: Mime, said: &[u8], sent: &[u8]| {
        let upload = begin_as(&session, Request::UploadBegin { kind: UploadKind::Image, name: None, mime: mime.text().into(), size: said.len() as u64, sha256: sum(said) }).unwrap();
        chunk(&session, &upload, 0, sent).unwrap();
        let why = refused(end(&session, &upload));
        assert_eq!((held(), refused(end(&session, &upload)).as_str()), ((0, 0), OVER));
        why
    };
    assert_eq!(ends(Mime::Png, &bytes, &bytes[..99]), "only 99 of the 100 bytes of the picture came");
    let mut other = bytes.clone();
    other[99] ^= 1;
    assert_eq!(ends(Mime::Png, &bytes, &other), "the picture did not come as it was sent: its SHA-256 is another");
    assert_eq!(ends(Mime::Jpeg, &bytes, &bytes), "the picture is of another kind than was said");
    assert_eq!(ends(Mime::Png, b"#!/bin/sh", b"#!/bin/sh"), "this is no PNG, JPEG, WebP or GIF picture");
    assert!(album.kept.lock().unwrap().is_empty() && mac.host.done.lock().unwrap().is_empty(), "none of these reached the app");
}

#[test]
fn what_cannot_be_taken_is_refused_before_it_comes() {
    let (mac, album) = album(times(), false);
    let session = mac.session(&mac.pair("Phone"));
    let said = |size: u64, sha256: &str| begin_as(&session, Request::UploadBegin { kind: UploadKind::Image, name: None, mime: "image/png".into(), size, sha256: sha256.into() });
    let good = sum(b"");
    for size in [0, MAX_UPLOAD as u64 + 1, u64::MAX] {
        assert_eq!(refused(said(size, &good)), format!("a picture has from 1 to 12582912 bytes, not {size}"));
    }
    let heic = Request::UploadBegin { kind: UploadKind::Image, name: None, mime: "image/heic".into(), size: 9, sha256: good.clone() };
    assert_eq!(refused(begin_as(&session, heic)), "a picture is image/png, image/jpeg, image/webp or image/gif, not \"image/heic\"");
    assert_eq!(refused(said(9, "abc")), "the SHA-256 of a picture is 64 hexadecimal digits");
    let large = session.upload(&vec![0; MAX_UPLOAD + 1], Mime::Png, None, LONG);
    assert!(matches!(large, Err(RequestError::NotSent(why)) if why.contains("too large")));
    *album.closed.lock().unwrap() = Some("turn it on first".into());
    assert_eq!(refused(said(9, &good)), "turn it on first");
    assert_eq!(mac.server.shared.uploads.held(), (0, 0));
}

#[test]
fn only_so_many_are_under_way_and_each_is_of_its_connection() {
    let (mac, _album) = album(times(), false);
    let phones = [mac.pair("One"), mac.pair("Two"), mac.pair("Three")];
    let [one, two, three] = [0, 1, 2].map(|i| mac.session(&phones[i]));
    let bytes = picture(100);
    let first = begin(&one, &bytes).unwrap();
    let second = begin(&one, &bytes).unwrap();
    assert_eq!(refused(begin(&one, &bytes)), "only 2 pictures can be sent at once");
    // They go on side by side, and nobody else has a hand in them.
    chunk(&one, &first, 0, &bytes[..50]).unwrap();
    chunk(&one, &second, 0, &bytes).unwrap();
    assert_eq!((refused(chunk(&two, &first, 1, &bytes[50..])).as_str(), refused(end(&two, &second)).as_str()), (OVER, OVER));
    two.request(Request::UploadCancel { upload: first.clone() }, LONG).unwrap().outcome().unwrap();
    assert_eq!(mac.server.shared.uploads.held(), (2, 150));
    end(&one, &second).unwrap();
    chunk(&one, &first, 1, &bytes[50..]).unwrap();
    end(&one, &first).unwrap();

    let all: Vec<String> = [&one, &one, &two, &two].map(|session| begin(session, &bytes).unwrap()).into();
    assert_eq!(all.len(), MAX_UPLOADS_IN_ALL);
    assert_eq!(refused(begin(&three, &bytes)), "other phones are sending pictures: try again shortly");
    // One that is cancelled makes room, and so does a phone that goes.
    one.request(Request::UploadCancel { upload: all[0].clone() }, LONG).unwrap().outcome().unwrap();
    let mine = begin(&three, &bytes).unwrap();
    chunk(&two, &all[2], 0, &bytes).unwrap();
    drop(two);
    until("those of the phone that went are gone", || mac.server.shared.uploads.held() == (2, 0));
    chunk(&three, &mine, 0, &bytes).unwrap();
    end(&three, &mine).unwrap();
}

#[test]
fn a_phone_that_comes_back_is_not_held_up_by_what_it_began() {
    let (mac, _album) = album(times(), false);
    let (phone, other) = (mac.pair("Phone"), mac.pair("Other"));
    let bytes = picture(100);
    // Nobody has noticed yet that these two are dead.
    let dead = [mac.session(&phone), mac.session(&phone)];
    let began: Vec<String> = dead.iter().flat_map(|session| [begin(session, &bytes).unwrap(), begin(session, &bytes).unwrap()]).collect();
    assert_eq!(began.len(), MAX_UPLOADS_IN_ALL);
    assert!(refused(begin(&mac.session(&other), &bytes)).starts_with("other phones"), "it is not its own");
    let back = mac.session(&phone);
    let upload = begin(&back, &bytes).unwrap();
    assert_eq!(refused(chunk(&dead[0], &began[0], 0, &bytes)), OVER, "the oldest made room");
    chunk(&back, &upload, 0, &bytes).unwrap();
    end(&back, &upload).unwrap();
}

#[test]
fn one_of_which_nothing_more_comes_is_let_go() {
    let idle = Duration::from_millis(150);
    let (mac, album) = album(Timing { upload: idle, ..times() }, false);
    let session = mac.session(&mac.pair("Phone"));
    let bytes = picture(100);
    let upload = begin(&session, &bytes).unwrap();
    chunk(&session, &upload, 0, &bytes[..50]).unwrap();
    // Nobody asks for anything: the Mac sees to it by itself.
    until("it is let go", || mac.server.shared.uploads.held() == (0, 0));
    assert_eq!(refused(chunk(&session, &upload, 1, &bytes[50..])), OVER);
    assert!(session.request(Request::Ping, LONG).unwrap().ok && album.kept.lock().unwrap().is_empty());
}

#[test]
fn an_upload_that_the_phone_gives_up_leaves_nothing() {
    let (mac, album) = album(times(), false);
    let session = mac.session(&mac.pair("Phone"));
    let bytes = picture(3 * 1024 * 1024);
    let given_up = session.upload_while(&bytes, Mime::Png, None, LONG, |there| there < 1024 * 1024);
    assert_eq!(given_up, Err(RequestError::NotSent("the picture was not sent: it was cancelled".into())));
    until("the Mac let go of it", || mac.server.shared.uploads.held() == (0, 0));
    assert!(album.kept.lock().unwrap().is_empty());
    // A rule that is broken is told by the first part that broke it.
    assert_eq!(refused(session.upload(b"no picture", Mime::Png, None, LONG)), "this is no PNG, JPEG, WebP or GIF picture");
}

#[test]
fn an_app_without_uploads_says_that_it_takes_none() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    let no = "this NyX takes no pictures from a phone";
    assert!(!session.welcome().has(feature::UPLOAD));
    assert_eq!(refused(session.upload(PNG, Mime::Png, None, LONG)), no);
    assert_eq!(refused(session.agent_reply_with(7, "x", &["file".into()], LONG)), no);
    assert_eq!(refused(session.term_paste_file(7, "file", LONG)), no);
}
