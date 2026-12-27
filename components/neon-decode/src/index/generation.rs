// SPDX-License-Identifier: Apache-2.0
//! The files of one attach, held together: the cross-file rules of wire v3.4 (section 1 pairing, section 3
//! points 1 and 2 for the tail) and v3.3 (a 0-byte file, an empty attach).

use super::{
    dense_text::DenseText,
    format::{SegmentHeader, TailHeader, PAGE_SIZE},
    map::Mapping,
    page_cache::PageCache,
    segment::Segment,
    tail::Tail,
    IndexError,
};
use std::{collections::BTreeMap, sync::Arc};

/// The kind of an index file, with the numbers of the canonical `index_digest` (wire v3.2 point 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileKind {
    Segment = 1,
    Text = 2,
    Tail = 3,
}

impl FileKind {
    pub fn from_wire(word: &str) -> Option<Self> {
        match word {
            "segment" => Some(Self::Segment),
            "text" => Some(Self::Text),
            "tail" => Some(Self::Tail),
            _ => None,
        }
    }

    pub fn wire_word(self) -> &'static str {
        match self {
            Self::Segment => "segment",
            Self::Text => "text",
            Self::Tail => "tail",
        }
    }

    pub fn number(self) -> u8 {
        self as u8
    }
}

/// One validated index file.
#[derive(Clone, Debug)]
pub enum OpenedFile {
    Segment(Arc<Segment>),
    Text(Arc<DenseText>),
    Tail(Arc<Tail>),
}

impl OpenedFile {
    /// Validates the file of `map` as a file of `kind` (what `index.stage` does with each descriptor).
    /// A tail gets its derived index when its stream holds at least `TAIL_INDEX_MIN_STREAM_BYTES`.
    pub fn open(kind: FileKind, map: Arc<Mapping>) -> Result<Self, IndexError> {
        Self::open_with(kind, map, Some(super::tail::TAIL_INDEX_MIN_STREAM_BYTES))
    }

    /// As `open`; a tail gets its derived index when its stream holds at least `tail_index_from` bytes
    /// (`None`: never). A worker setting binds here.
    pub fn open_with(kind: FileKind, map: Arc<Mapping>, tail_index_from: Option<u64>) -> Result<Self, IndexError> {
        if map.is_empty() {
            return Err(IndexError::Invalid(format!("a {} file of 0 bytes", kind.wire_word())));
        }
        Ok(match kind {
            FileKind::Segment => Self::Segment(Arc::new(Segment::open(map)?)),
            FileKind::Text => Self::Text(Arc::new(DenseText::open(map)?)),
            FileKind::Tail => Self::Tail(Arc::new(Tail::open_with(map, tail_index_from)?)),
        })
    }

    pub fn kind(&self) -> FileKind {
        match self {
            Self::Segment(_) => FileKind::Segment,
            Self::Text(_) => FileKind::Text,
            Self::Tail(_) => FileKind::Tail,
        }
    }

    pub fn file_bytes(&self) -> u64 {
        match self {
            Self::Segment(s) => s.file_bytes(),
            Self::Text(t) => t.file_bytes(),
            Self::Tail(t) => t.file_bytes(),
        }
    }

    pub fn segment_header(&self) -> Option<&SegmentHeader> {
        match self {
            Self::Segment(s) => Some(s.header()),
            _ => None,
        }
    }

    pub fn tail_header(&self) -> Option<&TailHeader> {
        match self {
            Self::Tail(t) => Some(t.header()),
            _ => None,
        }
    }
}

/// One file of an attach with the `(scope, base)` its wire entry named.
#[derive(Clone, Debug)]
pub struct GenerationEntry {
    pub scope: u64,
    pub base: u64,
    pub file: OpenedFile,
}

/// A segment of a generation with its dense text (form B) and its position in `entries`.
#[derive(Clone, Debug)]
pub(crate) struct SegmentPart {
    pub entry: usize,
    pub segment: Arc<Segment>,
    pub text: Option<Arc<DenseText>>,
}

#[derive(Clone, Debug)]
pub(crate) struct TailPart {
    pub entry: usize,
    pub tail: Arc<Tail>,
}

/// The attached files of one scope: its segments by `max_turn_id` descending, and its tail.
#[derive(Clone, Debug, Default)]
pub(crate) struct ScopeFiles {
    pub segments: Vec<SegmentPart>,
    pub tail: Option<TailPart>,
    pub max_stride: u32,
}

