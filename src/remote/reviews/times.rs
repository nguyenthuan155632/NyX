//! When something came into a review: a review itself does not say.

use std::collections::HashMap;
use std::sync::Arc;

use nyx_review::{FindingId, Review, ReviewId, Reviews, Status};

#[derive(Clone, Default)]
pub struct Times(HashMap<ReviewId, Seen>);

#[derive(Clone)]
struct Seen {
    review: Arc<Review>,
    at: u64,
    resolved: HashMap<FindingId, u64>,
}

impl Times {
    /// The reviews are `reviews` at `now`, in seconds since 1970.
    pub fn see(&mut self, reviews: &Reviews, now: u64) {
        self.0.retain(|id, _| reviews.iter().any(|review| review.id == *id));
        for review in reviews.iter() {
            let before = self.0.remove(&review.id);
            let seen = match before {
                Some(seen) if Arc::ptr_eq(&seen.review, review) => seen,
                before => {
                    let was = before.map(|seen| seen.resolved).unwrap_or_default();
                    let resolved = review.items.iter().filter(|item| item.status() == Status::Resolved).map(|item| item.id());
                    let resolved = resolved.map(|id| (id.clone(), was.get(&id).copied().unwrap_or(now))).collect();
                    Seen { review: review.clone(), at: now, resolved }
                }
            };
            self.0.insert(review.id.clone(), seen);
        }
    }

    /// When the last thing came into `review`.
    pub fn at(&self, review: &ReviewId) -> u64 {
        self.0.get(review).map_or(0, |seen| seen.at)
    }

    /// Since when `finding` is resolved.
    pub fn resolved(&self, review: &ReviewId, finding: &FindingId) -> u64 {
        self.0.get(review).and_then(|seen| seen.resolved.get(finding)).copied().unwrap_or(0)
    }
}
