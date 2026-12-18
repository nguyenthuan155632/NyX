//! Single-producer single-consumer byte ring between the I/O thread and the
//! consumer thread.
//!
//! The I/O thread `read(2)`s straight into the free part of the ring and the
//! consumer hands the filled part straight to the sink, so bytes are copied
//! once, by the kernel. Positions only grow; the index into the buffer is the
//! position modulo the (power of two) capacity. A full ring is the
//! back-pressure: the I/O thread stops reading, the kernel's queue fills, and
//! the child blocks in write(2).

use std::sync::atomic::{AtomicUsize, Ordering};

pub(crate) struct Ring {
    /// From `Box<[u8]>::into_raw`; freed in `Drop`.
    buf: *mut u8,
    mask: usize,
    /// Bytes ever written; advanced by the producer only.
    head: Padded,
    /// Bytes ever consumed; advanced by the consumer only.
    tail: Padded,
}

/// Keeps the two positions on separate cache lines (128 bytes on Apple
/// silicon), so that each side's stores do not evict the other's.
#[repr(align(128))]
struct Padded(AtomicUsize);

impl std::ops::Deref for Padded {
    type Target = AtomicUsize;
    fn deref(&self) -> &AtomicUsize {
        &self.0
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        let slice = std::ptr::slice_from_raw_parts_mut(self.buf, self.mask + 1);
        // SAFETY: `buf` came from `Box::into_raw` of a slice of this length
        // and is freed only here.
        drop(unsafe { Box::from_raw(slice) });
    }
}

// SAFETY: the producer only writes bytes in [head, tail + capacity) and the
// consumer only reads bytes in [tail, head); the two ranges never overlap and
// each side publishes its position with release ordering after it is done
// with the bytes, acquiring the other side's position before use.
unsafe impl Sync for Ring {}
// SAFETY: as above; the buffer itself is plain bytes.
unsafe impl Send for Ring {}

impl Ring {
    /// A ring of at least `capacity` bytes (rounded up to a power of two,
    /// minimum 4 KiB).
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(4096).next_power_of_two();
        // Zeroed allocations come from calloc: pages are only touched (and
        // only count towards memory use) once output fills them.
        let buf = Box::into_raw(vec![0u8; cap].into_boxed_slice()).cast::<u8>();
        Self {
            buf,
            mask: cap - 1,
            head: Padded(AtomicUsize::new(0)),
            tail: Padded(AtomicUsize::new(0)),
        }
    }

    pub fn capacity(&self) -> usize {
        self.mask + 1
    }

    /// Bytes waiting for the consumer.
    pub fn len(&self) -> usize {
        self.head.load(Ordering::Acquire) - self.tail.load(Ordering::Acquire)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Stream position of the next byte the producer will write (bytes
    /// ever written). Exact on the producer's thread.
    pub fn produced(&self) -> usize {
        self.head.load(Ordering::Acquire)
    }

    /// Stream position of the next byte the consumer will read (bytes ever
    /// consumed). Exact on the consumer's thread.
    pub fn consumed(&self) -> usize {
        self.tail.load(Ordering::Acquire)
    }

    /// Producer: the contiguous free region to fill next, as (pointer,
    /// length). Length 0 means the ring is full.
    pub fn free_region(&self) -> (*mut u8, usize) {
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        let free = self.capacity() - (head - tail);
        let at = head & self.mask;
        let len = free.min(self.capacity() - at);
        // SAFETY: `at` < capacity, so the pointer stays inside the buffer.
        (unsafe { self.buf.add(at) }, len)
    }

    /// Producer: `n` bytes of the free region were filled.
    pub fn commit(&self, n: usize) {
        let head = self.head.load(Ordering::Relaxed);
        self.head.store(head + n, Ordering::SeqCst);
    }

    /// Consumer: the contiguous filled region, at most `max` bytes.
    pub fn filled(&self, max: usize) -> &[u8] {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        let at = tail & self.mask;
        let len = (head - tail).min(self.capacity() - at).min(max);
        // SAFETY: [tail, tail + len) lies within [tail, head), which the
        // producer has published and will not touch until the consumer moves
        // `tail` past it; `at + len` does not pass the end of the buffer.
        unsafe { std::slice::from_raw_parts(self.buf.add(at).cast_const(), len) }
    }

    /// Consumer: the first `n` bytes returned by `filled` are done with.
    pub fn consume(&self, n: usize) {
        let tail = self.tail.load(Ordering::Relaxed);
        self.tail.store(tail + n, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn wraps_and_keeps_order() {
        let ring = Arc::new(Ring::new(4096));
        let total = 10_000_000usize;
        let producer = {
            let ring = ring.clone();
            std::thread::spawn(move || {
                let mut next = 0usize;
                while next < total {
                    let (ptr, len) = ring.free_region();
                    if len == 0 {
                        std::thread::yield_now();
                        continue;
                    }
                    let n = len.min(777).min(total - next);
                    for i in 0..n {
                        // SAFETY: `ptr` is valid for `len` >= `n` bytes.
                        unsafe { *ptr.add(i) = ((next + i) % 251) as u8 };
                    }
                    ring.commit(n);
                    next += n;
                }
            })
        };
        let mut seen = 0usize;
        while seen < total {
            let data = ring.filled(1000);
            if data.is_empty() {
                std::thread::yield_now();
                continue;
            }
            for (i, &b) in data.iter().enumerate() {
                assert_eq!(b, ((seen + i) % 251) as u8);
            }
            let n = data.len();
            ring.consume(n);
            seen += n;
        }
        producer.join().unwrap();
    }
}
