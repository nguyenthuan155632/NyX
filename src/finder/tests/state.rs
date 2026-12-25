use super::*;

#[test]
fn scroll_keeps_selection_visible() {
    assert_eq!(scroll_to(0, 0, 6), 0);
    assert_eq!(scroll_to(5, 0, 6), 0);
    assert_eq!(scroll_to(6, 0, 6), 1);
    assert_eq!(scroll_to(9, 1, 6), 4);
    assert_eq!(scroll_to(2, 4, 6), 2);
}

#[test]
fn finder_streams_and_narrows() {
    let dir = temp_dir("finder");
    for p in ["src/main.rs", "src/finder.rs", "src/find.rs", "README.md"] {
        let p = dir.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "x").unwrap();
    }
    let mut f = Finder::new(dir.clone(), None, || {});
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut listing = None;
    while listing.is_none() && Instant::now() < deadline {
        listing = f.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    let (listing, capped) = listing.expect("scan finished");
    assert!(!capped);
    assert_eq!(f.total(), 4);
    assert_eq!(f.matched(), 4);
    assert!(!f.scanning());
    f.push("fi");
    assert_eq!(f.matched(), 2);
    f.push("nd");
    assert_eq!(f.path(0), Some("src/find.rs"));
    f.preedit = "e".into();
    f.refilter();
    assert_eq!(f.path(0), Some("src/finder.rs"));
    assert_eq!(f.matched(), 1);
    f.preedit.clear();
    f.pop();
    f.pop();
    assert_eq!(f.matched(), 2);
    // Opened again with the listing: everything at once, then refreshed. The
    // scan begins as it opens, so the file is there before that.
    std::fs::write(dir.join("new.txt"), "x").unwrap();
    let mut g = Finder::new(dir.clone(), Some((listing, false)), || {});
    let mut cached = rows(&g);
    cached.sort();
    assert_eq!(cached, ["README.md", "src/find.rs", "src/finder.rs", "src/main.rs"]);
    finish(&mut g);
    let mut fresh = rows(&g);
    fresh.sort();
    assert_eq!(fresh, ["README.md", "new.txt", "src/find.rs", "src/finder.rs", "src/main.rs"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn modes_keep_the_query() {
    let dir = temp_dir("modes");
    let p = dir.join("src/lib.rs");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, "one\nfn needle() {}\n").unwrap();
    std::fs::write(dir.join("needle.txt"), "nothing here\n").unwrap();
    let mut f = listed(&dir);
    f.push("needle");
    assert_eq!(rows(&f), ["needle.txt"]);
    f.set_mode(Mode::Text);
    assert_eq!(f.query, "needle");
    let deadline = Instant::now() + Duration::from_secs(10);
    while (f.searching() || f.len() == 0) && Instant::now() < deadline {
        f.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!f.searching());
    assert_eq!(rows(&f), ["src/lib.rs"]);
    assert_eq!(f.target(0), Some(("src/lib.rs".into(), Some((2, 4)))));
    assert_eq!(f.text_files(), 1);
    // A bad pattern says why, and shows nothing.
    f.push("(");
    f.toggle(|o| o.regex = true);
    assert!(f.text_error().is_some());
    assert_eq!(f.len(), 0);
    f.pop();
    f.set_mode(Mode::Files);
    assert_eq!(f.query, "needle");
    assert_eq!(rows(&f), ["needle.txt"]);
    // Too short to search.
    f.set_mode(Mode::Text);
    f.query = "n".into();
    f.refilter();
    assert!(!f.searching() && f.len() == 0 && f.text_error().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn page_keys_stop_at_the_ends() {
    let paths: Vec<String> = (0..30).map(|i| format!("f{i:02}")).collect();
    let dir = temp_dir("page");
    for p in &paths {
        std::fs::write(dir.join(p), "x").unwrap();
    }
    let mut f = listed(&dir);
    f.page(1, 9);
    assert_eq!((f.selected, f.scroll), (9, 1));
    f.page(5, 9);
    assert_eq!((f.selected, f.scroll), (29, 21));
    f.page(-1, 9);
    assert_eq!(f.selected, 20);
    f.page(-9, 9);
    assert_eq!((f.selected, f.scroll), (0, 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn selection_stays_on_its_file_when_the_rescan_ends() {
    let dir = temp_dir("rescan");
    for i in 0..30 {
        std::fs::write(dir.join(format!("f{i:02}.rs")), "x").unwrap();
    }
    let listing = finish(&mut Finder::new(dir.clone(), None, || {}));
    // A file that sorts first arrives with the rescan: written before the
    // rescan starts, so a fast scan cannot miss it.
    std::fs::write(dir.join("f.rs"), "x").unwrap();
    let mut g = Finder::new(dir.clone(), Some(listing), || {});
    g.push("f");
    for _ in 0..5 {
        g.step(1, 10);
    }
    assert_eq!(g.selected, 5);
    let chosen = g.target(g.selected).unwrap();
    finish(&mut g);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(g.target(g.selected), Some(chosen));
    assert_eq!(g.selected, 6);
    assert!(g.scroll <= g.selected && g.selected < g.scroll + 10);
}

#[test]
fn spaces_typed_or_deleted_change_what_shows() {
    let dir = temp_dir("space");
    std::fs::write(dir.join("ab.rs"), "x").unwrap();
    let mut f = listed(&dir);
    f.push("ab");
    let rev = f.rev;
    f.push(" ");
    assert_eq!(f.query, "ab ");
    assert_ne!(f.rev, rev);
    let rev = f.rev;
    f.pop();
    assert_eq!(f.query, "ab");
    assert_ne!(f.rev, rev);
    let rev = f.rev;
    f.preedit = " ".into();
    f.refilter();
    assert_ne!(f.rev, rev);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn backspace_removes_a_whole_character() {
    let mut f = Finder::new(PathBuf::from("/nonexistent-nyx-finder"), Some((Arc::new(Index::default()), false)), || {});
    for (typed, left) in [("a👍🏽", "a"), ("b🇻🇳", "b"), ("ce\u{301}", "c"), ("d\r\n", "d"), ("é", "")] {
        f.query = typed.into();
        f.pop();
        assert_eq!(f.query, left, "{typed:?}");
    }
    f.pop();
    assert_eq!(f.query, "");
}

#[test]
fn a_capped_listing_stays_capped_when_opened_again() {
    let dir = temp_dir("capped");
    std::fs::write(dir.join("a.rs"), "x").unwrap();
    let mut index = Index::default();
    index.push("a.rs");
    let g = Finder::new(dir.clone(), Some((Arc::new(index), true)), || {});
    assert!(g.capped());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn text_search_waits_for_the_first_listing() {
    let dir = temp_dir("wait");
    for i in 0..50 {
        std::fs::write(dir.join(format!("f{i}.txt")), "needle\n").unwrap();
    }
    let mut f = Finder::new(dir.clone(), None, || {});
    f.set_mode(Mode::Text);
    f.push("needle");
    assert!(f.searching());
    f.push("(");
    f.toggle(|o| o.regex = true);
    assert!(f.text_error().is_some() && !f.searching());
    f.pop();
    finish(&mut f);
    let deadline = Instant::now() + Duration::from_secs(10);
    while f.searching() && Instant::now() < deadline {
        f.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(f.len(), 50);
    assert_eq!(f.text_files(), 50);
}

#[test]
fn untouched_selection_stays_on_the_best_match_while_the_scan_streams() {
    let dir = temp_dir("untouched");
    std::fs::create_dir_all(dir.join("zz")).unwrap();
    std::fs::write(dir.join("zz/mxaxixn.rs"), "x").unwrap();
    std::fs::write(dir.join("main.rs"), "x").unwrap();
    // The weak match is recent, so it is listed before the walk.
    let mut f = Finder::with_recent(dir.clone(), None, &["zz/mxaxixn.rs".into()], || {});
    f.push("main");
    finish(&mut f);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(f.path(0), Some("main.rs"), "the better match ranks first");
    assert_eq!(f.target(f.selected), Some(("main.rs".to_string(), None)), "Return opens the best match");
}

/// The same, step by step: paths arrive while a query is typed. The
/// selection stays on the best match until it is moved, then on its
/// file.
#[test]
fn the_selection_follows_its_file_only_once_moved() {
    let mut f = Finder::new(PathBuf::from("/nonexistent-nyx-finder"), Some((Arc::new(Index::default()), false)), || {});
    let arrive = |f: &mut Finder, p: &str| {
        Arc::make_mut(&mut f.index).push(p);
        f.refilter();
    };
    f.push("main");
    arrive(&mut f, "zz/mxaxixn.rs");
    assert_eq!(f.path(f.selected), Some("zz/mxaxixn.rs"));
    arrive(&mut f, "main.rs");
    assert_eq!((f.selected, f.path(0)), (0, Some("main.rs")));
    f.step(1, 10);
    assert_eq!(f.path(f.selected), Some("zz/mxaxixn.rs"));
    arrive(&mut f, "src/main.rs");
    assert_eq!(f.path(f.selected), Some("zz/mxaxixn.rs"));
    // A new query starts over at the best match.
    f.push(".");
    arrive(&mut f, "main.c");
    assert_eq!(f.selected, 0);
}

/// After any run of typing, deleting and composing, the finder shows
/// exactly the best `LIMIT` of a from-scratch match of its listing
/// (recent bonus included), whether the listing came from a cache, a
/// first scan with recent files put first, or both.
#[test]
fn top_is_always_a_fresh_match_of_the_listing() {
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut rnd = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let names = ["main", "mod", "lib", "Read_me", "a-b", "x.y", "src", "Main", "dir", "ab", "Été", "été"];
    let exts = ["rs", "md", "txt", ""];
    for round in 0..6 {
        let dir = temp_dir(&format!("prop-{round}"));
        let mut made = Vec::new();
        for _ in 0..(40 + rnd(400)) {
            let depth = rnd(3);
            let mut p = String::new();
            for _ in 0..depth {
                p.push_str(names[rnd(names.len())]);
                p.push('/');
            }
            p.push_str(names[rnd(names.len())]);
            let e = exts[rnd(exts.len())];
            if !e.is_empty() {
                p.push('.');
                p.push_str(e);
            }
            if let Some(parent) = Path::new(&p).parent() {
                let _ = std::fs::create_dir_all(dir.join(parent));
            }
            if std::fs::write(dir.join(&p), "x").is_ok() {
                made.push(p);
            }
        }
        std::fs::write(dir.join(".gitignore"), "*.txt\n").unwrap();
        let mut recent: Vec<String> = Vec::new();
        for _ in 0..rnd(12) {
            let r = if rnd(3) == 0 { format!("gone{}.rs", rnd(5)) } else { made[rnd(made.len())].clone() };
            recent.push(r);
        }
        let cached = if rnd(2) == 0 { Some(finish(&mut Finder::new(dir.clone(), None, || {}))) } else { None };
        let mut f = Finder::with_recent(dir.clone(), cached, &recent, || {});
        let unique = unique(&recent);
        let alphabet: Vec<char> = "mainrsdlb/._ M-éxÉ".chars().collect();
        for step in 0..120 {
            match rnd(6) {
                0..=2 => f.push(&alphabet[rnd(alphabet.len())].to_string()),
                3 => f.pop(),
                4 => {
                    f.preedit = alphabet[rnd(alphabet.len())].to_string();
                    f.refilter();
                }
                _ => {
                    f.preedit.clear();
                    f.refilter();
                }
            }
            if step % 7 == 0 {
                f.poll();
            }
            let index = f.index();
            let query = Query::new(&f.text());
            let mut want = match_range(&query, index, 0..index.len());
            for h in &mut want {
                if let Some(r) = unique.iter().position(|p| p == index.path(h.index as usize)) {
                    h.score += if query.is_empty() { 1_000_000 - r as i32 } else { recent_bonus(r) };
                }
            }
            let want: Vec<&str> = best(index, &mut want, LIMIT).iter().map(|h| index.path(h.index as usize)).collect();
            let got: Vec<&str> = f.top.iter().map(|h| index.path(h.index as usize)).collect();
            assert_eq!(got, want, "round {round} step {step} query {:?}", f.text());
            assert_eq!(f.matched(), match_range(&query, index, 0..index.len()).len());
            assert!(f.top.is_empty() || f.selected < f.top.len());
            if !f.moved {
                assert_eq!(f.selected, 0, "round {round} step {step}");
            }
        }
        if f.scanning() {
            finish(&mut f);
        }
        let paths: Vec<&str> = (0..f.index().len()).map(|i| f.index().path(i)).collect();
        let set: HashSet<&str> = paths.iter().copied().collect();
        assert_eq!(set.len(), paths.len(), "round {round}: a path listed twice");
        assert!(paths.iter().all(|p| !p.ends_with(".txt") && !p.starts_with("gone")), "round {round}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Text mode on a root that cannot be listed still ends its search:
/// "searching…" does not stay.
#[test]
fn text_search_ends_when_the_root_cannot_be_listed() {
    let mut f = Finder::with_recent(PathBuf::from("/nonexistent-nyx-finder-root"), None, &["a.rs".into()], || {});
    f.set_mode(Mode::Text);
    f.push("needle");
    assert!(f.searching());
    let deadline = Instant::now() + Duration::from_secs(10);
    while f.searching() && Instant::now() < deadline {
        f.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!f.searching());
    assert_eq!(f.len(), 0);
}
