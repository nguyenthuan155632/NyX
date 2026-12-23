//! Against a real browser, with local pages only. Ignored by default, since
//! not every machine has one: `cargo test -p nyx-sight -- --ignored`.

use std::process::Command;
use std::time::{Duration, Instant};

use nyx_sight::capture::Frame;
use nyx_sight::coords::{Point, Rect};
use nyx_sight::diff::{Grid, Tolerance, compare};
use nyx_sight::{
    Browser, Capture, CaptureOptions, Cause, Encoding, Error, Image, LaunchOptions, ObserveOptions,
    Page, Sight, Viewport, Watch,
};
use serde_json::json;

#[path = "../testdata/complex.rs"]
mod complex;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn launch() -> Browser {
    Browser::launch(&LaunchOptions::default()).expect("an installed browser")
}

fn page(browser: &Browser, scale: f64, html: &str) -> Page {
    let viewport = Viewport {
        width: 1280,
        height: 800,
        scale,
    };
    let page = browser.new_page(viewport).unwrap();
    page.set_content(html).unwrap();
    page
}

fn watch(page: &Page) -> Watch {
    // Whole frames at full size, to compare them with the page.
    let observe = ObserveOptions {
        overview_edge: 4000,
        crop_edge: 4000,
        ..ObserveOptions::default()
    };
    Watch::start(page, CaptureOptions::default(), observe).unwrap()
}

/// Everything reported until nothing is for `quiet`.
fn drain(watch: &Watch, quiet: Duration) -> Vec<Sight> {
    let mut all = Vec::new();
    while let Some(sight) = watch.next(quiet).unwrap() {
        all.push(sight);
    }
    all
}

fn shot(page: &Page, part: Option<Rect<f64>>) -> Image {
    let mut image = Image::default();
    let file = page.screenshot(part, Encoding::Png).unwrap();
    image.decode(&file).unwrap();
    image
}

fn same(a: &Image, b: &Image) -> bool {
    let mut changed = Vec::new();
    let grid = Grid::new(a.width, a.height, 32);
    a.bounds() == b.bounds() && {
        compare(a, b, &grid, &Tolerance::EXACT, &mut changed);
        changed.iter().all(|&c| c == 0)
    }
}

/// An element's place in the viewport, cut to what is in view; empty if there
/// is no such element yet.
fn place(page: &Page, id: &str) -> Rect<f64> {
    let r = page
        .evaluate(&format!(
            "(r => [Math.max(r.left, 0), Math.max(r.top, 0), Math.min(r.right, innerWidth),
                Math.min(r.bottom, innerHeight)])(document.getElementById('{id}')?.getBoundingClientRect() ?? new DOMRect())"
        ))
        .unwrap();
    let v = |i: usize| r[i].as_f64().unwrap();
    Rect::new(v(0), v(1), v(2) - v(0), v(3) - v(1))
}

#[test]
#[ignore = "needs a browser"]
fn a_still_page_is_reported_once() {
    let browser = launch();
    let page = page(&browser, 1.0, "<h1>Still</h1>");
    let watch = watch(&page);
    let first = drain(&watch, ms(500));
    assert!(first.len() == 1 && first[0].observation.cause == Cause::First);
    assert!(same(
        &first[0].observation.views[0].image,
        &shot(&page, None)
    ));
    let before = watch.stats();
    assert!(watch.next(ms(3000)).unwrap().is_none());
    // The screenshot above may have made the browser draw once more.
    assert!(watch.stats().capture.received <= before.capture.received + 1);
}

