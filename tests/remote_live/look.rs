//! What a phone sees of the Mac: a page of a small site, the window it is in, and
//! notes with pictures. With `NYX_SHOTS` the pictures are kept in that folder, to be
//! looked at. The test of a Chrome page needs Google Chrome.

use std::io::{Read, Write};
use std::net::TcpListener;

use nyx_remote::{LookAct, LookKey, LookKind, LookNav, LookOffer, LookTarget, PhoneNote, Shot};

use super::*;

const WAIT: Duration = Duration::from_secs(8);

/// Its title says what was done in it, and the title of a page is told.
const PAGE: &str = r#"<!doctype html><title>Start</title><style>body{margin:0;background:#cfe8cf;height:3000px}
button,input,a{position:absolute;left:10%;width:40%;height:50px;font:20px sans-serif}</style>
<button style="top:20px" onclick="document.title=textContent='Pressed '+(++n)">Press</button>
<input style="top:90px" aria-label=Name oninput="document.title='Typed '+value" onkeydown="if (event.key=='Enter') document.title='Sent '+value">
<a style="top:160px" href="/next">Next</a>
<script>let n = 0</script>"#;
const NEXT: &str = "<!doctype html><title>Next page</title><body style='background:#e8cfcf'>next";

/// The port of a site with these two pages, for as long as the test runs.
fn site() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            std::thread::spawn(move || {
                let mut asked = [0; 4096];
                let got = stream.read(&mut asked).unwrap_or(0);
                let page = if asked[..got].starts_with(b"GET /next ") { NEXT } else { PAGE };
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
            });
        }
    });
    port
}

fn keep(name: &str, shot: &Shot) {
    println!("{name}: {} bytes, {}x{} of {}x{}", shot.data.len(), shot.width, shot.height, shot.of.width, shot.of.height);
    if let Some(dir) = std::env::var_os("NYX_SHOTS") {
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.jpg")), &shot.data).unwrap();
    }
}

/// It is a whole picture with the shape of what it is of, and no larger than was
/// asked for.
fn is_good(shot: &Shot, max: u32) {
    assert!(shot.data.starts_with(&[0xff, 0xd8]) && shot.data.ends_with(&[0xff, 0xd9]) || shot.data.starts_with(b"\x89PNG") && shot.data.ends_with(b"IEND\xae\x42\x60\x82"));
    assert!(shot.width.max(shot.height) <= max);
    let shape = |w: u32, h: u32| f64::from(w) / f64::from(h);
    assert!((shape(shot.width, shot.height) - shape(shot.of.width, shot.of.height)).abs() < 0.02, "{shot:?}");
}

