//! A file cut into its lines, once, for all that a check looks up in it: many
//! findings can be of one file, and a file can be long.

/// See the module.
pub(crate) struct Lines {
    text: String,
    /// Where each line ends, before its new line.
    ends: Vec<usize>,
}

impl Lines {
    /// A new line at the end starts no line, and a file with nothing in it has
    /// none.
    pub fn new(text: String) -> Lines {
        let whole = text.strip_suffix('\n').unwrap_or(&text);
        let mut ends: Vec<usize> = whole.match_indices('\n').map(|(at, _)| at).collect();
        if !text.is_empty() {
            ends.push(whole.len());
        }
        Lines { text, ends }
    }

    pub fn count(&self) -> usize {
        self.ends.len()
    }

    /// Line `i`, from 0.
    pub fn get(&self, i: usize) -> Option<&str> {
        let end = *self.ends.get(i)?;
        let start = i.checked_sub(1).map_or(0, |before| self.ends[before] + 1);
        self.text.get(start..end)
    }

    /// `count` lines from line `first`, from 0; `None` when it has fewer.
    pub fn run(&self, first: usize, count: usize) -> Option<Vec<&str>> {
        (first..first.checked_add(count)?).map(|i| self.get(i)).collect()
    }

    /// Lines `start` to `end`, from 1, as a location has them.
    pub fn range(&self, (start, end): (u32, u32)) -> Option<Vec<&str>> {
        self.run((start as usize).checked_sub(1)?, (end as usize + 1).checked_sub(start as usize)?)
    }

    /// The lines right before and right after lines `start` to `end`.
    pub fn beside(&self, (start, end): (u32, u32)) -> (Option<&str>, Option<&str>) {
        ((start as usize).checked_sub(2).and_then(|i| self.get(i)), self.get(end as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anchor::lines_of;

    #[test]
    fn a_file_has_the_lines_an_editor_counts() {
        for (text, lines) in [("", vec![]), ("\n", vec![""]), ("a", vec!["a"]), ("a\n", vec!["a"]), ("a\n\nb\r\n", vec!["a", "", "b\r"]), ("\n\n", vec!["", ""])] {
            let l = Lines::new(text.into());
            assert_eq!((l.count(), l.run(0, lines.len())), (lines.len(), Some(lines.clone())), "{text:?}");
            assert_eq!((l.get(lines.len()), l.run(0, lines.len() + 1)), (None, None), "{text:?}");
            for end in 1..=3 {
                assert_eq!(l.range((1, end)), lines_of(text, (1, end)), "{text:?} to {end}");
            }
        }
        let l = Lines::new("a\nb\nc\n".into());
        assert_eq!((l.beside((1, 1)), l.beside((2, 2)), l.beside((2, 3))), ((None, Some("b")), (Some("a"), Some("c")), (Some("a"), None)));
    }
}
