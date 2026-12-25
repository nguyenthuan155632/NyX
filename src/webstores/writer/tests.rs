use std::sync::mpsc::{self, Receiver, Sender};

use super::super::{HISTORY, WebStores};
use super::*;

/// Longer than any of this takes.
const LONG: Duration = Duration::from_secs(10);

/// An empty folder of the test's own.
fn folder(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nyx-webwriter-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The test's hold on a writer that stops in the middle of each write.
struct Held {
    /// How many pages the history has whose new file is there, and is now to
    /// take the place of the old one.
    begun: Receiver<usize>,
    /// Lets it, or has it fail.
    go: Sender<io::Result<()>>,
    shared: Arc<Shared>,
}

impl Held {
    fn begins(&self) -> usize {
        self.begun.recv_timeout(LONG).expect("a write")
    }

    /// Whether a history of `pages` waits for the one being written.
    fn waits(&self, pages: usize) -> bool {
        self.shared.lock().next.as_ref().is_some_and(|h| h.entries().count() == pages)
    }
}

/// What is in `dir`, with a history writer that is held up.
fn held(dir: &Path) -> (WebStores, Held) {
    let ((begins, begun), (go, goes)) = (mpsc::channel(), mpsc::channel::<io::Result<()>>());
    let goes = Mutex::new(goes);
    let write = move |history: &History, path: &Path| {
        let new = path.with_extension("new");
        history.save(&new)?;
        begins.send(history.entries().count()).unwrap();
        goes.lock().unwrap().recv_timeout(LONG).unwrap()?;
        std::fs::rename(new, path)
    };
    let stores = with(dir, Io { write: Box::new(write), ..Io::default() });
    let shared = stores.writer.as_ref().unwrap().0.clone();
    (stores, Held { begun, go, shared })
}

fn with(dir: &Path, io: Io) -> WebStores {
    let mut stores = WebStores::load(Some(dir.to_path_buf()), true);
    stores.writer = Some(Writer::new(dir.join(HISTORY), io));
    stores
}

fn refused() -> io::Result<()> {
    Err(io::ErrorKind::PermissionDenied.into())
}

/// The page `name` is visited, and the time to save has come.
fn visit(s: &mut WebStores, name: &str) {
    let now = s.history.changes();
    s.history.visit(&format!("https://{name}.test/"), "", now, false);
    s.visited(Instant::now());
    s.save();
}

/// The pages in the file, the first visited first.
fn on_disk(dir: &Path) -> String {
    let history = WebStores::load(Some(dir.to_path_buf()), false).history;
    history.entries().rev().filter_map(|e| e.url.strip_prefix("https://")?.strip_suffix(".test/")).collect::<Vec<_>>().join(" ")
}

fn until(what: &str, mut is: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is() {
        assert!(start.elapsed() < LONG, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_page_visited_during_a_save_is_saved_after_it() {
    let dir = folder("during");
    let (mut s, held) = held(&dir);
    visit(&mut s, "a");
    assert_eq!(held.begins(), 1);
    s.history.visit("https://b.test/", "", 1, false);
    held.go.send(Ok(())).unwrap();
    until("the first is written", || on_disk(&dir) == "a");
    // What is on disk now is not all there is.
    s.save();
    assert_eq!(held.begins(), 2);
    held.go.send(Ok(())).unwrap();
    until("the second is written", || on_disk(&dir) == "a b");
    // And now it is.
    s.save_now(LONG);
    assert!(held.begun.try_recv().is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn of_what_waits_only_the_newest_is_written() {
    let dir = folder("newest");
    let (mut s, held) = held(&dir);
    visit(&mut s, "a");
    assert_eq!(held.begins(), 1);
    for name in ["b", "c", "d"] {
        visit(&mut s, name);
    }
    // On its way: not given twice.
    s.save();
    for _ in 0..2 {
        held.go.send(Ok(())).unwrap();
    }
    s.save_now(LONG);
    assert_eq!(on_disk(&dir), "a b c d");
    assert_eq!(held.begun.try_iter().collect::<Vec<_>>(), [4]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_could_not_be_written_is_written_with_the_next_save() {
    let dir = folder("again");
    let (mut s, held) = held(&dir);
    visit(&mut s, "a");
    assert_eq!(held.begins(), 1);
    held.go.send(refused()).unwrap();
    until("it failed", || !held.shared.lock().runs);
    assert_eq!(on_disk(&dir), "");
    // Without a change of the history since.
    s.save();
    assert_eq!(held.begins(), 1);
    // This one fails too, but a newer one waits by now.
    visit(&mut s, "b");
    held.go.send(refused()).unwrap();
    assert_eq!(held.begins(), 2);
    held.go.send(Ok(())).unwrap();
    s.save_now(LONG);
    assert_eq!(on_disk(&dir), "a b");
    assert!(held.begun.try_recv().is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cleared_pages_stay_gone_though_older_histories_were_on_their_way() {
    let dir = folder("clear");
    let (mut s, held) = held(&dir);
    held.go.send(Ok(())).unwrap();
    visit(&mut s, "a");
    s.save_now(LONG);
    assert_eq!((held.begins(), on_disk(&dir).as_str()), (1, "a"));
    // One stops before its file takes the other's place, one waits for it.
    visit(&mut s, "b");
    assert_eq!(held.begins(), 2);
    visit(&mut s, "c");
    assert!(held.waits(3));
    // As `clear_browsing_data` does it.
    s.history.clear();
    s.visited(Instant::now());
    let Held { begun, go, shared } = held;
    let released = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            until("the cleared one waits", || shared.lock().next.as_ref().is_some_and(|h| h.entries().count() == 0));
            released.store(true, std::sync::atomic::Ordering::SeqCst);
            for _ in 0..2 {
                go.send(Ok(())).unwrap();
            }
        });
        s.save_now(Duration::MAX);
        assert!(released.load(std::sync::atomic::Ordering::SeqCst), "the older one was still to come");
        assert_eq!(on_disk(&dir), "");
    });
    // Nothing is left that could write.
    assert!(!shared.lock().runs);
    assert_eq!(begun.try_iter().collect::<Vec<_>>(), [0]);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn at_quit_all_is_written_also_what_just_failed() {
    let dir = folder("quit");
    let (mut s, held) = held(&dir);
    visit(&mut s, "a");
    assert_eq!(held.begins(), 1);
    visit(&mut s, "b");
    s.history.visit("https://c.test/", "", 2, false);
    // The first gets through, and the newest, with all three, fails once.
    for done in [Ok(()), refused(), Ok(())] {
        held.go.send(done).unwrap();
    }
    s.save_now(LONG);
    assert_eq!(on_disk(&dir), "a b c");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_disk_that_hangs_holds_up_quitting_only_so_long() {
    let dir = folder("hangs");
    let (mut s, held) = held(&dir);
    visit(&mut s, "a");
    assert_eq!(held.begins(), 1);
    let start = Instant::now();
    s.save_now(Duration::from_millis(50));
    assert!((Duration::from_millis(50)..LONG).contains(&start.elapsed()));
    assert_eq!(on_disk(&dir), "");
    held.go.send(Ok(())).unwrap();
    s.save_now(LONG);
    assert_eq!(on_disk(&dir), "a");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_a_thread_the_history_is_written_at_once() {
    let dir = folder("alone");
    let mut s = with(&dir, Io { start: |_| refused(), ..Io::default() });
    visit(&mut s, "a");
    assert_eq!(on_disk(&dir), "a");
    visit(&mut s, "b");
    assert_eq!(on_disk(&dir), "a b");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_write_that_panics_leaves_nobody_waiting() {
    let dir = folder("panic");
    let mut s = with(&dir, Io { write: Box::new(|_, _| panic!("in a test")), ..Io::default() });
    visit(&mut s, "a");
    let start = Instant::now();
    s.save_now(LONG);
    assert!(start.elapsed() < LONG);
    let _ = std::fs::remove_dir_all(&dir);
}