/// The page has this title by now. Nothing else is taken from `session`.
fn titled(session: &Session, page: u64, title: &str) {
    let end = Instant::now() + WAIT;
    let mut last = String::new();
    while Instant::now() < end {
        let offers = session.look_targets(WAIT).unwrap();
        last = offers.iter().find_map(|offer| if let LookOffer::Pane { id, title, .. } = offer && *id == page { Some(title.clone()) } else { None }).unwrap_or_default();
        if last == title {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("it is called {last:?}, not {title:?}");
}

/// How long it takes until the next picture of `target`.
fn next_shot(session: &Session, target: LookTarget) -> (Shot, Duration) {
    let began = Instant::now();
    while began.elapsed() < SECS(20) {
        match session.next_event(SECS(1)) {
            Some(Event::Look { target: of, shot }) if of == target => return (shot, began.elapsed()),
            Some(Event::LookFailed { error, .. }) => panic!("{error}"),
            _ => {}
        }
    }
    panic!("no picture came");
}

/// The next picture of `target` for which `is` holds.
fn shot_where(session: &Session, target: LookTarget, is: impl Fn(&Shot) -> bool) -> Shot {
    let end = Instant::now() + SECS(20);
    while Instant::now() < end {
        let (shot, took) = next_shot(session, target);
        println!("after scrolling: {took:?}, {} bytes", shot.data.len());
        if is(&shot) {
            return shot;
        }
    }
    panic!("the page did not scroll");
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_phone_sees_a_page_and_does_something_in_it() {
    let (addr, paired) = paired("Looking phone");
    let (session, terminal) = in_a_new_tab(&addr, &paired);
    assert!(session.welcome().features.iter().any(|name| name == feature::LOOK));
    let port = site();
    answer(&session, terminal, &format!("\"$NYX_BIN\" web open http://127.0.0.1:{port}/ > ~/opened.txt 2>&1")).unwrap();
    let page = until(&session, "the page", |w| {
        w.windows.iter().flat_map(|w| &w.tabs).find(|tab| tab.panes.iter().any(|p| p.id == terminal))?.panes.iter().find(|p| p.kind == Kind::Web && p.name == "Start").map(|p| p.id)
    });
    let target = LookTarget::pane(page);
    let offers = session.look_targets(WAIT).unwrap();
    println!("{offers:#?}");
    assert!(offers.iter().any(|offer| matches!(offer, LookOffer::Pane { id, title, url: Some(url), .. } if *id == page && title == "Start" && *url == format!("http://127.0.0.1:{port}/"))));
    assert!(offers.iter().any(|offer| matches!(offer, LookOffer::Window { .. })) && offers.iter().any(|offer| matches!(offer, LookOffer::Screen { .. })));

    let shot = session.look_shot(target, 600, WAIT).unwrap();
    keep("page", &shot);
    is_good(&shot, 600);
    let height = f64::from(shot.of.height);

    // Seldom, so that what comes sooner came for what was done.
    session.look_watch(target, 600, SECS(10), WAIT).unwrap();
    next_shot(&session, target);
    session.look_tap(target, 0.3, 45.0 / height, WAIT).unwrap();
    println!("after a tap: {:?}", next_shot(&session, target).1);
    titled(&session, page, "Pressed 1");
    session.look_tap(target, 0.3, 115.0 / height, WAIT).unwrap();
    session.look_text(target, "Lan", WAIT).unwrap();
    titled(&session, page, "Typed Lan");
    session.look_key(target, LookKey::Backspace, WAIT).unwrap();
    titled(&session, page, "Typed La");
    session.look_key(target, LookKey::Enter, WAIT).unwrap();
    titled(&session, page, "Sent La");
    // A page that is covered hears of no scrolling, but the picture has it: further down
    // is nothing but the ground. A picture from before may still come on a busy Mac, and
    // one that is the same as the last is not sent.
    session.look_scroll(target, 0.0, 0.5, WAIT).unwrap();
    let down = shot_where(&session, target, |now| now.data.len() * 4 < shot.data.len() * 3);
    keep("down", &down);
    session.look_scroll(target, 0.0, -5.0, WAIT).unwrap();
    shot_where(&session, target, |now| now.data.len() * 3 > down.data.len() * 4);
    session.look_tap(target, 0.3, 185.0 / height, WAIT).unwrap();
    titled(&session, page, "Next page");
    let (shot, took) = next_shot(&session, target);
    println!("after a link: {took:?}");
    keep("next", &shot);
    assert!(took < SECS(8), "it waited for its time");
    session.look_nav(target, LookNav::Back, WAIT).unwrap();
    // The page is as it was left.
    titled(&session, page, "Sent La");
    session.look_nav(target, LookNav::Forward, WAIT).unwrap();
    titled(&session, page, "Next page");
    session.look_nav(target, LookNav::Reload, WAIT).unwrap();
    session.look_unwatch(target, WAIT).unwrap();

    // The agent goes on in its page as after the person at the Mac.
    // On a busy Mac it is not loaded again at once.
    let reads = |_| {
        answer(&session, terminal, "\"$NYX_BIN\" web read > ~/read.txt 2>&1").unwrap();
        std::thread::sleep(SECS(2));
        let read = std::fs::read_to_string(home("read.txt")).unwrap();
        println!("{read}");
        read.contains("next")
    };
    assert!((0..5).any(reads));

    let window = offers.iter().find_map(|offer| if let LookOffer::Window { id, .. } = offer { Some(*id) } else { None }).unwrap();
    let shot = session.look_shot(LookTarget::window(window), 1200, WAIT).unwrap();
    keep("window", &shot);
    is_good(&shot, 1200);
    for act in [LookAct::Tap { x: 0.5, y: 0.5 }, LookAct::Text("x".into())] {
        let why = match act {
            LookAct::Tap { x, y } => session.look_tap(LookTarget::window(window), x, y, WAIT),
            _ => session.look_text(LookTarget::window(window), "x", WAIT),
        };
        assert!(why.unwrap_err().to_string().contains("View only"));
    }
    // No phone sees the code for another one.
    let mut pairing = nyx(&["remote", "pair"]).stdout(Stdio::piped()).spawn().unwrap();
    let mut lines = BufReader::new(pairing.stdout.take().unwrap()).lines().map(Result::unwrap);
    assert!(lines.any(|line| line.starts_with("Link: ")));
    assert!(session.look_shot(LookTarget::window(window), 1200, WAIT).unwrap_err().to_string().contains("shows a code that pairs a phone"));
    session.look_shot(target, 1200, WAIT).unwrap();
    pairing.kill().unwrap();
    pairing.wait().unwrap();
    let end = Instant::now() + SECS(20);
    while session.look_shot(LookTarget::window(window), 1200, WAIT).is_err() {
        assert!(Instant::now() < end, "it can be seen again");
        std::thread::sleep(SECS(1));
    }
    assert!(session.look_shot(LookTarget::pane(terminal), 600, WAIT).unwrap_err().to_string().contains("no web page"));
    assert!(session.look_shot(LookTarget::pane(999_999), 600, WAIT).is_err());

    // What the page shows is sent with one command.
    session.notes_clear(WAIT).unwrap();
    session.notes_watch(WAIT).unwrap();
    answer(&session, terminal, "\"$NYX_BIN\" remote show --page --title 'The next page' > ~/shown.txt 2>&1; echo \"end $?\" >> ~/shown.txt").unwrap();
    let note = note(&session, "The next page");
    assert_eq!(note.pane, Some(terminal));
    let shot = session.note_picture(note.id, 300, WAIT).unwrap();
    keep("note", &shot);
    is_good(&shot, 300);
    std::thread::sleep(SECS(1));
    assert_eq!(std::fs::read_to_string(home("shown.txt")).unwrap(), "end 0\n", "it says nothing");
    answer(&session, terminal, "\"$NYX_BIN\" web shot ~/shot.png | \"$NYX_BIN\" remote show --title 'By a pipe' -").unwrap();
    assert!(self::note(&session, "By a pipe").picture.is_some());
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

/// The next note with this title.
fn note(session: &Session, title: &str) -> PhoneNote {
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        if let Some(Event::Note { note }) = session.next_event(SECS(1))
            && note.title == title
        {
            println!("{note:?}");
            return note;
        }
    }
    panic!("the note {title:?} never came");
}

/// A PNG that macOS has, larger than a phone asks for.
const PICTURE: &str = "/System/Library/CoreServices/DefaultDesktop.heic";

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_note_comes_and_is_there_for_a_phone_that_comes_later() {
    let png = home("picture.png");
    assert!(Command::new("sips").args(["-s", "format", "png", "-z", "900", "1600", PICTURE, "--out"]).arg(&png).stdout(Stdio::null()).status().unwrap().success());
    let shows = |args: &[&str], input: Option<&std::path::Path>| {
        let mut command = nyx(&["remote", "show"]);
        command.args(args).env_remove("NYX_PANE").env_remove("NYX_SOCKET");
        if let Some(input) = input {
            command.stdin(std::fs::File::open(input).unwrap());
        }
        let out = command.output().unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        println!("{args:?}: {} {said:?}", out.status);
        (out.status.success(), said)
    };
    let (addr, paired) = paired("Reading phone");
    let session = Session::connect(&addr, &paired.credentials(), "test", SECS(5)).unwrap();
    session.notes_clear(WAIT).unwrap();
    drop(session);
    std::thread::sleep(SECS(1));
    // Nobody is there to see it.
    let (ok, said) = shows(&["--text", "While you were away\nTwo tests failed"], None);
    assert!(ok && said.contains("no phone is connected"));
    let session = Session::connect(&addr, &paired.credentials(), "test", SECS(5)).unwrap();
    session.notes_watch(WAIT).unwrap();
    let first = note(&session, "While you were away");
    assert_eq!((first.text.as_deref(), first.pane, first.picture), (Some("Two tests failed"), None, None));

    assert_eq!(shows(&["--title", "Desk", png.to_str().unwrap()], None), (true, String::new()));
    let desk = note(&session, "Desk");
    assert_eq!(desk.picture.map(|size| (size.width, size.height)), Some((1600, 900)));
    let shot = session.note_picture(desk.id, 400, WAIT).unwrap();
    keep("desk", &shot);
    is_good(&shot, 400);
    assert_eq!((shot.width, shot.height), (400, 225));
    assert_eq!(shows(&["-"], Some(&png)), (true, String::new()));
    note(&session, "Picture");

    for (args, why) in [(&["/bin/ls"][..], "picture"), (&["/nowhere.png"], "/nowhere.png"), (&["--pane", "--text", "x"], "NyX pane"), (&[], "usage")] {
        let (ok, said) = shows(args, None);
        assert!(!ok && said.contains(why), "{args:?}: {said}");
    }
    // Another connection gets them again.
    drop(session);
    let session = Session::connect(&addr, &paired.credentials(), "test", SECS(5)).unwrap();
    session.notes_watch(WAIT).unwrap();
    assert_eq!(note(&session, "While you were away").id, first.id);
    assert_eq!(note(&session, "Desk").id, desk.id);
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

/// The whole screen: `NYX_SCREEN` says what the NyX that runs is to answer, a part of
/// its refusal, or `picture`.
#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_screen_is_seen_only_when_it_may_be() {
    let expected = std::env::var("NYX_SCREEN").unwrap_or_else(|_| "Let phones see the whole screen".into());
    let (addr, paired) = paired("Screen phone");
    let session = Session::connect(&addr, &paired.credentials(), "test", SECS(5)).unwrap();
    let offers = session.look_targets(WAIT).unwrap();
    println!("{offers:#?}");
    let screen = offers.iter().find_map(|offer| if let LookOffer::Screen { id, .. } = offer { Some(*id) } else { None }).unwrap();
    let target = LookTarget { kind: LookKind::Screen, id: screen };
    match session.look_shot(target, 1200, SECS(15)) {
        Ok(shot) => {
            assert_eq!(expected, "picture", "it was sent");
            keep("screen", &shot);
            is_good(&shot, 1200);
        }
        Err(why) => {
            println!("{why}");
            assert!(why.to_string().contains(&expected), "{why}");
        }
    }
    assert!(session.look_tap(target, 0.5, 0.5, WAIT).unwrap_err().to_string().contains("View only"));
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

/// With a private tab open (⌥⌘N) in one of the windows, which only a person can do.
#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_private_page_is_not_seen_nor_what_shows_it() {
    let (addr, paired) = paired("Prying phone");
    let session = Session::connect(&addr, &paired.credentials(), "test", SECS(5)).unwrap();
    session.request(Request::Watch, SECS(5)).unwrap().outcome().unwrap();
    let all = until(&session, "a workspace", |w| Some(w.clone()));
    let is = |pane: &&Pane| pane.kind == Kind::Web && pane.name == "Private";
    let found = all.windows.iter().find_map(|w| Some((w.id, w.tabs.iter().flat_map(|t| &t.panes).find(is)?.id)));
    if let Some((window, page)) = found {
        let offers = session.look_targets(WAIT).unwrap();
        println!("{offers:#?}");
        assert!(!offers.iter().any(|offer| matches!(offer, LookOffer::Pane { id, .. } if *id == page)));
        let screen = offers.iter().find_map(|offer| if let LookOffer::Screen { id, .. } = offer { Some(*id) } else { None }).unwrap();
        for target in [LookTarget::pane(page), LookTarget::window(window), LookTarget { kind: LookKind::Screen, id: screen }] {
            let why = session.look_shot(target, 600, WAIT).unwrap_err().to_string();
            println!("{target:?}: {why}");
            assert!(why.contains("private") || target.kind == LookKind::Screen, "{why}");
        }
        for why in [session.look_tap(LookTarget::pane(page), 0.5, 0.5, WAIT), session.look_nav(LookTarget::pane(page), LookNav::Reload, WAIT)] {
            assert!(why.unwrap_err().to_string().contains("private"));
        }
    } else {
        println!("skipped: no private tab is open");
    }
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_page_in_chrome_does_the_same() {
    let (addr, paired) = paired("Chrome phone");
    let (session, terminal) = in_a_new_tab(&addr, &paired);
    let port = site();
    answer(&session, terminal, &format!("\"$NYX_BIN\" web open --chrome http://127.0.0.1:{port}/ > ~/opened.txt 2>&1")).unwrap();
    let page = until(&session, "the page", |w| {
        w.windows.iter().flat_map(|w| &w.tabs).find(|tab| tab.panes.iter().any(|p| p.id == terminal))?.panes.iter().find(|p| p.kind == Kind::Web && p.name == "Start").map(|p| p.id)
    });
    let target = LookTarget::pane(page);
    let reads = |what: &str| {
        let end = Instant::now() + WAIT;
        let mut read = String::new();
        while Instant::now() < end {
            answer(&session, terminal, "\"$NYX_BIN\" web read > ~/read.txt 2>&1").unwrap();
            std::thread::sleep(SECS(1));
            read = std::fs::read_to_string(home("read.txt")).unwrap();
            if read.contains(what) {
                return;
            }
        }
        panic!("no {what:?} in {read}");
    };
    let shot = session.look_shot(target, 600, WAIT).unwrap();
    is_good(&shot, 600);
    let height = f64::from(shot.of.height);
    session.look_tap(target, 0.3, 45.0 / height, WAIT).unwrap();
    titled(&session, page, "Pressed 1");
    reads("Pressed 1");
    session.look_tap(target, 0.3, 115.0 / height, WAIT).unwrap();
    session.look_text(target, "Lan", WAIT).unwrap();
    session.look_key(target, LookKey::Backspace, WAIT).unwrap();
    reads("Name: La]");
    session.look_scroll(target, 0.0, 0.5, WAIT).unwrap();
    let down = session.look_shot(target, 600, WAIT).unwrap();
    keep("chrome", &down);
    assert_ne!(down.data, shot.data);
    session.look_scroll(target, 0.0, -5.0, WAIT).unwrap();
    std::thread::sleep(SECS(1));
    session.look_watch(target, 600, SECS(10), WAIT).unwrap();
    next_shot(&session, target);
    session.look_tap(target, 0.3, 185.0 / height, WAIT).unwrap();
    println!("after a link: {:?}", next_shot(&session, target).1);
    titled(&session, page, "Next page");
    session.look_nav(target, LookNav::Back, WAIT).unwrap();
    titled(&session, page, "Start");
    session.look_nav(target, LookNav::Forward, WAIT).unwrap();
    titled(&session, page, "Next page");
    session.look_nav(target, LookNav::Reload, WAIT).unwrap();
    reads("next");
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
