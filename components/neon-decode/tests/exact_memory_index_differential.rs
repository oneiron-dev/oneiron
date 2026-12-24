// SPDX-License-Identifier: Apache-2.0
//! The engine over the real index, differentially. Random vaults are written with `SegmentWriter` and
//! `write_tail`, opened with `OpenedFile::open` and `Generation::build` and read through `Reader`; the same
//! turns are held in the in-memory model `MemoryText`. For every random cursor and params,
//! `exact_memory::lookup` gives the same `Lookup` on both: the examined hits as (scope, turn_id, off,
//! turn_len), the continuing ones with their matched length L, L_max, the tied hits in order and every
//! continuation tail. A whole `Engine::mix` step with the byte codec gives the same logits bit for bit and the
//! same `Step` counts on both. N2 is checked against the real `max_stride`; a granted scope with nothing
//! attached gives no hit.
//!
//! Vaults: 2 or 3 scopes; per scope up to 3 segments that need not tile (gaps of whole pages between them,
//! holes inside them) and a tail; forms A with LZ4, A plain (and A zstd with `index-zstd`) and B dense; HYBRID
//! strides 1, 3 and 12 (and STRIDE_K now and then); several flag sets, key depths and block sizes; page caches
//! of 1, 3 and 4096 pages. Turns: ASCII, Japanese, mixed with emoji, repetitive, with 0x00 bytes, ill-formed
//! UTF-8, random bytes, empty, one byte, and turns that end exactly at a page end. Turn ids come from one
//! rising counter across scopes, or (every third vault) the same ids in every scope with some turns copied
//! byte for byte from one scope to another.
#[path = "support/memory_text.rs"]
mod memory_text;

use memory_text::{MemoryText, MemoryTurn};
#[cfg(all(feature = "index-zstd", target_os = "linux"))]
use neon_decode::index::format::CODEC_ZSTD;
use neon_decode::{
    exact_memory::{lookup, window, Engine, Lookup, ModeError, Outcome, Params, Step, TextEncoder, Vocab, INVALID_INPUT},
    index::{
        format::{
            CODEC_LZ4, CODEC_PLAIN, PAGE_SIZE, RULE_HYBRID, RULE_STRIDE_K, SEG_BLKMAX, SEG_FENCE, SEG_HEAD4,
            SEG_HEAD8, SEG_TAG8,
        },
        writer::{write_tail, SegmentOptions, SegmentWriter},
        AnchorHit, BackWindowRule, ExactText, FileKind, Generation, GenerationEntry, IndexError, LookupStats, Mapping,
        OpenedFile, PageCache, Reader, ReaderTuning, TailIndexMode, TAIL_INDEX_MIN_STREAM_BYTES,
    },
};
use serde_json::{json, Value};
use std::sync::Arc;

const PAGE: u64 = PAGE_SIZE as u64;

/// splitmix64: a fixed seed gives a fixed run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }

    /// Uniform in `lo..=hi`.
    fn range(&mut self, lo: u64, hi: u64) -> u64 { lo + self.below(hi - lo + 1) }

    fn index(&mut self, len: usize) -> usize { self.below(len as u64) as usize }

    fn chance(&mut self, num: u64, den: u64) -> bool { self.below(den) < num }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T { &items[self.index(items.len())] }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.index(i + 1);
            items.swap(i, j);
        }
    }

    fn unit(&mut self) -> f64 { (self.next() >> 11) as f64 / (1u64 << 53) as f64 }
}

/// The encoder of the byte codec: token id = byte.
struct ByteEncoder;

impl TextEncoder for ByteEncoder {
    fn encode_text(&self, text: &str) -> Result<Vec<u32>, String> { Ok(text.bytes().map(u32::from).collect()) }
}

// ---------------------------------------------------------------------------------------------------------
// Turns

const WORDS: &[&str] = &[
    "the", "cat", "sat", "on", "a", "mat", "exact", "memory", "index", "turn", "scope", "page", "token", "of", "to",
    "and",
];
const JAPANESE: &[&str] = &[
    "東京", "の", "天気", "は", "晴れ", "です", "。", "今日", "メモリ", "トークン", "索引", "、", "日本語", "ひらがな",
    "カタカナ", "\u{3000}", "１２３",
];
const EMOJI_MIX: &[&str] = &[
    "hello", " ", "\u{1F600}", "\u{1F680}", "é", "ß", "한국어", "naïve", "Ω", "—", "東京", "\u{1F469}\u{200D}\u{1F4BB}",
    "!", "\t", "\n", "\u{1F1EF}\u{1F1F5}",
];
/// Units of the repetitive turns and of the common cues.
const REPEATED: &[&[u8]] = &[b"ab", b" ", b"-", b"a", b"abc", b"the ", b"\0", "東".as_bytes(), "\u{1F600}".as_bytes()];
/// Byte runs that are not well-formed UTF-8 (none holds 0xFF): lone continuations, overlong leads, cut
/// sequences, a surrogate, a code point above U+10FFFF.
const ILL_FORMED: &[&[u8]] = &[
    &[0x80], &[0xBF], &[0xC0, 0xAF], &[0xC1], &[0xE3], &[0xE3, 0x81], &[0xF0, 0x9F], &[0xF5], &[0xFE],
    &[0xED, 0xA0, 0x80], &[0xC2], &[0xF4, 0x90, 0x80, 0x80],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TurnKind {
    Ascii,
    Japanese,
    EmojiMix,
    Repetitive,
    Zeros,
    IllFormed,
    RandomBytes,
    Empty,
    OneByte,
}

const TURN_KINDS: [TurnKind; 9] = [
    TurnKind::Ascii, TurnKind::Japanese, TurnKind::EmojiMix, TurnKind::Repetitive, TurnKind::Zeros,
    TurnKind::IllFormed, TurnKind::RandomBytes, TurnKind::Empty, TurnKind::OneByte,
];

fn turn_text(rng: &mut Rng, kind: TurnKind) -> Vec<u8> {
    let target = match rng.below(40) {
        0 => rng.range(2000, 6000),
        1..=4 => rng.range(300, 1500),
        _ => rng.range(1, 300),
    } as usize;
    let mut t = Vec::new();
    match kind {
        TurnKind::Ascii => {
            while t.len() < target {
                if !t.is_empty() {
                    t.extend_from_slice(rng.pick(&[" ", " ", ", ", ". "]).as_bytes());
                }
                t.extend_from_slice(rng.pick(WORDS).as_bytes());
            }
        }
        TurnKind::Japanese => {
            while t.len() < target {
                t.extend_from_slice(rng.pick(JAPANESE).as_bytes());
            }
        }
        TurnKind::EmojiMix => {
            while t.len() < target {
                t.extend_from_slice(rng.pick(EMOJI_MIX).as_bytes());
            }
        }
        TurnKind::Repetitive => {
            let unit = *rng.pick(REPEATED);
            while t.len() < target {
                t.extend_from_slice(unit);
            }
            // One changed byte splits the run: hits of one cue then agree backwards over different lengths.
            if rng.chance(1, 2) {
                let at = rng.index(t.len());
                t[at] = b'x';
            }
        }
        TurnKind::Zeros => t.extend((0..target).map(|_| *rng.pick(&[0u8, 0, b'a', b'b', b' ']))),
        TurnKind::IllFormed => {
            while t.len() < target {
                if rng.chance(1, 2) {
                    t.extend_from_slice(rng.pick(ILL_FORMED));
                } else {
                    t.extend_from_slice(rng.pick(WORDS).as_bytes());
                }
            }
        }
        TurnKind::RandomBytes => t.extend((0..target).map(|_| rng.below(255) as u8)),
        TurnKind::Empty => {}
        TurnKind::OneByte => t.push(rng.below(255) as u8),
    }
    t
}

// ---------------------------------------------------------------------------------------------------------
// Vaults

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// Form B: the segment and its dense text file.
    Dense,
    PackedLz4,
    PackedPlain,
    #[cfg(all(feature = "index-zstd", target_os = "linux"))]
    PackedZstd,
}

fn forms() -> Vec<Form> {
    #[allow(unused_mut)]
    let mut forms = vec![Form::Dense, Form::PackedLz4, Form::PackedPlain];
    #[cfg(all(feature = "index-zstd", target_os = "linux"))]
    forms.push(Form::PackedZstd);
    forms
}

