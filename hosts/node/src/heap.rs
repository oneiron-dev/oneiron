//! The heap of this process, counted (row m3-an-act-is-small-in-memory): a program that names [`Counting`] as its
//! global allocator has every allocation counted here, the bytes live now and the most live at once, so the door's
//! status names the heap beside what the store's structures count of it. A program that does not name it reads 0.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static LIVE: AtomicU64 = AtomicU64::new(0);
static PEAK: AtomicU64 = AtomicU64::new(0);

/// The system's allocator, with the bytes it holds for this process counted.
pub struct Counting;

fn took(n: usize) {
    let live = LIVE.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
    PEAK.fetch_max(live, Ordering::Relaxed);
}

fn gave(n: usize) {
    LIVE.fetch_sub(n as u64, Ordering::Relaxed);
}

#[allow(unsafe_code)]
// SAFETY: all operations use System with the caller's layout and pointer unchanged.
// Accounting uses only atomics; it neither allocates nor touches the allocation.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: GlobalAlloc requires a valid, nonzero layout; we pass it straight through.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            took(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: Same layout contract as alloc; System supplies the zeroed storage.
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            took(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: The caller returns a live System allocation with its original layout.
        unsafe { System.dealloc(ptr, layout) };
        gave(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: The caller supplies a live System block, its layout and a valid new size.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            gave(layout.size());
            took(new_size);
        }
        p
    }
}

/// The bytes the program holds on its heap now, and the most it held at once (0 and 0 when [`Counting`] is not its
/// allocator).
pub fn live_and_peak() -> (u64, u64) {
    (LIVE.load(Ordering::Relaxed), PEAK.load(Ordering::Relaxed))
}

/// Microseconds since the kernel started this process, where the system says it (Linux, to its clock tick of 10 ms);
/// `None` elsewhere.
pub fn since_process_start() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
        // The fields after the name in brackets: the 22nd of the whole line is the start, in ticks since the boot.
        let ticks: u64 = stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()?;
        let up = std::fs::read_to_string("/proc/uptime").ok()?;
        let up: f64 = up.split_whitespace().next()?.parse().ok()?;
        let began = ticks as f64 / 100.0;
        Some(((up - began).max(0.0) * 1_000_000.0) as u64)
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// The memory this process holds in the machine now (Linux: `VmRSS`), in bytes; `None` elsewhere.
pub fn resident() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"))?;
        let kib: u64 = line.split_whitespace().next()?.parse().ok()?;
        Some(kib * 1024)
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// How long the store holds still before the allocator's free pages are given back.
const QUIET: Duration = Duration::from_secs(2);

/// Gives the pages the system's allocator holds free back to the system: what a fill, a compaction or a large answer
/// left allocated and free stays in the process's memory otherwise. glibc's `malloc_trim`; nothing elsewhere.
pub fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        #[allow(unsafe_code)]
        // SAFETY: glibc takes only a byte count; zero requests no extra padding.
        let _ = unsafe { malloc_trim(0) };
    }
}

/// Allocations of this size and above get pages of their own from the system, given back whole when freed.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const APART: std::ffi::c_int = 64 * 1024;

/// Keeps the large allocations apart from the many small ones: glibc's allocator raises the size above which an
/// allocation gets its own pages each time such pages are freed (up to 32 MB), so a compaction's image, a large
/// answer or a journal record otherwise lands among the rows' small allocations and leaves holes there that no
/// trim gives back. A program calls this once, first. Nothing elsewhere.
pub fn hold_large_apart() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        const M_MMAP_THRESHOLD: std::ffi::c_int = -3;
        unsafe extern "C" {
            fn mallopt(param: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
        }
        #[allow(unsafe_code)]
        // SAFETY: The startup call passes the glibc threshold selector and a positive byte count.
        let _ = unsafe { mallopt(M_MMAP_THRESHOLD, APART) };
    }
}

/// The store at rest, seen from the door's loop: once its commit has held still for [`QUIET`], the free pages go back
/// ([`give_back`]), once for that commit.
pub struct Quiet {
    seq: u64,
    since: Instant,
    given: Option<u64>,
}

impl Default for Quiet {
    fn default() -> Self {
        Quiet { seq: 0, since: Instant::now(), given: None }
    }
}

impl Quiet {
    /// After a turn of the loop, with the store's commit now.
    pub fn after_turn(&mut self, seq: u64) {
        if seq != self.seq {
            self.seq = seq;
            self.since = Instant::now();
        } else if self.given != Some(seq) && self.since.elapsed() >= QUIET {
            give_back();
            self.given = Some(seq);
        }
    }
}
