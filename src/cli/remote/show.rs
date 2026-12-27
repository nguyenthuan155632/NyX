//! `nyx remote show`: a picture or a few words for the phones, such as what an
//! agent sees and the person is to see too.

use std::ffi::OsString;
use std::io::{ErrorKind, IsTerminal, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use nyx_remote::limits::{MAX_NOTE_PICTURE, MAX_SAID};

use crate::instance::remote::{Order, Show};

pub(super) const USAGE: &str = "usage: nyx remote show [--title TEXT] [--text TEXT] [--pane] [--page | FILE | -]";
const NOTHING: &str = "there is nothing to show: give a FILE, - for standard input, --page or --text";

/// Where the picture is from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum From {
    #[default]
    None,
    File(String),
    Input,
    /// The page beside this terminal, as it is now.
    Page,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Note {
    pub title: Option<String>,
    pub text: Option<String>,
    /// It has to say which pane it is from. It does so anyway in a pane of NyX.
    pub pane: bool,
    pub from: From,
}

/// The words after `show`.
pub(super) fn parse(words: &[&str]) -> Result<Note, String> {
    let mut note = Note::default();
    let mut words = words.iter();
    let mut only_files = false;
    while let Some(&word) = words.next() {
        let from = match word {
            "--" if !only_files => {
                only_files = true;
                continue;
            }
            "--title" | "--text" if !only_files => {
                let to = if word == "--title" { &mut note.title } else { &mut note.text };
                let value = words.next().filter(|value| !value.trim().is_empty()).ok_or_else(|| format!("{word} needs a text\n{USAGE}"))?;
                *to = Some(value.to_string());
                continue;
            }
            "--pane" if !only_files => {
                note.pane = true;
                continue;
            }
            "--page" if !only_files => From::Page,
            "-" if !only_files => From::Input,
            "" => return Err(USAGE.into()),
            option if option.starts_with('-') && !only_files => return Err(format!("unknown option {option}\n{USAGE}")),
            file => From::File(file.into()),
        };
        if note.from != From::None {
            return Err(format!("a note has one picture\n{USAGE}"));
        }
        note.from = from;
    }
    if note.from == From::None && note.text.is_none() {
        return Err(format!("{NOTHING}\n{USAGE}"));
    }
    Ok(note)
}

/// Sends `note`, and gives what is to be known besides, such as that no phone is
/// there. `shoot` saves the page beside the terminal in a file.
pub(super) fn send(
    note: &Note, env: impl Fn(&str) -> Option<OsString>, shoot: impl FnOnce(&Path) -> Result<(), String>, ask: impl FnOnce(&Order) -> Result<String, String>,
) -> Result<String, String> {
    let pane = env("NYX_PANE").and_then(|pane| pane.into_string().ok()).filter(|pane| !pane.is_empty());
    if pane.is_none() && (note.pane || note.from == From::Page) {
        return Err("run it in a NyX pane".into());
    }
    // Its own file, which the app reads at once: that one is there and whole.
    let kept = Kept::new();
    let (picture, name) = match &note.from {
        From::None => (None, None),
        From::File(file) => (Some(picture_in(Path::new(file))?), Path::new(file).file_name().map(|name| name.to_string_lossy().into_owned())),
        From::Input => {
            let input = std::io::stdin();
            if input.is_terminal() {
                return Err("- reads a picture from standard input, and none is given".into());
            }
            (Some(from_input(limited(input.lock(), "standard input")?)?), Some("Picture".into()))
        }
        From::Page => {
            shoot(&kept.0)?;
            (None, Some("Web page".into()))
        }
    };
    if let Some(picture) = &picture {
        kept.write(picture)?;
    }
    let (title, text) = titled(note.title.clone(), note.text.clone(), name);
    if text.as_ref().is_some_and(|text| text.len() > MAX_SAID) {
        return Err(format!("the text is too long: at most {} KiB", MAX_SAID / 1024));
    }
    let file = (note.from != From::None).then(|| kept.0.clone());
    ask(&Order::Show(Show { title, text, pane, file, page: note.from == From::Page }))
}

/// The title of a note that was given none: the name of its picture, or the first
/// line of its text.
fn titled(title: Option<String>, text: Option<String>, name: Option<String>) -> (String, Option<String>) {
    if let Some(title) = title.or(name) {
        return (title, text);
    }
    let text = text.unwrap_or_default();
    let (first, rest) = text.trim().split_once('\n').unwrap_or((text.trim(), ""));
    (first.trim_end().into(), Some(rest.trim()).filter(|rest| !rest.is_empty()).map(String::from))
}

fn picture_in(file: &Path) -> Result<Vec<u8>, String> {
    let shown = file.display();
    let opened = std::fs::File::open(file).map_err(|why| format!("{shown}: {why}"))?;
    limited(opened, &shown.to_string())
}

fn limited(from: impl Read, name: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    from.take(MAX_NOTE_PICTURE as u64 + 1).read_to_end(&mut bytes).map_err(|why| format!("{name}: {why}"))?;
    match bytes.len() {
        0 => Err(format!("{name} is empty")),
        n if n > MAX_NOTE_PICTURE => Err(format!("{name} is too large: at most {} MiB", MAX_NOTE_PICTURE / 1024 / 1024)),
        _ => Ok(bytes),
    }
}

/// A picture, or what `nyx web shot` says of the one it saved.
fn from_input(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    let line = std::str::from_utf8(&bytes).ok().and_then(|text| text.lines().next());
    match line.and_then(|line| line.strip_prefix("ok  ")).filter(|file| file.starts_with('/')) {
        Some(file) => picture_in(Path::new(without_number(file))),
        None => Ok(bytes),
    }
}

/// `/tmp/a.png` of `/tmp/a.png, picture 3`: a page numbers those that can be
/// clicked in.
fn without_number(file: &str) -> &str {
    match file.rsplit_once(", picture ") {
        Some((file, number)) if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) => file,
        _ => file,
    }
}

