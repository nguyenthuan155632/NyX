//! Which parts of a frame differ from another one.
//!
//! The frame is cut into square tiles. For each tile the colour samples that
//! differ are counted, 16 or 32 at a time where the processor can.

use crate::coords::Rect;
use crate::image::Image;

/// Differences too small to be a change of the page.
///
/// A tile has changed when more than `samples` of its colour samples differ
/// by more than `level`, or when one in `share` of them differs by more than
/// `faint`: a pale highlight behind a row is a change, though no single
/// sample of it moves far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tolerance {
    pub level: u8,
    pub samples: u32,
    pub faint: u8,
    pub share: u32,
}

impl Tolerance {
    /// For frames that arrive exactly as they were drawn (PNG): leaves out a
    /// stray pixel or two, and the slight shifts of smoothed edges.
    pub const EXACT: Tolerance = Tolerance {
        level: 12,
        samples: 6,
        faint: 2,
        share: 16,
    };
    /// For JPEG, where a change also disturbs the pixels around it.
    pub const LOSSY: Tolerance = Tolerance {
        level: 28,
        samples: 12,
        faint: 6,
        share: 8,
    };
}

/// How a frame is cut into tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Grid {
    pub width: u32,
    pub height: u32,
    /// Side of a tile in pixels; those at the right and bottom are cut off.
    pub tile: u32,
    pub columns: u32,
    pub rows: u32,
}

impl Grid {
    pub fn new(width: u32, height: u32, tile: u32) -> Grid {
        Grid {
            width,
            height,
            tile,
            columns: width.div_ceil(tile),
            rows: height.div_ceil(tile),
        }
    }

    pub fn len(&self) -> usize {
        self.columns as usize * self.rows as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether two tiles are the same or beside each other, corners included.
    pub fn touch(&self, a: usize, b: usize) -> bool {
        let at = |tile: usize| (tile as u32 % self.columns, tile as u32 / self.columns);
        let ((ax, ay), (bx, by)) = (at(a), at(b));
        ax.abs_diff(bx) < 2 && ay.abs_diff(by) < 2
    }

    /// The pixels of tile number `i`, counted row by row.
    pub fn rect(&self, i: usize) -> Rect<u32> {
        let (column, row) = (i as u32 % self.columns, i as u32 / self.columns);
        let (x, y) = (column * self.tile, row * self.tile);
        Rect::new(
            x,
            y,
            self.tile.min(self.width - x),
            self.tile.min(self.height - y),
        )
    }
}

/// Counts the samples that differ by more than each of two levels.
type Count = fn(&[u8], &[u8], u8, u8) -> (u32, u32);

/// The fastest way this processor has.
fn best() -> Count {
    #[cfg(target_arch = "aarch64")]
    {
        neon::count
    }
    #[cfg(target_arch = "x86_64")]
    {
        if avx2::available() {
            avx2::count
        } else {
            scalar
        }
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        scalar
    }
}

/// Compares two images of the size of `grid`. `changed` gets, for every tile,
/// how many of its samples differ, or 0 if the tile counts as unchanged.
pub fn compare(a: &Image, b: &Image, grid: &Grid, tolerance: &Tolerance, changed: &mut Vec<u32>) {
    compare_with(best(), a, b, grid, tolerance, changed);
}

fn compare_with(
    count: Count,
    a: &Image,
    b: &Image,
    grid: &Grid,
    tolerance: &Tolerance,
    changed: &mut Vec<u32>,
) {
    assert_eq!(a.bounds(), b.bounds());
    assert_eq!((a.width, a.height), (grid.width, grid.height));
    changed.clear();
    changed.resize(grid.len(), 0);
    if grid.is_empty() {
        return;
    }
    let stride = a.stride();
    let across = grid.tile as usize * 3;
    let mut sums = vec![(0u32, 0u32); grid.columns as usize];
    let bands = stride * grid.tile as usize;
    let tiles = changed.chunks_mut(grid.columns as usize);
    for ((a, b), tiles) in a.rgb.chunks(bands).zip(b.rgb.chunks(bands)).zip(tiles) {
        sums.fill((0, 0));
        for (a, b) in a.chunks_exact(stride).zip(b.chunks_exact(stride)) {
            // Most rows of most frames are the same.
            if a == b {
                continue;
            }
            for ((a, b), sum) in a.chunks(across).zip(b.chunks(across)).zip(&mut sums) {
                let (far, near) = count(a, b, tolerance.level, tolerance.faint);
                sum.0 += far;
                sum.1 += near;
            }
        }
        let height = a.len() / stride;
        for (i, (&(far, near), out)) in sums.iter().zip(tiles).enumerate() {
            let width = across.min(stride - i * across);
            let samples = (width * height) as u32;
            if far > tolerance.samples || (near > 0 && near >= samples / tolerance.share) {
                *out = near;
            }
        }
    }
}

fn scalar(a: &[u8], b: &[u8], level: u8, faint: u8) -> (u32, u32) {
    let mut counts = (0, 0);
    for (a, b) in a.iter().zip(b) {
        let d = a.abs_diff(*b);
        counts.0 += u32::from(d > level);
        counts.1 += u32::from(d > faint);
    }
    counts
}

#[cfg(target_arch = "aarch64")]
mod neon {
    use std::arch::aarch64::*;