/// The files of one attach, validated against each other.
pub struct Generation {
    entries: Vec<GenerationEntry>,
    scopes: BTreeMap<u64, ScopeFiles>,
    cache: Arc<PageCache>,
    mapped_bytes: u64,
}

impl std::fmt::Debug for Generation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Generation").field("entries", &self.entries.len())
            .field("mapped_bytes", &self.mapped_bytes).finish()
    }
}

fn invalid(why: impl Into<String>) -> IndexError {
    IndexError::Invalid(why.into())
}

fn name(entry: &GenerationEntry, i: usize) -> String {
    format!("entry {i} ({} scope {:016x} base {:016x})", entry.file.kind().wire_word(), entry.scope, entry.base)
}

impl Generation {
    /// An attach with no files (answer 23): valid, and every lookup gives no hit.
    pub fn empty(cache: Arc<PageCache>) -> Self {
        Self { entries: Vec::new(), scopes: BTreeMap::new(), cache, mapped_bytes: 0 }
    }

    /// Holds the files of one attach after the cross-file rules: the header's scope and base are the entry's;
    /// no `(scope, base, kind)` twice; the pairing rule of wire v3.4 (a bit-5 segment has no text entry, one
    /// without bit 5 and `n_pages > 0` has its text of exactly `n_pages * 16384` bytes, one with `n_pages == 0`
    /// has none, and a text entry without such a segment is refused); no 0-byte file; the segments of a scope
    /// do not overlap (they need not tile); at most one tail a scope, page aligned, after every segment of its
    /// scope (`seg.base + seg.span <= tail.base`) and newer than every one that holds turns.
    pub fn build(entries: Vec<GenerationEntry>, cache: Arc<PageCache>) -> Result<Self, IndexError> {
        let mut keys: BTreeMap<(u64, u64, FileKind), usize> = BTreeMap::new();
        for (i, entry) in entries.iter().enumerate() {
            if entry.file.file_bytes() == 0 {
                return Err(invalid(format!("{}: a file of 0 bytes", name(entry, i))));
            }
            let named = match &entry.file {
                OpenedFile::Segment(s) => Some((s.header().scope, s.header().base)),
                OpenedFile::Tail(t) => Some((t.header().scope, t.header().base)),
                OpenedFile::Text(_) => None,
            };
            if let Some((scope, base)) = named {
                if (scope, base) != (entry.scope, entry.base) {
                    return Err(invalid(format!("{}: its header names scope {scope:016x} base {base:016x}",
                        name(entry, i))));
                }
            }
            if keys.insert((entry.scope, entry.base, entry.file.kind()), i).is_some() {
                return Err(invalid(format!("{}: (scope, base, kind) named twice", name(entry, i))));
            }
        }
        let mut scopes: BTreeMap<u64, ScopeFiles> = BTreeMap::new();
        for (i, entry) in entries.iter().enumerate() {
            match &entry.file {
                OpenedFile::Segment(segment) => {
                    let h = segment.header();
                    let text_entry = keys.get(&(entry.scope, entry.base, FileKind::Text)).copied();
                    let text = match (segment.is_packed(), h.n_pages, text_entry) {
                        (true, _, Some(t)) => {
                            return Err(invalid(format!("{}: a packed segment has no text entry", name(&entries[t], t))))
                        }
                        (false, 0, Some(t)) => {
                            return Err(invalid(format!("{}: a segment with n_pages 0 has no text entry",
                                name(&entries[t], t))))
                        }
                        (false, n, None) if n > 0 => {
                            return Err(invalid(format!("{}: a segment without bit 5 and with {n} pages requires \
                                its text entry", name(entry, i))))
                        }
                        (false, n, Some(t)) => {
                            let OpenedFile::Text(text) = &entries[t].file else { unreachable!("kind Text") };
                            if text.file_bytes() != u64::from(n) * PAGE_SIZE as u64 {
                                return Err(invalid(format!("{}: {} bytes, its segment has {n} pages of 16384",
                                    name(&entries[t], t), text.file_bytes())));
                            }
                            Some(text.clone())
                        }
                        _ => None,
                    };
                    let files = scopes.entry(entry.scope).or_default();
                    files.max_stride = files.max_stride.max(h.stride);
                    files.segments.push(SegmentPart { entry: i, segment: segment.clone(), text });
                }
                OpenedFile::Text(_) => {
                    if !keys.contains_key(&(entry.scope, entry.base, FileKind::Segment)) {
                        return Err(invalid(format!("{}: a text entry without its segment", name(entry, i))));
                    }
                }
                OpenedFile::Tail(tail) => {
                    let files = scopes.entry(entry.scope).or_default();
                    if let Some(other) = &files.tail {
                        return Err(invalid(format!("{}: a second tail of its scope (first: entry {})",
                            name(entry, i), other.entry)));
                    }
                    files.tail = Some(TailPart { entry: i, tail: tail.clone() });
                }
            }
        }
        for (&scope, files) in scopes.iter_mut() {
            files.segments.sort_by_key(|p| p.segment.header().base);
            for pair in files.segments.windows(2) {
                let (a, b) = (pair[0].segment.header(), pair[1].segment.header());
                if a.base + u64::from(a.span) > b.base {
                    return Err(invalid(format!("scope {scope:016x}: segment at base {:016x} (span {}) overlaps the \
                        segment at base {:016x}", a.base, a.span, b.base)));
                }
            }
            if let Some(tail) = &files.tail {
                let t = tail.tail.header();
                for part in &files.segments {
                    let s = part.segment.header();
                    if s.base + u64::from(s.span) > t.base {
                        return Err(invalid(format!("scope {scope:016x}: segment at base {:016x} (span {}) reaches \
                            past the tail's base {:016x}", s.base, s.span, t.base)));
                    }
                    if s.n_turns > 0 && t.min_turn_id <= s.max_turn_id {
                        return Err(invalid(format!("scope {scope:016x}: the tail's min_turn_id {} is not above the \
                            max_turn_id {} of the segment at base {:016x}", t.min_turn_id, s.max_turn_id, s.base)));
                    }
                }
            }
            files.segments.sort_by_key(|p| std::cmp::Reverse(p.segment.header().max_turn_id));
            files.max_stride = files.max_stride.max(1);
        }
        let mapped_bytes = entries.iter().map(|e| e.file.file_bytes()).sum();
        Ok(Self { entries, scopes, cache, mapped_bytes })
    }

