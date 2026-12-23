//! Measures the crate against its targets, with a real browser and local
//! pages, in under two minutes:
//!
//! ```text
//! cargo run --release -p nyx-sight --example measure
//! ```
//!
//! With addresses, only those pages are opened instead, in an empty temporary
//! profile, and scrolled. What they show changes from run to run, so their
//! numbers are not to be compared with the local ones.
//!
//! ```text
//! cargo run --release -p nyx-sight --example measure -- https://example.com
//! ```
//!
//! `--record DIR` goes through the busy local page, or the address, a second
//! time after it was measured, and writes `report.html` with pictures of what
//! was seen, sent and held back. `--show` does everything in a window.
//!
//! `--json FILE` also writes the numbers there, and `--local` measures only the
//! work on frames that were captured before, on a coarse and on a fine screen.

use std::cell::RefCell;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nyx_sight::capture::Frame;
use nyx_sight::coords::{Point, Rect};
use nyx_sight::diff::{Grid, Tolerance, compare};
use nyx_sight::tokens::{Anthropic, Gemini, ImageTokens, OpenAiPatches, OpenAiTiles};
use nyx_sight::{
    Browser, Capture, CaptureOptions, Encoding, Image, LaunchOptions, ObserveOptions, Observer,
    Page, Result, Sight, Viewport, Watch,
};
use serde_json::{Value, json};

#[path = "../../testdata/complex.rs"]
mod complex;
mod report;

use report::{Recorder, Source};

thread_local! {
    /// Everything printed so far, for the report.
    static PRINTED: RefCell<String> = const { RefCell::new(String::new()) };
    /// The heading that stands now, and every number under one.
    static NUMBERS: RefCell<(String, Vec<Value>)> = const { RefCell::new((String::new(), Vec::new())) };
}

/// Prints a line and keeps it.
macro_rules! say {
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        println!("{line}");
        PRINTED.with_borrow_mut(|p| { p.push_str(&line); p.push('\n'); });
    }};
}

const MODELS: [&dyn ImageTokens; 5] = [
    &Anthropic::HIGH_RESOLUTION,
    &Anthropic::STANDARD,
    &OpenAiPatches::HIGH,
    &OpenAiTiles,
    &Gemini::High,
];

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Median and 95th percentile of times in milliseconds.
fn spread(mut v: Vec<f64>) -> (f64, f64) {
    if v.is_empty() {
        return (f64::NAN, f64::NAN);
    }
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)])
}

fn row(name: &str, times: Vec<f64>, target: Option<f64>) {
    let n = times.len();
    let (median, p95) = spread(times);
    let verdict = match target {
        Some(t) if p95 < t => format!("target < {t} ms: met"),
        Some(t) => format!("target < {t} ms: MISSED"),
        None => String::new(),
    };
    say!("  {name:44} {median:8.2} {p95:8.2}   {n:4}  {verdict}");
    note(name, json!({"median": median, "p95": p95, "n": n, "target": target}));
}

/// Keeps a number for `--json`.
fn note(name: &str, mut value: Value) {
    NUMBERS.with_borrow_mut(|(part, all)| {
        value["part"] = json!(part);
        value["name"] = json!(name.trim());
        all.push(value);
    });
}

fn heading(title: &str) {
    say!("\n{title}");
    say!("  {:44} {:>8} {:>8}   {:>4}", "ms", "median", "p95", "n");
    NUMBERS.with_borrow_mut(|(part, _)| *part = title.into());
}

fn time<R>(into: &mut Vec<f64>, f: impl FnOnce() -> R) -> R {
    let start = Instant::now();
    let r = f();
    into.push(start.elapsed().as_secs_f64() * 1e3);
    r
}

/// Processor time this process has used.
fn cpu() -> Duration {
    // SAFETY: getrusage fills in the zeroed struct it is given.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let of = |t: libc::timeval| Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1000);
    of(usage.ru_utime) + of(usage.ru_stime)
}

/// Memory this process holds now, in MB.
fn memory() -> f64 {
    let pid = std::process::id().to_string();
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid])
        .output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    text.ok()
        .and_then(|t| t.parse::<f64>().ok())
        .unwrap_or(f64::NAN)
        / 1024.0
}

