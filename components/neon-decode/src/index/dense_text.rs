// SPDX-License-Identifier: Apache-2.0
//! The dense opened text of form B (wire v3.3, layout page of answer 26 section 3 B): exactly
//! `n_pages * 16384` bytes beside a segment without bit 5, relative page `k` at byte `k * 16384`, a hole as
//! 16384 bytes of 0xFF. A page at or past the file's end inside the span reads as 0xFF. Read straight from
//! the mapping; no page is copied or cached.

use super::{format::PAGE_SIZE, map::Mapping, IndexError};
use std::sync::Arc;

/// 16384 bytes of 0xFF: a hole, or a page past the stored ones.
pub(crate) static SENTINEL_PAGE: [u8; PAGE_SIZE] = [0xFF; PAGE_SIZE];

pub struct DenseText {
    map: Arc<Mapping>,
    /// The text is `map.bytes()[start..start + len]`; its pages are read in place, but a last page shorter than
    /// 16384 bytes, which is held here padded with 0xFF (and zeroed on drop).
    start: usize,
    len: usize,
    last: Option<Box<[u8; PAGE_SIZE]>>,
}

impl Drop for DenseText {
    fn drop(&mut self) {
        if let Some(last) = self.last.as_mut() {
            super::page_cache::wipe(&mut last[..]);
        }
    }
}

impl std::fmt::Debug for DenseText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DenseText").field("file_bytes", &self.file_bytes()).finish()
    }
}

impl DenseText {
    /// A text file is at least one page and a whole number of pages. Its pairing with a segment of exactly
    /// `n_pages` pages is checked by `Generation::build`.
    pub fn open(map: Arc<Mapping>) -> Result<Self, IndexError> {
        let len = map.len();
        if len == 0 {
            return Err(IndexError::Invalid("a text file of 0 bytes".into()));
        }
        if len % PAGE_SIZE != 0 || len / PAGE_SIZE > u32::MAX as usize {
            return Err(IndexError::Invalid(format!("a text file of {len} bytes is not a whole number of pages")));
        }
        Ok(Self { map, start: 0, len, last: None })
    }

    /// The text of a tail's record stream, `map.bytes()[start..start + len]`, read in place as pages from its
    /// first byte (a derived tail index searches it). Its last partial page is copied, padded with 0xFF.
    pub(crate) fn over_stream(map: Arc<Mapping>, start: usize, len: usize) -> Self {
        let tail = len % PAGE_SIZE;
        let last = (tail > 0).then(|| {
            let mut page = Box::new([0xFFu8; PAGE_SIZE]);
            let from = start + len - tail;
            page[..tail].copy_from_slice(&map.bytes()[from..from + tail]);
            page
        });
        Self { map, start, len, last }
    }

    /// Bytes of the text as its pages present it: a whole number of pages (a stream's last page padded).
    pub fn file_bytes(&self) -> u64 {
        u64::from(self.n_pages()) * PAGE_SIZE as u64
    }

    /// Bytes this value holds besides the mapping: a copied last page.
    pub(crate) fn owned_bytes(&self) -> u64 {
        if self.last.is_some() { PAGE_SIZE as u64 } else { 0 }
    }

    pub fn n_pages(&self) -> u32 {
        self.len.div_ceil(PAGE_SIZE) as u32
    }

    pub fn mapping(&self) -> &Arc<Mapping> {
        &self.map
    }

    /// Relative page `k`: its 16384 bytes, or 0xFF bytes when it lies at or past the end of the file.
    pub fn page(&self, k: u32) -> &[u8] {
        let at = k as usize * PAGE_SIZE;
        if at + PAGE_SIZE <= self.len {
            return &self.map.bytes()[self.start + at..self.start + at + PAGE_SIZE];
        }
        match &self.last {
            Some(last) if at < self.len => &last[..],
            _ => &SENTINEL_PAGE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_past_the_end_read_as_sentinels() {
        let mut bytes = vec![b'a'; PAGE_SIZE];
        bytes.extend(vec![b'b'; PAGE_SIZE]);
        let text = DenseText::open(Arc::new(Mapping::from_vec(bytes))).unwrap();
        assert_eq!((text.n_pages(), text.page(1)[0], text.page(2)[0]), (2, b'b', 0xFF));
        assert_eq!(text.page(u32::MAX).len(), PAGE_SIZE);
        assert!(DenseText::open(Arc::new(Mapping::from_vec(Vec::new()))).is_err());
        assert!(DenseText::open(Arc::new(Mapping::from_vec(vec![0; PAGE_SIZE + 1]))).is_err());
    }
}
