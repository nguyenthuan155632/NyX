//! The paired devices, in memory and in their [`store`]. What is in memory
//! counts; the file is for the next start.

use std::io;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use super::store::{self, Record};
use crate::id::{DeviceId, Key};
use crate::limits;
use crate::sync::lock;

pub(crate) struct Devices {
    path: PathBuf,
    list: Mutex<Vec<Record>>,
    /// Held while the file is written, so that the last state is written last.
    /// Nobody who only reads the list waits for the disk.
    writing: Mutex<()>,
}

impl Devices {
    pub(crate) fn load(path: PathBuf) -> io::Result<Self> {
        let list = store::read(&path)?;
        Ok(Self { path, list: Mutex::new(list), writing: Mutex::new(()) })
    }

    pub(crate) fn list(&self) -> Vec<Record> {
        lock(&self.list).clone()
    }

    pub(crate) fn key(&self, device: &DeviceId) -> Option<Key> {
        lock(&self.list).iter().find(|record| record.id == *device).map(|record| record.key.clone())
    }

    pub(crate) fn name(&self, device: &DeviceId) -> Option<String> {
        lock(&self.list).iter().find(|record| record.id == *device).map(|record| record.name.clone())
    }

    /// Pair a device that calls itself `name`. It is paired only once the
    /// file has it.
    pub(crate) fn add(&self, name: &str, now: SystemTime) -> io::Result<Record> {
        let now = seconds(now);
        let record = Record { id: DeviceId::fresh(), name: limits::name(name, "Phone"), key: Key::fresh(), paired_at: now, last_seen: now, awaited: true };
        lock(&self.list).push(record.clone());
        match self.save() {
            Ok(()) => Ok(record),
            Err(error) => {
                self.remove(&record.id);
                Err(error)
            }
        }
    }

    /// Unpair a device in memory. Whether there was one; if so, it has to be
    /// [saved](Self::save).
    pub(crate) fn remove(&self, device: &DeviceId) -> bool {
        let mut list = lock(&self.list);
        let before = list.len();
        list.retain(|record| record.id != *device);
        list.len() < before
    }

    /// Unpair those that did not come with their key within `limit`. Whether
    /// there were any, and how long it is until the next one may have to go.
    pub(crate) fn drop_awaited(&self, now: SystemTime, limit: Duration) -> (bool, Option<Duration>) {
        let left = |record: &Record| {
            let ago = seconds(now).checked_sub(record.paired_at).map(Duration::from_secs);
            // One that is still to come is of a clock that was set back.
            record.awaited.then(|| limit.saturating_sub(ago.unwrap_or_default()))
        };
        let mut list = lock(&self.list);
        let before = list.len();
        list.retain(|record| left(record).is_none_or(|left| !left.is_zero()));
        let (dropped, next) = (list.len() < before, list.iter().filter_map(left).min());
        drop(list);
        if dropped {
            let _ = self.save();
        }
        (dropped, next)
    }

    /// The device connected or went. That the file does not have it is no
    /// reason to turn a phone away, so an error is dropped.
    pub(crate) fn seen(&self, device: &DeviceId, now: SystemTime) {
        {
            let mut list = lock(&self.list);
            let Some(record) = list.iter_mut().find(|record| record.id == *device) else { return };
            record.last_seen = seconds(now);
            record.awaited = false;
        }
        let _ = self.save();
    }

    /// Write the list as it is now to the file.
    pub(crate) fn save(&self) -> io::Result<()> {
        let _writing = lock(&self.writing);
        store::write(&self.path, self.list())
    }
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |time| time.as_secs())
}
