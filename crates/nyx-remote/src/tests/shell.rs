//! A Mac with terminals: panes to which a test prints.

use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::mac::{Fake, Folder, Hand, LONG, Mac, times};
use super::pictures::PNG;
use crate::timing::Timing;
use crate::{
    CloseAnswer, Closing, Event, Host, Mime, Notice, Picture, Session, TermCursor, TermGone, TermHistory, TermInput, TermLine, TermPicture, TermRun, TermScreen, TermStatus, Workspace,
    feature,
};

/// The pane for which the made-up host panics.
pub(super) const BROKEN: u64 = 13;

/// All that was ever printed in a pane.
pub(super) struct Printed {
    pub cols: u32,
    pub rows: u32,
    pub lines: Vec<String>,
    /// The number of the first line that is still kept.
    pub oldest: u64,
}

impl Printed {
    pub(super) fn screen(&self) -> TermScreen {
        let top = self.lines.len().saturating_sub(self.rows as usize);
        TermScreen {
            cols: self.cols,
            rows: self.rows,
            top: top as u64,
            lines: self.lines[top..].iter().map(|text| line(text)).collect(),
            cursor: TermCursor { row: (self.lines.len() - top).saturating_sub(1) as u32, ..TermCursor::default() },
            history_size: (top as u64 - self.oldest) as u32,
            revision: 0,
            ..TermScreen::default()
        }
    }
}

pub(super) fn line(text: &str) -> TermLine {
    TermLine { runs: vec![TermRun { text: text.into(), ..TermRun::default() }], wrapped: false }
}

pub(super) struct Shell {
    usual: Arc<Fake>,
    pub panes: Mutex<BTreeMap<u64, Printed>>,
    /// How often a screen was asked for.
    pub looked: AtomicUsize,
    /// What closing a pane without force says.
    pub runs: Mutex<Option<CloseAnswer>>,
    /// Locked by a test that wants the host to hang.
    pub hold: Mutex<()>,
    /// The pictures in every pane, each in the box of a line.
    pub pictures: Mutex<Vec<(u64, TermPicture)>>,
    /// The file of each of them.
    pub picture: Mutex<Vec<u8>>,
}

impl Shell {
    pub(super) fn looked(&self) -> usize {
        self.looked.load(Ordering::SeqCst)
    }

    /// The pictures, counted from line `first` on.
    fn from(&self, first: u64) -> Vec<TermPicture> {
        let pictures = self.pictures.lock().unwrap();
        pictures.iter().map(|(line, one)| TermPicture { row: (*line as i64 - first as i64) as i32, ..one.clone() }).collect()
    }
}

impl Host for Shell {
    fn workspace(&self) -> Result<Workspace, String> {
        self.usual.workspace()
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        self.usual.new_tab(window)
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        self.usual.answer(pane, text)
    }

    fn features(&self) -> &'static [&'static str] {
        &[feature::TERM, feature::TERM_PICTURES]
    }

    fn term_screen(&self, pane: u64) -> Result<TermScreen, TermGone> {
        self.looked.fetch_add(1, Ordering::SeqCst);
        let _hold = self.hold.lock();
        let screen = self.panes.lock().unwrap().get(&pane).map(Printed::screen).ok_or(TermGone::Closed)?;
        assert!(pane != BROKEN || screen.lines.is_empty(), "the test wants it");
        Ok(TermScreen { pictures: self.from(screen.top), ..screen })
    }

    fn term_picture(&self, pane: u64, picture: &str, max: u32) -> Result<Picture, String> {
        self.usual.act(format!("{picture} in {pane} at {max}"))?;
        Ok(Picture { mime: Mime::Png, data: self.picture.lock().unwrap().clone(), width: 3, height: 2 })
    }

    fn term_history(&self, pane: u64, before: u64, count: u32) -> Result<TermHistory, String> {
        let panes = self.panes.lock().unwrap();
        let printed = panes.get(&pane).ok_or("there is no such pane")?;
        let range = TermHistory::range(before, count, printed.oldest..printed.lines.len() as u64);
        let first = range.start;
        Ok(TermHistory { first, lines: range.map(|number| line(&printed.lines[number as usize])).collect(), pictures: self.from(first), ..TermHistory::default() })
    }

    fn term_input(&self, pane: u64, input: TermInput) -> Result<(), String> {
        let what = match input {
            TermInput::Paste(text) if text.len() > 100 => format!("Paste of {} bytes", text.len()),
            other => format!("{other:?}"),
        };
        self.usual.act(format!("{what} into {pane}"))
    }

    fn term_resize(&self, pane: u64, cols: u32, rows: u32) -> Result<(), String> {
        self.usual.act(format!("{pane} is {cols} by {rows}"))?;
        let mut panes = self.panes.lock().unwrap();
        let printed = panes.get_mut(&pane).ok_or("there is no such pane")?;
        (printed.cols, printed.rows) = (cols, rows);
        Ok(())
    }

    fn pane_split(&self, pane: u64, right: bool) -> Result<(), String> {
        self.usual.act(format!("split {pane} {}", if right { "right" } else { "below" }))
    }

    fn pane_close(&self, pane: u64, force: bool, listed: Option<&str>) -> Result<Closing<CloseAnswer>, String> {
        self.usual.act(format!("close {pane} {force}{}", listed.map(|listed| format!(" as {listed}")).unwrap_or_default()))?;
        let runs = self.runs.lock().unwrap().clone().filter(|_| !force || listed.is_some_and(|listed| listed != "now"));
        Ok(runs.map_or(CloseAnswer::Closed.into(), |answer| Closing { answer, listed: Some("now".into()) }))
    }

    fn notice(&self, what: Notice) {
        self.usual.notice(what);
    }
}

