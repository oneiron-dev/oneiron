// SPDX-License-Identifier: Apache-2.0
//! The per-token latency of the exact-memory mode `csm8_cursor_mix_v2_text` over the package's index reader, on
//! the vault `build` wrote, one token at a time as the token loop runs it.
//!
//! One measured token is `engine.commit(previous token)` and `engine.mix(encoder, logits)` on a fresh copy of a
//! fixed logits vector of the vocabulary's size; `total_us` is an `Instant` (wall time) around the two and
//! `total_cpu_us` the thread's CPU time around the same two (`CLOCK_THREAD_CPUTIME_ID`: it leaves out the time
//! other processes held the core); `lookup_us`, `map_us` and `mix_us` are the engine's own `Step` timings (wall).
//! The reader is wrapped in `CountingText`, which times and counts every `anchor_hits` and `turn_bytes` call.
//! A case is a prompt (committed unmeasured, all but its last token) and then up to `follow` measured tokens: the arg-max of the mixed logits is committed next
//! (the mode follows the continuation it found), or, for text the vault does not hold, the text's own next token.
//!
//! Classes (ground truth from the vault's manifest): `rare` (a unique id after fresh text), `overwrite` (an
//! overwritten fact's key after fresh text: the newest value must win), `normal` and `common` (an occurrence
//! reproduced from its own preceding bytes: the occurrence's continuation must follow), `normal_first` and
//! `common_first` (the cue after fresh text, one token: there `max_hits_examined` binds), `miss` (fresh text).

use crate::corpus::{Corpus, SplitMix64};
use crate::{fail, hex16, peak_rss_kib, round3, Args, SCOPE};
use neon_decode::exact_memory::{Engine, Outcome, Params, Step, TextEncoder, Vocab};
use neon_decode::index::{AnchorHit, FileKind, Generation, GenerationEntry, IndexError, LookupStats, Mapping, OpenedFile,
                         PageCache, Reader, TailIndexMode, TAIL_INDEX_MIN_STREAM_BYTES};
use std::sync::atomic::{AtomicU8, Ordering};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Bytes of fresh text before a cue: more than the window (128 bytes), so the window is full.
const FILLER_BYTES: usize = 320;
/// Fresh text: the content stream of the class `fresh` (the vault's own vocabulary, other sentences), and the
/// vocabulary and stream of the fillers and of the class `miss` (another generator seed: other words).
const FRESH_CONTENT_SEED: u64 = 0x4D49_5353_2026_1224;
const OTHER_VOCABULARY_SEED: u64 = 0x4F54_4845_5256_4F43;
const OTHER_CONTENT_SEED: u64 = 0x4F54_4845_5254_5854;
const LOGITS_SEED: u64 = 0x4C4F_4749_5453_0001;
/// The two high logits of the fixed vector (the model's own favourites).
const HIGH_LOGITS: [f32; 2] = [16.0, 15.0];
const LOGIT_SD: f64 = 3.0;

