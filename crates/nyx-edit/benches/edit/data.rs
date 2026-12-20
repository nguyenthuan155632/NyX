//! Deterministic bench inputs, generated on demand into a directory.
//!
//! Every input comes from a fixed xorshift seed, so the same name always
//! gives the same bytes.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// xorshift64*.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len())]
    }
}

/// One input: a short name, the file name it is written as (the extension
/// picks the language) and its approximate size.
pub struct Input {
    pub name: &'static str,
    pub file: &'static str,
    pub what: &'static str,
}

pub const INPUTS: &[Input] = &[
    Input { name: "small", file: "small.rs", what: "300-line Rust source" },
    Input { name: "rs1m", file: "one.rs", what: "1 MB Rust-like source" },
    Input { name: "rs10m", file: "ten.rs", what: "10 MB Rust-like source" },
    Input { name: "rs100m", file: "hundred.rs", what: "100 MB Rust-like source" },
    Input { name: "log50m", file: "app.log", what: "50 MB log" },
    Input { name: "min5m", file: "bundle.min.js", what: "5 MB single line (minified JS)" },
    Input { name: "md200k", file: "notes.md", what: "200k-line Markdown (wraps)" },
    Input { name: "cjk", file: "cjk.txt", what: "2 MB CJK and emoji text (wraps)" },
    Input { name: "csv5k", file: "rows5k.csv", what: "CSV 5,000 rows x 12 short columns" },
    Input { name: "csv5k-txt", file: "rows5k.txt", what: "the same bytes as csv5k, as .txt" },
    Input { name: "csv5k-rs", file: "rows5k.rs", what: "Rust-like source of csv5k's size" },
    Input { name: "csv60k", file: "rows60k.csv", what: "CSV 60,000 rows x 12 columns (~4 MB: coloured)" },
    Input { name: "csv200k", file: "rows200k.csv", what: "CSV 200,000 rows x 30 columns" },
    Input { name: "csv200k-txt", file: "rows200k.txt", what: "the same bytes as csv200k, as .txt" },
    Input { name: "csvwide", file: "wide.csv", what: "CSV 2,000 rows x 400 columns, quoted text, 5-50 KB lines" },
    Input { name: "csvwide-txt", file: "wide.txt", what: "the same bytes as csvwide, as .txt" },
    Input { name: "csvlong", file: "long.csv", what: "small CSV (300 rows) with a few 20-200 KB lines" },
    Input { name: "csvlong-txt", file: "long.txt", what: "the same bytes as csvlong, as .txt" },
];

pub fn input(name: &str) -> &'static Input {
    INPUTS.iter().find(|i| i.name == name).unwrap_or_else(|| panic!("no input {name}"))
}

const IDENTS: &[&str] = &[
    "value", "count", "buffer", "rope", "line", "index", "state", "config", "result", "items", "offset", "cursor",
    "width", "height", "layout", "span", "style", "text", "path", "handle", "reader", "writer", "token", "entry",
];
const TYPES: &[&str] =
    &["usize", "u32", "String", "Vec<u8>", "Option<usize>", "&str", "Rope", "Layout", "Result<(), Error>", "bool"];
const CALLS: &[&str] =
    &["compute", "parse", "render", "update", "insert", "remove", "measure", "flush", "resolve", "lookup"];

/// The rare string a find looks for: a few times in the whole file.
pub const RARE: &str = "zqxjvault";

fn ident(r: &mut Rng) -> String {
    let a = r.pick(IDENTS);
    match r.below(3) {
        0 => a.to_string(),
        1 => format!("{a}_{}", r.pick(IDENTS)),
        _ => format!("{a}{}", r.below(100)),
    }
}

