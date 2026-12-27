//! The pictures and files that phones sent: each in a folder of its own, under a
//! name that is made here. A phone gets a word for one, which is good until NyX quits, and
//! never learns where it is. They are in the folder for caches, as they are of use
//! only until the agent has read them: old ones go by themselves.

use std::collections::HashMap;
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use nyx_remote::{Mime, Upload, UploadIs};

mod marks;
pub mod prompt;

/// How long one is kept.
const KEEPS: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Most bytes of all of them. The oldest go first.
const MOST: u64 = 200 * 1024 * 1024;
/// Most characters of a picture's name, without its ending.
const NAME: usize = 40;
/// What every other file is called. No picture is: its name has no `_`.
const FILE: &str = "phone_file";
/// Most characters of the ending that such a file may keep.
const END: usize = 10;

// The app on a phone knows these by “Let phones send pictures” and “send it again”.
pub const PICTURES_OFF: &str = "Phones may not send pictures and files: turn on “Let phones send pictures and files” in the Phone panel on the Mac";
const GONE: &str = "this is not kept on the Mac any more: send it again";

/// One that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub path: PathBuf,
    /// The name of the phone.
    pub from: String,
    pub bytes: u64,
    /// It is no picture, or was not sent as one.
    pub file: bool,
}

pub struct Uploads {
    /// `None` on a Mac without a folder for caches.
    folder: Option<PathBuf>,
    /// By the word that the phone has.
    sent: Mutex<HashMap<String, Sent>>,
}

impl Default for Uploads {
    fn default() -> Self {
        Self::within(folder())
    }
}

/// `~/Library/Caches/Nyx/phone-uploads`.
fn folder() -> Option<PathBuf> {
    dirs::cache_dir().map(|caches| caches.join("Nyx/phone-uploads"))
}

/// Deletes those that are too old, on a thread of its own.
pub fn clean() {
    let work = || {
        if let Some(folder) = folder() {
            make_room(&folder, SystemTime::now(), 0);
        }
    };
    let _ = std::thread::Builder::new().name("nyx-remote-uploads".into()).spawn(work);
}

impl Uploads {
    fn within(folder: Option<PathBuf>) -> Self {
        Self { folder, sent: Mutex::default() }
    }

    /// Writes `upload` to a file that only this user reads. The word for it.
    pub fn store(&self, upload: &Upload, now: SystemTime) -> Result<String, String> {
        let folder = self.folder.as_ref().ok_or("this Mac has no folder for what a phone sends")?;
        let bytes = upload.data.len() as u64;
        make_room(folder, now, bytes);
        let file = upload.is == UploadIs::File;
        let what = if file { "file" } else { "picture" };
        let path = write(folder, upload).map_err(|error| format!("the {what} could not be kept on the Mac: {error}"))?;
        let word = random();
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        sent.retain(|_, sent| sent.path.exists());
        sent.insert(word.clone(), Sent { path, from: upload.from.clone(), bytes, file });
        Ok(word)
    }

    /// The one that `word` stands for, if it is still there.
    pub fn find(&self, word: &str) -> Result<Sent, String> {
        let sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        sent.get(word).filter(|sent| sent.path.is_file()).cloned().ok_or_else(|| GONE.into())
    }
}

/// 128 random bits.
fn random() -> String {
    let mut bytes = [0u8; 16];
    // SAFETY: fills the buffer, which is as long as told, and never fails.
    unsafe { libc::arc4random_buf(bytes.as_mut_ptr().cast(), bytes.len()) };
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn write(folder: &Path, upload: &Upload) -> io::Result<PathBuf> {
    DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    // Something else in its place, such as a link, would lead elsewhere.
    if !fs::symlink_metadata(folder)?.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotADirectory, format!("{} is no folder", folder.display())));
    }
    fs::set_permissions(folder, Permissions::from_mode(0o700))?;
    let own = folder.join(random());
    DirBuilder::new().mode(0o700).create(&own)?;
    let name = upload.name.as_deref();
    let path = own.join(match upload.is {
        UploadIs::Picture { mime, .. } => picture_name(name, mime),
        UploadIs::File => plain_name(name.unwrap_or_default()),
    });
    let written = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).and_then(|mut file| file.write_all(&upload.data));
    if let Err(error) = written {
        let _ = fs::remove_dir_all(&own);
        return Err(error);
    }
    if upload.is == UploadIs::File {
        // On a disk that keeps neither it is a file all the same.
        let _ = marks::quarantine(&path);
        let _ = name.map(|name| marks::set_name(&path, name));
    }
    Ok(path)
}

