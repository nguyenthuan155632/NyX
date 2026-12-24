use super::*;
use std::path::Path;
use std::time::{Duration, Instant};

mod listing;
mod matching;
mod recent;
mod state;

fn index(paths: &[&str]) -> Index {
    let mut index = Index::default();
    for p in paths {
        index.push(p);
    }
    index
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nyx-finder-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A finder on `dir` whose listing is complete.
fn listed(dir: &Path) -> Finder {
    let mut f = Finder::new(dir.to_path_buf(), None, || {});
    let deadline = Instant::now() + Duration::from_secs(10);
    while f.scanning() && Instant::now() < deadline {
        f.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    f
}

fn rows(f: &Finder) -> Vec<String> {
    (0..f.len()).map(|i| f.path(i).unwrap().to_string()).collect()
}

/// Polls `f` until its scan ends; the listing.
fn finish(f: &mut Finder) -> (Arc<Index>, bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Some(listing) = f.poll() {
            return listing;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the scan did not end");
}