fn epoch_ms(t: SystemTime) -> f64 {
    t.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        * 1e3
}

/// Runs a script and returns the page's own time right after it.
fn act(page: &Page, script: &str) -> Result<f64> {
    let at = page.evaluate(&format!(
        "{script}; performance.timeOrigin + performance.now()"
    ))?;
    Ok(at.as_f64().unwrap_or(f64::NAN))
}

fn open(browser: &Browser, html: &str) -> Result<Page> {
    let page = browser.new_page(Viewport::default())?;
    page.set_content(html)?;
    std::thread::sleep(ms(500));
    Ok(page)
}

/// A frame of the page as it is now.
fn one_frame(page: &Page, encoding: Encoding) -> Result<Frame> {
    let options = CaptureOptions {
        encoding,
        ..CaptureOptions::default()
    };
    let capture = Capture::start(page, options)?;
    std::thread::sleep(ms(300));
    let frame = capture.latest(ms(5000))?;
    Ok(frame.expect("a new capture starts with a frame"))
}

/// The work on frames already captured: no browser takes part.
fn local(browser: &Browser, viewport: Viewport) -> Result<()> {
    let page = browser.new_page(viewport)?;
    page.set_content(complex::HTML)?;
    std::thread::sleep(ms(500));
    let png = one_frame(&page, Encoding::Png)?;
    let jpeg = one_frame(&page, Encoding::Jpeg(80))?;
    page.evaluate("$('status').textContent = 'Region: Kanto'; $('row7').className = 'on'; 0")?;
    let sparse = one_frame(&page, Encoding::Png)?;
    page.evaluate("scrollTo(0, 700)")?;
    let scrolled = one_frame(&page, Encoding::Png)?;
    page.close()?;

    let (mut file, mut image) = (Vec::new(), Image::default());
    png.decode(&mut file, &mut image)?;
    let size = format!("{}x{}", image.width, image.height);
    heading(&format!("Decoding a frame of the busy page, {size}"));
    for (name, frame) in [("PNG", &png), ("JPEG, quality 80", &jpeg)] {
        let mut times = Vec::new();
        for _ in 0..200 {
            time(&mut times, || frame.decode(&mut file, &mut image))?;
        }
        row(&format!("{name}, {} KB", file.len() / 1024), times, None);
    }

    let decoded = |frame: &Frame| -> Result<Image> {
        let mut image = Image::default();
        frame.decode(&mut Vec::new(), &mut image)?;
        Ok(image)
    };
    let base = decoded(&png)?;
    let mut inverted = base.clone();
    inverted.rgb.iter_mut().for_each(|v| *v ^= 0x80);
    heading(&format!("Comparing two frames, {size}, tiles of 32"));
    let grid = Grid::new(base.width, base.height, 32);
    for (name, other) in [
        ("no change", base.clone()),
        ("sparse change", decoded(&sparse)?),
        ("scrolled", decoded(&scrolled)?),
        ("every sample different", inverted),
    ] {
        let (mut times, mut changed) = (Vec::new(), Vec::new());
        for _ in 0..300 {
            time(&mut times, || {
                compare(
                    black_box(&base),
                    &other,
                    &grid,
                    &Tolerance::EXACT,
                    &mut changed,
                )
            });
        }
        let tiles = changed.iter().filter(|&&c| c > 0).count();
        let share = tiles * 100 / changed.len();
        row(&format!("{name} ({share}% of tiles)"), times, Some(5.0));
    }

    heading(&format!(
        "All local work for one frame, {size}: read, decode, compare, crop"
    ));
    for (name, other) in [
        ("no change", &png),
        ("sparse change", &sparse),
        ("scrolled", &scrolled),
    ] {
        let mut observer = Observer::new(ObserveOptions {
            // Each round stands for a change long after the last.
            resync: Duration::from_secs(1 << 30),
            ..ObserveOptions::default()
        });
        let (mut whole, mut encode, mut sent) = (Vec::new(), Vec::new(), 0);
        let (mut decode, mut push, mut take) = (Vec::new(), Vec::new(), Vec::new());
        let mut now = Instant::now();
        for i in 0..201 {
            let frame = if i % 2 == 0 { &png } else { other };
            let mut times = Vec::new();
            let observation = time(&mut times, || -> Result<_> {
                let geometry = time(&mut decode, || frame.decode(&mut file, &mut image))?;
                time(&mut push, || observer.push(&mut image, geometry, 0, now));
                Ok(time(&mut take, || observer.take(now + ms(2000))))
            })?;
            now += ms(5000);
            // The first one is not a change.
            if i > 0 {
                whole.append(&mut times);
                if let Some(o) = observation {
                    sent += 1;
                    let files: Result<Vec<_>> =
                        time(&mut encode, || o.views.iter().map(|v| v.to_png()).collect());
                    black_box(files?);
                }
            }
        }
        row(&format!("{name}: {sent} of 200 sent"), whole, Some(20.0));
        for (part, mut times) in [("read, decode", decode), ("compare", push), ("crop", take)] {
            times.remove(0);
            row(&format!("  of which: {part}"), times, None);
        }
        if !encode.is_empty() {
            row("  and writing the images as PNG, when sent", encode, None);
        }
    }
    Ok(())
}

