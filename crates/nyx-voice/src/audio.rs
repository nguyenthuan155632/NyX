//! Sound as numbers: its rate, its loudness, and one channel of 16 bits.

use crate::protocol::RATES;

/// The rate for sound the service does not take as it is.
const FALLBACK_RATE: u32 = 16000;

/// The rate to send sound at that was recorded at `rate`.
pub fn sending_rate(rate: u32) -> u32 {
    if RATES.contains(&rate) { rate } else { FALLBACK_RATE }
}

/// A sample in 16 bits.
pub fn to_16_bits(sample: f32) -> i16 {
    // `as` keeps to the range of the type, and makes 0 of what is no number.
    (sample * 32767.0).round() as i16
}

/// Which channel to listen to, by the energy of each; `last` is the one before.
/// Not their mean: a microphone on one channel of many would become faint, and
/// channels of opposite phase would cancel each other. Another one must be
/// clearly louder, as each change of channel can be heard as a click.
pub fn loudest(energies: &[f32], last: usize) -> usize {
    let energy = |i: usize| energies.get(i).copied().filter(|e| e.is_finite()).unwrap_or(0.0);
    let mut best = if last < energies.len() { last } else { 0 };
    let bar = energy(best) * 2.0;
    for i in 0..energies.len() {
        if energy(i) > bar && energy(i) > energy(best) {
            best = i;
        }
    }
    best
}

/// How loud this is, 0 to 1: the mean power on a scale of decibels, as the
/// ear has it, from -60 dB up.
pub fn level(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| (f64::from(s) / 32768.0).powi(2)).sum();
    let db = 10.0 * (sum / samples.len() as f64).log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0) as f32
}

/// Changes the sample rate by drawing straight lines between samples. Plain,
/// but enough for speech.
pub struct Resampler {
    from: u32,
    to: u32,
    /// The last sample of the part before.
    last: Option<i16>,
    /// Where the next sample falls, counted from `last` in steps of
    /// 1 / `to` of a sample, so that no rounding adds up.
    at: u64,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Resampler {
        assert!(from > 0 && to > 0, "a sample rate of zero");
        Resampler { from, to, last: None, at: 0 }
    }

    /// The rate of the sound it takes.
    pub fn from(&self) -> u32 {
        self.from
    }

    /// Takes the sound part by part; the parts may have any length.
    pub fn push(&mut self, samples: Vec<i16>) -> Vec<i16> {
        if self.from == self.to || samples.is_empty() {
            return samples;
        }
        let to = u64::from(self.to);
        let points: Vec<i16> = self.last.into_iter().chain(samples).collect();
        let mut out = Vec::with_capacity(points.len() * self.to as usize / self.from as usize + 1);
        let end = (points.len() as u64 - 1) * to;
        while self.at < end {
            let (i, part) = ((self.at / to) as usize, (self.at % to) as i64);
            let (a, b) = (i64::from(points[i]), i64::from(points[i + 1]));
            out.push((a + (b - a) * part / to as i64) as i16);
            self.at += u64::from(self.from);
        }
        self.at -= end;
        self.last = points.last().copied();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_rates_stay() {
        assert_eq!(sending_rate(48000), 48000);
        assert_eq!(sending_rate(96000), 16000);
    }

    #[test]
    fn samples_keep_to_16_bits() {
        assert_eq!(to_16_bits(0.5), 16384);
        assert_eq!(to_16_bits(-2.0), i16::MIN);
        assert_eq!(to_16_bits(f32::NAN), 0);
    }

    #[test]
    fn the_loudest_channel_is_heard() {
        assert_eq!(loudest(&[0.0, 0.0, 0.3, 0.1], 0), 2);
        // Not for a small difference.
        assert_eq!(loudest(&[0.2, 0.3], 0), 0);
        assert_eq!(loudest(&[0.2, 0.3], 1), 1);
        assert_eq!(loudest(&[f32::NAN, 0.1], 0), 1);
        // The device before had more channels.
        assert_eq!(loudest(&[0.1], 7), 0);
        assert_eq!(loudest(&[], 3), 0);
    }

    #[test]
    fn loudness() {
        assert_eq!(level(&[]), 0.0);
        assert_eq!(level(&[0; 100]), 0.0);
        assert!(level(&[i16::MIN; 100]) > 0.99);
        let tenth = level(&[3277; 100]);
        assert!((tenth - 40.0 / 60.0).abs() < 0.01, "{tenth}");
    }

    #[test]
    fn same_rate_is_untouched() {
        assert_eq!(Resampler::new(16000, 16000).push(vec![1, 2, 3]), [1, 2, 3]);
    }

    #[test]
    fn half_and_double() {
        assert_eq!(Resampler::new(2, 1).push(vec![0, 10, 20, 30, 40]), [0, 20]);
        assert_eq!(Resampler::new(1, 2).push(vec![0, 10, 20]), [0, 5, 10, 15]);
    }

    #[test]
    fn parts_make_the_same_sound_as_the_whole() {
        let sound: Vec<i16> = (0..9600).map(|i| ((i * 37) % 2001 - 1000) as i16).collect();
        let whole = Resampler::new(96000, 16000).push(sound.clone());
        for size in [1, 7, 1000] {
            let mut resampler = Resampler::new(96000, 16000);
            let parts: Vec<i16> =
                sound.chunks(size).flat_map(|part| resampler.push(part.to_vec())).collect();
            assert_eq!(parts, whole);
        }
    }

    #[test]
    fn length_follows_the_rates() {
        let mut resampler = Resampler::new(11025, 16000);
        let len: usize = (0..100).map(|_| resampler.push(vec![5; 1103]).len()).sum();
        assert!(len.abs_diff(110_300 * 16000 / 11025) <= 2, "{len}");
    }
}