fn hex_decode(hex: &str) -> Vec<u8> {
    (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// The token codec the measurement runs: the real tokenizer through `lean`, or the byte codec.
enum Codec {
    #[cfg(feature = "lean")]
    Lean(neon_decode::lean::Tokenizer),
    Bytes,
}

impl Codec {
    fn encode(&self, text: &str) -> Vec<u32> {
        match self {
            #[cfg(feature = "lean")]
            Codec::Lean(tokenizer) => tokenizer.encode(text).unwrap_or_else(|e| fail(format!("encode: {e}"))),
            Codec::Bytes => text.bytes().map(u32::from).collect(),
        }
    }
}

impl TextEncoder for Codec {
    fn encode_text(&self, text: &str) -> neon_decode::Result<Vec<u32>> {
        match self {
            #[cfg(feature = "lean")]
            Codec::Lean(tokenizer) => tokenizer.encode(text),
            Codec::Bytes => Ok(text.bytes().map(u32::from).collect()),
        }
    }

    fn first_token(&self, text: &str) -> neon_decode::Result<Option<u32>> {
        match self {
            #[cfg(feature = "lean")]
            Codec::Lean(tokenizer) => tokenizer.encode_first(text),
            Codec::Bytes => Ok(text.bytes().next().map(u32::from)),
        }
    }
}

/// How the tokens after the prompt are chosen.
#[derive(Clone)]
enum Next {
    /// The arg-max of the mixed logits, `n` tokens.
    ArgMax(usize),
    /// The fresh text's own next tokens.
    Given(Vec<u32>),
}

#[derive(Clone)]
struct Case {
    class: &'static str,
    /// Where the expected occurrence lies: "part", "tail", or "none" (fresh text).
    location: &'static str,
    prompt: Vec<u32>,
    next: Next,
    /// The bytes the followed tokens must spell (an occurrence's continuation, up to its turn's end).
    expected: Vec<u8>,
    /// For an overwritten fact: the older values (the newest is `expected`'s start).
    older: Vec<Vec<u8>>,
    label: String,
    /// The expected occurrence: its turn id and the offset in its turn just after the cue.
    occurrence: Option<(u64, u32)>,
}

/// Fresh text of the vault's language: `FILLER_BYTES` bytes ending on a character boundary.
struct Fresh {
    corpus: Corpus,
    pending: Vec<u8>,
}

impl Fresh {
    /// Text of the vocabulary of `vocabulary_seed` from the content stream `content_seed`.
    fn new(vocabulary_seed: u64, content_seed: u64) -> Self {
        Self { corpus: Corpus::fresh(vocabulary_seed, content_seed, u64::MAX / 2), pending: Vec::new() }
    }

    fn take(&mut self, bytes: usize) -> String {
        while self.pending.len() < bytes + 8 {
            let (_, turn) = self.corpus.next_turn().unwrap();
            self.pending.extend_from_slice(&turn);
            self.pending.push(b'\n');
        }
        let mut end = bytes;
        while end > 0 && (self.pending[end] & 0xC0) == 0x80 {
            end -= 1;
        }
        let text = String::from_utf8(self.pending.drain(..end).collect()).unwrap();
        // The next filler starts on a character boundary too.
        while self.pending.first().is_some_and(|&b| (b & 0xC0) == 0x80) {
            self.pending.remove(0);
        }
        text
    }
}

fn occurrence_of(place: &Value, cue: &str) -> Option<(u64, u32)> {
    Some((place["turn_id"].as_u64()?, place["off"].as_u64()? as u32 + cue.len() as u32))
}

fn location_of(place: &Value) -> &'static str {
    match place["in"].as_str() {
        Some("tail") => "tail",
        Some(_) => "part",
        None => "none",
    }
}

/// The cases of every class, from the manifest and fresh text, in a fixed order. `rare` and `rare_first` take
/// `rare_cases` each (the plan alternates tail and part, so the first `rare_cases` hold both halves), every
/// other class `per_class`.
/// How many cases each class takes.
struct Limits {
    per_class: usize,
    rare: usize,
    miss: usize,
    /// The one-token classes (`rare_first`, `normal_first`, `common_first`); None: `rare` for `rare_first`,
    /// `per_class` for the others.
    first: Option<usize>,
    /// `common`; None: `per_class`.
    common: Option<usize>,
}

fn cases(manifest: &Value, codec: &Codec, limits: &Limits, follow: usize, classes: &[String]) -> Vec<Case> {
    let (per_class, rare_cases, miss_cases) = (limits.per_class, limits.rare, limits.miss);
    let wanted = |c: &str| classes.is_empty() || classes.iter().any(|x| x == c);
    let vault_seed = manifest["seed"].as_str().and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .unwrap_or_else(|| fail("manifest seed".into()));
    let mut filler = Fresh::new(OTHER_VOCABULARY_SEED, OTHER_CONTENT_SEED ^ 1);
    let mut out = Vec::new();
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut push = |out: &mut Vec<Case>, case: Case| {
        let limit = if case.class.ends_with("_first") && limits.first.is_some() {
            limits.first.unwrap()
        } else if case.class == "common" && limits.common.is_some() {
            limits.common.unwrap()
        } else if case.class.starts_with("rare") {
            rare_cases
        } else if case.class == "miss" {
            miss_cases
        } else {
            per_class
        };
        let n = counts.entry(case.class).or_default();
        if *n < limit {
            *n += 1;
            out.push(case);
        }
    };
    let context_of = |place: &Value| -> String {
        let context = String::from_utf8_lossy(&hex_decode(place["context_hex"].as_str().unwrap())).into_owned();
        context.trim_start_matches('\u{FFFD}').to_string()
    };
    let cues = manifest["cues"].as_array().unwrap();
    for cue in cues {
        let cue_text = cue["cue"].as_str().unwrap();
        let Some(newest) = cue["newest"].as_object() else { continue };
        let expected = hex_decode(newest["continuation_hex"].as_str().unwrap());
        match (cue["class"].as_str().unwrap(), cue["kind"].as_str().unwrap()) {
            ("rare", "unique_id") => {
                // The id reproduced with the bytes before it in its newest turn; and the bare id after other text.
                if wanted("rare") {
                    let text = format!("{}{}{cue_text}", filler.take(FILLER_BYTES), context_of(&cue["newest"]));
                    push(&mut out, Case { class: "rare", location: location_of(&cue["newest"]), prompt: codec.encode(&text),
                                          next: Next::ArgMax(follow), expected: expected.clone(), older: Vec::new(),
                                          label: cue_text.to_string(), occurrence: occurrence_of(&cue["newest"], cue_text) });
                }
                if wanted("rare_first") {
                    let text = format!("{}{cue_text}", filler.take(FILLER_BYTES));
                    push(&mut out, Case { class: "rare_first", location: location_of(&cue["newest"]),
                                          prompt: codec.encode(&text), next: Next::ArgMax(1), expected,
                                          older: Vec::new(), label: cue_text.to_string(),
                                          occurrence: occurrence_of(&cue["newest"], cue_text) });
                }
            }
            ("rare", "overwritten_fact") if wanted("overwrite") => {
                // The key alone after other text: every copy of the key ties, the newest value must win.
                let versions: Vec<&str> = cue["versions"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
                let older = versions.iter().take(versions.len().saturating_sub(1)).map(|v| v.as_bytes().to_vec()).collect();
                let text = format!("{}{cue_text}", filler.take(FILLER_BYTES));
                push(&mut out, Case { class: "overwrite", location: location_of(&cue["newest"]), prompt: codec.encode(&text),
                                      next: Next::ArgMax(follow), expected, older, label: cue_text.to_string(),
                                      occurrence: occurrence_of(&cue["newest"], cue_text) });
            }
            _ => {}
        }
    }
    // normal and common: occurrences reproduced from their own preceding bytes; and the bare cue, one token.
    for (class, first_class) in [("normal", "normal_first"), ("common", "common_first")] {
        let of_class: Vec<&Value> = cues.iter().filter(|c| c["class"] == class).collect();
        let deepest = of_class.iter().map(|c| c["samples"].as_array().unwrap().len()).max().unwrap_or(0);
        if wanted(class) {
            for k in 0..deepest {
                for cue in &of_class {
                    let Some(sample) = cue["samples"].as_array().unwrap().get(k) else { continue };
                    let text = format!("{}{}{}", filler.take(FILLER_BYTES), context_of(sample), cue["cue"].as_str().unwrap());
                    push(&mut out, Case { class, location: location_of(sample), prompt: codec.encode(&text),
                                          next: Next::ArgMax(follow),
                                          expected: hex_decode(sample["continuation_hex"].as_str().unwrap()),
                                          older: Vec::new(), label: cue["cue"].as_str().unwrap().to_string(),
                                          occurrence: occurrence_of(sample, cue["cue"].as_str().unwrap()) });
                }
            }
        }
        if wanted(first_class) {
            for round in 0..8 {
                for cue in &of_class {
                    let text = format!("{}{}", filler.take(FILLER_BYTES - 16 * round), cue["cue"].as_str().unwrap());
                    push(&mut out, Case { class: first_class, location: location_of(&cue["newest"]),
                                          prompt: codec.encode(&text), next: Next::ArgMax(1), expected: Vec::new(),
                                          older: Vec::new(), label: cue["cue"].as_str().unwrap().to_string(),
                                          occurrence: None });
                }
            }
        }
    }
    // Text the vault does not hold: `miss` from another generator seed (other words), `fresh` in the vault's
    // own language (same words and phrases, other sentences). Each case commits the text's own next tokens.
    for (class, mut text_source) in [("miss", Fresh::new(OTHER_VOCABULARY_SEED, OTHER_CONTENT_SEED)),
                                     ("fresh", Fresh::new(vault_seed, FRESH_CONTENT_SEED))] {
        if !wanted(class) {
            continue;
        }
        let limit = if class == "miss" { miss_cases } else { per_class };
        let mut made = 0;
        for _ in 0..4 * limit {
            if made == limit {
                break;
            }
            let text = text_source.take(FILLER_BYTES + 400);
            let ids = codec.encode(&text);
            let cut = text.char_indices().map(|(i, _)| i).take_while(|&i| i <= FILLER_BYTES).last().unwrap_or(0);
            let prompt_tokens = codec.encode(&text[..cut]).len().max(1);
            if ids.len() <= prompt_tokens + follow {
                continue;
            }
            made += 1;
            push(&mut out, Case { class, location: "none", prompt: ids[..prompt_tokens].to_vec(),
                                  next: Next::Given(ids[prompt_tokens..prompt_tokens + follow].to_vec()),
                                  expected: Vec::new(), older: Vec::new(), label: String::new(), occurrence: None });
        }
    }
    out
}

/// The fixed logits: `LOGIT_SD` times an Irwin-Hall normal (the sum of 12 uniforms minus 6, each uniform the top
/// 53 bits of a SplitMix64 draw seeded `LOGITS_SEED`), then two ids drawn from the same stream set to
/// `HIGH_LOGITS`.
fn fixed_logits(len: usize) -> (Vec<f32>, [u32; 2]) {
    let mut rng = SplitMix64::new(LOGITS_SEED);
    let mut uniform = || (rng.next() >> 11) as f64 / (1u64 << 53) as f64;
    let mut logits: Vec<f32> = (0..len).map(|_| {
        let sum: f64 = (0..12).map(|_| uniform()).sum();
        ((sum - 6.0) * LOGIT_SD) as f32
    }).collect();
    let mut rng = SplitMix64::new(LOGITS_SEED ^ 0xFF);
    let high = [rng.below(len as u64) as u32, rng.below(len as u64) as u32];
    for (&id, &value) in high.iter().zip(&HIGH_LOGITS) {
        logits[id as usize] = value;
    }
    (logits, high)
}

fn argmax(logits: &[f32]) -> u32 {
    let mut best = 0usize;
    for (i, &x) in logits.iter().enumerate() {
        if x > logits[best] {
            best = i;
        }
    }
    best as u32
}

/// The thread's CPU time in microseconds (`CLOCK_THREAD_CPUTIME_ID`): unlike the wall clock it does not count
/// the time other processes held this core.
fn thread_cpu_us() -> f64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid, writable timespec and CLOCK_THREAD_CPUTIME_ID is a clock every Linux has.
    let rc = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    if rc != 0 {
        fail("clock_gettime(CLOCK_THREAD_CPUTIME_ID) failed".into());
    }
    ts.tv_sec as f64 * 1e6 + ts.tv_nsec as f64 / 1e3
}

/// This thread's major page faults so far (`getrusage(RUSAGE_THREAD)`): a page of the vault that was not in
/// memory (read back from swap or disk) during a token. None where there is no per-thread rusage.
#[cfg(target_os = "linux")]
fn thread_major_faults() -> Option<u64> {
    // SAFETY: an all-zero rusage is a valid value of this plain C struct.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `usage` is a valid, writable rusage and RUSAGE_THREAD is a valid target on Linux.
    if unsafe { libc::getrusage(libc::RUSAGE_THREAD, &mut usage) } != 0 {
        fail("getrusage(RUSAGE_THREAD) failed".into());
    }
    Some(usage.ru_majflt as u64)
}

#[cfg(not(target_os = "linux"))]
fn thread_major_faults() -> Option<u64> {
    None
}

/// What the engine asked the index in one token, call by call (the reader's `LookupStats` adds every call of a
/// lookup together; this splits them without touching the reader).
#[derive(Clone, Copy)]
struct CallSplit {
    /// `anchor_hits` calls (the probes of the segments and the tail scan) and their wall time.
    anchor_calls: u32,
    anchor_us: f64,
    /// Pages opened by `anchor_hits` calls that returned no occurrence, and by those that returned at least one.
    anchor_opens_none_found: u32,
    anchor_opens_some_found: u32,
    anchor_page_hits: u32,
    /// `turn_bytes` calls (the engine's backward reads and continuation reads) and their wall time and pages.
    read_calls: u32,
    read_us: f64,
    read_opens: u32,
    read_page_hits: u32,
    /// The anchor of the `anchor_hits` call that opened the most pages, its opens and the occurrences it returned.
    worst_anchor: [u8; 64],
    worst_anchor_len: u8,
    worst_anchor_opens: u32,
    worst_anchor_found: u32,
    /// Every field of the reader's `LookupStats` added up over the token's calls (an engine whose `Step` sums
    /// only some of the fields still gives the measurement the whole split of the page opens).
    index: LookupStats,
}

/// `total += s`, every field of `LookupStats`.
fn add_stats(total: &mut LookupStats, s: &LookupStats) {
    total.hits_examined += s.hits_examined;
    total.page_opens += s.page_opens;
    total.page_hits += s.page_hits;
    total.probes += s.probes;
    total.segments_probed += s.segments_probed;
    total.tail_bytes_scanned += s.tail_bytes_scanned;
    total.range_opens_miss += s.range_opens_miss;
    total.range_opens_found += s.range_opens_found;
    total.verify_opens_before_anchor += s.verify_opens_before_anchor;
    total.verify_opens_past_depth += s.verify_opens_past_depth;
    total.bytes_opens += s.bytes_opens;
    total.plans_one_probe += s.plans_one_probe;
    total.plans_shifts += s.plans_shifts;
    total.plans_none += s.plans_none;
    total.plans_back_window += s.plans_back_window;
    total.segments_empty_without_pages += s.segments_empty_without_pages;
    total.key_compares += s.key_compares;
    total.candidates_checked += s.candidates_checked;
    total.pages_read_in_place += s.pages_read_in_place;
    total.tails_by_index += s.tails_by_index;
}

impl Default for CallSplit {
    fn default() -> Self {
        Self { anchor_calls: 0, anchor_us: 0.0, anchor_opens_none_found: 0, anchor_opens_some_found: 0,
               anchor_page_hits: 0, read_calls: 0, read_us: 0.0, read_opens: 0, read_page_hits: 0,
               worst_anchor: [0; 64], worst_anchor_len: 0, worst_anchor_opens: 0, worst_anchor_found: 0,
               index: LookupStats::default() }
    }
}

/// The reader, with every call of the engine counted and timed into a shared `CallSplit`.
struct CountingText {
    inner: Reader,
    split: Arc<std::sync::Mutex<CallSplit>>,
    /// The tail-index mode the run asks for (`TAIL_MODE_*`); `applied` is the one the reader has.
    tail_mode: Arc<AtomicU8>,
    applied: u8,
}

/// `CountingText::tail_mode`: keep the reader's default, scan the tail, answer it through its derived index.
const TAIL_MODE_DEFAULT: u8 = 0;
const TAIL_MODE_OFF: u8 = 1;
const TAIL_MODE_ATTACH: u8 = 2;

impl CountingText {
    /// Gives the reader the tail-index mode the run asks for, when it changed (one relaxed load a call).
    fn apply_tail_mode(&mut self) {
        let want = self.tail_mode.load(Ordering::Relaxed);
        if want != self.applied {
            match want {
                TAIL_MODE_OFF => self.inner.set_tail_index(TailIndexMode::Off),
                TAIL_MODE_ATTACH => self.inner.set_tail_index(TailIndexMode::Attach),
                _ => {}
            }
            self.applied = want;
        }
    }
}

impl neon_decode::index::ExactText for CountingText {
    fn anchor_hits(&mut self, scopes: &[u64], anchor: &[u8], max_hits: usize, out: &mut Vec<AnchorHit>)
        -> Result<LookupStats, IndexError> {
        self.apply_tail_mode();
        let t0 = Instant::now();
        let r = self.inner.anchor_hits(scopes, anchor, max_hits, out);
        let us = t0.elapsed().as_secs_f64() * 1e6;
        if let Ok(stats) = &r {
            let mut s = self.split.lock().unwrap();
            s.anchor_calls += 1;
            s.anchor_us += us;
            if out.is_empty() {
                s.anchor_opens_none_found += stats.page_opens;
            } else {
                s.anchor_opens_some_found += stats.page_opens;
            }
            s.anchor_page_hits += stats.page_hits;
            add_stats(&mut s.index, stats);
            if s.anchor_calls == 1 || stats.page_opens > s.worst_anchor_opens {
                let n = anchor.len().min(64);
                s.worst_anchor[..n].copy_from_slice(&anchor[..n]);
                s.worst_anchor_len = n as u8;
                s.worst_anchor_opens = stats.page_opens;
                s.worst_anchor_found = out.len() as u32;
            }
        }
        r
    }

    fn turn_bytes(&mut self, hit: &AnchorHit, from: u32, len: u32, out: &mut Vec<u8>)
        -> Result<LookupStats, IndexError> {
        self.apply_tail_mode();
        let t0 = Instant::now();
        let r = self.inner.turn_bytes(hit, from, len, out);
        let us = t0.elapsed().as_secs_f64() * 1e6;
        if let Ok(stats) = &r {
            let mut s = self.split.lock().unwrap();
            s.read_calls += 1;
            s.read_us += us;
            s.read_opens += stats.page_opens;
            s.read_page_hits += stats.page_hits;
            add_stats(&mut s.index, stats);
        }
        r
    }

    fn max_stride(&self, scopes: &[u64]) -> u32 { self.inner.max_stride(scopes) }
}

/// The wrapper's own cost per index call (two clock reads, one lock, the additions), measured once.
fn call_split_overhead_ns() -> f64 {
    let split = std::sync::Mutex::new(CallSplit::default());
    let n = 200_000u32;
    let t0 = Instant::now();
    for i in 0..n {
        let t = Instant::now();
        let us = std::hint::black_box(t.elapsed().as_secs_f64() * 1e6);
        let mut s = split.lock().unwrap();
        s.read_calls += 1;
        s.read_us += us;
        s.read_opens += std::hint::black_box(i & 1);
    }
    std::hint::black_box(split.lock().unwrap().read_calls);
    t0.elapsed().as_secs_f64() * 1e9 / f64::from(n)
}

/// One measured token.
#[derive(Clone, Copy)]
struct Token {
    /// The case's index in the run's case list, and the token's index in its case.
    case: u32,
    k: u16,
    first: bool,
    step: Step,
    total_us: f64,
    /// Thread CPU time of the same commit + mix.
    total_cpu_us: f64,
    /// Major page faults of this thread during the commit + mix (None: not counted on this system).
    major_faults: Option<u32>,
    calls: CallSplit,
    answer: Answer,
}

/// What one token's step answered, as FNV-1a digests, to compare two runs of the same token: every field the
/// lookup and the mix give except the costs and the index's own counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Answer {
    /// The examined hits in order: scope, turn id, offset, turn length, stream offset.
    hits: u64,
    /// The examined hits' `source` and `turn_rel_start` (the implementation's own handles, opaque to a caller).
    hit_sources: u64,
    /// The tied hits in order and their matched lengths.
    tied: u64,
    /// p_csm: token ids and weights (f64 bits).
    distribution: u64,
    /// Outcome, window length, hit counts, mappings, L_max, lam (f64 bits), top token.
    step: u64,
    /// The token that followed (the arg-max of the mixed logits, or the given token).
    followed: u32,
}

