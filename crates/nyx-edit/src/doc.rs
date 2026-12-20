//! A file's text and how it is written back: line endings, byte order
//! mark, indentation and the atomic save; and whether the file has changed
//! on disk since.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use ropey::Rope;

use crate::mapped::Mapped;
use crate::text;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn name(self) -> &'static str {
        match self {
            LineEnding::Lf => "LF",
            LineEnding::Crlf => "CRLF",
        }
    }
}

/// What Tab inserts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indent {
    Tabs,
    Spaces(usize),
}

impl Indent {
    pub fn label(self) -> String {
        match self {
            Indent::Tabs => "Tabs".into(),
            Indent::Spaces(n) => format!("Spaces: {n}"),
        }
    }
}

pub struct Doc {
    pub rope: Rope,
    pub path: PathBuf,
    pub ending: LineEnding,
    pub bom: bool,
    pub indent: Indent,
    /// No file at `path` yet: the first save creates it.
    pub new_file: bool,
    /// Size of the file as read, for the highlighter's limit.
    pub bytes: usize,
    /// The file on disk as it was read or last saved.
    pub watch: Watch,
}

/// What tells one version of a file from another without reading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    dev: u64,
    ino: u64,
    size: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
}

impl Stamp {
    /// Whether a stat that finds this stamp again shows the file as it
    /// was: true when the change time counts in steps finer than a
    /// millisecond, as on APFS, so any write after the stamp was taken has
    /// a later one. With coarse steps (HFS+, FAT: a second or more) a write
    /// in the same step keeps size, times and inode, and only reading tells.
    fn fine(&self) -> bool {
        self.ctime.1 % 1_000_000 != 0
    }

    pub fn of(meta: &fs::Metadata) -> Stamp {
        Stamp {
            dev: meta.dev(),
            ino: meta.ino(),
            size: meta.size(),
            mtime: (meta.mtime(), meta.mtime_nsec()),
            ctime: (meta.ctime(), meta.ctime_nsec()),
        }
    }
}

/// How long a file must stay as it is before a look acts on it: a program
/// writing it may have truncated it and not yet written the rest.
pub const SETTLE: Duration = Duration::from_millis(300);

/// The file the buffer was read from or last saved as, to notice when
/// something else changes it.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    /// Off for a document not read from a file (until it is saved).
    on: bool,
    /// The file as read or saved (`None`: there was none), and a hash of
    /// its bytes.
    base: Option<Stamp>,
    hash: u64,
    /// What the last look found (`None`: no file), so a change is read
    /// once and not at every look.
    seen: Option<Option<Stamp>>,
    /// A change found too fresh to act on, and when it was first found.
    pending: Option<(Option<Stamp>, Instant)>,
}

impl Watch {
    fn at(stamp: Option<Stamp>, bytes: &[u8]) -> Watch {
        Watch { on: true, base: stamp, hash: hash(bytes), seen: Some(stamp), pending: None }
    }

    /// Whether the file, stamped `now`, has stayed as it is long enough to
    /// be read: modified at least `SETTLE` ago, or found the same by looks
    /// at least that far apart (a clock that disagrees with the file's).
    fn settled(&mut self, meta: Option<&fs::Metadata>, now: Option<Stamp>) -> bool {
        // A file that is gone waits too: a save that deletes and creates
        // it again is not reported as deleted.
        let old = match meta {
            None => false,
            Some(meta) => meta
                .modified()
                .ok()
                .and_then(|t| SystemTime::now().duration_since(t).ok())
                .is_some_and(|age| age >= SETTLE),
        };
        match self.pending {
            _ if old => true,
            Some((stamp, since)) if stamp == now => since.elapsed() >= SETTLE,
            _ => {
                self.pending = Some((now, Instant::now()));
                false
            }
        }
    }
}

/// The file on disk compared with the one the buffer is based on.
#[derive(Debug, PartialEq, Eq)]
pub enum Disk {
    /// The same bytes (also when only touched).
    Same,
    /// Other bytes, as read, and the file's stamp then.
    Changed(Vec<u8>, Stamp),
    /// Changed, and larger than `MAX_SIZE` (this many bytes): not read.
    TooBig(u64),
    /// No file there any more, or it cannot be read.
    Gone,
}

/// A hash of a file's bytes, to tell the file from another version of it:
/// XXH3, several times faster than SipHash over a large file.
fn hash(bytes: &[u8]) -> u64 {
    xxhash_rust::xxh3::xxh3_64(bytes)
}

/// Reads `path` and stats what was read, from the same open file. A file
/// larger than `MAX_SIZE` is not read: an error of kind `FileTooLarge`,
/// whose text is `OpenError::TooBig`'s.
fn read_stamped(path: &Path) -> io::Result<(Mapped, Stamp)> {
    let too_big = |size: u64| io::Error::new(io::ErrorKind::FileTooLarge, OpenError::TooBig(size).to_string());
    #[cfg(test)]
    tests::READS.with(|n| n.set(n.get() + 1));
    let mut file = fs::File::open(path)?;
    let size = file.metadata()?.len();
    if size > MAX_SIZE {
        return Err(too_big(size));
    }
    let mut bytes = Mapped::with_capacity(size as usize);
    // It may have grown since.
    bytes.read_from(&mut file, MAX_SIZE + 1)?;
    if bytes.len() as u64 > MAX_SIZE {
        return Err(too_big(bytes.len() as u64));
    }
    let meta = file.metadata()?;
    Ok((bytes, Stamp::of(&meta)))
}

