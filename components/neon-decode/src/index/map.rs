// SPDX-License-Identifier: Apache-2.0
//! A read-only byte region of one index file: a shared read-only mapping of a received descriptor, or (tests
//! and the benchmark) an owned buffer. Worker contract of wire v3.2 (answer 22, point 2): the region is mapped
//! `PROT_READ`, `MAP_SHARED`, advised `MADV_RANDOM`, and the caller closes the descriptor right after the map.

use std::{fs::File, os::fd::AsRawFd, ptr::NonNull};

enum Region {
    Mapped { ptr: NonNull<u8>, len: usize },
    Owned(Vec<u8>),
    /// Owned bytes derived from text, zeroed when dropped.
    OwnedWiped(Vec<u8>),
}

/// The bytes of one index file. Dropping it unmaps the region before `drop` returns.
pub struct Mapping {
    region: Region,
}

// SAFETY: the mapped region is PROT_READ and never written through this type; the host hands sealed,
// immutable files (memfd with F_SEAL_WRITE | F_SEAL_GROW | F_SEAL_SHRINK, or read-only shared memory).
// Only Drop unmaps, and no slice outlives the borrow of `self`.
unsafe impl Send for Mapping {}
unsafe impl Sync for Mapping {}

impl Mapping {
    /// Maps exactly `len` bytes of `file` from offset 0. The descriptor may be closed as soon as this returns.
    /// `len == 0` gives an empty region without a map (an attach refuses a 0-byte file by name).
    pub fn map_file(file: &File, len: usize) -> crate::Result<Self> {
        if len == 0 {
            return Ok(Self::from_vec(Vec::new()));
        }
        if len > isize::MAX as usize {
            return Err(format!("index file of {len} bytes cannot be mapped"));
        }
        let meta = file.metadata().map_err(|e| format!("index file fstat: {e}"))?;
        // A map past the end of the file faults on first touch (SIGBUS); refuse it here.
        if meta.len() < len as u64 {
            return Err(format!("index file holds {} bytes, {len} were named", meta.len()));
        }
        // SAFETY: the descriptor is live for this call; offset 0 and `len` lie inside the file (checked above).
        let raw = unsafe {
            libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, file.as_raw_fd(), 0)
        };
        if raw == libc::MAP_FAILED {
            return Err(format!("index file mmap: {}", std::io::Error::last_os_error()));
        }
        let Some(ptr) = NonNull::new(raw.cast::<u8>()) else {
            return Err("index file mmap returned null".into());
        };
        // SAFETY: `raw` is the start of a live mapping of `len` bytes made above. The advice only changes
        // read-ahead, so its result is not an error of the map.
        unsafe {
            libc::madvise(raw, len, libc::MADV_RANDOM);
        }
        Ok(Self { region: Region::Mapped { ptr, len } })
    }

    /// An owned region (tests, the benchmark, a file built in memory).
    pub fn from_vec(bytes: Vec<u8>) -> Self {
        Self { region: Region::Owned(bytes) }
    }

    /// An owned region whose bytes are zeroed when it is dropped (a derived index built from text).
    pub(crate) fn from_vec_wiped_on_drop(bytes: Vec<u8>) -> Self {
        Self { region: Region::OwnedWiped(bytes) }
    }

    pub fn bytes(&self) -> &[u8] {
        match &self.region {
            // SAFETY: the mapping of `len` bytes lives as long as `self` and is never written.
            Region::Mapped { ptr, len } => unsafe { std::slice::from_raw_parts(ptr.as_ptr(), *len) },
            Region::Owned(bytes) | Region::OwnedWiped(bytes) => bytes,
        }
    }

    pub fn len(&self) -> usize {
        match &self.region {
            Region::Mapped { len, .. } => *len,
            Region::Owned(bytes) | Region::OwnedWiped(bytes) => bytes.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// True for a region mapped from a descriptor, false for an owned buffer.
    pub fn is_mapped(&self) -> bool {
        matches!(self.region, Region::Mapped { .. })
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        if let Region::Mapped { ptr, len } = self.region {
            // SAFETY: this value is the only owner of the mapping; no borrowed slice outlives `self`.
            unsafe {
                libc::munmap(ptr.as_ptr().cast(), len);
            }
        }
        if let Region::OwnedWiped(bytes) = &mut self.region {
            super::page_cache::wipe(bytes);
        }
    }
}

impl std::fmt::Debug for Mapping {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mapping").field("len", &self.len()).field("mapped", &self.is_mapped()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temporary_file(bytes: &[u8]) -> (std::path::PathBuf, File) {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("neon-index-map-{}-{n}", std::process::id()));
        let mut file = File::create(&path).unwrap();
        file.write_all(bytes).unwrap();
        drop(file);
        let file = File::open(&path).unwrap();
        (path, file)
    }

    #[test]
    fn maps_exactly_the_named_length_and_outlives_the_descriptor() {
        let content: Vec<u8> = (0..70_000u32).map(|i| (i % 251) as u8).collect();
        let (path, file) = temporary_file(&content);
        let map = Mapping::map_file(&file, 65_536).unwrap();
        drop(file);
        std::fs::remove_file(&path).unwrap();
        assert!(map.is_mapped());
        assert_eq!(map.len(), 65_536);
        assert_eq!(map.bytes(), &content[..65_536]);
    }

    #[test]
    fn refuses_a_length_past_the_end_of_the_file() {
        let (path, file) = temporary_file(&[1, 2, 3]);
        assert!(Mapping::map_file(&file, 4).is_err());
        let empty = Mapping::map_file(&file, 0).unwrap();
        assert!(empty.is_empty() && !empty.is_mapped());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn owned_region_and_thread_safety() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Mapping>();
        let map = Mapping::from_vec(vec![7; 10]);
        assert_eq!((map.len(), map.bytes()[9], map.is_mapped()), (10, 7, false));
    }
}
