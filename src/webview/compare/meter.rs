//! What a run costs this Mac: processor time and memory, of this program and
//! of the engine's processes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// How often it is looked. A process that starts and ends in between is missed.
const EACH: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, Default)]
pub struct Used {
    pub here: Duration,
    pub engine: Duration,
    /// The most at one time, in bytes: this program's, the engine's, and both.
    pub memory: [u64; 3],
    /// How much of this program's came during the run: what the runs before it
    /// left is not its own.
    pub added: u64,
}

/// Processor time and memory of a process so far; `None` when it is gone.
#[allow(deprecated)]
fn of(pid: i32) -> Option<(Duration, u64)> {
    // SAFETY: both fill in the struct they are given, of the kind they are told.
    unsafe {
        let mut info: libc::rusage_info_v2 = std::mem::zeroed();
        if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&raw mut info).cast()) != 0 {
            return None;
        }
        let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
        libc::mach_timebase_info(&mut base);
        let ticks = info.ri_user_time + info.ri_system_time;
        Some((Duration::from_nanos(ticks * u64::from(base.numer) / u64::from(base.denom.max(1))), info.ri_phys_footprint))
    }
}

fn children(pid: i32) -> Vec<i32> {
    let mut list = [0i32; 256];
    // SAFETY: it writes no more than the bytes it is told there are.
    let n = unsafe { libc::proc_listchildpids(pid, list.as_mut_ptr().cast(), size_of_val(&list) as i32) };
    list[..(n.max(0) as usize).min(list.len())].iter().copied().filter(|&p| p > 0).collect()
}

/// The engine's processes: these, or this one with all it started.
#[derive(Clone)]
pub enum Pids {
    /// WebKit's, which only its own test program makes.
    #[allow(dead_code)]
    These(Vec<i32>),
    Family(i32),
}

pub struct Meter {
    stop: Arc<AtomicBool>,
    pids: Arc<Mutex<Pids>>,
    thread: JoinHandle<Used>,
}

impl Meter {
    pub fn start(pids: Pids) -> Meter {
        let (stop, pids) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(pids)));
        let (ends, list) = (stop.clone(), pids.clone());
        let me = std::process::id() as i32;
        let family = move || match list.lock().unwrap().clone() {
            Pids::These(list) => list,
            Pids::Family(first) => [vec![first], children(first)].concat(),
        };
        let (start, held) = of(me).unwrap_or_default();
        // Of each process: what it had used when this began, and last.
        let mut seen: HashMap<i32, (Duration, Duration)> = family().into_iter().filter_map(|p| of(p).map(|(t, _)| (p, (t, t)))).collect();
        let thread = std::thread::spawn(move || {
            let mut used = Used::default();
            loop {
                let last = ends.load(Ordering::SeqCst);
                let mut memory = 0;
                for pid in family() {
                    let Some((time, holds)) = of(pid) else { continue };
                    memory += holds;
                    seen.entry(pid).or_default().1 = time;
                }
                let (time, holds) = of(me).unwrap_or_default();
                used.here = time.saturating_sub(start);
                for (most, now) in used.memory.iter_mut().zip([holds, memory, holds + memory]) {
                    *most = now.max(*most);
                }
                used.added = used.memory[0].saturating_sub(held);
                if last {
                    used.engine = seen.values().map(|(from, to)| to.saturating_sub(*from)).sum();
                    return used;
                }
                std::thread::sleep(EACH);
            }
        });
        Meter { stop, pids, thread }
    }

    /// A page can move to another process.
    pub fn now(&self, pids: Pids) {
        *self.pids.lock().unwrap() = pids;
    }

    pub fn end(self) -> Used {
        self.stop.store(true, Ordering::SeqCst);
        self.thread.join().unwrap()
    }
}