/// The name of a file that is no picture. Of what the phone called it only the
/// ending is in it, as programs go by that, and only when it is a plain word.
fn plain_name(name: &str) -> String {
    let end = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, end)| end.to_ascii_lowercase());
    match end.filter(|end| (1..=END).contains(&end.len()) && end.bytes().all(|b| b.is_ascii_alphanumeric())) {
        Some(end) => format!("{FILE}.{end}"),
        None => FILE.into(),
    }
}

/// A name that is one word for a shell and for an agent, and says nothing of a
/// folder. How it ends is what the picture is, whatever the phone called it.
fn picture_name(name: Option<&str>, mime: Mime) -> String {
    let end = match mime {
        Mime::Jpeg => "jpg",
        Mime::Png => "png",
        Mime::Webp => "webp",
        Mime::Gif => "gif",
    };
    let name = name.unwrap_or_default();
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let words: Vec<&str> = stem.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let stem: String = words.join("-").chars().take(NAME).collect();
    let stem = stem.trim_end_matches('-');
    format!("{}.{end}", if stem.is_empty() { "picture" } else { stem })
}

/// Whether a folder with this name was made here.
fn is_own(name: &str) -> bool {
    name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Deletes what is too old by `now`, and then the oldest until there is room for
/// `bytes` more. Only folders that were made here.
fn make_room(folder: &Path, now: SystemTime, bytes: u64) {
    if !fs::symlink_metadata(folder).is_ok_and(|is| is.is_dir()) {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else { return };
    let mut there: Vec<_> = entries
        .flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(is_own))
        .filter_map(|entry| {
            let is = entry.metadata().ok().filter(fs::Metadata::is_dir)?;
            Some((is.modified().ok()?, size(&entry.path()), entry.path()))
        })
        .collect();
    there.sort();
    let mut all: u64 = there.iter().map(|(_, size, _)| size).sum();
    for (since, size, path) in there {
        let old = now.duration_since(since).is_ok_and(|age| age > KEEPS);
        if (old || all + bytes > MOST) && fs::remove_dir_all(&path).is_ok() {
            all -= size;
        }
    }
}

fn size(folder: &Path) -> u64 {
    fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|entry| entry.metadata().ok()).map(|is| is.len()).sum()
}

#[cfg(test)]
mod tests {
    use nyx_remote::Size;

