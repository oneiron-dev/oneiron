// SPDX-License-Identifier: Apache-2.0
//! Buffers for text read from the exact index and for values that spell it (the token ids of its
//! continuations). The index wipes its opened pages when a part is detached, so that an erase clears the
//! worker; [`WipedBuf`] does the same for what the mode copies out. Its whole allocation is overwritten with
//! zeros (volatile, as `index::page_cache::wipe`) when it is cleared, before a growth releases the old storage,
//! and when it is dropped. It grows by allocating the new storage, copying, and wiping the old; never by a
//! plain `reserve` that frees unwiped memory.

use std::mem::size_of;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{compiler_fence, Ordering};

/// Element types whose every byte may be overwritten with zero.
///
/// # Safety
/// The type must hold no pointer, reference or resource, and the all-zero byte pattern must be a valid value.
pub(crate) unsafe trait PlainData: Copy {}

// SAFETY: integers: all-zero is 0.
unsafe impl PlainData for u8 {}
// SAFETY: integers: all-zero is 0.
unsafe impl PlainData for u32 {}
// SAFETY: an integer and a float: all-zero is (0, 0.0); writing the padding bytes is allowed.
unsafe impl PlainData for (u32, f64) {}
// SAFETY: integers: all-zero is (0, 0); writing the padding bytes is allowed.
unsafe impl PlainData for (u32, usize) {}
// SAFETY: integers and a float: all-zero is (0, 0, 0.0); writing the padding bytes is allowed.
unsafe impl PlainData for (usize, u32, f64) {}

/// Overwrites `len` bytes at `ptr` with zeros in a way the compiler may not remove: `explicit_bzero` where
/// glibc has it, else volatile byte writes; then a compiler fence (as `index::page_cache::wipe`, on a raw
/// pointer so that storage past a vector's length, never initialized, is covered too).
///
/// # Safety
/// `ptr` must be valid for writes of `len` bytes.
unsafe fn wipe_raw(ptr: *mut u8, len: usize) {
    if len == 0 {
        return;
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: the caller gives `len` writable bytes at `ptr`.
    unsafe {
        libc::explicit_bzero(ptr.cast(), len);
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    for i in 0..len {
        // SAFETY: `ptr + i` lies inside the `len` writable bytes the caller gives.
        unsafe { std::ptr::write_volatile(ptr.add(i), 0) };
    }
    compiler_fence(Ordering::SeqCst);
    #[cfg(test)]
    observe::record(ptr, len);
}

/// A growable buffer of plain data that never releases storage with its contents in it.
pub(crate) struct WipedBuf<T: PlainData> {
    items: Vec<T>,
}

impl<T: PlainData> Default for WipedBuf<T> {
    fn default() -> Self { Self { items: Vec::new() } }
}

impl<T: PlainData> Clone for WipedBuf<T> {
    fn clone(&self) -> Self {
        let mut copy = Self::default();
        copy.extend_from_slice(&self.items);
        copy
    }
}

/// Names the length only: the contents may spell stored text.
impl<T: PlainData> std::fmt::Debug for WipedBuf<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WipedBuf").field("len", &self.items.len()).finish()
    }
}

impl<T: PlainData> Deref for WipedBuf<T> {
    type Target = [T];
    fn deref(&self) -> &[T] { &self.items }
}

impl<T: PlainData> DerefMut for WipedBuf<T> {
    fn deref_mut(&mut self) -> &mut [T] { &mut self.items }
}

impl<T: PlainData> WipedBuf<T> {
    /// The allocation as (address, bytes), for the wipe tests.
    #[cfg(test)]
    pub(crate) fn region(&self) -> (usize, usize) {
        (self.items.as_ptr() as usize, self.items.capacity() * size_of::<T>())
    }

    /// Wipes the whole allocation, past the length included.
    fn wipe_storage(&mut self) {
        let bytes = self.items.capacity() * size_of::<T>();
        // SAFETY: the vector's allocation holds `capacity` elements of `T`, so `bytes` writable bytes (none when
        // nothing is allocated: `wipe_raw` writes nothing for 0).
        unsafe { wipe_raw(self.items.as_mut_ptr().cast(), bytes) };
    }

    /// Empties the buffer and wipes its whole allocation; the allocation is kept.
    pub(crate) fn clear(&mut self) {
        self.wipe_storage();
        // SAFETY: 0 is at most the capacity, and `T` has no drop: the elements are now zero bytes.
        unsafe { self.items.set_len(0) };
    }

