//! `nyx edit` performance: in process and end to end on a pty.
//!
//! cargo bench -p nyx-edit --bench edit -- <mode> [options] [inputs...]
//!
//! Modes (in process: the editor's own work, `Editor::handle` and
//! `Screen::draw` into a buffer, no terminal):
//!   open        open broken down: read, UTF-8, line count, rope, indent,
//!               hash, Doc::open, Editor::new, first frame, first coloured
//!   keys        typing at start/middle/end, a 200-char burst, Enter,
//!               Backspace, pastes of 1 KB / 1 MB / 50 MB
//!   scroll      Down/Right, PageDown, wheel, Cmd+Down/Up, go to line,
//!               wrap off and on
//!   highlight   jump to the end before colouring, whole file in background
//!   find        find as you type (common, rare), next match, Cmd+G
//!   history     undo/redo, 50 MB paste undo, select all + delete, indent
//!   save        Cmd+S, the stat tick, the read+compare, reload
//!   wrap        wrap layout of the longest line, resize reflow, typing
//!   csv         wheel scrolling through CSV inputs and the same bytes as
//!               .txt (and a .rs of the same size), wrap off and on
//!   inproc      all of the above
//! End to end (the editor as its own process on a pty, COLSxROWS 120x40):
//!   startup     spawn → first frame / first line shown / settled, RSS
//!   ptykeys     keys written to the pty → end of the frame read back
//!   memory      RSS after open / idle / 10k edits, idle CPU over 10 s
//!   ptycsv      the same wheel scrolling end to end on a pty
//!   compare     startup of nyx edit and the other editors installed
//!   all         everything
//! Profiling:
//!   spin CASE INPUT [SECS]   repeat one case (type-end, type-mid,
//!               type-wrap, type-longline-end, find, enter, open,
//!               pagedown, hl) for `sample <pid>`
//!
//! Options:
//!   --dir PATH      inputs (generated on first use; default
//!                   $TMPDIR/nyx-edit-bench)
//!   --runs N        runs per open/startup case (default 7)
//!   -n N            samples per keystroke case (default 200)
//!   --nyx-bin PATH  also run a real `nyx` binary (`nyx edit FILE`)
//!   --clean         delete the generated inputs and exit
//!
//! Inputs: small rs1m rs10m rs100m log50m min5m md200k cjk (default: all,
//! fewer for the slow modes).

mod data;
mod inproc;
mod pty;
mod stats;

use std::path::PathBuf;

fn child() -> Option<i32> {
    let path = std::env::var_os(pty::CHILD)?;
    let wrap = std::env::var(pty::CHILD_WRAP).ok().map(|v| v == "1");
    // 3 rows per wheel report, as before NyX's own 1: the wheel modes
    // stay comparable with earlier runs.
    let opts = nyx_edit::Options { wrap, wheel_rows: Some(3), ..Default::default() };
    let args = nyx_edit::tty::Args { path: path.into(), line: None, col: None, reviewed: None, opts };
    Some(nyx_edit::run(args))
}