const TABLE: &str = "<body style='font:14px sans-serif'><h1 id=h>Page</h1>
    <div id=box style='width:60px;height:60px;background:red'></div><table id=t></table><script>
    for (let r = 0; r < 45; r++) { const row = t.insertRow();
      for (let c = 0; c < 14; c++) row.insertCell().textContent = `cell ${r} ${c}`; }
    </script>";

fn latency(browser: &Browser) -> Result<()> {
    let page = open(browser, TABLE)?;
    heading("From a change in the live page, 1920x1080");
    let capture = Capture::start(&page, CaptureOptions::default())?;
    while capture.latest(ms(300))?.is_some() {}
    let mut times = Vec::new();
    for i in 0..30 {
        let at = act(&page, &format!("h.textContent = 'Changed {i}'"))?;
        if capture.latest(ms(1000))?.is_some() {
            times.push(epoch_ms(SystemTime::now()) - at);
        }
        std::thread::sleep(ms(80));
    }
    row("to the frame's arrival here", times, None);
    drop(capture);

    let watch = Watch::start(&page, CaptureOptions::default(), ObserveOptions::default())?;
    while watch.next(ms(400))?.is_some() {}
    // Each change in another place, as a click here and there makes them; and
    // one place that never stops changing, which is held back on purpose.
    let elsewhere = |i: usize| {
        format!(
            "t.rows[{}].cells[{}].textContent = 'new {i}'",
            i * 7 % 44,
            i * 5 % 14
        )
    };
    let again = |i: usize| format!("h.textContent = 'Changed again {i}'");
    let places: [(&str, &dyn Fn(usize) -> String); 2] = [
        ("to the observation, each in a new place", &elsewhere),
        ("the same, always in the same place", &again),
    ];
    for (name, script) in places {
        let (mut times, mut missed) = (Vec::new(), 0);
        for i in 0..20 {
            std::thread::sleep(ms(350));
            let at = act(&page, &script(i))?;
            match watch.next(ms(3000))? {
                Some(_) => times.push(epoch_ms(SystemTime::now()) - at),
                None => missed += 1,
            }
        }
        row(name, times, None);
        say!("    not reported: {missed}");
    }
    say!("  (60 ms of each is the rest a change must come to)");
    drop(watch);

    say!("\nA still page, for 5 s");
    let watch = Watch::start(&page, CaptureOptions::default(), ObserveOptions::default())?;
    while watch.next(ms(500))?.is_some() {}
    let (before, busy, start) = (watch.stats(), cpu(), Instant::now());
    let mut sent = 0;
    while start.elapsed() < ms(5000) {
        sent += u32::from(watch.next(ms(1000))?.is_some());
    }
    say!(
        "  frames received {}, observations sent {sent} (target 0: {}), {}",
        watch.stats().capture.received - before.capture.received,
        if sent == 0 { "met" } else { "MISSED" },
        load(busy, start),
    );
    note("a still page, 5 s", json!({"sent": sent}));

    say!("\nA page in constant motion, 4 s at each rate");
    page.evaluate(
        "(function f() { box.style.transform = `translateX(${performance.now() / 5 % 1500}px)`;
          requestAnimationFrame(f) })()",
    )?;
    drop(watch);
    for fps in [30, 60] {
        let options = CaptureOptions {
            fps,
            ..CaptureOptions::default()
        };
        let watch = Watch::start(&page, options, ObserveOptions::default())?;
        watch.next(ms(3000))?;
        let (before, busy, start) = (watch.stats(), cpu(), Instant::now());
        let mut sent = 0;
        while start.elapsed() < ms(4000) {
            sent += u32::from(watch.next(ms(100))?.is_some());
        }
        let after = watch.stats();
        let seconds = start.elapsed().as_secs_f64();
        say!(
            "  at most {fps}/s: {:.1} frames/s received, {} dropped, {sent} observations, {}",
            (after.capture.received - before.capture.received) as f64 / seconds,
            after.capture.dropped - before.capture.dropped,
            load(busy, start),
        );
    }
    page.close()
}