    /// Room for `capacity` elements in all, contents kept. A growth allocates the new storage, copies, and
    /// wipes the old before it is released.
    pub(crate) fn reserve_total(&mut self, capacity: usize) {
        if capacity <= self.items.capacity() {
            return;
        }
        let capacity = capacity.max(self.items.capacity().saturating_mul(2)).max(16);
        let mut grown = Vec::with_capacity(capacity);
        grown.extend_from_slice(&self.items);
        self.clear();
        drop(std::mem::replace(&mut self.items, grown));
    }

    pub(crate) fn push(&mut self, item: T) {
        self.reserve_total(self.items.len().checked_add(1).expect("buffer length"));
        self.items.push(item);
    }

    pub(crate) fn extend_from_slice(&mut self, items: &[T]) {
        self.reserve_total(self.items.len().checked_add(items.len()).expect("buffer length"));
        self.items.extend_from_slice(items);
    }

    /// The vector for an API that clears and fills a `&mut Vec<T>` (the index seam's `turn_bytes`,
    /// [`super::csm_distribution`]), with room for `capacity` elements first. A callee that writes at most
    /// `capacity` elements never makes it grow, so no storage is released unwiped; what it leaves past the
    /// new length is wiped at the next [`WipedBuf::clear`], growth or drop.
    pub(crate) fn vec_for_fill(&mut self, capacity: usize) -> &mut Vec<T> {
        self.reserve_total(capacity);
        &mut self.items
    }
}

impl<T: PlainData> Drop for WipedBuf<T> {
    fn drop(&mut self) { self.wipe_storage(); }
}

/// Test observation: every region `wipe_raw` zeroed on this thread, read back right after the wipe while it
/// is still allocated.
#[cfg(test)]
pub(crate) mod observe {
    use std::cell::RefCell;

    /// (address, bytes, every byte zero after the wipe).
    pub(crate) type Wipe = (usize, usize, bool);

    thread_local! {
        static WIPES: RefCell<Vec<Wipe>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn record(ptr: *mut u8, len: usize) {
        // SAFETY: `wipe_raw` just wrote these `len` bytes, so they are initialized and still allocated.
        let zero = (0..len).all(|i| unsafe { std::ptr::read_volatile(ptr.add(i)) } == 0);
        WIPES.with(|w| w.borrow_mut().push((ptr as usize, len, zero)));
    }

    /// The wipes recorded since the last call.
    pub(crate) fn take() -> Vec<Wipe> { WIPES.with(|w| std::mem::take(&mut *w.borrow_mut())) }

    /// Whether the region `(address, bytes)` was wiped in full, all zero.
    pub(crate) fn wiped(wipes: &[Wipe], address: usize, bytes: usize) -> bool {
        wipes.iter().any(|&(a, n, zero)| zero && a <= address && address + bytes <= a + n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_is_zero_after_clear_growth_and_drop() {
        observe::take();
        let mut b = WipedBuf::<u8>::default();
        b.extend_from_slice(b"stored text read from the index");
        let first = b.region();
        assert!(first.1 >= 31);
        // A growth: the old storage is wiped in full before it is released; the contents move.
        b.extend_from_slice(&[b'x'; 200]);
        assert!(observe::wiped(&observe::take(), first.0, first.1));
        assert_eq!(&b[..31], b"stored text read from the index");
        assert_eq!(b.len(), 231);
        // A clear: the whole allocation, past the length included, is zero; the allocation stays.
        let second = b.region();
        b.clear();
        assert!(b.is_empty() && observe::wiped(&observe::take(), second.0, second.1));
        assert_eq!(b.region(), second);
        // A fill through the vector that stays within the room asked for does not grow; the drop wipes.
        b.vec_for_fill(64).extend_from_slice(b"continuation");
        assert_eq!(b.region(), second);
        drop(b);
        assert!(observe::wiped(&observe::take(), second.0, second.1));
    }

    #[test]
    fn plain_tuples_are_wiped_with_their_padding() {
        observe::take();
        let mut b = WipedBuf::<(u32, f64)>::default();
        for i in 0..40u32 {
            b.push((i, f64::from(i) / 3.0));
        }
        assert_eq!(b[39], (39, 13.0));
        let r = b.region();
        let copy = b.clone();
        drop(b);
        assert!(observe::wiped(&observe::take(), r.0, r.1));
        assert_eq!(copy.len(), 40);
    }
}
