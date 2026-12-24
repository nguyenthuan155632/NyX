use super::*;
use std::path::Path;

#[test]
fn plain_paths() {
    assert_eq!(at("see src/main.rs now", "     ^"), [one("src/main.rs", None, None, "src/main.rs")]);
    assert_eq!(at("see src/main.rs now", "              ^"), [one("src/main.rs", None, None, "src/main.rs")]);
    assert_eq!(at("./x ../y ~/z /abs/p", "^"), [one("./x", None, None, "./x")]);
    assert_eq!(at("./x ../y ~/z /abs/p", "    ^"), [one("../y", None, None, "../y")]);
    assert_eq!(at("./x ../y ~/z /abs/p", "         ^"), [one("~/z", None, None, "~/z")]);
    assert_eq!(at("./x ../y ~/z /abs/p", "             ^"), [one("/abs/p", None, None, "/abs/p")]);
    assert_eq!(at("cd ..", "   ^"), [one("..", None, None, "..")]);
    assert_eq!(at("Makefile", "^"), [one("Makefile", None, None, "Makefile")]);
    assert_eq!(at("日本/ファイル.md", "^"), [one("日本/ファイル.md", None, None, "日本/ファイル.md")]);
    // Between words, and on words that cannot be paths.
    assert!(at("a  b", " ^").is_empty());
    assert!(at("--> 12", "^").is_empty());
    assert!(at("x 1234 y", "  ^").is_empty());
    assert!(at("https://example.com/a", "        ^").is_empty());
}

