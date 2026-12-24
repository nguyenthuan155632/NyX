//! Listens to the microphone and prints what happens until Ctrl-C.
//!
//! `cargo run -p nyx-voice --example listen -- [--model M] [--language L] [--levels]`
//!
//! The service bills every second this runs.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use nyx_voice::{Event, Key, Model, Options, Session};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

extern "C" fn interrupted(_signal: libc::c_int) {
    INTERRUPTED.store(true, Ordering::Relaxed);
}

fn main() {
    let mut options = Options::default();
    let mut levels = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => {
                let id = args.next().unwrap_or_default();
                options.model = Model::from_id(&id).expect("a known model");
            }
            "--language" => options.language = args.next(),
            "--levels" => levels = true,
            other => panic!("unknown argument {other}"),
        }
    }
    let handler: extern "C" fn(libc::c_int) = interrupted;
    // SAFETY: the handler only sets a flag.
    unsafe {
        libc::signal(libc::SIGINT, handler as libc::sighandler_t);
    }

    let start = Instant::now();
    let (to, events) = channel();
    let session = Session::start(options, Key::find, move |event| {
        let _ = to.send(event);
    });
    let mut session = Some(session);
    loop {
        if INTERRUPTED.load(Ordering::Relaxed)
            && let Some(session) = session.take()
        {
            session.finish();
        }
        let event = match events.recv_timeout(Duration::from_millis(100)) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let ms = start.elapsed().as_millis();
        match event {
            Event::Level(_) if !levels => {}
            Event::Stopped(why) => {
                println!("{ms:>6} ms  Stopped: {why}");
                break;
            }
            event => println!("{ms:>6} ms  {event:?}"),
        }
    }
}
