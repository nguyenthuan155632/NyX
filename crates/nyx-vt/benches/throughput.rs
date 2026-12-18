//! Parse throughput: nyx-vt against the crates.io alacritty_terminal 0.26.0,
//! in the same process, on the same bytes, fed in fixed-size chunks.
//!
//! cargo bench --bench throughput -- [--dir DIR] [--runs N] [--chunk BYTES]
//!     [--size COLSxLINES]... [--engine nyx|alacritty|both] [files...]
//!
//! The data directory can also be given with NYX_BENCH_DATA. Files default
//! to ascii color unicode seq cursor (`<name>.txt` in the directory).
//! Sizes default to 94x29 and 211x53; scrollback is 10,000 lines.

use std::path::PathBuf;
use std::time::Instant;

const SCROLLBACK: usize = 10_000;

struct Opts {
    dir: PathBuf,
    runs: usize,
    chunk: usize,
    sizes: Vec<(usize, usize)>,
    engines: Vec<&'static str>,
    files: Vec<String>,
}

fn opts() -> Opts {
    let mut o = Opts {
        dir: std::env::var_os("NYX_BENCH_DATA")
            .map(PathBuf::from)
            .unwrap_or_default(),
        runs: 7,
        chunk: 65536,
        sizes: Vec::new(),
        engines: vec!["nyx", "alacritty"],
        files: Vec::new(),
    };
    let mut args = std::env::args().skip(1).filter(|a| a != "--bench");
    while let Some(a) = args.next() {
        match a.as_str() {
            "--dir" => o.dir = PathBuf::from(args.next().expect("--dir DIR")),
            "--runs" => o.runs = args.next().and_then(|v| v.parse().ok()).expect("--runs N"),
            "--chunk" => o.chunk = args.next().and_then(|v| v.parse().ok()).expect("--chunk N"),
            "--size" => {
                let s = args.next().expect("--size COLSxLINES");
                let (c, l) = s.split_once('x').expect("--size COLSxLINES");
                o.sizes.push((c.parse().unwrap(), l.parse().unwrap()));
            }
            "--engine" => {
                o.engines = match args.next().as_deref() {
                    Some("nyx") => vec!["nyx"],
                    Some("alacritty") => vec!["alacritty"],
                    _ => vec!["nyx", "alacritty"],
                }
            }
            _ => o.files.push(a),
        }
    }
    if o.sizes.is_empty() {
        o.sizes = vec![(94, 29), (211, 53)];
    }
    if o.files.is_empty() {
        o.files = ["ascii", "color", "unicode", "seq", "cursor"]
            .map(String::from)
            .to_vec();
    }
    o
}

fn run_nyx(data: &[u8], chunk: usize, cols: usize, lines: usize) -> f64 {
    let config = nyx_vt::Config {
        scrollback: SCROLLBACK,
        ..Default::default()
    };
    let mut t = nyx_vt::Terminal::new(cols, lines, config);
    let start = Instant::now();
    for c in data.chunks(chunk) {
        t.advance(c);
        // A host drains these after every read.
        t.drain_events().for_each(drop);
        let _ = t.take_replies();
    }
    let secs = start.elapsed().as_secs_f64();
    std::hint::black_box(t.viewport_row(0).cells()[0]);
    secs
}

fn run_alacritty(data: &[u8], chunk: usize, cols: usize, lines: usize) -> f64 {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::test::TermSize;
    use alacritty_terminal::term::{Config, Term};
    use alacritty_terminal::vte::ansi::Processor;
    let config = Config {
        scrolling_history: SCROLLBACK,
        ..Default::default()
    };
    let mut t = Term::new(config, &TermSize::new(cols, lines), VoidListener);
    let mut p: Processor = Processor::new();
    let start = Instant::now();
    for c in data.chunks(chunk) {
        p.advance(&mut t, c);
    }
    let secs = start.elapsed().as_secs_f64();
    std::hint::black_box(t.grid().cursor.point);
    secs
}

fn main() {
    let o = opts();
    println!(
        "nyx-vt parse throughput, {} runs, {} byte chunks, scrollback {SCROLLBACK}",
        o.runs, o.chunk
    );
    println!("(same process; the engines alternate run by run so machine noise hits both)");
    for &(cols, lines) in &o.sizes {
        println!("\n{cols}x{lines}");
        println!(
            "{:<9} {:>8} | {:>16} | {:>16} | {:>6}",
            "file", "MB", "nyx-vt min/med", "alacritty min/med", "ratio"
        );
        for name in &o.files {
            let path = if std::path::Path::new(name).exists() {
                PathBuf::from(name)
            } else {
                o.dir.join(format!("{name}.txt"))
            };
            let data = match std::fs::read(&path) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("skip {}: {e} (set --dir or NYX_BENCH_DATA)", path.display());
                    continue;
                }
            };
            let mb = data.len() as f64 / 1e6;
            let mut nyx = Vec::new();
            let mut ala = Vec::new();
            for _ in 0..o.runs {
                if o.engines.contains(&"nyx") {
                    nyx.push(mb / run_nyx(&data, o.chunk, cols, lines));
                }
                if o.engines.contains(&"alacritty") {
                    ala.push(mb / run_alacritty(&data, o.chunk, cols, lines));
                }
            }
            let stat = |v: &mut Vec<f64>| -> (f64, f64) {
                if v.is_empty() {
                    return (0.0, 0.0);
                }
                v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                (v[0], v[v.len() / 2])
            };
            let (nmin, nmed) = stat(&mut nyx);
            let (amin, amed) = stat(&mut ala);
            let ratio = if amed > 0.0 { nmed / amed } else { 0.0 };
            println!(
                "{:<9} {:>8.1} | {:>7.1} {:>7.1}  | {:>7.1} {:>7.1}   | {:>5.2}x",
                path.file_stem().unwrap().to_string_lossy(),
                mb,
                nmin,
                nmed,
                amin,
                amed,
                ratio
            );
        }
    }
}
