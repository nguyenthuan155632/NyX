//! Sending a picture to the Mac, for an agent or for a terminal there.

use std::collections::VecDeque;
use std::time::Duration;

use super::error::RequestError;
use super::session::{Pending, Session};
use crate::limits::MAX_UPLOAD;
use crate::picture::Mime;
use crate::request::Request;
use crate::upload::{UploadBegun, UploadKind, Uploaded, sum};

/// How much goes in one request. Whatever else the app asks for waits for one or
/// a few of these at most.
const PART: usize = 256 * 1024;
/// How many are on their way at once, so that a slow answer holds up none.
const AHEAD: usize = 3;

const CANCELLED: &str = "the picture was not sent: it was cancelled";

/// `timeout` is how long each step may take, not all of them: a large picture on
/// a slow network takes as long as it does.
impl Session {
    /// Send the picture in the file `bytes`, which is a `mime`, to the Mac. What
    /// comes back has the word for it: see
    /// [`agent_reply_with`](Self::agent_reply_with) and
    /// [`term_paste_file`](Self::term_paste_file). `name` is only shown there.
    pub fn upload(&self, bytes: &[u8], mime: Mime, name: Option<&str>, timeout: Duration) -> Result<Uploaded, RequestError> {
        self.upload_while(bytes, mime, name, timeout, |_| true)
    }

    /// The same, telling `goes_on` how many bytes the Mac has, from 0 on. Once
    /// that says `false` the upload is cancelled, which is an error.
    pub fn upload_while(&self, bytes: &[u8], mime: Mime, name: Option<&str>, timeout: Duration, mut goes_on: impl FnMut(usize) -> bool) -> Result<Uploaded, RequestError> {
        if bytes.len() > MAX_UPLOAD {
            return Err(RequestError::NotSent(format!("the picture is too large to send: {} bytes, and {MAX_UPLOAD} at most", bytes.len())));
        }
        let begin = Request::UploadBegin { kind: UploadKind::Image, name: name.map(Into::into), mime, size: bytes.len() as u64, sha256: sum(bytes) };
        let UploadBegun { upload } = self.ask(begin, timeout)?;
        let sent = self.send_parts(&upload, bytes, timeout, &mut goes_on).and_then(|()| self.ask(Request::UploadEnd { upload: upload.clone() }, timeout));
        if sent.is_err() {
            // The Mac may still have what came. Nobody waits for the reply.
            let _ = self.send(Request::UploadCancel { upload });
        }
        sent
    }

    fn send_parts(&self, upload: &str, bytes: &[u8], timeout: Duration, goes_on: &mut impl FnMut(usize) -> bool) -> Result<(), RequestError> {
        let mut ahead: VecDeque<(usize, Pending<'_>)> = VecDeque::new();
        let mut parts = (0..).zip(bytes.chunks(PART)).peekable();
        let mut there = 0;
        loop {
            if !goes_on(there) {
                return Err(RequestError::NotSent(CANCELLED.into()));
            }
            while ahead.len() < AHEAD && let Some((seq, part)) = parts.next() {
                ahead.push_back((part.len(), self.send(Request::UploadChunk { upload: upload.into(), seq, data: part.into() })?));
            }
            let Some((len, pending)) = ahead.pop_front() else { return Ok(()) };
            pending.wait(timeout)?.outcome().map_err(RequestError::Refused)?;
            there += len;
        }
    }

    /// Paste the path of an uploaded `file` into the terminal of `pane`, as a
    /// shell takes it and without Return.
    pub fn term_paste_file(&self, pane: u64, file: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::TermPasteFile { pane, file: file.into() }, timeout)
    }
}
