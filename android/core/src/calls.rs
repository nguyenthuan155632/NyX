//! What Kotlin can ask for. Each takes and gives strings and whole numbers, and
//! none panics.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use nyx_remote::{Credentials, Event, Mime, Reply, Request, RequestError, Session, feature};
use serde_json::{Value, json};

use crate::answer::{Failure, answer};
use crate::sessions;
use crate::whole::Whole;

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
        // The app shows these. A Mac that does not have them sends none.
        let session = Session::connect_knowing(addr, &credentials, app_version, &[feature::AGENT_NOTES, feature::COUNCIL], millis(timeout_ms)).map_err(|e| Failure::of(&e))?;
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
        let request = known(serde_json::from_str(request).map_err(|e| Failure::unreadable("the request", e))?)?;
        let session = sessions::get(handle).ok_or_else(|| Failure::new("closed", CLOSED))?;
        result(session.request(request, millis(timeout_ms)))
    })
}

/// The same for a list of requests, which the Mac gets in this order and at
/// once: that takes one round trip for all of them.
///
/// `{"ok":true,"answers":[…]}`, with what [`request`] gives for each.
pub(crate) fn request_all(handle: i64, requests: &str, timeout_ms: i64) -> String {
    answer(|| {
        let requests: Vec<Request> = serde_json::from_str(requests).map_err(|e| Failure::unreadable("the requests", e))?;
        let session = sessions::get(handle).ok_or_else(|| Failure::new("closed", CLOSED))?;
        let until = Instant::now() + millis(timeout_ms);
        let sent: Vec<_> = requests.into_iter().map(|request| known(request).map(|request| session.send(request))).collect();
        let answers = sent.into_iter().map(|sent| {
            let left = until.saturating_duration_since(Instant::now());
            read(&answer(|| result(sent?.and_then(|pending| pending.wait(left)))))
        });
        Ok(json!({ "answers": answers.collect::<Vec<_>>() }))
    })
}

/// Send the file at `path`. As the `kind` `image` it is a picture, and `mime` says which, as in
/// `image/jpeg`; as a `file` it may be anything, `mime` may be empty, and it goes as it is. `name`
/// is only shown on the Mac. `timeout_ms` is for each step and not for all of it.
/// `goes_on` hears how many bytes the Mac has, from 0 on, and ends it with `false`.
///
/// `{"ok":true,"file":"…","width":1080,"height":2400}`, where `file` is what
/// `agent_reply` and `term_paste_file` take.
pub(crate) fn upload(handle: i64, path: &str, kind: &str, mime: &str, name: &str, timeout_ms: i64, goes_on: impl FnMut(usize) -> bool) -> String {
    answer(|| {
        let session = sessions::get(handle).ok_or_else(|| Failure::new("closed", CLOSED))?;
        let whole = Whole::open(path).map_err(|e| Failure::new("other", format!("the phone cannot read it any more: {e}")))?;
        let sent = match kind {
            "file" => session.upload_file_while(&whole, name, mime, millis(timeout_ms), goes_on),
            "image" => {
                let mime: Mime = serde_json::from_value(json!(mime)).map_err(|e| Failure::unreadable("the kind of the picture", e))?;
                session.upload_while(&whole, mime, Some(name).filter(|name| !name.is_empty()), millis(timeout_ms), goes_on)
            }
            _ => return Err(Failure::new("other", "this app does not know that kind of file")),
        };
        Ok(json!(sent.map_err(|e| Failure::of(&e))?))
    })
}

fn known(request: Request) -> Result<Request, Failure> {
    if request == Request::Unknown { Err(Failure::new("other", "this app does not know that request")) } else { Ok(request) }
}

fn result(reply: Result<Reply, RequestError>) -> Result<Value, Failure> {
    let result = reply.map_err(|e| Failure::of(&e))?.outcome().map_err(|why| Failure::new("refused", why))?;
    Ok(json!({ "result": result }))
}

/// What [`answer`] wrote.
fn read(answer: &str) -> Value {
    serde_json::from_str(answer).unwrap_or_default()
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
