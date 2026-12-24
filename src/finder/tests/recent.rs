use super::*;

#[test]
fn recent_files_lead_an_empty_query() {
    let dir = temp_dir("recent");
    for p in ["a.rs", "b.rs", "src/c.rs", "src/deep/d.rs", "gone.rs"] {
        let p = dir.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "x").unwrap();
    }
    std::fs::remove_file(dir.join("gone.rs")).unwrap();
    let mut f = listed(&dir);
    assert_eq!(rows(&f), ["a.rs", "b.rs", "src/c.rs", "src/deep/d.rs"]);
    f.set_recent(&["src/deep/d.rs".into(), "gone.rs".into(), "b.rs".into()]);
    // Most recent first, then the rest without them.
    assert_eq!(rows(&f), ["src/deep/d.rs", "b.rs", "a.rs", "src/c.rs"]);
    assert_eq!(f.selected, 0);
    assert!(f.is_recent("b.rs") && !f.is_recent("a.rs"));
    assert_eq!(f.gone_recent(), ["gone.rs"]);
    // The first Enter reopens the last file.
    assert_eq!(f.target(0), Some(("src/deep/d.rs".into(), None)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn recent_files_win_ties_not_better_matches() {
    let dir = temp_dir("bonus");
    for p in ["src/main.rs", "app/main.rs", "mxaxixn.rs", "main.rs"] {
        let p = dir.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "x").unwrap();
    }
    let mut f = listed(&dir);
    f.push("main");
    let before = rows(&f);
    assert_eq!(before[0], "main.rs");
    assert_eq!(before[1], "app/main.rs");
    // A tie: the recent one wins.
    f.set_recent(&["src/main.rs".into()]);
    assert_eq!(rows(&f), ["src/main.rs", "main.rs", "app/main.rs", "mxaxixn.rs"]);
    // Clearly worse: it stays behind, however recent.
    f.set_recent(&["mxaxixn.rs".into()]);
    assert_eq!(rows(&f), before);
    // The bonus shrinks with age but never goes.
    assert!(recent_bonus(0) > recent_bonus(40) && recent_bonus(49) > 0);
    assert!(recent_bonus(0) < SCORE_MATCH);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_last_file_opened_leads_from_the_first_open() {
    let dir = temp_dir("recent-first");
    for d in 0..40 {
        std::fs::create_dir_all(dir.join(format!("a{d:02}"))).unwrap();
        for i in 0..100 {
            std::fs::write(dir.join(format!("a{d:02}/f{i}.rs")), "x").unwrap();
        }
    }
    std::fs::create_dir_all(dir.join("zz/deep")).unwrap();
    std::fs::write(dir.join("zz/deep/last.rs"), "x").unwrap();
    std::fs::write(dir.join(".gitignore"), "ignored.rs\n").unwrap();
    std::fs::write(dir.join("ignored.rs"), "x").unwrap();
    let recent = ["zz/deep/last.rs".into(), "gone.rs".into(), "ignored.rs".into()];
    let mut f = Finder::with_recent(dir.clone(), None, &recent, || {});
    // The first rows to arrive, before the walk has found anything:
    // the recent files the walk lists, not the ignored one.
    let deadline = Instant::now() + Duration::from_secs(10);
    while f.total() == 0 && Instant::now() < deadline {
        f.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(f.index().path(0), "zz/deep/last.rs");
    assert_eq!(f.target(0), Some(("zz/deep/last.rs".to_string(), None)));
    let (listing, _) = finish(&mut f);
    let paths: Vec<&str> = (0..listing.len()).map(|i| listing.path(i)).collect();
    let _ = std::fs::remove_dir_all(&dir);
    // Listed once; one the listing does not have is not kept.
    assert_eq!(paths.iter().filter(|p| **p == "zz/deep/last.rs").count(), 1);
    assert!(!paths.contains(&"ignored.rs"));
    assert_eq!(paths.len(), 4002);
    assert_eq!(f.target(0), Some(("zz/deep/last.rs".to_string(), None)));
    assert_eq!(f.gone_recent().len(), 2);
}

#[test]
fn a_recent_file_listed_twice_keeps_its_first_rank() {
    let dir = temp_dir("dup-recent");
    for n in ["a.rs", "b.rs", "c.rs"] {
        std::fs::write(dir.join(n), "x").unwrap();
    }
    let mut f = listed(&dir);
    f.set_recent(&["a.rs".into(), "b.rs".into(), "a.rs".into()]);
    let order = rows(&f);
    let mut g = Finder::with_recent(dir.clone(), None, &["a.rs".into(), "a.rs".into(), "b.rs".into()], || {});
    let (listing, _) = finish(&mut g);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(order, ["a.rs", "b.rs", "c.rs"]);
    assert_eq!(rows(&g), ["a.rs", "b.rs", "c.rs"]);
    assert_eq!(listing.len(), 3, "listed once");
}

/// A recent file named in another case than on disk (the disk may
/// ignore case) is not listed beside the real one, and is forgotten.
#[test]
fn a_recent_file_in_another_case_is_not_listed_twice() {
    let dir = temp_dir("case-recent");
    std::fs::write(dir.join("readme.md"), "x").unwrap();
    let mut f = Finder::with_recent(dir.clone(), None, &["README.md".into(), "readme.md".into()], || {});
    let (listing, _) = finish(&mut f);
    let _ = std::fs::remove_dir_all(&dir);
    let paths: Vec<&str> = (0..listing.len()).map(|i| listing.path(i)).collect();
    assert_eq!(paths, ["readme.md"]);
    assert_eq!(f.gone_recent(), ["README.md"]);
}

/// Times of an empty-query refilter with 50 recent files on 500,000
/// paths. Run with `cargo test --release boost_cost -- --ignored
/// --nocapture`.
#[test]
#[ignore]
fn boost_cost() {
    let mut index = Index::default();
    for k in 0..500_000 {
        index.push(&format!("src/dir{}/sub{}/file{k}.rs", k % 97, k % 13));
    }
    let recent: Vec<String> = (0..50).map(|k| format!("src/dir{}/sub{}/file{k}.rs", k % 97, k % 13)).collect();
    let mut f = Finder::new(PathBuf::from("/nonexistent-nyx-finder"), Some((Arc::new(index), false)), || {});
    for (label, list) in [("no recents", Vec::new()), ("50 recents", recent)] {
        f.set_recent(&list);
        let mut times = Vec::new();
        for _ in 0..5 {
            f.matched_for = None;
            let t = Instant::now();
            f.refilter();
            times.push(t.elapsed());
        }
        times.sort();
        println!("{label}: empty query refilter {:?}", times[2]);
    }
}