const STRIDES: [u32; 3] = [1, 3, 12];
const FLAG_SETS: [u32; 5] =
    [SEG_FENCE | SEG_BLKMAX | SEG_TAG8, 0, SEG_HEAD4 | SEG_HEAD8, SEG_FENCE, SEG_HEAD8 | SEG_TAG8 | SEG_BLKMAX];
const SCOPES: [u64; 6] = [1, 2, 3, 0x10, 1 << 33, u64::MAX];
/// A scope no vault attaches anything to.
const UNATTACHED_SCOPE: u64 = 0x5EED_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IdMode {
    /// One rising counter across scopes (the vault's own rule).
    Rising,
    /// The k-th turn of every scope has the same id; some turns are copied byte for byte between two scopes.
    Shared,
}

/// The sizes of one run.
struct Size {
    vaults: u64,
    cursors: usize,
    sessions: usize,
    steps: usize,
    max_segment_turns: u64,
    /// 0: tails of a few turns (under `TAIL_INDEX_MIN_STREAM_BYTES`, scanned). Otherwise every scope gets a
    /// tail of 96 KiB up to this many bytes, which the reader answers through its derived index in `Attach`.
    tail_bytes: u64,
}

const QUICK: Size = Size { vaults: 9, cursors: 250, sessions: 12, steps: 6, max_segment_turns: 20, tail_bytes: 0 };
const LARGE: Size = Size { vaults: 120, cursors: 1500, sessions: 60, steps: 12, max_segment_turns: 120, tail_bytes: 0 };
const QUICK_TAILS: Size =
    Size { vaults: 3, cursors: 150, sessions: 8, steps: 6, max_segment_turns: 8, tail_bytes: 300 << 10 };
const LARGE_TAILS: Size =
    Size { vaults: 18, cursors: 500, sessions: 20, steps: 8, max_segment_turns: 40, tail_bytes: 400 << 10 };

/// What a run met, so that a run that never met a case fails instead of passing empty.
#[derive(Debug, Default)]
struct Coverage {
    segments_by_form_and_stride: Vec<(Form, u32, usize)>,
    tails: usize,
    empty_segments: usize,
    turns_by_kind: [usize; 9],
    page_end_turns: usize,
    sentinel_on_page_end_turns: usize,
    hole_pages: usize,
    lookups: usize,
    lookups_with_hits: usize,
    lookups_cut_by_max_hits: usize,
    lookups_dropping_turn_ends: usize,
    lookups_with_several_ties: usize,
    lookups_with_ties_cut: usize,
    lookups_matching_past_the_anchor: usize,
    lookups_with_hits_in_two_scopes: usize,
    lookups_refused_min_len: usize,
    lookups_window_short: usize,
    lookups_granting_unattached: usize,
    /// The real reader's plans and reads, summed over the lookups and the steps.
    plans_one_probe: u64,
    plans_shifts: u64,
    plans_none: u64,
    plans_back_window: u64,
    pages_read_in_place: u64,
    readers_by_tuning: [usize; 4],
    /// Large tails (`Size::tail_bytes`): their turns, and the lookups that reached a tail in each mode.
    tail_page_end_turns: usize,
    tail_empty_turns: usize,
    tail_one_byte_turns: usize,
    lookups_through_tail_index: usize,
    vaults_with_every_tail_indexed: usize,
    lookups_scanning_a_tail: usize,
    steps: usize,
    steps_mixed: usize,
    steps_no_continuing_hit: usize,
    steps_window_short: usize,
    steps_refused: usize,
    sessions_refused_n2: usize,
    updates: usize,
}

impl Coverage {
    fn count_stats(&mut self, s: &LookupStats) {
        self.plans_one_probe += u64::from(s.plans_one_probe);
        self.plans_shifts += u64::from(s.plans_shifts);
        self.plans_none += u64::from(s.plans_none);
        self.plans_back_window += u64::from(s.plans_back_window);
        self.pages_read_in_place += u64::from(s.pages_read_in_place);
    }

    /// A run of large tails must have answered tails through the index (`Attach`) and scanned them (`Off`), and
    /// met the page-end, empty and 1-byte turns inside them, hits and mixed steps.
    fn assert_tails_met(&self) {
        let counts = [
            ("lookups_through_tail_index", self.lookups_through_tail_index),
            ("vaults_with_every_tail_indexed", self.vaults_with_every_tail_indexed),
            ("lookups_scanning_a_tail", self.lookups_scanning_a_tail),
            ("tail_page_end_turns", self.tail_page_end_turns), ("tail_empty_turns", self.tail_empty_turns),
            ("tail_one_byte_turns", self.tail_one_byte_turns), ("lookups_with_hits", self.lookups_with_hits),
            ("lookups_with_several_ties", self.lookups_with_several_ties), ("steps_mixed", self.steps_mixed),
        ];
        for (name, n) in counts {
            assert!(n > 0, "{name} never met: {self:?}");
        }
    }

    fn count_segment(&mut self, form: Form, stride: u32) {
        match self.segments_by_form_and_stride.iter_mut().find(|e| e.0 == form && e.1 == stride) {
            Some(e) => e.2 += 1,
            None => self.segments_by_form_and_stride.push((form, stride, 1)),
        }
    }

    fn assert_met(&self) {
        for form in forms() {
            for stride in STRIDES {
                assert!(self.segments_by_form_and_stride.iter().any(|e| e.0 == form && e.1 == stride && e.2 > 0),
                    "no segment of form {form:?} stride {stride}: {self:?}");
            }
        }
        assert!(self.turns_by_kind.iter().all(|&n| n > 0), "a turn kind never met: {self:?}");
        let counts = [
            ("tails", self.tails), ("empty_segments", self.empty_segments), ("page_end_turns", self.page_end_turns),
            ("sentinel_on_page_end_turns", self.sentinel_on_page_end_turns), ("hole_pages", self.hole_pages),
            ("lookups_with_hits", self.lookups_with_hits), ("lookups_cut_by_max_hits", self.lookups_cut_by_max_hits),
            ("lookups_dropping_turn_ends", self.lookups_dropping_turn_ends),
            ("lookups_with_several_ties", self.lookups_with_several_ties),
            ("lookups_with_ties_cut", self.lookups_with_ties_cut),
            ("lookups_matching_past_the_anchor", self.lookups_matching_past_the_anchor),
            ("lookups_with_hits_in_two_scopes", self.lookups_with_hits_in_two_scopes),
            ("lookups_refused_min_len", self.lookups_refused_min_len),
            ("lookups_window_short", self.lookups_window_short),
            ("lookups_granting_unattached", self.lookups_granting_unattached), ("steps_mixed", self.steps_mixed),
            ("steps_no_continuing_hit", self.steps_no_continuing_hit), ("steps_window_short", self.steps_window_short),
            ("sessions_refused_n2", self.sessions_refused_n2), ("updates", self.updates),
            ("plans_one_probe", self.plans_one_probe as usize), ("plans_shifts", self.plans_shifts as usize),
            ("plans_none", self.plans_none as usize), ("plans_back_window", self.plans_back_window as usize),
            ("pages_read_in_place", self.pages_read_in_place as usize),
        ];
        assert!(self.readers_by_tuning.iter().all(|&n| n > 0), "a reader tuning never used: {self:?}");
        for (name, n) in counts {
            assert!(n > 0, "{name} never met: {self:?}");
        }
    }
}

struct SegmentPlan {
    options: SegmentOptions,
    form: Form,
    n_turns: usize,
}

struct ScopePlan {
    scope: u64,
    segments: Vec<SegmentPlan>,
    tail_turns: usize,
    /// The scope's turns: the segments' in base order, then the tail's.
    texts: Vec<Vec<u8>>,
    ids: Vec<u64>,
}

/// A vault in both shapes.
struct Vault {
    generation: Arc<Generation>,
    memory: MemoryText,
    scopes: Vec<u64>,
    /// The files, for a failure message.
    label: String,
    /// Every tail's stream holds at least `TAIL_INDEX_MIN_STREAM_BYTES`, so the reader gives each a derived index.
    all_tails_indexed: bool,
}

fn open(kind: FileKind, scope: u64, base: u64, bytes: Vec<u8>) -> GenerationEntry {
    GenerationEntry { scope, base, file: OpenedFile::open(kind, Arc::new(Mapping::from_vec(bytes))).unwrap() }
}