struct Fnv(u64);

impl Fnv {
    fn new() -> Self { Fnv(0xcbf2_9ce4_8422_2325) }
    fn add(&mut self, x: u64) {
        for b in x.to_le_bytes() {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

fn answer_of(engine: &Engine, step: &Step, followed: u32) -> Answer {
    let lookup = engine.last_lookup();
    let (mut hits, mut sources, mut tied, mut distribution, mut fields) = (Fnv::new(), Fnv::new(), Fnv::new(), Fnv::new(), Fnv::new());
    for h in lookup.examined() {
        for x in [h.scope, h.turn_id, u64::from(h.off), u64::from(h.turn_len), h.global_off] {
            hits.add(x);
        }
        sources.add(u64::from(h.source));
        sources.add(u64::from(h.turn_rel_start));
    }
    hits.add(lookup.examined().len() as u64);
    for t in lookup.tied() {
        for x in [t.hit.scope, t.hit.turn_id, u64::from(t.hit.off), u64::from(t.hit.turn_len), t.hit.global_off,
                  u64::from(t.matched_len)] {
            tied.add(x);
        }
    }
    tied.add(lookup.tied().len() as u64);
    for &(id, p) in engine.last_distribution() {
        distribution.add(u64::from(id));
        distribution.add(p.to_bits());
    }
    for b in format!("{:?}", step.outcome).bytes() {
        fields.add(u64::from(b));
    }
    for x in [step.window_len, step.hits_examined, step.hits_continuing, step.hits_tied, step.hits_mapped,
              step.canonical_mappings, step.trie_mappings, step.l_max] {
        fields.add(u64::from(x));
    }
    fields.add(step.lam.to_bits());
    fields.add(step.top_token.map_or(u64::MAX, u64::from));
    Answer { hits: hits.0, hit_sources: sources.0, tied: tied.0, distribution: distribution.0, step: fields.0, followed }
}

/// What a case's followed tokens spelled against its ground truth.
#[derive(Default)]
struct Verdict {
    /// Tokens whose bytes still agreed with the expected continuation (counted up to the first disagreement).
    agreeing: usize,
    /// Tokens checked: those that started inside the expected bytes.
    checked: usize,
    mismatch: bool,
    /// Overwrite: the newer value was spelled; an older one was.
    newer: bool,
    older: bool,
    spelled: Vec<u8>,
    /// Why the first token that disagreed did (see `diagnose`).
    cause: Option<&'static str>,
}

/// Why a followed token is not the expected occurrence's next token, from the step's own lookup: the window
/// was cut (`window_short`), the occurrence is not among the `max_hits_examined` newest of the anchor
/// (`beyond_max_hits_examined`) or not found at all (`not_found`), it was examined but not at L_max
/// (`not_at_l_max`), a tie that maps to another token won (`another_tie_won`), or the model's own token kept
/// the arg-max (`model_token_won`, lam too small for the mix to win).
fn diagnose(engine: &Engine, step: &Step, chosen: u32, occurrence: Option<(u64, u32)>, produced: usize) -> &'static str {
    if step.outcome == Outcome::WindowShort {
        return "window_short";
    }
    let Some((turn_id, after_cue)) = occurrence else { return "unknown" };
    let min_len = engine.params().min_len_bytes as u64;
    let anchor_end = u64::from(after_cue) + produced as u64;
    if anchor_end < min_len {
        return "unknown";
    }
    let want = (anchor_end - min_len) as u32;
    let lookup = engine.last_lookup();
    let same = |h: &neon_decode::index::AnchorHit| h.turn_id == turn_id && h.off == want;
    if !lookup.examined().iter().any(same) {
        return if lookup.examined().len() >= engine.params().max_hits_examined as usize {
            "beyond_max_hits_examined"
        } else {
            "not_found"
        };
    }
    if !lookup.tied().iter().any(|t| same(&t.hit)) {
        return "not_at_l_max";
    }
    if engine.last_distribution().iter().any(|&(v, _)| v == chosen) { "another_tie_won" } else { "model_token_won" }
}

#[allow(clippy::too_many_arguments)]
fn run_case(engine: &mut Engine, codec: &Codec, vocab: &Vocab, base: &[f32], logits: &mut Vec<f32>, case: &Case,
            case_index: u32, split: &std::sync::Mutex<CallSplit>, tokens: &mut Vec<Token>) -> Verdict {
    engine.clear_cursor();
    let (last, head) = case.prompt.split_last().unwrap();
    engine.commit_all(head).unwrap_or_else(|e| fail(format!("commit: {e}")));
    let n = match &case.next { Next::ArgMax(n) => *n, Next::Given(ids) => ids.len() };
    let mut previous = *last;
    let mut verdict = Verdict::default();
    for k in 0..n {
        logits.copy_from_slice(base);
        *split.lock().unwrap() = CallSplit::default();
        let f0 = thread_major_faults();
        let c0 = thread_cpu_us();
        let t0 = Instant::now();
        engine.commit(previous).unwrap_or_else(|e| fail(format!("commit: {e}")));
        let step = engine.mix(codec, logits).unwrap_or_else(|e| fail(format!("mix: {e}")));
        let total_us = t0.elapsed().as_secs_f64() * 1e6;
        let total_cpu_us = thread_cpu_us() - c0;
        let major_faults = thread_major_faults().zip(f0).map(|(after, before)| (after - before) as u32);
        let calls = *split.lock().unwrap();
        previous = match &case.next {
            Next::ArgMax(_) => argmax(logits),
            Next::Given(ids) => ids[k],
        };
        let answer = answer_of(engine, &step, previous);
        tokens.push(Token { case: case_index, k: k as u16, first: k == 0, step, total_us, total_cpu_us, major_faults, calls,
                            answer });
        if matches!(case.next, Next::ArgMax(_)) && !case.expected.is_empty() {
            let at = verdict.spelled.len();
            verdict.spelled.extend_from_slice(vocab.token_bytes(previous));
            if at < case.expected.len() {
                verdict.checked += 1;
                let end = verdict.spelled.len().min(case.expected.len());
                if !verdict.mismatch && verdict.spelled[at..end] == case.expected[at..end] {
                    verdict.agreeing += 1;
                } else if !verdict.mismatch {
                    verdict.mismatch = true;
                    verdict.cause = Some(diagnose(engine, &step, previous, case.occurrence, at));
                }
            }
        }
    }
    if case.class == "overwrite" {
        let value_end = case.expected.iter().position(|&b| b == b'\n').unwrap_or(case.expected.len());
        let newest = &case.expected[..value_end];
        verdict.newer = verdict.spelled.starts_with(newest) || newest.starts_with(&verdict.spelled);
        verdict.older = !verdict.newer && case.older.iter().any(|v| verdict.spelled.starts_with(v));
    }
    verdict
}

/// Nearest-rank percentiles and the mean of a sample.
fn summary(mut values: Vec<f64>) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let rank = |p: f64| values[((p / 100.0 * values.len() as f64).ceil() as usize).clamp(1, values.len()) - 1];
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    json!({"p50": round3(rank(50.0)), "p95": round3(rank(95.0)), "p99": round3(rank(99.0)),
           "max": round3(*values.last().unwrap()), "mean": round3(mean)})
}

/// One token's own numbers (the slowest tokens of a cell, and the rows of `--tokens-out`).
fn token_row(cases: &[Case], t: &Token) -> Value {
    let case = &cases[t.case as usize];
    let anchor = &t.calls.worst_anchor[..usize::from(t.calls.worst_anchor_len)];
    let mut row = json!({"case": t.case, "k": t.k, "label": case.label, "class": case.class, "location": case.location,
           "position": if t.first { "first" } else { "following" },
           "lookup_us": round3(t.step.lookup_us), "map_us": round3(t.step.map_us), "mix_us": round3(t.step.mix_us),
           "total_us": round3(t.total_us), "total_cpu_us": round3(t.total_cpu_us), "major_faults": t.major_faults,
           "anchor_calls": t.calls.anchor_calls, "anchor_us": round3(t.calls.anchor_us),
           "anchor_opens_none_found": t.calls.anchor_opens_none_found,
           "anchor_opens_some_found": t.calls.anchor_opens_some_found, "read_calls": t.calls.read_calls,
           "read_us": round3(t.calls.read_us), "read_opens": t.calls.read_opens,
           "hits_examined": t.step.hits_examined, "hits_continuing": t.step.hits_continuing,
           "hits_tied": t.step.hits_tied, "hits_mapped": t.step.hits_mapped, "page_opens": t.step.index.page_opens,
           "page_hits": t.step.index.page_hits, "probes": t.step.index.probes,
           "segments_probed": t.step.index.segments_probed, "tail_bytes_scanned": t.step.index.tail_bytes_scanned,
           "l_max": t.step.l_max, "outcome": format!("{:?}", t.step.outcome)});
    let x = &t.calls.index;
    for (name, value) in [("range_opens_miss", x.range_opens_miss), ("range_opens_found", x.range_opens_found),
                          ("verify_opens_before_anchor", x.verify_opens_before_anchor),
                          ("verify_opens_past_depth", x.verify_opens_past_depth), ("bytes_opens", x.bytes_opens),
                          ("plans_one_probe", x.plans_one_probe), ("plans_shifts", x.plans_shifts),
                          ("plans_none", x.plans_none), ("plans_back_window", x.plans_back_window),
                          ("key_compares", x.key_compares), ("candidates_checked", x.candidates_checked),
                          ("tails_by_index", x.tails_by_index)] {
        row[name] = json!(value);
    }
    // The anchor that cost the most pages, for the tokens that opened many.
    if t.step.index.page_opens >= 1000 {
        row["worst_anchor_hex"] = json!(anchor.iter().map(|b| format!("{b:02x}")).collect::<String>());
        row["worst_anchor_text"] = json!(String::from_utf8_lossy(anchor));
        row["worst_anchor_opens"] = json!(t.calls.worst_anchor_opens);
        row["worst_anchor_found"] = json!(t.calls.worst_anchor_found);
    }
    row
}

fn cells(cases: &[Case], per_case: &[Vec<Token>]) -> Vec<Value> {
    let mut groups: BTreeMap<(&str, &str, &str), Vec<Token>> = BTreeMap::new();
    for (case, tokens) in cases.iter().zip(per_case) {
        for t in tokens {
            let position = if t.first { "first" } else { "following" };
            for location in [case.location, "all"] {
                groups.entry((case.class, location, position)).or_default().push(*t);
            }
        }
    }
    groups.into_iter().map(|((class, location, position), tokens)| {
        let n = tokens.len() as f64;
        let mean = |f: &dyn Fn(&Token) -> f64| round3(tokens.iter().map(f).sum::<f64>() / n);
        let mut outcomes = BTreeMap::new();
        for t in &tokens {
            *outcomes.entry(format!("{:?}", t.step.outcome)).or_insert(0u64) += 1;
        }
        let mut order: Vec<&Token> = tokens.iter().collect();
        order.sort_by(|a, b| b.total_us.partial_cmp(&a.total_us).unwrap());
        let slowest: Vec<Value> = order.into_iter().take(3).map(|t| token_row(cases, t)).collect();
        let faults_known = tokens.iter().all(|t| t.major_faults.is_some());
        let mut cell = json!({
            "class": class, "location": location, "position": position, "count": tokens.len(),
            "lookup_us": summary(tokens.iter().map(|t| t.step.lookup_us).collect()),
            "map_us": summary(tokens.iter().map(|t| t.step.map_us).collect()),
            "mix_us": summary(tokens.iter().map(|t| t.step.mix_us).collect()),
            "total_us": summary(tokens.iter().map(|t| t.total_us).collect()),
            "total_cpu_us": summary(tokens.iter().map(|t| t.total_cpu_us).collect()),
            "tokens_with_major_faults": faults_known.then(|| tokens.iter().filter(|t| t.major_faults > Some(0)).count()),
            "mean_major_faults": faults_known.then(|| mean(&|t| f64::from(t.major_faults.unwrap_or(0)))),
            "total_us_of_tokens_without_major_faults": summary(tokens.iter().filter(|t| t.major_faults == Some(0))
                .map(|t| t.total_us).collect()),
            "total_cpu_us_of_tokens_without_major_faults": summary(tokens.iter().filter(|t| t.major_faults == Some(0))
                .map(|t| t.total_cpu_us).collect()),
            "anchor_hits_us": summary(tokens.iter().map(|t| t.calls.anchor_us).collect()),
            "turn_bytes_us": summary(tokens.iter().map(|t| t.calls.read_us).collect()),
            "mean_anchor_hits_calls": mean(&|t| f64::from(t.calls.anchor_calls)),
            "mean_turn_bytes_calls": mean(&|t| f64::from(t.calls.read_calls)),
            "mean_page_opens_of_anchor_calls_that_found_none": mean(&|t| f64::from(t.calls.anchor_opens_none_found)),
            "mean_page_opens_of_anchor_calls_that_found_some": mean(&|t| f64::from(t.calls.anchor_opens_some_found)),
            "mean_page_opens_of_turn_bytes_reads": mean(&|t| f64::from(t.calls.read_opens)),
            "page_opens": summary(tokens.iter().map(|t| f64::from(t.step.index.page_opens)).collect()),
            "mean_hits_examined": mean(&|t| f64::from(t.step.hits_examined)),
            "mean_hits_continuing": mean(&|t| f64::from(t.step.hits_continuing)),
            "mean_hits_tied": mean(&|t| f64::from(t.step.hits_tied)),
            "mean_hits_mapped": mean(&|t| f64::from(t.step.hits_mapped)),
            "mean_page_opens": mean(&|t| f64::from(t.step.index.page_opens)),
            "mean_page_hits": mean(&|t| f64::from(t.step.index.page_hits)),
            "mean_probes": mean(&|t| f64::from(t.step.index.probes)),
            "mean_segments_probed": mean(&|t| f64::from(t.step.index.segments_probed)),
            "mean_tail_bytes_scanned": mean(&|t| t.step.index.tail_bytes_scanned as f64),
            "mean_lam": mean(&|t| t.step.lam),
            "mean_l_max": mean(&|t| f64::from(t.step.l_max)),
            "share_touching_a_page": round3(tokens.iter().filter(|t| t.step.index.page_opens + t.step.index.page_hits > 0).count() as f64 / n),
            "share_logits_changed": round3(tokens.iter().filter(|t| t.step.outcome == Outcome::Mixed).count() as f64 / n),
            "outcomes": outcomes,
            "lookup_us_of_tokens_without_page_opens": summary(tokens.iter().filter(|t| t.step.index.page_opens == 0)
                .map(|t| t.step.lookup_us).collect()),
            "tokens_without_page_opens": tokens.iter().filter(|t| t.step.index.page_opens == 0).count(),
            "slowest": slowest,
        });
        // The reader's split of its page opens and its plans (`LookupStats`).
        let index_means: [(&str, fn(&LookupStats) -> u32); 14] = [
            ("mean_range_opens_miss", |x| x.range_opens_miss), ("mean_range_opens_found", |x| x.range_opens_found),
            ("mean_verify_opens_before_anchor", |x| x.verify_opens_before_anchor),
            ("mean_verify_opens_past_depth", |x| x.verify_opens_past_depth), ("mean_bytes_opens", |x| x.bytes_opens),
            ("mean_plans_one_probe", |x| x.plans_one_probe), ("mean_plans_shifts", |x| x.plans_shifts),
            ("mean_plans_none", |x| x.plans_none), ("mean_plans_back_window", |x| x.plans_back_window),
            ("mean_segments_empty_without_pages", |x| x.segments_empty_without_pages),
            ("mean_key_compares", |x| x.key_compares), ("mean_candidates_checked", |x| x.candidates_checked),
            ("mean_pages_read_in_place", |x| x.pages_read_in_place),
            ("mean_tails_by_index", |x| x.tails_by_index),
        ];
        for (name, field) in index_means {
            cell[name] = json!(mean(&|t| f64::from(field(&t.calls.index))));
        }
        cell
    }).collect()
}

/// Two runs of the same cases (two tail-index modes, alternated by case in one process), token by token: what
/// differs in every token's answer, and in every case's verdict.
fn compare_modes(cases: &[Case], names: [&str; 2], a: &[Vec<Token>], b: &[Vec<Token>], va: &[Verdict], vb: &[Verdict])
    -> Value {
    let (mut compared, mut identical, mut cases_differing, mut verdicts_differing, mut length_differs) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut by_field: BTreeMap<&str, u64> = BTreeMap::new();
    let mut first = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        let (ta, tb) = (&a[i], &b[i]);
        if ta.len() != tb.len() {
            length_differs += 1;
        }
        let mut case_differs = ta.len() != tb.len();
        for (x, y) in ta.iter().zip(tb) {
            compared += 1;
            let (p, q) = (x.answer, y.answer);
            let fields: Vec<&str> = [("hits", p.hits != q.hits), ("hit_sources", p.hit_sources != q.hit_sources),
                                     ("tied", p.tied != q.tied), ("distribution", p.distribution != q.distribution),
                                     ("step", p.step != q.step), ("followed", p.followed != q.followed)]
                .into_iter().filter(|f| f.1).map(|f| f.0).collect();
            if fields.is_empty() {
                identical += 1;
                continue;
            }
            for &f in &fields {
                *by_field.entry(f).or_default() += 1;
            }
            if !case_differs && first.len() < 20 {
                first.push(json!({"case": i, "class": case.class, "location": case.location, "cue": case.label, "k": x.k,
                                  "fields": fields, "followed": [p.followed, q.followed],
                                  "hits_examined": [x.step.hits_examined, y.step.hits_examined],
                                  "outcome": [format!("{:?}", x.step.outcome), format!("{:?}", y.step.outcome)]}));
            }
            case_differs = true;
        }
        cases_differing += u64::from(case_differs);
        let (p, q) = (&va[i], &vb[i]);
        if p.spelled != q.spelled || p.agreeing != q.agreeing || p.checked != q.checked || p.mismatch != q.mismatch
            || p.cause != q.cause || p.newer != q.newer || p.older != q.older {
            verdicts_differing += 1;
        }
    }
    json!({"modes": names, "tokens_compared": compared, "tokens_identical": identical,
           "tokens_differing_by_field": by_field, "cases": cases.len(), "cases_differing": cases_differing,
           "cases_with_another_token_count": length_differs, "verdicts_differing": verdicts_differing,
           "first_differences": first,
           "how": "every token's answer (the examined hits: scope, turn id, offset, turn length, stream offset; the \
                   hits' source handles; the tied hits and their matched lengths; p_csm ids and weights; the step's \
                   outcome, window, hit counts, mappings, L_max, lam and top token; the followed token) as FNV-1a \
                   digests, compared token by token between the two modes; and every case's verdict"})
}