fn load(busy: Duration, start: Instant) -> String {
    let share = (cpu() - busy).as_secs_f64() * 100.0 / start.elapsed().as_secs_f64();
    format!("CPU {share:.1}% of a core, memory {:.0} MB", memory())
}

/// What was sent, added up.
#[derive(Default)]
struct Sent {
    observations: u32,
    overviews: u32,
    images: usize,
    tokens: [u64; MODELS.len()],
}

impl Sent {
    fn add(&mut self, sight: &Sight) {
        let o = &sight.observation;
        self.observations += 1;
        self.overviews += u32::from(o.overview);
        self.images += o.views.len();
        for (sum, model) in self.tokens.iter_mut().zip(MODELS) {
            *sum += o.tokens(model);
        }
    }

    fn print(&self) {
        say!(
            "  sent: {} observations ({} whole frames), {} images",
            self.observations,
            self.overviews,
            self.images
        );
        say!(
            "  {:44} {:>8}   one full frame",
            "estimated image tokens",
            "sent"
        );
        for (sum, model) in self.tokens.iter().zip(MODELS) {
            let full = model.estimate(1920, 1080);
            say!("  {:44} {sum:8}   {full}", model.name());
        }
    }
}

/// Goes through the changes of the busy page and looks for each of them.
fn busy_page(browser: &Browser) -> Result<()> {
    let page = open(browser, complex::HTML)?;
    let mut watch = Watch::start(&page, CaptureOptions::default(), ObserveOptions::default())?;
    let (busy, start) = (cpu(), Instant::now());
    let sent = busy_steps(&page, &mut watch, |_, _| {})?;
    say!("In all, {:.0} s:", start.elapsed().as_secs_f64());
    totals(&watch, busy, start);
    sent.print();
    page.close()
}

/// The steps themselves. `result` gets each change with the observation that
/// showed it and the milliseconds it took.
fn busy_steps<S: Source>(
    page: &Page,
    watch: &mut S,
    mut result: impl FnMut(&mut S, Option<(u64, f64)>),
) -> Result<Sent> {
    let mut sent = Sent::default();
    let start = Instant::now();
    while start.elapsed() < ms(3000) {
        if let Some(sight) = watch.next(ms(100))? {
            sent.add(&sight);
        }
    }
    say!(
        "\nThe busy local page: {} changes, one at a time",
        complex::STEPS.len()
    );
    say!("  (spinner, chart and caret never stop)");
    say!("  {:26} {:>8}  {:>7}  sent as", "change", "ms", "tokens");
    let (mut times, mut missed) = (Vec::new(), 0);
    for step in complex::STEPS {
        let at = act(page, step.script)?;
        let mut found = None;
        let started = Instant::now();
        while started.elapsed() < ms(1200) {
            let Some(sight) = watch.next(ms(100))? else {
                continue;
            };
            sent.add(&sight);
            let took = epoch_ms(SystemTime::now()) - at;
            // Something may have been on its way when the change was made.
            if found.is_some()
                || epoch_ms(sight.drawn) < at - 1.0
                || !shows(page, &sight, step.shows)?
            {
                continue;
            }
            times.push(took);
            let o = &sight.observation;
            found = Some((o.id, took));
            let how = if o.overview { "whole frame" } else { "crops" };
            let tokens = o.tokens(MODELS[0]);
            say!("  {:26} {took:8.0}  {tokens:7}  {how}", step.name);
            let each: Vec<u64> = MODELS.iter().map(|m| o.tokens(*m)).collect();
            note(step.name, json!({"change": true, "ms": took, "tokens": each, "whole": o.overview}));
        }
        result(watch, found);
        if found.is_none() {
            missed += 1;
            say!("  {:26} NOT REPORTED", step.name);
        }
    }
    let (median, p95) = spread(times);
    say!("  not reported: {missed}; median {median:.0} ms, p95 {p95:.0} ms");

    let (idle, earlier) = (Instant::now(), sent.observations);
    while idle.elapsed() < ms(8000) {
        if let Some(sight) = watch.next(ms(100))? {
            sent.add(&sight);
        }
    }
    say!(
        "  then left alone for 8 s: {} observations",
        sent.observations - earlier
    );
    note("the busy page left alone, 8 s", json!({"sent": sent.observations - earlier}));
    Ok(sent)
}

