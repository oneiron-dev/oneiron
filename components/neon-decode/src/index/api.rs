// SPDX-License-Identifier: Apache-2.0
//! What the exact-memory engine asks of an index, and the errors an index names.

/// Why an index file, a set of files or a lookup is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IndexError {
    /// A file or a set of files breaks the layout page or a cross-file rule. Wire code `invalid_input`.
    Invalid(String),
    /// A packed segment (flag bit 5) whose `text_codec` this build does not read. Wire code `unsupported_codec`.
    UnsupportedCodec(u32),
    /// The cue is shorter than the stride of an attached segment: exactness cannot be promised (ONIX_E_MINLEN).
    MinLen { cue_len: u32, stride: u32 },
    /// The cue is empty or holds the byte 0xFF.
    BadCue,
    /// A text page did not open at read time (its packed bytes or its hash do not hold).
    Corrupt(String),
}

impl std::fmt::Display for IndexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(why) => write!(f, "invalid index file: {why}"),
            Self::UnsupportedCodec(codec) => write!(f, "unsupported text codec {codec}"),
            Self::MinLen { cue_len, stride } => write!(f, "cue of {cue_len} bytes is below the stride {stride}"),
            Self::BadCue => f.write_str("cue is empty or holds 0xFF"),
            Self::Corrupt(why) => write!(f, "corrupt text page: {why}"),
        }
    }
}

impl From<IndexError> for String {
    fn from(error: IndexError) -> Self { error.to_string() }
}

/// One occurrence of an anchor in a turn. The address that holds across generations is
/// `(scope, turn_id, off)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnchorHit {
    pub scope: u64,
    pub turn_id: u64,
    /// Byte offset of the occurrence's first byte in its turn.
    pub off: u32,
    /// Length of the turn in bytes, without its 0xFF sentinel.
    pub turn_len: u32,
    /// Offset of the occurrence's first byte in the scope's stream (`base + rel`); holds for one generation.
    pub global_off: u64,
    /// The attached file that holds the turn: an index the implementation gave out, opaque to the caller.
    pub source: u32,
    /// Offset of the turn's first byte relative to that file's base.
    pub turn_rel_start: u32,
}

impl AnchorHit {
    /// The rule's order "learned last first": turn id descending, then scope descending, then the offset in
    /// the turn descending. `a.newest_first_key() < b.newest_first_key()` means `a` comes before `b`.
    pub fn newest_first_key(&self) -> (std::cmp::Reverse<u64>, std::cmp::Reverse<u64>, std::cmp::Reverse<u32>) {
        (std::cmp::Reverse(self.turn_id), std::cmp::Reverse(self.scope), std::cmp::Reverse(self.off))
    }
}

/// The work of one lookup (or of one `turn_bytes` call). Build it with `..LookupStats::default()`: fields
/// are added over time. `page_opens` = `range_opens_miss + range_opens_found + verify_opens_before_anchor +
/// verify_opens_past_depth + bytes_opens`; `plans_one_probe + plans_shifts + plans_none + plans_back_window` =
/// `segments_probed + tails_by_index`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LookupStats {
    /// Occurrences taken, the turn-ending ones included. Never above the lookup's `max_hits`.
    pub hits_examined: u32,
    /// Text pages opened (cache misses; for a packed segment each is one page unpacked). Each open is
    /// counted once more in exactly one of `range_opens_miss`, `range_opens_found`,
    /// `verify_opens_before_anchor`, `verify_opens_past_depth` and `bytes_opens`.
    pub page_opens: u32,
    /// Text pages found in the opened-page cache.
    pub page_hits: u32,
    /// Prefix searches over a segment.
    pub probes: u32,
    /// Segments searched (tails answered by their derived index are counted in `tails_by_index` instead).
    pub segments_probed: u32,
    /// Bytes of tail streams scanned.
    pub tail_bytes_scanned: u64,
    /// Opens of prefix searches (section 13.1) in segments that gave this lookup no occurrence: the price
    /// of a miss.
    pub range_opens_miss: u32,
    /// Opens of prefix searches in segments that gave this lookup at least one occurrence.
    pub range_opens_found: u32,
    /// Opens to check a candidate of a shift `d > 0` against the text: the cue bytes before its anchor.
    pub verify_opens_before_anchor: u32,
    /// Opens to check a candidate of shift 0 whose cue is longer than the key depth: the bytes past it.
    pub verify_opens_past_depth: u32,
    /// Opens of `turn_bytes`.
    pub bytes_opens: u32,
    /// Segments planned with one probe of a guaranteed anchor (section 13.3).
    pub plans_one_probe: u32,
    /// Segments planned with the K shifts {0, .., K-1}, or with every unit start of a WORD_CJK cue (section 13.2).
    pub plans_shifts: u32,
    /// Segments given no probe: their index alone proves that they hold no occurrence.
    pub plans_none: u32,
    /// Segments planned with the back window: the shifts {-1, 0, .., K-2}, where shift -1 takes the anchors on
    /// the byte before the cue (keys of one byte and then the cue).
    pub plans_back_window: u32,
    /// Segments (and tails answered by their derived index) whose probe ranges were all empty and that opened
    /// no page (`plans_none` included). Never above `segments_probed + tails_by_index`.
    pub segments_empty_without_pages: u32,
    /// Key compares against the text inside prefix searches.
    pub key_compares: u32,
    /// Candidates checked against the text (the ones a key alone proves are not counted).
    pub candidates_checked: u32,
    /// Pages of plain packed text (codec 0 or a RAW page) read in place from the mapping, not opened.
    pub pages_read_in_place: u32,
    /// Tails answered through their derived index instead of a scan. Their plans count in `plans_*` and their
    /// searches in `probes`; their text is read in place from the tail's mapped stream (no page open).
    pub tails_by_index: u32,
}

/// Exact text of the granted scopes, newest first. The real index implements it; so does a test's in-memory
/// model, and both must give the same answers.
pub trait ExactText {
    /// The `max_hits` occurrences of `anchor` learned last in `scopes`, in the order of
    /// [`AnchorHit::newest_first_key`], INCLUDING occurrences that end their turn (the caller drops those
    /// after the cut). An occurrence lies inside one turn. `out` is cleared first. A scope that is not attached
    /// gives no hit. `anchor` is not empty, holds no 0xFF and is at least `max_stride(scopes)` bytes long,
    /// otherwise `BadCue` or `MinLen`.
    fn anchor_hits(&mut self, scopes: &[u64], anchor: &[u8], max_hits: usize, out: &mut Vec<AnchorHit>)
        -> Result<LookupStats, IndexError>;

    /// The bytes `turn[from .. min(from + len, turn_len)]` of the hit's own turn, into `out` (cleared first).
    /// Never a byte outside the turn; `from >= turn_len` gives nothing.
    fn turn_bytes(&mut self, hit: &AnchorHit, from: u32, len: u32, out: &mut Vec<u8>)
        -> Result<LookupStats, IndexError>;

    /// The largest `stride` among the attached segments of `scopes`; 1 when they hold none (a tail has no stride).
    fn max_stride(&self, scopes: &[u64]) -> u32;
}
