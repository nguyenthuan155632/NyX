//! Looks at folders, each on a thread of its own, for which nobody waits too long. A disk
//! that sleeps, a network that is gone or a question of macOS on the screen can hold up
//! whoever asks it something, for as long as it likes.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use super::looking::{BROKEN, SLOW};

/// What was seen, or why not, in words for the person.
pub type Seen<T> = Result<Arc<T>, &'static str>;

/// Whether nobody knows, as it did not answer in time.
pub fn is_slow<T>(seen: &Seen<T>) -> bool {
    seen.as_ref().is_err_and(|why| *why == SLOW)
}

/// A look that is under way: what came of it, once it did.
pub struct Look<T> {
    seen: Mutex<Option<Seen<T>>>,
    done: Condvar,
}

/// Those at things of one kind that are under way: never a second one at the same thing, and
/// not more than `most`, those that never end among them.
pub struct Looks<K, T> {
    most: usize,
    all: Arc<All<K, T>>,
}

struct All<K, T> {
    under_way: Mutex<HashMap<K, Arc<Look<T>>>>,
    one_ended: Condvar,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<K: Clone + Eq + Hash + Send + 'static, T: Send + Sync + 'static> Looks<K, T> {
    pub fn new(most: usize) -> Self {
        Self { most, all: Arc::new(All { under_way: Mutex::default(), one_ended: Condvar::new() }) }
    }

    /// The look at `what` that is under way, or a new one with `work`. Where there are too
    /// many, that waits until one ends, but not longer than `until`: then there is none.
    pub fn begin(&self, what: &K, until: Instant, work: impl FnOnce() -> Seen<T> + Send + 'static) -> Option<Arc<Look<T>>> {
        let mut under_way = lock(&self.all.under_way);
        loop {
            if let Some(look) = under_way.get(what) {
                return Some(look.clone());
            }
            if under_way.len() < self.most {
                break;
            }
            let left = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero())?;
            under_way = self.all.one_ended.wait_timeout(under_way, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        let look = Arc::new(Look { seen: Mutex::new(None), done: Condvar::new() });
        let (ends, all, key) = (look.clone(), self.all.clone(), what.clone());
        let thread = std::thread::Builder::new().name("remote folders".into()).spawn(move || {
            let seen = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(Err(BROKEN));
            lock(&all.under_way).remove(&key);
            all.one_ended.notify_all();
            *lock(&ends.seen) = Some(seen);
            ends.done.notify_all();
        });
        thread.ok()?;
        under_way.insert(what.clone(), look.clone());
        Some(look)
    }
}

impl<T> Look<T> {
    /// What came of it until then.
    pub fn wait(&self, until: Instant) -> Seen<T> {
        let left = until.saturating_duration_since(Instant::now());
        let (seen, _) = self.done.wait_timeout_while(lock(&self.seen), left, |seen| seen.is_none()).unwrap_or_else(PoisonError::into_inner);
        seen.clone().unwrap_or(Err(SLOW))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    const LONG: Duration = Duration::from_secs(10);

    fn after(waits: Duration) -> Instant {
        Instant::now() + waits
    }

    fn until_empty(looks: &Looks<&'static str, u8>) {
        let end = after(LONG);
        while !lock(&looks.all.under_way).is_empty() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A folder of a server that is gone: nobody waits for it, and nobody asks it twice.
    #[test]
    fn what_does_not_answer_holds_up_nobody_and_is_asked_once() {
        let (looks, begun) = (Looks::new(4), Arc::new(AtomicUsize::new(0)));
        let (answer, waits) = mpsc::channel::<()>();
        let waits = Arc::new(Mutex::new(waits));
        let gone = || {
            let (begun, waits) = (begun.clone(), waits.clone());
            looks.begin(&"gone", Instant::now(), move || {
                begun.fetch_add(1, Ordering::SeqCst);
                let _ = lock(&waits).recv();
                Ok(Arc::new(1))
            })
        };
        for _ in 0..3 {
            let (gone, here) = (gone().unwrap(), looks.begin(&"here", Instant::now(), || Ok(Arc::new(2))).unwrap());
            assert_eq!((gone.wait(after(Duration::from_millis(50))), here.wait(after(LONG))), (Err(SLOW), Ok(Arc::new(2))));
        }
        assert_eq!(begun.load(Ordering::SeqCst), 1);
        // It is there again.
        answer.send(()).unwrap();
        until_empty(&looks);
        answer.send(()).unwrap();
        assert_eq!(gone().unwrap().wait(after(LONG)), Ok(Arc::new(1)));
    }

    #[test]
    fn there_are_not_more_than_may_be_and_one_that_ends_makes_room() {
        let looks = Looks::new(2);
        let (answer, waits) = mpsc::channel::<()>();
        let waits = Arc::new(Mutex::new(waits));
        let begin = |what, until| {
            let waits = waits.clone();
            looks.begin(&what, until, move || {
                let _ = lock(&waits).recv();
                Ok(Arc::new(0))
            })
        };
        assert!(begin("a", Instant::now()).is_some() && begin("b", Instant::now()).is_some());
        assert!(begin("c", Instant::now()).is_none() && begin("c", after(Duration::from_millis(50))).is_none());
        assert!(begin("a", Instant::now()).is_some(), "it is under way");
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| begin("c", after(LONG)).is_some());
            answer.send(()).unwrap();
            assert!(waiting.join().unwrap());
        });
        drop(answer);
    }

    #[test]
    fn one_that_goes_wrong_is_over() {
        let looks = Looks::<_, u8>::new(1);
        assert_eq!(looks.begin(&"a", Instant::now(), || panic!("on purpose")).unwrap().wait(after(LONG)), Err(BROKEN));
        until_empty(&looks);
    }
}
