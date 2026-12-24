use super::*;

/// Lines a job for the parsing thread covers at most.
pub(super) const JOB_LINES: usize = 4096;
/// The parsing thread sends what it has after this long, or this many lines.
const PART: Duration = Duration::from_millis(2);
const PART_LINES: usize = 512;

/// Parse lines `from..` of `rope` from `start`, one `slow` count a line.
pub(super) struct Job {
    pub(super) round: u64,
    pub(super) rope: Rope,
    pub(super) from: usize,
    pub(super) start: Arc<State>,
    pub(super) slow: Vec<u8>,
}

/// Lines `from..` of a job, each with the state it was parsed from.
pub(super) struct Done {
    pub(super) round: u64,
    pub(super) from: usize,
    pub(super) parsed: Vec<(Arc<State>, Parsed)>,
    /// The job's last part.
    pub(super) last: bool,
}

/// The thread that colours the file in the background, so that no parse
/// keeps a keystroke waiting. Jobs of an old generation are dropped.
pub(super) struct Worker {
    pub(super) jobs: Sender<Job>,
    pub(super) done: Receiver<Done>,
    /// Generation of the current job; the thread stops a job once it changes.
    round: Arc<AtomicU64>,
    /// A job of the current generation has not sent its last part.
    pub(super) busy: bool,
    /// The end of the lines the job covers.
    pub(super) end: usize,
}

impl Worker {
    pub(super) fn spawn(shared: &'static Shared, syntax: &'static SyntaxReference) -> Option<Worker> {
        let (jobs, rx) = mpsc::channel::<Job>();
        let (tx, done) = mpsc::channel::<Done>();
        let round = Arc::new(AtomicU64::new(0));
        let current = round.clone();
        std::thread::Builder::new()
            .name("highlight".into())
            .spawn(move || serve(shared, syntax, rx, tx, current))
            .ok()?;
        Some(Worker { jobs, done, round, busy: false, end: 0 })
    }

    pub(super) fn current(&self) -> u64 {
        self.round.load(Ordering::Relaxed)
    }

    /// Drops the job under way, if any, and what it sent that is not taken in yet.
    pub(super) fn cancel(&mut self) {
        self.round.fetch_add(1, Ordering::AcqRel);
        self.busy = false;
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Stops the job under way; the thread ends once `jobs` is gone.
        self.round.store(u64::MAX, Ordering::Release);
    }
}

fn serve(shared: &'static Shared, syntax: &'static SyntaxReference, jobs: Receiver<Job>, done: Sender<Done>, round: Arc<AtomicU64>) {
    let engine = Engine::new(shared, syntax);
    let mut buf = String::new();
    while let Ok(mut job) = jobs.recv() {
        // Only the newest job matters.
        while let Ok(newer) = jobs.try_recv() {
            job = newer;
        }
        let current = || round.load(Ordering::Acquire) == job.round;
        let n = job.slow.len().min(job.rope.len_lines().saturating_sub(job.from));
        let mut state = job.start.clone();
        let mut part = Vec::new();
        let mut from = job.from;
        let mut t = Instant::now();
        let mut k = 0;
        while k < n && current() {
            let p = parse(&engine, &mut buf, &state, job.rope.line(job.from + k), job.slow[k]);
            let next = p.end.clone();
            part.push((state, p));
            state = next;
            k += 1;
            if k == n || t.elapsed() >= PART || part.len() >= PART_LINES {
                let last = k == n;
                if done.send(Done { round: job.round, from, parsed: std::mem::take(&mut part), last }).is_err() {
                    return;
                }
                from = job.from + k;
                t = Instant::now();
            }
        }
        if n == 0 && current() && done.send(Done { round: job.round, from, parsed: Vec::new(), last: true }).is_err() {
            return;
        }
    }
}
