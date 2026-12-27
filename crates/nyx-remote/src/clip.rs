//! What is too long is cut before it is sent, and what is too long from a
//! phone is refused before anything is done with it.

use std::io::{self, Write};

use serde::Serialize;

/// What is put where something was cut.
const CUT: &str = "…";

/// Leave at most `most` bytes of `text`. Whether some had to go: then it ends
/// with `…`.
pub(crate) fn text(text: &mut String, most: usize) -> bool {
    if text.len() <= most {
        return false;
    }
    text.truncate(text.floor_char_boundary(most.saturating_sub(CUT.len())));
    text.push_str(CUT);
    true
}

/// The same for one that may not be there.
pub(crate) fn maybe(note: &mut Option<String>, most: usize) -> bool {
    note.as_mut().is_some_and(|note| text(note, most))
}

/// Leave the last lines of `output`, at most `most` bytes, after a line with
/// `…` when some had to go.
pub(crate) fn end(output: &mut String, most: usize) {
    if output.len() <= most {
        return;
    }
    let start = output.ceil_char_boundary(output.len() - most.saturating_sub(CUT.len() + 1));
    // From the start of a line, unless there is only one.
    let start = output[start..].find('\n').map(|end| start + end + 1).filter(|start| *start < output.len()).unwrap_or(start);
    output.replace_range(..start, &format!("{CUT}\n"));
}

/// How many bytes `value` is written as.
pub(crate) fn size(value: &impl Serialize) -> usize {
    struct Count(usize);
    impl Write for Count {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, value).expect("a message is only strings, numbers and lists");
    count.0
}

/// How many of `items`, taken in their order, are at most `most` and at most
/// `bytes` bytes with a comma after each.
pub(crate) fn fitting<'a, T: Serialize + 'a>(items: impl Iterator<Item = &'a T>, most: usize, bytes: usize) -> usize {
    let mut left = bytes;
    items
        .take(most)
        .take_while(|item| {
            let size = size(item) + 1;
            let fits = size <= left;
            left = left.saturating_sub(size);
            fits
        })
        .count()
}

/// Leave the first of `list`, as many as may be sent. Whether some had to go.
pub(crate) fn first<T: Serialize>(list: &mut Vec<T>, most: usize, bytes: usize) -> bool {
    let fit = fitting(list.iter(), most, bytes);
    let cut = fit < list.len();
    list.truncate(fit);
    cut
}

/// Leave the last of `list`, as many as may be sent. Whether some had to go.
pub(crate) fn last<T: Serialize>(list: &mut Vec<T>, most: usize, bytes: usize) -> bool {
    let fit = fitting(list.iter().rev(), most, bytes);
    let cut = list.len() - fit;
    list.drain(..cut);
    cut > 0
}

/// Whether what a phone sent as `what` is short enough, and else the words in
/// which it is refused.
pub(crate) fn check(what: &str, text: &str, most: usize) -> Result<(), String> {
    if text.len() <= most { Ok(()) } else { Err(format!("the {what} is too long: {} bytes, and {most} at most", text.len())) }
}
