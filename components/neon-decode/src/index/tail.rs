// SPDX-License-Identifier: Apache-2.0
//! ONIXTAIL version 1: the newest turns of one scope, plain (layout of answer 26, section 4), with the exact
//! reader checks of wire v3.4 section 3 point 3.

use super::{
    dense_text::DenseText,
    format::{TailHeader, PAGE_SIZE, SENTINEL, TAIL_HEADER_BYTES},
    map::Mapping,
    segment::{le32, le64, Segment},
    writer::{SegmentOptions, SegmentWriter},
    IndexError,
};
use std::sync::Arc;

/// A tail whose record stream is shorter than this is not given a derived index: scanning it costs less than
/// the index saves (measured crossover on the benchmark vault, see the README).
pub const TAIL_INDEX_MIN_STREAM_BYTES: u64 = 65_536;

/// The largest stream a derived index covers: the span of one segment.
const TAIL_INDEX_MAX_STREAM_BYTES: u64 = 64 << 20;

/// Whether a lookup answers a tail through its derived index (built at attach) or by scanning its stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TailIndexMode {
    #[default]
    Attach,
    Off,
}

/// A worker's own index over a tail's record stream: the sections of a segment (HYBRID, K 3, D 32, block 64,
/// FENCE|BLKMAX|TAG8), built in memory from the tail's turns by the writer's code, over the stream itself as
/// dense text. Nothing is written; its bytes are zeroed when it is dropped.
pub(crate) struct TailIndex {
    pub segment: Arc<Segment>,
    pub text: Arc<DenseText>,
}

pub struct Tail {
    map: Arc<Mapping>,
    header: TailHeader,
    stream_at: usize,
    index: Option<TailIndex>,
}

impl std::fmt::Debug for Tail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tail").field("header", &self.header).finish()
    }
}

fn invalid(why: impl Into<String>) -> IndexError {
    IndexError::Invalid(why.into())
}

impl Tail {
    /// Header; the exact length `A64(64 + 16 * n_turns) + stream_bytes` (no trailing padding); 0x00 between the
    /// table and the stream; the dense turn table in u64 arithmetic with strictly increasing ids equal to the
    /// header's at both ends (empty turns taken); 0xFF at every `rel_start + len` and nowhere inside a turn.
    /// With a derived index when the stream holds at least `TAIL_INDEX_MIN_STREAM_BYTES`.
    pub fn open(map: Arc<Mapping>) -> Result<Self, IndexError> {
        Self::open_with(map, Some(TAIL_INDEX_MIN_STREAM_BYTES))
    }

    /// `index_from`: build the derived index when the stream holds at least this many bytes (`None`: never).
    /// The index is built here, once per tail file, because a `Tail` is what generations share: a tail kept
    /// by a newer generation keeps its index, and `open` already reads every byte of the stream.
    pub fn open_with(map: Arc<Mapping>, index_from: Option<u64>) -> Result<Self, IndexError> {
        let mut tail = Self::validate(map)?;
        let stream = u64::from(tail.header.stream_bytes);
        if index_from.is_some_and(|from| stream >= from) && stream <= TAIL_INDEX_MAX_STREAM_BYTES {
            tail.index = tail.build_index();
        }
        Ok(tail)
    }

