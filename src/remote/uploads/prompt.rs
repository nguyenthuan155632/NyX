//! The files that a phone sent in the prompt of an agent: written into it, and found
//! in it again when a phone reads the conversation.
//!
//! Each is a mention on a line of its own, `@` and the path. Claude Code gives the
//! agent a text at once then, where it has to ask first to read a path by itself. The
//! line has to end: at the end of a mention Claude Code offers files to complete it,
//! and Return takes one of those instead of sending the prompt.

use std::fs;
use std::path::Path;

use nyx_remote::{AgentFile, UploadKind};

use super::{FILE, folder, is_own, marks};

/// What is typed for the agent: `files`, then `text`, which may be empty.
pub fn with_files<'a>(files: impl Iterator<Item = &'a Path>, text: &str) -> String {
    files.map(|path| mention(path) + "\n").collect::<String>() + text
}

fn mention(path: &Path) -> String {
    let path = path.display().to_string();
    // The name of a home folder can have a space in it.
    if path.contains(char::is_whitespace) { format!("@\"{path}\"") } else { format!("@{path}") }
}

/// A prompt as a phone shows it: without those lines, and with the files that they
/// were. Only what NyX wrote is taken for one.
pub fn read(text: &str) -> (String, Vec<AgentFile>) {
    match folder() {
        Some(folder) if text.contains(FILE) => read_in(&folder, text),
        _ => (text.into(), Vec::new()),
    }
}

fn read_in(folder: &Path, text: &str) -> (String, Vec<AgentFile>) {
    let mut files = Vec::new();
    let rest: Vec<&str> = text.split('\n').filter(|line| file(folder, line).map(|file| files.push(file)).is_none()).collect();
    if files.is_empty() { (text.into(), files) } else { (rest.join("\n").trim().into(), files) }
}

/// The file that `line` mentions, if it is one of ours. It may be deleted by now.
fn file(folder: &Path, line: &str) -> Option<AgentFile> {
    let path = line.trim().strip_prefix('@')?;
    let path = Path::new(path.strip_prefix('"').and_then(|path| path.strip_suffix('"')).unwrap_or(path));
    let (own, stored) = path.strip_prefix(folder).ok()?.to_str()?.split_once('/')?;
    let end = stored.strip_prefix(FILE)?;
    let plain = end.is_empty() || end.strip_prefix('.').is_some_and(|end| !end.is_empty() && end.bytes().all(|b| b.is_ascii_alphanumeric()));
    if !is_own(own) || !plain {
        return None;
    }
    let size = fs::symlink_metadata(path).ok().filter(fs::Metadata::is_file).map(|is| is.len());
    Some(AgentFile { name: marks::name(path).unwrap_or_else(|| format!("file{end}")), size, kind: UploadKind::File })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn files_are_mentions_before_the_text_and_each_line_ends() {
        let paths = [PathBuf::from("/c/a/phone_file.pdf"), PathBuf::from("/John Smith/phone_file")];
        let files = || paths.iter().map(PathBuf::as_path);
        assert_eq!(with_files(files(), "Sum it up"), "@/c/a/phone_file.pdf\n@\"/John Smith/phone_file\"\nSum it up");
        assert_eq!(with_files(files().take(1), ""), "@/c/a/phone_file.pdf\n", "Return sends it");
        assert_eq!(with_files([].into_iter(), "only this"), "only this");
    }

    #[test]
    fn a_prompt_is_shown_with_its_files_and_without_their_paths() {
        let folder = std::env::temp_dir().join(format!("nyx prompt {}", std::process::id()));
        let own = folder.join("0123456789abcdef0123456789abcdef");
        fs::create_dir_all(&own).unwrap();
        let (pdf, none) = (own.join("phone_file.pdf"), own.join("phone_file.docx"));
        fs::write(&pdf, "12345").unwrap();
        marks::set_name(&pdf, "Plan Q3.pdf").unwrap();
        let is = |name: &str, size| AgentFile { name: name.into(), size, kind: UploadKind::File };
        let typed = with_files([&*pdf, &*none].into_iter(), "Compare\n\nthese @two");
        assert_eq!(read_in(&folder, &format!("[Image #1]\n{typed}")), ("[Image #1]\nCompare\n\nthese @two".into(), vec![is("Plan Q3.pdf", Some(5)), is("file.docx", None)]));
        assert_eq!(read_in(&folder, &with_files([&*pdf].into_iter(), "")), (String::new(), vec![is("Plan Q3.pdf", Some(5))]));
        // What a person wrote stays: another folder, a way out of it, another file.
        let at = |rest: &str| format!("@{}/{rest}\nx ", folder.display());
        for other in [at("notes/phone_file.pdf"), at("0123456789abcdef0123456789abcdef/../../phone_file.pdf"), at("0123456789abcdef0123456789abcdef/login.png"), "@/etc/phone_file.pdf\nx".into(), format!("see {}", pdf.display())] {
            assert_eq!(read_in(&folder, &other), (other.clone(), vec![]));
        }
        fs::remove_dir_all(&folder).unwrap();
    }
}