/// The relative offsets of a segment's turns and its span: most turns follow the last record; some start a few
/// bytes later, some on the next page or past a hole page, some end exactly at a page end (the sentinel opens
/// the next page) and some one byte before it (the sentinel is the page's last byte).
fn place(rng: &mut Rng, texts: &[Vec<u8>], cov: &mut Coverage) -> (Vec<u32>, u32) {
    let mut used = match rng.below(6) {
        0 => rng.range(1, 200),
        1 => PAGE,
        _ => 0,
    };
    if used == PAGE {
        cov.hole_pages += 1;
    }
    let mut rels = Vec::with_capacity(texts.len());
    for t in texts {
        let len = t.len() as u64;
        let rel = match rng.below(100) {
            0..=77 => used,
            78..=85 => used + rng.range(1, 50),
            86..=89 => {
                let skip = rng.below(2);
                cov.hole_pages += skip as usize;
                used.next_multiple_of(PAGE) + PAGE * skip
            }
            90..=94 => {
                cov.page_end_turns += 1;
                (used + len).next_multiple_of(PAGE) - len
            }
            _ => {
                cov.sentinel_on_page_end_turns += 1;
                (used + len + 1).next_multiple_of(PAGE) - 1 - len
            }
        };
        rels.push(rel as u32);
        used = rel + len + 1;
    }
    let span = used.next_multiple_of(PAGE).max(PAGE) + if rng.chance(1, 4) { PAGE } else { 0 };
    (rels, span as u32)
}

fn segment_files(
    scope: u64, base: u64, span: u32, options: SegmentOptions, form: Form, rels: &[u32], ids: &[u64],
    texts: &[Vec<u8>],
) -> Vec<GenerationEntry> {
    let mut writer = SegmentWriter::new(scope, base, span, options).unwrap();
    for ((&rel, &id), text) in rels.iter().zip(ids).zip(texts) {
        writer.push_turn_at(rel, id, text).unwrap();
    }
    let built = writer.build().unwrap();
    let packed = |codec: u32| vec![open(FileKind::Segment, scope, base, built.packed_part(codec).unwrap().file)];
    match form {
        Form::Dense => {
            let (segment, text) = built.dense_pair();
            let mut files = vec![open(FileKind::Segment, scope, base, segment)];
            if built.header().n_pages > 0 {
                files.push(open(FileKind::Text, scope, base, text));
            }
            files
        }
        Form::PackedLz4 => packed(CODEC_LZ4),
        Form::PackedPlain => packed(CODEC_PLAIN),
        #[cfg(all(feature = "index-zstd", target_os = "linux"))]
        Form::PackedZstd => packed(CODEC_ZSTD),
    }
}

/// The turns of a tail large enough for the reader's derived index: varied turns until the stream (each turn
/// and its sentinel) holds `target` bytes, with empty and 1-byte turns among them, and turns that end exactly at
/// a 16384-byte boundary of the stream or whose sentinel is the byte before it.
fn large_tail_texts(rng: &mut Rng, target: usize, cov: &mut Coverage) -> Vec<Vec<u8>> {
    assert!(target as u64 >= TAIL_INDEX_MIN_STREAM_BYTES);
    let page = PAGE as usize;
    let mut texts = Vec::new();
    let mut at = 0usize;
    while at < target {
        let text = match rng.below(24) {
            0 => {
                cov.tail_empty_turns += 1;
                Vec::new()
            }
            1 => {
                cov.tail_one_byte_turns += 1;
                vec![rng.below(255) as u8]
            }
            2 => {
                cov.tail_page_end_turns += 1;
                let len = at.next_multiple_of(page) - at;
                filler(if len == 0 { page } else { len })
            }
            3 => {
                cov.tail_page_end_turns += 1;
                filler((at + 1).next_multiple_of(page) - at - 1)
            }
            _ => {
                let kind = *rng.pick(&TURN_KINDS);
                cov.turns_by_kind[TURN_KINDS.iter().position(|&k| k == kind).unwrap()] += 1;
                turn_text(rng, kind)
            }
        };
        at += text.len() + 1;
        texts.push(text);
    }
    texts
}

fn build_vault(rng: &mut Rng, size: &Size, mode: IdMode, rotation: &mut usize, cov: &mut Coverage) -> Vault {
    let forms = forms();
    let mut pool = SCOPES.to_vec();
    rng.shuffle(&mut pool);
    let n_scopes = rng.range(2, 3) as usize;
    let mut plans = Vec::new();
    for (i, &scope) in pool[..n_scopes].iter().enumerate() {
        let n_segments = if i > 0 && rng.chance(1, 8) { 0 } else { rng.range(1, 3) as usize };
        let mut segments = Vec::new();
        for _ in 0..n_segments {
            // Every (form, stride) pair in turn, so that a short run meets all of them.
            let form = forms[*rotation % forms.len()];
            let stride = STRIDES[(*rotation / forms.len()) % STRIDES.len()];
            *rotation += 1;
            let options = SegmentOptions {
                anchor_rule: if rng.chance(1, 6) { RULE_STRIDE_K } else { RULE_HYBRID },
                stride,
                key_depth: *rng.pick(&[12, 32, 64]),
                block: *rng.pick(&[4, 64, 256]),
                flags: *rng.pick(&FLAG_SETS),
                ..SegmentOptions::default()
            };
            let n_turns = if rng.chance(1, 12) { 0 } else { rng.range(1, size.max_segment_turns) as usize };
            cov.count_segment(form, stride);
            cov.empty_segments += usize::from(n_turns == 0);
            segments.push(SegmentPlan { options, form, n_turns });
        }
        let mut tail_turns = if size.tail_bytes > 0 {
            0
        } else if n_segments == 0 || rng.chance(3, 4) {
            rng.range(1, size.max_segment_turns) as usize
        } else {
            0
        };
        let n = segments.iter().map(|s| s.n_turns).sum::<usize>() + tail_turns;
        let mut texts: Vec<Vec<u8>> = (0..n).map(|_| {
            let kind = *rng.pick(&TURN_KINDS);
            cov.turns_by_kind[TURN_KINDS.iter().position(|&k| k == kind).unwrap()] += 1;
            turn_text(rng, kind)
        }).collect();
        if size.tail_bytes > 0 {
            let target = rng.range(96 << 10, size.tail_bytes) as usize;
            let large = large_tail_texts(rng, target, cov);
            tail_turns = large.len();
            texts.extend(large);
        }
        cov.tails += usize::from(tail_turns > 0);
        plans.push(ScopePlan { scope, segments, tail_turns, texts, ids: Vec::new() });
    }
    match mode {
        IdMode::Rising => {
            let mut next = rng.range(1, 1 << 40);
            let mut remaining: Vec<usize> = plans.iter().map(|p| p.texts.len()).collect();
            while remaining.iter().any(|&r| r > 0) {
                let live: Vec<usize> = (0..plans.len()).filter(|&i| remaining[i] > 0).collect();
                let s = *rng.pick(&live);
                plans[s].ids.push(next);
                remaining[s] -= 1;
                next += 1 + if rng.chance(1, 4) { rng.below(1000) } else { 0 };
            }
        }
        IdMode::Shared => {
            let (start, step) = (rng.range(1, 1000), rng.range(1, 3));
            for plan in &mut plans {
                plan.ids = (0..plan.texts.len() as u64).map(|k| start + k * step).collect();
            }
            // With large tails only tail turns are copied, so that every tail keeps its size.
            let first = |p: &ScopePlan| if size.tail_bytes > 0 { p.texts.len() - p.tail_turns } else { 0 };
            for k in first(&plans[0]).max(first(&plans[1]))..plans[0].texts.len().min(plans[1].texts.len()) {
                if rng.chance(1, 2) {
                    let copy = plans[0].texts[k].clone();
                    plans[1].texts[k] = copy;
                }
            }
        }
    }
    let mut entries = Vec::new();
    let mut memory = MemoryText::new();
    let mut label = format!("{mode:?} vault:");
    for plan in &plans {
        let mut base = PAGE * rng.below(3) + if rng.chance(1, 8) { PAGE << 20 } else { 0 };
        let mut k = 0;
        let mut max_stride = 0;
        for seg in &plan.segments {
            let (texts, ids) = (&plan.texts[k..k + seg.n_turns], &plan.ids[k..k + seg.n_turns]);
            k += seg.n_turns;
            let (rels, span) = place(rng, texts, cov);
            entries.extend(segment_files(plan.scope, base, span, seg.options.clone(), seg.form, &rels, ids, texts));
            label += &format!(
                "\n  segment scope {:#x} base {base} span {span} {:?} rule {} K {} flags {:#x} D {} B {} turns {}",
                plan.scope, seg.form, seg.options.anchor_rule, seg.options.stride, seg.options.flags,
                seg.options.key_depth, seg.options.block, seg.n_turns);
            max_stride = max_stride.max(seg.options.stride);
            base += u64::from(span) + PAGE * rng.below(3);
        }
        if plan.tail_turns > 0 {
            let turns: Vec<(u64, &[u8])> = (k..k + plan.tail_turns).map(|i| (plan.ids[i], &plan.texts[i][..])).collect();
            entries.push(open(FileKind::Tail, plan.scope, base, write_tail(plan.scope, base, &turns).unwrap()));
            label += &format!("\n  tail scope {:#x} base {base} turns {}", plan.scope, plan.tail_turns);
        }
        for (id, text) in plan.ids.iter().zip(&plan.texts) {
            memory.push(plan.scope, *id, text.clone());
        }
        if max_stride > 0 {
            memory.set_stride(plan.scope, max_stride);
        }
    }
    rng.shuffle(&mut entries);
    let pages = *rng.pick(&[1usize, 3, 4096]);
    label += &format!("\n  page cache {pages} pages");
    let generation = Arc::new(Generation::build(entries, PageCache::new(pages)).unwrap());
    let all_tails_indexed = plans.iter().filter(|p| p.tail_turns > 0).all(|p| {
        let stream: u64 = p.texts[p.texts.len() - p.tail_turns..].iter().map(|t| t.len() as u64 + 1).sum();
        stream >= TAIL_INDEX_MIN_STREAM_BYTES
    });
    cov.vaults_with_every_tail_indexed += usize::from(all_tails_indexed && plans.iter().any(|p| p.tail_turns > 0));
    label += &format!("\n  every tail indexed: {all_tails_indexed}");
    Vault { generation, memory, scopes: plans.iter().map(|p| p.scope).collect(), label, all_tails_indexed }
}

