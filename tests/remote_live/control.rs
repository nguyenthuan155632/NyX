//! A phone that wants to control the Mac, and is refused. It needs a NyX of its own
//! without the Accessibility permission, built with `cargo build`: only such a one turns
//! the switch as the file `control-test` in its state folder says, and only as a phone
//! comes. It starts without `session.toml`, as no phone sees a window with a pane that is
//! kept on the Mac. Nothing is tried where NyX has that permission.
//!
//! The second test needs one that was started with `NYX_HAND_LOG`, the path of a file, and
//! the same for itself: such a NyX writes there what it would do, and does none of it.

use nyx_remote::{LookButton, LookMods, LookOffer, LookPlace, LookTarget};

use super::*;

const WAIT: Duration = Duration::from_secs(8);

fn switch(on: Option<bool>) {
    let state = home("Library/Application Support/Nyx");
    // macOS is not to ask anybody about a test.
    for asked in ["control-asked", "screen-asked"] {
        std::fs::write(state.join(asked), "").unwrap();
    }
    let file = state.join("control-test");
    match on {
        Some(on) => std::fs::write(file, if on { "on" } else { "off" }).unwrap(),
        None => drop(std::fs::remove_file(file)),
    }
}

/// Another connection of this phone, at which the switch is turned.
fn comes(addr: &str, paired: &Paired) -> Session {
    let session = Session::connect(addr, &paired.credentials(), "test", SECS(5)).unwrap();
    std::thread::sleep(SECS(1));
    session
}

/// The window and the screen that are offered, neither of which takes anything.
fn offered(session: &Session) -> Option<(LookTarget, LookTarget)> {
    let offers = session.look_targets(WAIT).unwrap();
    let takes = offers.iter().any(|offer| matches!(offer, LookOffer::Window { acts: true, .. } | LookOffer::Screen { acts: true, .. }));
    let window = offers.iter().find_map(|offer| if let LookOffer::Window { id, .. } = offer { Some(LookTarget::window(*id)) } else { None });
    let screen = offers.iter().find_map(|offer| if let LookOffer::Screen { id, .. } = offer { Some(LookTarget::screen(*id)) } else { None });
    (!takes).then(|| (window.unwrap(), screen.unwrap()))
}

/// Why each kind of thing is refused, which is the same for all.
fn refused(session: &Session, target: LookTarget) -> String {
    let (from, to) = (LookPlace { x: 0.4, y: 0.4 }, LookPlace { x: 0.5, y: 0.5 });
    let all = [
        session.look_press(target, to, LookButton::Right, 1, LookMods::NONE, WAIT),
        session.look_drag(target, from, to, Duration::from_millis(100), WAIT),
        session.look_move(target, to, WAIT),
        session.look_text(target, "x", WAIT),
        session.look_key_with(target, TermKey::Function(5), LookMods::NONE, WAIT),
        session.look_scroll(target, 0.0, 0.1, WAIT),
    ];
    let mut why: Vec<String> = all.into_iter().map(|done| done.unwrap_err().to_string()).collect();
    why.dedup();
    assert_eq!(why.len(), 1, "{why:?}");
    println!("{target:?}: {}", why[0]);
    why.remove(0)
}

#[test]
#[ignore = "needs a NyX built for tests; see the top of the file"]
fn a_phone_controls_nothing_without_the_switch_and_the_permission() {
    switch(None);
    let (addr, first) = paired("Hand");
    let session = comes(&addr, &first);
    let Some((window, screen)) = offered(&session) else { panic!("the switch is on already") };
    for target in [window, screen] {
        assert!(refused(&session, target).contains("View only: turn on “Let phones control the whole screen”"));
    }
    drop(session);

    switch(Some(true));
    let session = comes(&addr, &first);
    switch(None);
    let Some(_) = offered(&session) else {
        switch(Some(false));
        drop(comes(&addr, &first));
        switch(None);
        return println!("skipped: this NyX has the Accessibility permission, so nothing is tried");
    };
    for target in [window, screen] {
        assert!(refused(&session, target).contains("Look at the screen from this phone first"));
    }
    session.look_shot(window, 600, WAIT).unwrap();
    assert!(refused(&session, window).contains("NyX needs Accessibility permission on this Mac: System Settings"));
    // The badge is in the window by now, for whoever looks at the pictures.
    std::thread::sleep(SECS(1));
    look::keep("controlled", &session.look_shot(window, 1600, WAIT).unwrap());

    // One that was paired since then has nothing of it.
    let (_, later) = paired("Later");
    let other = comes(&addr, &later);
    other.look_shot(window, 600, WAIT).unwrap();
    assert!(refused(&other, window).contains("paired after"));
    drop((session, other));

    switch(Some(false));
    let session = comes(&addr, &first);
    switch(None);
    session.look_shot(window, 600, WAIT).unwrap();
    assert!(refused(&session, window).contains("View only"));
    for phone in [first, later] {
        told(&["remote", "remove", &phone.device_id.to_string()]);
    }
}

