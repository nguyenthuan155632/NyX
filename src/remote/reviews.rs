//! The reviews of NyX, for the phones: which there are, where the lines of
//! their findings are by now, and the request to repair some. Where the lines
//! are takes git, so none of it is for the thread of the windows but
//! [`Checks::again`].

mod lines;
pub mod times;
mod told;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use nyx_git::Repo;
use nyx_remote::FindingLines;
use nyx_review::repair::{self, Pick};
use nyx_review::source::{self, Checked};
use nyx_review::{FindingId, Item, Review, ReviewId, Reviews};

use times::Times;

const GONE: &str = "this finding is not in NyX any more";

/// What the thread of the windows knows of them.
#[derive(Default)]
pub struct Known {
    pub reviews: Reviews,
    pub times: Times,
    /// Those whose terminal was closed before they were finished.
    pub left: HashSet<ReviewId>,
    /// The panes they were started in, as far as those are open.
    pub panes: HashMap<ReviewId, u64>,
    /// The folders of the open tabs.
    pub dirs: Vec<PathBuf>,
}

/// What a phone calls finding `id` of `review`.
fn name(review: &ReviewId, id: &FindingId) -> String {
    format!("{review}:{id}")
}

/// What `name` made.
pub fn named(name: &str) -> Option<(ReviewId, FindingId)> {
    let (review, id) = name.split_once(':')?;
    Some((ReviewId::parse(review).ok()?, FindingId::parse(id)?))
}

impl Known {
    pub fn finding(&self, finding: &str) -> Result<(&Arc<Review>, &Item), String> {
        self.find(finding).map(|(review, at)| (review, &*review.items[at]))
    }

    pub fn review(&self, id: &str) -> Result<&Arc<Review>, String> {
        self.reviews.iter().find(|review| review.id.to_string() == id).ok_or_else(|| "this review is not in NyX any more".into())
    }

    fn find(&self, finding: &str) -> Result<(&Arc<Review>, usize), String> {
        let (review, id) = named(finding).ok_or(GONE)?;
        let review = self.reviews.iter().find(|known| known.id == review).ok_or(GONE)?;
        let item = review.items.iter().position(|item| item.is(&id)).ok_or(GONE)?;
        Ok((review, item))
    }
}

/// Where the findings were when they were looked for last.
#[derive(Default)]
pub struct Checks {
    kept: Mutex<HashMap<ReviewId, Kept>>,
    /// Goes up when the files may be others.
    age: AtomicU64,
    /// How long the last look at all of them took, in milliseconds.
    took: AtomicU64,
}

struct Kept {
    of: Arc<Review>,
    age: u64,
    /// `None` when git could not tell.
    checked: Option<Arc<Checked>>,
}

impl Checks {
    /// The files may be others: the next one who asks has them looked at again.
    pub fn again(&self) {
        self.age.fetch_add(1, Ordering::Relaxed);
    }

    pub fn took(&self) -> Duration {
        Duration::from_millis(self.took.load(Ordering::Relaxed))
    }

    fn of(&self, review: &Arc<Review>) -> Option<Arc<Checked>> {
        let age = self.age.load(Ordering::Relaxed);
        // Held while git runs: who asks for the same meanwhile gets it then.
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = kept.get(&review.id).filter(|kept| kept.age == age && Arc::ptr_eq(&kept.of, review)) {
            return kept.checked.clone();
        }
        let look = || {
            let repo = Repo::open(&review.root).ok()?;
            source::check(&repo, &review.comparison, &review.snapshot, None, &review.items).ok()
        };
        let checked = look().map(Arc::new);
        kept.insert(review.id.clone(), Kept { of: review.clone(), age, checked: checked.clone() });
        checked
    }

    /// The reviews, the newest first. `repos` are the ids of the open
    /// repositories.
    pub fn list(&self, known: &Known, repos: &[String]) -> Vec<nyx_remote::Review> {
        let began = Instant::now();
        let told = |review: &Arc<Review>| told::review(review, self.of(review).as_deref(), known, repos);
        let list = known.reviews.iter().rev().take(nyx_remote::limits::MAX_REVIEWS).map(told).collect();
        self.kept.lock().unwrap_or_else(PoisonError::into_inner).retain(|id, _| known.reviews.iter().any(|review| review.id == *id));
        self.took.store(began.elapsed().as_millis() as u64, Ordering::Relaxed);
        list
    }

    /// The lines of `finding`, or with `now` what is in their place now.
    pub fn lines(&self, known: &Known, finding: &str, now: bool) -> Result<FindingLines, String> {
        let (review, at) = known.find(finding)?;
        lines::of(review, at, self.of(review).as_deref(), now)
    }

    /// The request to repair `findings`, as an agent gets it.
    pub fn repair_text(&self, known: &Known, findings: &[String]) -> Result<String, String> {
        let found = findings.iter().map(|finding| known.find(finding)).collect::<Result<Vec<_>, _>>()?;
        let places = |review: &Arc<Review>, item: usize| self.of(review)?.places.get(item).cloned();
        let found: Vec<_> = found.into_iter().map(|(review, item)| (review, item, places(review, item))).collect();
        let picks: Vec<Pick> = found.iter().map(|(review, item, places)| Pick { review, item: *item, places: places.as_deref() }).collect();
        Ok(repair::request(&picks).text)
    }
}

/// The location that stands for `item`, and which of its locations that is.
fn primary(item: &Item) -> Option<(usize, &nyx_review::Location)> {
    let at = item.finding.primary()?;
    Some((at, item.location(at)?))
}

#[cfg(test)]
mod tests;