    /// NEON is part of every 64-bit ARM processor this is built for.
    pub fn count(a: &[u8], b: &[u8], level: u8, faint: u8) -> (u32, u32) {
        let (mut far, mut near) = (0u32, 0u32);
        // Each step adds at most 1 to a byte of the counters, so they are
        // emptied before 256 steps.
        for (a, b) in a.chunks(16 * 255).zip(b.chunks(16 * 255)) {
            let (a, a_rest) = a.as_chunks::<16>();
            let (b, b_rest) = b.as_chunks::<16>();
            // SAFETY: NEON is available, and each load reads the 16 bytes of
            // one chunk.
            unsafe {
                let (level, faint) = (vdupq_n_u8(level), vdupq_n_u8(faint));
                let (mut f, mut n) = (vdupq_n_u8(0), vdupq_n_u8(0));
                for (a, b) in a.iter().zip(b) {
                    let d = vabdq_u8(vld1q_u8(a.as_ptr()), vld1q_u8(b.as_ptr()));
                    // A true comparison is all ones, which is -1.
                    f = vsubq_u8(f, vcgtq_u8(d, level));
                    n = vsubq_u8(n, vcgtq_u8(d, faint));
                }
                far += vaddlvq_u8(f) as u32;
                near += vaddlvq_u8(n) as u32;
            }
            let rest = super::scalar(a_rest, b_rest, level, faint);
            far += rest.0;
            near += rest.1;
        }
        (far, near)
    }
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use std::arch::x86_64::*;

    pub fn available() -> bool {
        is_x86_feature_detected!("avx2")
    }

    pub fn count(a: &[u8], b: &[u8], level: u8, faint: u8) -> (u32, u32) {
        assert!(available());
        // SAFETY: the processor has AVX2.
        unsafe { inner(a, b, level, faint) }
    }

    #[target_feature(enable = "avx2")]
    fn inner(a: &[u8], b: &[u8], level: u8, faint: u8) -> (u32, u32) {
        let (a, a_rest) = a.as_chunks::<32>();
        let (b, b_rest) = b.as_chunks::<32>();
        let zero = _mm256_setzero_si256();
        let (level_v, faint_v) = (_mm256_set1_epi8(level as i8), _mm256_set1_epi8(faint as i8));
        let (mut same_far, mut same_near) = (zero, zero);
        for (a, b) in a.iter().zip(b) {
            // SAFETY: each load reads the 32 bytes of one chunk.
            let (a, b) = unsafe {
                (
                    _mm256_loadu_si256(a.as_ptr().cast()),
                    _mm256_loadu_si256(b.as_ptr().cast()),
                )
            };
            let d = _mm256_or_si256(_mm256_subs_epu8(a, b), _mm256_subs_epu8(b, a));
            // d <= level exactly where the saturating d - level is 0. One bit
            // of each such byte is counted.
            let one = _mm256_set1_epi8(1);
            let within = |v| {
                let is = _mm256_cmpeq_epi8(_mm256_subs_epu8(d, v), zero);
                _mm256_sad_epu8(_mm256_and_si256(is, one), zero)
            };
            same_far = _mm256_add_epi64(same_far, within(level_v));
            same_near = _mm256_add_epi64(same_near, within(faint_v));
        }
        let sum = |v: __m256i| {
            // SAFETY: both are 32 bytes of plain numbers.
            let parts: [u64; 4] = unsafe { std::mem::transmute(v) };
            parts.iter().sum::<u64>() as u32
        };
        let whole = a.len() as u32 * 32;
        let rest = super::scalar(a_rest, b_rest, level, faint);
        (
            whole - sum(same_far) + rest.0,
            whole - sum(same_near) + rest.1,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Small and repeatable; the quality of the numbers does not matter.
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    fn noise(width: u32, height: u32, seed: u64) -> Image {
        let mut r = Random(seed);
        let rgb = (0..width * height * 3).map(|_| r.next() as u8).collect();
        Image { width, height, rgb }
    }

    fn changed(a: &Image, b: &Image, tile: u32) -> Vec<usize> {
        let grid = Grid::new(a.width, a.height, tile);
        let mut out = Vec::new();
        compare(a, b, &grid, &Tolerance::EXACT, &mut out);
        (0..out.len()).filter(|&i| out[i] > 0).collect()
    }

    fn paint(image: &mut Image, r: Rect<u32>, color: [u8; 3]) {
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let at = (y * image.width + x) as usize * 3;
                image.rgb[at..at + 3].copy_from_slice(&color);
            }
        }
    }

