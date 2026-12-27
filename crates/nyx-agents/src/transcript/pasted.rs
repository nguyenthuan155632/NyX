//! The marks that Claude Code puts around a text that was pasted into a prompt:
//! `<pasted_content id="1a2b">` and `</pasted_content id="1a2b">`, each on a line
//! of its own. They are for the agent, and no part of what the person wrote.

const OPEN: &str = "<pasted_content id=\"";

/// `text` without those marks. One without its other half is left as it is, and
/// so is what stands between two: it is as it was pasted.
pub(super) fn unmarked(text: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find(OPEN) {
        let Some((inside, after)) = halves(&rest[at + OPEN.len()..]) else {
            let past = at + OPEN.len();
            out.push_str(&rest[..past]);
            rest = &rest[past..];
            continue;
        };
        out.push_str(&rest[..at]);
        out.push_str(inside);
        rest = after;
    }
    out.push_str(rest);
    out
}

/// What is between the mark whose id `rest` begins with and its other half, and
/// what follows that.
fn halves(rest: &str) -> Option<(&str, &str)> {
    let (id, rest) = rest.split_once('"')?;
    if id.is_empty() || id.len() > 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let rest = &rest[rest.find('>')? + 1..];
    let close = format!("</pasted_content id=\"{id}\">");
    let (inside, after) = rest.split_once(&*close)?;
    let inside = inside.strip_prefix('\n').unwrap_or(inside);
    Some((inside.strip_suffix('\n').unwrap_or(inside), after))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_text_is_shown_without_its_marks() {
        assert_eq!(unmarked("Look:\n<pasted_content id=\"1a2b\">\nerror: x\n  at y\n</pasted_content id=\"1a2b\">\nWhy?"), "Look:\nerror: x\n  at y\nWhy?");
        let two = "<pasted_content id=\"00ff\">\na\n</pasted_content id=\"00ff\"> and <pasted_content id=\"00fe\" path=\"/tmp/b\">b</pasted_content id=\"00fe\">";
        assert_eq!(unmarked(two), "a and b");
    }

    #[test]
    fn what_only_looks_like_a_mark_stays() {
        for text in ["what is <pasted_content>?", "<pasted_content id=\"1a2b\">\nno end", "<pasted_content id=\"x y\">a</pasted_content id=\"x y\">", "<pasted_content id=\"", "é<pasted_content id=\"12\""] {
            assert_eq!(unmarked(text), text);
        }
        // A paste that has marks in it is as it was pasted.
        let inner = "<pasted_content id=\"aa\">\nx\n</pasted_content id=\"aa\">";
        assert_eq!(unmarked(&format!("<pasted_content id=\"bb\">\n{inner}\n</pasted_content id=\"bb\">")), inner);
    }
}