fn correctness(cases: &[Case], verdicts: &[Verdict]) -> Value {
    let mut by_class: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for (i, case) in cases.iter().enumerate() {
        if case.expected.is_empty() {
            continue;
        }
        for location in [case.location, "all"] {
            by_class.entry((case.class, location)).or_default().push(i);
        }
    }
    let rows: Vec<Value> = by_class.into_iter().map(|((class, location), idx)| {
        let mismatched: Vec<usize> = idx.iter().copied().filter(|&i| verdicts[i].mismatch).collect();
        let examples: Vec<Value> = mismatched.iter().take(6).map(|&i| {
            let (v, e) = (&verdicts[i], &cases[i].expected);
            let d = v.spelled.iter().zip(e.iter()).take_while(|(a, b)| a == b).count();
            let around = |b: &[u8]| String::from_utf8_lossy(&b[d.saturating_sub(24).min(b.len())..(d + 24).min(b.len())]).into_owned();
            json!({"cue": cases[i].label, "agreeing_tokens": v.agreeing, "diverged_at_byte": d, "cause": v.cause,
                   "expected_around": around(e), "spelled_around": around(&v.spelled)})
        }).collect();
        let mut row = json!({
            "class": class, "location": location, "cases": idx.len(), "mismatched_cases": mismatched.len(),
            "first_token_wrong": idx.iter().filter(|&&i| verdicts[i].mismatch && verdicts[i].agreeing == 0).count(),
            "tokens_checked": idx.iter().map(|&i| verdicts[i].checked).sum::<usize>(),
            "tokens_agreeing": idx.iter().map(|&i| verdicts[i].agreeing).sum::<usize>(),
            "mismatch_examples": examples,
        });
        let mut causes: BTreeMap<&str, usize> = BTreeMap::new();
        for &i in &mismatched {
            *causes.entry(verdicts[i].cause.unwrap_or("unknown")).or_default() += 1;
        }
        row["causes_of_the_first_disagreement"] = json!(causes);
        if class == "overwrite" {
            row["newer_value_won"] = json!(idx.iter().filter(|&&i| verdicts[i].newer).count());
            row["older_value_won"] = json!(idx.iter().filter(|&&i| verdicts[i].older).count());
        }
        row
    }).collect();
    Value::Array(rows)
}

