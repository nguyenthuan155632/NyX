//! What the status bar shows about a pane beyond git: the last command
//! (from OSC 133) and segments set by programs with user variables, plus
//! the short-lived readouts after a setting changes.
//!
//! A program sets a segment of its pane with
//! `OSC 1337 ; SetUserVar=nyx_status_<key>=<base64 text> ST` and clears it
//! with an empty value. Segments are shown ordered by key.

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime};

/// User variables with this prefix are status segments.
pub const PREFIX: &str = "nyx_status_";
/// Most segments a pane can have; new keys past this are ignored.
pub const MAX_SEGMENTS: usize = 8;
/// Longest key (after the prefix), in bytes: ASCII letters, digits, `_`, `-`.
pub const MAX_KEY: usize = 32;
/// Longest segment text, in characters; longer text is cut.
pub const MAX_TEXT: usize = 80;
/// How long a changed setting stays in the status bar.
pub const FLASH: Duration = Duration::from_secs(2);
/// How long a sentence stays there: long enough to be read.
pub const SAID: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, PartialEq)]
struct Segment {
    text: String,
    /// Set while a command ran: it goes when that command finishes.
    by_command: bool,
}

/// Program-supplied segments of one pane.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Segments {
    map: BTreeMap<String, Segment>,
}

impl Segments {
    /// Apply user variable `name`; returns whether the shown segments
    /// changed. Names without the prefix are not segments.
    pub fn set_var(&mut self, name: &str, value: &str, in_command: bool) -> bool {
        let Some(key) = name.strip_prefix(PREFIX) else {
            return false;
        };
        if key.is_empty()
            || key.len() > MAX_KEY
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return false;
        }
        let text = clean(value);
        if text.is_empty() {
            return self.map.remove(key).is_some();
        }
        let segment = Segment {
            text,
            by_command: in_command,
        };
        let full = self.map.len() >= MAX_SEGMENTS;
        match self.map.get_mut(key) {
            Some(old) if *old == segment => false,
            Some(old) => {
                *old = segment;
                true
            }
            None if full => false,
            None => {
                self.map.insert(key.to_string(), segment);
                true
            }
        }
    }

    /// A command finished: drop what it set, so a tool's segments do not
    /// outlive it. Returns whether anything went.
    pub fn command_finished(&mut self) -> bool {
        let before = self.map.len();
        self.map.retain(|_, s| !s.by_command);
        self.map.len() != before
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(|segment| &*segment.text)
    }

    /// Texts in key order.
    pub fn texts(&self) -> Vec<String> {
        self.map.values().map(|s| s.text.clone()).collect()
    }
}

/// One line of text: control characters (newlines, tabs, escapes) become
/// spaces, runs of spaces collapse, and it is cut to `MAX_TEXT` characters.
pub fn clean(value: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    let mut space = false;
    for c in value.chars() {
        // Bidi controls and the like are not `is_control`; drop them too.
        let blank = c.is_control() || c.is_whitespace() || is_format(c);
        if blank {
            space = !out.is_empty();
            continue;
        }
        if space {
            if count + 1 >= MAX_TEXT {
                break;
            }
            out.push(' ');
            count += 1;
            space = false;
        }
        if count >= MAX_TEXT {
            break;
        }
        out.push(c);
        count += 1;
    }
    out
}

/// Invisible formatting characters that could reorder or hide text.
fn is_format(c: char) -> bool {
    matches!(c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF)
}

/// How the last command ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finished {
    pub exit: Option<i32>,
    pub took: Duration,
}

impl Finished {
    pub fn failed(&self) -> bool {
        self.exit.is_some_and(|e| e != 0)
    }

    /// e.g. "✓ 1.2s", "✗ 127 · 3m 05s"; no mark when the shell gave no status.
    pub fn label(&self) -> String {
        let took = duration(self.took);
        match self.exit {
            Some(0) => format!("✓ {took}"),
            Some(code) => format!("✗ {code} · {took}"),
            None => took,
        }
    }
}

/// Command timing from OSC 133 C (started) and D (finished).
#[derive(Clone, Debug, Default)]
pub struct Commands {
    started: Option<Instant>,
    pub last: Option<Finished>,
    /// When that began: the command that runs, or how the last one ended. By
    /// the clock on the wall, as a phone is told it.
    pub since: Option<SystemTime>,
}