#[test]
fn lines_and_columns() {
    // Compilers and grep -n, with the message after.
    assert_eq!(at("src/a.rs:12: x", "^"), [one("src/a.rs:12", None, None, "src/a.rs:12"), one("src/a.rs", Some(12), None, "src/a.rs:12")]);
    assert_eq!(at("src/a.rs:12:5: error", "      ^")[1], one("src/a.rs", Some(12), Some(5), "src/a.rs:12:5"));
    // rustc.
    assert_eq!(at("  --> src/main.rs:12:5", "      ^")[1], one("src/main.rs", Some(12), Some(5), "src/main.rs:12:5"));
    // On the numbers themselves.
    assert_eq!(at("a.rs:12:5", "      ^")[1], one("a.rs", Some(12), Some(5), "a.rs:12:5"));
    // MSVC and TypeScript.
    assert_eq!(at("src/a.ts(12,5): error TS1", "^"), [one("src/a.ts", Some(12), Some(5), "src/a.ts(12,5)")]);
    assert_eq!(at("a.c(7) : warning", "^"), [one("a.c", Some(7), None, "a.c(7)")]);
    assert_eq!(at("src/a.ts(12,5): error", "          ^"), [one("src/a.ts", Some(12), Some(5), "src/a.ts(12,5)")]);
    // Python.
    assert_eq!(
        at(r#"  File "/x/my app.py", line 12, in f"#, "         ^")[0],
        one("/x/my app.py", Some(12), None, "/x/my app.py")
    );
    // Node stack frames.
    assert_eq!(at("    at f (/x/a.js:3:9)", "          ^")[1], one("/x/a.js", Some(3), Some(9), "/x/a.js:3:9"));
    assert_eq!(at("    at /x/a.js:3:9", "       ^")[1], one("/x/a.js", Some(3), Some(9), "/x/a.js:3:9"));
}

#[test]
fn wrapping_and_trailing_punctuation() {
    for (text, mark) in [
        ("(src/a.rs)", " ^"),
        ("[src/a.rs]", " ^"),
        ("<src/a.rs>", " ^"),
        ("'src/a.rs'", " ^"),
        ("\"src/a.rs\"", " ^"),
        ("`src/a.rs`", " ^"),
        ("see src/a.rs.", "    ^"),
        ("see src/a.rs,", "    ^"),
        ("see src/a.rs;", "    ^"),
        ("see src/a.rs:", "    ^"),
    ] {
        assert_eq!(at(text, mark), [one("src/a.rs", None, None, "src/a.rs")], "{text}");
    }
    // The dot of the name stays.
    assert_eq!(at("foo.rs", "^"), [one("foo.rs", None, None, "foo.rs")]);
    assert_eq!(at("in x/. now", "   ^"), [one("x/.", None, None, "x/.")]);
}

#[test]
fn spaces_when_quoted_or_escaped() {
    // The word under the pointer is tried too, after.
    assert_eq!(
        at(r#"open "my file.txt" now"#, "         ^"),
        [one("my file.txt", None, None, "my file.txt"), one("file.txt", None, None, "file.txt")]
    );
    assert_eq!(at("open 'a b/c d.rs':3 x", "      ^")[0], one("a b/c d.rs", Some(3), None, "a b/c d.rs"));
    assert_eq!(at(r"ls my\ file.txt x", "      ^"), [one("my file.txt", None, None, r"my\ file.txt")]);
    assert_eq!(at(r"ls my\ file.txt x", "^").len(), 1);
    // An apostrophe in prose does not hide the word.
    assert_eq!(at("don't src/a.rs now", "      ^").last().unwrap(), &one("src/a.rs", None, None, "src/a.rs"));
}

#[test]
fn git_diff_prefixes() {
    assert_eq!(
        at("--- a/src/main.rs", "    ^"),
        [one("a/src/main.rs", None, None, "a/src/main.rs"), one("src/main.rs", None, None, "a/src/main.rs")]
    );
    assert_eq!(
        at("diff --git a/x.rs b/x.rs", "                  ^"),
        [one("b/x.rs", None, None, "b/x.rs"), one("x.rs", None, None, "b/x.rs")]
    );
}

#[test]
fn resolving() {
    let cwd = Path::new("/w");
    let home = Path::new("/Users/me");
    assert_eq!(resolve("a/b", Some(cwd), Some(home)), Some("/w/a/b".into()));
    assert_eq!(resolve("../b", Some(cwd), Some(home)), Some("/w/../b".into()));
    assert_eq!(resolve("/a", None, None), Some("/a".into()));
    assert_eq!(resolve("~/a", Some(cwd), Some(home)), Some("/Users/me/a".into()));
    assert_eq!(resolve("~", Some(cwd), Some(home)), Some("/Users/me".into()));
    assert_eq!(resolve("~other/a", Some(cwd), Some(home)), None);
    assert_eq!(resolve("a", None, Some(home)), None);
}

/// Plain words, digits, path punctuation, quotes, brackets, escapes,
/// combining and wide characters, controls.
const ALPHABET: &[char] = &[
    'a', 'b', 'Z', '0', '1', '9', '/', '.', ':', ':', '(', ')', ',', ' ', '\t', '\\', '"', '\'', '`', '[', ']', '<', '>',
    '~', '-', '=', '\u{301}', '日', '😀', '\u{200d}', '\0', '\x1b', '\n', '+', '$', '@', '#', 'é', '\u{FFFD}',
];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[(self.next() % xs.len() as u64) as usize]
    }
}

/// Every candidate anywhere in `text` is a path to ask about whose
/// underline is in the text, under the pointer (or the quote or
/// trailing punctuation it is on).
fn check(text: &[char]) {
    let s: String = text.iter().collect();
    for at in 0..=text.len() + 1 {
        let Ok(out) = std::panic::catch_unwind(|| candidates(text, at)) else {
            panic!("candidates panicked on {s:?} at {at}");
        };
        for c in out {
            assert!(c.range.start < c.range.end && c.range.end <= text.len(), "range {:?} out of {s:?} at {at}", c.range);
            let near = c.range.contains(&at)
                || at >= c.range.end && text[c.range.end..=at].iter().all(|ch| ",;:!?.".contains(*ch))
                || at < text.len() && "\"'`".contains(text[at]) && (at + 1 == c.range.start || at == c.range.end);
            assert!(near, "at {at} outside {:?} of {s:?}: {c:?}", c.range);
            assert!(!c.path.is_empty());
        }
    }
}

