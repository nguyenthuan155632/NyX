//! Sends a message to the app and brings its answer, for the command and for the tool that
//! Codex calls.

use std::io::ErrorKind;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use nyx_council::Code;
use serde_json::Value;

use crate::instance;
use crate::instance::council::{Said, Way, answer, encode, send};

/// Where it goes.
#[derive(Debug, Default)]
pub struct To {
    pub socket: Option<PathBuf>,
    pub pane: Option<String>,
    pub said: Said,
}

/// So often it is sent, while NyX is busy or still writes.
const TRIES: usize = 4;
/// Before it is sent again to a NyX that is busy. One that writes answers once it has.
const PAUSE: Duration = Duration::from_millis(500);

/// An `op` that no other start of this program makes.
pub fn new_op() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let draw = || RandomState::new().build_hasher().finish();
    format!("op_{:016x}{:016x}", draw(), draw())
}

/// The answer to `body`, which gets an `op` if it has none. The same one is used each time it
/// has to be sent, so nothing is done twice.
pub fn ask(to: &To, way: Way, body: Value) -> Result<Value, String> {
    ask_while(to, way, body, |_| true)
}

/// The same, where who asks can give up: `goes_on` is given each connection, to close it
/// then, and says whether an answer is still wanted.
pub fn ask_while(to: &To, way: Way, mut body: Value, goes_on: impl Fn(&UnixStream) -> bool) -> Result<Value, String> {
    const OUTSIDE: &str = "it works only in a pane of NyX";
    let socket = to.socket.as_deref().ok_or(OUTSIDE)?;
    if let Some(map) = body.as_object_mut()
        && map.get("op").is_none_or(Value::is_null)
    {
        map.insert("op".into(), new_op().into());
    }
    let op = body["op"].as_str().unwrap_or_default().to_string();
    let request = encode(to.pane.as_deref(), way, &to.said, &body);
    let mut tries = 0;
    loop {
        tries += 1;
        let came = send(socket, &request).and_then(|mut stream| match goes_on(&stream) {
            true => answer(&mut stream, Some(super::limit(&body))),
            false => Err(ErrorKind::ConnectionAborted.into()),
        });
        match came {
            Ok(said) if tries < TRIES && said["pending"] == true => {}
            Ok(said) if tries < TRIES && said["error"] == Code::Busy.word() => std::thread::sleep(PAUSE),
            Ok(said) => return Ok(said),
            Err(err) => {
                return Err(match err.kind() {
                    ErrorKind::PermissionDenied => "the sandbox of this command does not let it reach NyX. Use the tool `council` of the server `nyx` instead".into(),
                    ErrorKind::NotFound | ErrorKind::ConnectionRefused => "this NyX is not running any more".into(),
                    ErrorKind::TimedOut | ErrorKind::WouldBlock => format!("{}. Send the same again with `--op {op}`: it is not done twice", instance::BUSY),
                    _ => format!("{err}. What had an answer is kept; send this again with `--op {op}`"),
                });
            }
        }
    }
}
