//! How long saving holds up the window's thread, on made-up data in a
//! temporary folder. Run with `cargo test --release save_speed -- --ignored
//! --nocapture`; what came of it is in `docs/performance.md`.

use std::hint::black_box;
use std::os::unix::fs::MetadataExt;

use super::*;
use crate::panes::{Split, Tree};
use crate::session::{self, Saved, Session, TabState, WebPage, WindowState};
use crate::webhistory::{CAP, Entry};

/// Samples of each kind, one right after the other.
const RUNS: usize = 200;
/// Samples with a pause before each. A save comes seconds after a page was
/// visited: the processor has slowed down, and its caches hold other things.
const RESTED: usize = 100;
const REST: Duration = Duration::from_millis(25);

#[test]
#[ignore]
fn save_speed() {
    // As the window's thread, which is not put on the slow cores.
    // SAFETY: it changes this thread only.
    unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0) };
    let dir = std::env::temp_dir().join(format!("nyx-save-speed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    println!("ms: p50 and p95 of {RUNS} in a row, and of {RESTED} with {} ms of rest before each", REST.as_millis());
    for pages in [200, CAP] {
        history(&dir, pages);
    }
    session_and_states(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Page `i`, with an address and a title of about the usual length: one in ten
/// has a long query, one in four a title that is not all ASCII.
fn page(i: usize) -> Entry {
    let mut url = format!("https://www.site{}.test/section-{}/an-article-about-something-{i}", i % 700, i % 31);
    if i.is_multiple_of(10) {
        url.push_str(&format!("?q={}&session={i:0200}", i * 7));
    }
    let title = match i % 4 {
        0 => format!("Khách sạn \"Hà Nội\" số {i} – đặt phòng trực tuyến"),
        _ => format!("Something worth reading, part {i} of many | Site {}", i % 700),
    };
    Entry { url, title, time: 1_700_000_000 + i as u64, visits: 1 + i as u32 % 9, agent: i.is_multiple_of(5) }
}

fn history(dir: &Path, pages: usize) {
    let path = dir.join(HISTORY);
    let entries: Vec<Entry> = (0..pages).map(page).collect();
    std::fs::write(&path, serde_json::json!({ "entries": entries }).to_string()).unwrap();
    let mut stores = WebStores::load(Some(dir.to_path_buf()), true);
    assert_eq!(stores.history.entries().count(), pages);
    let text = serde_json::to_string(&stores.history).unwrap();
    println!("web history of {pages} pages, {} bytes", text.len());

    measure("as JSON", |rest| time(rest, || serde_json::to_string(black_box(&stores.history)).unwrap()));
    measure("copied, as for another thread", |rest| time(rest, || stores.history.entries().cloned().collect::<Vec<_>>()));
    measure("the file replaced", |rest| {
        let before = number(&path);
        let took = time(rest, || write(&path, &text).unwrap());
        assert!(number(&path) != before && std::fs::read_to_string(&path).unwrap() == text);
        took
    });
    // A page visited again, and then all that the window's thread does once
    // the save is due, or waits for when it is to be on disk at once.
    let mut n = 0;
    for (what, save) in [("changed, and the save begun", WebStores::save as fn(&mut WebStores)), ("changed, until it is on disk", |s| drop(s.save_now(WAITS)))] {
        measure(what, |rest| {
            n += 1;
            let title = format!("Visited for sample {n}");
            stores.history.visit(&page(n % pages).url, &title, 1_800_000_000 + n as u64, false);
            stores.visited(Instant::now());
            let before = number(&path);
            let took = time(rest, || save(&mut stores));
            stores.save_now(WAITS);
            assert!(number(&path) != before && std::fs::read_to_string(&path).unwrap().contains(&title));
            took
        });
    }
    assert_eq!(stores.history.entries().count(), pages);
}

/// What `save_session` does itself: the text and its file, and the file of a
/// page's state.
fn session_and_states(dir: &Path) {
    let pane = |id: u64| match id {
        1 => Saved::Pane(Some("/work/project/crates/one".into()), None),
        _ => Saved::Web(None, WebPage { url: page(1).url, agent: false, chrome: false, state: new_key() }),
    };
    let tab = |_| {
        let mut tree = Tree::new(1);
        tree.split(1, 2, Split::Right);
        TabState::capture(&tree, 1, None, pane)
    };
    let window = |_| WindowState { frame: None, sidebar: None, git: None, active: 0, tabs: (0..5).map(tab).collect() };
    let session = Session::new((0..4).map(window).collect());
    let (path, text) = (dir.join("session.toml"), session.to_text().unwrap());
    session::store_at(&path, Some(&text)).unwrap();
    println!("session of 4 windows with 5 tabs, each a shell and a page, {} bytes", text.len());
    measure("its text, and the file replaced", |rest| {
        let before = number(&path);
        let took = time(rest, || session::store_at(&path, session.to_text().as_deref()).unwrap());
        assert!(number(&path) != before && std::fs::read_to_string(&path).unwrap() == text);
        took
    });

    let (stores, key) = (WebStores::load(Some(dir.to_path_buf()), true), new_key());
    let (mut disk, mut n) = (OnDisk::default(), 0u8);
    println!("state of one page, {} bytes", 64 << 10);
    measure("the file replaced", |rest| {
        n = n.wrapping_add(1);
        let state = vec![n; 64 << 10];
        let took = time(rest, || stores.keep_state(&key, Some(&state), false, &mut disk));
        assert_eq!(stores.state(&key), Some(state));
        took
    });
    println!("not measured, all on the window's thread: the frames of the windows, the folder");
    println!("of each shell (from the kernel) and the state of each page (from WebKit)");
}

/// Prints how long `sample` says it took, in a row and after a rest.
fn measure(what: &str, mut sample: impl FnMut(Option<Duration>) -> f64) {
    let mut told = |runs: usize, rest| {
        // The first few warm up.
        let mut times: Vec<f64> = (0..runs + 5).map(|_| sample(rest)).skip(5).collect();
        times.sort_by(f64::total_cmp);
        let at = |percent: usize| times[(runs * percent).div_ceil(100) - 1];
        format!("{:>7.3} {:>7.3}", at(50), at(95))
    };
    println!("  {what:<31} {}   rested {}", told(RUNS, None), told(RESTED, Some(REST)));
}

/// The milliseconds `act` takes, after a rest.
fn time<T>(rest: Option<Duration>, act: impl FnOnce() -> T) -> f64 {
    rest.into_iter().for_each(std::thread::sleep);
    let start = Instant::now();
    let done = black_box(act());
    let took = start.elapsed().as_secs_f64() * 1000.0;
    drop(done);
    took
}

/// The number of the file at `path`: another one each time it is replaced.
fn number(path: &Path) -> u64 {
    std::fs::metadata(path).unwrap().ino()
}