/// Largest file the editor opens, in bytes.
pub const MAX_SIZE: u64 = 512 << 20;

/// How much of the start of a file is looked at for a NUL.
const SNIFF: u64 = 8192;

/// Reads `path` to open it, and stats what was read: refused without
/// reading it all when it is larger than `MAX_SIZE` or has a NUL early on.
fn read_to_open(path: &Path) -> Result<(Mapped, Stamp), OpenError> {
    let mut file = fs::File::open(path).map_err(OpenError::Io)?;
    let size = file.metadata().map_err(OpenError::Io)?.len();
    if size > MAX_SIZE {
        return Err(OpenError::TooBig(size));
    }
    let mut bytes = Mapped::with_capacity(size as usize);
    bytes.read_from(&mut file, SNIFF).map_err(OpenError::Io)?;
    if bytes.contains(&0) {
        return Err(OpenError::NotText);
    }
    // It may have grown since.
    let rest = MAX_SIZE + 1 - bytes.len() as u64;
    bytes.read_from(&mut file, rest).map_err(OpenError::Io)?;
    if bytes.len() as u64 > MAX_SIZE {
        return Err(OpenError::TooBig(bytes.len() as u64));
    }
    let meta = file.metadata().map_err(OpenError::Io)?;
    Ok((bytes, Stamp::of(&meta)))
}

/// Why a file cannot be opened.
#[derive(Debug)]
pub enum OpenError {
    NotText,
    /// Larger than `MAX_SIZE`: this many bytes, or more.
    TooBig(u64),
    Directory,
    /// A FIFO, socket or device.
    NotFile,
    Io(io::Error),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::NotText => f.write_str("not a text file (binary, or not UTF-8)"),
            OpenError::TooBig(size) => write!(
                f,
                "too large to open ({} MB; the editor opens files up to {} MB)",
                size.div_ceil(1 << 20),
                MAX_SIZE >> 20
            ),
            OpenError::Directory => f.write_str("is a directory"),
            OpenError::NotFile => f.write_str("not a regular file"),
            OpenError::Io(err) => write!(f, "{err}"),
        }
    }
}

impl Doc {
    /// An empty document for `path`.
    pub fn empty(path: PathBuf) -> Self {
        Doc {
            rope: Rope::new(),
            path,
            ending: LineEnding::Lf,
            bom: false,
            indent: Indent::Spaces(4),
            new_file: true,
            bytes: 0,
            watch: Watch { on: true, ..Watch::default() },
        }
    }