/// Whether a view shows the element. That the pixels are right as well is what
/// the test `a_busy_page_is_followed` checks.
fn shows(page: &Page, sight: &Sight, id: &str) -> Result<bool> {
    let r = page.evaluate(&format!(
        "(r => r && [r.left, r.top, r.right, r.bottom])
         (document.getElementById('{id}')?.getBoundingClientRect())"
    ))?;
    let v = |i: usize| r[i].as_f64().unwrap_or(-1.0).max(0.0);
    // In a window on a fine screen a frame has more pixels than the page.
    let to_frame = |x, y| {
        sight
            .observation
            .geometry
            .viewport_to_frame(Point::new(x, y))
    };
    let (from, to) = (to_frame(v(0), v(1)), to_frame(v(2), v(3)));
    let (x, y) = (from.x as u32, from.y as u32);
    let (right, bottom) = (to.x as u32, to.y as u32);
    if right <= x || bottom <= y {
        return Ok(false);
    }
    let place = Rect::new(x, y, right - x, bottom - y);
    Ok(sight
        .observation
        .views
        .iter()
        .any(|v| v.map.part.overlaps(&place)))
}

fn totals(watch: &Watch, busy: Duration, start: Instant) {
    let stats = watch.stats();
    let each = stats.busy.as_secs_f64() * 1e3 / stats.observed.max(1) as f64;
    say!(
        "  frames: {} received, {} dropped, {} observed at {each:.1} ms each; {}",
        stats.capture.received,
        stats.capture.dropped,
        stats.observed,
        load(busy, start)
    );
}

/// A page from the web: it is opened, watched and scrolled, nothing else.
fn real_page(browser: &Browser, url: &str) -> Result<()> {
    say!("\n{url}");
    let page = browser.new_page(Viewport::default())?;
    let mut watch = Watch::start(&page, CaptureOptions::default(), ObserveOptions::default())?;
    let (busy, start) = (cpu(), Instant::now());
    if let Some(sent) = visit(&page, &mut watch, url)? {
        totals(&watch, busy, start);
        sent.print();
    }
    page.close()
}

fn visit(page: &Page, watch: &mut dyn Source, url: &str) -> Result<Option<Sent>> {
    let mut sent = Sent::default();
    let start = Instant::now();
    if let Err(e) = page.navigate(url) {
        say!("  not loaded: {e}");
        return Ok(None);
    }
    let mut look = |name: &str, time: Duration, from: Instant| -> Result<()> {
        let mut seen = Vec::new();
        while from.elapsed() < time {
            if let Some(sight) = watch.next(ms(100))? {
                sent.add(&sight);
                let o = &sight.observation;
                let whole = if o.overview { " (whole)" } else { "" };
                seen.push(format!(
                    "{} ms {:?}{whole}",
                    from.elapsed().as_millis(),
                    o.cause
                ));
            }
        }
        say!("  {name:10} {}", seen.join(", "));
        Ok(())
    };
    look("loading", ms(8000), start)?;
    let about = page.evaluate(
        "document.title + ' | ' + document.readyState + ' | ' + document.body.innerText.length +
         ' characters of text | ' + document.documentElement.scrollHeight + ' px high'",
    )?;
    say!("  page       {}", about.as_str().unwrap_or("?"));
    for i in 1..=5 {
        let from = Instant::now();
        page.evaluate("scrollBy({top: 800, behavior: 'instant'})")?;
        look(&format!("scroll {i}"), ms(2500), from)?;
    }
    look("left alone", ms(5000), Instant::now())?;
    Ok(Some(sent))
}