    #[test]
    fn every_way_of_counting_agrees() {
        let mut r = Random(7);
        for len in (0..200).chain([16 * 255, 16 * 255 + 1, 10_000]) {
            let a: Vec<u8> = (0..len).map(|_| r.next() as u8).collect();
            // Half of them near, so that both levels are met exactly.
            let b: Vec<u8> = a
                .iter()
                .map(|&v| match r.next() % 4 {
                    0 => r.next() as u8,
                    1 => v,
                    _ => v.wrapping_add((r.next() % 32) as u8),
                })
                .collect();
            for (level, faint) in [(12, 2), (28, 6), (0, 0), (255, 254), (127, 128)] {
                let want = scalar(&a, &b, level, faint);
                assert_eq!(best()(&a, &b, level, faint), want, "len {len}");
            }
        }
        // All different, for as long as the counters could overflow.
        let (a, b) = (vec![0u8; 100_000], vec![255u8; 100_000]);
        assert_eq!(best()(&a, &b, 12, 2), (100_000, 100_000));
    }

    #[test]
    fn the_fast_path_is_in_use_here() {
        #[cfg(target_arch = "aarch64")]
        assert!(std::ptr::fn_addr_eq(best(), neon::count as Count));
        #[cfg(target_arch = "x86_64")]
        if avx2::available() {
            assert!(std::ptr::fn_addr_eq(best(), avx2::count as Count));
        }
    }

    #[test]
    fn images_agree_whatever_the_size() {
        for (w, h) in [(1, 1), (31, 33), (64, 64), (100, 70), (129, 65)] {
            let (a, mut b) = (noise(w, h, 3), noise(w, h, 3));
            assert_eq!(changed(&a, &b, 32), [] as [usize; 0]);
            paint(
                &mut b,
                Rect::new(w / 2, h / 2, w - w / 2, h - h / 2),
                [0, 99, 200],
            );
            for tile in [32, 64] {
                let grid = Grid::new(w, h, tile);
                let (mut fast, mut slow) = (Vec::new(), Vec::new());
                compare(&a, &b, &grid, &Tolerance::EXACT, &mut fast);
                compare_with(scalar, &a, &b, &grid, &Tolerance::EXACT, &mut slow);
                assert_eq!(fast, slow);
            }
        }
    }

    #[test]
    fn only_the_tiles_touched_are_reported() {
        let a = noise(200, 100, 5);
        let mut b = a.clone();
        // The last tile is 8 pixels wide and 4 high.
        paint(&mut b, Rect::new(195, 97, 3, 2), [255, 0, 0]);
        paint(&mut b, Rect::new(40, 40, 3, 3), [255, 0, 0]);
        assert_eq!(Grid::new(200, 100, 32).rect(27), Rect::new(192, 96, 8, 4));
        assert_eq!(changed(&a, &b, 32), [8, 27]);
    }

    #[test]
    fn rendering_noise_is_let_pass_and_pale_changes_are_not() {
        let mut a = Image {
            width: 64,
            height: 64,
            rgb: vec![250; 64 * 64 * 3],
        };
        let base = a.clone();
        // Every sample off by a little, and two pixels off by a lot.
        a.rgb.iter_mut().for_each(|v| *v -= 2);
        paint(&mut a, Rect::new(3, 3, 2, 1), [0, 0, 0]);
        assert!(changed(&base, &a, 32).is_empty());
        // A row highlight: 5 of 255, but over a quarter of the tile.
        let mut b = base.clone();
        paint(&mut b, Rect::new(0, 0, 64, 8), [245, 245, 245]);
        assert_eq!(changed(&base, &b, 32), [0, 1]);
        // One more pixel than the noise above.
        let mut c = base.clone();
        paint(&mut c, Rect::new(3, 3, 3, 1), [0, 0, 0]);
        assert_eq!(changed(&base, &c, 32), [0]);
    }
}
