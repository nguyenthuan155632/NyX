//! What a file that a phone sent is called on this Mac: by its own name, so that an
//! agent with several of them can tell which is which, but in a form that is one plain
//! word for a shell and for an agent.

/// What one is called of whose name nothing is left.
const NONE: &str = "phone_file";
/// Most characters of it, without the ending.
const STEM: usize = 60;
/// Most characters of the ending.
const END: usize = 10;

/// `name` in ASCII letters, digits, `-`, `_` and `.` alone. It begins with neither a
/// dot nor a dash, and says nothing of a folder. The ending stays, in small letters,
/// as programs go by it; what is no plain ending does not become one.
pub fn plain(name: &str) -> String {
    let end = name.rsplit_once('.').filter(|(stem, end)| !stem.is_empty() && (1..=END).contains(&end.len()) && end.bytes().all(|b| b.is_ascii_alphanumeric()));
    let (stem, end) = match end {
        Some((stem, end)) => (stem.to_string(), format!(".{}", end.to_ascii_lowercase())),
        None => (name.trim_start_matches('.').replace('.', "_"), String::new()),
    };
    let mut plain = String::new();
    for c in stem.chars().map(|c| if is_plain(c) { c } else { '_' }) {
        if c.is_ascii_alphanumeric() || !plain.ends_with(c) {
            plain.push(c);
        }
    }
    let plain: String = plain.trim_start_matches(['.', '-']).chars().take(STEM).collect();
    let plain = plain.trim_end_matches(['.', '-', '_']);
    let is_word = plain.contains(|c: char| c.is_ascii_alphanumeric());
    format!("{}{end}", if is_word { plain } else { NONE })
}

fn is_plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
}

/// Whether `plain` can have made this name.
pub fn is_ours(name: &str) -> bool {
    !name.is_empty() && name.len() <= STEM + 1 + END && !name.starts_with(['.', '-']) && name.chars().all(is_plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_its_own_name_as_one_plain_word() {
        for (name, is) in [
            ("Invoice 2026-12.PDF", "Invoice_2026-12.pdf"),
            ("contract_final (2).docx", "contract_final_2.docx"),
            ("archive.tar.gz", "archive.tar.gz"),
            ("Makefile", "Makefile"),
            ("a  &&  b.txt", "a_b.txt"),
            ("Thư gửi.docx", "Th_g_i.docx"),
            ("__init__.py", "_init.py"),
            // Nothing of a folder, of what is hidden, or of an option.
            ("../../x", "_x"),
            ("a/../../b.pdf", "a_._._b.pdf"),
            (".zshrc", "zshrc"),
            ("...", "phone_file"),
            ("-rf.txt", "rf.txt"),
            (".-.-x.txt", "x.txt"),
            // Nothing for a shell, a terminal or a mention.
            ("$(reboot);`id`.sh", "_reboot_id.sh"),
            ("a\"b'c\\d.txt", "a_b_c_d.txt"),
            ("a\n@/etc/passwd\x1b[201~.txt", "a_etc_passwd_201.txt"),
            ("x#L10-20.md", "x_L10-20.md"),
            // What is no plain ending is none.
            ("x.", "x"),
            ("x.a b", "x_a_b"),
            ("x.$(reboot)", "x_reboot"),
            ("x.\u{202e}gnp", "x_gnp"),
            ("x.webarchives", "x_webarchives"),
            // Nothing is left.
            ("", "phone_file"),
            ("請求書.pdf", "phone_file.pdf"),
            ("✨", "phone_file"),
            ("---.txt", "phone_file.txt"),
        ] {
            assert_eq!(plain(name), is, "{name:?}");
            assert!(is_ours(&plain(name)), "{name:?}");
        }
    }

    #[test]
    fn a_long_name_is_cut_and_keeps_its_ending() {
        assert_eq!(plain(&format!("{}.docx", "n".repeat(300))), format!("{}.docx", "n".repeat(STEM)));
        // The cut makes no other ending.
        assert_eq!(plain(&format!("{}.command.{}", "n".repeat(STEM - 8), "x".repeat(40))), format!("{}_command", "n".repeat(STEM - 8)));
        assert_eq!(plain(&format!("{} - x.txt", "n".repeat(STEM - 2))), format!("{}.txt", "n".repeat(STEM - 2)));
    }

    #[test]
    fn another_name_is_none_of_ours() {
        for name in ["", ".", "..", ".zshrc", "-x", "a b.pdf", "a/b.pdf", "é.pdf", &"n".repeat(STEM + END + 2)] {
            assert!(!is_ours(name), "{name:?}");
        }
    }
}
