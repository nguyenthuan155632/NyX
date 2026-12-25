//! How far the search threads run ahead of a slow file, with files that are
//! made up and take as long as the test wants.

use std::sync::mpsc;

use super::*;

const THREADS: usize = 4;

/// Longer than anything here takes; a test that waits for it has failed.
const LONG: Duration = Duration::from_secs(20);

/// Waits until `is` holds; false when it did not in time.
fn wait_for(mut is: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + LONG;
    while !is() {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

/// `n` lines of file `i`.
fn lines_of(i: usize, n: usize) -> Vec<Line> {
    let file: Arc<str> = format!("f{i:05}").into();
    (1..=n).map(|line| Line { file: file.clone(), line, col: 1, text: String::new(), hits: Vec::new() }).collect()
}

/// A search of made-up files on threads of its own, file 0 of which ends
/// only when the test says so.
struct Held {
    search: Option<Search>,
    shared: Arc<Shared>,
    count: usize,
    threads: usize,
    /// Files begun.
    begun: Arc<AtomicUsize>,
    /// Most files begun and not handed over, seen as each began.
    most: Arc<AtomicUsize>,
    /// Calls of `wake`.
    wakes: Arc<AtomicUsize>,
    let_go: mpsc::Sender<()>,
    /// Whether the search returned or panicked, once it did.
    ended: mpsc::Receiver<bool>,
}

impl Held {
    /// Searches files `0..count`; `lines` makes those of each.
    fn start(count: usize, threads: usize, window: usize, lines: impl Fn(usize) -> Vec<Line> + Send + Sync + 'static) -> Held {
        let shared = Arc::new(Shared::default());
        let [begun, most, wakes] = [(); 3].map(|()| Arc::new(AtomicUsize::new(0)));
        let (let_go, held) = mpsc::channel();
        let (end, ended) = mpsc::channel();
        let run = {
            let (shared, begun, most, wakes) = (shared.clone(), begun.clone(), most.clone(), wakes.clone());
            let held = Mutex::new(held);
            let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                wakes.fetch_add(1, Ordering::SeqCst);
            });
            move || {
                in_order(&shared, &wake, count, threads, window, |_, i| {
                    {
                        let o = shared.out.lock().unwrap();
                        most.fetch_max(begun.fetch_add(1, Ordering::SeqCst) + 1 - o.next, Ordering::SeqCst);
                    }
                    if i == 0 {
                        let _ = held.lock().unwrap().recv_timeout(LONG);
                    }
                    lines(i)
                });
            }
        };
        std::thread::spawn(move || {
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_ok();
            let _ = end.send(ok);
        });
        Held { search: Some(Search { shared: shared.clone() }), shared, count, threads, begun, most, wakes, let_go, ended }
    }

    /// Waits until all threads but that of file 0 wait too, or have run
    /// through all other files. The files and lines kept then.
    fn settle(&self) -> (usize, usize) {
        let mut kept = (0, 0);
        assert!(wait_for(|| {
            let o = self.shared.out.lock().unwrap();
            kept = (o.early.len(), o.early.values().map(Vec::len).sum());
            assert_eq!(kept.1, o.waiting);
            o.blocked == self.threads - 1 || o.early.len() == self.count - 1
        }));
        kept
    }

    /// Lets file 0 end. All lines handed over, and whether the search was
    /// capped, once it returned.
    fn finish(self) -> (Vec<Line>, bool) {
        self.let_go.send(()).unwrap();
        assert_eq!(self.ended.recv_timeout(LONG), Ok(true), "the search did not end");
        let (mut out, search) = (Vec::new(), self.search.as_ref().unwrap());
        search.take(&mut out);
        let o = self.shared.out.lock().unwrap();
        assert_eq!((o.early.len(), o.waiting, o.blocked), (0, 0, 0));
        (out, o.capped)
    }
}

/// One file after the other, up to the cap: the lines, and the files with
/// matches.
fn serial(count: usize, lines: impl Fn(usize) -> Vec<Line>) -> (Vec<Line>, usize) {
    let (mut out, mut files) = (Vec::new(), 0);
    for i in 0..count {
        if out.len() == MAX_MATCHES {
            break;
        }
        let found = lines(i);
        files += usize::from(!found.is_empty());
        out.extend(found);
        out.truncate(MAX_MATCHES);
    }
    (out, files)
}

