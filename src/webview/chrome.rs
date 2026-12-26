//! Web pages drawn by Chrome, in a pane like any other: the second kind of
//! view beside `browser::Browser`. A Chrome of NyX's own runs without a window
//! (`engine`), with a page for each pane (`tab`); its picture is shown live
//! (`live`) in a view of NyX's (`view`), which sends back what the person does.
//! What happens is told with the same `browser::Event`s, so the rules
//! (`browsing::Page`) and the app know of no difference.
//!
//! What a page may do is decided in `tab`, by what Chrome is told to stop and
//! not by a script in the page.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};

use engine::{Engine, lock};
use tab::{Msg, Told};

use super::browser::{self, Answer, Dialog, Event};

mod context;
mod engine;
mod keys;
mod live;
mod tab;
mod view;

pub use context::Context;
pub use engine::without_elsewhere;
pub use view::{Chrome, on_main};

/// The Chrome all panes share, and its profile.
fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let data = dirs::data_dir().unwrap_or_else(std::env::temp_dir);
        Engine::new(data.join("Nyx/chrome"))
    })
}

/// Whether a page can be opened, or why not.
pub fn ready() -> Result<(), String> {
    engine().ready()
}

/// Whether a page can have cookies and logins of its own (see `Store::Apart`), or
/// why not.
pub fn can_be_apart() -> Result<(), String> {
    engine().keeps_apart()
}

/// Whether there is a profile to delete.
pub fn has_profile() -> bool {
    engine().has_profile()
}

/// Closes Chrome's pages and removes its profile. It takes a moment, so it is
/// done beside the app; `then` is called from there.
pub fn delete_profile(then: impl FnOnce(Result<(), String>) + Send + 'static) {
    let run = move || then(engine().delete_profile());
    if let Err(e) = std::thread::Builder::new().name("nyx-chrome-delete".into()).spawn(run) {
        eprintln!("nyx: the Chrome profile was not deleted: {e}");
    }
}

/// NyX quits, and Chrome with it.
pub fn quit() {
    engine().quit();
}

// What tabs tell, on its way to the main thread ------------------------------

static TOLD: Mutex<Vec<(u64, Told)>> = Mutex::new(Vec::new());

/// `told` of pane `pane`'s tab goes to the main thread, in order.
fn tell(pane: u64, told: Told) {
    let first = {
        let mut waiting = lock(&TOLD);
        waiting.push((pane, told));
        waiting.len() == 1
    };
    if first {
        view::on_main(arrived);
    }
}

fn arrived() {
    let told = std::mem::take(&mut *lock(&TOLD));
    for (pane, told) in told {
        match told {
            Told::Event(event) => {
                keep(pane, &event);
                browser::push(event);
            }
            told => view::shows(pane, told),
        }
    }
}

// Questions and downloads: who is to hear the answer -------------------------

#[derive(Clone)]
struct Owner {
    pane: u64,
    tx: Sender<Msg>,
    progress: tab::Progress,
    /// Whether the page is to be left.
    leaves: bool,
}

thread_local! {
    static OWNERS: RefCell<HashMap<u64, Owner>> = RefCell::new(HashMap::new());
    /// The panes whose page the person chose to stay on just now.
    static STAYED: RefCell<HashSet<u64>> = RefCell::new(HashSet::new());
}

/// Notes who asks, before the app hears of it.
fn keep(pane: u64, event: &Event) {
    let (id, leaves) = match event {
        Event::DialogAsked { id, kind, .. } => (*id, *kind == Dialog::Leave),
        Event::FilesAsked { id, .. } | Event::DownloadBegan { id, .. } => (*id, false),
        Event::Withdrawn { id, .. } | Event::DownloadDone { id, .. } | Event::DownloadFailed { id, .. } => {
            OWNERS.with(|o| o.borrow_mut().remove(id));
            return;
        }
        _ => return,
    };
    if let Some((tx, progress)) = view::tab_of(pane) {
        OWNERS.with(|o| o.borrow_mut().insert(id, Owner { pane, tx, progress, leaves }));
    }
}

/// The pane is gone, and nobody hears an answer any more.
fn forget(pane: u64) {
    OWNERS.with(|o| o.borrow_mut().retain(|_, owner| owner.pane != pane));
    STAYED.with(|s| s.borrow_mut().remove(&pane));
}

/// Sends what `msg` makes to who asked `id`; `last`: that ends the question.
/// `None` when it was not Chrome's.
fn answer(id: u64, last: bool, msg: Msg) -> Option<Owner> {
    let owner = OWNERS.with(|o| if last { o.borrow_mut().remove(&id) } else { o.borrow().get(&id).cloned() })?;
    let _ = owner.tx.send(msg);
    Some(owner)
}

pub(super) fn dialog_answer(id: u64, says: &Answer) -> bool {
    let Some(owner) = answer(id, true, Msg::DialogAnswer { id, answer: says.clone() }) else {
        return false;
    };
    if owner.leaves && *says == Answer::Cancel {
        view::stays(owner.pane);
        STAYED.with(|s| s.borrow_mut().insert(owner.pane));
    }
    true
}

/// Whether the person just chose to stay on the page of `pane`, once.
fn stayed(pane: u64) -> bool {
    STAYED.with(|s| s.borrow_mut().remove(&pane))
}

pub(super) fn files_answer(id: u64, files: Option<&[PathBuf]>) -> bool {
    answer(id, true, Msg::FilesAnswer { id, files: files.unwrap_or_default().to_vec() }).is_some()
}

pub(super) fn download_to(id: u64, path: &Path) -> bool {
    answer(id, false, Msg::DownloadTo { id, path: path.to_path_buf() }).is_some()
}

pub(super) fn download_cancel(id: u64) -> bool {
    answer(id, true, Msg::DownloadCancel { id }).is_some()
}

/// `None` when the download is not Chrome's (see `browser::download_progress`).
pub(super) fn download_progress(id: u64) -> Option<Option<(u64, Option<u64>)>> {
    let owner = OWNERS.with(|o| o.borrow().get(&id).cloned())?;
    let done = lock(&owner.progress).get(&id).copied();
    Some(done)
}
