//! A file's text and how it is written back: line endings, byte order
//! mark, indentation and the atomic save; and whether the file has changed
//! on disk since.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use ropey::Rope;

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

fn hash(bytes: &[u8]) -> u64 {
    use std::hash::Hasher;
    let mut h = std::hash::DefaultHasher::new();
    h.write(bytes);
    h.finish()
}

/// Reads `path` and stats what was read, from the same open file. A file
/// larger than `MAX_SIZE` is not read: an error of kind `FileTooLarge`,
/// whose text is `OpenError::TooBig`'s.
fn read_stamped(path: &Path) -> io::Result<(Vec<u8>, Stamp)> {
    use std::io::Read;
    let too_big = |size: u64| io::Error::new(io::ErrorKind::FileTooLarge, OpenError::TooBig(size).to_string());
    #[cfg(test)]
    tests::READS.with(|n| n.set(n.get() + 1));
    let mut file = fs::File::open(path)?;
    let size = file.metadata()?.len();
    if size > MAX_SIZE {
        return Err(too_big(size));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    // It may have grown since.
    (&mut file).take(MAX_SIZE + 1).read_to_end(&mut bytes)?;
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
fn read_to_open(path: &Path) -> Result<(Vec<u8>, Stamp), OpenError> {
    use std::io::Read;
    let mut file = fs::File::open(path).map_err(OpenError::Io)?;
    let size = file.metadata().map_err(OpenError::Io)?.len();
    if size > MAX_SIZE {
        return Err(OpenError::TooBig(size));
    }
    let mut bytes = Vec::new();
    (&mut file).take(SNIFF).read_to_end(&mut bytes).map_err(OpenError::Io)?;
    if bytes.contains(&0) {
        return Err(OpenError::NotText);
    }
    bytes.reserve(size as usize - bytes.len().min(size as usize));
    // It may have grown since.
    let rest = MAX_SIZE + 1 - bytes.len() as u64;
    (&mut file).take(rest).read_to_end(&mut bytes).map_err(OpenError::Io)?;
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
        let (bytes, stamp) = read_to_open(path)?;
        let watch = Watch::at(Some(stamp), &bytes);
        let mut doc = Doc::from_bytes(path.to_path_buf(), bytes)?;
        doc.new_file = false;
        doc.watch = watch;
        Ok(doc)
    }

    pub fn from_bytes(path: PathBuf, bytes: Vec<u8>) -> Result<Doc, OpenError> {
        let size = bytes.len();
        // A NUL early on means binary, as git and grep decide.
        if bytes[..bytes.len().min(SNIFF as usize)].contains(&0) {
            return Err(OpenError::NotText);
        }
        let mut text = String::from_utf8(bytes).map_err(|_| OpenError::NotText)?;
        let bom = text.starts_with('\u{FEFF}');
        if bom {
            text.drain(..3);
        }
        // CRLF when most line breaks are; the rope then holds LF only and
        // saving puts the CRs back.
        let lf = memchr_count(text.as_bytes(), b'\n');
        let crlf = text.matches("\r\n").count();
        let ending = if crlf > 0 && crlf * 2 >= lf { LineEnding::Crlf } else { LineEnding::Lf };
        if ending == LineEnding::Crlf {
            text = text.replace("\r\n", "\n");
        }
        let rope = Rope::from_str(&text);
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
        let mut out = Vec::with_capacity(self.rope.len_bytes() + 16);
        if self.bom {
            out.extend_from_slice("\u{FEFF}".as_bytes());
        }
        for chunk in self.rope.chunks() {
            match self.ending {
                LineEnding::Lf => out.extend_from_slice(chunk.as_bytes()),
                LineEnding::Crlf => {
                    for b in chunk.bytes() {
                        if b == b'\n' {
                            out.push(b'\r');
                        }
                        out.push(b);
                    }
                }
            }
        }
        out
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
        let bytes = self.encode();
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
                Disk::Changed(bytes, stamp)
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
        read_stamped(&self.path)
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
            let mut old = vec![0; old_len as usize];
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

fn memchr_count(bytes: &[u8], b: u8) -> usize {
    bytes.iter().filter(|&&x| x == b).count()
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