    use super::*;
    use crate::remote::panel::SEND_PICTURES;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("nyx-uploads-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }

        fn uploads(&self) -> Uploads {
            Uploads::within(Some(self.0.join("phone-uploads")))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn upload(name: &str, data: &[u8]) -> Upload {
        Upload { from: "Pixel 9".into(), name: Some(name.into()), is: UploadIs::Picture { mime: Mime::Png, size: Size { width: 3, height: 2 } }, data: data.into() }
    }

    fn age(path: &Path, days: u64) {
        let then = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
        fs::File::open(path.parent().unwrap()).unwrap().set_modified(then).unwrap();
    }

    #[test]
    fn a_picture_is_in_a_file_that_only_this_user_reads() {
        let folder = Folder::new("kept");
        let uploads = folder.uploads();
        let word = uploads.store(&upload("../../.ssh/config", b"picture"), SystemTime::now()).unwrap();
        let sent = uploads.find(&word).unwrap();
        assert_eq!((fs::read(&sent.path).unwrap(), sent.from.as_str(), sent.bytes), (b"picture".to_vec(), "Pixel 9", 7));
        assert!(sent.path.starts_with(folder.0.join("phone-uploads")) && sent.path.components().all(|part| part.as_os_str() != ".."));
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let own = sent.path.parent().unwrap();
        assert_eq!((mode(&sent.path), mode(own), mode(own.parent().unwrap())), (0o600, 0o700, 0o700));
        assert!(!sent.path.to_string_lossy().contains(&word), "neither says anything of the other");
        // The same again is another one.
        let again = uploads.store(&upload("../../.ssh/config", b"picture"), SystemTime::now()).unwrap();
        assert!(again != word && uploads.find(&again).unwrap().path != sent.path);
        // A made up word, one of the NyX before this one, and one whose file went.
        assert_eq!(uploads.find("made-up"), Err(GONE.into()));
        assert_eq!(folder.uploads().find(&word), Err(GONE.into()));
        fs::remove_file(&sent.path).unwrap();
        assert_eq!(uploads.find(&word), Err(GONE.into()));
    }

    #[test]
    fn the_name_of_a_file_is_one_plain_word() {
        let name = |name: &str| picture_name(Some(name), Mime::Jpeg);
        assert_eq!(name("Screenshot 2026-12-27 at 10.12.PNG"), "Screenshot-2026-12-27-at-10-12.jpg");
        assert_eq!((name("../../etc/passwd"), name("a/b/c.png")), ("picture.jpg".into(), "a-b-c.jpg".into()));
        assert_eq!(name("-rf $(reboot);'x"), "rf-reboot-x.jpg");
        assert_eq!((name("ảnh.png"), name(".png"), name("\u{202e}")), ("nh.jpg".into(), "picture.jpg".into(), "picture.jpg".into()));
        assert_eq!(name(&"long ".repeat(40)).len(), "long-".len() * 8 - 1 + ".jpg".len());
        assert_eq!(picture_name(None, Mime::Webp), "picture.webp");
    }

    #[test]
    fn a_file_has_a_name_that_is_made_here_and_its_ending() {
        for (name, is) in [
            ("Report Q3.PDF", "phone_file.pdf"),
            ("archive.tar.gz", "phone_file.gz"),
            ("../../x", "phone_file"),
            ("a/../../b.p/df", "phone_file"),
            (".zshrc", "phone_file"),
            ("agnp.exe", "phone_file.exe"),
            ("Makefile", "phone_file"),
            ("x.", "phone_file"),
            ("x.a b", "phone_file"),
            ("x.$(reboot)", "phone_file"),
            ("x.\u{202e}gnp", "phone_file"),
            ("x.phần", "phone_file"),
            ("x.webarchives", "phone_file"),
            ("", "phone_file"),
        ] {
            assert_eq!(plain_name(name), is, "{name:?}");
        }
        assert_eq!(plain_name(&format!("{}.docx", "n".repeat(300))), "phone_file.docx");
    }

    #[test]
    fn a_file_is_kept_with_its_name_beside_it_and_never_runs() {
        let folder = Folder::new("file");
        let uploads = folder.uploads();
        let sent = |upload: &Upload| uploads.find(&uploads.store(upload, SystemTime::now()).unwrap()).unwrap();
        let script = sent(&Upload { is: UploadIs::File, ..upload("Clean up ✨.command", b"#!/bin/sh\n") });
        assert!(script.file && script.path.ends_with("phone_file.command") && fs::read(&script.path).unwrap() == b"#!/bin/sh\n");
        assert_eq!(fs::metadata(&script.path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(marks::name(&script.path).as_deref(), Some("Clean up ✨.command"));
        assert!(marks::is_quarantined(&script.path), "macOS asks before it opens it");
        let picture = sent(&upload("phone_file.png", b"picture"));
        assert!(!picture.file && picture.path.ends_with("phone-file.png") && !marks::is_quarantined(&picture.path), "as before");
    }

    #[test]
    fn old_ones_go_and_the_oldest_where_there_is_no_room() {
        let folder = Folder::new("old");
        let uploads = folder.uploads();
        let now = SystemTime::now();
        let [old, older, new] = ["a", "b", "c"].map(|name| {
            let word = uploads.store(&upload(name, b"x"), now).unwrap();
            uploads.find(&word).unwrap().path
        });
        age(&old, 8);
        age(&older, 5);
        // What is not ours stays, whatever its age.
        let other = folder.0.join("phone-uploads/notes");
        fs::create_dir(&other).unwrap();
        fs::write(other.join("file"), "x").unwrap();
        age(&other.join("file"), 90);
        let root = folder.0.join("phone-uploads");
        make_room(&root, now, 0);
        assert_eq!((old.exists(), older.exists(), new.exists(), other.exists()), (false, true, true, true));
        make_room(&root, now, MOST - 1);
        assert_eq!((older.exists(), new.exists()), (false, true), "only as many as it takes");
    }

    #[test]
    fn nothing_is_written_or_deleted_through_a_link() {
        let folder = Folder::new("link");
        let elsewhere = folder.0.join("elsewhere");
        let own = elsewhere.join("0".repeat(32));
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("x"), "x").unwrap();
        std::os::unix::fs::symlink(&elsewhere, folder.0.join("phone-uploads")).unwrap();
        assert!(folder.uploads().store(&upload("a", b"x"), SystemTime::now()).unwrap_err().contains("is no folder"));
        make_room(&folder.0.join("phone-uploads"), SystemTime::now(), MOST);
        assert!(own.join("x").exists() && fs::read_dir(&elsewhere).unwrap().count() == 1);
    }

    #[test]
    fn a_refusal_names_its_switch() {
        assert!(PICTURES_OFF.contains(SEND_PICTURES));
        // The apps that are installed look for these.
        assert!(PICTURES_OFF.contains("Let phones send pictures") && GONE.contains("send it again"));
    }
}
