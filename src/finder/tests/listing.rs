use super::*;

fn scan_all(root: &Path) -> Vec<String> {
    let scan = Scan::start(root.to_path_buf(), Vec::new(), || {});
    let deadline = Instant::now() + Duration::from_secs(10);
    while !scan.done() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    let mut index = Index::default();
    scan.take(&mut index);
    let mut paths: Vec<String> = (0..index.len()).map(|i| index.path(i).to_string()).collect();
    paths.sort();
    paths
}

#[test]
fn scan_honours_gitignore() {
    let dir = temp_dir("ignore");
    let write = |p: &str| {
        let p = dir.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "x").unwrap();
    };
    write(".gitignore");
    std::fs::write(dir.join(".gitignore"), "target/\n*.log\n").unwrap();
    for p in ["src/main.rs", "README.md", ".env.example", "target/debug/nyx", "build.log", ".git/config", "docs/a b.md"] {
        write(p);
    }
    std::fs::create_dir_all(dir.join("empty")).unwrap();
    std::os::unix::fs::symlink(dir.join("src"), dir.join("loop")).unwrap();
    std::os::unix::fs::symlink(dir.join("README.md"), dir.join("readme-link")).unwrap();
    let paths = scan_all(&dir);
    assert_eq!(paths, [".env.example", ".gitignore", "README.md", "docs/a b.md", "readme-link", "src/main.rs"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fifos_are_not_listed() {
    let dir = temp_dir("fifo");
    std::fs::write(dir.join("a.rs"), "x").unwrap();
    assert!(std::process::Command::new("mkfifo").arg(dir.join("pipe")).status().unwrap().success());
    std::os::unix::fs::symlink(dir.join("pipe"), dir.join("pipe-link")).unwrap();
    std::os::unix::fs::symlink(dir.join("a.rs"), dir.join("a-link")).unwrap();
    let paths = scan_all(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(paths, ["a-link", "a.rs"]);
}

/// A root that is a symlink to a directory is listed through the link
/// (a pane's directory reported by OSC 7 can be one), and its recent
/// files are not forgotten.
#[test]
fn a_symlinked_root_is_listed_and_keeps_its_recent_files() {
    let real = temp_dir("real-root");
    let link = real.with_file_name(format!("nyx-finder-link-root-{}", std::process::id()));
    let _ = std::fs::remove_file(&link);
    std::fs::create_dir_all(real.join("src")).unwrap();
    std::fs::write(real.join("src/a.rs"), "x").unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let mut f = Finder::with_recent(link.clone(), None, &["src/a.rs".into()], || {});
    finish(&mut f);
    let gone = f.gone_recent();
    let total = f.total();
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_dir_all(&real);
    assert_eq!(total, 1);
    assert!(gone.is_empty(), "{gone:?}");
}
