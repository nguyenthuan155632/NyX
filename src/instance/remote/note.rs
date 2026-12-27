//! What `nyx remote show` sends: the words of a note, and where its picture is.
//! That is in a file of the command's, as it can be larger than a request.

use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Show {
    pub title: String,
    pub text: Option<String>,
    /// The `NYX_PANE` of the sender.
    pub pane: Option<String>,
    pub file: Option<PathBuf>,
    /// The picture is of the page beside that pane.
    pub page: bool,
}

impl Show {
    pub(super) fn words(&self) -> Vec<String> {
        let mut words = vec!["show".to_string(), format!("title={}", self.title)];
        words.extend(self.text.iter().map(|text| format!("text={text}")));
        words.extend(self.pane.iter().map(|pane| format!("pane={pane}")));
        words.extend(self.file.iter().map(|file| format!("file={}", file.display())));
        words.extend(self.page.then(|| "page".into()));
        words
    }

    /// From the words after `show`.
    pub(super) fn parse(words: &[&str]) -> Option<Self> {
        let mut show = Self::default();
        for word in words {
            match word.split_once('=') {
                None if *word == "page" => show.page = true,
                Some(("title", title)) => show.title = title.into(),
                Some(("text", text)) => show.text = Some(text.into()),
                Some(("pane", pane)) => show.pane = Some(pane.into()),
                Some(("file", file)) => show.file = Some(PathBuf::from(file)).filter(|file| file.is_absolute()).map(Some)?,
                _ => return None,
            }
        }
        (!show.title.trim().is_empty() && show.pane.as_deref().is_none_or(|pane| super::super::parse_pane_ref(pane).is_some())).then_some(show)
    }

    /// The pane it is from, when it is one of the app with the process id `pid`.
    pub fn pane_of(&self, pid: u32) -> Option<u64> {
        let (of, pane) = super::super::parse_pane_ref(self.pane.as_deref()?)?;
        (of == pid).then_some(pane)
    }
}