fn load_average() -> Value {
    let text = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let f: Vec<f64> = text.split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
    json!(f)
}

/// This process's minor and major page faults so far (fields 10 and 12 of /proc/self/stat); None without /proc.
fn page_faults() -> Option<(u64, u64)> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let after_name = stat.rsplit_once(')').map_or("", |(_, rest)| rest);
    let fields: Vec<u64> = after_name.split_whitespace().map(|f| f.parse().unwrap_or(0)).collect();
    Some((*fields.get(7)?, *fields.get(9)?))
}

/// The major page faults between two readings of `page_faults`.
fn major_between(before: Option<(u64, u64)>, after: Option<(u64, u64)>) -> Option<u64> {
    before.zip(after).map(|(b, a)| a.1 - b.1)
}

/// The minor page faults between two readings of `page_faults`.
fn minor_between(before: Option<(u64, u64)>, after: Option<(u64, u64)>) -> Option<u64> {
    before.zip(after).map(|(b, a)| a.0 - b.0)
}

/// Reads one byte of every 4 KiB of the mappings, so the files are in memory when a configuration starts (as
/// the sealed memfds of a decoding process are); returns the milliseconds it took and the major faults it met.
fn touch_mappings(maps: &[Arc<Mapping>]) -> (f64, Option<u64>) {
    let before = page_faults();
    let t0 = Instant::now();
    let mut sum = 0u64;
    for map in maps {
        for chunk in map.bytes().chunks(4096) {
            sum = sum.wrapping_add(u64::from(chunk[0]));
        }
    }
    std::hint::black_box(sum);
    (t0.elapsed().as_secs_f64() * 1e3, major_between(before, page_faults()))
}