/// A file for the app that is gone with this.
struct Kept(PathBuf);

impl Kept {
    fn new() -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        Self(std::env::temp_dir().join(format!("nyx-note-{}-{now}.png", std::process::id())))
    }

    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&self.0);
        file.and_then(|mut file| file.write_all(bytes)).map_err(|why| format!("{}: {why}", self.0.display()))
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        match std::fs::remove_file(&self.0) {
            Err(why) if why.kind() != ErrorKind::NotFound => eprintln!("nyx remote: {}: {why}", self.0.display()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// What the app was asked, and what was in the file then.
    type Asked = Option<(Show, Option<Vec<u8>>)>;

    fn sent(note: &Note, pane: Option<&str>) -> (Result<String, String>, Asked) {
        let got = RefCell::new(None);
        let env = |name: &str| pane.filter(|_| name == "NYX_PANE").map(OsString::from);
        let shoot = |to: &Path| std::fs::write(to, b"a page").map_err(|why| why.to_string());
        let said = send(note, env, shoot, |order| {
            let Order::Show(show) = order else { panic!("{order:?}") };
            let bytes = show.file.as_ref().map(|file| std::fs::read(file).unwrap());
            *got.borrow_mut() = Some((show.clone(), bytes));
            Ok(String::new())
        });
        (said, got.into_inner())
    }

    #[test]
    fn a_note_is_a_picture_or_words() {
        let note = parse(&["--title", "The cart", "--text", "Two lines", "cart.png"]).unwrap();
        assert_eq!(note, Note { title: Some("The cart".into()), text: Some("Two lines".into()), pane: false, from: From::File("cart.png".into()) });
        assert_eq!(parse(&["--page", "--pane"]).unwrap(), Note { pane: true, from: From::Page, ..Note::default() });
        assert_eq!(parse(&["-"]).unwrap().from, From::Input);
        assert_eq!(parse(&["--", "-"]).unwrap().from, From::File("-".into()));
        for bad in [&[][..], &["--title", "x"], &["--title"], &["--text", " "], &["a.png", "b.png"], &["--page", "-"], &["--what", "a.png"], &[""]] {
            assert!(parse(bad).is_err_and(|why| why.contains("usage: nyx remote show")), "{bad:?}");
        }
    }

    #[test]
    fn the_app_gets_a_file_that_is_gone_afterwards() {
        let file = Kept::new();
        file.write(b"a picture").unwrap();
        let note = Note { from: From::File(file.0.display().to_string()), ..Note::default() };
        let (said, got) = sent(&note, Some("12:3"));
        let (show, bytes) = got.unwrap();
        assert_eq!((said, bytes.as_deref()), (Ok(String::new()), Some(&b"a picture"[..])));
        assert_eq!((show.title.as_str(), show.pane.as_deref(), show.page), (file.0.file_name().unwrap().to_str().unwrap(), Some("12:3"), false));
        assert!(!show.file.unwrap().exists() && file.0.exists());
        let page = Note { from: From::Page, title: Some("The cart".into()), ..Note::default() };
        let (show, bytes) = sent(&page, Some("12:3")).1.unwrap();
        assert!(show.page && show.title == "The cart" && bytes.as_deref() == Some(b"a page"));
        assert!(!show.file.unwrap().exists());
        assert_eq!(sent(&page, None).0, Err("run it in a NyX pane".into()));
        assert_eq!(sent(&Note { pane: true, text: Some("x".into()), ..Note::default() }, None).0, Err("run it in a NyX pane".into()));
        let missing = Note { from: From::File("/nowhere/a.png".into()), ..Note::default() };
        assert!(sent(&missing, None).0.is_err_and(|why| why.starts_with("/nowhere/a.png: ")));
    }

    #[test]
    fn words_alone_begin_with_their_title() {
        let of = |text: &str| titled(None, Some(text.into()), None);
        assert_eq!(of("All tests pass"), ("All tests pass".into(), None));
        assert_eq!(of("\nDone\n\nTwo files changed\n"), ("Done".into(), Some("Two files changed".into())));
        assert_eq!(titled(None, Some("x".into()), Some("a.png".into())), ("a.png".into(), Some("x".into())));
    }

    #[test]
    fn what_a_shot_of_the_page_says_leads_to_its_file() {
        let file = Kept::new();
        file.write(b"the page").unwrap();
        for number in ["", ", picture 12"] {
            let said = format!("ok  {}{number}\nnote  410x263 px\n", file.0.display());
            assert_eq!(from_input(said.into_bytes()), Ok(b"the page".to_vec()));
        }
        assert_eq!(without_number("/a, picture book.png"), "/a, picture book.png");
        assert_eq!(from_input(b"\x89PNG".to_vec()), Ok(b"\x89PNG".to_vec()));
        assert_eq!(limited(&b""[..], "standard input"), Err("standard input is empty".into()));
        assert!(limited(std::io::repeat(1), "big.png").is_err_and(|why| why.contains("20 MiB")));
    }
}