    /// The entries as given to `build`. `AnchorHit::source` is a position in this list.
    pub fn entries(&self) -> &[GenerationEntry] {
        &self.entries
    }

    /// The scopes with at least one attached file, ascending.
    pub fn scopes(&self) -> Vec<u64> {
        self.scopes.keys().copied().collect()
    }

    /// The largest `stride` among the attached segments of `scopes`; 1 when they hold none.
    pub fn max_stride(&self, scopes: &[u64]) -> u32 {
        scopes.iter().filter_map(|s| self.scopes.get(s)).map(|f| f.max_stride).max().unwrap_or(1)
    }

    /// Bytes of every attached file.
    pub fn mapped_bytes(&self) -> u64 {
        self.mapped_bytes
    }

    /// Bytes of the derived tail indexes of this generation's tails, held in memory beside the mappings.
    pub fn derived_bytes(&self) -> u64 {
        self.entries.iter().map(|e| match &e.file {
            OpenedFile::Tail(t) => t.derived_bytes(),
            _ => 0,
        }).sum()
    }

    pub fn cache(&self) -> &Arc<PageCache> {
        &self.cache
    }

    pub(crate) fn scope_files(&self, scope: u64) -> Option<&ScopeFiles> {
        self.scopes.get(&scope)
    }

    /// The segment part or tail part of entry `source`.
    pub(crate) fn source(&self, source: u32) -> Option<SourceRef<'_>> {
        let entry = self.entries.get(source as usize)?;
        match &entry.file {
            // A packed part contains its own text. Only a dense segment needs its paired file.
            OpenedFile::Segment(s) if s.is_packed() => Some(SourceRef::Segment(s, None)),
            OpenedFile::Segment(s) => {
                let part = self.scopes.get(&entry.scope)?.segments.iter().find(|p| p.entry == source as usize)?;
                Some(SourceRef::Segment(s, part.text.as_deref()))
            }
            OpenedFile::Tail(t) => Some(SourceRef::Tail(t)),
            OpenedFile::Text(_) => None,
        }
    }
}

pub(crate) enum SourceRef<'a> {
    Segment(&'a Segment, Option<&'a DenseText>),
    Tail(&'a Tail),
}