fn cpu_model() -> String {
    std::fs::read_to_string("/proc/cpuinfo").ok()
        .and_then(|t| t.lines().find(|l| l.starts_with("model name")).map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string()))
        .unwrap_or_else(|| "unknown".into())
}

fn file_sha256(path: &Path) -> String {
    neon_decode::sha256(&std::fs::read(path).unwrap_or_else(|e| fail(format!("{}: {e}", path.display()))))
}

/// Where the mapped bytes live: a sealed memfd holding a copy of the file (as a decoding process receives its
/// index files: the bytes stay in memory), or the vault's file itself (the OS page cache may drop and re-read it).
#[derive(Clone, Copy, PartialEq)]
enum Backing {
    Memfd,
    File,
}

/// A sealed memfd (F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_WRITE | F_SEAL_SEAL) holding a copy of `path`.
#[cfg(target_os = "linux")]
fn sealed_memfd_copy(path: &Path, name: &str) -> std::fs::File {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let cname = std::ffi::CString::new(name.replace('/', "_")).unwrap();
    // SAFETY: `cname` is a NUL-terminated string that lives across the call; the flags are valid memfd flags.
    let fd = unsafe { libc::memfd_create(cname.as_ptr(), libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING) };
    if fd < 0 {
        fail(format!("memfd_create {name}: {}", std::io::Error::last_os_error()));
    }
    // SAFETY: `fd` was just returned by memfd_create and nothing else owns it.
    let mut memfd = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    let mut source = std::fs::File::open(path).unwrap_or_else(|e| fail(format!("{name}: {e}")));
    std::io::copy(&mut source, &mut memfd).unwrap_or_else(|e| fail(format!("{name}: copy into a memfd: {e}")));
    let seals = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_WRITE | libc::F_SEAL_SEAL;
    // SAFETY: the descriptor is live and was made with MFD_ALLOW_SEALING; no writable mapping of it exists.
    if unsafe { libc::fcntl(memfd.as_raw_fd(), libc::F_ADD_SEALS, seals) } != 0 {
        fail(format!("{name}: F_ADD_SEALS: {}", std::io::Error::last_os_error()));
    }
    memfd
}

/// The descriptor of one file as the run holds it, and how: a sealed memfd (Linux, `--backing memfd`) or the
/// file itself, mapped read-only (`--backing file`, and every other system).
fn hold_file(path: &Path, name: &str, backing: Backing) -> (std::fs::File, &'static str) {
    #[cfg(target_os = "linux")]
    if backing == Backing::Memfd {
        return (sealed_memfd_copy(path, name), "sealed_memfd");
    }
    let _ = backing;
    (std::fs::File::open(path).unwrap_or_else(|e| fail(format!("{name}: {e}"))), "mapped_file")
}

/// RssAnon, RssFile and RssShmem of this process now, in KiB.
fn rss_parts_kib() -> Value {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |key: &str| status.lines().find(|l| l.starts_with(key))
        .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok());
    json!({"rss_anon_kib": field("RssAnon:"), "rss_file_kib": field("RssFile:"), "rss_shmem_kib": field("RssShmem:"),
           "vm_rss_kib": field("VmRSS:"), "vm_hwm_kib": field("VmHWM:")})
}

/// The files of one arm: the parts of a codec (`lz4`, `zstd`) or the dense pairs (`dense`, from
/// `dense/manifest.json`), and the tail; the arm `tail` is the tail alone (what its scan costs).
fn arm_files(dir: &Path, manifest: &Value, codec: &str) -> Vec<Value> {
    let mut files: Vec<Value> = Vec::new();
    if codec == "tail" {
        // The tail alone.
    } else if codec == "dense" {
        let bytes = std::fs::read(dir.join("dense/manifest.json"))
            .unwrap_or_else(|e| fail(format!("dense/manifest.json (run derive-dense first): {e}")));
        let dense: Value = serde_json::from_slice(&bytes).unwrap_or_else(|e| fail(format!("dense/manifest.json: {e}")));
        files.extend(dense["files"].as_array().unwrap().iter().cloned());
    } else {
        files.extend(manifest["files"].as_array().unwrap().iter()
            .filter(|f| f["kind"] != "tail" && f["codec"].as_str() == Some(codec)).cloned());
    }
    files.extend(manifest["files"].as_array().unwrap().iter().filter(|f| f["kind"] == "tail").cloned());
    files
}

/// Maps and validates every file of one arm and the tail as a decoding process attaches them, timed per file.
fn attach(dir: &Path, manifest: &Value, codec: &str, cache: Arc<PageCache>, backing: Backing)
    -> (Arc<Generation>, Vec<Arc<Mapping>>, Value) {
    let faults_before = page_faults();
    let mut files_held = "mapped_file";
    let mut maps = Vec::new();
    let mut entries = Vec::new();
    let mut per_file = Vec::new();
    let mut tail_cost = None;
    let (mut copy_ms, mut map_ms, mut open_ms, mut sha_ms) = (0.0, 0.0, 0.0, 0.0);
    let started = Instant::now();
    for file in arm_files(dir, manifest, codec) {
        let kind = match file["kind"].as_str() {
            Some("tail") => FileKind::Tail,
            Some("text") => FileKind::Text,
            _ => FileKind::Segment,
        };
        let name = file["path"].as_str().unwrap();
        let t00 = Instant::now();
        let (handle, held) = hold_file(&dir.join(name), name, backing);
        files_held = held;
        let t0 = Instant::now();
        let map = Arc::new(Mapping::map_file(&handle, file["bytes"].as_u64().unwrap() as usize)
            .unwrap_or_else(|e| fail(format!("{name}: {e}"))));
        drop(handle);
        let t1 = Instant::now();
        copy_ms += (t0 - t00).as_secs_f64() * 1e3;
        maps.push(map.clone());
        let opened = OpenedFile::open(kind, map.clone()).unwrap_or_else(|e| fail(format!("{name}: {e}")));
        let t2 = Instant::now();
        let sha = neon_decode::sha256(map.bytes());
        let t3 = Instant::now();
        if sha != file["sha256"].as_str().unwrap() {
            fail(format!("{name}: SHA-256 differs from the manifest"));
        }
        let (m, o, s) = ((t1 - t0).as_secs_f64() * 1e3, (t2 - t1).as_secs_f64() * 1e3, (t3 - t2).as_secs_f64() * 1e3);
        map_ms += m;
        open_ms += o;
        sha_ms += s;
        per_file.push(json!({"file": name, "bytes": file["bytes"], "copy_into_memfd_ms": round3((t0 - t00).as_secs_f64() * 1e3),
                             "map_ms": round3(m), "open_validate_ms": round3(o), "sha256_ms": round3(s)}));
        if let OpenedFile::Tail(tail) = &opened {
            tail_cost = Some((per_file.len() - 1, map.clone(), tail.derived_bytes()));
        }
        let base = u64::from_str_radix(file["base"].as_str().unwrap(), 16).unwrap();
        entries.push(GenerationEntry { scope: SCOPE, base, file: opened });
    }
    let t0 = Instant::now();
    let generation = Arc::new(Generation::build(entries, cache).unwrap_or_else(|e| fail(format!("generation: {e}"))));
    let build_ms = t0.elapsed().as_secs_f64() * 1e3;
    let report = json!({
        "codec": codec, "files": per_file.len(), "mapped_bytes": generation.mapped_bytes(),
        "backing": if backing == Backing::Memfd { "memfd" } else { "file" },
        "copy_into_memfd_ms": round3(copy_ms), "map_ms": round3(map_ms), "open_validate_ms": round3(open_ms), "sha256_ms": round3(sha_ms),
        "generation_build_ms": round3(build_ms), "total_ms": round3(started.elapsed().as_secs_f64() * 1e3),
        "attach_ms": round3(map_ms + open_ms + sha_ms + build_ms),
        "dense_manifest_sha256": if codec == "dense" {
            json!(neon_decode::sha256(&std::fs::read(dir.join("dense/manifest.json")).unwrap_or_default()))
        } else {
            Value::Null
        },
        "major_page_faults": major_between(faults_before, page_faults()),
        "files_held": files_held,
        "per_file": per_file,
        "rss_after": rss_parts_kib(),
        "note": "open_validate = OpenedFile::open (header, lengths, padding, tables, digest 1..13 and 14a-c, Section 9); \
                 sha256 = SHA-256 over the mapping, as the host computes it; backing memfd = each file copied into a \
                 sealed memfd first (copy_into_memfd_ms, not part of the attach: a decoding process receives its \
                 memfds), then \
                 mapped as a received descriptor is; total_ms includes the copy; major_page_faults counts the reads \
                 from disk",
    });
    // Measured after the attach's own timings, so that `total_ms` holds the attach alone.
    let mut report = report;
    if let Some((i, map, derived)) = tail_cost {
        report["per_file"][i]["tail_index"] = tail_index_cost(&map, derived);
    }
    (generation, maps, report)
}

