//! NyX as the remote of a phone sees it: what is told of a pane, where the
//! phone finds this Mac, and what the panel shows. Without a window, so it can
//! be tested; `app::remote` gives it the panes and runs the server of
//! `nyx_remote`. `docs/remote.md` has the whole of it.

pub mod address;
pub mod asking;
pub mod changes;
pub mod choices;
pub mod codex;
pub mod facts;
pub mod first;
pub mod front;
pub mod host;
pub mod inlaid;
pub mod keys;
pub mod labels;
pub mod look;
pub mod losses;
pub mod models;
pub mod panel;
pub mod prompts;
pub mod qr;
pub mod repos;
pub mod reviews;
pub mod route;
pub mod saying;
pub mod screen;
pub mod sessions;
pub mod shape;
pub mod starting;
pub mod tailscale;
pub mod typed;
pub mod uploads;
pub mod usage;
pub mod workspaces;

use std::time::SystemTime;

pub use facts::AgentNote;
pub use front::Front;
pub use host::{Event, Link};
pub use panel::spaced;

/// The file with the paired phones, in the state directory.
pub const STORE: &str = "paired.json";
/// The port that has a route in Tailscale, beside it.
pub const ROUTE: &str = "remote-route";
/// Is there once macOS was asked to let NyX record the screen.
pub const ASKED: &str = "screen-asked";

/// What a pane keeps for the phones.
#[derive(Debug, Default)]
pub struct Kept {
    /// The person went to the pane since its last command ended: how that went
    /// is not told any more.
    pub looked: bool,
    /// What a person put in since a first prompt that waits there was seen to last (see
    /// `first`).
    pub typed: std::cell::RefCell<typed::Typed>,
    /// When a person last put something in.
    pub typed_at: std::cell::Cell<Option<std::time::Instant>>,
}

/// `time` in seconds since 1970, as phones are told it.
pub fn unix(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// The phone that `word` means: its id, the start of it, or its name.
pub fn meant<'a>(phones: &'a [nyx_remote::Device], word: &str) -> Result<&'a nyx_remote::Device, String> {
    let some = |is: &dyn Fn(&nyx_remote::Device) -> bool| phones.iter().filter(|phone| is(phone)).collect::<Vec<_>>();
    let id = word.to_ascii_lowercase();
    // The start of an id is no guess from four digits on.
    let mut found = if id.len() >= 4 { some(&|phone| phone.id.to_string().starts_with(&id)) } else { Vec::new() };
    if found.is_empty() {
        found = some(&|phone| phone.name.eq_ignore_ascii_case(word));
    }
    match found[..] {
        [phone] => Ok(phone),
        [] => Err(format!("no paired phone is called {word:?}")),
        _ => Err(format!("{word:?} could be {} phones: give the id of one, as nyx remote lists them", found.len())),
    }
}

/// The name of this Mac, as it is in the system's settings; else its host name.
pub fn mac_name() -> String {
    computer_name().or_else(host_name).unwrap_or_else(|| "Mac".into())
}

fn computer_name() -> Option<String> {
    use std::ffi::{c_char, c_void};
    #[link(name = "SystemConfiguration", kind = "framework")]
    unsafe extern "C" {
        fn SCDynamicStoreCopyComputerName(store: *const c_void, encoding: *mut u32) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringGetCString(text: *const c_void, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
        fn CFRelease(object: *const c_void);
    }
    const UTF8: u32 = 0x0800_0100;
    let mut buffer = [0u8; 512];
    // SAFETY: documented calls. The string is ours to release, and what is
    // written of it fits the buffer with the zero that ends it.
    let there = unsafe {
        let name = SCDynamicStoreCopyComputerName(std::ptr::null(), std::ptr::null_mut());
        if name.is_null() {
            return None;
        }
        let there = CFStringGetCString(name, buffer.as_mut_ptr().cast(), buffer.len() as isize, UTF8);
        CFRelease(name);
        there
    };
    text_in(&buffer).filter(|_| there != 0)
}

fn host_name() -> Option<String> {
    let mut buffer = [0u8; 256];
    // SAFETY: writes at most so many bytes to the buffer.
    let failed = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len() - 1) };
    text_in(&buffer).filter(|_| failed == 0).map(|name| name.trim_end_matches(".local").into())
}

/// The text up to the first zero of `buffer`; `None` when there is none.
fn text_in(buffer: &[u8]) -> Option<String> {
    let text = std::ffi::CStr::from_bytes_until_nul(buffer).ok()?.to_str().ok()?.trim();
    (!text.is_empty()).then(|| text.into())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use nyx_remote::{Device, DeviceId};

    pub fn phone(id: &str, name: &str) -> Device {
        let id = DeviceId::try_from(id.repeat(32 / id.len())).unwrap();
        let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000);
        Device { id, name: name.into(), paired_at: at, last_seen: at, awaited: false, connected: false }
    }

    #[test]
    fn a_phone_is_meant_by_its_id_or_by_a_name_that_only_it_has() {
        let phones = [phone("ab12", "Pixel 9"), phone("ab34", "Tablet"), phone("cd56", "Tablet")];
        let of = |word: &str| meant(&phones, word).map(|phone| phone.id);
        assert_eq!(of(&phones[1].id.to_string()), Ok(phones[1].id));
        assert_eq!(of("AB12"), Ok(phones[0].id));
        assert_eq!(of("pixel 9"), Ok(phones[0].id));
        assert!(of("Tablet").unwrap_err().contains("2 phones"));
        assert!(of("ab").unwrap_err().contains("no paired phone"), "too short to be sure");
        assert!(of("").is_err());
    }

    #[test]
    fn this_mac_has_a_name() {
        assert!(!mac_name().trim().is_empty());
        assert_eq!(text_in(b"Studio\0\0"), Some("Studio".into()));
        assert_eq!((text_in(b"\0"), text_in(b"no end")), (None, None));
    }
}