#[test]
fn any_text_gives_sound_candidates() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..200_000 {
        let len = (rng.next() % 40) as usize;
        let text: Vec<char> = (0..len).map(|_| rng.pick(ALPHABET)).collect();
        check(&text);
    }
}

#[test]
fn long_and_odd_lines() {
    for s in [
        "a/".repeat(6000),
        ":".repeat(3000),
        "\"".repeat(5000),
        "x.rs:99999999999999999999999:1".into(),
        "x.rs(99999999999999999999999,5)".into(),
        "abc\\".into(),
        "\\".into(),
        "((((((a".into(),
        "a(1,".into(),
        "a(1, ".into(),
        "(1,2)".into(),
        "x(1,2)(3,4)".into(),
    ] {
        check(&chars(&s));
    }
}

#[test]
fn a_word_ending_in_a_backslash_at_the_end_of_the_line() {
    // C macros with their `\` at the right margin.
    for s in ["abc\\", "C:\\dir\\", "a\\\\", "x = a+b\\"] {
        let t = chars(s);
        for at in 0..t.len() {
            for c in candidates(&t, at) {
                assert!(c.range.end <= t.len(), "{s:?} at {at}: {c:?}");
            }
        }
    }
    assert_eq!(at("see abc\\", "    ^"), [one("abc", None, None, "abc\\")]);
}

#[test]
fn grep_output_glues_the_text_to_the_line() {
    assert_eq!(
        at("src/a.rs:12:let x = 1;", "^"),
        [one("src/a.rs:12:let", None, None, "src/a.rs:12:let"), one("src/a.rs", Some(12), None, "src/a.rs:12")]
    );
    assert_eq!(at("src/a.rs:12:fn main() {", "  ^")[1], one("src/a.rs", Some(12), None, "src/a.rs:12"));
    assert_eq!(at("src/a.rs:12:5:let x", "         ^")[1], one("src/a.rs", Some(12), Some(5), "src/a.rs:12:5"));
    assert_eq!(at("src/a.rs:12:5x:y", "^")[1], one("src/a.rs", Some(12), None, "src/a.rs:12"));
    // Ruby.
    assert_eq!(at("\tfrom /x/a.rb:12:in 'm'", "      ^")[1], one("/x/a.rb", Some(12), None, "/x/a.rb:12"));
    assert_eq!(at("\tfrom /x/a.rb:12:in `m'", "      ^")[1], one("/x/a.rb", Some(12), None, "/x/a.rb:12"));
    // On the matched text after it: that is not the path.
    assert_eq!(at("src/a.rs:12:let x", "            ^"), [one("src/a.rs:12:let", None, None, "src/a.rs:12:let")]);
}

#[test]
fn parentheses_in_a_name() {
    for mark in ["      ^", "        ^", "          ^", "             ^"] {
        assert_eq!(at("saved foo(1).txt now", mark), [one("foo(1).txt", None, None, "foo(1).txt")], "{mark}");
    }
    assert_eq!(at("(foo(1).txt)", " ^"), [one("foo(1).txt", None, None, "foo(1).txt")]);
    assert_eq!(at("foo(1).txt:3", "^")[1], one("foo(1).txt", Some(3), None, "foo(1).txt:3"));
    // A location goes on to the end of the word, a delimiter or a colon.
    assert_eq!(at("a.c(7), b.c(8)", "^"), [one("a.c", Some(7), None, "a.c(7)")]);
    assert_eq!(at("x a.c(7).", "  ^"), [one("a.c", Some(7), None, "a.c(7)")]);
    // Java stack frames.
    assert_eq!(at("\tat com.x.Foo.bar(Foo.java:12)", "                  ^")[1], one("Foo.java", Some(12), None, "Foo.java:12"));
}

