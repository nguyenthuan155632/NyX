//! An agent for tests, and the NyX that it asks. Of all that is between a
//! draft and a mark only the agent is made up: this very test program,
//! started again under the name of `claude` or `codex` in a real terminal. It
//! reads what is pasted, and for each target runs the command which that says
//! it can run: the real `nyx pilot`, a process of its own, over a real socket
//! that is the test's alone. What the app does with a request is up to the
//! test, on the thread that has the panes.
//!
//! Neither process reads an `NYX_*` variable: what it would find there is the
//! app the tests are run in.

use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::instance::{self, pilot::Ask};
use crate::cli;

pub const PATIENCE: Duration = Duration::from_secs(20);
/// How often the agent runs a command for which NyX was busy.
const TRIES: usize = 4;

/// `nyx pilot` with the words in `PILOT_WORDS`: what `main` does with them,
/// but for where the pane and the socket are read. It returns when it was not
/// started for that.
pub fn command() {
    let Ok(words) = std::env::var("PILOT_WORDS") else {
        return;
    };
    let words: Vec<String> = serde_json::from_str(&words).unwrap();
    let args: Vec<std::ffi::OsString> = std::iter::once("pilot".into()).chain(words.into_iter().map(Into::into)).collect();
    let status = match cli::parse(&args, cli::Context { tty: true, bundled: true, launched: false }) {
        Ok(cli::Cli::Pilot(order)) => cli::pilot::run(&order, |name| std::env::var_os(name.replace("NYX_", "PILOT_"))),
        Ok(other) => panic!("{other:?}"),
        Err(why) => {
            eprintln!("nyx: {why}");
            2
        }
    };
    std::process::exit(status);
}

/// The agent: what is pasted, and then what the test types, a JSON array of
/// words a line. What came of each command goes to the file `PILOT_FILE`, and
/// every byte it is sent to the one beside that (see `got`). It returns when
/// it was not started for that.
pub fn agent() {
    let Some(file) = std::env::var_os("PILOT_FILE").map(PathBuf::from) else {
        return;
    };
    let says: Vec<String> = std::env::var("PILOT_SAYS").map(|says| serde_json::from_str(&says).unwrap()).unwrap_or_default();
    let add = |file: &Path, bytes: &[u8]| {
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
        file.write_all(bytes).unwrap();
    };
    let mut keys = std::io::stdin().lock();
    let mut pasted = Vec::new();
    while !pasted.ends_with(b"\x1b[201~") {
        let mut byte = [0];
        keys.read_exact(&mut byte).unwrap();
        pasted.push(byte[0]);
    }
    add(&got(&file), &pasted);
    let run = |words: &[&str]| {
        let mut did = String::new();
        // A person's agent is told that too, and can only ask again.
        for _ in 0..TRIES {
            did = asks(words);
            if !did.ends_with(instance::BUSY) {
                break;
            }
        }
        add(&file, format!("{did}\n").as_bytes());
    };
    let pasted = String::from_utf8(pasted).unwrap();
    let mut says = says.iter();
    for line in pasted.lines() {
        if let Some((_, command)) = line.split_once(" while explaining, run nyx pilot ") {
            let (words, label) = command.trim_end_matches("\u{1b}[201~").split_once(" \"").unwrap();
            let label = says.next().map(String::as_str).or(label.strip_suffix('"'));
            run(&words.split(' ').chain(label).collect::<Vec<_>>());
        }
    }
    let mut line = String::new();
    while keys.read_line(&mut line).unwrap() > 0 {
        add(&got(&file), line.as_bytes());
        let words: Vec<String> = serde_json::from_str(&line).unwrap();
        run(&words.iter().map(String::as_str).collect::<Vec<_>>());
        line.clear();
    }
}

/// Runs `nyx pilot` once: its status, and the last line it says.
fn asks(words: &[&str]) -> String {
    let mut command = std::process::Command::new(std::env::var_os("PILOT_EXE").unwrap());
    command.args(std::env::var("PILOT_ARGS").unwrap().split_whitespace());
    let out = command.env("PILOT_WORDS", serde_json::to_string(words).unwrap()).stdin(std::process::Stdio::null()).output().unwrap();
    let said = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
    format!("{} {}", out.status.code().unwrap(), said.lines().last().unwrap_or_default())
}

/// Where the agent that writes to `file` keeps what it is sent.
fn got(file: &Path) -> PathBuf {
    file.with_extension("got")
}

/// An agent in a terminal: where it keeps its files, which are named after
/// `n`, and the number of its pane.
#[derive(Clone, Copy)]
pub struct Seat<'a> {
    pub dir: &'a Path,
    pub n: usize,
    pub pane: u64,
}