/// From a pixel of a crop to a click that lands, on a scrolled page.
#[test]
#[ignore = "needs a browser"]
fn a_click_worked_out_from_a_crop_hits_the_button() {
    let browser = launch();
    for scale in [1.0, 2.0] {
        let page = page(
            &browser,
            scale,
            "<body style='height:5000px;margin:0'>
             <button id=b style='position:absolute;left:613px;top:1507px;width:24px;height:20px;
               border:0;background:#fff'></button>
             <script>hits=0;at=null;b.onclick=e=>{hits++;at=[e.offsetX,e.offsetY]}</script>",
        );
        page.evaluate("scrollTo(0, 1100)").unwrap();
        let watch = watch(&page);
        drain(&watch, ms(500));
        page.evaluate("b.style.background = 'rgb(255,0,0)'; 0")
            .unwrap();
        let sights = drain(&watch, ms(500));
        assert_eq!(sights.len(), 1);
        let o = &sights[0].observation;
        assert!(!o.overview);
        let view = &o.views[0];
        assert!(view.image.width < 300);

        // The first and last red pixel of the crop are the button's corners.
        let red: Vec<(u32, u32)> = (0..view.image.height)
            .flat_map(|y| (0..view.image.width).map(move |x| (x, y)))
            .filter(|(x, y)| {
                let at = (y * view.image.width + x) as usize * 3;
                view.image.rgb[at..at + 3] == [255, 0, 0]
            })
            .collect();
        assert_eq!(red.len(), 24 * 20);
        let (first, last) = (red[0], red[red.len() - 1]);
        let corner = Point::new(first.0 as f64, first.1 as f64);
        assert_eq!(
            view.map.image_to_document(corner),
            Point::new(613.0, 1507.0)
        );

        for (i, (x, y)) in [first, last].into_iter().enumerate() {
            let p = view.map.click(x, y);
            for kind in ["mousePressed", "mouseReleased"] {
                page.call(
                    "Input.dispatchMouseEvent",
                    json!({"type": kind, "x": p.x, "y": p.y, "button": "left", "clickCount": 1}),
                )
                .unwrap();
            }
            assert_eq!(page.evaluate("hits").unwrap(), i + 1);
        }
        // The middle of the last pixel, 23.5 by 19.5, as the page rounds it.
        assert_eq!(page.evaluate("at").unwrap(), json!([24, 20]));

        // A screenshot of the same place has the screen's own pixels.
        let close = shot(&page, Some(place(&page, "b")));
        assert_eq!(
            (close.width, close.height),
            ((24.0 * scale) as u32, (20.0 * scale) as u32)
        );
        assert!(
            close
                .rgb
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| *p == [255, 0, 0])
        );
    }
}

#[test]
#[ignore = "needs a browser"]
fn the_pace_is_kept_and_the_last_frame_always_arrives() {
    let browser = launch();
    let page = page(&browser, 1.0, "<h1 id=h>0</h1>");
    for fps in [10, 30] {
        let options = CaptureOptions {
            fps,
            ..CaptureOptions::default()
        };
        let capture = Capture::start(&page, options).unwrap();
        // Changes at every drawing for two seconds, then stops anywhere.
        page.evaluate(
            "n = 0; end = performance.now() + 2000;
             (function f() { h.textContent = ++n; if (performance.now() < end) requestAnimationFrame(f) })()",
        )
        .unwrap();
        let start = Instant::now();
        let mut frames: Vec<Frame> = Vec::new();
        while let Some(frame) = capture.next(ms(500)).unwrap() {
            frames.push(frame);
            if frames.len() > 3 {
                frames.remove(0);
            }
            assert!(
                frames
                    .windows(2)
                    .all(|w| w[0].id < w[1].id && w[0].drawn <= w[1].drawn)
            );
        }
        assert!(start.elapsed() >= ms(2000));
        let stats = capture.stats();
        let most = 2 * fps as u64 + 4;
        assert!(
            stats.received <= most && stats.received >= most * 6 / 10,
            "{fps}: {stats:?}"
        );
        assert_eq!(stats.dropped, 0);
        let (mut file, mut image) = (Vec::new(), Image::default());
        frames
            .last()
            .unwrap()
            .decode(&mut file, &mut image)
            .unwrap();
        assert!(same(&image, &shot(&page, None)));
    }
}

#[test]
#[ignore = "needs a browser"]
fn a_slow_consumer_gets_the_newest_frame() {
    let browser = launch();
    let page = page(&browser, 1.0, "<h1 id=h>0</h1>");
    let capture = Capture::start(&page, CaptureOptions::default()).unwrap();
    page.evaluate("n = 0; t = setInterval(() => { h.textContent = ++n; if (n == 60) clearInterval(t) }, 20); 0")
        .unwrap();
    // Looks away for the whole time.
    std::thread::sleep(ms(2500));
    let frame = capture.latest(ms(0)).unwrap().unwrap();
    let stats = capture.stats();
    assert!(stats.received > 20, "{stats:?}");
    assert_eq!(stats.dropped, stats.received - 1);
    let (mut file, mut image) = (Vec::new(), Image::default());
    frame.decode(&mut file, &mut image).unwrap();
    assert!(same(&image, &shot(&page, None)));
}