    /// Reads `path`; a path that does not exist is a new, empty file.
    pub fn open(path: &Path) -> Result<Doc, OpenError> {
        match fs::metadata(path) {
            Ok(meta) if meta.is_dir() => return Err(OpenError::Directory),
            // Reading a FIFO or a device would wait or never end.
            Ok(meta) if !meta.is_file() => return Err(OpenError::NotFile),
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Doc::empty(path.to_path_buf())),
            _ => {}
        }
        let (mut bytes, stamp) = read_to_open(path)?;
        // Of the bytes as read: decoding takes the CRs out in place.
        let watch = Watch::at(Some(stamp), &bytes);
        let mut doc = Doc::decode(path.to_path_buf(), &mut bytes)?;
        doc.new_file = false;
        doc.watch = watch;
        Ok(doc)
    }

    pub fn from_bytes(path: PathBuf, mut bytes: Vec<u8>) -> Result<Doc, OpenError> {
        Doc::decode(path, &mut bytes)
    }

    /// The document `bytes` hold, which are left changed: with the CRs of
    /// a CRLF file taken out.
    fn decode(path: PathBuf, bytes: &mut [u8]) -> Result<Doc, OpenError> {
        let size = bytes.len();
        // A NUL early on means binary, as git and grep decide.
        if bytes[..bytes.len().min(SNIFF as usize)].contains(&0) {
            return Err(OpenError::NotText);
        }
        let bom = bytes.starts_with("\u{FEFF}".as_bytes());
        let body = &mut bytes[if bom { 3 } else { 0 }..];
        // The rope of a CRLF file holds LF only; saving puts the CRs back.
        let ending = line_ending(body);
        let len = match ending {
            LineEnding::Crlf => strip_cr(body),
            LineEnding::Lf => body.len(),
        };
        // Taking out the CR of CR LF pairs keeps UTF-8 valid or invalid
        // as it was: an ASCII byte goes from between an ASCII byte and
        // what was before it.
        let rope = build_rope(&body[..len], PART).ok_or(OpenError::NotText)?;
        let indent = detect_indent(&rope);
        Ok(Doc {
            rope,
            path,
            ending,
            bom,
            indent,
            new_file: true,
            bytes: size,
            watch: Watch::default(),
        })
    }

    /// The bytes a save writes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.encoded_len());
        self.encode_with(|b| out.extend_from_slice(b));
        out
    }

    /// The bytes a save writes, in a buffer given back once dropped.
    fn encode_mapped(&self) -> Mapped {
        let mut out = Mapped::with_capacity(self.encoded_len());
        self.encode_with(|b| out.extend_from_slice(b));
        out
    }

    fn encoded_len(&self) -> usize {
        let crs = if self.ending == LineEnding::Crlf { self.rope.len_lines() } else { 0 };
        self.rope.len_bytes() + crs + 3
    }

    fn encode_with(&self, mut put: impl FnMut(&[u8])) {
        if self.bom {
            put("\u{FEFF}".as_bytes());
        }
        for chunk in self.rope.chunks() {
            let chunk = chunk.as_bytes();
            match self.ending {
                LineEnding::Lf => put(chunk),
                LineEnding::Crlf => {
                    let mut from = 0;
                    for at in memchr::memchr_iter(b'\n', chunk) {
                        put(&chunk[from..at]);
                        put(b"\r\n");
                        from = at + 1;
                    }
                    put(&chunk[from..]);
                }
            }
        }
    }

    /// Writes the file atomically: a temporary file next to it, made as a
    /// copy of the old one so its permissions, extended attributes and ACL
    /// stay, then renamed over it. A symlink is followed, so the file it
    /// points to is replaced, not the link. A file with other hard links,
    /// owned by someone else, or in a directory that takes no new file (or
    /// no temporary name) is written in place instead (see
    /// `write_in_place`).
    pub fn save(&mut self) -> io::Result<()> {
        let target = resolve(&self.path);
        let bytes = self.encode_mapped();
        let stamp = match fs::metadata(&target) {
            Ok(meta) => {
                // Opening for writing checks the permission without changing
                // anything; a read-only file is not replaced behind its back.
                // Read too, when allowed, to keep the old text while
                // writing in place.
                let file = fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&target)
                    .or_else(|_| fs::OpenOptions::new().write(true).open(&target))
                    .map_err(|err| {
                        if err.kind() == io::ErrorKind::PermissionDenied {
                            io::Error::new(err.kind(), "no permission to write the file")
                        } else {
                            err
                        }
                    })?;
                let shared = meta.nlink() > 1 || meta.uid() != unsafe { libc::geteuid() };
                if shared {
                    write_in_place(&target, file, &bytes)?
                } else {
                    match write_replacing(&target, Some(meta.permissions().mode()), &bytes) {
                        Err(err)
                            if matches!(
                                err.kind(),
                                io::ErrorKind::PermissionDenied | io::ErrorKind::InvalidFilename
                            ) =>
                        {
                            write_in_place(&target, file, &bytes)?
                        }
                        result => result?,
                    }
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => write_replacing(&target, None, &bytes)?,
            Err(err) => return Err(err),
        };
        self.new_file = false;
        // Our own write is not a change on disk.
        self.watch = Watch::at(Some(stamp), &bytes);
        Ok(())
    }

    /// The file on disk now, against what the buffer is based on.
    ///
    /// With `news`, `None` when it looks as it did at the last look (only a
    /// stat: the file is read only when its stamp has changed), or when it
    /// changed too recently to be read whole; a later look acts on it.
    /// Without, the file is read and compared unless its stamp is the one
    /// the buffer is based on and that stamp tells changes apart on its own
    /// (`Stamp::fine`); a coarse one is always read.
    pub fn disk(&mut self, news: bool) -> Option<Disk> {
        let w = &mut self.watch;
        if !w.on {
            return (!news).then_some(Disk::Same);
        }
        let meta = fs::metadata(&self.path).ok().filter(fs::Metadata::is_file);
        let now = meta.as_ref().map(Stamp::of);
        if news {
            if w.seen == Some(now) {
                w.pending = None;
                return None;
            }
            if !w.settled(meta.as_ref(), now) {
                return None;
            }
        }
        let unchanged = now == w.base && (news || w.base.is_some_and(|b| b.fine()));
        let read = match now {
            Some(_) if !unchanged => Some(read_stamped(&self.path)),
            _ => None,
        };
        if news && let Some(Ok((_, stamp))) = &read
            && Some(*stamp) != now
        {
            // Written again while being read.
            w.pending = Some((Some(*stamp), Instant::now()));
            return None;
        }
        w.seen = Some(now);
        w.pending = None;
        Some(match read {
            None if now.is_some() => Disk::Same,
            None if w.base.is_none() => Disk::Same,
            None => Disk::Gone,
            Some(Err(err)) if err.kind() == io::ErrorKind::FileTooLarge => {
                Disk::TooBig(now.map_or(MAX_SIZE + 1, |s| s.size.max(MAX_SIZE + 1)))
            }
            Some(Err(_)) => Disk::Gone,
            // Touched, or written with the same bytes.
            Some(Ok((bytes, stamp))) if w.base.is_some() && hash(&bytes) == w.hash => {
                w.base = Some(stamp);
                w.seen = Some(Some(stamp));
                Disk::Same
            }
            Some(Ok((bytes, stamp))) => {
                w.seen = Some(Some(stamp));
                Disk::Changed(bytes.to_vec(), stamp)
            }
        })
    }

    /// The next look reads the file even when its stamp is the one the
    /// last look saw.
    pub fn look_again(&mut self) {
        self.watch.seen = None;
    }

    /// The file is now `bytes` with `stamp`, as read: what the buffer is
    /// based on from here.
    pub fn based_on(&mut self, bytes: &[u8], stamp: Stamp) {
        self.watch = Watch::at(Some(stamp), bytes);
        self.new_file = false;
    }

    /// Reads the file as it is now.
    pub fn read_now(&self) -> io::Result<(Vec<u8>, Stamp)> {
        read_stamped(&self.path).map(|(bytes, stamp)| (bytes.to_vec(), stamp))
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.to_string_lossy().into_owned())
    }
}

