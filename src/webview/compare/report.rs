//! Puts the numbers of all parts together: a table on the terminal,
//! `results.json`, `results.md` and `report.html`.

use std::fmt::Write as _;
use std::path::Path;

use serde_json::{Value, json};

/// What the time of a model is made of, all of it open to change in the report.
/// Seconds to the first token of an answer and tokens a second: one mid-sized
/// hosted model, <https://artificialanalysis.ai>, looked
/// up in December 2026.
const FIRST: f64 = 2.12;
const SPEED: f64 = 104.0;
/// Assumed: what a model writes with each action besides the action itself.
const MORE: f64 = 60.0;
/// Where the numbers of nyx-sight have the model the tables count with.
const STANDARD: usize = 1;
/// A rule of thumb for English, not a count.
const PER_TOKEN: f64 = 4.0;

const SKILL: &str = include_str!("../../../skills/nyx-web/SKILL.md");
const PAGE: &str = include_str!("report.html");

/// Median and 95th percentile; of five runs the latter is the worst one.
fn spread(mut v: Vec<f64>) -> [f64; 2] {
    if v.is_empty() {
        return [0.0; 2];
    }
    v.sort_by(f64::total_cmp);
    [v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)]]
}

/// The runs of one way as one line.
fn line(way: &str, runs: &[&Value]) -> Value {
    let of = |get: &dyn Fn(&Value) -> f64| {
        let [median, p95] = spread(runs.iter().map(|r| get(r)).collect());
        json!([(median * 10.0).round() / 10.0, (p95 * 10.0).round() / 10.0])
    };
    let key = |name: &'static str| of(&|r: &Value| r[name].as_f64().unwrap_or(0.0));
    let good = runs.iter().filter(|r| r["ok"] == true).count();
    let mut why: Vec<&str> = runs.iter().filter_map(|r| r["why"].as_str()).collect();
    why.dedup();
    let models = runs[0]["tokens"].as_array().map_or(0, Vec::len);
    let model = |r: &Value| {
        let (calls, wrote) = (r["calls"].as_f64().unwrap_or(0.0), r["wrote"].as_f64().unwrap_or(0.0) / PER_TOKEN);
        r["wall"].as_f64().unwrap_or(0.0) + (calls * FIRST + (wrote + calls * MORE) / SPEED) * 1000.0
    };
    json!({
        "way": way, "runs": runs.len(), "good": good, "why": why,
        "calls": key("calls"), "again": key("again"), "asked": key("asked"), "pictures": key("pictures"),
        "tokens": (0..models).map(|m| of(&|r: &Value| r["tokens"][m].as_f64().unwrap_or(0.0))).collect::<Vec<_>>(),
        "given": key("given"), "wrote": key("wrote"), "wall": key("wall"), "person": key("person"),
        "cpu_here": key("cpu_here"), "cpu_engine": key("cpu_engine"),
        "memory": (0..3).map(|m| of(&|r: &Value| r["memory"][m].as_f64().unwrap_or(0.0))).collect::<Vec<_>>(),
        "added": key("added"), "model_total": of(&model), "each": runs[0]["each"],
    })
}

struct Verdict {
    target: &'static str,
    verdict: &'static str,
    numbers: String,
}

fn find<'a>(parts: &'a [Value], engine: &str, task: &str, way: &str) -> Option<&'a Value> {
    let part = parts.iter().find(|p| p["engine"] == engine && p["task"] == task)?;
    part["lines"].as_array()?.iter().find(|l| l["way"].as_str().is_some_and(|w| w == way || w.split_whitespace().next() == Some(way)))
}

fn first(value: &Value) -> f64 {
    value[0].as_f64().unwrap_or(0.0)
}

fn less(small: f64, large: f64) -> f64 {
    (1.0 - small / large.max(f64::MIN_POSITIVE)) * 100.0
}

/// How many of `parts` are at least 80 % less than `whole`.
fn fewer_than(parts: &[f64], whole: f64) -> usize {
    parts.iter().filter(|&&p| less(p, whole) >= 80.0).count()
}

/// `met` when all hold, `not met` when none does.
fn verdict(all: &[bool]) -> &'static str {
    match (all.is_empty(), all.iter().filter(|&&a| a).count()) {
        (true, _) => "not shown",
        (_, 0) => "not met",
        (_, n) if n == all.len() => "met",
        _ => "met in part",
    }
}