/// What the derived tail index costs once at attach: the tail opened 3 times without it and 3 times with it
/// (each dropped at once), on one thread; the bytes it holds; the growth of RssAnon over the first indexed open.
fn tail_index_cost(map: &Arc<Mapping>, derived_bytes: u64) -> Value {
    let anon = || std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines()
        .find(|l| l.starts_with("RssAnon:")).and_then(|l| l.split_whitespace().nth(1)?.parse::<i64>().ok()));
    let (mut without, mut with, mut cpu_without, mut cpu_with, mut growth) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), None);
    for i in 0..3 {
        let (c0, t0) = (thread_cpu_us(), Instant::now());
        let plain = OpenedFile::open_with(FileKind::Tail, map.clone(), None).unwrap_or_else(|e| fail(format!("tail: {e}")));
        without.push(round3(t0.elapsed().as_secs_f64() * 1e3));
        cpu_without.push(round3((thread_cpu_us() - c0) / 1e3));
        drop(plain);
        let before = anon();
        let (c0, t0) = (thread_cpu_us(), Instant::now());
        let indexed = OpenedFile::open(FileKind::Tail, map.clone()).unwrap_or_else(|e| fail(format!("tail: {e}")));
        with.push(round3(t0.elapsed().as_secs_f64() * 1e3));
        cpu_with.push(round3((thread_cpu_us() - c0) / 1e3));
        if i == 0 {
            growth = before.zip(anon()).map(|(b, a)| a - b);
        }
        drop(indexed);
    }
    let median = |v: &[f64]| { let mut s = v.to_vec(); s.sort_by(|a, b| a.partial_cmp(b).unwrap()); s[s.len() / 2] };
    json!({"derived_bytes": derived_bytes, "index_from_stream_bytes": TAIL_INDEX_MIN_STREAM_BYTES,
           "open_without_index_ms": without, "open_with_index_ms": with,
           "open_without_index_cpu_ms": cpu_without, "open_with_index_cpu_ms": cpu_with,
           "build_cpu_ms_median": round3(median(&cpu_with) - median(&cpu_without)),
           "build_ms_median": round3(median(&with) - median(&without)),
           "rss_anon_growth_kib_first_open": growth,
           "how": "OpenedFile::open_with(Tail, map, None) (no derived index) and OpenedFile::open(Tail, map) (the \
                   derived index built from the stream), 3 times each, alternated; the build = the difference of \
                   the medians"})
}

/// A cache state: `cold` empties the opened-page cache before the first token of every case; `warm` runs the
/// case list once to fill it and measures a second pass.
struct CacheState {
    name: String,
    pages: usize,
    warm: bool,
}

fn parse_cache_states(list: &str) -> Vec<CacheState> {
    list.split(',').map(|s| {
        let (warm, pages) = if let Some(p) = s.strip_prefix("warm") { (true, p) } else if let Some(p) = s.strip_prefix("cold") {
            (false, p)
        } else {
            fail(format!("--caches {s}: coldN or warmN"))
        };
        CacheState { name: s.to_string(), pages: pages.parse().unwrap_or_else(|_| fail(format!("--caches {s}"))), warm }
    }).collect()
}