// ---------------------------------------------------------------------------------------------------------
// Cursors, params, comparison

/// A non-empty subset of the vault's scopes in random order, now and then with a scope nothing is attached to.
fn grant(rng: &mut Rng, scopes: &[u64], cov: &mut Coverage) -> Vec<u64> {
    let mut granted: Vec<u64> = scopes.iter().copied().filter(|_| rng.chance(3, 4)).collect();
    if granted.is_empty() {
        granted.push(*rng.pick(scopes));
    }
    if rng.chance(1, 6) {
        granted.insert(rng.index(granted.len() + 1), UNATTACHED_SCOPE);
        cov.lookups_granting_unattached += 1;
    }
    rng.shuffle(&mut granted);
    granted
}

/// Valid params with `min_len_bytes` in `min_len.0..=min_len.1` (4 to 40 where the stride allows).
fn random_params(rng: &mut Rng, min_len: (u32, u32)) -> Params {
    let min_len = rng.range(u64::from(min_len.0), u64::from(min_len.1));
    let window = rng.range(min_len.max(16), 300);
    let max_hits = match rng.below(10) {
        0..=2 => rng.range(1, 8),
        3..=5 => rng.range(9, 64),
        6..=8 => rng.range(65, 600),
        _ => rng.range(100_000, u64::from(u32::MAX)),
    };
    let max_tied = rng.range(1, 64).min(max_hits);
    let update = json!({
        "suffix_window_bytes": window,
        "min_len_bytes": min_len,
        "len_ramp_bytes": *rng.pick(&[1.0, 4.0, 12.0, 30.5]),
        "lookahead_bytes": rng.range(8, 200),
        "max_tied_hits": max_tied,
        "max_hits_examined": max_hits,
        "policy": *rng.pick(&["newest_wins", "uniform"]),
        "recency_gamma": *rng.pick(&[0.35, 1.0, 0.01, 0.9]),
        "lam_max": *rng.pick(&[0.85, 0.0, 0.99, 0.5]),
        "entropy_gate": rng.chance(1, 2),
        "base": *rng.pick(&[0.45, 0.0, 1.0, 0.2]),
        "uncert_scale": *rng.pick(&[0.55, 0.0, 1.0]),
    });
    Params::from_json(Some(&update)).unwrap()
}

/// `lo..=hi` bytes other than 0xFF.
fn junk(rng: &mut Rng, lo: usize, hi: usize) -> Vec<u8> {
    let len = rng.range(lo as u64, hi as u64);
    (0..len).map(|_| rng.below(255) as u8).collect()
}

fn slice_of(rng: &mut Rng, turns: &[&MemoryTurn], max: usize) -> Vec<u8> {
    let t = &rng.pick(turns).bytes;
    let e = rng.range(1, t.len() as u64) as usize;
    let s = e.saturating_sub(rng.range(0, max as u64) as usize);
    t[s..e].to_vec()
}

/// A cursor and its kind: windows that end inside stored text (sometimes exactly at a turn's end), windows
/// behind a 0xFF, windows shorter than `min_len_bytes`, common cues, rare (random) cues, and windows across two
/// turns.
fn random_cursor(rng: &mut Rng, turns: &[MemoryTurn], p: &Params) -> (Vec<u8>, &'static str) {
    let stored: Vec<&MemoryTurn> = turns.iter().filter(|t| !t.bytes.is_empty()).collect();
    let (w, m) = (p.suffix_window_bytes as usize, p.min_len_bytes as usize);
    if stored.is_empty() {
        return (junk(rng, w, w), "rare cue");
    }
    let mut c = Vec::new();
    let kind = match rng.below(20) {
        0..=9 => {
            match rng.below(4) {
                0 => c.extend(slice_of(rng, &stored, 60)),
                1 => c.extend(junk(rng, 1, 30)),
                _ => {}
            }
            let t = &rng.pick(&stored).bytes;
            let e = if rng.chance(1, 4) { t.len() } else { rng.range(1, t.len() as u64) as usize };
            let keep = if rng.chance(1, 4) { rng.range(0, w as u64 + 40) } else { rng.range(m as u64, w as u64 + 40) };
            let s = e.saturating_sub(keep as usize);
            c.extend_from_slice(&t[s..e]);
            if rng.chance(1, 5) {
                for _ in 0..rng.range(1, 2) {
                    let at = if rng.chance(1, 2) { c.len().saturating_sub(rng.range(0, m as u64 + 2) as usize) }
                        else { rng.index(c.len() + 1) };
                    c.insert(at, 0xFF);
                }
                "stored text with 0xFF"
            } else if e == t.len() {
                "stored text up to a turn's end"
            } else {
                "stored text"
            }
        }
        10..=11 => {
            if rng.chance(1, 2) {
                c.extend(junk(rng, 0, 40));
                c.push(0xFF);
            }
            let t = &rng.pick(&stored).bytes;
            let n = (rng.below(m as u64) as usize).min(t.len());
            let s = rng.index(t.len() - n + 1);
            c.extend_from_slice(&t[s..s + n]);
            "shorter than min_len"
        }
        12..=14 => {
            let unit = *rng.pick(REPEATED);
            let target = w + rng.below(30) as usize;
            while c.len() < target {
                c.extend_from_slice(unit);
            }
            if rng.chance(1, 3) {
                c.extend_from_slice(rng.pick(WORDS).as_bytes());
            }
            "common cue"
        }
        15..=16 => {
            c = junk(rng, m, w + 20);
            "rare cue"
        }
        _ => {
            let a = &rng.pick(&stored).bytes;
            c.extend_from_slice(&a[a.len().saturating_sub(rng.range(1, w as u64) as usize)..]);
            let b = &rng.pick(&stored).bytes;
            c.extend_from_slice(&b[..rng.range(1, b.len() as u64) as usize]);
            "across two turns"
        }
    };
    (c, kind)
}

/// A cursor whose window ends inside a stored turn, at least `min_len_bytes` deep and before the turn's end,
/// so that the first step of a session finds a continuing hit; a random cursor when no turn is long enough.
fn continuing_cursor(rng: &mut Rng, turns: &[MemoryTurn], p: &Params) -> (Vec<u8>, &'static str) {
    let (w, m) = (p.suffix_window_bytes as usize, p.min_len_bytes as usize);
    let long: Vec<&MemoryTurn> = turns.iter().filter(|t| t.bytes.len() > m).collect();
    if long.is_empty() {
        return random_cursor(rng, turns, p);
    }
    let mut c = if rng.chance(1, 3) { junk(rng, 1, 30) } else { Vec::new() };
    let t = &rng.pick(&long).bytes;
    let e = rng.range(m as u64, t.len() as u64 - 1) as usize;
    let s = e.saturating_sub(rng.range(m as u64, w as u64 + 40) as usize);
    c.extend_from_slice(&t[s..e]);
    (c, "inside a stored turn")
}