#[test]
fn numbers_in_parentheses_that_are_no_location() {
    assert!(at("README(3 days)", "       ^").is_empty());
    assert!(at("foo(90", "    ^").is_empty());
    assert!(at("foo(90,", "    ^").is_empty());
    assert_eq!(at("README(3 days)", "^"), [one("README", None, None, "README")]);
    // On the numbers of a location: the path before it.
    assert_eq!(at("a.ts(12,5): x", "      ^"), [one("a.ts", Some(12), Some(5), "a.ts(12,5)")]);
}

#[test]
fn names_glued_to_text_and_lines_written_after() {
    let has = |text: &str, at: usize, want: &str| candidates(&chars(text), at).iter().any(|c| c.path == want);
    // `grep -r`, `git grep` and `rg` without line numbers; the whole
    // word first.
    assert!(has("src/main.rs:fn main() {", 2, "src/main.rs"), "grep -r");
    assert_eq!(
        at("src/main.rs:fn main() {", "  ^"),
        [one("src/main.rs:fn", None, None, "src/main.rs:fn"), one("src/main.rs", None, None, "src/main.rs")]
    );
    assert!(has("FAILED tests/test_a.py::test_one - assert 1 == 2", 9, "tests/test_a.py"), "pytest");
    // On the text after the colon: not the name.
    assert!(!has("src/main.rs:fn main() {", 13, "src/main.rs"));
    // Not the scheme of a URL.
    assert!(at("https://example.com/a", " ^").is_empty());
    // `file://` URLs, with a line and column (Kotlin, Gradle, Vitest).
    assert_eq!(
        at("e: file:///Users/u/p/Main.kt:12:5 Unresolved", "         ^")[1],
        one("/Users/u/p/Main.kt", Some(12), Some(5), "file:///Users/u/p/Main.kt:12:5")
    );
    assert_eq!(at("see file://localhost/a%20b/c.txt", "     ^"), [one("/a b/c.txt", None, None, "file://localhost/a%20b/c.txt")]);
    // Kotlin's old `path: (12, 5)`.
    assert_eq!(at("e: /p/Main.kt: (12, 5): error", "   ^"), [one("/p/Main.kt", Some(12), Some(5), "/p/Main.kt: (12, 5)")]);
    // webpack.
    assert_eq!(at("ERROR in ./src/index.js 12:5-18", "         ^"), [one("./src/index.js", Some(12), Some(5), "./src/index.js 12:5")]);
    assert_eq!(at("Dec 20 18:44 main", "^"), [one("Dec", None, None, "Dec")]);
    // Perl, ShellCheck, bash.
    assert_eq!(at("Died at script.pl line 12.", "        ^"), [one("script.pl", Some(12), None, "script.pl line 12")]);
    assert_eq!(at("In x.sh line 3:", "   ^"), [one("x.sh", Some(3), None, "x.sh line 3")]);
    assert_eq!(at("./x.sh: line 7: foo: command not found", "^"), [one("./x.sh", Some(7), None, "./x.sh: line 7")]);
}

