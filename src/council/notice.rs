//! What is told to an agent by itself: a bell, and never what it is about. The words are
//! the fixed sentences of `nyx_council::Notice` and the ones below. Nothing that an agent,
//! a file or the person wrote is ever in them, as Codex gives the text of a hook to its
//! model with more weight than the words of the person.

use nyx_council::{Notice, RingWhy};

/// After a compaction, a resume or `/clear`: it may have forgotten what it is in.
pub const BRIEF: &str = "NyX Council: you have a seat here. Look in your council brief.";
/// A file tool wants to read what is not to be seen yet.
pub const SEALED: &str = "NyX Council: the work of the others stays closed until all have answered. Go on with your own.";

/// What a seat has not been told yet: one bell, however much came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct News {
    pub notice: Notice,
    /// For what it may be woken. None: it only has to be read, at some time.
    pub wake: Option<RingWhy>,
}

/// How much one of them matters more than another.
fn weight(notice: &Notice) -> u8 {
    let text = notice.to_string();
    match () {
        _ if *notice == Notice::paused() => 3,
        _ if text.contains("is not part of your task") => 2,
        _ if *notice == Notice::news() => 0,
        _ => 1,
    }
}

impl News {
    /// Puts what came now to what was not told yet.
    pub fn with(old: Option<News>, new: News) -> News {
        let Some(old) = old else { return new };
        let wake = new.wake.or(old.wake);
        let notice = if weight(&old.notice) > weight(&new.notice) { old.notice } else { new.notice };
        News { notice, wake }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn news(notice: Notice, wake: Option<RingWhy>) -> News {
        News { notice, wake }
    }

    #[test]
    fn what_came_together_is_told_once_by_what_matters_most() {
        let due = || Notice::due("d3").unwrap();
        let both = News::with(Some(news(due(), Some(RingWhy::Due))), news(Notice::news(), None));
        assert_eq!(both, news(due(), Some(RingWhy::Due)));
        assert_eq!(News::with(None, both.clone()), both);
        assert_eq!(News::with(Some(both.clone()), news(Notice::paused(), None)).notice, Notice::paused());
        assert_eq!(News::with(Some(news(Notice::strayed("a.rs").unwrap(), None)), both).notice, Notice::strayed("a.rs").unwrap());
    }

    #[test]
    fn none_of_them_is_taken_for_the_person() {
        for text in [BRIEF, SEALED] {
            assert!(!nyx_council::is_typed(text));
        }
    }
}
