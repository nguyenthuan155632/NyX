//! Tab titles, and the field that renames a tab.

use std::path::Path;

use unicode_segmentation::UnicodeSegmentation;

use crate::ui::TabEdit;

/// What a tab says when nothing better is known.
pub const DEFAULT_TITLE: &str = "NyX";

/// Longest name a tab can be given, in characters as seen (grapheme
/// clusters).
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
    let name: String = name.trim().graphemes(true).take(MAX_NAME).collect();
    let name = name.trim_end();
    (!name.is_empty()).then(|| name.to_string())
}

/// The first line of `text` with something on it: what pasting into a
/// one-line field takes.
pub fn first_line(text: &str) -> &str {
    text.lines().find(|l| !l.trim().is_empty()).unwrap_or("")
}

/// Byte offset of the grapheme cluster boundary before `at` in `text`.
pub fn prev_boundary(text: &str, at: usize) -> Option<usize> {
    text.grapheme_indices(true).map(|(i, _)| i).take_while(|&i| i < at).last()
}

/// Byte offset of the grapheme cluster boundary after `at` in `text`.
pub fn next_boundary(text: &str, at: usize) -> Option<usize> {
    text.grapheme_indices(true).map(|(i, g)| i + g.len()).find(|&end| end > at)
}

/// `s` cut so that `text` with it inserted at `at` holds at most `max`
/// grapheme clusters.
pub fn fit(text: &str, at: usize, s: &str, max: usize) -> String {
    let count = |t: &str| t.graphemes(true).count();
    if count(text) + count(s) <= max {
        return s.to_string();
    }
    // What there is room for fits without trying; more can, when it joins
    // the characters around it.
    let room = max.saturating_sub(count(text));
    let mut fits = 0;
    for (n, (i, g)) in s.grapheme_indices(true).enumerate() {
        let end = i + g.len();
        if n < room {
            fits = end;
            continue;
        }
        let mut t = text.to_string();
        t.insert_str(at, &s[..end]);
        if count(&t) > max {
            break;
        }
        fits = end;
    }
    s[..fits].to_string()
}