/// The same once more, slower, keeping pictures.
fn record(browser: &Browser, url: Option<&str>, dir: &Path) -> Result<()> {
    let numbers = PRINTED.take();
    println!("\nOnce more, recorded");
    if let Some(url) = url {
        let page = browser.new_page(Viewport::default())?;
        let mut recorder = Recorder::start(&page, dir)?;
        visit(&page, &mut recorder, url)?;
        recorder.finish(url, &numbers)?;
        return page.close();
    }
    let page = open(browser, complex::HTML)?;
    let mut recorder = Recorder::start(&page, dir)?;
    let mut steps = complex::STEPS.iter();
    busy_steps(&page, &mut recorder, |recorder, shown| {
        recorder.expect(steps.next().map_or("", |s| s.name), shown);
    })?;
    recorder.finish("The busy local page", &numbers)?;
    page.close()
}

fn main() -> Result<()> {
    let (mut urls, mut dir, mut show) = (Vec::new(), None, false);
    let (mut json_to, mut only_local) = (None, false);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--record" => dir = args.next().map(PathBuf::from),
            "--show" => show = true,
            "--json" => json_to = args.next().map(PathBuf::from),
            "--local" => only_local = true,
            url if url.starts_with("http") => urls.push(arg),
            // Cargo passes this to benchmarks.
            "--bench" => {}
            _ => {
                eprintln!("usage: measure [--show] [--local] [--json FILE] [--record DIR] [URL...]");
                std::process::exit(2);
            }
        }
    }
    let start = Instant::now();
    let browser = Browser::launch(&LaunchOptions {
        headless: !show,
        ..LaunchOptions::default()
    })?;
    let version = browser
        .connection()
        .call(None, "Browser.getVersion", json!({}), ms(5000))?;
    say!(
        "{}, {}; started in {:.2} s",
        version["product"].as_str().unwrap_or("?"),
        if show { "in a window" } else { "headless" },
        start.elapsed().as_secs_f64()
    );
    if urls.is_empty() {
        local(&browser, Viewport::default())?;
        // As a screen with two dots to a pixel shows it.
        let fine = Browser::launch(&LaunchOptions {
            scale: 2.0,
            ..LaunchOptions::default()
        })?;
        for (width, height) in [(1280, 800), (1920, 1080)] {
            local(&fine, Viewport { width, height, scale: 2.0 })?;
        }
    }
    if urls.is_empty() && !only_local {
        latency(&browser)?;
        busy_page(&browser)?;
    }
    if urls.is_empty()
        && let Some(dir) = &dir
    {
        record(&browser, None, dir)?;
    }
    for (i, url) in urls.iter().enumerate() {
        real_page(&browser, url)?;
        if let Some(dir) = &dir {
            // One folder for each, when there are several.
            let own = dir.join(format!("{}", i + 1));
            record(&browser, Some(url), if urls.len() > 1 { &own } else { dir })?;
        }
    }
    say!("\n{:.0} s in all", start.elapsed().as_secs_f64());
    if let Some(file) = json_to {
        let models: Vec<&str> = MODELS.iter().map(|m| m.name()).collect();
        let full: Vec<u64> = MODELS.iter().map(|m| m.estimate(1920, 1080)).collect();
        let numbers = NUMBERS.with_borrow_mut(|(_, all)| std::mem::take(all));
        let all = json!({"models": models, "full_frame": full, "numbers": numbers});
        if let Err(e) = std::fs::write(&file, all.to_string()) {
            eprintln!("{}: {e}", file.display());
        }
    }
    Ok(())
}