fn targets(parts: &[Value], sight: &Value) -> Vec<Verdict> {
    let numbers: Vec<&Value> = sight["numbers"].as_array().map(|n| n.iter().collect()).unwrap_or_default();
    let of = |part: &str| numbers.iter().filter(|n| n["part"].as_str().is_some_and(|p| p.contains(part)) && n["target"].is_number()).copied().collect::<Vec<_>>();
    let mut out = Vec::new();

    let diffs = of("Comparing two frames, 1920x1080");
    let worst = |list: &[&Value]| list.iter().filter_map(|n| n["p95"].as_f64()).fold(0.0, f64::max);
    out.push(Verdict {
        target: "Diff of two frames < 5 ms at 1080p",
        verdict: verdict(&diffs.iter().map(|n| n["p95"].as_f64().is_some_and(|p| p < 5.0)).collect::<Vec<_>>()),
        numbers: format!("p95 at most {:.2} ms, in {} kinds of change", worst(&diffs), diffs.len()),
    });

    let (mut held, mut said) = (Vec::new(), String::new());
    for size in ["1920x1080", "2560x1600", "3840x2160"] {
        let work = of(&format!("All local work for one frame, {size}"));
        for n in &work {
            held.push(n["p95"].as_f64().is_some_and(|p| p < 20.0));
        }
        if !work.is_empty() {
            let _ = write!(said, "{}{size}: p95 at most {:.1} ms", if said.is_empty() { "" } else { "; " }, worst(&work));
        }
    }
    out.push(Verdict { target: "Local work < 20 ms a frame", verdict: verdict(&held), numbers: said });

    let (mut held, mut said) = (Vec::new(), String::new());
    for engine in ["webkit", "chrome"] {
        for (task, name) in [("sparse", ""), ("shifting", ", with columns that shift")] {
            let (Some(whole), Some(crops), Some(text)) = (find(parts, engine, task, "A1"), find(parts, engine, task, "P"), find(parts, engine, task, "C")) else { continue };
            let (a, p) = (first(&whole["tokens"][0]), first(&crops["tokens"][0]));
            let one = a / first(&whole["pictures"]).max(1.0);
            held.push(less(p - one, a - one) >= 80.0);
            let _ = write!(
                said,
                "{engine}{name}: the three changes {:.0} tokens as crops for {:.0} as whole pictures ({:.0} % fewer), with the first picture {p:.0} for {a:.0} ({:.0} % fewer), as text {:.0}; ",
                p - one, a - one, less(p - one, a - one), less(p, a), first(&text["tokens"][0])
            );
        }
    }
    let changes: Vec<f64> = numbers.iter().filter(|n| n["change"] == true && n["whole"] == false).filter_map(|n| n["tokens"][STANDARD].as_f64()).collect();
    if let (false, Some(full)) = (changes.is_empty(), sight["full_frame"][STANDARD].as_f64()) {
        let fewer: Vec<f64> = changes.iter().map(|c| less(*c, full)).collect();
        let least = fewer.iter().copied().fold(100.0, f64::min);
        let [median, _] = spread(fewer);
        held.push(least >= 80.0);
        let enough = fewer_than(&changes, full);
        let _ = write!(said, "nyx-sight on the complex page at 1920x1080, {} small changes: median {median:.0} % fewer, the least {least:.0} %, {enough} of them at least 80 %", changes.len());
    }
    out.push(Verdict { target: "80–95 % fewer visual tokens on sparse changes", verdict: verdict(&held), numbers: said });

    let (mut held, mut said) = (Vec::new(), String::new());
    for engine in ["webkit", "chrome"] {
        let Some(flow) = find(parts, engine, "repeat", "D") else { continue };
        let calls = first(&flow["calls"]);
        let each: Vec<f64> = flow["each"].as_array().map(|e| e.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
        let _ = write!(said, "{engine}: {calls:.0} calls for five times, saving included ({:.0} for each run of the flow)", each.last().copied().unwrap_or(0.0));
        for way in ["A1", "A2", "A3", "B", "C"] {
            let Some(other) = find(parts, engine, "repeat", way) else { continue };
            held.push(less(calls, first(&other["calls"])) >= 50.0);
            let _ = write!(said, ", {way} {:.0} ({:+.0} %)", first(&other["calls"]), -less(calls, first(&other["calls"])));
        }
        said += "; ";
    }
    out.push(Verdict { target: "50–80 % fewer LLM calls on repeated workflows", verdict: verdict(&held), numbers: said });

    let (mut held, mut said) = (Vec::new(), String::new());
    for engine in ["webkit", "chrome"] {
        for (page, end) in [("still", ""), ("with a spinner", ", with a spinner")] {
            let of = |way: &str| find(parts, engine, "unchanged", &format!("{way}{end}"));
            let (Some(crops), Some(text)) = (of("P  nyx web, pictures of changes"), of("C  nyx web, batch and partial reads")) else { continue };
            held.push(crops["pictures"][1] == 0.0);
            let _ = write!(said, "{engine}, {page}: at most {:.0} pictures in 3 looks, {} characters of text in each `read --changes`; ", crops["pictures"][1].as_f64().unwrap_or(0.0), (first(&text["given"]) / 3.0).round());
        }
    }
    for n in &numbers {
        if let Some(sent) = n["sent"].as_u64() {
            held.push(sent == 0);
            let _ = write!(said, "nyx-sight, {}: {sent} observation(s); ", n["name"].as_str().unwrap_or_default());
        }
    }
    out.push(Verdict { target: "Nothing sent for unchanged frames", verdict: verdict(&held), numbers: said });
    for v in &mut out {
        v.numbers = v.numbers.trim_end_matches("; ").to_string();
        if v.numbers.is_empty() {
            v.numbers = "not measured in this run".into();
        }
    }
    out
}

fn sysctl(name: &str) -> String {
    let out = std::process::Command::new("/usr/sbin/sysctl").args(["-n", name]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

pub fn write(folder: &Path) {
    let read = |file: &Path| std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let mut parts = Vec::new();
    let mut models = Value::Null;
    for (task, title, _) in super::TASKS {
        for engine in ["webkit", "chrome"] {
            let Some(part) = read(&folder.join("parts").join(format!("{engine}-{task}.json"))) else { continue };
            models = part["models"].clone();
            let runs = part["runs"].as_array().cloned().unwrap_or_default();
            let mut ways: Vec<&str> = runs.iter().filter_map(|r| r["way"].as_str()).collect();
            ways.sort_unstable();
            ways.dedup();
            let lines: Vec<Value> = ways.iter().map(|w| line(w, &runs.iter().filter(|r| r["way"] == *w).collect::<Vec<_>>())).collect();
            parts.push(json!({"engine": engine, "task": task, "title": title, "lines": lines}));
        }
    }
    let sight = read(&folder.join("parts/sight.json")).unwrap_or(Value::Null);
    let machine = format!("{}, {} GB of memory", sysctl("machdep.cpu.brand_string"), sysctl("hw.memsize").parse::<u64>().unwrap_or(0) >> 30);

    let mut md = String::new();
    for part in &parts {
        let _ = writeln!(md, "\n**{}, {}**\n\n| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | CPU here / engine, ms | Memory added here / engine, MB | With a model, s |\n|---|---|---|---|---|---|---|---|---|",
            part["title"].as_str().unwrap_or_default(), if part["engine"] == "webkit" { "WebKit" } else { "Chrome" });
        for l in part["lines"].as_array().into_iter().flatten() {
            let two = |v: &Value, by: f64, digits: usize| {
                let (m, p) = (v[0].as_f64().unwrap_or(0.0) / by, v[1].as_f64().unwrap_or(0.0) / by);
                if format!("{m:.digits$}") == format!("{p:.digits$}") { format!("{m:.digits$}") } else { format!("{m:.digits$} ({p:.digits$})") }
            };
            let text = json!([first(&l["given"]) + first(&l["wrote"]), l["given"][1].as_f64().unwrap_or(0.0) + l["wrote"][1].as_f64().unwrap_or(0.0)]);
            let _ = writeln!(md, "| {} | {}/{} | {} | {} | {} | {} | {} / {} | {} / {} | {} |", l["way"].as_str().unwrap_or_default(), l["good"], l["runs"], two(&l["calls"], 1.0, 0), two(&l["tokens"][0], 1.0, 0),
                two(&text, PER_TOKEN, 0), two(&l["wall"], 1000.0, 2), two(&l["cpu_here"], 1.0, 0), two(&l["cpu_engine"], 1.0, 0), two(&l["added"], 1.0, 0), two(&l["memory"][1], 1.0, 0), two(&l["model_total"], 1000.0, 1));
        }
    }
    let verdicts = targets(&parts, &sight);
    md += "\n| Target | Verdict | Numbers |\n|---|---|---|\n";
    for v in &verdicts {
        let _ = writeln!(md, "| {} | {} | {} |", v.target, v.verdict, v.numbers);
    }
    println!("{machine}; median, and the 95th percentile in brackets where it is another\n{md}");

    let all = json!({
        "machine": machine, "models": models, "parts": parts, "sight": sight, "skill": SKILL.chars().count(),
        "model": {"first": FIRST, "speed": SPEED, "more": MORE, "per_token": PER_TOKEN},
        "targets": verdicts.iter().map(|v| json!({"target": v.target, "verdict": v.verdict, "numbers": v.numbers})).collect::<Vec<_>>(),
    });
    let html = PAGE.replace("\"DATA\"", &all.to_string().replace("</", "<\\/"));
    for (name, text) in [("results.json", serde_json::to_string_pretty(&all).unwrap()), ("results.md", md), ("report.html", html)] {
        let file = folder.join(name);
        std::fs::write(&file, text).unwrap();
        println!("wrote {}", file.display());
    }
}
