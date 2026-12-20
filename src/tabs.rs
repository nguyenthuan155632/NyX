//! Tab titles, and the field that renames a tab.

use std::path::Path;

use crate::ui::TabEdit;

/// What a tab says when nothing better is known.
pub const DEFAULT_TITLE: &str = "NyX";

/// Longest name a tab can be given, in characters.
pub const MAX_NAME: usize = 64;

/// What a tab's title is made from: its own name and what is known about
/// its focused pane.
#[derive(Default)]
pub struct TitleParts<'a> {
    /// The name the tab was given.
    pub name: Option<&'a str>,
    /// An editor runs in the pane: NyX's own (it announces itself with
    /// mode 5522) or the one the finder opened a file in.
    pub editing: bool,
    /// The file the finder opened in the pane, for an editor that sets no
    /// title.
    pub file: Option<&'a str>,
    /// The title a program set (OSC 0/2).
    pub program: Option<&'a str>,
    /// That title was set by a job the shell runs (not the shell at its
    /// prompt), and that job still runs.
    pub job_title: bool,
    /// The shell's directory.
    pub cwd: Option<&'a Path>,
    pub home: Option<&'a Path>,
}

/// A tab's title, the first of: the name it was given; in an editor, the
/// title the editor set (`nyx edit` sets the file name) or else the file
/// opened; the title the foreground job set while it runs (vim, ssh); the
/// shell's directory; any title a program set; "NyX".
pub fn title(p: &TitleParts) -> String {
    if let Some(name) = p.name {
        return name.to_string();
    }
    let program = p.program.filter(|t| !t.is_empty());
    if p.editing
        && let Some(t) = program.or(p.file)
    {
        return t.to_string();
    }
    if p.job_title
        && let Some(t) = program
    {
        return t.to_string();
    }
    if let Some(cwd) = p.cwd {
        return dir_name(cwd, p.home);
    }
    program.unwrap_or(DEFAULT_TITLE).to_string()
}

/// A directory as a tab shows it: its last component, `~` for the home
/// directory and `/` for the root.
pub fn dir_name(dir: &Path, home: Option<&Path>) -> String {
    if home.is_some_and(|h| h == dir) {
        return "~".into();
    }
    match dir.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => dir.to_string_lossy().into_owned(),
    }
}

/// The home directory, looked up once.
pub fn home() -> Option<&'static Path> {
    static HOME: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    HOME.get_or_init(dirs::home_dir).as_deref()
}

/// A name as given: one line, no control characters, no space around it,
/// at most `MAX_NAME` characters. `None` when nothing is left.
pub fn clean_name(text: &str) -> Option<String> {
    let line = text.lines().next().unwrap_or("");
    let name: String = line.chars().filter(|c| !c.is_control()).collect();
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    (!name.is_empty()).then_some(name)
}

/// The text field in a tab being renamed.
#[derive(Clone, Debug, PartialEq)]
pub struct Rename {
    pub text: String,
    /// Byte offset of the caret in `text`.
    pub cursor: usize,
    /// All of the text is selected: typing replaces it.
    pub all: bool,
    /// What an input method is composing, shown at the caret.
    pub preedit: String,
    /// The title the field started with, and whether that was a name the
    /// tab had been given: committing an automatic title unchanged keeps
    /// it automatic.
    start: String,
    named: bool,
}

impl Rename {
    pub fn new(title: &str, named: bool) -> Self {
        Self {
            text: title.to_string(),
            cursor: title.len(),
            all: !title.is_empty(),
            preedit: String::new(),
            start: title.to_string(),
            named,
        }
    }

    /// Type `s` at the caret, or in place of the selection. Line breaks and
    /// control characters are left out; the text stops at `MAX_NAME`
    /// characters.
    pub fn insert(&mut self, s: &str) {
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        if s.is_empty() {
            return;
        }
        if self.all {
            self.text.clear();
            self.cursor = 0;
            self.all = false;
        }
        let room = MAX_NAME.saturating_sub(self.text.chars().count());
        let s: String = s.chars().take(room).collect();
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
    }

    pub fn backspace(&mut self) {
        if self.take_all() {
            return;
        }
        if let Some(prev) = self.prev() {
            self.text.replace_range(prev..self.cursor, "");
            self.cursor = prev;
        }
    }

    pub fn delete(&mut self) {
        if self.take_all() {
            return;
        }
        if let Some(next) = self.next() {
            self.text.replace_range(self.cursor..next, "");
        }
    }

    /// Delete from the start to the caret.
    pub fn delete_to_start(&mut self) {
        if self.take_all() {
            return;
        }
        self.text.replace_range(..self.cursor, "");
        self.cursor = 0;
    }

    pub fn left(&mut self) {
        if std::mem::take(&mut self.all) {
            self.cursor = 0;
        } else if let Some(prev) = self.prev() {
            self.cursor = prev;
        }
    }

    pub fn right(&mut self) {
        if std::mem::take(&mut self.all) {
            self.cursor = self.text.len();
        } else if let Some(next) = self.next() {
            self.cursor = next;
        }
    }

    pub fn home(&mut self) {
        self.all = false;
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.all = false;
        self.cursor = self.text.len();
    }

    pub fn select_all(&mut self) {
        self.all = !self.text.is_empty();
        self.cursor = self.text.len();
    }

    /// The tab's name once the field is committed: `None` for none (the
    /// automatic title), also when an automatic title was left as it was.
    pub fn name(&self) -> Option<String> {
        if !self.named && self.text == self.start {
            return None;
        }
        clean_name(&self.text)
    }