#[test]
fn tool_output_corpus() {
    type Case<'a> = (&'a str, &'a str, &'a str, Option<usize>, Option<usize>);
    let cases: &[Case] = &[
        ("rustc", "  --> src/main.rs:12:5", "src/main.rs", Some(12), Some(5)),
        ("gcc", "src/foo.c:12:5: error: expected ';' before 'return'", "src/foo.c", Some(12), Some(5)),
        ("gcc-incl", "In file included from include/a.h:3,", "include/a.h", Some(3), None),
        ("tsc", "src/app.ts(12,5): error TS2304: Cannot find name 'x'.", "src/app.ts", Some(12), Some(5)),
        ("tsc-pretty", "src/app.ts:12:5 - error TS2304", "src/app.ts", Some(12), Some(5)),
        ("eslint", "/home/u/p/src/app.js", "/home/u/p/src/app.js", None, None),
        ("pytest", "tests/test_a.py:12: AssertionError", "tests/test_a.py", Some(12), None),
        ("go", "./main.go:12:5: undefined: x", "./main.go", Some(12), Some(5)),
        ("gotest", "    main_test.go:12: expected 1", "main_test.go", Some(12), None),
        ("java", "\tat com.example.Foo.bar(Foo.java:12)", "Foo.java", Some(12), None),
        ("javac", "src/main/java/Foo.java:12: error: cannot find symbol", "src/main/java/Foo.java", Some(12), None),
        ("ruby", "app/models/user.rb:12:in `save': boom", "app/models/user.rb", Some(12), None),
        ("rspec", "rspec ./spec/user_spec.rb:12 # User saves", "./spec/user_spec.rb", Some(12), None),
        ("rg", "src/main.rs:12:fn main() {", "src/main.rs", Some(12), None),
        ("rg-col", "src/main.rs:12:5:fn main() {", "src/main.rs", Some(12), Some(5)),
        ("git", "\tmodified:   src/main.rs", "src/main.rs", None, None),
        ("git-stat", " src/main.rs | 12 ++++--", "src/main.rs", None, None),
        ("ls", "-rw-r--r--  1 u  staff  12 Dec 20 18:44 main.rs", "main.rs", None, None),
        ("make", "make: *** [Makefile:12: all] Error 1", "Makefile", Some(12), None),
        ("make-dir", "make[1]: Entering directory '/home/u/p/sub'", "/home/u/p/sub", None, None),
        ("cmake", "CMake Error at CMakeLists.txt:12 (add_executable):", "CMakeLists.txt", Some(12), None),
        ("jest", "    at Object.<anonymous> (src/app.test.js:12:5)", "src/app.test.js", Some(12), Some(5)),
        ("mocha", "      at Context.<anonymous> (test/a.spec.js:12:5)", "test/a.spec.js", Some(12), Some(5)),
        ("phpunit", "/home/u/p/tests/FooTest.php:12", "/home/u/p/tests/FooTest.php", Some(12), None),
        ("swift", "/Users/u/p/Sources/App/main.swift:12:5: error: x", "/Users/u/p/Sources/App/main.swift", Some(12), Some(5)),
        ("dotnet", "Program.cs(12,5): error CS0103: x [/Users/u/p/App.csproj]", "Program.cs", Some(12), Some(5)),
        ("python", "  File \"/Users/u/p/app.py\", line 12, in <module>", "/Users/u/p/app.py", Some(12), None),
        ("lua", "lua: main.lua:12: attempt to call a nil value", "main.lua", Some(12), None),
        ("elixir", "    (app 0.1.0) lib/app.ex:12: App.f/0", "lib/app.ex", Some(12), None),
        ("zig", "src/main.zig:12:5: error: use of undeclared identifier", "src/main.zig", Some(12), Some(5)),
        ("grep-r", "src/main.rs:fn main() {", "src/main.rs", None, None),
        ("pytest-id", "tests/test_a.py::test_one PASSED", "tests/test_a.py", None, None),
        ("kotlin", "e: file:///Users/u/p/Main.kt:12:5 Unresolved reference", "/Users/u/p/Main.kt", Some(12), Some(5)),
        ("kotlin-old", "e: /Users/u/p/Main.kt: (12, 5): Unresolved reference", "/Users/u/p/Main.kt", Some(12), Some(5)),
        ("webpack", "ERROR in ./src/index.js 12:5-18", "./src/index.js", Some(12), Some(5)),
        ("perl", "Died at script.pl line 12.", "script.pl", Some(12), None),
        ("shellcheck", "In deploy.sh line 3:", "deploy.sh", Some(3), None),
        ("bash", "./deploy.sh: line 3: foo: command not found", "./deploy.sh", Some(3), None),
    ];
    for &(tool, text, path, line, col) in cases {
        let t = chars(text);
        let found = (0..t.len()).any(|at| candidates(&t, at).iter().any(|c| c.path == path && c.line == line && c.col == col));
        assert!(found, "{tool}: {text:?} never gives {path} {line:?} {col:?}");
        check(&t);
    }
}
