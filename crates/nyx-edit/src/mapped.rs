//! A byte buffer for a whole file, mapped from the system rather than
//! taken from malloc. macOS malloc keeps a large block once it is freed,
//! still counted in the process's memory until something reuses it: the
//! buffer a file is read into, or the bytes a save writes, would stay as a
//! second copy of the file next to the rope. A mapping is given back when
//! the buffer is dropped.

use std::io::{self, Read};
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;

pub struct Mapped {
    ptr: NonNull<u8>,
    len: usize,
    /// Bytes mapped; 0 maps nothing.
    cap: usize,
}

// The mapping belongs to the buffer alone, as a Vec's memory does.
unsafe impl Send for Mapped {}
unsafe impl Sync for Mapped {}

impl Mapped {
    pub fn new() -> Mapped {
        Mapped { ptr: NonNull::dangling(), len: 0, cap: 0 }
    }

    pub fn with_capacity(cap: usize) -> Mapped {
        let mut m = Mapped::new();
        m.reserve(cap);
        m
    }

    /// `len` zero bytes.
    pub fn zeroed(len: usize) -> Mapped {
        let mut m = Mapped::with_capacity(len);
        // Mapped memory starts zeroed.
        m.len = len;
        m
    }

    /// Room for `more` bytes after the ones there.
    pub fn reserve(&mut self, more: usize) {
        let need = self.len.checked_add(more).expect("capacity overflow");
        if need <= self.cap {
            return;
        }
        let cap = need.max(self.cap.saturating_mul(2)).max(1 << 16);
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                cap,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_ANON | libc::MAP_PRIVATE,
                -1,
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            // As a Vec that cannot grow.
            std::alloc::handle_alloc_error(std::alloc::Layout::from_size_align(cap, 1).unwrap());
        }
        let ptr = NonNull::new(ptr.cast::<u8>()).unwrap();
        unsafe {
            std::ptr::copy_nonoverlapping(self.ptr.as_ptr(), ptr.as_ptr(), self.len);
        }
        self.unmap();
        self.ptr = ptr;
        self.cap = cap;
    }

    pub fn extend_from_slice(&mut self, bytes: &[u8]) {
        self.reserve(bytes.len());
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.ptr.as_ptr().add(self.len), bytes.len());
        }
        self.len += bytes.len();
    }

    /// Reads `from` to its end, or until `limit` bytes are read, after the
    /// bytes there; as `Read::take(limit).read_to_end`.
    pub fn read_from(&mut self, from: &mut impl Read, limit: u64) -> io::Result<()> {
        let mut left = limit;
        while left > 0 {
            if self.len == self.cap {
                // Full: a small read tells the end from more to come
                // without mapping more for nothing.
                let mut probe = [0u8; 64];
                let n = loop {
                    match from.read(&mut probe[..left.min(64) as usize]) {
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                        result => break result?,
                    }
                };
                if n == 0 {
                    return Ok(());
                }
                self.extend_from_slice(&probe[..n]);
                left -= n as u64;
                continue;
            }
            let room = (self.cap - self.len).min(usize::try_from(left).unwrap_or(usize::MAX));
            // Mapped memory starts zeroed, so the spare room is initialised.
            let spare = unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr().add(self.len), room) };
            match from.read(spare) {
                Ok(0) => return Ok(()),
                Ok(n) => {
                    self.len += n;
                    left -= n as u64;
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => return Err(err),
            }
        }
        Ok(())
    }

    fn unmap(&mut self) {
        if self.cap > 0 {
            unsafe {
                libc::munmap(self.ptr.as_ptr().cast(), self.cap);
            }
        }
    }
}

impl Default for Mapped {
    fn default() -> Self {
        Mapped::new()
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        self.unmap();
    }
}

impl Deref for Mapped {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}

impl DerefMut for Mapped {
    fn deref_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl std::fmt::Debug for Mapped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Mapped({} bytes)", self.len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_and_reads_like_a_vec() {
        let mut m = Mapped::new();
        assert!(m.is_empty());
        m.extend_from_slice(b"ab");
        let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        m.extend_from_slice(&big);
        assert_eq!(&m[..2], b"ab");
        assert_eq!(&m[2..], &big[..]);

        // Exactly the capacity, more than it, and a limit.
        for (cap, len, limit) in [(100_000, 100_000, u64::MAX), (1000, 300_000, u64::MAX), (0, 70_000, 65_537), (65_536, 65_536, 65_536)] {
            let src: Vec<u8> = (0..len as u32).map(|i| (i % 253) as u8).collect();
            let mut m = Mapped::with_capacity(cap);
            m.read_from(&mut &src[..], limit).unwrap();
            let want = &src[..src.len().min(limit as usize)];
            assert_eq!(&m[..], want, "cap {cap} len {len} limit {limit}");
        }
    }
}