#[test]
#[ignore = "needs a browser"]
fn a_slow_reader_misses_nothing() {
    let browser = launch();
    let page = page(
        &browser,
        1.0,
        "<body style='margin:0'><script>
         for (let i = 0; i < 12; i++) document.write(`<div id=d${i} style='position:absolute;width:40px;
           height:40px;left:${i % 4 * 300}px;top:${(i / 4 | 0) * 250}px;background:#eee'></div>`)</script>",
    );
    let watch = watch(&page);
    drain(&watch, ms(500));
    for i in 0..12 {
        page.evaluate(&format!(
            "d{i}.style.background = 'rgb(0,0,{})'; 0",
            100 + i
        ))
        .unwrap();
        std::thread::sleep(ms(350));
    }
    let sights = drain(&watch, ms(700));
    // Four in the queue, and the rest added up.
    assert!((5..=6).contains(&sights.len()), "{}", sights.len());
    let truth = shot(&page, None);
    for i in 0..12u32 {
        let spot = Rect::new(i % 4 * 300, i / 4 * 250, 40, 40);
        let mut views = sights.iter().flat_map(|s| &s.observation.views);
        let newest = views.rfind(|v| v.map.part.contains(&spot)).unwrap();
        let inside = Rect::new(
            spot.x - newest.map.part.x,
            spot.y - newest.map.part.y,
            40,
            40,
        );
        assert_eq!(
            newest.image.crop(inside, 40, 40),
            truth.crop(spot, 40, 40),
            "{i}"
        );
    }
}

#[test]
#[ignore = "needs a browser"]
fn navigation_sends_a_whole_frame_even_of_the_same_page() {
    let browser = launch();
    let page = page(&browser, 1.0, "");
    let watch = watch(&page);
    drain(&watch, ms(500));
    for _ in 0..2 {
        page.navigate("data:text/html,<h1>Same</h1>").unwrap();
        let sights = drain(&watch, ms(700));
        assert_eq!(sights.len(), 1);
        assert_eq!(sights[0].observation.cause, Cause::Navigation);
    }
    page.set_viewport(Viewport {
        width: 900,
        height: 700,
        scale: 1.0,
    })
    .unwrap();
    let sights = drain(&watch, ms(700));
    let stats = watch.stats();
    let last = &sights
        .last()
        .unwrap_or_else(|| panic!("{stats:?}"))
        .observation;
    assert!(sights.iter().any(|s| s.observation.cause == Cause::Resize));
    assert_eq!(last.views[0].map.part, Rect::new(0, 0, 900, 700));
    // And whenever the reader asks for it, though nothing changes.
    watch.reset();
    let again = drain(&watch, ms(500));
    assert!(again.len() == 1 && again[0].observation.cause == Cause::Lost);
}

#[test]
#[ignore = "needs a browser"]
fn a_page_is_watched_while_another_is_in_front() {
    let browser = launch();
    let first = page(&browser, 1.0, "<h1 id=h>First</h1>");
    let watch = watch(&first);
    drain(&watch, ms(500));
    let _second = page(&browser, 1.0, "<h1>Second</h1>");
    drain(&watch, ms(500));
    first.evaluate("h.textContent = 'Changed'; 0").unwrap();
    assert_eq!(drain(&watch, ms(500)).len(), 1);
    assert!(!watch.stats().capture.hidden);
}

#[test]
#[ignore = "needs a browser"]
fn a_real_caret_goes_quiet() {
    let browser = launch();
    let page = page(&browser, 1.0, "<input id=i autofocus>");
    page.evaluate("i.focus()").unwrap();
    let watch = watch(&page);
    let mut count = 0;
    let start = Instant::now();
    while start.elapsed() < ms(12_000) {
        if watch.next(ms(500)).unwrap().is_some() {
            count += 1;
        }
    }
    // It did blink, and that was seen.
    assert!(watch.stats().observed >= 15, "{:?}", watch.stats());
    assert!(count <= 4, "{count}");
}