pub fn run(args: &Args) {
    let dir = args.path("--dir");
    let out = args.path("--out");
    let manifest_bytes = std::fs::read(dir.join("manifest.json")).unwrap_or_else(|e| fail(format!("manifest: {e}")));
    let manifest: Value = serde_json::from_slice(&manifest_bytes).unwrap_or_else(|e| fail(format!("manifest: {e}")));
    let per_class = args.number("--per-class", 100) as usize;
    let follow = args.number("--follow", 32) as usize;
    let repeats = args.number("--repeats", 1);
    let codecs: Vec<String> = args.value("--codecs").unwrap_or("lz4").split(',').map(String::from).collect();
    let caches = parse_cache_states(args.value("--caches").unwrap_or("cold1024,cold4096,warm4096"));
    let sweep: Vec<u32> = args.value("--max-hits").unwrap_or("256").split(',')
        .map(|x| x.parse().unwrap_or_else(|_| fail(format!("--max-hits {x}")))).collect();
    // Read one byte of every 4 KiB of the arm's files before every case (outside the measured tokens), so the
    // kernel keeps them in memory as a decoding process's memfds stay; --no-retouch turns it off.
    let no_retouch = args.flag("--no-retouch");
    let backing = match args.value("--backing").unwrap_or("memfd") {
        "memfd" => Backing::Memfd,
        "file" => Backing::File,
        other => fail(format!("--backing {other}: memfd or file")),
    };
    let classes: Vec<String> = args.value("--classes").map(|v| v.split(',').map(String::from).collect()).unwrap_or_default();
    // The tail-index modes: none given keeps the reader's default; two given alternate by case in one process
    // (case i runs them in the order rotated by i), each case cold or warm as its state says.
    let tail_modes: Vec<(&str, u8)> = match args.value("--tail-index") {
        None => vec![("default", TAIL_MODE_DEFAULT)],
        Some(list) => list.split(',').map(|m| match m {
            "off" => ("off", TAIL_MODE_OFF),
            "attach" => ("attach", TAIL_MODE_ATTACH),
            other => fail(format!("--tail-index {other}: off, attach or off,attach")),
        }).collect(),
    };
    if tail_modes.len() > 2 {
        fail("--tail-index: at most two modes".into());
    }
    let started = Instant::now();
    let process = json!({
        "label": args.value("--label").unwrap_or(""),
        // The cargo profile: as given, else the name of the folder that holds the binary's `examples/`.
        "profile": args.value("--profile-label").map(String::from).unwrap_or_else(|| std::env::current_exe().ok()
            .and_then(|p| p.parent()?.parent()?.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "unnamed".into())),
        "features": {"lean": cfg!(feature = "lean"), "index-zstd": cfg!(all(feature = "index-zstd", target_os = "linux"))},
        "binary_sha256": std::env::current_exe().map(|p| file_sha256(&p)).unwrap_or_default(),
        "cpu_model": cpu_model(), "threads": 1, "backing": args.value("--backing").unwrap_or("memfd"),
        "files_held": if cfg!(target_os = "linux") && backing == Backing::Memfd { "sealed_memfd" } else { "mapped_file" },
        "reader_version": args.value("--reader-version").unwrap_or(""),
        "commit": "none: the package tree is not a git checkout", "vault": {"name": "<vault>", "manifest_sha256": neon_decode::sha256(&manifest_bytes)},
        "load_average_at_start": load_average(),
    });

    // The token codec and its table, built once.
    let t0 = Instant::now();
    let (codec, tokenizer_report) = match args.value("--tokenizer") {
        #[cfg(feature = "lean")]
        Some(path) => {
            let bytes = std::fs::read(path).unwrap_or_else(|e| fail(format!("--tokenizer: {e}")));
            let tokenizer = neon_decode::lean::Tokenizer::load(&bytes).unwrap_or_else(|e| fail(format!("tokenizer: {e}")));
            let name = Path::new(path).file_name().unwrap().to_string_lossy().into_owned();
            (Codec::Lean(tokenizer), json!({"kind": "lean", "file": name, "sha256": neon_decode::sha256(&bytes)}))
        }
        #[cfg(not(feature = "lean"))]
        Some(_) => fail("--tokenizer needs the feature lean".into()),
        None => (Codec::Bytes, json!({"kind": "bytes", "note": "no --tokenizer: the byte codec (id = byte), NOT the real vocabulary"})),
    };
    let tokenizer_load_ms = t0.elapsed().as_secs_f64() * 1e3;
    let t0 = Instant::now();
    let vocab = Arc::new(match &codec {
        #[cfg(feature = "lean")]
        Codec::Lean(tokenizer) => Vocab::from_lean(tokenizer, tokenizer_report["file"].as_str().unwrap())
            .unwrap_or_else(|e| fail(format!("vocab: {e}"))),
        Codec::Bytes => Vocab::bytes_codec(),
    });
    let vocab_build_ms = t0.elapsed().as_secs_f64() * 1e3;
    let (base_logits, high) = fixed_logits(vocab.len());
    let t0 = Instant::now();
    let rare_cases = args.number("--rare", 400) as usize;
    let miss_cases = args.number("--miss", 100) as usize;
    let limits = Limits { per_class, rare: rare_cases, miss: miss_cases,
                          first: args.value("--first").map(|_| args.number("--first", 0) as usize),
                          common: args.value("--common").map(|_| args.number("--common", 0) as usize) };
    let cases = cases(&manifest, &codec, &limits, follow, &classes);
    let cases_ms = t0.elapsed().as_secs_f64() * 1e3;
    let mut class_counts: BTreeMap<String, usize> = BTreeMap::new();
    for c in &cases {
        *class_counts.entry(format!("{}/{}", c.class, c.location)).or_default() += 1;
    }
    println!("run: {} cases {:?}, vocabulary {} ids (built in {vocab_build_ms:.1} ms), codecs {codecs:?}, caches {:?}, max_hits {sweep:?}",
             cases.len(), class_counts, vocab.len(), caches.iter().map(|c| c.name.as_str()).collect::<Vec<_>>());

    // Every measured token as one JSON line (for finding out why a number is slow), appended.
    let mut tokens_out = args.value("--tokens-out").map(|path| std::io::BufWriter::new(
        std::fs::OpenOptions::new().create(true).append(true).open(path)
            .unwrap_or_else(|e| fail(format!("--tokens-out {path}: {e}")))));
    let mut attaches = Vec::new();
    let mut configurations = Vec::new();
    let mut reader_tuning = String::new();
    let mut comparisons = Vec::new();
    let mut logits = base_logits.clone();
    for codec_name in &codecs {
        let cache = PageCache::new(PageCache::DEFAULT_PAGES);
        let (generation, maps, attach_report) = attach(&dir, &manifest, codec_name, cache.clone(), backing);
        println!("attach {codec_name}: {}", attach_report["total_ms"]);
        attaches.push(attach_report);
        let split = Arc::new(std::sync::Mutex::new(CallSplit::default()));
        let reader = Reader::new(generation.clone());
        reader_tuning = format!("{:?}", reader.tuning());
        let tail_mode = Arc::new(AtomicU8::new(TAIL_MODE_DEFAULT));
        let text = CountingText { inner: reader, split: split.clone(), tail_mode: tail_mode.clone(), applied: TAIL_MODE_DEFAULT };
        let mut engine = Engine::new(Params::default(), vocab.clone(), vec![SCOPE], Box::new(text))
            .unwrap_or_else(|e| fail(format!("engine: {e}")));
        for repeat in 0..repeats {
            for &max_hits in &sweep {
                engine.set_params(&json!({"max_hits_examined": max_hits})).unwrap_or_else(|e| fail(format!("params: {e}")));
                for state in &caches {
                    let (touch_ms, touch_major) = touch_mappings(&maps);
                    let load_start = load_average();
                    let faults_start = page_faults();
                    let t_config = Instant::now();
                    cache.set_capacity_pages(state.pages);
                    cache.close_pages();
                    let mut scratch = Vec::new();
                    let (mut retouch_ms, mut retouch_major) = (0.0, Some(0u64));
                    let mut retouch = |maps: &[Arc<Mapping>]| if !no_retouch {
                        let (ms, major) = touch_mappings(maps);
                        retouch_ms += ms;
                        retouch_major = retouch_major.zip(major).map(|(a, b)| a + b);
                    };
                    let n_modes = tail_modes.len();
                    if state.warm {
                        for case in &cases {
                            for &(_, mode) in &tail_modes {
                                tail_mode.store(mode, Ordering::Relaxed);
                                retouch(&maps);
                                run_case(&mut engine, &codec, &vocab, &base_logits, &mut logits, case, 0, &split, &mut scratch);
                                scratch.clear();
                            }
                        }
                    }
                    let before = cache.stats();
                    let mut runs: Vec<(Vec<Vec<Token>>, Vec<Verdict>)> = (0..n_modes)
                        .map(|_| (Vec::with_capacity(cases.len()), Vec::with_capacity(cases.len()))).collect();
                    for (case_index, case) in cases.iter().enumerate() {
                        for j in 0..n_modes {
                            let m = (j + case_index) % n_modes;
                            tail_mode.store(tail_modes[m].1, Ordering::Relaxed);
                            retouch(&maps);
                            if !state.warm {
                                cache.close_pages();
                            }
                            let mut tokens = Vec::new();
                            let verdict = run_case(&mut engine, &codec, &vocab, &base_logits, &mut logits, case,
                                                   case_index as u32, &split, &mut tokens);
                            runs[m].0.push(tokens);
                            runs[m].1.push(verdict);
                        }
                    }
                    let after = cache.stats();
                    let seconds = t_config.elapsed().as_secs_f64();
                    let faults_end = page_faults();
                    if n_modes == 2 {
                        let comparison = compare_modes(&cases, [tail_modes[0].0, tail_modes[1].0], &runs[0].0, &runs[1].0,
                                                       &runs[0].1, &runs[1].1);
                        println!("compare {codec_name} {} max_hits {max_hits}: {} of {} tokens identical, {} verdicts differ",
                                 state.name, comparison["tokens_identical"], comparison["tokens_compared"],
                                 comparison["verdicts_differing"]);
                        comparisons.push(json!({"codec": codec_name, "cache_state": state.name, "max_hits_examined": max_hits,
                                                "repeat": repeat, "comparison": comparison}));
                    }
                    for (m, (per_case, verdicts)) in runs.iter().enumerate() {
                        let n_tokens: usize = per_case.iter().map(Vec::len).sum();
                        if let Some(file) = tokens_out.as_mut() {
                            use std::io::Write;
                            let config_name = format!("{} {codec_name} {} max_hits {max_hits} repeat {repeat}{}",
                                                      args.value("--label").unwrap_or(""), state.name,
                                                      if tail_modes[m].1 == TAIL_MODE_DEFAULT { String::new() }
                                                      else { format!(" tail_index {}", tail_modes[m].0) });
                            for t in per_case.iter().flatten() {
                                let mut row = token_row(&cases, t);
                                row["config"] = json!(config_name);
                                writeln!(file, "{row}").unwrap_or_else(|e| fail(format!("--tokens-out: {e}")));
                            }
                        }
                        let config = json!({
                            "first_in_process": configurations.is_empty(),
                            "codec": codec_name, "cache_state": state.name, "cache_pages": state.pages, "warm": state.warm,
                            "max_hits_examined": max_hits, "repeat": repeat, "tokens": n_tokens, "seconds": round3(seconds),
                            "load_average_start": load_start, "load_average_end": load_average(),
                            "peak_rss_kib": peak_rss_kib(), "rss_at_end": rss_parts_kib(),
                            "files_touched_before": {"ms": round3(touch_ms), "major_page_faults": touch_major},
                            "files_touched_before_every_case": {"on": !no_retouch, "ms": round3(retouch_ms),
                                                                "major_page_faults": retouch_major},
                            "page_faults_during": {"minor": minor_between(faults_start, faults_end),
                                                   "major": major_between(faults_start, faults_end)},
                            "cache": {"held_pages_end": after.held_pages, "capacity_pages": after.capacity_pages,
                                      "opens": after.opens - before.opens, "hits": after.hits - before.hits,
                                      "evictions": after.evictions - before.evictions},
                            "cells": cells(&cases, per_case), "correctness": correctness(&cases, verdicts),
                        });
                        let mut config = config;
                        config["tail_index"] = json!(tail_modes[m].0);
                        config["modes_alternated_by_case"] = json!(n_modes);
                        let primary = config["cells"].as_array().unwrap().iter()
                            .filter(|c| c["location"] == "all")
                            .map(|c| format!("{}/{} p50 {} p95 {}", c["class"].as_str().unwrap(), &c["position"].as_str().unwrap()[..3],
                                             c["total_us"]["p50"], c["total_us"]["p95"]))
                            .collect::<Vec<_>>().join("; ");
                        println!("config {codec_name} {} max_hits {max_hits} repeat {repeat} tail_index {}: {n_tokens} tokens, {seconds:.1} s, \
                                  load {} -> {}, major faults {:?} (touch {:.0} ms, {touch_major:?}); total_us {primary}",
                                 state.name, tail_modes[m].0, config["load_average_start"], config["load_average_end"],
                                 major_between(faults_start, faults_end), touch_ms);
                        configurations.push(config);
                    }
                }
            }
        }
        drop(engine);
        drop(maps);
        drop(generation);
    }

    if let Some(mut file) = tokens_out.take() {
        use std::io::Write;
        file.flush().unwrap_or_else(|e| fail(format!("--tokens-out: {e}")));
    }
    let mut process = process;
    process["reader_tuning"] = json!(reader_tuning);
    let run_report = json!({
        "process": process,
        "tokenizer": tokenizer_report, "vocabulary_ids": vocab.len(),
        "one_time": {"tokenizer_load_ms": round3(tokenizer_load_ms), "vocab_build_ms": round3(vocab_build_ms),
                     "call_split_overhead_ns_per_index_call": round3(call_split_overhead_ns()),
                     "cases_ms": round3(cases_ms), "attach": attaches},
        "logits": {"len": vocab.len(), "how": format!(
            "x[i] = {LOGIT_SD} * (sum of 12 uniforms - 6), each uniform = (SplitMix64(seed {LOGITS_SEED:#x}).next() >> 11) / 2^53 \
             in id order; then ids {} and {} (drawn by SplitMix64(seed {:#x}).below(len)) set to {} and {}; a fresh copy \
             before every measured token", high[0], high[1], LOGITS_SEED ^ 0xFF, HIGH_LOGITS[0], HIGH_LOGITS[1])},
        "params": Params::default().to_json(), "follow_tokens": follow, "filler_bytes": FILLER_BYTES,
        "cases": class_counts,
        "configurations": configurations,
        "peak_rss_kib": peak_rss_kib(), "load_average_at_end": load_average(),
        "seconds": round3(started.elapsed().as_secs_f64()),
    });
    let mut run_report = run_report;
    if tail_modes.len() == 2 {
        run_report["tail_index_comparisons"] = json!(comparisons);
        run_report["configurations_note"] = json!("with two tail-index modes, each case ran in both, in an order \
            rotated by case: seconds, load, faults, cache counts and the retouch of a configuration are those of both \
            modes together");
    }
    let mut document = if args.flag("--append") && out.exists() {
        serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap_or_else(|e| fail(format!("{}: {e}", out.display())))
    } else {
        json!({"about": "bench_csm8_1m run: the per-token latency of the exact-memory mode csm8_cursor_mix_v2_text over a \
                          1,000,000-turn vault",
               "scope": hex16(SCOPE), "runs": []})
    };
    document["runs"].as_array_mut().unwrap().push(run_report);
    crate::write_file(&PathBuf::from(&out), &serde_json::to_vec_pretty(&document).unwrap());
    println!("run: done in {:.1} s, peak rss {} MiB, results appended to {}", started.elapsed().as_secs_f64(),
             peak_rss_kib().unwrap_or(0) / 1024, out.display());
}