/// The reader's two sums on any total of its work: the five purpose counters add up to `page_opens`, the four
/// plan counters to `segments_probed`.
fn check_stats_sums(s: &LookupStats, what: &str) {
    let purposes = [s.range_opens_miss, s.range_opens_found, s.verify_opens_before_anchor, s.verify_opens_past_depth,
        s.bytes_opens];
    let plans = [s.plans_one_probe, s.plans_shifts, s.plans_none, s.plans_back_window];
    assert_eq!(purposes.iter().map(|&n| u64::from(n)).sum::<u64>(), u64::from(s.page_opens),
        "page opens by purpose: {what}: {s:?}");
    assert_eq!(plans.iter().map(|&n| u64::from(n)).sum::<u64>(),
        u64::from(s.segments_probed) + u64::from(s.tails_by_index), "segments and indexed tails by plan: {what}: {s:?}");
}

/// What each tail mode must show: `Off` never answers a tail by its index; `Attach` scans no tail when every
/// tail of the vault has an index (`all_indexed`). Returns (through the index, scanned).
fn check_tail_modes(attach: &LookupStats, off: &LookupStats, all_indexed: bool, what: &str) -> (bool, bool) {
    assert_eq!(off.tails_by_index, 0, "Off answered a tail by its index: {what}: {off:?}");
    if all_indexed {
        assert_eq!(attach.tail_bytes_scanned, 0, "Attach scanned an indexed tail: {what}: {attach:?}");
        // The same sources are reached in both modes: a tail answered by its index in one is scanned in the other.
        assert_eq!(attach.tails_by_index > 0, off.tail_bytes_scanned > 0, "tails reached: {what}: {attach:?} {off:?}");
    }
    (attach.tails_by_index > 0, off.tail_bytes_scanned > 0)
}

/// Two readers of the vault with one of four tunings, one with the tail index `Attach` and one `Off`: the
/// default (every page-open reduction and the tail index), the plans as written, the back window tried and taken
/// for every segment that leaves a candidate to check, or random switches. Every tuning and both tail modes
/// must give the same hits in the same order.
fn tuned_readers(rng: &mut Rng, vault: &Vault, cov: &mut Coverage) -> (Reader, Reader, &'static str) {
    let always = BackWindowRule { min_unproved: 0, per_proved: 0, regardless_of_cost: true };
    let k = rng.index(4);
    cov.readers_by_tuning[k] += 1;
    let (tuning, name) = match k {
        0 => (ReaderTuning::default(), "default"),
        1 => (ReaderTuning::PLANS_AS_WRITTEN, "plans as written"),
        2 => (ReaderTuning { back_window: Some(always), ..ReaderTuning::default() }, "back window always"),
        _ => (ReaderTuning {
            index_only_plan: rng.chance(1, 2),
            pages_in_place: rng.chance(1, 2),
            proved_first: rng.chance(1, 2),
            back_window: *rng.pick(&[None, Some(always), ReaderTuning::default().back_window]),
            tail_index: TailIndexMode::Attach,
        }, "random switches"),
    };
    let mut attach = Reader::new(vault.generation.clone());
    attach.set_tuning(ReaderTuning { tail_index: TailIndexMode::Attach, ..tuning });
    let mut off = Reader::new(vault.generation.clone());
    off.set_tuning(ReaderTuning { tail_index: TailIndexMode::Off, ..tuning });
    (attach, off, name)
}

type HitKey = (u64, u64, u32, u32);

fn key(h: &AnchorHit) -> HitKey { (h.scope, h.turn_id, h.off, h.turn_len) }

/// A `Lookup` without the index's own fields of a hit (`global_off`, `source`, `turn_rel_start` name places in
/// files, which the model does not have) and without the work counters other than the hits taken.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LookupView {
    examined: Vec<HitKey>,
    continuing: Vec<(HitKey, u32)>,
    l_max: u32,
    tied: Vec<(HitKey, u32)>,
    tails: Vec<Vec<u8>>,
    hits_examined: u32,
}

fn view(l: &Lookup) -> LookupView {
    LookupView {
        examined: l.examined().iter().map(key).collect(),
        continuing: l.continuing().iter().map(|h| (key(&h.hit), h.matched_len)).collect(),
        l_max: l.l_max(),
        tied: l.tied().iter().map(|h| (key(&h.hit), h.matched_len)).collect(),
        tails: (0..l.tied().len()).map(|i| l.tail(i).to_vec()).collect(),
        hits_examined: l.stats().hits_examined,
    }
}

/// The counts of a `Step`, `lam` as bits; the times and the index's page counters are left out.
type StepView = (Outcome, u32, u32, u32, u32, u32, u32, u32, u32, u64, Option<u32>, u32);

fn step_view(s: &Step) -> StepView {
    (s.outcome, s.window_len, s.hits_examined, s.hits_continuing, s.hits_tied, s.hits_mapped, s.canonical_mappings,
        s.trie_mappings, s.l_max, s.lam.to_bits(), s.top_token, s.index.hits_examined)
}

fn bits(x: &[f32]) -> Vec<u32> { x.iter().map(|v| v.to_bits()).collect() }

fn distribution_bits(d: &[(u32, f64)]) -> Vec<(u32, u64)> { d.iter().map(|&(v, p)| (v, p.to_bits())).collect() }

fn refusal(e: &ModeError) -> (String, Option<String>, String) {
    (e.code().to_string(), e.key().map(str::to_string), e.detail().to_string())
}

/// Logits over the 256 byte tokens and a few padded entries: finite values, some `-inf`, now and then all
/// equal, rarely a `+inf` or a NaN (the mix refuses those).
fn random_logits(rng: &mut Rng) -> Vec<f32> {
    let n = 256 + rng.below(9) as usize;
    let mut x: Vec<f32> = (0..n).map(|_| (rng.unit() * 30.0 - 15.0) as f32).collect();
    match rng.below(40) {
        0..=3 => x.iter_mut().for_each(|v| *v = 0.25),
        4..=9 => (0..rng.range(1, 200)).for_each(|_| x[rng.index(n)] = f32::NEG_INFINITY),
        10 => x[rng.index(n)] = f32::INFINITY,
        11 => x[rng.index(n)] = f32::NAN,
        _ => {}
    }
    x
}

fn random_update(rng: &mut Rng) -> Value {
    match rng.below(5) {
        0 => json!({ "min_len_bytes": rng.range(4, 40) }),
        1 => json!({ "suffix_window_bytes": rng.range(16, 300) }),
        2 => json!({ "max_hits_examined": rng.range(1, 600), "max_tied_hits": rng.range(1, 64) }),
        3 => json!({ "lookahead_bytes": rng.range(8, 200), "policy": *rng.pick(&["newest_wins", "uniform"]) }),
        _ => json!({ "lam_max": *rng.pick(&[0.0, 0.5, 0.99]), "entropy_gate": rng.chance(1, 2) }),
    }
}

// ---------------------------------------------------------------------------------------------------------
// The run

fn count_lookup(cov: &mut Coverage, v: &LookupView, model: &MemoryText, granted: &[u64], w: &[u8], p: &Params) {
    let m = p.min_len_bytes as usize;
    if w.len() < m {
        cov.lookups_window_short += 1;
        return;
    }
    if v.examined.is_empty() {
        return;
    }
    cov.lookups_with_hits += 1;
    let all = model.all_hits(granted, &w[w.len() - m..]);
    cov.lookups_cut_by_max_hits += usize::from(all.len() > v.examined.len());
    cov.lookups_dropping_turn_ends += usize::from(v.continuing.len() < v.examined.len());
    cov.lookups_with_several_ties += usize::from(v.tied.len() > 1);
    let at_l_max = v.continuing.iter().filter(|h| h.1 == v.l_max).count();
    cov.lookups_with_ties_cut += usize::from(at_l_max > v.tied.len());
    cov.lookups_matching_past_the_anchor += usize::from(v.l_max > p.min_len_bytes);
    cov.lookups_with_hits_in_two_scopes += usize::from(v.examined.iter().any(|h| h.0 != v.examined[0].0));
}