    fn validate(map: Arc<Mapping>) -> Result<Self, IndexError> {
        let bytes = map.bytes();
        let header = TailHeader::parse(bytes).map_err(IndexError::Invalid)?;
        if header.file_bytes() != bytes.len() as u64 {
            return Err(invalid(format!("tail of {} bytes, its header gives {}", bytes.len(), header.file_bytes())));
        }
        let table_end = TAIL_HEADER_BYTES + 16 * header.n_turns as usize;
        let stream_at = header.stream_offset() as usize;
        if bytes[table_end..stream_at].iter().any(|&b| b != 0) {
            return Err(invalid(format!("tail padding at {table_end}..{stream_at} is not 0x00")));
        }
        let stream = &bytes[stream_at..];
        let (mut expected_start, mut last_id) = (0u64, None::<u64>);
        for j in 0..header.n_turns as usize {
            let at = TAIL_HEADER_BYTES + 16 * j;
            let (start, len, id) = (u64::from(le32(bytes, at)), u64::from(le32(bytes, at + 4)), le64(bytes, at + 8));
            if start != expected_start {
                return Err(invalid(format!("tail turn {j} starts at {start}, the dense table gives {expected_start}")));
            }
            if last_id.is_some_and(|last| id <= last) {
                return Err(invalid(format!("tail turn {j} has turn_id {id}, not above the previous one")));
            }
            let end = start + len;
            if end >= u64::from(header.stream_bytes) {
                return Err(invalid(format!("tail turn {j} at {start}+{len} leaves no room for its sentinel")));
            }
            if stream[start as usize..end as usize].contains(&SENTINEL) {
                return Err(invalid(format!("tail turn {j} holds the byte 0xFF")));
            }
            if stream[end as usize] != SENTINEL {
                return Err(invalid(format!("tail turn {j} is not followed by 0xFF")));
            }
            expected_start = end + 1;
            last_id = Some(id);
        }
        if expected_start != u64::from(header.stream_bytes) {
            return Err(invalid(format!("tail records end at {expected_start}, stream_bytes is {}", header.stream_bytes)));
        }
        let first = le64(bytes, TAIL_HEADER_BYTES + 8);
        if first != header.min_turn_id || last_id != Some(header.max_turn_id) {
            return Err(invalid(format!("tail min/max_turn_id {}/{} are not its table's {first}/{last_id:?}",
                header.min_turn_id, header.max_turn_id)));
        }
        Ok(Self { map, header, stream_at, index: None })
    }

    /// The writer lays the turns as the tail holds them (each record right after the previous one's 0xFF), so
    /// the index's relative offsets are offsets in the stream; any other outcome leaves the tail without one.
    fn build_index(&self) -> Option<TailIndex> {
        let h = &self.header;
        let span = u64::from(h.stream_bytes.max(1)).div_ceil(PAGE_SIZE as u64) * PAGE_SIZE as u64;
        let mut writer = SegmentWriter::new(h.scope, h.base, span as u32, SegmentOptions::default()).ok()?;
        let stream = self.stream();
        for j in 0..h.n_turns {
            let (start, len) = (self.turn_start(j), self.turn_len(j));
            let rel = writer.push_turn(self.turn_id(j), &stream[start as usize..(start + len) as usize]).ok()?;
            if rel != start {
                return None;
            }
        }
        let built = writer.build().ok()?;
        let image = built.dense_segment().to_vec();
        drop(built);
        let segment = Segment::open(Arc::new(Mapping::from_vec_wiped_on_drop(image))).ok()?;
        // The text is the segment's `n_pages` pages; the writer leaves out a last page that would hold only the
        // final 0xFF, which reads as a sentinel page all the same.
        let len = (h.stream_bytes as usize).min(segment.header().n_pages as usize * PAGE_SIZE);
        if h.stream_bytes as usize - len > 1 {
            return None;
        }
        let text = DenseText::over_stream(self.map.clone(), self.stream_at, len);
        Some(TailIndex { segment: Arc::new(segment), text: Arc::new(text) })
    }

    pub(crate) fn index(&self) -> Option<&TailIndex> {
        self.index.as_ref()
    }

    /// Bytes of the derived index held in memory (0 without one): its segment image and a copied last page.
    pub fn derived_bytes(&self) -> u64 {
        self.index.as_ref().map_or(0, |i| i.segment.file_bytes() + i.text.owned_bytes())
    }

    pub fn header(&self) -> &TailHeader {
        &self.header
    }

    pub fn file_bytes(&self) -> u64 {
        self.map.len() as u64
    }

    pub fn mapping(&self) -> &Arc<Mapping> {
        &self.map
    }

    /// The record stream: every turn's bytes, each followed by 0xFF.
    pub fn stream(&self) -> &[u8] {
        &self.map.bytes()[self.stream_at..]
    }