    /// What the tab strip draws.
    pub fn view(&self) -> TabEdit {
        let mut text = self.text.clone();
        text.insert_str(self.cursor, &self.preedit);
        let preedit = (!self.preedit.is_empty()).then(|| (self.cursor, self.cursor + self.preedit.len()));
        TabEdit {
            text,
            caret: self.cursor + self.preedit.len(),
            selected: self.all && self.preedit.is_empty(),
            preedit,
        }
    }

    /// With everything selected, delete it; true if it did.
    fn take_all(&mut self) -> bool {
        if !std::mem::take(&mut self.all) {
            return false;
        }
        self.text.clear();
        self.cursor = 0;
        true
    }

    fn prev(&self) -> Option<usize> {
        self.text[..self.cursor].char_indices().next_back().map(|(i, _)| i)
    }

    fn next(&self) -> Option<usize> {
        self.text[self.cursor..].chars().next().map(|c| self.cursor + c.len_utf8())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn title_order() {
        let cwd = PathBuf::from("/Users/me/src/nyx");
        let home = PathBuf::from("/Users/me");
        let all = TitleParts {
            name: Some("build"),
            editing: true,
            file: Some("main.rs"),
            program: Some("● main.rs"),
            job_title: true,
            cwd: Some(&cwd),
            home: Some(&home),
        };
        assert_eq!(title(&all), "build");
        let edit = TitleParts { name: None, ..all };
        assert_eq!(title(&edit), "● main.rs");
        // An editor that sets no title: the file NyX opened.
        let quiet = TitleParts { program: None, ..edit };
        assert_eq!(title(&quiet), "main.rs");
        // Not editing: a job's title while it runs, else the directory.
        let job = TitleParts { editing: false, file: None, program: Some("vim x"), ..quiet };
        assert_eq!(title(&job), "vim x");
        let prompt = TitleParts { job_title: false, ..job };
        assert_eq!(title(&prompt), "nyx");
        // No directory known: any program title, then NyX.
        let unknown = TitleParts { cwd: None, ..prompt };
        assert_eq!(title(&unknown), "vim x");
        assert_eq!(title(&TitleParts::default()), "NyX");
        // An empty program title counts as none.
        assert_eq!(title(&TitleParts { program: Some(""), job_title: true, ..TitleParts::default() }), "NyX");
    }

    #[test]
    fn directory_names() {
        let home = PathBuf::from("/Users/me");
        assert_eq!(dir_name(Path::new("/Users/me"), Some(&home)), "~");
        assert_eq!(dir_name(Path::new("/"), Some(&home)), "/");
        assert_eq!(dir_name(Path::new("/usr/local"), Some(&home)), "local");
        assert_eq!(dir_name(Path::new("/Users/me/src"), Some(&home)), "src");
        assert_eq!(dir_name(Path::new("/Users/me"), None), "me");
    }

    #[test]
    fn names_are_cleaned_and_capped() {
        assert_eq!(clean_name("  build \n second"), Some("build".into()));
        assert_eq!(clean_name("a\tb\x07c"), Some("abc".into()));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"x".repeat(100)).map(|n| n.chars().count()), Some(MAX_NAME));
    }

    #[test]
    fn typing_replaces_the_selected_title() {
        let mut r = Rename::new("nyx", false);
        assert!(r.view().selected);
        r.insert("api");
        assert_eq!((r.text.as_str(), r.cursor, r.all), ("api", 3, false));
        assert_eq!(r.name(), Some("api".into()));
    }

    #[test]
    fn editing_keys() {
        let mut r = Rename::new("héllo", true);
        r.left();
        assert_eq!((r.cursor, r.all), (0, false));
        r.right();
        r.right();
        assert_eq!(r.cursor, 3);
        r.backspace();
        assert_eq!((r.text.as_str(), r.cursor), ("hllo", 1));
        r.delete();
        assert_eq!(r.text, "hlo");
        r.end();
        r.insert("!");
        assert_eq!(r.text, "hlo!");
        r.home();
        r.insert("> ");
        assert_eq!((r.text.as_str(), r.cursor), ("> hlo!", 2));
        r.delete_to_start();
        assert_eq!((r.text.as_str(), r.cursor), ("hlo!", 0));
        r.select_all();
        r.right();
        assert_eq!((r.cursor, r.all), (4, false));
        r.select_all();
        r.backspace();
        assert_eq!(r.text, "");
        // Cleared: the tab goes back to its automatic title.
        assert_eq!(r.name(), None);
        // Pasted lines and control characters stay out; the length is capped.
        r.insert("a\nb\tc");
        assert_eq!(r.text, "abc");
        r.insert(&"x".repeat(100));
        assert_eq!(r.text.chars().count(), MAX_NAME);
    }

    #[test]
    fn unchanged_titles_stay_automatic() {
        let r = Rename::new("src", false);
        assert_eq!(r.name(), None);
        let r = Rename::new("api", true);
        assert_eq!(r.name(), Some("api".into()));
    }

    #[test]
    fn view_shows_the_composition_at_the_caret() {
        let mut r = Rename::new("ab", true);
        r.left();
        r.right();
        r.preedit = "日本".into();
        let v = r.view();
        assert_eq!(v.text, "a日本b");
        assert_eq!(v.caret, 1 + "日本".len());
        assert_eq!(v.preedit, Some((1, 1 + "日本".len())));
        assert!(!v.selected);
    }
}