fn session(rng: &mut Rng, vault: &Vault, vocab: &Arc<Vocab>, size: &Size, cov: &mut Coverage, context: &str) {
    let granted = grant(rng, &vault.scopes, cov);
    let stride = vault.memory.max_stride(&granted);
    let below = stride > 4 && rng.chance(1, 6);
    let p = random_params(rng, if below { (4, stride - 1) } else { (stride.max(4), 40) });
    let (attach, off, tuning) = tuned_readers(rng, vault, cov);
    let real = Engine::new(p.clone(), vocab.clone(), granted.clone(), Box::new(attach));
    let off = Engine::new(p.clone(), vocab.clone(), granted.clone(), Box::new(off));
    let model = Engine::new(p.clone(), vocab.clone(), granted.clone(), Box::new(vault.memory.clone()));
    let context = format!("{context} reader {tuning} granted {granted:?} params {p:?}");
    let (mut real, mut off, mut model) = match (real, off, model) {
        (Ok(r), Ok(o), Ok(m)) => {
            assert!(p.min_len_bytes >= stride, "{context}: opened below the stride {stride}");
            (r, o, m)
        }
        (Err(a), Err(o), Err(b)) => {
            assert_eq!(refusal(&a), refusal(&b), "{context}");
            assert_eq!(refusal(&o), refusal(&b), "{context}");
            assert_eq!((a.code(), a.key()), (INVALID_INPUT, Some("min_len_bytes")), "{context}");
            assert!(p.min_len_bytes < stride && a.detail().contains(&stride.to_string()), "{context}: {a}");
            cov.sessions_refused_n2 += 1;
            return;
        }
        (r, o, m) => panic!("{context}: the real index opened {} (tail index off: {}) and the model {}", r.is_ok(),
            o.is_ok(), m.is_ok()),
    };
    let (cursor, kind) = if rng.chance(2, 3) { continuing_cursor(rng, vault.memory.turns(), &p) }
        else { random_cursor(rng, vault.memory.turns(), &p) };
    for &b in &cursor {
        real.commit(u32::from(b)).unwrap();
        off.commit(u32::from(b)).unwrap();
        model.commit(u32::from(b)).unwrap();
    }
    for step in 0..size.steps {
        let logits = random_logits(rng);
        let (mut a, mut b, mut c) = (logits.clone(), logits.clone(), logits.clone());
        let sa = real.mix(&ByteEncoder, &mut a);
        let sc = off.mix(&ByteEncoder, &mut c);
        let rb = model.mix(&ByteEncoder, &mut b).map(|s| step_view(&s));
        if let (Ok(step), Ok(step_off)) = (&sa, &sc) {
            check_stats_sums(&step.index, &context);
            check_stats_sums(&step_off.index, &context);
            let (indexed, scanned) = check_tail_modes(&step.index, &step_off.index, vault.all_tails_indexed,
                &context);
            cov.lookups_through_tail_index += usize::from(indexed);
            cov.lookups_scanning_a_tail += usize::from(scanned);
            cov.count_stats(&step.index);
        }
        let ra = sa.map(|s| step_view(&s));
        let rc = sc.map(|s| step_view(&s));
        vault.memory.clear_log();
        let here = format!("{context} cursor ({kind}) \"{}\" step {step}\n{}", real.cursor().escape_ascii(),
            vault.label);
        assert_eq!(ra, rb, "{here}");
        assert_eq!(rc, rb, "tail index off: {here}");
        assert_eq!(bits(&a), bits(&b), "{here}");
        assert_eq!(bits(&c), bits(&b), "tail index off: {here}");
        assert_eq!(view(real.last_lookup()), view(model.last_lookup()), "{here}");
        assert_eq!(view(off.last_lookup()), view(model.last_lookup()), "tail index off: {here}");
        assert_eq!(real.last_mapped(), model.last_mapped(), "{here}");
        assert_eq!(off.last_mapped(), model.last_mapped(), "{here}");
        assert_eq!(distribution_bits(real.last_distribution()), distribution_bits(model.last_distribution()),
            "{here}");
        assert_eq!(distribution_bits(off.last_distribution()), distribution_bits(model.last_distribution()),
            "{here}");
        cov.steps += 1;
        let top = match &ra {
            Ok(s) => {
                match s.0 {
                    Outcome::Mixed => cov.steps_mixed += 1,
                    Outcome::NoContinuingHit => cov.steps_no_continuing_hit += 1,
                    Outcome::WindowShort => cov.steps_window_short += 1,
                    Outcome::NoMappedHit => {}
                }
                if s.0 != Outcome::Mixed {
                    assert_eq!(bits(&a), bits(&logits), "untouched logits: {here}");
                }
                s.10
            }
            Err(_) => {
                cov.steps_refused += 1;
                None
            }
        };
        // Mostly the token of rank 0, so that the session walks along the stored text.
        let next = match rng.below(8) {
            0..=4 => top.unwrap_or_else(|| rng.below(256) as u32),
            5 => a[..256].iter().enumerate().filter(|e| !e.1.is_nan())
                .max_by(|x, y| x.1.total_cmp(y.1)).map_or(0, |e| e.0 as u32),
            _ => rng.below(256) as u32,
        };
        real.commit(next).unwrap();
        off.commit(next).unwrap();
        model.commit(next).unwrap();
        if rng.chance(1, 6) {
            let update = random_update(rng);
            let (x, z, y) = (real.set_params(&update), off.set_params(&update), model.set_params(&update));
            assert_eq!(z.map_err(|e| refusal(&e)), x.clone().map_err(|e| refusal(&e)), "{here} update {update}");
            assert_eq!(x.map_err(|e| refusal(&e)), y.map_err(|e| refusal(&e)), "{here} update {update}");
            assert_eq!(real.params(), model.params());
            assert_eq!(off.params(), model.params());
            cov.updates += 1;
        }
    }
}

fn run(seed: u64, size: &Size) -> Coverage {
    let mut rng = Rng(seed);
    let mut cov = Coverage::default();
    let mut rotation = 0;
    let vocab = Arc::new(Vocab::bytes_codec());
    for v in 0..size.vaults {
        let mode = if v % 3 == 2 { IdMode::Shared } else { IdMode::Rising };
        let vault = build_vault(&mut rng, size, mode, &mut rotation, &mut cov);
        let (mut reader, mut reader_off, tuning) = tuned_readers(&mut rng, &vault, &mut cov);
        let mut model = vault.memory.clone();
        // max_stride: every subset of the scopes, with and without the unattached one.
        let mut all = vault.scopes.clone();
        all.push(UNATTACHED_SCOPE);
        for mask in 0u32..1 << all.len() {
            let subset: Vec<u64> = (0..all.len()).filter(|&i| mask >> i & 1 == 1).map(|i| all[i]).collect();
            assert_eq!(reader.max_stride(&subset), model.max_stride(&subset), "seed {seed} vault {v} {subset:?}\n{}",
                vault.label);
        }
        let (mut real, mut real_off, mut want) = (Lookup::default(), Lookup::default(), Lookup::default());
        for c in 0..size.cursors {
            let granted = grant(&mut rng, &vault.scopes, &mut cov);
            let stride = model.max_stride(&granted);
            // Now and then below the stride: both sides must refuse with MinLen and the same stride.
            let below = stride > 4 && rng.chance(1, 16);
            let p = random_params(&mut rng, if below { (4, stride - 1) } else { (stride.max(4), 40) });
            let (cursor, kind) = random_cursor(&mut rng, model.turns(), &p);
            let w = window(&cursor, &p);
            let got: Result<LookupView, IndexError> = lookup(&mut reader, &granted, w, &p, &mut real).map(|()| view(&real));
            let got_off = lookup(&mut reader_off, &granted, w, &p, &mut real_off).map(|()| view(&real_off));
            let exp = lookup(&mut model, &granted, w, &p, &mut want).map(|()| view(&want));
            model.clear_log();
            assert_eq!(got, exp, "seed {seed} vault {v} reader {tuning} cursor {c} ({kind}) granted {granted:?} \
                params {p:?}\nwindow \"{}\"\n{}", w.escape_ascii(), vault.label);
            assert_eq!(got_off, exp, "tail index off: seed {seed} vault {v} reader {tuning} cursor {c} ({kind}) \
                granted {granted:?} params {p:?}\nwindow \"{}\"\n{}", w.escape_ascii(), vault.label);
            let what = format!("seed {seed} vault {v} reader {tuning} cursor {c}");
            check_stats_sums(&real.stats(), &what);
            check_stats_sums(&real_off.stats(), &what);
            if exp.is_ok() {
                let (indexed, scanned) = check_tail_modes(&real.stats(), &real_off.stats(), vault.all_tails_indexed,
                    &what);
                cov.lookups_through_tail_index += usize::from(indexed);
                cov.lookups_scanning_a_tail += usize::from(scanned);
            }
            cov.count_stats(&real.stats());
            cov.lookups += 1;
            match &exp {
                Ok(view) => count_lookup(&mut cov, view, &model, &granted, w, &p),
                Err(IndexError::MinLen { stride: s, .. }) => {
                    assert_eq!(*s, stride);
                    cov.lookups_refused_min_len += 1;
                }
                Err(e) => panic!("seed {seed} vault {v} cursor {c}: the model refused: {e}"),
            }
        }
        for s in 0..size.sessions {
            session(&mut rng, &vault, &vocab, size, &mut cov, &format!("seed {seed} vault {v} session {s}"));
        }
    }
    cov
}

