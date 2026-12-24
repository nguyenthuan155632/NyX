//! Runs a session on a sound file, as fast as it would be spoken, and prints
//! each event with its time.
//!
//! `cargo run -p nyx-voice --example transcribe -- FILE.wav [--model M]
//! [--language L] [--manual] [--finish]`
//!
//! The file is 16-bit PCM. Up to 2.5 seconds of silence follow it, so that the
//! pause at the end can be found; they are billed like the file. `--manual`
//! opens the session for commits only, and commits where the file ends.
//! `--finish` ends the session there, as the app does when the person is done
//! speaking: the last text must still come.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use nyx_voice::source::{Feed, Source};
use nyx_voice::{Event, Key, Model, Options, Segments, Session};

const PART: Duration = Duration::from_millis(100);

enum Note {
    Event(Event),
    FileEnded,
    /// All the sound given to the session. Once that is open, all of it is
    /// sent and billed, but for what is on its way when it ends.
    Pushed(Duration),
}

struct File {
    rate: u32,
    samples: Vec<i16>,
    notes: Sender<(Instant, Note)>,
    stopped: Arc<AtomicBool>,
}

impl Source for File {
    fn allowed(&self) -> Option<bool> {
        Some(true)
    }

    fn ask(&self, answer: Box<dyn Fn(bool) + Send>) {
        answer(true);
    }

    fn start(&mut self, feed: Feed) -> Result<u32, String> {
        let part = self.rate as usize / 10;
        let mut samples = std::mem::take(&mut self.samples);
        samples.resize(samples.len().next_multiple_of(part), 0);
        let (notes, stopped) = (self.notes.clone(), self.stopped.clone());
        std::thread::spawn(move || {
            let mut next = Instant::now();
            let mut parts = samples.chunks(part);
            let mut ended = false;
            let mut pushed = 0;
            while !stopped.load(Ordering::Relaxed) {
                // A part is there once it was spoken to its end.
                next += PART;
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                pushed += 1;
                match parts.next() {
                    Some(part) => feed.push(part.to_vec()),
                    None => {
                        if !std::mem::replace(&mut ended, true) {
                            let _ = notes.send((Instant::now(), Note::FileEnded));
                        }
                        feed.push(vec![0; part]);
                    }
                }
            }
            let _ = notes.send((Instant::now(), Note::Pushed(PART * pushed)));
        });
        Ok(self.rate)
    }

    fn stop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

/// The rate and the first channel of a 16-bit PCM WAV file.
fn read_wav(path: &str) -> (u32, Vec<i16>) {
    let bytes = std::fs::read(path).expect("the file can be read");
    assert!(bytes.starts_with(b"RIFF") && bytes[8..].starts_with(b"WAVE"), "not a WAV file");
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let (mut at, mut rate, mut channels) = (12, 0, 1);
    while at + 8 <= bytes.len() {
        let len = u32_at(at + 4) as usize;
        let body = at + 8;
        match &bytes[at..at + 4] {
            b"fmt " => {
                assert_eq!(u16_at(body + 14), 16, "bits per sample");
                channels = usize::from(u16_at(body + 2));
                rate = u32_at(body + 4);
            }
            b"data" => {
                let data = &bytes[body..(body + len).min(bytes.len())];
                let all = data.as_chunks::<2>().0.iter().map(|&s| i16::from_le_bytes(s));
                return (rate, all.step_by(channels).collect());
            }
            _ => {}
        }
        at = body + len + len % 2;
    }
    panic!("no sound in the file");
}

fn main() {
    let mut options = Options::default();
    let (mut path, mut finish) = (None, false);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => {
                let id = args.next().unwrap_or_default();
                options.model = Model::from_id(&id).expect("a known model");
            }
            "--language" => options.language = args.next(),
            "--manual" => options.segments = Segments::Commit,
            "--finish" => finish = true,
            _ => path = Some(arg),
        }
    }
    let (rate, samples) = read_wav(&path.expect("a WAV file"));
    println!("{rate} Hz, {} ms of sound", samples.len() as u64 * 1000 / u64::from(rate));

    let manual = options.segments == Segments::Commit;

    let (notes, events) = channel();
    let to = notes.clone();
    let source = move || File { rate, samples, notes, stopped: Arc::default() };
    let start = Instant::now();
    let session = Session::start_with(options, Key::find, source, move |event| {
        let _ = to.send((Instant::now(), Note::Event(event)));
    });
    let mut session = Some(session);
    // When to stop: soon after a final text that follows the end of the file,
    // or some time after that end.
    let mut stop_at: Option<Instant> = None;
    // Silence that the session sends by itself while it finishes.
    let mut finished_at: Option<Instant> = None;
    let mut added = Duration::ZERO;
    let mut opened = false;
    // Two threads tell these, in either order; the end needs both.
    let (mut pushed, mut stopped) = (None, false);
    loop {
        if let Some(sound) = pushed.filter(|_| stopped) {
            let sent = if opened { sound + added } else { Duration::ZERO };
            println!("           about {:.1} s of sound sent", sent.as_secs_f32());
            break;
        }
        let left = match stop_at {
            Some(at) => at.saturating_duration_since(Instant::now()),
            None => Duration::from_secs(120),
        };
        let Ok((at, note)) = events.recv_timeout(left) else {
            stop_at = None;
            match session.take() {
                Some(session) => session.stop(),
                None => break,
            }
            continue;
        };
        let ms = at.duration_since(start).as_millis();
        match note {
            Note::Event(Event::Level(_)) => {}
            Note::Pushed(sound) => {
                pushed = Some(sound);
            }
            Note::FileEnded => {
                println!("{ms:>6} ms  -- end of the file --");
                if finish {
                    if let Some(session) = session.take() {
                        session.finish();
                        finished_at = Some(at);
                    }
                    continue;
                }
                stop_at = Some(at + Duration::from_millis(2500));
                if manual && let Some(session) = &session {
                    session.commit();
                }
            }
            Note::Event(event) => {
                println!("{ms:>6} ms  {event:?}");
                match event {
                    Event::Listening => opened = true,
                    Event::Committed(text) if stop_at.is_some() && !text.is_empty() => {
                        stop_at = Some(Instant::now() + Duration::from_millis(200));
                    }
                    Event::Stopped(_) => {
                        stopped = true;
                        stop_at = None;
                        if let Some(finished) = finished_at.filter(|_| !manual) {
                            added = at.duration_since(finished);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
