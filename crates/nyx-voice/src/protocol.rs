//! What is said to the service and what it says back. No I/O here.
//!
//! One WebSocket is one session. Sound goes up as JSON text frames of 0.1 to
//! 1 second each, text comes down as JSON too. The service closes a session
//! that sends nothing for 15 seconds, and bills every second of sound it is
//! sent, silence included.

use std::fmt::Write as _;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use crate::base64;

const ENDPOINT: &str = "wss://api.elevenlabs.io/v1/speech-to-text/realtime";

/// The header that carries the key on the upgrade request.
pub const KEY_HEADER: &str = "xi-api-key";

/// The sample rates the service takes as they are.
pub const RATES: [u32; 6] = [8000, 16000, 22050, 24000, 44100, 48000];

/// The model that turns sound into text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Model {
    ScribeV2Realtime,
    /// Shows its first text sooner, and knows more English words in the
    /// middle of another language.
    #[default]
    ScribeV3Live,
}

impl Model {
    pub const ALL: [Model; 2] = [Model::ScribeV2Realtime, Model::ScribeV3Live];

    /// The name the service knows it by.
    pub fn id(self) -> &'static str {
        match self {
            Model::ScribeV2Realtime => "scribe_v2_realtime",
            Model::ScribeV3Live => "scribe_v3_live",
        }
    }

    pub fn from_id(id: &str) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.id() == id)
    }
}

/// What ends a segment, that is, makes its text final.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Segments {
    /// A pause in the speech this long. The service takes 0.3 to 3 seconds;
    /// anything outside is moved to the nearer end.
    Pause(Duration),
    /// Only a commit from our side.
    Commit,
}

impl Segments {
    /// The pause as the service takes it, when a pause is what counts.
    pub(crate) fn pause(self) -> Option<Duration> {
        match self {
            Segments::Pause(pause) => {
                Some(pause.clamp(Duration::from_millis(300), Duration::from_secs(3)))
            }
            Segments::Commit => None,
        }
    }
}

/// The address of a session. `rate` must be one of [`RATES`].
pub fn url(model: Model, rate: u32, segments: Segments, language: Option<&str>) -> String {
    let mut url = format!("{ENDPOINT}?model_id={}&audio_format=pcm_{rate}", model.id());
    match segments.pause() {
        Some(pause) => {
            let secs = pause.as_secs_f64();
            let _ = write!(url, "&commit_strategy=vad&vad_silence_threshold_secs={secs}");
        }
        None => url.push_str("&commit_strategy=manual"),
    }
    if let Some(language) = language.map(str::trim).filter(|l| !l.is_empty()) {
        url.push_str("&language_code=");
        percent_encode(language, &mut url);
    }
    url
}

fn percent_encode(text: &str, out: &mut String) {
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
}

#[derive(Serialize)]
struct AudioChunk<'a> {
    message_type: &'a str,
    audio_base_64: &'a str,
    commit: bool,
    sample_rate: u32,
}

/// A message with this sound in it.
pub fn audio(samples: &[i16], rate: u32) -> String {
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    chunk(&base64::encode(&bytes), false, rate)
}

/// A message that ends the segment now. Only for [`Segments::Commit`]: in a
/// session that looks for pauses, the service does not answer it and drops
/// what it heard.
pub fn commit(rate: u32) -> String {
    chunk("", true, rate)
}

fn chunk(audio_base_64: &str, commit: bool, sample_rate: u32) -> String {
    let chunk = AudioChunk { message_type: "input_audio_chunk", audio_base_64, commit, sample_rate };
    serde_json::to_string(&chunk).expect("strings and numbers always serialize")
}

/// What the service says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerMessage {
    /// The session is open and takes sound.
    Started { session_id: String },
    /// The text of the running segment so far. It may still change, and may
    /// be empty.
    Partial(String),
    /// The final text of a segment.
    Committed(String),
    Warning(String),
    Error { kind: String, text: String },
    /// A type we have no use for, or one made after this was written.
    Ignored,
}

const ERRORS: [&str; 14] = [
    "error",
    "auth_error",
    "quota_exceeded",
    "commit_throttled",
    "unaccepted_terms",
    "rate_limited",
    "queue_overflow",
    "resource_exhausted",
    "session_time_limit_exceeded",
    "input_error",
    "invalid_request",
    "chunk_size_exceeded",
    "insufficient_audio_activity",
    "transcriber_error",
];