    pub(crate) fn turn_start(&self, j: u32) -> u32 {
        le32(self.map.bytes(), TAIL_HEADER_BYTES + 16 * j as usize)
    }

    pub(crate) fn turn_len(&self, j: u32) -> u32 {
        le32(self.map.bytes(), TAIL_HEADER_BYTES + 16 * j as usize + 4)
    }

    pub(crate) fn turn_id(&self, j: u32) -> u64 {
        le64(self.map.bytes(), TAIL_HEADER_BYTES + 16 * j as usize + 8)
    }

    /// The last turn whose `rel_start <= rel`.
    pub(crate) fn turn_at_or_before(&self, rel: u32) -> Option<u32> {
        let (mut lo, mut hi) = (0u32, self.header.n_turns);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.turn_start(mid) <= rel { lo = mid + 1 } else { hi = mid }
        }
        lo.checked_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{format::RULE_HYBRID, writer::write_tail};

    fn tail_of(turns: &[(u64, Vec<u8>)], index_from: Option<u64>) -> Tail {
        let refs: Vec<(u64, &[u8])> = turns.iter().map(|(id, b)| (*id, &b[..])).collect();
        Tail::open_with(Arc::new(Mapping::from_vec(write_tail(3, 2 * PAGE_SIZE as u64, &refs).unwrap())), index_from)
            .unwrap()
    }

    /// The derived index of tails of one turn to many pages (empty turns, 1-byte turns, 0x00, every byte value
    /// but 0xFF, streams ending inside a page and on a page boundary) passes the segment's deep check against the
    /// stream read as its dense text: every page, turn, anchor, key, block maximum, fence and tag.
    #[test]
    fn the_derived_index_passes_the_deep_check_against_its_stream() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut cases: Vec<Vec<(u64, Vec<u8>)>> = vec![
            vec![(1, Vec::new())],
            vec![(1, b"x".to_vec())],
            vec![(5, vec![b'a'; PAGE_SIZE - 1])],
            vec![(5, vec![b'a'; PAGE_SIZE - 2]), (6, Vec::new())],
            vec![(5, vec![0x00; 3 * PAGE_SIZE + 17])],
            vec![(5, vec![b'q'; PAGE_SIZE])],
            vec![(5, vec![b'q'; PAGE_SIZE - 5]), (9, b"abcd".to_vec())],
        ];
        for n in [2usize, 7, 60, 400] {
            for max_len in [2usize, 40, 900, 5000] {
                let mut id = 0u64;
                cases.push((0..n).map(|_| {
                    id += 1 + next(3) as u64;
                    let len = if next(5) == 0 { next(2) } else { next(max_len) };
                    (id, (0..len).map(|_| next(255) as u8).collect())
                }).collect());
            }
        }
        for turns in &cases {
            let tail = tail_of(turns, Some(0));
            let ix = tail.index().expect("a derived index from size 0");
            let h = ix.segment.header();
            assert_eq!((h.anchor_rule, h.stride, h.key_depth, h.block, h.n_turns, h.base, h.scope),
                (RULE_HYBRID, 3, 32, 64, turns.len() as u32, 2 * PAGE_SIZE as u64, 3));
            ix.segment.verify_deep((h.n_pages > 0).then_some(&*ix.text)).unwrap();
            let stream = tail.header().stream_bytes as usize;
            assert!(ix.text.file_bytes() == u64::from(h.n_pages) * PAGE_SIZE as u64 && stream - (stream.min(
                h.n_pages as usize * PAGE_SIZE)) <= 1);
            let partial = stream.min(h.n_pages as usize * PAGE_SIZE) % PAGE_SIZE != 0;
            assert_eq!(tail.derived_bytes(), ix.segment.file_bytes() + if partial { PAGE_SIZE as u64 } else { 0 });
            assert!(tail_of(turns, None).index().is_none());
            let stream = u64::from(tail.header().stream_bytes);
            assert_eq!(Tail::open(tail.mapping().clone()).unwrap().index().is_some(), stream >= TAIL_INDEX_MIN_STREAM_BYTES);
        }
    }
}
