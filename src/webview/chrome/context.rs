//! A part of the shared Chrome that has cookies, logins and site data of its
//! own: what Chrome calls a browser context. It is in memory only, costs no
//! other Chrome, and sees nothing of the profile, nor that anything of it.

use std::sync::{Arc, Mutex, Weak};

use super::engine::{Engine, Running, lock};

/// Made with the first page that opens in it, and gone from Chrome with the
/// last who holds it. A Chrome that was started again has it empty.
#[derive(Default)]
pub struct Context(Mutex<Option<Made>>);

/// It is there, in this Chrome.
struct Made {
    id: String,
    running: Weak<Running>,
    engine: Engine,
}

impl Context {
    /// Chrome's name for it in `running`, where it is made if need be. Pages
    /// that open at once wait for one another here, and get the same.
    pub(super) fn id(&self, running: &Arc<Running>, engine: &Engine) -> Result<String, String> {
        let mut made = lock(&self.0);
        if let Some(made) = made.as_ref().filter(|m| m.running.upgrade().is_some_and(|r| Arc::ptr_eq(&r, running))) {
            return Ok(made.id.clone());
        }
        let id = engine.makes_context(running)?;
        *made = Some(Made { id: id.clone(), running: Arc::downgrade(running), engine: engine.clone() });
        Ok(id)
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        let (id, running, engine) = (std::mem::take(&mut self.id), std::mem::take(&mut self.running), self.engine.clone());
        // Perhaps on the main thread, which is not to wait for a Chrome that is
        // starting just now.
        let goes = move || {
            if let Some(running) = running.upgrade() {
                running.drops_context(&id);
            }
            engine.left();
        };
        let _ = std::thread::Builder::new().name("nyx-chrome-context".into()).spawn(goes);
    }
}
