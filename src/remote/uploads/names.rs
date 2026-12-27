//! What a file that a phone sent is called on this Mac: by its own name, so that an
//! agent with several of them can tell which is which, but in a form that is one plain
//! word for a shell and for an agent.

/// What one is called of whose name nothing is left.
const NONE: &str = "phone_file";
/// Most characters of it, without the ending.
const STEM: usize = 60;
/// Most characters of the ending.
const END: usize = 10;

/// `text` with the plain letter of each Latin one: `Thư gửi` is `Thu gui`. What has none
/// stays as it is.
pub fn latin(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for c in crate::webview::decomposed(text).chars() {
        match c {
            // The accents of the letter before.
            '\u{300}'..='\u{36f}' => {}
            // These are letters of their own, and no accent comes off.
            'đ' | 'ð' | 'ɖ' => plain.push('d'),
            'Đ' | 'Ð' | 'Ɖ' => plain.push('D'),
            'ø' => plain.push('o'),
            'Ø' => plain.push('O'),
            'ł' => plain.push('l'),
            'Ł' => plain.push('L'),
            'ħ' => plain.push('h'),
            'Ħ' => plain.push('H'),
            'ŧ' => plain.push('t'),
            'Ŧ' => plain.push('T'),
            'ı' => plain.push('i'),
            'ß' => plain.push_str("ss"),
            'ẞ' => plain.push_str("SS"),
            'æ' => plain.push_str("ae"),
            'Æ' => plain.push_str("AE"),
            'œ' => plain.push_str("oe"),
            'Œ' => plain.push_str("OE"),
            'þ' => plain.push_str("th"),
            'Þ' => plain.push_str("Th"),
            other => plain.push(other),
        }
    }
    plain
}

/// `name` in ASCII letters, digits, `-`, `_` and `.` alone. It begins with neither a
/// dot nor a dash, and says nothing of a folder. The ending stays, in small letters,
/// as programs go by it; what is no plain ending does not become one. A Latin letter loses
/// its accents, see [`latin`].
pub fn plain(name: &str) -> String {
    let end = name.rsplit_once('.').filter(|(stem, end)| !stem.is_empty() && (1..=END).contains(&end.len()) && end.bytes().all(|b| b.is_ascii_alphanumeric()));
    let (stem, end) = match end {
        Some((stem, end)) => (stem.to_string(), format!(".{}", end.to_ascii_lowercase())),
        None => (name.trim_start_matches('.').replace('.', "_"), String::new()),
    };
    let mut plain = String::new();
    for c in latin(&stem).chars().map(|c| if is_plain(c) { c } else { '_' }) {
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
            // Also where the accents are characters of their own.
            ("Thư gửi.docx", "Thu_gui.docx"),
            ("Thu\u{31b} gu\u{31b}\u{309}i.docx", "Thu_gui.docx"),
            ("Đơn đặt hàng – Nguyễn Thị Hường.pdf", "Don_dat_hang_Nguyen_Thi_Huong.pdf"),
            ("Übergrößen Łódź Ærø.txt", "Ubergrossen_Lodz_AEro.txt"),
            ("請求書 café 12月.pdf", "_cafe_12.pdf"),
            ("a.ảnh", "a_anh"),
            ("\u{301}\u{302}", "phone_file"),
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
    fn every_vietnamese_letter_has_its_plain_one() {
        let all = "àáảãạ ăằắẳẵặ âầấẩẫậ đ èéẻẽẹ êềếểễệ ìíỉĩị òóỏõọ ôồốổỗộ ơờớởỡợ ùúủũụ ưừứửữự ỳýỷỹỵ";
        let plain = "aaaaa aaaaaa aaaaaa d eeeee eeeeee iiiii ooooo oooooo oooooo uuuuu uuuuuu yyyyy";
        assert_eq!(latin(all), plain);
        assert_eq!(latin(&all.to_uppercase()), plain.to_uppercase());
        assert_eq!(latin("請求書 ✨ x_1"), "請求書 ✨ x_1");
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
