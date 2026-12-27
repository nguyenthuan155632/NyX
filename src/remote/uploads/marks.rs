//! What is written beside a file that a phone sent, in its extended attributes: that
//! it came from elsewhere, and what the phone called it. They go with the file.

use std::ffi::{CStr, CString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const QUARANTINE: &CStr = c"com.apple.quarantine";
const NAME: &CStr = c"dev.nyx.phone-name";
/// Most bytes of a name. A longer one is none of ours.
const MOST: usize = 1024;

/// Has macOS ask before anything opens or runs it, as with a download of a browser.
pub fn quarantine(path: &Path) -> io::Result<()> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    // What a browser writes too: its flags, when, by which app, and no id.
    set(path, QUARANTINE, format!("0083;{now:08x};NyX;").as_bytes())
}

pub fn set_name(path: &Path, name: &str) -> io::Result<()> {
    set(path, NAME, name.as_bytes())
}

/// What the phone called it.
pub fn name(path: &Path) -> Option<String> {
    String::from_utf8(get(path, NAME)?).ok().filter(|name| !name.is_empty())
}

#[cfg(test)]
pub fn is_quarantined(path: &Path) -> bool {
    get(path, QUARANTINE).is_some_and(|value| value.ends_with(b";NyX;"))
}

fn c(path: &Path) -> io::Result<CString> {
    Ok(CString::new(path.as_os_str().as_bytes())?)
}

fn set(path: &Path, mark: &CStr, value: &[u8]) -> io::Result<()> {
    let path = c(path)?;
    // SAFETY: both names end with a zero, and the value is as long as told.
    let done = unsafe { libc::setxattr(path.as_ptr(), mark.as_ptr(), value.as_ptr().cast(), value.len(), 0, libc::XATTR_NOFOLLOW) };
    if done == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

fn get(path: &Path, mark: &CStr) -> Option<Vec<u8>> {
    let path = c(path).ok()?;
    let mut value = vec![0u8; MOST];
    // SAFETY: both names end with a zero, and the buffer is as long as told.
    let len = unsafe { libc::getxattr(path.as_ptr(), mark.as_ptr(), value.as_mut_ptr().cast(), value.len(), 0, libc::XATTR_NOFOLLOW) };
    value.truncate(usize::try_from(len).ok()?);
    Some(value)
}