/// The file `path` names: its symlinks followed, also to a file that does
/// not exist yet.
fn resolve(path: &Path) -> PathBuf {
    if let Ok(real) = fs::canonicalize(path) {
        return real;
    }
    let mut p = path.to_path_buf();
    // A loop of links ends somewhere; the write then fails on it.
    for _ in 0..40 {
        let Ok(link) = fs::read_link(&p) else {
            break;
        };
        p = match p.parent() {
            Some(dir) => dir.join(link),
            None => link,
        };
    }
    p
}

/// Writes `bytes` to a new file next to `target` and renames it over
/// `target`, with `mode` and, when `target` exists, its extended attributes
/// and ACL.
fn write_replacing(target: &Path, mode: Option<u32>, bytes: &[u8]) -> io::Result<Stamp> {
    let dir = match target.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (tmp, file) = temp_file(&dir, &name)?;
    let result = (|| {
        drop(file);
        if mode.is_some() {
            // Copies the attributes and ACL with the data, which is then
            // replaced; without them the plain new file does.
            let _ = fs::copy(target, &tmp);
        }
        let mut file = fs::OpenOptions::new().write(true).truncate(true).open(&tmp)?;
        file.write_all(bytes)?;
        if let Some(mode) = mode {
            file.set_permissions(fs::Permissions::from_mode(mode))?;
        }
        file.sync_all()?;
        fs::rename(&tmp, target)?;
        sync_dir(&dir);
        // Stated through the open file, after the rename (which can change
        // its ctime): a file put there since is another inode.
        Ok(Stamp::of(&file.metadata()?))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Longest file name, in bytes, that file systems take.
pub(crate) const NAME_MAX: usize = 255;

/// `{lead}{name}{suffix}` as a file name of at most `NAME_MAX` bytes: when
/// longer (or always, with `tag`), `name` is cut at a character boundary
/// and `~` and a hash (`tag`, else of `name` whole) put after it, so names
/// cut alike still differ.
pub(crate) fn fit_name(lead: &str, name: &str, tag: Option<u64>, suffix: &str) -> String {
    let whole = format!("{lead}{name}{suffix}");
    if tag.is_none() && whole.len() <= NAME_MAX {
        return whole;
    }
    let tag = format!("~{:016x}", tag.unwrap_or_else(|| stable_hash(name.as_bytes())));
    let mut cut = NAME_MAX.saturating_sub(lead.len() + tag.len() + suffix.len()).min(name.len());
    while !name.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{lead}{}{tag}{suffix}", &name[..cut])
}

/// A hash that stays the same from one run (and build) to the next: FNV-1a.
pub(crate) fn stable_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Flushes `dir`'s entries, so a file renamed into it stays after a power
/// loss.
pub(crate) fn sync_dir(dir: &Path) {
    if let Ok(d) = fs::File::open(dir) {
        let _ = d.sync_all();
    }
}

/// A new file `.NAME.nyx-PID.tmp` in `dir` (NAME cut to fit `NAME_MAX`),
/// another name when that one is taken; `.nyx-PID.tmp` where the file
/// system takes shorter names still.
fn temp_file(dir: &Path, name: &str) -> io::Result<(PathBuf, fs::File)> {
    let pid = std::process::id();
    let mut short = false;
    let mut n = 0;
    loop {
        let suffix = match n {
            0 => format!(".nyx-{pid}.tmp"),
            n => format!(".nyx-{pid}-{n}.tmp"),
        };
        let tmp = dir.join(if short { suffix.clone() } else { fit_name(".", name, None, &suffix) });
        match fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists && n < 100 => n += 1,
            Err(err) if err.kind() == io::ErrorKind::InvalidFilename && !short => short = true,
            Err(err) => return Err(err),
        }
    }
}

/// Overwrites `target`, open in `file`, with `bytes`: the way to keep hard
/// links and the owner, and the only one when the directory takes no new
/// file. Not atomic, so the space is reserved first (the file grown to the
/// larger of both sizes, a failure there leaving it as it was), and the
/// old text is kept in memory while writing: a write that fails midway
/// (a full disk on a copy-on-write volume, a quota) puts it back, or,
/// when that fails too, keeps it as a recovery copy. The error says which.
fn write_in_place(target: &Path, file: fs::File, bytes: &[u8]) -> io::Result<Stamp> {
    use std::os::unix::fs::FileExt;
    let old_len = file.metadata()?.len();
    let new_len = bytes.len() as u64;
    let old = (old_len <= MAX_SIZE)
        .then(|| {
            let mut old = Mapped::zeroed(old_len as usize);
            file.read_exact_at(&mut old, 0).ok().map(|_| old)
        })
        .flatten();
    if let Err(err) = reserve(&file, old_len, new_len) {
        let _ = file.set_len(old_len);
        return Err(io::Error::new(err.kind(), format!("{err} (the file is as it was)")));
    }
    let written = file.write_all_at(bytes, 0).and_then(|_| file.set_len(new_len)).and_then(|_| file.sync_all());
    if let Err(err) = written {
        let state = match old {
            Some(old) => {
                let back = file.write_all_at(&old, 0).and_then(|_| file.set_len(old_len)).and_then(|_| file.sync_all());
                match back {
                    Ok(()) => "the file is as it was".to_string(),
                    Err(_) => match crate::recover::keep(target, &old) {
                        Ok(at) => format!("the file is partly written; its old text is in {}", at.display()),
                        Err(_) => "the file is partly written and its old text could not be kept".to_string(),
                    },
                }
            }
            None => "the file is partly written".to_string(),
        };
        return Err(io::Error::new(err.kind(), format!("{err} ({state})")));
    }
    Ok(Stamp::of(&file.metadata()?))
}

/// Makes room for `new_len` bytes in a file of `old_len`: the blocks
/// allocated where the file system can (F_PREALLOCATE), then the length
/// set. Only an allocation it cannot make is an error, not one it does
/// not do.
fn reserve(file: &fs::File, old_len: u64, new_len: u64) -> io::Result<()> {
    if new_len <= old_len {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        let mut store = libc::fstore_t {
            fst_flags: libc::F_ALLOCATEALL,
            fst_posmode: libc::F_PEOFPOSMODE,
            fst_offset: 0,
            fst_length: (new_len - old_len) as libc::off_t,
            fst_bytesalloc: 0,
        };
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_PREALLOCATE, &mut store) } == -1 {
            let err = io::Error::last_os_error();
            if !matches!(err.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL | libc::ENOTTY)) {
                return Err(err);
            }
        }
    }
    file.set_len(new_len)
}

