//! A WebSocket client on macOS's own `NSURLSession`.
//!
//! Nothing here blocks: macOS connects, sends and receives on threads of its
//! own, and what arrives is handed to a callback on one of those.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use block2::RcBlock;
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send, msg_send_id};

use crate::key::Key;
use crate::objc::{error_text, nsstring, text_of};
use crate::protocol::KEY_HEADER;

/// `NSURLSessionWebSocketCloseCodeNormalClosure`.
const NORMAL_CLOSURE: isize = 1000;

/// macOS gives up on a socket that receives nothing for this many seconds,
/// and a silent room is no reason to: whoever uses the socket watches the
/// time.
const NO_TIMEOUT: f64 = 24.0 * 3600.0;

#[derive(Debug, PartialEq)]
pub enum SocketEvent {
    /// A text frame.
    Text(String),
    /// The socket could not be opened, or is gone. Always the last event.
    Closed {
        why: String,
        /// The key was refused: HTTP 401 or 403 in place of a socket.
        key_refused: bool,
    },
}

/// An open or opening socket. Dropping it closes it.
pub struct Socket {
    session: Retained<AnyObject>,
    task: Retained<AnyObject>,
    shared: Arc<Shared>,
}

struct Shared {
    key: Key,
    /// Set once nothing more may be reported: we closed it, or `Closed` was.
    over: AtomicBool,
    on_event: Box<dyn Fn(SocketEvent) + Send + Sync>,
}

impl Socket {
    /// Starts connecting. `None` when `url` is not one.
    pub fn open(
        url: &str,
        key: &Key,
        on_event: impl Fn(SocketEvent) + Send + Sync + 'static,
    ) -> Option<Socket> {
        let shared = Arc::new(Shared {
            key: key.clone(),
            over: AtomicBool::new(false),
            on_event: Box::new(on_event),
        });
        // SAFETY: plain Foundation messages with the types it declares; these
        // classes may be used on any thread.
        autoreleasepool(|_| unsafe {
            let url: Option<Retained<AnyObject>> =
                msg_send_id![class!(NSURL), URLWithString: &*nsstring(url)];
            let request: Retained<AnyObject> =
                msg_send_id![class!(NSMutableURLRequest), requestWithURL: &*url?];
            let _: () = msg_send![
                &request,
                setValue: &*nsstring(key.expose()),
                forHTTPHeaderField: &*nsstring(KEY_HEADER)
            ];
            let _: () = msg_send![&request, setTimeoutInterval: NO_TIMEOUT];
            // Ephemeral: no cookies or caches on disk.
            let config: Retained<AnyObject> =
                msg_send_id![class!(NSURLSessionConfiguration), ephemeralSessionConfiguration];
            let session: Retained<AnyObject> =
                msg_send_id![class!(NSURLSession), sessionWithConfiguration: &*config];
            let task: Retained<AnyObject> =
                msg_send_id![&session, webSocketTaskWithRequest: &*request];
            let _: () = msg_send![&task, resume];
            receive(&task, &shared);
            Some(Socket { session, task, shared })
        })
    }

    /// Queues a text frame. A failure is not reported from here: the pending
    /// receive fails too, and that one comes after a last message in which
    /// the service may have said why.
    pub fn send(&self, text: &str) {
        let done = RcBlock::new(|_error: *mut AnyObject| {});
        // SAFETY: a new message object with a string, as declared; the task
        // copies the block, whose argument is an NSError or nil.
        autoreleasepool(|_| unsafe {
            let message: Allocated<AnyObject> =
                msg_send_id![class!(NSURLSessionWebSocketMessage), alloc];
            let message: Retained<AnyObject> =
                msg_send_id![message, initWithString: &*nsstring(text)];
            let _: () = msg_send![&self.task, sendMessage: &*message, completionHandler: &*done];
        });
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::Release);
        let no_reason: *const AnyObject = std::ptr::null();
        // SAFETY: plain messages; the reason may be nil. A session is kept by
        // macOS until it is invalidated.
        autoreleasepool(|_| unsafe {
            let _: () =
                msg_send![&self.task, cancelWithCloseCode: NORMAL_CLOSURE, reason: no_reason];
            let _: () = msg_send![&self.session, finishTasksAndInvalidate];
        });
    }
}

/// Waits for the next message; a receive is good for one only.
fn receive(task: &Retained<AnyObject>, shared: &Arc<Shared>) {
    let (task_again, shared) = (task.clone(), shared.clone());
    let got = RcBlock::new(move |message: *mut AnyObject, error: *mut AnyObject| {
        if shared.over.load(Ordering::Acquire) {
            return;
        }
        // SAFETY: macOS passes a message or an NSError, the other nil. The
        // string of a message is nil when it carries data instead.
        unsafe {
            if message.is_null() {
                if !shared.over.swap(true, Ordering::AcqRel) {
                    let status = refused_with(&task_again);
                    let why = match status {
                        Some(status) => {
                            format!("the service refused the connection: HTTP {status}")
                        }
                        None => why_closed(&task_again, error),
                    };
                    (shared.on_event)(SocketEvent::Closed {
                        why: shared.key.scrub(&why),
                        key_refused: matches!(status, Some(401 | 403)),
                    });
                }
                return;
            }
            let text: *mut AnyObject = msg_send![message, string];
            if !text.is_null() {
                (shared.on_event)(SocketEvent::Text(shared.key.scrub(&text_of(text))));
            }
        }
        receive(&task_again, &shared);
    });
    // SAFETY: the task copies the block. It is called once, on a thread of
    // the session; all it holds may be used and let go there: a task is safe
    // to use from any thread, and `Shared` is `Send + Sync`.
    unsafe {
        let _: () = msg_send![task, receiveMessageWithCompletionHandler: &*got];
    }
}

/// The HTTP status the service answered with, when it was not the one that
/// opens a socket.
///
/// # Safety
/// `task` must be an NSURLSessionWebSocketTask.
unsafe fn refused_with(task: &AnyObject) -> Option<isize> {
    // SAFETY: the response of a request over HTTP is an NSHTTPURLResponse.
    unsafe {
        let response: Option<Retained<AnyObject>> = msg_send_id![task, response];
        let status: isize = msg_send![&response?, statusCode];
        (status != 101).then_some(status)
    }
}

/// The code and reason the service closed with, or else the error of macOS.
///
/// # Safety
/// `task` must be an NSURLSessionWebSocketTask, `error` an NSError or nil.
unsafe fn why_closed(task: &AnyObject, error: *mut AnyObject) -> String {
    // SAFETY: the messages and types these classes declare.
    unsafe {
        let code: isize = msg_send![task, closeCode];
        if code != 0 {
            let data: Option<Retained<AnyObject>> = msg_send_id![task, closeReason];
            let reason = data.map(|data| {
                let string: Allocated<AnyObject> = msg_send_id![class!(NSString), alloc];
                // 4 is NSUTF8StringEncoding.
                let string: Option<Retained<AnyObject>> =
                    msg_send_id![string, initWithData: &*data, encoding: 4usize];
                string.map(|s| text_of(Retained::as_ptr(&s).cast_mut())).unwrap_or_default()
            });
            return match reason.filter(|r| !r.is_empty()) {
                Some(reason) => format!("the service closed the connection: {reason} ({code})"),
                None => format!("the service closed the connection ({code})"),
            };
        }
        error_text(error)
    }
}
