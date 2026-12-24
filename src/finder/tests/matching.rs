use super::*;

fn ranked(paths: &[&str], query: &str) -> Vec<String> {
    let index = index(paths);
    let q = Query::new(query);
    let mut hits = match_range(&q, &index, 0..index.len());
    best(&index, &mut hits, LIMIT).iter().map(|h| index.path(h.index as usize).to_string()).collect()
}

fn sc(query: &str, path: &str) -> Option<i32> {
    let name = path.rfind('/').map_or(0, |i| i + 1);
    score(&Query::new(query), path, name, &mut Scratch::default())
}

#[test]
fn index_packs_paths() {
    let i = index(&["a.rs", "src/main.rs", "x/y/z"]);
    assert_eq!(i.len(), 3);
    assert_eq!(i.path(0), "a.rs");
    assert_eq!(i.path(1), "src/main.rs");
    assert_eq!(&i.path(1)[i.name_start(1)..], "main.rs");
    assert_eq!(&i.path(2)[i.name_start(2)..], "z");
}

#[test]
fn file_name_beats_directory() {
    let r = ranked(&["src/domain/x.rs", "src/main.rs", "main/lib.rs"], "main");
    assert_eq!(r[0], "src/main.rs");
    assert_eq!(r.len(), 3);
    assert!(sc("main", "src/main.rs") > sc("main", "src/domain/x.rs"));
}

#[test]
fn subsequence_across_directories() {
    assert!(sc("sm", "src/main.rs").is_some());
    assert_eq!(ranked(&["src/main.rs", "docs/guide.txt"], "sm"), ["src/main.rs"]);
    assert!(sc("xyz", "src/main.rs").is_none());
    assert!(sc("mainx", "src/main.rs").is_none());
}

#[test]
fn boundaries_and_runs_score_higher() {
    // Start of a segment beats the middle of a word.
    assert!(sc("r", "src/render.rs") > sc("r", "src/xr.rs"));
    // camelCase humps.
    assert!(sc("fb", "src/FooBar.rs") > sc("fb", "src/foobar.rs"));
    // After `_`, `-` and `.`.
    assert!(sc("b", "a_b") > sc("b", "ab"));
    assert!(sc("b", "a-b") > sc("b", "ab"));
    // A run beats a scattered match.
    assert!(sc("abc", "xabcx") > sc("abc", "xaxbxcx"));
    let r = ranked(&["crates/nyx-vt/src/term.rs", "src/terminal.rs"], "terminal");
    assert_eq!(r[0], "src/terminal.rs");
}

#[test]
fn case_is_ignored_but_preferred() {
    assert!(sc("readme", "README.md").is_some());
    assert!(sc("README", "README.md").is_some());
    assert!(sc("Readme", "README.md").is_some());
    // A class name finds the file named after it in snake case.
    assert!(sc("DatacheckScript", "app/models/datacheck_script.rb").is_some());
    let r = ranked(&["app/models/datacheck.rb", "app/models/datacheck_script.rb"], "DatacheckScript");
    assert_eq!(r, ["app/models/datacheck_script.rb"]);
    // The same letters in the typed case come first.
    assert_eq!(ranked(&["makefile", "Makefile"], "Make"), ["Makefile", "makefile"]);
    assert_eq!(ranked(&["Makefile", "makefile"], "make"), ["Makefile", "makefile"]);
}

#[test]
fn slash_matches_the_path() {
    assert!(sc("src/m", "src/main.rs").is_some());
    assert!(sc("src/m", "srcmain.rs").is_none());
    // With a slash the name gets no extra weight.
    let r = ranked(&["docs/src.md", "src/docs.md"], "src/");
    assert_eq!(r, ["src/docs.md"]);
    let r = ranked(&["a/main/b.rs", "main.rs"], "main/");
    assert_eq!(r, ["a/main/b.rs"]);
}

#[test]
fn spaces_are_ignored() {
    assert_eq!(sc("ma in", "main.rs"), sc("main", "main.rs"));
}

#[test]
fn positions_are_the_scored_ones() {
    let q = Query::new("main");
    assert_eq!(positions(&q, "src/main.rs", 4), vec![4, 5, 6, 7]);
    let q = Query::new("sm");
    assert_eq!(positions(&q, "src/main.rs", 4), vec![0, 4]);
    // The trace finds the same best as the score.
    for (query, path) in [("ab", "a/xab/ab"), ("rs", "src/render.rs"), ("fb", "x/FooBar/foo_bar")] {
        let q = Query::new(query);
        let name = path.rfind('/').map_or(0, |i| i + 1);
        let pos = positions(&q, path, name);
        assert_eq!(pos.len(), q.len(), "{query} {path}");
        assert!(pos.windows(2).all(|w| w[0] < w[1]));
        for (k, &p) in pos.iter().enumerate() {
            assert_eq!(q.bytes[k], path.as_bytes()[p].to_ascii_lowercase());
        }
    }
    assert!(positions(&Query::new("zz"), "src/main.rs", 4).is_empty());
}

#[test]
fn empty_query_lists_shortest_first() {
    let r = ranked(&["b/long/path.rs", "z.rs", "a.rs", "c/d.rs"], "");
    assert_eq!(r, ["a.rs", "z.rs", "c/d.rs", "b/long/path.rs"]);
}