/// Bytes of text a thread builds a rope of, at least, when a large file
/// is decoded in parts.
const PART: usize = 4 << 20;

/// The rope of `bytes`, `None` when they are not UTF-8. A large file is
/// checked and built in parts of at least `part` bytes, on as many
/// threads, and the parts joined.
fn build_rope(bytes: &[u8], part: usize) -> Option<Rope> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let parts = (bytes.len() / part).clamp(1, threads);
    if parts == 1 {
        return std::str::from_utf8(bytes).ok().map(Rope::from_str);
    }
    // Cut before a byte that starts a character (or is not UTF-8): no
    // sequence then runs across a cut, and the parts are UTF-8 exactly
    // when the whole is.
    let mut cuts = vec![0];
    for i in 1..parts {
        let mut at = (bytes.len() / parts * i).max(*cuts.last().unwrap());
        while at < bytes.len() && bytes[at] & 0xC0 == 0x80 {
            at += 1;
        }
        cuts.push(at);
    }
    cuts.push(bytes.len());
    let ropes: Vec<Option<Rope>> = std::thread::scope(|s| {
        let built: Vec<_> = cuts
            .windows(2)
            .map(|w| {
                let part = &bytes[w[0]..w[1]];
                s.spawn(move || std::str::from_utf8(part).ok().map(Rope::from_str))
            })
            .collect();
        built.into_iter().map(|h| h.join().unwrap_or(None)).collect()
    });
    let mut ropes = ropes.into_iter();
    let mut rope = ropes.next()??;
    for part in ropes {
        rope.append(part?);
    }
    Some(rope)
}

/// CRLF when most line breaks are.
fn line_ending(bytes: &[u8]) -> LineEnding {
    // Most files have no CR at all: nothing to count.
    if memchr::memchr(b'\r', bytes).is_none() {
        return LineEnding::Lf;
    }
    let crlf = memchr::memmem::find_iter(bytes, b"\r\n").count();
    let lf = memchr::memchr_iter(b'\n', bytes).count();
    if crlf > 0 && crlf * 2 >= lf { LineEnding::Crlf } else { LineEnding::Lf }
}