/// A [`Mac`] whose host is a [`Shell`] with some empty panes of 40 by 10.
pub(super) struct Studio {
    mac: Mac,
    pub shell: Arc<Shell>,
}

impl Deref for Studio {
    type Target = Mac;

    fn deref(&self) -> &Mac {
        &self.mac
    }
}

impl Studio {
    pub(super) fn new() -> Self {
        Self::with(times())
    }

    pub(super) fn with(timing: Timing) -> Self {
        let mut made = None;
        let clock = Arc::new(Hand::new());
        let timing = Timing { clock: clock.clone(), ..timing };
        let mac = Mac::hosted(Folder::new(), timing, clock, |usual| {
            let panes = (1..=20).map(|pane| (pane, Printed { cols: 40, rows: 10, lines: Vec::new(), oldest: 0 })).collect();
            let shell = Arc::new(Shell { usual, panes: Mutex::new(panes), looked: AtomicUsize::new(0), runs: Mutex::default(), hold: Mutex::default(), pictures: Mutex::default(), picture: Mutex::new(PNG.into()) });
            made = Some(shell.clone());
            shell
        });
        Self { mac, shell: made.unwrap() }
    }

    /// Print `text` as the next line of `pane`, and say so.
    pub(super) fn print(&self, pane: u64, text: &str) {
        self.shell.panes.lock().unwrap().get_mut(&pane).unwrap().lines.push(text.into());
        self.server.term_changed(pane);
    }

    /// What `pane` shows now.
    pub(super) fn screen(&self, pane: u64) -> TermScreen {
        let screen = self.shell.panes.lock().unwrap()[&pane].screen();
        TermScreen { pictures: self.shell.from(screen.top), ..screen }
    }

    /// Wait until `session` is shown what `pane` shows now. How many screens
    /// that took.
    pub(super) fn follow(&self, session: &Session, pane: u64) -> usize {
        let end = Instant::now() + LONG;
        for taken in 1.. {
            match session.next_event(end.saturating_duration_since(Instant::now())) {
                Some(Event::Term { pane: of, screen }) if of == pane && screen.looks_like(&self.screen(pane)) => return taken,
                Some(Event::Term { .. }) => {}
                other => panic!("no screen of {pane} but {other:?}"),
            }
        }
        unreachable!()
    }
}

/// The next status that `session` is told, and the screens before it.
pub(super) fn ending(session: &Session) -> (Vec<TermScreen>, u64, TermStatus) {
    let mut before = Vec::new();
    loop {
        match session.next_event(LONG) {
            Some(Event::Term { screen, .. }) => before.push(screen),
            Some(Event::TermStatus { pane, status }) => return (before, pane, status),
            other => panic!("no status but {other:?}"),
        }
    }
}

/// Longer than some times the `frame` of [`times`].
pub(super) const MOMENT: Duration = Duration::from_millis(60);