#[test]
fn a_slow_first_file_holds_the_others_at_the_window() {
    // Every third file has no match.
    let lines = |i: usize| lines_of(i, i % 3);
    let h = Held::start(500, THREADS, 8, lines);
    // Files 1 to 7 are done, the threads wait to begin 8, 9 and 10.
    assert_eq!(h.settle(), (7, (1..8).map(|i| i % 3).sum()));
    assert_eq!(h.begun.load(Ordering::SeqCst), 8);
    let (shared, most, wakes) = (h.shared.clone(), h.most.clone(), h.wakes.clone());
    let (found, capped) = h.finish();
    assert_eq!(most.load(Ordering::SeqCst), 8);
    // In the same order and with the same counts as one after the other.
    let (want, files) = serial(500, lines);
    assert_eq!(found, want);
    assert!(!capped);
    assert_eq!(shared.out.lock().unwrap().files, files);
    // Nothing was taken before the end, so one wake-up was enough.
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
}

#[test]
fn files_without_a_match_wait_too() {
    let h = Held::start(500, THREADS, 8, |_| Vec::new());
    assert_eq!(h.settle(), (7, 0));
    let wakes = h.wakes.clone();
    assert_eq!(h.finish(), (Vec::new(), false));
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
}

#[test]
fn no_file_begins_while_enough_lines_wait() {
    // Three files reach the cap, long before the window ends.
    let lines = |i: usize| lines_of(i, if i == 0 { 10 } else { 2000 });
    let h = Held::start(500, THREADS, 400, lines);
    let (_, waiting) = h.settle();
    assert!((MAX_MATCHES..MAX_MATCHES + (THREADS - 1) * 2000).contains(&waiting), "{waiting} lines wait");
    let (found, capped) = h.finish();
    assert!(capped);
    assert_eq!(found, serial(500, lines).0);
}

#[test]
fn one_thread_needs_no_other() {
    for window in [1, 8] {
        let lines = |i: usize| lines_of(i, i % 3);
        let h = Held::start(100, 1, window, lines);
        let most = h.most.clone();
        let (found, capped) = h.finish();
        assert_eq!(found, serial(100, lines).0);
        assert!(!capped);
        assert_eq!(most.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn threads_that_wait_end_at_the_cap() {
    let h = Held::start(500, THREADS, 8, |i| lines_of(i, if i == 0 { MAX_MATCHES } else { 1 }));
    assert_eq!(h.settle(), (7, 7));
    let begun = h.begun.clone();
    let (found, capped) = h.finish();
    assert!(capped);
    assert_eq!(found, lines_of(0, MAX_MATCHES));
    assert_eq!(begun.load(Ordering::SeqCst), 8);
}

#[test]
fn threads_that_wait_end_when_the_search_is_dropped() {
    let mut h = Held::start(500, THREADS, 8, |i| lines_of(i, 1));
    h.settle();
    h.search = None;
    // Also while file 0 still takes its time.
    assert!(wait_for(|| h.shared.out.lock().unwrap().blocked == 0), "threads still wait");
    h.let_go.send(()).unwrap();
    assert_eq!(h.ended.recv_timeout(LONG), Ok(true));
    assert_eq!(h.begun.load(Ordering::SeqCst), 8);
}

#[test]
fn threads_that_wait_end_when_another_panics() {
    let h = Held::start(500, THREADS, 8, |i| if i == 0 { panic!("on purpose") } else { Vec::new() });
    h.settle();
    h.let_go.send(()).unwrap();
    assert_eq!(h.ended.recv_timeout(LONG), Ok(false));
    assert_eq!(h.begun.load(Ordering::SeqCst), 8);
}

#[test]
fn files_that_cannot_be_searched_let_the_others_go_on() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("nyx-search-window-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("folder")).unwrap();
    std::fs::write(dir.join("binary"), b"needle\0\n").unwrap();
    std::fs::write(dir.join("closed"), "needle\n").unwrap();
    std::fs::set_permissions(dir.join("closed"), std::fs::Permissions::from_mode(0o000)).unwrap();
    std::fs::write(dir.join("empty"), "").unwrap();
    std::fs::write(dir.join("text"), "needle\n").unwrap();
    let names = ["binary", "closed", "empty", "folder", "gone", "text"];
    let (root, matcher, cancel) = (dir.clone(), matcher("needle", Options::default()).unwrap(), AtomicBool::new(false));
    let h = Held::start(60, THREADS, 2, move |i| {
        let mut searcher = SearcherBuilder::new().binary_detection(BinaryDetection::quit(0)).build();
        search_file(&mut searcher, &matcher, &root, names[i % 6], &cancel)
    });
    h.settle();
    let (found, _) = h.finish();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found.len(), 10);
    assert!(found.iter().all(|l| &*l.file == "text"));
}