impl Commands {
    pub fn running(&self) -> bool {
        self.started.is_some()
    }

    /// When the command that runs began, if one does.
    pub fn running_since(&self) -> Option<SystemTime> {
        self.since.filter(|_| self.running())
    }

    /// The last command finished with a status other than 0; a command
    /// started since, or one that succeeded, clears it. A session tab's
    /// dot turns orange for it.
    pub fn failed(&self) -> bool {
        self.last.is_some_and(|l| l.failed())
    }

    pub fn started(&mut self, now: Instant) {
        self.started = Some(now);
        self.last = None;
        self.since = Some(SystemTime::now());
    }

    /// A `D` without a `C` before it (an empty command line) changes nothing.
    pub fn finished(&mut self, exit: Option<i32>, now: Instant) {
        if let Some(at) = self.started.take() {
            self.last = Some(Finished {
                exit,
                took: now.saturating_duration_since(at),
            });
            self.since = Some(SystemTime::now());
        }
    }
}

/// "0.4s", "12s", "3m 05s", "2h 07m".
pub fn duration(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 10 {
        format!("{:.1}s", d.as_secs_f32())
    } else if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h {:02}m", secs / 3600, secs % 3600 / 60)
    }
}

/// Something shown for a while after it last changed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flash {
    until: Option<Instant>,
}

impl Flash {
    pub fn show(&mut self, now: Instant, time: Duration) {
        self.until = Some(now + time);
    }

    pub fn visible(&self, now: Instant) -> bool {
        self.until.is_some_and(|u| now < u)
    }