/// What the hand did since the last look at it.
struct Log(std::path::PathBuf, usize);

impl Log {
    fn since(&self) -> Vec<String> {
        std::fs::read_to_string(&self.0).unwrap_or_default().lines().skip(self.1).map(String::from).collect()
    }

    /// Something is done by now.
    fn begins(&self) {
        let end = Instant::now() + WAIT;
        while self.since().len() < 10 {
            assert!(Instant::now() < end, "nothing is done");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// It went down once, and is up at the end; and nothing more comes.
    fn let_go(&mut self) {
        // A phone that is removed hears it before the hand has.
        std::thread::sleep(Duration::from_millis(200));
        let done = self.since();
        println!("{} steps, and at the end {}", done.len(), done.last().unwrap());
        assert!(done.iter().filter(|step| step.starts_with("Down")).count() == 1 && done.last().unwrap().starts_with("Up"), "{done:#?}");
        assert!(done.len() < 200, "it went on to its end");
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(self.since().len(), done.len());
        self.1 += done.len();
    }
}

#[test]
#[ignore = "needs a NyX built for tests; see the top of the file"]
fn what_a_phone_does_ends_as_soon_as_it_may_not_go_on() {
    let Some(path) = std::env::var_os("NYX_HAND_LOG") else { return println!("skipped: no NYX_HAND_LOG") };
    let mut log = Log(path.into(), 0);
    log.1 = log.since().len();
    switch(None);
    let (addr, phone) = paired("Hand");
    let (_, other) = paired("Other hand");
    switch(Some(true));
    let session = comes(&addr, &phone);
    switch(None);
    let watcher = Session::connect(&addr, &phone.credentials(), "test", SECS(5)).unwrap();
    let screen = watcher.look_targets(WAIT).unwrap().iter().find_map(|offer| if let LookOffer::Screen { id, acts: true, .. } = offer { Some(LookTarget::screen(*id)) } else { None }).expect("a screen that takes something");
    let (from, to) = (LookPlace { x: 0.1, y: 0.1 }, LookPlace { x: 0.9, y: 0.9 });
    let drags = |session: &Session| session.look_drag(screen, from, to, SECS(5), WAIT).unwrap_err().to_string();
    assert!(drags(&session).contains("Look at the screen from this phone first") && log.since().is_empty());

    // The phone looks away.
    watcher.look_watch(screen, 600, SECS(10), WAIT).unwrap();
    std::thread::scope(|scope| {
        let drag = scope.spawn(|| drags(&session));
        log.begins();
        watcher.look_unwatch(screen, WAIT).unwrap();
        assert!(drag.join().unwrap().contains("Look at the screen"));
    });
    log.let_go();
    // It is stopped at the Mac, and what waited is not done.
    watcher.look_watch(screen, 600, SECS(10), WAIT).unwrap();
    std::thread::scope(|scope| {
        let drag = scope.spawn(|| drags(&session));
        log.begins();
        let waits = scope.spawn(|| watcher.look_text(screen, "never", WAIT).unwrap_err().to_string());
        switch(Some(false));
        drop(comes(&addr, &other));
        assert!(drag.join().unwrap().contains("Control was stopped on the Mac") && waits.join().unwrap().contains("View only"));
    });
    log.let_go();
    // It is removed.
    switch(Some(true));
    drop(comes(&addr, &other));
    switch(None);
    std::thread::scope(|scope| {
        let drag = scope.spawn(|| session.look_drag(screen, from, to, SECS(5), WAIT).is_err());
        log.begins();
        told(&["remote", "remove", &phone.device_id.to_string()]);
        assert!(drag.join().unwrap());
    });
    log.let_go();
    switch(Some(false));
    drop(comes(&addr, &other));
    switch(None);
    told(&["remote", "remove", &other.device_id.to_string()]);
}