impl Seat<'_> {
    fn file(&self) -> PathBuf {
        self.dir.join(format!("did{}", self.n))
    }

    /// What came of the commands so far, one a line: the status and the last
    /// line each said.
    pub fn did(&self) -> Vec<String> {
        std::fs::read_to_string(self.file()).unwrap_or_default().lines().map(String::from).collect()
    }

    /// All that it was sent so far.
    pub fn got(&self) -> String {
        std::fs::read_to_string(got(&self.file())).unwrap_or_default()
    }

    /// What its terminal is typed for it to run `nyx pilot` with `words`.
    pub fn says(words: &[&str]) -> String {
        format!("{}\n", serde_json::to_string(words).unwrap())
    }
}

/// What listens for `nyx pilot` in the app: a socket in a folder of its own,
/// and the requests on their way to the thread that has the panes.
pub struct Nyx {
    dir: PathBuf,
    socket: PathBuf,
    asked: mpsc::Receiver<(Ask, mpsc::SyncSender<instance::Answer>)>,
    _held: (instance::Server, instance::Lock),
}

impl Nyx {
    pub fn new(name: &str) -> Self {
        // Short: a socket's path has room for about 100 bytes.
        let dir = PathBuf::from(format!("/tmp/nyx-pilot-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lock = instance::lock(&dir).unwrap().unwrap();
        let listener = lock.listen().unwrap();
        let (socket, (tx, asked)) = (listener.path().to_path_buf(), mpsc::channel());
        let server = listener.serve(move |request| {
            let instance::Request::Pilot(ask) = request else {
                return Err("only nyx pilot is asked here".into());
            };
            ask.sent_to(std::process::id())?;
            let (reply, answer) = mpsc::sync_channel(1);
            tx.send((ask, reply)).map_err(|_| instance::QUITTING)?;
            instance::wait_answer(&answer, PATIENCE)?
        });
        Self { dir, socket, asked, _held: (server.unwrap(), lock) }
    }

    /// Has `answer` answer the next request of the agent in `seat`, as
    /// `App::pilot_request` does. One whose command was told that NyX is busy
    /// is none any more: it comes again.
    pub fn answers<T>(&self, seat: Seat, answer: impl FnOnce(&Ask) -> (Result<(), &'static str>, T)) -> (Result<(), &'static str>, T) {
        let by = Instant::now() + PATIENCE;
        loop {
            match self.asked.recv_timeout(by.saturating_duration_since(Instant::now())) {
                Ok((ask, _)) if ask.from.is_some_and(|pid| nyx_pty::process_started(pid).is_none()) => {}
                Ok((ask, reply)) => {
                    let done = answer(&ask);
                    reply.send(done.0.map(|()| String::new()).map_err(String::from)).unwrap();
                    return done;
                }
                Err(_) => {
                    let log = std::fs::read_to_string(seat.dir.join(format!("log{}", seat.n))).unwrap_or_default();
                    panic!("no command asked anything; the agent did {:?}, was sent {:?} and says {log:?}", seat.did(), seat.got());
                }
            }
        }
    }

    /// Whether a request is there that nobody answered.
    pub fn is_asked(&self) -> bool {
        self.asked.try_recv().is_ok()
    }

    /// What a program in the terminal of `seat` has around it. `args` have
    /// this program be the command.
    pub fn env(&self, seat: Seat, args: &str, says: &[&str]) -> String {
        let exe = std::env::current_exe().unwrap();
        let (pane, says) = (instance::pane_ref(seat.pane), serde_json::to_string(says).unwrap());
        format!(
            "export PILOT_EXE='{}' PILOT_PANE='{pane}' PILOT_SOCKET='{}' PILOT_FILE='{}' PILOT_ARGS='{args}' PILOT_SAYS='{says}'\n",
            exe.display(),
            self.socket.display(),
            seat.file().display()
        )
    }

    /// What starts the agent under the name of `program` when a shell in the
    /// folder of `seat` runs it. What it says at the targets is what `says`
    /// has, one after the other, or what it was given to say.
    pub fn starts(&self, seat: Seat, program: &str, (agent, command): (&str, &str), says: &[&str]) -> String {
        let agents = seat.dir.join("agents");
        std::fs::create_dir_all(&agents).unwrap();
        let link = agents.join(program);
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(std::env::current_exe().unwrap(), link).unwrap();
        let n = seat.n;
        std::fs::write(seat.dir.join(format!("env{n}")), self.env(seat, command, says)).unwrap();
        format!(". ./env{n}; stty raw -echo; printf '\\033[?2004h'; agents/{program} {agent} > log{n} 2>&1")
    }
}

impl Drop for Nyx {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
