//! Which findings of many to show, as typed in one line: `agent:perf
//! file:src/ cat:perf is:open` and any other words. All that is said has to
//! hold, but of one key said twice only one, so `sev:high sev:critical` is
//! both. A key with nothing after it yet asks for nothing, as the line is
//! read at every letter.

use crate::anchor::Resolution;
use crate::item::Item;
use crate::review::Review;
use crate::reviewer::By;
use crate::standing;

/// The keys, as the person is told of them.
pub const KEYS: &str = "agent: file: cat: sev: conf: is:open is:stale";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    /// Who found it.
    Agent,
    /// A part of the path of any of its locations.
    File,
    Category,
    Severity,
    Confidence,
    /// Its status, whether it was checked, or where it is: `open`,
    /// `unverified`, `stale`.
    Is,
}

/// What `is:` says of where a finding is.
const PLACES: [&str; 3] = ["here", "stale", "unavailable"];

/// See the module.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    terms: Vec<(Key, String)>,
    /// In small letters.
    words: Vec<String>,
}

impl Filter {
    pub fn parse(line: &str) -> Filter {
        let mut filter = Filter::default();
        for word in line.split_whitespace() {
            let word = word.to_lowercase();
            let term = word.split_once(':').and_then(|(key, value)| Some((key_of(key)?, value.to_string())));
            match term {
                Some((_, value)) if value.is_empty() => {}
                Some(term) => filter.terms.push(term),
                None => filter.words.push(word),
            }
        }
        filter
    }

    /// Nothing is asked for: all are shown.
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty() && self.words.is_empty()
    }

    /// What is asked for depends on where the findings are now, so all of
    /// them have to be looked for.
    pub fn asks_where(&self) -> bool {
        self.terms.iter().any(|(key, value)| *key == Key::Is && PLACES.iter().any(|name| name.starts_with(value.as_str())))
    }

    /// Whether `item` of `review` is asked for. `place` is where its first
    /// location is, as far as that is known.
    pub fn takes(&self, review: &Review, item: &Item, place: Option<&Resolution>) -> bool {
        let agent = review.name(By::Reviewer(item.by)).to_lowercase();
        let holds = |(key, value): &(Key, String)| match key {
            Key::Agent => agent.contains(value),
            Key::File => in_path(item, value),
            Key::Category => item.finding.category.name().starts_with(value.as_str()),
            Key::Severity => item.finding.severity.name().starts_with(value.as_str()),
            Key::Confidence => item.finding.confidence.name().starts_with(value.as_str()),
            Key::Is => is(item, place, value),
        };
        let all_keys = self.terms.iter().all(|(key, _)| self.terms.iter().filter(|(k, _)| k == key).any(holds));
        all_keys && (self.words.is_empty() || {
            let f = &item.finding;
            let said = format!("{} {} {} {} {agent}", f.title, f.severity.name(), f.category.name(), f.confidence.name()).to_lowercase();
            self.words.iter().all(|w| said.contains(w) || in_path(item, w))
        })
    }
}

fn key_of(word: &str) -> Option<Key> {
    Some(match word {
        "agent" | "by" => Key::Agent,
        "file" | "path" => Key::File,
        "cat" | "category" => Key::Category,
        "sev" | "severity" => Key::Severity,
        "conf" | "confidence" => Key::Confidence,
        "is" => Key::Is,
        _ => return None,
    })
}

fn in_path(item: &Item, part: &str) -> bool {
    (0..item.finding.locations.len()).filter_map(|i| item.location(i)).any(|l| l.path().to_lowercase().contains(part))
}

fn is(item: &Item, place: Option<&Resolution>, value: &str) -> bool {
    let place = match place {
        Some(Resolution::Resolved(_)) => PLACES[0],
        Some(place) => place.name(),
        None => "",
    };
    [item.status().name(), standing::verified(item.verification.as_ref()), place].iter().any(|name| name.starts_with(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anchor::Place;
    use crate::store::tests::{ME, finding, new};
    use crate::{Category, FindingId, Severity, Status, Store};

    #[test]
    fn what_is_typed_is_what_is_shown() {
        let mut s = Store::default();
        let id = s.start(ME, crate::NewReview { agent: Some("Perf bot".into()), ..new() }).unwrap();
        for (name, category, severity) in [("submit", Category::Correctness, Severity::High), ("slow list", Category::Performance, Severity::Low)] {
            let (mut f, b) = finding(name.split(' ').next().unwrap(), 1, name);
            (f.category, f.severity) = (category, severity);
            s.publish(ME, &id, f, b).unwrap();
        }
        let review = s.get(&id).unwrap();
        let here = Resolution::Resolved(Place::File);
        let shown = |line: &str| {
            let filter = Filter::parse(line);
            let takes = |(i, item): &(usize, &std::sync::Arc<Item>)| filter.takes(review, item, Some(if *i == 0 { &here } else { &Resolution::Stale }));
            review.items.iter().enumerate().filter(takes).map(|(_, i)| i.finding.id.as_str()).collect::<Vec<_>>().join(" ")
        };
        for (line, want) in [
            ("", "submit slow"),
            ("cat:perf", "slow"),
            ("CAT:Perf SLOW", "slow"),
            ("cat:perf submit", ""),
            ("cat:perf cat:corr", "submit slow"),
            ("sev:hi", "submit"),
            ("agent:bot", "submit slow"),
            ("agent:other", ""),
            ("agent:", "submit slow"),
            ("file:src/check", "submit slow"),
            ("file:src/pay", ""),
            ("checkout.ts", "submit slow"),
            ("is:open", "submit slow"),
            ("is:stale", "slow"),
            ("is:here", "submit"),
            ("is:closed", ""),
            ("is:unverified", "submit slow"),
            ("is:verified", ""),
            ("conf:repro", "submit slow"),
            ("conf:possible", ""),
            ("high", "submit"),
            ("a::b", ""),
        ] {
            assert_eq!(shown(line), want, "{line}");
        }
        assert!(Filter::parse(" agent: ").is_empty() && !Filter::parse("x").is_empty());
        let asks = |line: &str| Filter::parse(line).asks_where();
        assert!(asks("is:stale") && asks("x is:un") && !asks("is:open") && !asks("stale is:"));
    }

    #[test]
    fn what_was_made_of_a_finding_is_asked_for_by_its_name() {
        let mut s = Store::default();
        let id = s.start(ME, new()).unwrap();
        let one = [FindingId::new(0, "a")];
        let (f, b) = finding("a", 1, "A");
        s.publish(ME, &id, f, b).unwrap();
        for status in Status::ALL {
            s.say(&id, &one, status, (status == Status::Assigned).then(|| "me".into())).unwrap();
            let review = s.get(&id).unwrap();
            let is: Vec<Status> = Status::ALL.into_iter().filter(|s| Filter::parse(&format!("is:{}", s.name())).takes(review, &review.items[0], None)).collect();
            assert_eq!(is, [status]);
        }
        for (passed, want) in [(None, "unverified"), (Some(true), "verified"), (Some(false), "failed")] {
            s.checked(&id, &one, passed).unwrap();
            let review = s.get(&id).unwrap();
            let is: Vec<&str> = ["unverified", "verified", "failed"].into_iter().filter(|w| Filter::parse(&format!("is:{w}")).takes(review, &review.items[0], None)).collect();
            assert_eq!(is, [want]);
        }
    }
}