#[test]
#[ignore = "needs a browser"]
fn a_killed_browser_ends_every_wait() {
    let browser = launch();
    let page = page(&browser, 1.0, "<h1>Here</h1>");
    let watch = watch(&page);
    drain(&watch, ms(500));
    let profile = browser.profile().to_path_buf();
    assert!(profile.exists());
    let call = {
        let page = page.clone();
        std::thread::spawn(move || page.evaluate("new Promise(() => 0)"))
    };
    let next = std::thread::spawn(move || watch.next(Duration::from_secs(60)));
    std::thread::sleep(ms(200));
    let start = Instant::now();
    let killed = Command::new("/bin/kill")
        .args(["-9", &browser.pid().to_string()])
        .status();
    assert!(killed.unwrap().success());
    assert!(matches!(call.join().unwrap(), Err(Error::Closed(_))));
    assert!(matches!(next.join().unwrap(), Err(Error::Closed(_))));
    assert!(start.elapsed() < ms(2000), "{:?}", start.elapsed());
    drop(browser);
    assert!(!profile.exists());
}

/// Processes other than the browser do not get its pipes, and it is gone
/// with its profile when dropped.
#[test]
#[ignore = "needs a browser"]
fn nothing_leaks_and_nothing_stays() {
    // `ls` lists its own descriptors.
    let descriptors = || {
        let out = Command::new("/bin/ls").arg("/dev/fd").output().unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let before = descriptors();
    let browser = launch();
    assert_eq!(descriptors(), before);
    let (pid, profile) = (browser.pid().to_string(), browser.profile().to_path_buf());
    let running = || {
        Command::new("/bin/ps")
            .args(["-p", &pid])
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(running() && profile.exists());
    drop(browser);
    assert!(!running() && !profile.exists());
}

/// Every meaningful change on a busy page is reported, correctly, while the
/// endless ones on it are held back.
#[test]
#[ignore = "needs a browser"]
fn a_busy_page_is_followed() {
    let browser = launch();
    let page = browser.new_page(Viewport::default()).unwrap();
    page.set_content(complex::HTML).unwrap();
    let watch = watch(&page);
    // What a reader knows of the page, put together from what it is sent.
    let mut known = Image::default();
    let read = |known: &mut Image, wait: Duration| {
        let sight = watch.next(wait).unwrap();
        for v in sight.iter().flat_map(|s| &s.observation.views) {
            let part = v.map.part;
            if part == Rect::new(0, 0, 1920, 1080) {
                known.clone_from(&v.image);
                continue;
            }
            for y in 0..part.height as usize {
                let len = part.width as usize * 3;
                let to = (part.y as usize + y) * known.stride() + part.x as usize * 3;
                known.rgb[to..to + len].copy_from_slice(&v.image.rgb[y * len..][..len]);
            }
        }
        sight.is_some()
    };
    // The caret, the spinner and the chart never stop, so there is no quiet
    // to wait for.
    let settle = Instant::now();
    while settle.elapsed() < ms(4000) {
        read(&mut known, ms(100));
    }

    for step in complex::STEPS {
        page.evaluate(&format!("{}; 0", step.script)).unwrap();
        let shown = |known: &Image| {
            let r = place(&page, step.shows);
            if r.width <= 1.0 || r.height <= 1.0 {
                return false;
            }
            // Whole pixels inside the element.
            let (x, y) = (r.x.ceil() as u32, r.y.ceil() as u32);
            let (width, height) = ((r.x + r.width) as u32 - x, (r.y + r.height) as u32 - y);
            let part = Rect::new(x, y, width, height);
            let crop = |i: &Image| i.crop(part, width, height);
            same(&crop(known), &crop(&shot(&page, None)))
        };
        assert!(!shown(&known), "{} changed nothing", step.name);
        let start = Instant::now();
        while !(read(&mut known, ms(100)) && shown(&known)) {
            assert!(start.elapsed() < ms(4000), "{} was not reported", step.name);
        }
    }

    // Left alone, with everything endless still going on.
    while read(&mut known, ms(400)) {}
    let before = watch.stats().observed;
    let (start, mut reported) = (Instant::now(), 0);
    while start.elapsed() < ms(10_000) {
        reported += usize::from(read(&mut known, ms(200)));
    }
    let seen = watch.stats().observed - before;
    assert!(seen > 100, "only {seen} frames");
    assert!(reported <= 5, "{reported} observations of {seen} frames");
}