/// Reads one text frame. What cannot be read becomes an error message.
pub fn parse(frame: &str) -> ServerMessage {
    let malformed = |why: &str| ServerMessage::Error {
        kind: "malformed".into(),
        text: format!("the service sent a message that cannot be read: {why}"),
    };
    let frame: Value = match serde_json::from_str(frame) {
        Ok(frame) => frame,
        Err(e) => return malformed(&e.to_string()),
    };
    let Some(kind) = frame["message_type"].as_str() else {
        return malformed("it has no type");
    };
    // A field that is missing or of another type counts as empty: a change on
    // their side should not end the session.
    let text = |name: &str| frame[name].as_str().unwrap_or_default().to_string();
    match kind {
        "session_started" => ServerMessage::Started { session_id: text("session_id") },
        "partial_transcript" => ServerMessage::Partial(text("text")),
        // The same text with timestamps comes as a type of its own, only when
        // asked for. It is ignored, or a segment could be typed twice.
        "committed_transcript" => ServerMessage::Committed(text("text")),
        "warning" => ServerMessage::Warning(text("warning")),
        kind if ERRORS.contains(&kind) => {
            ServerMessage::Error { kind: kind.into(), text: text("error") }
        }
        _ => ServerMessage::Ignored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAUSE: Segments = Segments::Pause(Duration::from_millis(800));

    #[test]
    fn url_with_a_pause() {
        assert_eq!(
            url(Model::default(), 16000, PAUSE, None),
            "wss://api.elevenlabs.io/v1/speech-to-text/realtime?model_id=scribe_v3_live\
             &audio_format=pcm_16000&commit_strategy=vad&vad_silence_threshold_secs=0.8"
        );
    }

    #[test]
    fn url_with_commits_has_no_pause() {
        let url = url(Model::ScribeV2Realtime, 48000, Segments::Commit, Some("vi"));
        assert!(url.contains("model_id=scribe_v2_realtime&audio_format=pcm_48000"));
        assert!(url.ends_with("&commit_strategy=manual&language_code=vi"));
        assert!(!url.contains("vad"));
    }

    #[test]
    fn pause_stays_in_the_allowed_range() {
        let of = |ms| url(Model::default(), 16000, Segments::Pause(Duration::from_millis(ms)), None);
        assert!(of(10).ends_with("_secs=0.3"));
        assert!(of(60_000).ends_with("_secs=3"));
    }

    #[test]
    fn language_is_encoded_and_a_blank_one_left_out() {
        let of = |l| url(Model::default(), 16000, PAUSE, Some(l));
        assert!(of("a&b=ế").ends_with("&language_code=a%26b%3D%E1%BA%BF"));
        assert!(!of(" ").contains("language_code"));
    }

    #[test]
    fn model_names_lead_back() {
        for model in Model::ALL {
            assert_eq!(Model::from_id(model.id()), Some(model));
        }
        assert_eq!(Model::from_id("scribe"), None);
    }

    #[test]
    fn audio_is_little_endian() {
        assert_eq!(
            audio(&[1, -2], 16000),
            r#"{"message_type":"input_audio_chunk","audio_base_64":"AQD+/w==","commit":false,"sample_rate":16000}"#
        );
    }

    #[test]
    fn commit_has_no_sound() {
        assert_eq!(
            commit(48000),
            r#"{"message_type":"input_audio_chunk","audio_base_64":"","commit":true,"sample_rate":48000}"#
        );
    }

    #[test]
    fn messages_with_text() {
        assert_eq!(
            parse(r#"{"message_type":"session_started","session_id":"s1","config":{"a":1}}"#),
            ServerMessage::Started { session_id: "s1".into() }
        );
        assert_eq!(
            parse(r#"{"message_type":"partial_transcript","text":""}"#),
            ServerMessage::Partial(String::new())
        );
        assert_eq!(
            parse(r#"{"message_type":"committed_transcript","text":"xin chào"}"#),
            ServerMessage::Committed("xin chào".into())
        );
        assert_eq!(
            parse(r#"{"message_type":"warning","warning":"slow"}"#),
            ServerMessage::Warning("slow".into())
        );
    }

    #[test]
    fn every_error_keeps_its_kind() {
        for kind in ERRORS {
            let frame = format!(r#"{{"message_type":"{kind}","error":"why"}}"#);
            assert_eq!(
                parse(&frame),
                ServerMessage::Error { kind: kind.into(), text: "why".into() }
            );
        }
    }

    #[test]
    fn unknown_and_timestamped_are_ignored() {
        for kind in ["committed_transcript_with_timestamps", "something_new"] {
            let frame = format!(r#"{{"message_type":"{kind}","text":"a"}}"#);
            assert_eq!(parse(&frame), ServerMessage::Ignored);
        }
    }

    #[test]
    fn fields_of_another_type_count_as_empty() {
        assert_eq!(
            parse(r#"{"message_type":"partial_transcript","text":"a","error":null,"warning":7}"#),
            ServerMessage::Partial("a".into())
        );
        assert_eq!(
            parse(r#"{"message_type":"committed_transcript","text":null}"#),
            ServerMessage::Committed(String::new())
        );
        assert_eq!(
            parse(r#"{"message_type":"auth_error","error":{"code":1}}"#),
            ServerMessage::Error { kind: "auth_error".into(), text: String::new() }
        );
    }

    #[test]
    fn unreadable_is_an_error() {
        for frame in ["", "{", "[]", "{}", r#"{"message_type":7}"#, "\u{0}"] {
            assert!(matches!(parse(frame), ServerMessage::Error { kind, .. } if kind == "malformed"));
        }
    }
}
