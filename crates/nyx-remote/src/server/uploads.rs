//! What phones are uploading. A picture is in memory until all of it is here
//! and is what was said of it, and only then the host gets it. An upload that
//! breaks a rule is over, and so is one of which nothing more comes or whose
//! connection ends: whatever way it ends, its bytes are let go.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::connection::Visit;
use super::peers::PeerId;
use super::shared::Shared;
use super::terminal::{Outcome, value};
use crate::clip::check;
use crate::id::DeviceId;
use crate::limits::{self, MAX_ID, MAX_REPLY_FILES, MAX_UPLOAD, MAX_UPLOAD_CHUNK, MAX_UPLOADS, MAX_UPLOADS_IN_ALL};
use crate::measure;
use crate::picture::{Mime, Size};
use crate::sync::lock;
use crate::upload::{Sum, UploadBegun, UploadKind, Uploaded, read_sum};
use crate::wire::feature;

/// A picture that a phone uploaded: all of it, and what it was said to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upload {
    /// The name of the phone.
    pub from: String,
    /// What the phone calls the picture, on one line of at most 64 characters.
    /// **It is only to be shown**: it can have anything in it that a path has.
    pub name: Option<String>,
    /// What its first bytes say that it is.
    pub mime: Mime,
    pub size: Size,
    pub data: Vec<u8>,
}

/// What a phone says of an upload before it begins.
pub(crate) struct Plan {
    pub kind: UploadKind,
    pub name: Option<String>,
    pub mime: Mime,
    pub size: u64,
    pub sha256: String,
}

pub(crate) const NO_UPLOAD: &str = "this NyX takes no pictures from a phone";
const OVER: &str = "there is no such upload any more: send the picture again";

#[derive(Default)]
pub(crate) struct Uploads(Mutex<State>);

#[derive(Default)]
struct State {
    /// The number of the last one there was.
    last: u64,
    open: Vec<Open>,
}

/// One that is under way.
struct Open {
    peer: PeerId,
    device: DeviceId,
    id: String,
    from: String,
    name: Option<String>,
    mime: Mime,
    size: usize,
    sha256: [u8; 32],
    sum: Sum,
    data: Vec<u8>,
    next: u32,
    heard: Instant,
}

impl Open {
    fn take(&mut self, seq: u32, data: &[u8]) -> Result<(), String> {
        if seq != self.next {
            return Err(format!("part {seq} of the picture came where part {} was to come", self.next));
        }
        if data.is_empty() || data.len() > MAX_UPLOAD_CHUNK {
            return Err(format!("a part of a picture has from 1 to {MAX_UPLOAD_CHUNK} bytes, not {}", data.len()));
        }
        if data.len() > self.size - self.data.len() {
            return Err(format!("more of the picture came than the {} bytes it was said to have", self.size));
        }
        // Only what is here takes room, not what was said to come.
        self.data.extend_from_slice(data);
        self.sum.add(data);
        self.next += 1;
        self.heard = Instant::now();
        Ok(())
    }

    fn whole(self) -> Result<Upload, String> {
        if self.data.len() != self.size {
            return Err(format!("only {} of the {} bytes of the picture came", self.data.len(), self.size));
        }
        if !self.sum.is(&self.sha256) {
            return Err("the picture did not come as it was sent: its SHA-256 is another".into());
        }
        let (mime, size) = measure::read(&self.data).ok_or("this is no PNG, JPEG, WebP or GIF picture")?;
        if mime != self.mime {
            return Err("the picture is of another kind than was said".into());
        }
        Ok(Upload { from: self.from, name: self.name, mime, size, data: self.data })
    }
}

impl Uploads {
    /// Take one in for `peer`, which is `device`, if there is room.
    fn open(&self, peer: PeerId, device: DeviceId, with: impl FnOnce(String) -> Open) -> Result<String, String> {
        let mut state = lock(&self.0);
        if state.open.iter().filter(|open| open.peer == peer).count() >= MAX_UPLOADS {
            return Err(format!("only {MAX_UPLOADS} pictures can be sent at once"));
        }
        // A phone that lost its connection comes back before that is noticed: what
        // it began there does not keep it waiting.
        if state.open.len() >= MAX_UPLOADS_IN_ALL
            && let Some(old) = state.open.iter().position(|open| open.device == device && open.peer < peer)
        {
            state.open.remove(old);
        }
        if state.open.len() >= MAX_UPLOADS_IN_ALL {
            return Err("other phones are sending pictures: try again shortly".into());
        }
        state.last += 1;
        let id = format!("u{}", state.last);
        state.open.push(with(id.clone()));
        Ok(id)
    }