    /// When it is due to hide. Once that time has passed this forgets it
    /// and returns `Expired`, once, so the caller redraws.
    pub fn poll(&mut self, now: Instant) -> FlashPoll {
        match self.until {
            Some(u) if now >= u => {
                self.until = None;
                FlashPoll::Expired
            }
            Some(u) => FlashPoll::At(u),
            None => FlashPoll::Idle,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum FlashPoll {
    Idle,
    At(Instant),
    Expired,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(s: &mut Segments, key: &str, value: &str) -> bool {
        s.set_var(&format!("{PREFIX}{key}"), value, false)
    }

    #[test]
    fn segments_are_set_cleared_and_ordered() {
        let mut s = Segments::default();
        assert!(var(&mut s, "b", "second"));
        assert!(var(&mut s, "a", "first"));
        assert!(!var(&mut s, "a", "first"));
        assert_eq!(s.texts(), ["first", "second"]);
        assert!(var(&mut s, "a", ""));
        assert!(!var(&mut s, "a", ""));
        // Blank text clears too.
        assert!(var(&mut s, "b", " \n\t "));
        assert!(s.texts().is_empty());
        // Other user variables are not segments.
        assert!(!s.set_var("other", "x", false));
        assert!(!s.set_var(PREFIX, "x", false));
        assert!(s.texts().is_empty());
    }

    #[test]
    fn segment_limits() {
        let mut s = Segments::default();
        for i in 0..MAX_SEGMENTS + 5 {
            var(&mut s, &format!("k{i:02}"), "x");
        }
        assert_eq!(s.texts().len(), MAX_SEGMENTS);
        // A full pane still takes new values for its keys.
        assert!(var(&mut s, "k00", "y"));
        assert!(!var(&mut s, &"k".repeat(MAX_KEY + 1), "x"));
        assert!(!var(&mut s, "bad key", "x"));
        assert!(!var(&mut s, "ключ", "x"));
        let mut s = Segments::default();
        assert!(var(&mut s, &"k".repeat(MAX_KEY), &"é".repeat(10_000)));
        assert_eq!(s.texts()[0].chars().count(), MAX_TEXT);
    }

    #[test]
    fn text_is_one_clean_line() {
        assert_eq!(clean("a\nb\r\n\tc"), "a b c");
        assert_eq!(clean("\x1b[31mred\x07"), "[31mred");
        assert_eq!(clean("  x  \u{202E}y\u{200B} "), "x y");
        assert_eq!(clean("\u{0}\u{9b}\u{85}"), "");
        let long = format!("{} {}", "a".repeat(MAX_TEXT - 1), "b");
        assert_eq!(clean(&long), "a".repeat(MAX_TEXT - 1));
    }

    #[test]
    fn segments_set_by_a_command_end_with_it() {
        let mut s = Segments::default();
        s.set_var("nyx_status_prompt", "kept", false);
        s.set_var("nyx_status_tool", "gone", true);
        assert!(s.command_finished());
        assert_eq!(s.texts(), ["kept"]);
        assert!(!s.command_finished());
    }

    #[test]
    fn command_timing() {
        let t0 = Instant::now();
        let mut c = Commands::default();
        c.finished(Some(0), t0);
        assert_eq!(c.last, None);
        c.started(t0);
        assert!(c.running() && c.running_since().is_some());
        c.finished(Some(2), t0 + Duration::from_millis(1500));
        assert!(!c.running() && c.running_since().is_none());
        let last = c.last.unwrap();
        assert!(last.failed());
        assert_eq!(last.label(), "✗ 2 · 1.5s");
        // A new command hides the old result until it ends.
        c.started(t0);
        assert_eq!(c.last, None);
        c.finished(None, t0 + Duration::from_secs(75));
        assert_eq!(c.last.unwrap().label(), "1m 15s");
        let ok = Finished {
            exit: Some(0),
            took: Duration::from_millis(40),
        };
        assert!(!ok.failed());
        assert_eq!(ok.label(), "✓ 0.0s");
    }

    #[test]
    fn durations() {
        let s = Duration::from_secs;
        assert_eq!(duration(Duration::from_millis(400)), "0.4s");
        assert_eq!(duration(s(12)), "12s");
        assert_eq!(duration(s(185)), "3m 05s");
        assert_eq!(duration(s(7620)), "2h 07m");
    }

    #[test]
    fn flash_hides_after_its_time() {
        let t0 = Instant::now();
        let mut f = Flash::default();
        assert!(!f.visible(t0));
        assert_eq!(f.poll(t0), FlashPoll::Idle);
        f.show(t0, FLASH);
        assert!(f.visible(t0 + FLASH / 2));
        assert_eq!(f.poll(t0 + FLASH / 2), FlashPoll::At(t0 + FLASH));
        assert!(!f.visible(t0 + FLASH));
        assert_eq!(f.poll(t0 + FLASH), FlashPoll::Expired);
        assert_eq!(f.poll(t0 + FLASH), FlashPoll::Idle);
        // Another change starts the time again.
        f.show(t0, FLASH);
        f.show(t0 + FLASH, FLASH);
        assert!(f.visible(t0 + FLASH + FLASH / 2));
    }

    /// The bytes `scripts/nyx-segment.sh` writes, through the terminal.
    #[test]
    fn from_escape_sequence_to_segment() {
        let mut term = nyx_vt::Terminal::new(20, 4, nyx_vt::Config::default());
        let mut s = Segments::default();
        let mut feed = |bytes: &[u8], s: &mut Segments| {
            term.advance(bytes);
            for e in term.drain_events().collect::<Vec<_>>() {
                if let nyx_vt::Event::UserVar { name, value } = e {
                    s.set_var(&name, &value, false);
                }
            }
        };
        // "Opus · ctx 8%\n" in base64.
        feed(b"\x1b]1337;SetUserVar=nyx_status_claude=T3B1cyDCtyBjdHggOCUK\x07", &mut s);
        assert_eq!(s.texts(), ["Opus · ctx 8%"]);
        feed(b"\x1b]1337;SetUserVar=nyx_status_claude=\x07", &mut s);
        assert!(s.texts().is_empty());
    }

    #[test]
    fn a_failed_command_marks_the_tab_until_the_next() {
        let t0 = Instant::now();
        let mut c = Commands::default();
        assert!(!c.failed());
        c.started(t0);
        c.finished(Some(1), t0);
        assert!(c.failed());
        // A new command clears it at once, before it ends.
        c.started(t0);
        assert!(!c.failed());
        c.finished(Some(0), t0);
        assert!(!c.failed());
        c.started(t0);
        c.finished(Some(127), t0);
        assert!(c.failed());
        // An empty command line (D without C) changes nothing.
        c.finished(Some(0), t0);
        assert!(c.failed());
        // No status from the shell: not a failure.
        c.started(t0);
        c.finished(None, t0);
        assert!(!c.failed());
    }
}