/// Takes the CR out of every CR LF in `bytes`, moving the rest up; the
/// length left.
fn strip_cr(bytes: &mut [u8]) -> usize {
    let crlf = memchr::memmem::Finder::new(b"\r\n");
    let (mut read, mut write) = (0, 0);
    while let Some(i) = crlf.find(&bytes[read..]) {
        let cr = read + i;
        bytes.copy_within(read..cr, write);
        write += cr - read;
        // The LF starts the next run.
        read = cr + 1;
    }
    let len = bytes.len();
    bytes.copy_within(read..len, write);
    write + len - read
}

/// Tabs when more indented lines start with a tab than with spaces; else
/// spaces, as many as the most common step between indentation levels.
pub fn detect_indent(rope: &Rope) -> Indent {
    let (mut tabs, mut spaces) = (0usize, 0usize);
    let mut steps = [0usize; 9];
    let mut prev = 0usize;
    for line in 0..rope.len_lines().min(2000) {
        let text = text::line_text(rope, line);
        if text.trim().is_empty() {
            continue;
        }
        let indent = text::indent_of(&text);
        if indent.starts_with('\t') {
            tabs += 1;
            continue;
        }
        let n = indent.len();
        if n > 0 && !indent.contains('\t') {
            spaces += 1;
        }
        let step = n.abs_diff(prev);
        if (2..=8).contains(&step) {
            steps[step] += 1;
        }
        prev = n;
    }
    if tabs > spaces {
        return Indent::Tabs;
    }
    if spaces == 0 {
        return Indent::Spaces(4);
    }
    // Ties go to the larger step: 4-space files have 8-space steps too
    // but not more often.
    let best = (2..=8).rev().max_by_key(|&n| steps[n]).filter(|&n| steps[n] > 0);
    Indent::Spaces(best.unwrap_or(4))
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// Files read by `read_stamped` on this thread.
        pub(super) static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    fn reads() -> usize {
        READS.with(|n| n.get())
    }

    /// ⌘S on a file whose stamp is the one saved, with a fine change time,
    /// stats it only; a coarse one (seconds, as HFS+ counts) is read.
    #[test]
    fn a_save_reads_the_file_only_when_its_stamp_cannot_tell() {
        let dir = scratch("cheap");
        let path = dir.join("a.txt");
        fs::write(&path, "one\n").unwrap();
        let mut doc = Doc::open(&path).unwrap();
        doc.save().unwrap();
        let fine = doc.watch.base.unwrap().fine();
        let before = reads();
        assert_eq!(doc.disk(false), Some(Disk::Same));
        assert_eq!(reads() - before, usize::from(!fine));
        // As a coarse file system would stamp it.
        if let Some(b) = doc.watch.base.as_mut() {
            b.ctime.1 = 0;
        }
        let before = reads();
        doc.disk(false);
        assert_eq!(reads() - before, 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_are_cut_to_fit() {
        let name = "a".repeat(300);
        let fit = fit_name(".", &name, None, ".nyx-1.tmp");
        assert_eq!(fit.len(), NAME_MAX);
        assert!(fit.starts_with(".aaa") && fit.ends_with(".nyx-1.tmp"));
        assert_ne!(fit, fit_name(".", &format!("{name}b"), None, ".nyx-1.tmp"));
        assert_eq!(fit_name(".", "a.rs", None, ".tmp"), ".a.rs.tmp");
        // Cut at a character boundary.
        let fit = fit_name(".", &"é".repeat(200), None, ".x");
        assert!(fit.len() <= NAME_MAX);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-edit-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trips_crlf_bom_and_final_newline() {
        let dir = scratch("roundtrip");
        for content in [
            &b"a\r\nb\r\n"[..],
            b"a\r\nb",
            b"a\nb\n",
            b"a\nb",
            b"",
            b"\xEF\xBB\xBFbom\r\nx",
            b"mixed\r\nmostly\r\ncrlf\n",
        ] {
            let path = dir.join("f.txt");
            fs::write(&path, content).unwrap();
            let mut doc = Doc::open(&path).unwrap();
            doc.save().unwrap();
            let back = fs::read(&path).unwrap();
            if content == b"mixed\r\nmostly\r\ncrlf\n" {
                // Most breaks are CRLF: the file is CRLF from then on.
                assert_eq!(back, b"mixed\r\nmostly\r\ncrlf\r\n");
            } else {
                assert_eq!(back, content);
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    /// A xorshift generator for the tests below.
    fn rng(seed: u64) -> impl FnMut() -> u64 {
        let mut r = seed;
        move || {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            r
        }
    }

    #[test]
    fn line_endings_are_counted_only_with_a_cr() {
        assert_eq!(line_ending(b""), LineEnding::Lf);
        assert_eq!(line_ending(b"a\nb\n"), LineEnding::Lf);
        // A CR with no LF after it is text.
        assert_eq!(line_ending(b"a\rb\rc\n"), LineEnding::Lf);
        assert_eq!(line_ending(b"a\r\nb\n"), LineEnding::Crlf);
        assert_eq!(line_ending(b"a\r\nb\nc\n"), LineEnding::Lf);
        assert_eq!(line_ending(b"a\r\r\nb\r\n"), LineEnding::Crlf);
        assert_eq!(line_ending(b"a\r\n"), LineEnding::Crlf);
    }

    /// Taking the CRs out in place gives what `str::replace` gives.
    #[test]
    fn crs_are_taken_out_in_place() {
        let mut next = rng(7);
        let parts: [&[u8]; 6] = [b"\r", b"\n", b"\r\n", b"ab", b"\r\r\n", "é".as_bytes()];
        for _ in 0..500 {
            let mut bytes = Vec::new();
            for _ in 0..next() % 40 {
                bytes.extend_from_slice(parts[(next() % 6) as usize]);
            }
            let want = String::from_utf8(bytes.clone()).unwrap().replace("\r\n", "\n");
            let len = strip_cr(&mut bytes);
            assert_eq!(&bytes[..len], want.as_bytes());
        }
    }

    /// Built in parts, the rope is the one built whole, also with a
    /// character of several bytes at every cut; bytes not UTF-8 in any
    /// part, or a sequence cut short, are refused.
    #[test]
    fn a_rope_built_in_parts_is_the_whole_one() {
        let mut next = rng(3);
        let pieces = ["a", "\n", "日本", "é", "👨\u{200d}👩", "\r\n", "xyz "];
        let mut text = String::new();
        while text.len() < 50_000 {
            text.push_str(pieces[(next() % pieces.len() as u64) as usize]);
        }
        for part in [1000, 4096, 9999, 50_000, 1 << 20] {
            let rope = build_rope(text.as_bytes(), part).unwrap();
            assert_eq!(rope, Rope::from_str(&text), "part {part}");
            assert_eq!(rope.len_lines(), text.matches('\n').count() + 1);
            // Edits work across the seams.
            let mut edited = rope.clone();
            let mut model = text.clone();
            for k in 1..20 {
                let at = edited.len_chars() * k / 20;
                edited.insert(at, "x\ny");
                model.insert_str(edited.char_to_byte(at), "x\ny");
            }
            edited.remove(10..edited.len_chars() - 10);
            assert_eq!(edited.len_chars(), 20);
            assert_eq!(edited.to_string(), {
                let chars: Vec<char> = model.chars().collect();
                chars[..10].iter().chain(&chars[chars.len() - 10..]).collect::<String>()
            });
        }
        for at in [5, 20_000, text.len() - 1] {
            let mut bad = text.clone().into_bytes();
            bad[at] = 0xff;
            assert_eq!(build_rope(&bad, 1000), None, "at {at}");
        }
        let cut = &text.as_bytes()[..text.len() - "👨\u{200d}👩".len() + 1];
        if std::str::from_utf8(cut).is_err() {
            assert_eq!(build_rope(cut, 1000), None);
        }
        assert_eq!(build_rope(b"", 1000), Some(Rope::new()));
    }

    /// A file large enough to be read in parts, CRLF, with a byte order
    /// mark: read, saved and read again as it was.
    #[test]
    fn a_large_crlf_file_round_trips() {
        let dir = scratch("large");
        let path = dir.join("big.txt");
        let mut text = String::from("\u{FEFF}");
        let mut next = rng(11);
        while text.len() < 2 * PART + 12_345 {
            let n = next() % 80;
            for _ in 0..n {
                text.push(['a', 'é', '日', ' ', '\t', '\r'][(next() % 6) as usize]);
            }
            text.push_str("\r\n");
        }
        fs::write(&path, &text).unwrap();
        let mut doc = Doc::open(&path).unwrap();
        assert!(doc.bom);
        assert_eq!(doc.ending, LineEnding::Crlf);
        assert_eq!(doc.bytes, text.len());
        assert_eq!(doc.rope, Rope::from_str(&text[3..].replace("\r\n", "\n")));
        assert_eq!(doc.encode(), text.as_bytes());
        doc.save().unwrap();
        assert!(fs::read(&path).unwrap() == text.as_bytes());
        assert_eq!(doc.disk(false), Some(Disk::Same));
        fs::remove_dir_all(dir).unwrap();
    }

    /// The hash is of the bytes as read, not of the text decoded from them:
    /// a CRLF file written again with the same bytes is the same, with
    /// other bytes of the same size it has changed, coarse stamp or fine.
    #[test]
    fn the_same_bytes_are_the_same_file_and_others_are_not() {
        let dir = scratch("hash");
        let path = dir.join("a.txt");
        for coarse in [false, true] {
            fs::write(&path, "\u{FEFF}one\r\ntwo\r\n").unwrap();
            let mut doc = Doc::open(&path).unwrap();
            let stamp = |doc: &mut Doc| {
                if coarse && let Some(b) = doc.watch.base.as_mut() {
                    b.ctime.1 = 0;
                }
            };
            stamp(&mut doc);
            std::thread::sleep(Duration::from_millis(5));
            fs::write(&path, "\u{FEFF}one\r\ntwo\r\n").unwrap();
            assert_eq!(doc.disk(false), Some(Disk::Same), "coarse {coarse}");
            stamp(&mut doc);
            // Same size, same stamp where it is coarse.
            let f = fs::File::options().write(true).open(&path).unwrap();
            std::os::unix::fs::FileExt::write_all_at(&f, b"ONE", 3).unwrap();
            drop(f);
            match doc.disk(false) {
                Some(Disk::Changed(bytes, _)) => assert_eq!(bytes, "\u{FEFF}ONE\r\ntwo\r\n".as_bytes()),
                other => panic!("coarse {coarse}: {other:?}"),
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn crlf_encodes_across_chunks() {
        let line = "abc日本\tdef\n".repeat(20_000);
        let mut doc = Doc::from_bytes("x".into(), line.replace('\n', "\r\n").into_bytes()).unwrap();
        assert!(doc.rope.chunks().count() > 10);
        assert_eq!(doc.encode(), line.replace('\n', "\r\n").as_bytes());
        doc.rope.insert(5, "\n\n");
        doc.rope.insert(doc.rope.len_chars(), "end");
        let mut want = line.clone();
        want.insert_str("abc日本".len(), "\n\n");
        want.push_str("end");
        assert_eq!(doc.encode(), want.replace('\n', "\r\n").as_bytes());
    }

    #[test]
    fn crlf_is_lf_inside() {
        let doc = Doc::from_bytes("x".into(), b"a\r\nb\r\n".to_vec()).unwrap();
        assert_eq!(doc.rope.to_string(), "a\nb\n");
        assert_eq!(doc.ending, LineEnding::Crlf);
        assert_eq!(doc.encode(), b"a\r\nb\r\n");
    }

    #[test]
    fn save_keeps_permissions_and_is_atomic() {
        let dir = scratch("perms");
        let path = dir.join("run.sh");
        fs::write(&path, "echo hi\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o751)).unwrap();
        let mut doc = Doc::open(&path).unwrap();
        doc.rope.insert(0, "#!/bin/sh\n");
        doc.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "#!/bin/sh\necho hi\n");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o751);
        // No temporary file left behind.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_follows_symlinks_and_creates_new_files() {
        let dir = scratch("links");
        let real = dir.join("real.txt");
        fs::write(&real, "old").unwrap();
        let link = dir.join("link.txt");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut doc = Doc::open(&link).unwrap();
        doc.rope = Rope::from_str("new");
        doc.save().unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "new");

        let fresh = dir.join("fresh.txt");
        let mut doc = Doc::open(&fresh).unwrap();
        assert!(doc.new_file);
        doc.rope.insert(0, "hello\n");
        doc.save().unwrap();
        assert_eq!(fs::read_to_string(&fresh).unwrap(), "hello\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_failure_is_reported() {
        let mut doc = Doc::empty("/nonexistent-dir-nyx/x.txt".into());
        assert!(doc.save().is_err());
    }

    #[test]
    fn refuses_a_huge_or_binary_file_without_reading_it_all() {
        let dir = std::env::temp_dir().join(format!("nyx-edit-big-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // Sparse: no disk space, and reading it would take seconds.
        let big = dir.join("big.txt");
        fs::File::create(&big).unwrap().set_len(MAX_SIZE + 1).unwrap();
        let Err(err) = Doc::open(&big) else { panic!("opened") };
        assert!(matches!(err, OpenError::TooBig(n) if n == MAX_SIZE + 1), "{err:?}");
        assert_eq!(err.to_string(), "too large to open (513 MB; the editor opens files up to 512 MB)");
        // A NUL in the first 8 KiB: refused once those are read.
        let bin = dir.join("bin");
        fs::write(&bin, b"\x7fELF\0\0").unwrap();
        fs::OpenOptions::new().append(true).open(&bin).unwrap().set_len(MAX_SIZE).unwrap();
        assert!(matches!(Doc::open(&bin), Err(OpenError::NotText)));
        // Text just over the sniffed part is read whole.
        let text = dir.join("text");
        fs::write(&text, "a".repeat(SNIFF as usize + 3)).unwrap();
        assert_eq!(Doc::open(&text).unwrap().rope.len_chars(), SNIFF as usize + 3);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_binary_and_bad_utf8() {
        assert!(matches!(Doc::from_bytes("x".into(), b"a\0b".to_vec()), Err(OpenError::NotText)));
        assert!(matches!(Doc::from_bytes("x".into(), b"a\xffb".to_vec()), Err(OpenError::NotText)));
    }

    #[test]
    fn indentation() {
        let r = |s: &str| detect_indent(&Rope::from_str(s));
        assert_eq!(r("fn a() {\n    x;\n    if y {\n        z;\n    }\n}\n"), Indent::Spaces(4));
        assert_eq!(r("a:\n  b:\n    c: 1\n  d: 2\n"), Indent::Spaces(2));
        assert_eq!(r("a {\n\tb;\n\tc {\n\t\td;\n\t}\n}\n"), Indent::Tabs);
        assert_eq!(r("plain\ntext\n"), Indent::Spaces(4));
    }
}