#[test]
fn lookup_and_mix_over_the_real_index_equal_the_model() {
    let cov = run(0x5EED_2026_1224_0402, &QUICK);
    eprintln!("{cov:#?}");
    cov.assert_met();
}

/// Vaults whose every tail is large enough for the reader's derived index (96 KiB to the size's top), with
/// empty, 1-byte and page-end turns inside the tails: both tail modes against the model.
#[test]
fn indexed_tails_in_both_tail_modes_equal_the_model() {
    let cov = run(0x5EED_2026_1224_0705, &QUICK_TAILS);
    eprintln!("{cov:#?}");
    cov.assert_tails_met();
}

#[test]
#[ignore = "larger run (4 seeds of 120 vaults and 18 vaults of large tails): cargo test --release -- --ignored"]
fn lookup_and_mix_over_the_real_index_equal_the_model_large() {
    for seed in 1..=4u64 {
        let cov = run(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15), &LARGE);
        eprintln!("seed {seed}: {cov:#?}");
        cov.assert_met();
        let cov = run(seed.wrapping_mul(0xD1B5_4A32_D192_ED03), &LARGE_TAILS);
        eprintln!("seed {seed}, large tails: {cov:#?}");
        cov.assert_tails_met();
    }
}

// ---------------------------------------------------------------------------------------------------------
// Fixed cases

fn filler(len: usize) -> Vec<u8> {
    let mut t = Vec::with_capacity(len + 8);
    let mut i = 0usize;
    while t.len() < len {
        t.extend_from_slice(WORDS[i % WORDS.len()].as_bytes());
        t.push(b' ');
        i = i.wrapping_mul(7).wrapping_add(3) % 1009;
    }
    t.truncate(len);
    t
}

fn params(update: Value) -> Params { Params::from_json(Some(&update)).unwrap() }

/// Both sides of one lookup; panics when they differ.
fn both(reader: &mut Reader, model: &mut MemoryText, granted: &[u64], w: &[u8], p: &Params, what: &str)
    -> Result<LookupView, IndexError> {
    let (mut a, mut b) = (Lookup::default(), Lookup::default());
    let got = lookup(reader, granted, w, p, &mut a).map(|()| view(&a));
    let exp = lookup(model, granted, w, p, &mut b).map(|()| view(&b));
    model.clear_log();
    assert_eq!(got, exp, "{what}");
    check_stats_sums(&a.stats(), what);
    exp
}

/// Turn 10 fills page 0 exactly (its sentinel opens page 1); turn 11 ends one byte before the end of page 1
/// (its sentinel is that page's last byte); turn 12 holds both endings and continues after each; the tail's
/// turn 13 ends its stream with the first ending.
#[test]
fn a_turn_that_ends_at_a_page_end_in_every_form() {
    let scope = 4;
    let (end0, end1): (&[u8], &[u8]) = (b"<end of page 0>", b"<end of page 1>");
    let page = PAGE as usize;
    let t10 = [filler(page - end0.len()), end0.to_vec()].concat();
    let t11 = [filler(page - 2 - end1.len()), end1.to_vec()].concat();
    let t12 = [end0, b"X", end1, b"Y tail"].concat();
    let t13 = [b"tail: ".as_slice(), end0].concat();
    assert_eq!((t10.len(), PAGE as usize + 1 + t11.len()), (page, 2 * page - 1));
    let mut model = MemoryText::with_turns([(scope, 10, t10.clone()), (scope, 11, t11.clone()),
        (scope, 12, t12.clone()), (scope, 13, t13.clone())]);
    let p = params(json!({"min_len_bytes": 15, "suffix_window_bytes": 64, "lookahead_bytes": 64}));
    for form in forms() {
        for stride in STRIDES {
            model.set_stride(scope, stride);
            let options = SegmentOptions { stride, ..SegmentOptions::default() };
            let mut entries = segment_files(scope, 0, 3 * PAGE as u32, options, form, &[0, PAGE as u32 + 1, 2 * PAGE as u32],
                &[10, 11, 12], &[t10.clone(), t11.clone(), t12.clone()]);
            entries.push(open(FileKind::Tail, scope, 3 * PAGE, write_tail(scope, 3 * PAGE, &[(13, &t13)]).unwrap()));
            let generation = Arc::new(Generation::build(entries, PageCache::new(1)).unwrap());
            let mut reader = Reader::new(generation);
            let what = format!("{form:?} stride {stride}");
            // The whole first ending: turns 13 and 10 end with it (examined, then dropped); turn 12 continues.
            let w = &t10[page - 40..];
            let v = both(&mut reader, &mut model, &[scope], w, &p, &what).unwrap();
            assert_eq!(v.examined, vec![(scope, 13, 6, 21), (scope, 12, 0, t12.len() as u32),
                (scope, 10, (page - 15) as u32, page as u32)], "{what}");
            assert_eq!(v.continuing, vec![((scope, 12, 0, t12.len() as u32), 15)], "{what}");
            assert_eq!(v.tails, vec![t12[15..].to_vec()], "{what}");
            // One byte short of the first ending: the continuation is the last byte of page 0.
            let w = &t10[page - 41..page - 1];
            let v = both(&mut reader, &mut model, &[scope], w, &p, &what).unwrap();
            assert_eq!(v.tied, vec![((scope, 10, (page - 16) as u32, page as u32), 40)], "{what}");
            assert_eq!(v.tails, vec![b">".to_vec()], "{what}");
            // One byte short of the second ending: the continuation is the byte before page 1's sentinel.
            let w = &t11[t11.len() - 41..t11.len() - 1];
            let v = both(&mut reader, &mut model, &[scope], w, &p, &what).unwrap();
            assert_eq!(v.tied, vec![((scope, 11, (t11.len() - 16) as u32, t11.len() as u32), 40)], "{what}");
            assert_eq!(v.tails, vec![b">".to_vec()], "{what}");
            // The whole second ending: turn 11 ends with it; turn 12 continues with "Y tail".
            let w = &t11[t11.len() - 30..];
            let v = both(&mut reader, &mut model, &[scope], w, &p, &what).unwrap();
            assert_eq!(v.continuing, vec![((scope, 12, 16, t12.len() as u32), 15)], "{what}");
            assert_eq!(v.tails, vec![b"Y tail".to_vec()], "{what}");
            assert_eq!(v.examined.len(), 2, "{what}");
        }
    }
}

