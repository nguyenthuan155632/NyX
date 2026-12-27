//! What Kotlin can ask for. Each takes and gives strings and whole numbers, and
//! none panics.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use nyx_remote::{Credentials, Event, Request, Session};
use serde_json::json;

use crate::answer::{Failure, answer};
use crate::sessions;

/// Pair this phone. `addrs` is a list of `host:port`, tried in order.
///
/// `{"ok":true,"device_id":"…","key":"…","mac_name":"…","addr":"…"}`, where
/// `key` is a secret.
pub(crate) fn pair(addrs: &str, code: &str, device_name: &str, timeout_ms: i64) -> String {
    answer(|| {
        let addrs: Vec<String> = serde_json::from_str(addrs).map_err(|e| Failure::unreadable("the list of addresses", e))?;
        let paired = nyx_remote::pair(&addrs, code, device_name, millis(timeout_ms)).map_err(|e| Failure::of(&e))?;
        Ok(json!(paired))
    })
}

/// Open a session. `credentials` is `{"device_id":"…","key":"…"}` as [`pair`]
/// gave them.
///
/// `{"ok":true,"handle":1,"mac":"…","nyx":"…","proto":1,"features":["term",…]}`. Whoever gets a
/// handle has to [`close`] it, also after the session ended.
pub(crate) fn connect(addr: &str, credentials: &str, app_version: &str, timeout_ms: i64) -> String {
    answer(|| {
        // What serde says of them could have a part of the key in it.
        let credentials: Credentials = serde_json::from_str(credentials).map_err(|_| Failure::new("other", "the stored pairing cannot be read"))?;
        let session = Session::connect(addr, &credentials, app_version, millis(timeout_ms)).map_err(|e| Failure::of(&e))?;
        let mut fields = json!(session.welcome());
        fields["handle"] = json!(sessions::keep(session));
        Ok(fields)
    })
}

/// Ask the Mac for something, as `{"t":"new_tab","window":1}`, and wait for the
/// reply.
///
/// `{"ok":true,"result":…}`. The Mac saying no is the error `refused`.
pub(crate) fn request(handle: i64, request: &str, timeout_ms: i64) -> String {
    answer(|| {
        let request = match serde_json::from_str(request) {
            Ok(Request::Unknown) => return Err(Failure::new("other", "this app does not know that request")),
            Ok(request) => request,
            Err(error) => return Err(Failure::unreadable("the request", error)),
        };
        let session = sessions::get(handle).ok_or_else(|| Failure::new("closed", CLOSED))?;
        let reply = session.request(request, millis(timeout_ms)).map_err(|e| Failure::of(&e))?;
        let result = reply.outcome().map_err(|why| Failure::new("refused", why))?;
        Ok(json!({ "result": result }))
    })
}

/// Wait for what the Mac sends on its own, as [`Event`] has it: `{"t":"workspace","workspace":{…}}`,
/// or `{"t":"closed","reason":"…"}` from the end of the session on. `None` when
/// nothing came in time.
pub(crate) fn next_event(handle: i64, timeout_ms: i64) -> Option<String> {
    let next = || match sessions::get(handle) {
        Some(session) => session.next_event(millis(timeout_ms)),
        None => Some(closed(CLOSED)),
    };
    let event = catch_unwind(AssertUnwindSafe(next)).unwrap_or_else(|_| Some(closed("something went wrong inside the app")));
    event.map(|event| json!(event).to_string())
}

/// End a session. Whoever waits in [`next_event`] or [`request`] hears of it. To
/// close one twice, or one that never was, does nothing.
pub(crate) fn close(handle: i64) {
    let _ = catch_unwind(|| {
        if let Some(session) = sessions::take(handle) {
            session.close();
        }
    });
}

/// What the QR code says:
/// `{"ok":true,"addrs":["host:port",…],"code":"…","mac_name":"…"}`.
pub(crate) fn parse_pairing_link(text: &str) -> String {
    answer(|| {
        let link = nyx_remote::parse_pairing_link(text).map_err(|why| Failure::new("other", why))?;
        Ok(json!({ "addrs": link.addrs(), "code": link.code, "mac_name": link.mac_name }))
    })
}

const CLOSED: &str = "this phone closed the connection";

fn closed(reason: &str) -> Event {
    Event::Closed { reason: reason.into() }
}

/// Less than nothing is nothing.
fn millis(ms: i64) -> Duration {
    Duration::from_millis(ms.try_into().unwrap_or(0))
}
