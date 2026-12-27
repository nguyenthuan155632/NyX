//! The file with the paired devices.
//!
//! It holds the keys of the phones, so only the user can read it. It is
//! written whole beside itself and then put in place: whoever reads it finds
//! the old one or the new one, and never a part.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::Device;
use crate::id::{DeviceId, Key};

/// How the file is written. One of another version is not touched.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Contents {
    version: u32,
    devices: Vec<Record>,
}

/// A paired device, with its key. Times are in seconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Record {
    pub id: DeviceId,
    pub name: String,
    pub key: Key,
    pub paired_at: u64,
    pub last_seen: u64,
    /// It never came with its key, which may not have arrived. A file that does
    /// not say so is of before this was kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub awaited: bool,
}

impl Record {
    /// What the app may know of it, which is not the key.
    pub(crate) fn device(&self, connected: bool) -> Device {
        // The file may say anything.
        let time = |seconds| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds)).unwrap_or(SystemTime::UNIX_EPOCH);
        Device { id: self.id, name: self.name.clone(), paired_at: time(self.paired_at), last_seen: time(self.last_seen), awaited: self.awaited, connected }
    }
}

/// The devices in the file at `path`, none when there is no file.
pub(crate) fn read(path: &Path) -> io::Result<Vec<Record>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let bad = |why: String| io::Error::new(ErrorKind::InvalidData, format!("{} is not a list of paired devices: {why}", path.display()));
    let contents: Contents = serde_json::from_slice(&bytes).map_err(|error| bad(error.to_string()))?;
    if contents.version != VERSION {
        return Err(bad(format!("it has version {}", contents.version)));
    }
    Ok(contents.devices)
}

/// Put `devices` in the file at `path`, and make its folder if need be.
pub(crate) fn write(path: &Path, devices: Vec<Record>) -> io::Result<()> {
    let text = serde_json::to_vec_pretty(&Contents { version: VERSION, devices })?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let beside = beside(path);
    // One that a crash left behind may have other permissions.
    let _ = fs::remove_file(&beside);
    let written = private(&beside).and_then(|mut file| {
        file.write_all(&text)?;
        file.sync_all()
    });
    written.and_then(|()| fs::rename(&beside, path)).inspect_err(|_| {
        let _ = fs::remove_file(&beside);
    })
}

/// `path` with the number of this process, so that two do not write one file.
fn beside(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    path.with_file_name(name)
}

/// A new file that only the user can read, from the moment it is there.
fn private(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}
