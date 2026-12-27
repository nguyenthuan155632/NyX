use super::*;

#[test]
fn a_count_is_read_off_the_summary_of_a_known_runner() {
    for (output, result) in [
        ("running 2 tests\ntest a ... ok\n\ntest result: ok. 25 passed; 0 failed; 0 ignored; 0 measured\n", Some("25 passed")),
        ("test result: ok. 3 passed; 0 failed;\n\ntest result: FAILED. 4 passed; 2 failed; 0 ignored\n", Some("2 failed")),
        ("test result: ok. 3 passed; 0 failed;\ntest result: ok. 4 passed; 0 failed;\n", Some("7 passed")),
        ("collected 26 items\n\n===== 1 failed, 25 passed in 0.52s =====\n", Some("1 failed")),
        ("============ 25 passed in 1.20s ============", Some("25 passed")),
        ("=== 2 errors in 0.10s ===", Some("2 failed")),
        ("Tests:       1 failed, 25 passed, 26 total\nTime:        2.1 s", Some("1 failed")),
        ("Tests:       25 passed, 25 total", Some("25 passed")),
        (" Test Files  1 passed (1)\n      Tests  25 passed (25)\n", Some("25 passed")),
        (" Tests  2 failed | 25 passed (27)", Some("2 failed")),
        ("  25 passing (1s)\n  1 failing\n", Some("1 failed")),
        ("  25 passing (340ms)\n", Some("25 passed")),
    ] {
        assert_eq!(tests(output).as_deref(), result, "{output:?}");
    }
}

#[test]
fn a_number_that_only_looks_like_a_count_is_not_told() {
    for output in ["", "25 passed", "all 25 tests passed", "Tests: none", "ok  shop/auth 0.41s", "=== done ===", "3 files changed, 2 insertions(+)", "test result unknown", "passing the time"] {
        assert_eq!(tests(output), None, "{output:?}");
    }
    // The summary counts where the output ends, not somewhere before.
    let long = format!("test result: ok. 9 passed; 0 failed;\n{}", "x\n".repeat(LOOKED_AT));
    assert_eq!(tests(&long), None);
}

#[test]
fn a_command_ends_with_its_count_or_its_status() {
    assert_eq!(of_command("Tests:  25 passed, 25 total", Some(0)).as_deref(), Some("25 passed"));
    assert_eq!(of_command("no summary", Some(1)).as_deref(), Some("exit 1"));
    assert_eq!(of_command("no summary", Some(0)).as_deref(), Some("exit 0"));
    assert_eq!(of_command("no summary", None), None);
}

#[test]
fn an_output_is_cut_to_what_is_kept() {
    assert_eq!(excerpt("a\nb\n\n").as_deref(), Some("a\nb"));
    assert_eq!((excerpt(""), excerpt(" \n\n")), (None, None));
    let many: String = (0..100).map(|i| format!("line {i}\n")).collect();
    assert_eq!(excerpt(&many).map(|e| e.lines().count()), Some(limits::EXCERPT_LINES));
    assert!(excerpt(&many).is_some_and(|e| e.ends_with("line 99")));
    assert!(excerpt(&"é".repeat(limits::EXCERPT)).is_some_and(|e| e.len() <= limits::EXCERPT));

    assert_eq!(output("short"), "short");
    let long = format!("start{}end", "é".repeat(limits::OUTPUT));
    let kept = output(&long);
    assert!(kept.len() <= limits::OUTPUT + CUT.len() + 2 && kept.starts_with("start") && kept.ends_with("end") && kept.contains(CUT));

    let lines = vec!["+x"; limits::DIFF_LINES + 5];
    let kept = diff(lines.iter().copied());
    assert_eq!((kept.len(), kept.last().map(String::as_str)), (limits::DIFF_LINES + 1, Some(CUT)));
    let wide = "+".repeat(limits::DIFF_LINE * 2);
    assert!(diff([wide.as_str()].into_iter())[0].ends_with(CUT));
}

#[test]
fn the_lines_of_a_diff_are_counted() {
    let lines = ["--- a/x", "+++ b/x", "@@ -1 +1,2 @@", " same", "-old", "+new", "+more", "+++plus"];
    assert_eq!(counted(lines.into_iter(), true), (2, 1));
    // Without the names of files, a line of plus signs is a line that was added.
    assert_eq!(counted(["+++i;", "---i;", " x"].into_iter(), false), (1, 1));
}