fn main() {
    if let Some(code) = child() {
        std::process::exit(code);
    }
    let mut args = std::env::args().skip(1).filter(|a| a != "--bench");
    let mut mode = String::new();
    let mut names: Vec<String> = Vec::new();
    let mut dir = std::env::temp_dir().join("nyx-edit-bench");
    let mut runs = 7;
    let mut n = 200;
    let mut nyx_bin: Option<PathBuf> = None;
    let mut clean = false;
    let mut rest = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--dir" => dir = PathBuf::from(args.next().expect("--dir PATH")),
            "--runs" => runs = args.next().and_then(|v| v.parse().ok()).expect("--runs N"),
            "-n" => n = args.next().and_then(|v| v.parse().ok()).expect("-n N"),
            "--nyx-bin" => nyx_bin = Some(PathBuf::from(args.next().expect("--nyx-bin PATH"))),
            "--clean" => clean = true,
            _ if mode.is_empty() => mode = a,
            _ => rest.push(a),
        }
    }
    if clean {
        let _ = std::fs::remove_dir_all(&dir);
        println!("removed {}", dir.display());
        return;
    }
    if mode == "spin" {
        let case = rest.first().expect("spin CASE INPUT [SECS]");
        let input = rest.get(1).expect("spin CASE INPUT [SECS]");
        let secs = rest.get(2).and_then(|s| s.parse().ok()).unwrap_or(10);
        inproc::spin(&dir, case, input, secs);
        return;
    }
    names.extend(rest);
    let scratch = dir.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    let pick = |default: &[&'static str]| -> Vec<String> {
        if names.is_empty() { default.iter().map(|s| s.to_string()).collect() } else { names.clone() }
    };
    let all = ["small", "rs1m", "rs10m", "rs100m", "log50m", "min5m", "md200k", "cjk"];
    print_machine(&dir);
    for i in data::INPUTS {
        println!("- {} ({}): {}", i.name, i.file, i.what);
    }
    let modes: Vec<&str> = match mode.as_str() {
        "inproc" => vec!["open", "keys", "scroll", "highlight", "find", "history", "save", "wrap", "csv"],
        "all" => vec!["open", "keys", "scroll", "highlight", "find", "history", "save", "wrap", "csv", "startup", "ptykeys", "ptycsv", "memory", "compare"],
        "" => {
            eprintln!("usage: cargo bench -p nyx-edit --bench edit -- <mode> [options] [inputs]; see benches/edit.rs");
            std::process::exit(2);
        }
        m => vec![m],
    };
    for m in modes {
        match m {
            "open" => inproc::open(&dir, &v(&pick(&all)), runs),
            "keys" => inproc::keys(&dir, &v(&pick(&all)), n),
            "scroll" => inproc::scroll(&dir, &v(&pick(&["small", "rs10m", "rs100m", "log50m", "min5m", "md200k", "cjk"])), n.min(100)),
            "highlight" => inproc::highlight(&dir, &v(&pick(&["small", "rs1m", "md200k"]))),
            "find" => inproc::find(&dir, &v(&pick(&["small", "rs10m", "rs100m"]))),
            "history" => inproc::history(&dir, &v(&pick(&["small", "rs10m", "rs100m"]))),
            "save" => inproc::save(&dir, &v(&pick(&all))),
            "csv" => inproc::csv(&dir, &v(&pick(&CSV))),
            "ptycsv" => pty::csv(&dir, &scratch, &v(&pick(&CSV))),
            "wrap" => inproc::wrap(&dir, &v(&pick(&["md200k", "min5m", "cjk", "log50m"]))),
            "startup" => {
                let mut eds = vec![pty::Which::Nyx];
                if let Some(b) = &nyx_bin {
                    eds.push(pty::Which::NyxBin(b.clone()));
                }
                pty::startup(&dir, &scratch, &eds, &v(&pick(&all)), runs)
            }
            "ptykeys" => pty::keys(&dir, &scratch, &pty::Which::Nyx, &v(&pick(&["small", "rs10m", "rs100m", "min5m", "md200k"])), n.min(100)),
            "memory" => pty::memory(&dir, &scratch, &pty::Which::Nyx, &v(&pick(&all))),
            "compare" => {
                let mut eds = vec![pty::Which::Nyx];
                if let Some(b) = &nyx_bin {
                    eds.push(pty::Which::NyxBin(b.clone()));
                }
                eds.extend(pty::others(&scratch));
                pty::startup(&dir, &scratch, &eds, &v(&pick(&["small", "rs10m", "log50m"])), runs.min(5))
            }
            m => panic!("unknown mode {m}"),
        }
    }
}

const CSV: [&str; 10] =
    ["csv5k", "csv60k", "csv5k-txt", "csv5k-rs", "csv200k", "csv200k-txt", "csvwide", "csvwide-txt", "csvlong", "csvlong-txt"];

fn v(x: &[String]) -> Vec<&str> {
    x.iter().map(String::as_str).collect()
}

fn print_machine(dir: &std::path::Path) {
    let sh = |c: &str, a: &[&str]| {
        std::process::Command::new(c)
            .args(a)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    };
    println!(
        "machine: {}, {} cores, macOS {}; inputs in {}",
        sh("/usr/sbin/sysctl", &["-n", "machdep.cpu.brand_string"]),
        sh("/usr/sbin/sysctl", &["-n", "hw.ncpu"]),
        sh("/usr/bin/sw_vers", &["-productVersion"]),
        dir.display()
    );
}