/// N2 against the real `Generation::max_stride`: scope 7 holds a stride-12 segment with no turn and a stride-3
/// segment, scope 8 a stride-3 segment, scope 9 a tail only.
#[test]
fn n2_is_checked_against_the_real_max_stride() {
    fn seg(scope: u64, base: u64, stride: u32, turns: &[(u64, &[u8])]) -> Vec<GenerationEntry> {
        let options = SegmentOptions { stride, ..SegmentOptions::default() };
        let texts: Vec<Vec<u8>> = turns.iter().map(|t| t.1.to_vec()).collect();
        let ids: Vec<u64> = turns.iter().map(|t| t.0).collect();
        let mut rels = Vec::new();
        let mut at = 0u32;
        for t in &texts {
            rels.push(at);
            at += t.len() as u32 + 1;
        }
        segment_files(scope, base, PAGE as u32, options, Form::PackedLz4, &rels, &ids, &texts)
    }
    let text: &[u8] = b"an exact memory of one turn, and of one more";
    let mut entries = seg(7, 0, 12, &[]);
    entries.extend(seg(7, PAGE, 3, &[(5, text)]));
    entries.extend(seg(8, 0, 3, &[(6, text)]));
    entries.push(open(FileKind::Tail, 9, 0, write_tail(9, 0, &[(7, text)]).unwrap()));
    let generation = Arc::new(Generation::build(entries, PageCache::new(16)).unwrap());
    let mut model = MemoryText::with_turns([(7, 5, text.to_vec()), (8, 6, text.to_vec()), (9, 7, text.to_vec())]);
    model.set_stride(7, 12);
    model.set_stride(8, 3);
    let cases: [(&[u64], u32); 8] = [(&[7], 12), (&[8], 3), (&[9], 1), (&[42], 1), (&[8, 9], 3), (&[9, 8, 7], 12),
        (&[42, 7], 12), (&[], 1)];
    for (scopes, stride) in cases {
        assert_eq!(generation.max_stride(scopes), stride, "{scopes:?}");
        assert_eq!(model.max_stride(scopes), stride, "{scopes:?}");
    }
    let vocab = Arc::new(Vocab::bytes_codec());
    let reader = || Box::new(Reader::new(generation.clone()));
    for scopes in [vec![7], vec![9, 7], vec![42, 7, 8]] {
        let e = Engine::new(params(json!({"min_len_bytes": 11})), vocab.clone(), scopes.clone(), reader()).err().unwrap();
        let m = Engine::new(params(json!({"min_len_bytes": 11})), vocab.clone(), scopes.clone(), Box::new(model.clone()))
            .err().unwrap();
        assert_eq!(refusal(&e), refusal(&m));
        assert_eq!((e.code(), e.key()), (INVALID_INPUT, Some("min_len_bytes")), "{e}");
        assert!(e.detail().contains("12"), "{e}");
    }
    let mut engine = Engine::new(params(json!({"min_len_bytes": 12})), vocab.clone(), vec![9, 7], reader()).unwrap();
    let e = engine.set_params(&json!({"min_len_bytes": 11})).unwrap_err();
    assert_eq!((e.code(), e.key()), (INVALID_INPUT, Some("min_len_bytes")), "{e}");
    assert!(e.detail().contains("12"), "{e}");
    assert_eq!(engine.params().min_len_bytes, 12);
    engine.set_params(&json!({"min_len_bytes": 13})).unwrap();
    assert!(engine.check_stride().is_ok());
    // Strides 3 and 1 admit the lowest min_len_bytes (4).
    for scopes in [vec![8], vec![9], vec![8, 9, 42]] {
        Engine::new(params(json!({"min_len_bytes": 4})), vocab.clone(), scopes, reader()).unwrap();
    }
    // Below the stride the seam itself refuses, naming the stride, on both sides.
    let p = params(json!({"min_len_bytes": 8}));
    let w = &text[..20];
    let mut r = Reader::new(generation.clone());
    let refused = both(&mut r, &mut model, &[7, 9], w, &p, "min_len 8 over stride 12").unwrap_err();
    assert_eq!(refused, IndexError::MinLen { cue_len: 8, stride: 12 });
    let v = both(&mut r, &mut model, &[8, 9], w, &p, "min_len 8 over stride 3").unwrap();
    assert_eq!(v.examined.len(), 2);
}

/// A granted scope with nothing attached gives no hit and stride 1; granted beside an attached scope it changes
/// nothing; an empty generation answers every lookup with no hit.
#[test]
fn a_granted_scope_with_nothing_attached_gives_no_hit() {
    let text: &[u8] = b"the exact memory mode continues a stored turn";
    let options = SegmentOptions { stride: 3, ..SegmentOptions::default() };
    let mut entries = segment_files(1, 0, PAGE as u32, options, Form::Dense, &[0], &[3], &[text.to_vec()]);
    entries.push(open(FileKind::Tail, 1, PAGE, write_tail(1, PAGE, &[(4, text)]).unwrap()));
    let generation = Arc::new(Generation::build(entries, PageCache::new(4)).unwrap());
    let mut model = MemoryText::with_turns([(1, 3, text.to_vec()), (1, 4, text.to_vec())]);
    model.set_stride(1, 3);
    let p = params(json!({"min_len_bytes": 8, "suffix_window_bytes": 32}));
    let w = &text[..30];
    let mut reader = Reader::new(generation.clone());
    let alone = both(&mut reader, &mut model, &[77], w, &p, "unattached alone").unwrap();
    assert!(alone.examined.is_empty() && alone.tied.is_empty() && alone.l_max == 0);
    assert_eq!(generation.max_stride(&[77]), 1);
    let with = both(&mut reader, &mut model, &[77, 1], w, &p, "unattached beside scope 1").unwrap();
    let only = both(&mut reader, &mut model, &[1], w, &p, "scope 1").unwrap();
    assert_eq!(with, only);
    assert_eq!(only.examined.len(), 2);
    assert_eq!(only.tails, vec![text[30..].to_vec(), text[30..].to_vec()]);
    for empty in [Generation::empty(PageCache::new(1)), Generation::build(Vec::new(), PageCache::new(1)).unwrap()] {
        let mut r = Reader::new(Arc::new(empty));
        let v = both(&mut r, &mut MemoryText::new(), &[1, 77], w, &p, "empty generation").unwrap();
        assert!(v.examined.is_empty());
    }
    // A whole step: the logits stay as they were, bit for bit, on both sides.
    let vocab = Arc::new(Vocab::bytes_codec());
    let mut real = Engine::new(p.clone(), vocab.clone(), vec![77], Box::new(Reader::new(generation.clone()))).unwrap();
    let mut alone_model = Engine::new(p, vocab, vec![77], Box::new(MemoryText::new())).unwrap();
    let logits: Vec<f32> = (0..256).map(|i| (i % 17) as f32 * 0.5 - 3.0).collect();
    for engine in [&mut real, &mut alone_model] {
        engine.commit_all(&w.iter().map(|&b| u32::from(b)).collect::<Vec<_>>()).unwrap();
        let mut x = logits.clone();
        let s = engine.mix(&ByteEncoder, &mut x).unwrap();
        assert_eq!((s.outcome, s.hits_examined, s.window_len), (Outcome::NoContinuingHit, 0, 30));
        assert_eq!(bits(&x), bits(&logits));
    }
}

/// The same bytes under the same turn id in two scopes: the hits tie on (turn_id, off) and the larger scope
/// comes first (B4), on the real index as on the model.
#[test]
fn equal_turn_ids_in_two_scopes_order_by_scope() {
    let text: &[u8] = b"shared words in two scopes, shared words again";
    let mut entries = Vec::new();
    for (scope, form) in [(2u64, Form::PackedPlain), (0x10, Form::Dense), (1 << 33, Form::PackedLz4)] {
        let options = SegmentOptions { stride: 12, ..SegmentOptions::default() };
        entries.extend(segment_files(scope, 0, PAGE as u32, options, form, &[0], &[9], &[text.to_vec()]));
        entries.push(open(FileKind::Tail, scope, PAGE, write_tail(scope, PAGE, &[(11, text)]).unwrap()));
    }
    let generation = Arc::new(Generation::build(entries, PageCache::new(4)).unwrap());
    let mut model = MemoryText::new();
    for scope in [2u64, 0x10, 1 << 33] {
        model.push(scope, 9, text);
        model.push(scope, 11, text);
        model.set_stride(scope, 12);
    }
    let p = params(json!({"min_len_bytes": 12, "suffix_window_bytes": 16, "max_tied_hits": 64}));
    let w = b"xx shared words"; // its anchor "shared words" occurs twice in each turn
    let mut reader = Reader::new(generation);
    let v = both(&mut reader, &mut model, &[2, 1 << 33, 0x10], w, &p, "three scopes").unwrap();
    let mut expect = Vec::new();
    for id in [11u64, 9] {
        for scope in [1u64 << 33, 0x10, 2] {
            for off in [28u32, 0] {
                expect.push((scope, id, off, text.len() as u32));
            }
        }
    }
    assert_eq!(v.examined, expect);
    // " shared words" agrees at offset 28 (one byte back, then 'x' differs) and not at 0 (the turn starts).
    assert_eq!(v.l_max, 13);
    assert_eq!(v.tied.iter().map(|h| h.0).collect::<Vec<_>>(),
        expect.iter().copied().filter(|h| h.2 == 28).collect::<Vec<_>>());
}