    /// The next bytes of one. After an error it is over.
    pub(crate) fn chunk(&self, peer: PeerId, id: &str, seq: u32, data: &[u8]) -> Outcome {
        let mut state = lock(&self.0);
        let at = state.at(peer, id).ok_or(OVER)?;
        let taken = state.open[at].take(seq, data);
        if taken.is_err() {
            state.open.remove(at);
        }
        taken.map(Value::from)
    }

    fn close(&self, peer: PeerId, id: &str) -> Option<Open> {
        let mut state = lock(&self.0);
        state.at(peer, id).map(|at| state.open.remove(at))
    }

    /// Right also when it is over already.
    pub(crate) fn cancel(&self, peer: PeerId, id: &str) -> Outcome {
        drop(self.close(peer, id));
        Ok(Value::Null)
    }

    /// The connection `peer` ended.
    pub(crate) fn leave(&self, peer: PeerId) {
        lock(&self.0).open.retain(|open| open.peer != peer);
    }

    /// Forget those of which nothing came for `idle`. How long it is until the
    /// next one may have to be.
    pub(crate) fn tidy(&self, now: Instant, idle: Duration) -> Option<Duration> {
        let mut state = lock(&self.0);
        state.open.retain(|open| open.heard + idle > now);
        state.open.iter().map(|open| (open.heard + idle).saturating_duration_since(now)).min()
    }

    /// How many there are, and how many bytes they have.
    #[cfg(test)]
    pub(crate) fn held(&self) -> (usize, usize) {
        let state = lock(&self.0);
        (state.open.len(), state.open.iter().map(|open| open.data.len()).sum())
    }
}

impl State {
    /// Where the one is that `peer` calls `id`. That of another connection is
    /// none of its own.
    fn at(&self, peer: PeerId, id: &str) -> Option<usize> {
        self.open.iter().position(|open| open.peer == peer && open.id == id)
    }
}

fn supported(shared: &Shared) -> Result<(), String> {
    if shared.host.features().contains(&feature::UPLOAD) { Ok(()) } else { Err(NO_UPLOAD.into()) }
}

/// Everything that can be refused is, before anything of it comes.
pub(crate) fn begin(visit: &Visit, device: &DeviceId, plan: Plan) -> Outcome {
    let shared = &visit.shared;
    supported(shared)?;
    let Plan { kind: UploadKind::Image, name, mime, size, sha256 } = plan;
    let size = usize::try_from(size).ok().filter(|size| (1..=MAX_UPLOAD).contains(size)).ok_or_else(|| format!("a picture has from 1 to {MAX_UPLOAD} bytes, not {size}"))?;
    let sha256 = read_sum(&sha256).ok_or("the SHA-256 of a picture is 64 hexadecimal digits")?;
    shared.host.upload_begins()?;
    let from = shared.devices.name(device).unwrap_or_else(|| "A phone".into());
    let name = name.map(|name| limits::name(&name, "")).filter(|name| !name.is_empty());
    let new = |id| Open { peer: visit.id, device: *device, id, from, name, mime, size, sha256, sum: Sum::default(), data: Vec::new(), next: 0, heard: Instant::now() };
    let upload = shared.uploads.open(visit.id, *device, new)?;
    // The keeper sees to it when nothing more comes.
    shared.desk.poke();
    value(UploadBegun { upload })
}

/// Over it is in any case. The host gets it with no lock held.
pub(crate) fn end(visit: &Visit, id: &str) -> Outcome {
    let upload = visit.shared.uploads.close(visit.id, id).ok_or(OVER)?.whole()?;
    let Size { width, height } = upload.size;
    let file = visit.shared.host.upload_store(upload)?;
    value(Uploaded { file, width: Some(width), height: Some(height) })
}

/// Whether the words for files in a request can be such. Only the host knows
/// what they stand for.
pub(crate) fn known(shared: &Shared, files: &[String]) -> Result<(), String> {
    supported(shared)?;
    if files.len() > MAX_REPLY_FILES {
        return Err(format!("only {MAX_REPLY_FILES} pictures can go with one text, not {}", files.len()));
    }
    files.iter().try_for_each(|file| check("word for a file", file, MAX_ID))
}

pub(crate) fn paste(shared: &Shared, pane: u64, file: &String) -> Outcome {
    known(shared, std::slice::from_ref(file))?;
    shared.host.term_paste_file(pane, file).map(Value::from)
}
