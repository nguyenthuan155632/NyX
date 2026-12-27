//! A note for the phones, which `nyx remote show` sends.

use std::io::Read;

use nyx_remote::{Note, limits::MAX_NOTE_PICTURE};

use super::*;
use crate::agents::KEPT;
use crate::instance::remote::Show;
use crate::remote::look::PRIVATE;

const NOT_READ: &str = "NyX could not read the picture";

impl App {
    /// Says what else is to be known: nothing when a phone is there to see it.
    pub(super) fn show_note(&mut self, show: Show) -> instance::Answer {
        let pane = show.pane_of(std::process::id()).filter(|pane| self.panes.contains_key(pane));
        if pane.is_some_and(|pane| self.agents.is_kept(pane)) {
            return Err(KEPT.into());
        }
        let page = pane.filter(|_| show.page).and_then(|pane| own_page(&self.panes, pane));
        if page.and_then(|page| self.web(page)).is_some_and(Web::private) {
            return Err(PRIVATE.into());
        }
        let running = self.remote.running.as_ref().ok_or_else(|| self.why_no_phones())?;
        let picture = show.file.as_deref().map(read).transpose()?;
        running.server.show(Note { title: show.title, text: show.text, pane, picture })?;
        let phones = running.server.devices();
        Ok(match phones.iter().any(|phone| phone.connected) {
            true => String::new(),
            false if phones.is_empty() => "no phone is paired: one that you pair now shows it, until NyX quits\n".into(),
            false => "no phone is connected: it is shown when one comes, until NyX quits\n".into(),
        })
    }
}

/// A file that the command wrote a moment ago, so it is in memory still.
fn read(file: &Path) -> Result<Vec<u8>, String> {
    // Never a pipe, which would keep the windows waiting.
    if !std::fs::metadata(file).is_ok_and(|file| file.is_file()) {
        return Err(NOT_READ.into());
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(file).map_err(|_| NOT_READ)?;
    file.take(MAX_NOTE_PICTURE as u64 + 1).read_to_end(&mut bytes).map_err(|_| NOT_READ)?;
    Ok(bytes)
}
