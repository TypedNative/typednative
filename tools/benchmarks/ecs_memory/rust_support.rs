// Benchmark instrumentation, compiled into isolated Rust copies only.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};

static ALLOCS: AtomicU64 = AtomicU64::new(0);
static FREES: AtomicU64 = AtomicU64::new(0);
struct CountedSystem;

// SAFETY: every operation forwards its unchanged pointer/layout to System.
// Relaxed counters do not participate in allocation ownership or synchronization.
unsafe impl GlobalAlloc for CountedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() { ALLOCS.fetch_add(1, Ordering::Relaxed); }
        p
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() { ALLOCS.fetch_add(1, Ordering::Relaxed); }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        FREES.fetch_add(1, Ordering::Relaxed);
        unsafe { System.dealloc(p, layout) };
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, layout, size) };
        if !q.is_null() {
            // Logical replacement, including an in-place realloc. Not a claim
            // that the OS allocated and freed two distinct physical blocks.
            ALLOCS.fetch_add(1, Ordering::Relaxed);
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        q
    }
}
#[global_allocator]
static ECS_ALLOCATOR: CountedSystem = CountedSystem;

unsafe extern "C" {
    fn ecs_opaque(address: usize);
    fn ecs_peak_rss() -> u64;
    fn ecs_peak_commit() -> u64;
}

fn opaque<T>(value: &mut T) {
    // SAFETY: the common C barrier observes no bytes and retains no pointer;
    // this address remains valid for the complete call.
    unsafe { ecs_opaque(value as *mut T as usize) };
}

fn measured_report(t0: std::time::Instant, t1: std::time::Instant,
                   t2: std::time::Instant, c1: u64, f1: u64, c2: u64, f2: u64) {
    println!("time setup_us={} work_us={} allocs={}",
             (t1 - t0).as_micros(), (t2 - t1).as_micros(), c2 - c1);
    println!("frees work={}", f2 - f1);
    // SAFETY: the zero-argument OS observer has no Rust-side preconditions.
    unsafe { println!("peak rss={} commit={}", ecs_peak_rss(), ecs_peak_commit()) };
}
