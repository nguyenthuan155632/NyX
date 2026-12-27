//! Cutting texts to what is kept of them.

/// What ends a text that was cut.
pub(crate) const CUT: &str = "… (truncated)";

/// The start of `text`, at most `most` bytes of it, cut between characters.
pub(crate) fn head(text: &str, most: usize) -> &str {
    if text.len() <= most {
        return text;
    }
    let mut end = most;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The end of `text`, at most `most` bytes of it, cut between characters.
pub(crate) fn tail(text: &str, most: usize) -> &str {
    if text.len() <= most {
        return text;
    }
    let mut start = text.len() - most;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

/// `text`, or its first `most` bytes and the mark that it was cut.
pub(crate) fn capped(text: &str, most: usize) -> String {
    if text.len() <= most { text.to_string() } else { format!("{}{CUT}", head(text, most)) }
}

/// `text` on one line, of at most `most` characters, with `…` for the rest.
pub(crate) fn one_line(text: &str, most: usize) -> String {
    let line = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most {
        return line;
    }
    let mut out: String = line.chars().take(most.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// The last part of a path, as a person names a file.
pub(crate) fn file_name(path: &str) -> &str {
    let path = path.trim_end_matches(['/', '\\']);
    path.rsplit(['/', '\\']).next().filter(|name| !name.is_empty()).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_between_characters() {
        assert_eq!((head("héllo", 2), tail("héllo", 4), head("abc", 9), tail("abc", 9)), ("h", "llo", "abc", "abc"));
        assert_eq!((capped("abc", 3), capped("abcd", 3)), ("abc".to_string(), format!("abc{CUT}")));
    }

    #[test]
    fn a_line_keeps_whole_words_while_they_fit() {
        assert_eq!(one_line("  pnpm   test\n auth ", 40), "pnpm test auth");
        assert_eq!(one_line("pnpm test authentication", 14), "pnpm test aut…");
        assert_eq!(one_line("abcdefghij", 4), "abc…");
        assert_eq!(one_line("", 4), "");
        assert_eq!(one_line("Opus\u{1b}[31m 5.6\u{0}\u{7f}!", 40), "Opus [31m 5.6 !", "no terminal of a phone's either");
        assert!(one_line("ab cd ef gh", 6).chars().count() <= 6);
    }

    #[test]
    fn a_file_is_named_by_its_last_part() {
        assert_eq!((file_name("/a/b/timeout.ts"), file_name("x.rs"), file_name("/a/dir/"), file_name("")), ("timeout.ts", "x.rs", "dir", ""));
    }
}