/// Rust-like source of about `bytes` bytes, realistic line lengths (mean
/// about 30 bytes, blank lines, a long line now and then).
pub fn rust_like(bytes: usize, seed: u64) -> String {
    let mut r = Rng::new(seed);
    let mut s = String::with_capacity(bytes + 256);
    let mut n = 0usize;
    while s.len() < bytes {
        n += 1;
        let _ = writeln!(s, "/// Does the {} thing for {}.", r.pick(CALLS), r.pick(IDENTS));
        let _ = writeln!(s, "pub fn {}_{}(&mut self, {}: {}) -> {} {{", r.pick(CALLS), ident(&mut r), ident(&mut r), r.pick(TYPES), r.pick(TYPES));
        let body = 3 + r.below(14);
        let mut depth = 1;
        for _ in 0..body {
            let ind = "    ".repeat(depth);
            match r.below(12) {
                0 => {
                    let _ = writeln!(s, "{ind}if {} > {} {{", ident(&mut r), r.below(1000));
                    depth = (depth + 1).min(4);
                }
                1 if depth > 1 => {
                    depth -= 1;
                    let _ = writeln!(s, "{}}}", "    ".repeat(depth));
                }
                2 => {
                    let _ = writeln!(s, "{ind}// {} the {} before {} it", r.pick(CALLS), r.pick(IDENTS), r.pick(CALLS));
                }
                3 => s.push('\n'),
                4 => {
                    let _ = writeln!(s, "{ind}let {} = format!(\"{{}} {} {{}}\", {}, {});", ident(&mut r), r.pick(IDENTS), ident(&mut r), ident(&mut r));
                }
                5 => {
                    let _ = writeln!(s, "{ind}self.{}.{}({}, &{}[{}..]);", r.pick(IDENTS), r.pick(CALLS), ident(&mut r), ident(&mut r), r.below(64));
                }
                6 if r.below(8) == 0 => {
                    // A long line: a chained call.
                    let mut l = format!("{ind}let {} = {}", ident(&mut r), ident(&mut r));
                    for _ in 0..(4 + r.below(8)) {
                        let _ = write!(l, ".{}(|x| x.{} + {})", r.pick(CALLS), r.pick(IDENTS), r.below(99));
                    }
                    let _ = writeln!(s, "{l};");
                }
                _ => {
                    let _ = writeln!(s, "{ind}let {}: {} = {}({}, {});", ident(&mut r), r.pick(TYPES), r.pick(CALLS), ident(&mut r), r.below(4096));
                }
            }
        }
        if n % 20_000 == 7 {
            let _ = writeln!(s, "    let marker = \"{RARE}\";");
        }
        while depth > 1 {
            depth -= 1;
            let _ = writeln!(s, "{}}}", "    ".repeat(depth));
        }
        s.push_str("}\n\n");
    }
    s
}

/// A server log of about `bytes` bytes.
pub fn log(bytes: usize, seed: u64) -> String {
    let mut r = Rng::new(seed);
    let mut s = String::with_capacity(bytes + 256);
    let levels = ["INFO", "INFO", "INFO", "DEBUG", "WARN", "ERROR"];
    let mut t = 0u64;
    let mut n = 0usize;
    while s.len() < bytes {
        n += 1;
        t += r.below(900) as u64;
        let (h, m, sec, ms) = ((t / 3_600_000) % 24, (t / 60_000) % 60, (t / 1000) % 60, t % 1000);
        let _ = write!(
            s,
            "2026-12-20T{h:02}:{m:02}:{sec:02}.{ms:03}Z {:5} [worker-{}] {} request id={:016x} path=/api/v1/{}/{} status={} took={}ms",
            r.pick(&levels),
            r.below(16),
            r.pick(CALLS),
            r.next(),
            r.pick(IDENTS),
            r.below(100_000),
            [200, 200, 200, 201, 304, 404, 500][r.below(7)],
            r.below(2000)
        );
        if r.below(10) == 0 {
            let _ = write!(s, " error=\"{} failed: {} not found in {}\"", r.pick(CALLS), r.pick(IDENTS), r.pick(IDENTS));
        }
        if n % 50_000 == 3 {
            s.push_str(" note=");
            s.push_str(RARE);
        }
        s.push('\n');
    }
    s
}

