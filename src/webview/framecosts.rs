//! What pictures of a page cost NyX, in either engine: those an agent asks for,
//! and those that are looked at while it waits for a change. Numbers only for a
//! release build:
//!
//! ```text
//! cargo test --release -p nyx --test webkit -- --ignored frames
//! cargo test --release -p nyx --bin nyx chrome_frames -- --ignored --nocapture
//! ```

use std::time::{Duration, Instant};

use super::compare::{Both, Meter};
use super::testsite::Server;

/// How often each is done; what is told is the middle one.
const TIMES: usize = 9;
/// How long a page is watched that does not change.
const WATCHED: Duration = Duration::from_secs(6);

pub trait Costs: Both {
    /// What the main thread worked so far, and the longest it did at one go
    /// since this was last asked, in which all of NyX stands still. `None`: this
    /// rig has no such thread.
    fn main_thread(&mut self) -> Option<[Duration; 2]>;
}

fn ms(time: Duration) -> String {
    format!("{:.1} ms", time.as_secs_f64() * 1e3)
}

fn middle(mut all: Vec<Duration>) -> Duration {
    all.sort();
    all[all.len() / 2]
}

/// A table of sixty rows, and at `/turns` something in it that never rests.
fn orders(path: &str) -> String {
    let rows: String = (0..60).map(|i| format!("<tr><td>Order {i}<td>Customer {}<td id=c{i}>Paid<td>{} USD", i * 37 % 91, i * 113 % 997)).collect();
    // Inside of one tile of those that pictures are compared by, and turned by
    // a script: of what a style turns WebKit may give a picture from before.
    let turns = "<div id=t style='position:fixed;left:963px;top:35px;width:20px;height:20px;border:3px solid #ccc;border-top-color:#000;border-radius:50%'></div>
        <script>setInterval(() => t.style.transform = `rotate(${performance.now() / 1100 % 1}turn)`, 30)</script>";
    let turns = if path == "/turns" { turns } else { "" };
    format!("<!doctype html><title>Orders</title><style>td {{ padding: 6px 20px; border-bottom: 1px solid #ddd }}</style><table>{rows}</table>{turns}")
}

fn change(n: usize) -> String {
    format!("document.getElementById('c5').textContent = 'State {n}'")
}

pub fn frames(rig: &mut impl Costs) {
    let server = Server::start(|r, _| (String::new(), orders(&r.path)));
    let file = rig.file("frame.png");
    let file = file.to_str().unwrap();
    for (w, h) in [(1000.0, 700.0), (1600.0, 1000.0)] {
        rig.place(w, h);
        rig.web(&["open", &server.url("/")], None);
        rig.web(&["wait", "--quiet"], Some(Duration::from_secs(3)));
        let meter = Meter::start(rig.pids());
        for (name, words, changes) in [
            ("whole", &["shot", file][..], false),
            ("small", &["shot", "--small", file], false),
            ("no changes", &["shot", "--changes", file], false),
            ("one change", &["shot", "--changes", file], true),
        ] {
            let (mut took, mut worked, mut longest) = (Vec::new(), Vec::new(), Vec::new());
            for n in 0..TIMES {
                if changes {
                    rig.js(&format!("{}; ''", change(n))).unwrap();
                    rig.rest(Duration::from_millis(60));
                }
                let before = rig.main_thread();
                let began = Instant::now();
                let said = rig.web(words, None);
                took.push(began.elapsed());
                assert!(said.starts_with("ok") && said.contains("nothing changed") == (name == "no changes"), "{said}");
                if let (Some([before, _]), Some([after, most])) = (before, rig.main_thread()) {
                    worked.push(after - before);
                    longest.push(most);
                }
            }
            let main = if worked.is_empty() { String::new() } else { format!(", the main thread worked {}, at one go {}", ms(middle(worked)), ms(middle(longest))) };
            println!("= {w}x{h} {name}: {}{main}", ms(middle(took)));
        }
        println!("= {w}x{h}: NyX held {} MB at the most", meter.end().memory[0] >> 20);
        for (path, what) in [("/", "a still page"), ("/turns", "one with a spinner")] {
            rig.web(&["open", &server.url(path)], None);
            rig.web(&["wait", "--quiet"], Some(Duration::from_secs(3)));
            rig.web(&["shot", "--small", file], None);
            let (meter, main, since) = (Meter::start(rig.pids()), rig.main_thread(), Instant::now());
            let said = rig.web(&["wait", "--changed"], Some(WATCHED));
            let (secs, now, used) = (since.elapsed().as_secs_f64(), rig.main_thread(), meter.end());
            assert!(said.starts_with("timed-out"), "{said}");
            let share = |time: Duration| format!("{:.1} %", time.as_secs_f64() / secs * 100.0);
            let main = main.zip(now).map(|(before, now)| format!(" (its main thread {})", share(now[0] - before[0]))).unwrap_or_default();
            println!("= {w}x{h} waiting on {what}: of a core NyX {}{main}, the engine {}", share(used.here), share(used.engine));
            // From the change until it is told, with the time it has to rest.
            let told = (0..5).map(|n| {
                rig.js(&format!("setTimeout(() => {{ {} }}, 400); ''", change(n + 100))).unwrap();
                let since = Instant::now();
                let said = rig.web(&["wait", "--changed"], Some(Duration::from_secs(8)));
                assert!(said.starts_with("ok  what is in view changed"), "{said}");
                since.elapsed().saturating_sub(Duration::from_millis(400))
            });
            println!("= {w}x{h} a change on {what} is told after {}", ms(middle(told.collect())));
        }
    }
}
