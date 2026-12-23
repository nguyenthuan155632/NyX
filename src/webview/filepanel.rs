//! The system's panel to choose files for a page's file button, as a sheet
//! of the window. It answers the page itself (see `browser::files_answer`).
//! Everything here runs on the main thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send, msg_send_id};

use super::{browser, ns_text, nsstring};

/// `NSModalResponseOK` and `NSModalResponseCancel`.
const OK: isize = 1;
const CANCEL: isize = 0;

thread_local! {
    /// The panels that are open and the panes they are for, by the number of
    /// what asked for them.
    static PANELS: RefCell<HashMap<u64, (u64, Retained<AnyObject>)>> = RefCell::new(HashMap::new());
}

/// Opens the panel over the window of `content` for question `id` of the page
/// in pane `pane` (see `Event::FilesAsked`). `says`: a line over the files. False, and the
/// question still waits, when there is no window for it.
pub fn choose(content: &AnyObject, (pane, id): (u64, u64), says: &str, many: bool, folders: bool) -> bool {
    // SAFETY: on the main thread, as the caller promises: `content` is a live
    // NSView, and the rest are NSOpenPanel's documented messages. The panel
    // copies the block, which takes an NSModalResponse.
    unsafe {
        let window: Option<Retained<AnyObject>> = msg_send_id![content, window];
        let Some(window) = window else {
            return false;
        };
        let panel: Retained<AnyObject> = msg_send_id![class!(NSOpenPanel), openPanel];
        let _: () = msg_send![&panel, setCanChooseFiles: Bool::YES];
        let _: () = msg_send![&panel, setCanChooseDirectories: Bool::new(folders)];
        let _: () = msg_send![&panel, setAllowsMultipleSelection: Bool::new(many)];
        let _: () = msg_send![&panel, setMessage: &*nsstring(says)];
        let done = RcBlock::new(move |response: isize| {
            let panel = PANELS.with(|p| p.borrow_mut().remove(&id));
            let files = panel.filter(|_| response == OK).map(|(_, panel)| chosen(&panel));
            // Nobody waits any more when the page went meanwhile.
            browser::files_answer(id, files);
        });
        PANELS.with(|p| p.borrow_mut().insert(id, (pane, panel.clone())));
        let _: () = msg_send![&panel, beginSheetModalForWindow: &*window, completionHandler: &*done];
    }
    true
}

/// The files chosen in `panel`.
unsafe fn chosen(panel: &AnyObject) -> Vec<PathBuf> {
    // SAFETY: the caller passes an NSOpenPanel; its URLs are an NSArray of
    // file NSURLs, whose path is an NSString or nil.
    unsafe {
        let urls: Retained<AnyObject> = msg_send_id![panel, URLs];
        let count: usize = msg_send![&urls, count];
        let path = |i: usize| {
            let url: Retained<AnyObject> = msg_send_id![&urls, objectAtIndex: i];
            let path: Option<Retained<AnyObject>> = msg_send_id![&url, path];
            path.and_then(|p| ns_text(&p)).map(PathBuf::from)
        };
        (0..count).filter_map(path).collect()
    }
}

/// Closes the panel of question `id`, if it is open: its page is gone.
pub fn close(id: u64) {
    let panel = PANELS.with(|p| p.borrow_mut().remove(&id));
    let Some((_, panel)) = panel else {
        return;
    };
    // SAFETY: on the main thread; an open panel, and the window it is a
    // sheet of.
    unsafe {
        let parent: Option<Retained<AnyObject>> = msg_send_id![&panel, sheetParent];
        if let Some(parent) = parent {
            let _: () = msg_send![&parent, endSheet: &*panel, returnCode: CANCEL];
        }
    }
}

/// Closes the panels of pane `pane`, which goes.
pub fn close_for(pane: u64) {
    let open: Vec<u64> = PANELS.with(|p| p.borrow().iter().filter(|(_, (at, _))| *at == pane).map(|(&id, _)| id).collect());
    open.into_iter().for_each(close);
}