/// One line of minified JavaScript, `bytes` long.
pub fn minified(bytes: usize, seed: u64) -> String {
    let mut r = Rng::new(seed);
    let mut s = String::with_capacity(bytes + 256);
    let names = ["a", "b", "c", "e", "t", "n", "r", "i", "o", "s", "u", "l"];
    while s.len() < bytes {
        match r.below(6) {
            0 => {
                let _ = write!(s, "function {}({},{}){{return {}.{}({})}}", r.pick(&names), r.pick(&names), r.pick(&names), r.pick(&names), r.pick(CALLS), r.pick(&names));
            }
            1 => {
                let _ = write!(s, "var {}={}||{{}};", r.pick(&names), r.pick(&names));
            }
            2 => {
                let _ = write!(s, "\"{}\"===typeof {}&&({}={});", r.pick(IDENTS), r.pick(&names), r.pick(&names), r.below(1000));
            }
            3 => {
                let _ = write!(s, "for(var i=0;i<{}.length;i++){}.push({}[i]);", r.pick(&names), r.pick(&names), r.pick(&names));
            }
            4 => {
                let _ = write!(s, "{}.{}=function(){{return this.{}}};", r.pick(&names), r.pick(IDENTS), r.pick(IDENTS));
            }
            _ => {
                let _ = write!(s, "if({}){{{}({},{})}}else{{{}=null}}", r.pick(&names), r.pick(CALLS), r.pick(&names), r.below(99), r.pick(&names));
            }
        }
    }
    s.truncate(bytes);
    s.push('\n');
    s
}

/// Markdown of `lines` lines: headings, prose paragraphs (long lines that
/// wrap), lists and code blocks.
pub fn markdown(lines: usize, seed: u64) -> String {
    let mut r = Rng::new(seed);
    let words = [
        "the", "editor", "draws", "every", "row", "that", "changed", "since", "last", "frame", "and", "a", "terminal",
        "keeps", "what", "it", "showed", "before", "so", "typing", "stays", "fast", "even", "in", "large", "files",
    ];
    let mut s = String::new();
    let mut n = 0;
    while n < lines {
        match r.below(10) {
            0 => {
                let _ = writeln!(s, "## {} {}", r.pick(&words), r.pick(&words));
                n += 1;
            }
            1 | 2 => {
                let _ = writeln!(s, "- {} {} **{}** {}", r.pick(&words), r.pick(&words), r.pick(&words), r.pick(&words));
                n += 1;
            }
            3 => {
                s.push_str("```rust\n");
                let _ = writeln!(s, "let {} = {}({});", ident(&mut r), r.pick(CALLS), r.below(10));
                s.push_str("```\n");
                n += 3;
            }
            4 => {
                s.push('\n');
                n += 1;
            }
            _ => {
                // A paragraph line, 60 to 400 bytes: wraps in 120 columns.
                let target = 60 + r.below(340);
                let mut l = String::new();
                while l.len() < target {
                    l.push_str(r.pick(&words));
                    l.push(' ');
                }
                if r.below(4) == 0 {
                    l.push_str("`code` and [a link](https://example.com/x) ");
                }
                s.push_str(l.trim_end());
                s.push('\n');
                n += 1;
            }
        }
    }
    s
}

/// Text in Chinese, Japanese and Korean with emoji (ZWJ sequences, flags,
/// skin tones), about `bytes` bytes.
pub fn cjk(bytes: usize, seed: u64) -> String {
    let mut r = Rng::new(seed);
    let bits = [
        "编辑器", "绘制", "每一行", "日本語の", "テキスト", "한국어", "문장", "終端", "高速", "表示", "👩‍💻", "🇯🇵", "👍🏽", "🎉", "❤️",
        "e\u{301}", "漢字", "かな", "カナ", "ひらがな", "、", "。", " ", "abc", "🧑‍🤝‍🧑",
    ];
    let mut s = String::with_capacity(bytes + 256);
    while s.len() < bytes {
        let n = 5 + r.below(60);
        for _ in 0..n {
            s.push_str(r.pick(&bits));
        }
        s.push('\n');
    }
    s
}

