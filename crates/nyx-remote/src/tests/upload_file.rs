//! Files that are no pictures, and what is not taken of them.

use super::mac::{LONG, refused, times};
use super::pictures::PNG;
use super::upload::{album, begin_as, chunk, end};
use crate::limits::{MAX_UPLOAD, MAX_UPLOAD_FILE};
use crate::upload::sum;
use crate::{Mime, Request, RequestError, UploadIs, UploadKind, UploadLimits, Uploaded, feature};

fn begin(name: Option<&str>, mime: &str, bytes: &[u8]) -> Request {
    Request::UploadBegin { kind: UploadKind::File, name: name.map(Into::into), mime: mime.into(), size: bytes.len() as u64, sha256: sum(bytes) }
}

#[test]
fn a_file_comes_whole_and_nobody_looks_into_it() {
    let (mac, album) = album(times(), true);
    let session = mac.session(&mac.pair("Pixel 9"));
    let welcome = session.welcome();
    assert!(welcome.has(feature::UPLOAD) && welcome.has(feature::UPLOAD_FILES));
    assert_eq!(welcome.limits, Some(UploadLimits { picture: MAX_UPLOAD as u64, file: Some(MAX_UPLOAD_FILE as u64), reply_files: 4, uploads: 2 }));
    // Larger than a picture may be, and not what it is said to be.
    let bytes: Vec<u8> = (0..MAX_UPLOAD + 5).map(|i| (i * 31 % 251) as u8).collect();
    let sent = session.upload_file_while(&bytes, "../Q3/Plan  2026.PDF", "application/pdf", LONG, |_| true).unwrap();
    let told = |file: &str, name: &str, size: usize| Uploaded { file: file.into(), name: Some(name.into()), size: Some(size as u64), kind: Some(UploadKind::File), ..Uploaded::default() };
    assert_eq!(sent, told("file-1", "Plan 2026.PDF", bytes.len()));
    // One that is a picture stays a file when it is sent as one.
    assert_eq!(session.upload_file_while(PNG, "a\u{202e}gnp.exe", "", LONG, |_| true).unwrap(), told("file-2", "agnp.exe", PNG.len()));
    let kept = album.kept.lock().unwrap();
    assert!(kept[0].data == bytes && kept[1].data == PNG);
    assert_eq!((kept[0].is, kept[1].is, kept[0].name.as_deref(), kept[0].from.as_str()), (UploadIs::File, UploadIs::File, Some("Plan 2026.PDF"), "Pixel 9"));
}

#[test]
fn a_file_that_cannot_be_taken_is_refused_before_it_comes() {
    let (mac, album) = album(times(), true);
    let session = mac.session(&mac.pair("Phone"));
    for none in [None, Some(""), Some(".."), Some("a/"), Some("\u{202e}\n")] {
        assert_eq!(refused(begin_as(&session, begin(none, "text/plain", b"x"))), "a file has to have a name");
    }
    assert_eq!(refused(begin_as(&session, begin(Some("a.txt"), "", b""))), "the file is empty: there is nothing to send");
    let sized = |size| Request::UploadBegin { kind: UploadKind::File, name: Some("a".into()), mime: String::new(), size, sha256: sum(b"") };
    for size in [MAX_UPLOAD_FILE as u64 + 1, u64::MAX] {
        assert_eq!(refused(begin_as(&session, sized(size))), format!("a file has from 1 to 33554432 bytes, not {size}"));
    }
    let large = session.upload_file_while(&vec![0; MAX_UPLOAD_FILE + 1], "a", "", LONG, |_| true);
    assert_eq!(large, Err(RequestError::NotSent("the file is too large to send: 33554433 bytes, and 33554432 at most".into())));
    *album.closed.lock().unwrap() = Some("turn it on first".into());
    assert_eq!(refused(begin_as(&session, begin(Some("a"), "", b"x"))), "turn it on first");
    assert_eq!(mac.server.shared.uploads.held(), (0, 0));
}

#[test]
fn a_file_that_comes_otherwise_than_was_said_is_let_go() {
    let (mac, album) = album(times(), true);
    let session = mac.session(&mac.pair("Phone"));
    let upload = begin_as(&session, begin(Some("a.txt"), "text/plain", b"hello")).unwrap();
    chunk(&session, &upload, 0, b"jello").unwrap();
    assert_eq!(refused(end(&session, &upload)), "the file did not come as it was sent: its SHA-256 is another");
    let upload = begin_as(&session, begin(Some("a.txt"), "text/plain", b"hello")).unwrap();
    assert_eq!(refused(chunk(&session, &upload, 0, b"hello!")), "more of the file came than the 5 bytes it was said to have");
    // Pictures and files count together.
    let png = || Request::UploadBegin { kind: UploadKind::Image, name: None, mime: Mime::Png.text().into(), size: 9, sha256: sum(b"") };
    begin_as(&session, png()).unwrap();
    begin_as(&session, begin(Some("a"), "", b"x")).unwrap();
    assert_eq!(refused(begin_as(&session, begin(Some("a"), "", b"x"))), "only 2 files can be sent at once");
    assert!(album.kept.lock().unwrap().is_empty());
}

/// Newer phones meet NyX as it was before.
#[test]
fn a_mac_that_takes_only_pictures_says_so() {
    let (mac, _album) = album(times(), false);
    let session = mac.session(&mac.pair("Phone"));
    assert!(session.welcome().has(feature::UPLOAD) && !session.welcome().has(feature::UPLOAD_FILES));
    assert_eq!(session.welcome().limits.and_then(|limits| limits.file), None);
    assert_eq!(refused(begin_as(&session, begin(Some("a"), "", b"x"))), "this NyX takes no files from a phone, only pictures");
    let not_sent = session.upload_file_while(b"x", "a", "", LONG, |_| true);
    assert!(matches!(not_sent, Err(RequestError::NotSent(why)) if why.starts_with("this NyX takes no files from a phone, only pictures")));
    assert!(session.upload(PNG, Mime::Png, None, LONG).is_ok());
}
