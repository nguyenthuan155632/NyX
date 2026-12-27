//! The name of a file as a phone gives it. It is only ever shown, but shown to a
//! person who goes by it: so it has to look like what it is.

/// Most characters of one.
const MOST: usize = 80;
/// Most characters of its ending that stay when it is cut.
const END: usize = 10;

/// `name` as it is shown: the last part of a path, on one line, with nothing in it
/// that turns the direction of the text or cannot be seen, and not too long. `None`
/// when nothing is left.
pub(crate) fn shown(name: &str) -> Option<String> {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control() && !is_hidden(*c)).collect();
    let clean = clean.split(' ').filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    // These are folders.
    if clean.chars().all(|c| c == '.') { None } else { Some(cut(clean)) }
}

/// It changes how what is around it looks, or takes no room. What joins the parts
/// of an emoji or of a word stays.
pub(crate) fn is_hidden(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// The ending stays: it says what the file is.
fn cut(name: String) -> String {
    let count = name.chars().count();
    if count <= MOST {
        return name;
    }
    let end = name.rsplit_once('.').map(|(_, end)| end).filter(|end| (1..=END).contains(&end.chars().count())).map(|end| format!(".{end}")).unwrap_or_default();
    let stem: String = name.chars().take(MOST - 1 - end.chars().count()).collect();
    format!("{}…{end}", stem.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_looks_like_what_it_is() {
        let is = |name: &str| shown(name).unwrap_or_default();
        assert_eq!((is("Report Q3.pdf"), is(" ảnh chụp 1.PNG ")), ("Report Q3.pdf".into(), "ảnh chụp 1.PNG".into()));
        assert_eq!((is("../../x"), is("/etc/passwd"), is(r"C:\Users\me\a.docx")), ("x".into(), "passwd".into(), "a.docx".into()));
        assert_eq!((is(".zshrc"), is("archive.tar.gz"), is("Makefile")), (".zshrc".into(), "archive.tar.gz".into(), "Makefile".into()));
        // Shown as it is written, this would read "aexe.png".
        assert_eq!(is("a\u{202e}gnp.exe"), "agnp.exe");
        assert_eq!(is("a\u{200b}\u{2066}b\u{feff}\0\x1b[31m\n\tc.txt"), "ab[31m c.txt");
        assert_eq!(is("👩\u{200d}💻.txt"), "👩\u{200d}💻.txt");
        for none in ["", "  ", ".", "..", "a/..", "x/", "\u{202e}", "\n\0", "\u{3164}", "\u{2800}\u{115f}"] {
            assert_eq!(shown(none), None, "{none:?}");
        }
    }

    #[test]
    fn a_long_name_keeps_its_ending() {
        let long = shown(&format!("{}.pdf", "n".repeat(300))).unwrap();
        assert_eq!((long.chars().count(), long.ends_with("n….pdf")), (MOST, true));
        assert_eq!(shown(&"é".repeat(300)).unwrap().chars().count(), MOST);
        let odd = shown(&format!("a.{}", "x".repeat(300))).unwrap();
        assert!(odd.chars().count() == MOST && odd.ends_with('…'));
        let fits = "n".repeat(MOST);
        assert_eq!(shown(&fits), Some(fits));
    }
}
