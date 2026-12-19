//! Memory taken while refusing oversized transmissions, measured with a
//! counting allocator. The file holds one test so that nothing else
//! allocates while it measures.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use common::*;
use nyx_vt::Config;

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(size: usize) {
    let now = CURRENT.fetch_add(size, Ordering::Relaxed) + size;
    PEAK.fetch_max(now, Ordering::Relaxed);
}

// SAFETY: every call goes to the system allocator unchanged; the counters
// only observe it.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
            grew(new_size);
        }
        p
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// Bytes allocated at the peak of `f`, above what was held before it.
fn peak_during(f: impl FnOnce()) -> usize {
    let before = CURRENT.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    f();
    PEAK.load(Ordering::Relaxed) - before
}

#[test]
fn compressed_raw_data_over_the_budget_is_refused_before_inflating() {
    let budget = 1 << 20;
    let mut t = T::with(20, 5, Config::default(), budget);
    // 4 MB of zeros, a few kilobytes once compressed.
    let data = zlib(&vec![0; 1000 * 1000 * 4]);
    for keys in [
        "a=t,f=32,s=1000,v=1000,o=z,i=1",
        "a=q,f=32,s=1000,v=1000,o=z,i=1",
        "a=t,f=24,s=1000,v=1000,o=z,i=1",
    ] {
        let seq = apc(keys, &data);
        let peak = peak_during(|| t.feed(&seq));
        let r = t.replies();
        assert!(r.starts_with("\x1b_Gi=1;ENOSPC"), "{keys}: {r:?}");
        assert!(peak < budget, "{keys}: {peak} bytes at the peak");
    }
    // Within the budget it still works.
    t.feed(&apc("a=t,f=32,s=100,v=100,o=z,i=2", &zlib(&[0; 100 * 100 * 4])));
    assert_eq!(t.replies(), ok(2));
    assert_eq!(t.images.used(), 100 * 100 * 4);
}