/// A text field of one line: a tab being renamed, a web page's address.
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
    /// Most characters, as seen, that typing makes the text.
    max: usize,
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
            max: MAX_NAME,
        }
    }

    /// The same field, holding up to `max` characters instead of a name's
    /// `MAX_NAME`.
    pub fn holding(self, max: usize) -> Self {
        Self { max, ..self }
    }

    /// Type `s` at the caret, or in place of the selection. Line breaks and
    /// control characters are left out; the text stops at the field's most
    /// characters as seen (`MAX_NAME` for a name).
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
        let s = fit(&self.text, self.cursor, &s, self.max);
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
        self.settle();
    }

    /// What was typed or deleted can join the text on both sides of the
    /// caret into one character (a letter before a combining accent, a
    /// joiner, the two halves of a flag): the caret goes after all of it.
    fn settle(&mut self) {
        if self.cursor < self.text.len() && !self.text.grapheme_indices(true).any(|(i, _)| i == self.cursor) {
            self.cursor = next_boundary(&self.text, self.cursor).unwrap_or(self.text.len());
        }
    }

    pub fn backspace(&mut self) {
        if self.take_all() {
            return;
        }
        if let Some(prev) = self.prev() {
            self.text.replace_range(prev..self.cursor, "");
            self.cursor = prev;
            self.settle();
        }
    }

    pub fn delete(&mut self) {
        if self.take_all() {
            return;
        }
        if let Some(next) = self.next() {
            self.text.replace_range(self.cursor..next, "");
            self.settle();
        }
    }

    /// Delete from the start to the caret.
    pub fn delete_to_start(&mut self) {
        if self.take_all() {
            return;
        }
        self.text.replace_range(..self.cursor, "");
        self.cursor = 0;
        self.settle();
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

    /// The text that is selected, for copying: all of it or none.
    pub fn selection(&self) -> Option<&str> {
        (self.all && self.preedit.is_empty()).then_some(self.text.as_str())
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
        prev_boundary(&self.text, self.cursor)
    }

    fn next(&self) -> Option<usize> {
        next_boundary(&self.text, self.cursor)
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
    fn what_is_selected_is_all_of_it_or_nothing() {
        let mut r = Rename::new("a.test", true);
        assert_eq!(r.selection(), Some("a.test"));
        r.preedit = "x".into();
        assert_eq!(r.selection(), None);
        r.preedit.clear();
        r.end();
        assert_eq!(r.selection(), None);
        assert_eq!(Rename::new("", true).selection(), None);
    }

    #[test]
    fn a_field_stops_at_its_own_limit() {
        let mut name = Rename::new("", true);
        name.insert(&"x".repeat(500));
        assert_eq!(name.text.len(), MAX_NAME);
        let mut long = Rename::new("", true).holding(300);
        long.insert(&"x".repeat(200));
        assert_eq!(long.text.len(), 200);
        long.home();
        long.insert(&"ab".repeat(200));
        assert_eq!((long.text.len(), long.cursor), (300, 100), "what fits goes in at the caret");
        long.insert("y");
        assert_eq!(long.text.len(), 300);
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

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }
    }

    /// The field against a model: a list of characters as seen and a caret
    /// counted in them.
    #[test]
    fn rename_matches_a_model() {
        const BITS: &[&str] = &["a", "é", "e\u{301}", "日本", "👍🏽", "🇻🇳", "\n", "\t", "x\ny", " ", "\u{7f}", "\u{202E}"];
        let clusters = |s: &str| -> Vec<String> {
            let s: String = s.chars().filter(|c| !c.is_control()).collect();
            s.graphemes(true).map(String::from).collect()
        };
        fn take_all(text: &mut Vec<String>, caret: &mut usize, all: &mut bool) -> bool {
            let was = std::mem::take(all);
            if was {
                text.clear();
                *caret = 0;
            }
            was
        }
        for seed in 1..2000u64 {
            let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let start: String = (0..r.below(4)).map(|_| BITS[r.below(BITS.len())]).collect();
            let mut f = Rename::new(&start, r.below(2) == 0);
            let mut text: Vec<String> = start.graphemes(true).map(String::from).collect();
            let mut caret = text.len();
            let mut all = !text.is_empty();
            for _ in 0..60 {
                match r.below(10) {
                    0 | 1 => {
                        let s: String = (0..1 + r.below(3)).map(|_| BITS[r.below(BITS.len())]).collect();
                        f.insert(&s);
                        let s = clusters(&s);
                        if !s.is_empty() {
                            take_all(&mut text, &mut caret, &mut all);
                            let room = MAX_NAME.saturating_sub(text.len());
                            let s: Vec<String> = s.into_iter().take(room).collect();
                            let n = s.len();
                            text.splice(caret..caret, s);
                            caret += n;
                        }
                    }
                    2 => {
                        f.backspace();
                        if !take_all(&mut text, &mut caret, &mut all) && caret > 0 {
                            caret -= 1;
                            text.remove(caret);
                        }
                    }
                    3 => {
                        f.delete();
                        if !take_all(&mut text, &mut caret, &mut all) && caret < text.len() {
                            text.remove(caret);
                        }
                    }
                    4 => {
                        f.left();
                        caret = if std::mem::take(&mut all) { 0 } else { caret.saturating_sub(1) };
                    }
                    5 => {
                        f.right();
                        caret = if std::mem::take(&mut all) { text.len() } else { (caret + 1).min(text.len()) };
                    }
                    6 => {
                        f.home();
                        all = false;
                        caret = 0;
                    }
                    7 => {
                        f.end();
                        all = false;
                        caret = text.len();
                    }
                    8 => {
                        f.select_all();
                        all = !text.is_empty();
                        caret = text.len();
                    }
                    _ => {
                        f.delete_to_start();
                        if !take_all(&mut text, &mut caret, &mut all) {
                            text.drain(..caret);
                        }
                        caret = 0;
                    }
                }
                assert_eq!(f.text, text.concat(), "seed {seed}");
                assert_eq!(f.text[..f.cursor], text[..caret].concat(), "seed {seed}");
                assert_eq!(f.all, all, "seed {seed}");
                let v = f.view();
                assert!(v.text.is_char_boundary(v.caret));
                if let Some(n) = f.name() {
                    assert!(n.graphemes(true).count() <= MAX_NAME && !n.contains(char::is_control) && n.trim() == n, "seed {seed}: {n:?}");
                    assert_eq!(clean_name(&n).as_deref(), Some(n.as_str()), "seed {seed}");
                }
            }
        }
    }

    /// ← from the end of a flag goes before the whole flag.
    #[test]
    fn caret_steps_over_whole_flags() {
        let mut r = Rename::new("ok🇻🇳", true);
        r.end();
        r.left();
        assert_eq!(&r.text[..r.cursor], "ok");
        r.right();
        assert_eq!(r.cursor, r.text.len());
    }

    /// ⌫ deletes an emoji with its skin tone, a letter with its accent.
    #[test]
    fn backspace_deletes_whole_clusters() {
        let mut r = Rename::new("ok👍🏽e\u{301}", true);
        r.end();
        r.backspace();
        assert_eq!(r.text, "ok👍🏽");
        r.backspace();
        assert_eq!(r.text, "ok");
        r.home();
        r.insert("🇻🇳");
        r.home();
        r.delete();
        assert_eq!(r.text, "ok");
    }

    /// The cap counts characters as seen and never cuts one.
    #[test]
    fn the_cap_keeps_whole_clusters() {
        let mut r = Rename::new("", true);
        r.insert(&"👍🏽".repeat(100));
        assert_eq!(r.text, "👍🏽".repeat(MAX_NAME));
        assert_eq!(clean_name(&"🇻🇳".repeat(100)), Some("🇻🇳".repeat(MAX_NAME)));
    }

    /// Cleaning a cleaned name keeps it: the cut never leaves a space at
    /// the end.
    #[test]
    fn clean_name_is_idempotent() {
        let long = format!("{} tail", "a".repeat(MAX_NAME - 1));
        let once = clean_name(&long).unwrap();
        assert_eq!(once, "a".repeat(MAX_NAME - 1));
        assert_eq!(clean_name(&once).as_deref(), Some(once.as_str()));
    }

    #[test]
    fn title_edge_cases() {
        let home = PathBuf::from("/Users/me");
        assert_eq!(dir_name(Path::new("/Users/me/"), Some(&home)), "~");
        assert_eq!(dir_name(Path::new("/a/b/"), Some(&home)), "b");
        // A name given as only spaces is no name.
        assert_eq!(clean_name("  \u{3000} "), None);
    }

    #[test]
    fn pasting_takes_the_first_line_with_text() {
        assert_eq!(first_line("api\nrest"), "api");
        assert_eq!(first_line("\n\n  \r\nweb server\nmore"), "web server");
        assert_eq!(first_line("\n \n"), "");
        assert_eq!(first_line(""), "");
        let mut r = Rename::new("", true);
        r.insert(first_line("\nname\n"));
        assert_eq!(r.text, "name");
    }

    /// The caret is always between two characters as seen. Typing a letter
    /// before a combining accent, a joiner between two emoji or half a
    /// flag before a flag joins what is typed with what follows into one
    /// character; the caret goes after it, not inside it.
    #[test]
    fn caret_stays_on_cluster_boundaries_when_typing_joins_clusters() {
        let boundaries = |t: &str| -> Vec<usize> {
            let mut b: Vec<usize> = t.grapheme_indices(true).map(|(i, _)| i).collect();
            b.push(t.len());
            b
        };
        for (start, typed, text) in [
            ("\u{301}", "e", "e\u{301}"),
            ("\u{1F468}\u{1F469}", "\u{200D}", "\u{1F468}\u{200D}\u{1F469}"),
            ("\u{1F1FB}\u{1F1F3}", "\u{1F1EF}", "\u{1F1EF}\u{1F1FB}\u{1F1F3}"),
        ] {
            let mut r = Rename::new(start, true);
            r.home();
            if typed == "\u{200D}" {
                r.right();
            }
            r.insert(typed);
            assert_eq!(r.text, text);
            assert!(boundaries(&r.text).contains(&r.cursor), "{start:?} + {typed:?}: caret at byte {} of {:?}", r.cursor, r.text);
        }
        // ⌦ after the joined letter deletes what follows it, not the accent.
        let mut r = Rename::new("\u{301}x", true);
        r.home();
        r.insert("e");
        r.delete();
        assert_eq!(r.text, "e\u{301}");
    }

    /// Random typing, moving and deleting with the pieces that join with
    /// their neighbours (a lone accent, a joiner, a lone regional
    /// indicator, a variation selector, a skin tone): the caret stays on a
    /// boundary and the name within the cap.
    #[test]
    fn rename_with_joining_pieces_keeps_caret_on_boundaries() {
        const BITS: &[&str] = &["a", "e", "\u{301}", "\u{200D}", "\u{1F468}", "\u{1F1FB}", "\u{FE0F}", "\u{1F3FD}", " ", "\n"];
        let mut bad = None;
        'seeds: for seed in 1..3000u64 {
            let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let mut f = Rename::new("", true);
            for _ in 0..40 {
                match r.below(6) {
                    0..=2 => {
                        let s: String = (0..1 + r.below(2)).map(|_| BITS[r.below(BITS.len())]).collect();
                        f.insert(&s);
                    }
                    3 => f.left(),
                    4 => f.right(),
                    _ => f.backspace(),
                }
                let ok = f.text.grapheme_indices(true).any(|(i, _)| i == f.cursor) || f.cursor == f.text.len();
                assert!(f.text.graphemes(true).count() <= MAX_NAME);
                if !ok {
                    bad = Some((seed, f.text.clone(), f.cursor));
                    break 'seeds;
                }
            }
        }
        assert_eq!(bad, None, "caret inside a cluster");
    }
}
