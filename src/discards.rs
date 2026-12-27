//! Where NyX keeps what was discarded, by the Git panel or from a phone.

use std::path::PathBuf;

/// `~/Library/Caches/Nyx/discarded`; `None` on a Mac without a folder for caches.
#[cfg(not(test))]
pub fn folder() -> Option<PathBuf> {
    dirs::cache_dir().map(|caches| caches.join("Nyx/discarded"))
}

/// Not where the person has theirs.
#[cfg(test)]
pub fn folder() -> Option<PathBuf> {
    Some(std::env::temp_dir().join(format!("nyx-discarded-{}", std::process::id())))
}

/// The same, or why nothing can be discarded.
pub fn needed() -> Result<PathBuf, nyx_git::Error> {
    folder().ok_or_else(|| nyx_git::Error::Other("This Mac has no folder to keep what is discarded, so nothing is".into()))
}

/// Deletes what is older than it is kept for, on a thread of its own.
pub fn clean() {
    let work = || {
        if let Some(folder) = folder() {
            nyx_git::prune_kept(&folder);
        }
    };
    let _ = std::thread::Builder::new().name("nyx-discards".into()).spawn(work);
}