/// CSV: `rows` rows of `cols` columns (a header first). With `wide`,
/// fields are quoted text of random length so lines run 5 to 50 KB; with
/// `long`, every 60th row has a field of 20 to 200 KB.
pub fn csv(rows: usize, cols: usize, seed: u64, wide: bool, long: bool) -> String {
    let mut r = Rng::new(seed);
    let mut s = String::new();
    let head: Vec<String> = (0..cols).map(|c| format!("col_{c}")).collect();
    s.push_str(&head.join(","));
    s.push('\n');
    let words = ["alpha", "beta", "gamma", "delta", "north", "south", "paid", "open", "closed", "item"];
    for row in 0..rows {
        let budget = if wide { 5_000 + r.below(45_000) } else { 0 };
        for c in 0..cols {
            if c > 0 {
                s.push(',');
            }
            if wide {
                let n = budget / cols;
                let mut f = String::from("\"");
                while f.len() < n {
                    f.push_str(r.pick(&words));
                    f.push(' ');
                }
                f.push('"');
                s.push_str(&f);
                continue;
            }
            if long && row % 60 == 30 && c == 3 {
                let n = 20_000 + r.below(180_000);
                s.push('"');
                let mut f = String::new();
                while f.len() < n {
                    f.push_str(r.pick(&words));
                    f.push(' ');
                }
                s.push_str(&f);
                s.push('"');
                continue;
            }
            match c % 4 {
                0 => {
                    let _ = write!(s, "{}", r.below(1_000_000));
                }
                1 => s.push_str(r.pick(&words)),
                2 => {
                    let _ = write!(s, "{}.{:02}", r.below(10_000), r.below(100));
                }
                _ => {
                    let _ = write!(s, "2026-{:02}-{:02}", 1 + r.below(12), 1 + r.below(28));
                }
            }
        }
        s.push('\n');
    }
    s
}

/// Writes input `name` into `dir` unless it is there already; its path.
pub fn ensure(dir: &Path, name: &str) -> PathBuf {
    let i = input(name);
    let path = dir.join(i.file);
    if path.exists() {
        return path;
    }
    std::fs::create_dir_all(dir).unwrap();
    let text = match name {
        "small" => {
            let s = rust_like(40_000, 3);
            s.lines().take(300).map(|l| format!("{l}\n")).collect()
        }
        "rs1m" => rust_like(1 << 20, 11),
        "rs10m" => rust_like(10 << 20, 12),
        "rs100m" => rust_like(100 << 20, 13),
        "log50m" => log(50 << 20, 14),
        "min5m" => minified(5 << 20, 15),
        "md200k" => markdown(200_000, 16),
        "cjk" => cjk(2 << 20, 17),
        "csv5k" => csv(5_000, 12, 21, false, false),
        "csv60k" => csv(60_000, 12, 26, false, false),
        "csv200k" => csv(200_000, 30, 22, false, false),
        "csvwide" => csv(2_000, 400, 23, true, false),
        "csvlong" => csv(300, 12, 24, false, true),
        n if n.ends_with("-txt") => {
            let src = ensure(dir, &n[..n.len() - 4]);
            std::fs::copy(&src, &path).unwrap();
            return path;
        }
        "csv5k-rs" => {
            let size = std::fs::metadata(ensure(dir, "csv5k")).unwrap().len() as usize;
            rust_like(size, 25)
        }
        _ => unreachable!(),
    };
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).unwrap();
    std::fs::rename(&tmp, &path).unwrap();
    path
}