#[test]
fn best_keeps_the_limit_in_order() {
    let paths: Vec<String> = (0..1000).map(|i| format!("dir{}/file{i}.rs", i % 7)).collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    let index = index(&refs);
    let q = Query::new("file1");
    let mut hits = match_range(&q, &index, 0..index.len());
    let mut all = hits.clone();
    all.sort_by(|a, b| order(&index, a, b));
    let top = best(&index, &mut hits, 20);
    assert_eq!(top, all[..20]);
}

#[test]
fn parallel_match_finds_the_same() {
    let paths: Vec<String> = (0..PARALLEL_FROM * 2 + 7).map(|i| format!("d{}/f{i}.txt", i % 13)).collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    let index = index(&refs);
    let q = Query::new("d3f1");
    let mut par = match_range(&q, &index, 0..index.len());
    let mut one = Vec::new();
    let mut scratch = Scratch::default();
    for i in 0..index.len() {
        if let Some(score) = score(&q, index.path(i), index.name_start(i), &mut scratch) {
            one.push(Hit { score, index: i as u32 });
        }
    }
    par.sort_by_key(|h| h.index);
    assert_eq!(par, one);
}

#[test]
fn a_non_ascii_query_does_not_match_across_characters() {
    // "é" is C3 A9; "ã©" is C3 A3 C2 A9.
    assert_eq!(sc("é", "ã©.txt"), None);
    let q = Query::new("é");
    let pos = positions(&q, "ã©.txt", 0);
    assert!(pos.iter().all(|&p| "ã©.txt".is_char_boundary(p)), "{pos:?}");
    // Matches and highlights fall on whole characters.
    let path = "docs/ünïcode/résumé.md";
    let name = path.rfind('/').unwrap() + 1;
    let pos = positions(&Query::new("résumé"), path, name);
    assert_eq!(pos.iter().map(|&p| &path[p..p + path[p..].chars().next().unwrap().len_utf8()]).collect::<String>(), "résumé");
    assert!(pos.iter().all(|&p| p >= name));
    let pos = positions(&Query::new("ü/r"), path, name);
    assert_eq!(pos, [5, 14, 15]);
    // An ASCII query on a path that is not ASCII.
    assert_eq!(positions(&Query::new("rsm"), path, name), [15, 18, 24]);
}

#[test]
fn case_is_ignored_beyond_ascii() {
    assert!(sc("école", "École.md").is_some());
    assert!(sc("École", "école.md").is_some());
    assert!(sc("ÜBER", "über.txt").is_some());
    assert!(sc("straße", "STRASSE").is_none(), "simple folding only");
    // The case typed counts a little more here too.
    assert_eq!(ranked(&["école.md", "École.md"], "Éc"), ["École.md", "école.md"]);
}

/// Match times on a made-up tree of 500,000 paths, the most listed:
/// the median of 7 runs, on all threads and on one. Run with
/// `cargo test --release --bin nyx finder_speed -- --ignored --nocapture`.
#[test]
#[ignore]
fn finder_speed() {
    let dirs = ["src", "crates/nyx-vt/src", "crates/nyx-pty/src", "docs", "tests/fixtures", "vendor/winit/src/platform_impl/macos", "node_modules/@scope/package/lib", "assets/icons/dark"];
    let words = ["main", "render", "terminal", "finder", "config", "session", "parser", "window", "input", "status", "scene", "event"];
    let exts = ["rs", "md", "toml", "json", "ts", "png"];
    let mut index = Index::default();
    let mut k = 0usize;
    while index.len() < MAX_FILES {
        let d = dirs[k % dirs.len()];
        let w1 = words[(k / 7) % words.len()];
        let w2 = words[(k / 3) % words.len()];
        let e = exts[k % exts.len()];
        // A few names that are not ASCII, as in real trees.
        let accent = if k.is_multiple_of(50) { "_résumé" } else { "" };
        index.push(&format!("{d}/{w1}_{}/{w2}{accent}{k}.{e}", k % 97));
        k += 1;
    }
    let median = |mut t: Vec<f64>| {
        t.sort_by(f64::total_cmp);
        t[t.len() / 2]
    };
    for query in ["", "m", "main", "src/main", "rndr", "termcfg", "zzz", "ParserWindow", "résumé", "RÉSUMÉ"] {
        let q = Query::new(query);
        let (mut multi, mut single) = (Vec::new(), Vec::new());
        let mut n = 0;
        for _ in 0..7 {
            let start = Instant::now();
            let mut hits = match_range(&q, &index, 0..index.len());
            best(&index, &mut hits, LIMIT);
            multi.push(start.elapsed().as_secs_f64() * 1000.0);
            n = hits.len();
            let start = Instant::now();
            let mut scratch = Scratch::default();
            let one = (0..index.len()).filter(|&i| score(&q, index.path(i), index.name_start(i), &mut scratch).is_some()).count();
            single.push(start.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(one, n);
        }
        println!("{query:>14}: {n:>7} matches, with top {:>7.2} ms, one thread {:>7.2} ms", median(multi), median(single));
    }
}
