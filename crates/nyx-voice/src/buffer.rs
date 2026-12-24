//! Holds sound back until there is a message's worth of it, and while there
//! is nobody to send it to.

use std::collections::VecDeque;
use std::time::Duration;

/// Sound kept while the socket opens, in seconds. The oldest goes first.
const HELD_SECS: usize = 5;

pub struct Buffer {
    samples: VecDeque<i16>,
    rate: usize,
}

impl Buffer {
    pub fn new(rate: u32) -> Buffer {
        Buffer { samples: VecDeque::new(), rate: rate as usize }
    }

    /// How long the sound in it lasts.
    pub fn length(&self) -> Duration {
        Duration::from_secs_f64(self.samples.len() as f64 / self.rate as f64)
    }

    pub fn push(&mut self, samples: &[i16]) {
        self.samples.extend(samples);
        let over = self.samples.len().saturating_sub(HELD_SECS * self.rate);
        self.samples.drain(..over);
    }

    /// The next message's worth: a tenth of a second at least, and up to a
    /// second when more has piled up, both as the service asks.
    pub fn next(&mut self) -> Option<Vec<i16>> {
        (self.samples.len() >= self.rate / 10).then(|| self.take())
    }

    /// Adds silence until the last message's worth is full.
    pub fn pad(&mut self) {
        let part = self.rate / 10;
        self.samples.resize(self.samples.len().next_multiple_of(part), 0);
    }

    /// Up to a second of what is there, however little.
    pub fn rest(&mut self) -> Option<Vec<i16>> {
        (!self.samples.is_empty()).then(|| self.take())
    }

    fn take(&mut self) -> Vec<i16> {
        let len = self.samples.len().min(self.rate);
        self.samples.drain(..len).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_a_tenth_of_a_second() {
        let mut buffer = Buffer::new(1000);
        buffer.push(&[1; 99]);
        assert_eq!(buffer.next(), None);
        buffer.push(&[1; 1]);
        assert_eq!(buffer.next().map(|c| c.len()), Some(100));
        assert_eq!(buffer.rest(), None);
    }

    #[test]
    fn what_piled_up_goes_in_seconds() {
        let mut buffer = Buffer::new(1000);
        buffer.push(&[1; 2050]);
        assert_eq!(buffer.next().map(|c| c.len()), Some(1000));
        assert_eq!(buffer.next().map(|c| c.len()), Some(1000));
        assert_eq!(buffer.next(), None);
        assert_eq!(buffer.rest().map(|c| c.len()), Some(50));
    }

    #[test]
    fn silence_fills_the_last_part() {
        let mut buffer = Buffer::new(100);
        buffer.push(&[1; 12]);
        buffer.pad();
        assert_eq!(buffer.next(), Some([vec![1; 12], vec![0; 8]].concat()));
        buffer.pad();
        assert_eq!(buffer.next(), None);
    }

    #[test]
    fn keeps_the_newest() {
        let mut buffer = Buffer::new(1);
        buffer.push(&[1, 2, 3, 4, 5, 6, 7]);
        let kept: Vec<i16> = std::iter::from_fn(|| buffer.rest()).flatten().collect();
        assert_eq!(kept, [3, 4, 5, 6, 7]);
    }
}
