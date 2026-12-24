// SPDX-License-Identifier: Apache-2.0
//! The cursor of one session (4.3 point 1), the mapping of continuation bytes to a token (4.4) and the step
//! the token loop calls after the model's logits and before the pick.
use super::lookup::{lookup, window, Lookup};
use super::mix::{csm_distribution, mix_logits_threaded};
use super::params::{ModeError, Params, MAX_SUFFIX_WINDOW_BYTES};
use super::vocab::{EntryKind, Vocab};
use super::wiped::{PlainData, WipedBuf};
use crate::index::{ExactText, LookupStats};
use serde_json::Value;
use std::sync::Arc;
use std::time::Instant;

/// The model's own tokenizer as step A runs it: the text to ids with no special tokens added, exactly as the
/// runtime encodes a prompt.
pub trait TextEncoder {
    fn encode_text(&self, text: &str) -> crate::Result<Vec<u32>>;

    /// The first id of `encode_text(text)`, the only one step A uses. An encoder may give it without encoding
    /// the rest; it must be the same id.
    fn first_token(&self, text: &str) -> crate::Result<Option<u32>> { Ok(self.encode_text(text)?.first().copied()) }
}

impl TextEncoder for crate::prompt::Prompt {
    fn encode_text(&self, text: &str) -> crate::Result<Vec<u32>> { crate::prompt::Prompt::encode_text(self, text) }

    fn first_token(&self, text: &str) -> crate::Result<Option<u32>> { crate::prompt::Prompt::first_token(self, text) }
}

/// The longest valid UTF-8 prefix of `tail` as the reference's `_valid_utf8_prefix` takes it: none if the tail
/// starts with a continuation byte; else the tail with 0 to 3 trailing bytes cut, the first that decodes.
pub fn valid_utf8_prefix(tail: &[u8]) -> Option<&str> {
    let first = *tail.first()?;
    if (first & 0xC0) == 0x80 {
        return None;
    }
    let n = tail.len();
    (0..n.min(4)).find_map(|cut| std::str::from_utf8(&tail[..n - cut]).ok())
}

/// Which step of 4.4 mapped a tail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapPath {
    /// Step A: the first id of the canonical encode, its entry non-empty and a prefix of the tail.
    Canonical,
    /// Step B: the longest ordinary token whose bytes are a prefix of the tail.
    Trie,
}

/// 4.4: continuation bytes to a token. Step A if the tail starts on a character boundary: `ids =
/// encode(s)` for the longest valid UTF-8 prefix `s`, `ids[0]` taken iff its entry is non-empty (B3: an
/// emptied entry drops step A's result) and a prefix of the tail. Otherwise step B; `None` if neither maps.
pub fn map_tail(tail: &[u8], vocab: &Vocab, encoder: &dyn TextEncoder) -> crate::Result<Option<(u32, MapPath)>> {
    if tail.is_empty() {
        return Ok(None);
    }
    if let Some(s) = valid_utf8_prefix(tail) {
        if let Some(v) = encoder.first_token(s)? {
            let bytes = vocab.token_bytes(v);
            if !bytes.is_empty() && tail.starts_with(bytes) {
                return Ok(Some((v, MapPath::Canonical)));
            }
        }
    }
    Ok(vocab.longest_prefix_token(tail).map(|v| (v, MapPath::Trie)))
}

/// How a step ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outcome {
    /// The window holds fewer than `min_len_bytes` bytes behind its last 0xFF: no lookup, logits untouched.
    #[default]
    WindowShort,
    /// No examined hit has a byte after its anchor in its turn: logits untouched.
    NoContinuingHit,
    /// No tied hit maps to a token: logits untouched.
    NoMappedHit,
    /// The logits were mixed.
    Mixed,
}

/// What one step did and what it cost.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    pub outcome: Outcome,
    /// The window's length after the 0xFF rule.
    pub window_len: u32,
    /// Hits the index gave (turn-ending ones included), at most `max_hits_examined`.
    pub hits_examined: u32,
    /// Examined hits with a byte after the anchor in their turn.
    pub hits_continuing: u32,
    /// Continuing hits at L_max that were kept, at most `max_tied_hits`.
    pub hits_tied: u32,
    /// Tied hits that map to a token.
    pub hits_mapped: u32,
    /// Mappings by step A.
    pub canonical_mappings: u32,
    /// Mappings by step B.
    pub trie_mappings: u32,
    /// L_max; 0 when no hit continues.
    pub l_max: u32,
    /// The mixing weight; 0 when the logits are untouched.
    pub lam: f64,
    /// The token of rank 0.
    pub top_token: Option<u32>,
    /// The index's work, all calls of the step added up.
    pub index: LookupStats,
    /// The anchor lookup, the backward reads and the continuation reads.
    pub lookup_us: f64,
    /// Steps A and B over the tied hits.
    pub map_us: f64,
    /// p_csm and the mix over the whole vocabulary.
    pub mix_us: f64,
}

/// At most this many distinct tails of one step keep their mapping for a repeat (ties of one text often
/// continue with the same bytes; step A's encode is the costly part of the mapping).
const MAPPED_TAILS_KEPT: usize = 16;

/// One entry of the memo of mapped tails: the tied hit whose tail was mapped and its mapping (`path` 0: no
/// token, 1: step A, 2: step B). Plain data, so that the memo is a wiped buffer: its token ids spell stored text.
#[derive(Clone, Copy)]
#[repr(C)]
struct MappedTail {
    tied: usize,
    token: u32,
    path: u32,
}

// SAFETY: integers only; all-zero is a valid value (tied hit 0, token 0, no token).
unsafe impl PlainData for MappedTail {}

impl MappedTail {
    fn new(tied: usize, mapping: Option<(u32, MapPath)>) -> Self {
        match mapping {
            None => Self { tied, token: 0, path: 0 },
            Some((token, MapPath::Canonical)) => Self { tied, token, path: 1 },
            Some((token, MapPath::Trie)) => Self { tied, token, path: 2 },
        }
    }

    fn mapping(self) -> Option<(u32, MapPath)> {
        match self.path {
            1 => Some((self.token, MapPath::Canonical)),
            2 => Some((self.token, MapPath::Trie)),
            _ => None,
        }
    }
}

/// The mode on one session: its params, the model's table, the host-granted scopes, the index seam and the
/// cursor. The cursor holds the last `MAX_SUFFIX_WINDOW_BYTES` bytes of `cursor_bytes` (and at most twice as
/// many between two compactions), so every window a later update may ask for is held.
///
/// Every buffer that holds bytes read from the index, or token ids mapped from them (the lookup's backward
/// bytes and tails, the memo of mapped tails, the mapped ids, p_csm), is a [`WipedBuf`]: wiped when cleared at
/// each step, before a growth releases it, and on drop. The cursor is not: it holds the session's own
/// committed tokens, not index bytes.
pub struct Engine {
    params: Params,
    vocab: Arc<Vocab>,
    scopes: Vec<u64>,
    text: Box<dyn ExactText + Send>,
    cursor: Vec<u8>,
    committed_bytes: u64,
    lookup: Lookup,
    mapped: WipedBuf<u32>,
    mapped_tails: WipedBuf<MappedTail>,
    csm: WipedBuf<(u32, f64)>,
    scratch: Vec<f64>,
    mix_threads: usize,
}

impl Engine {
    /// Open the mode on a session. N2: `min_len_bytes` below the largest stride of the attached parts of the
    /// granted scopes is refused.
    pub fn new(
        params: Params, vocab: Arc<Vocab>, scopes: Vec<u64>, text: Box<dyn ExactText + Send>,
    ) -> Result<Self, ModeError> {
        params.check_stride(text.max_stride(&scopes))?;
        Ok(Self {
            params, vocab, scopes, text,
            cursor: Vec::new(), committed_bytes: 0, lookup: Lookup::default(), mapped: WipedBuf::default(),
            mapped_tails: WipedBuf::default(), csm: WipedBuf::default(), scratch: Vec::new(), mix_threads: 1,
        })
    }

    pub fn params(&self) -> &Params { &self.params }

    /// Threads of the mix's two passes over the vocabulary (1 by default; at most 64). The result is the same
    /// bit for bit for every count; this is a setting of the runtime, not a key of the mode.
    pub fn set_mix_threads(&mut self, threads: usize) { self.mix_threads = threads.clamp(1, 64); }

    pub fn mix_threads(&self) -> usize { self.mix_threads }

    pub fn vocab(&self) -> &Arc<Vocab> { &self.vocab }

    pub fn scopes(&self) -> &[u64] { &self.scopes }

    pub fn text(&self) -> &dyn ExactText { self.text.as_ref() }

    pub fn text_mut(&mut self) -> &mut (dyn ExactText + Send) { self.text.as_mut() }

    /// A session-time update (a partial object over the current params), checked as at open (B1, M2) and
    /// against the stride (N2). On a refusal the params stay as they were.
    pub fn set_params(&mut self, update: &Value) -> Result<(), ModeError> {
        let params = self.params.updated(Some(update))?;
        params.check_stride(self.text.max_stride(&self.scopes))?;
        self.params = params;
        Ok(())
    }

    /// N2 again, for a host that attaches parts to a live session's scopes.
    pub fn check_stride(&self) -> Result<(), ModeError> { self.params.check_stride(self.text.max_stride(&self.scopes)) }

    /// Append a committed token's entry to the cursor (4.3 point 1), prompt tokens included: O(1) amortized. An
    /// emptied entry adds nothing; an inexact one adds the separator 0xFF. An id the table does not hold is an
    /// error.
    pub fn commit(&mut self, id: u32) -> crate::Result<()> {
        match self.vocab.kind(id) {
            EntryKind::Exact => {
                let bytes = self.vocab.token_bytes(id);
                self.cursor.extend_from_slice(bytes);
                self.committed_bytes += bytes.len() as u64;
            }
            EntryKind::Emptied => {}
            EntryKind::Inexact => {
                self.cursor.push(0xFF);
                self.committed_bytes += 1;
            }
            EntryKind::Absent => return Err(format!("exact_memory: token {id} is not in the vocabulary")),
        }
        let keep = MAX_SUFFIX_WINDOW_BYTES as usize;
        if self.cursor.len() > 2 * keep {
            self.cursor.drain(..self.cursor.len() - keep);
        }
        Ok(())
    }

    /// [`Engine::commit`] for each id in order.
    pub fn commit_all(&mut self, ids: &[u32]) -> crate::Result<()> {
        ids.iter().try_for_each(|&id| self.commit(id))
    }

    /// Forget the cursor (a new run of tokens that does not continue the old one).
    pub fn clear_cursor(&mut self) {
        self.cursor.clear();
        self.committed_bytes = 0;
    }

    /// The held tail of `cursor_bytes`.
    pub fn cursor(&self) -> &[u8] { &self.cursor }

    /// Bytes committed since the start or the last [`Engine::clear_cursor`].
    pub fn committed_bytes(&self) -> u64 { self.committed_bytes }

    /// The window of the next step (B5).
    pub fn window(&self) -> &[u8] { window(&self.cursor, &self.params) }

    /// The lookup of the last step.
    pub fn last_lookup(&self) -> &Lookup { &self.lookup }

    /// The tokens of the last step's mapped hits in rank order (M1).
    pub fn last_mapped(&self) -> &[u32] { &self.mapped }

    /// p_csm of the last step, `(token, p)` in the order of first appearance.
    pub fn last_distribution(&self) -> &[(u32, f64)] { &self.csm }

    /// One step: window, lookup, mapping, mix. The logits are changed only when the outcome is
    /// [`Outcome::Mixed`]; otherwise they are untouched, bit for bit. An index or encoder error is an error of
    /// the round, never a skipped step. `logits` must cover the table (a padded head may be longer).
    pub fn mix(&mut self, encoder: &dyn TextEncoder, logits: &mut [f32]) -> crate::Result<Step> {
        if logits.len() < self.vocab.len() {
            return Err(format!("exact_memory: {} logits for a vocabulary of {} tokens", logits.len(), self.vocab.len()));
        }
        let mut step = Step::default();
        self.mapped.clear();
        self.csm.clear();
        let t0 = Instant::now();
        let window = window(&self.cursor, &self.params);
        step.window_len = window.len() as u32;
        if window.len() < self.params.min_len_bytes as usize {
            self.lookup.clear();
            return Ok(step);
        }
        lookup(self.text.as_mut(), &self.scopes, window, &self.params, &mut self.lookup)
            .map_err(|e| format!("exact_memory: index: {e}"))?;
        let t1 = Instant::now();
        step.lookup_us = (t1 - t0).as_secs_f64() * 1e6;
        step.index = self.lookup.stats();
        step.hits_examined = self.lookup.examined().len() as u32;
        step.hits_continuing = self.lookup.continuing().len() as u32;
        step.hits_tied = self.lookup.tied().len() as u32;
        step.l_max = self.lookup.l_max();
        if self.lookup.tied().is_empty() {
            step.outcome = Outcome::NoContinuingHit;
            return Ok(step);
        }
        self.mapped_tails.clear();
        for i in 0..self.lookup.tied().len() {
            let tail = self.lookup.tail(i);
            let lookup = &self.lookup;
            let known = self.mapped_tails.iter().find(|e| lookup.tail(e.tied) == tail).map(|e| e.mapping());
            let mapping = match known {
                Some(m) => m,
                None => {
                    let m = map_tail(tail, &self.vocab, encoder)?;
                    if self.mapped_tails.len() < MAPPED_TAILS_KEPT {
                        self.mapped_tails.push(MappedTail::new(i, m));
                    }
                    m
                }
            };
            if let Some((v, path)) = mapping {
                self.mapped.push(v);
                match path {
                    MapPath::Canonical => step.canonical_mappings += 1,
                    MapPath::Trie => step.trie_mappings += 1,
                }
            }
        }
        let t2 = Instant::now();
        step.map_us = (t2 - t1).as_secs_f64() * 1e6;
        step.hits_mapped = self.mapped.len() as u32;
        step.top_token = self.mapped.first().copied();
        if self.mapped.is_empty() {
            step.outcome = Outcome::NoMappedHit;
            return Ok(step);
        }
        let room = self.mapped.len();
        csm_distribution(&self.mapped, self.params.policy, self.params.recency_gamma, self.csm.vec_for_fill(room));
        let mixed = mix_logits_threaded(logits, &self.csm, step.l_max, &self.params, &mut self.scratch,
            self.mix_threads)?;
        step.mix_us = t2.elapsed().as_secs_f64() * 1e6;
        step.lam = mixed.lam;
        step.outcome = Outcome::Mixed;
        Ok(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{AnchorHit, IndexError};

    /// One stored turn of scope 1: every occurrence, newest first (offset descending), cut at `max_hits`.
    struct OneTurn(Vec<u8>);

    impl ExactText for OneTurn {
        fn anchor_hits(&mut self, _: &[u64], anchor: &[u8], max_hits: usize, out: &mut Vec<AnchorHit>)
            -> Result<LookupStats, IndexError> {
            out.clear();
            let t = &self.0;
            for off in (0..=t.len().saturating_sub(anchor.len())).rev().filter(|&o| t[o..].starts_with(anchor)) {
                if out.len() == max_hits {
                    break;
                }
                out.push(AnchorHit { scope: 1, turn_id: 1, off: off as u32, turn_len: t.len() as u32, global_off: off as u64,
                    source: 0, turn_rel_start: 0 });
            }
            Ok(LookupStats { hits_examined: out.len() as u32, ..LookupStats::default() })
        }

        fn turn_bytes(&mut self, _: &AnchorHit, from: u32, len: u32, out: &mut Vec<u8>)
            -> Result<LookupStats, IndexError> {
            out.clear();
            let (from, end) = (from as usize, (from as usize).saturating_add(len as usize).min(self.0.len()));
            out.extend_from_slice(&self.0[from.min(end)..end]);
            Ok(LookupStats::default())
        }

        fn max_stride(&self, _: &[u64]) -> u32 { 1 }
    }

    struct Bytes;

    impl TextEncoder for Bytes {
        fn encode_text(&self, text: &str) -> crate::Result<Vec<u32>> { Ok(text.bytes().map(u32::from).collect()) }
    }

    /// Every buffer that held stored text or ids mapped from it is zero before its storage is released: at the
    /// next step's start (the allocations are kept, now zero) and when the engine drops.
    #[test]
    fn buffers_of_stored_text_are_wiped_at_each_step_and_on_drop() {
        use super::super::wiped::observe;
        let turn = b"older: the cat sat on the mat. newer: the cat sat on the rug.".to_vec();
        let params = Params { min_len_bytes: 8, max_tied_hits: 4, ..Params::default() };
        let mut engine = Engine::new(params, Arc::new(Vocab::bytes_codec()), vec![1], Box::new(OneTurn(turn)))
            .unwrap();
        engine.commit_all(&b"so the cat sat on the ".iter().map(|&b| u32::from(b)).collect::<Vec<_>>()).unwrap();
        let mut logits = vec![0.0f32; 256];
        let step = engine.mix(&Bytes, &mut logits).unwrap();
        assert_eq!((step.outcome, step.hits_tied), (Outcome::Mixed, 2));
        assert_eq!(engine.last_lookup().tail(0), b"rug.");
        let regions = |e: &Engine| {
            let [a, b] = e.lookup.text_regions();
            [a, b, e.mapped.region(), e.mapped_tails.region(), e.csm.region()]
        };
        let held = regions(&engine);
        assert!(held.iter().all(|r| r.1 > 0), "{held:?}");
        observe::take();
        engine.mix(&Bytes, &mut logits).unwrap();
        let wipes = observe::take();
        for r in held {
            assert!(observe::wiped(&wipes, r.0, r.1), "step start: {r:?} of {held:?}");
        }
        let held = regions(&engine);
        drop(engine);
        let wipes = observe::take();
        for r in held {
            assert!(observe::wiped(&wipes, r.0, r.1), "drop: {r:?} of {held:?}");
        }
    }

    #[test]
    fn utf8_prefix_as_the_reference_cuts_it() {
        assert_eq!(valid_utf8_prefix(b"abc"), Some("abc"));
        let ja = "\u{65e5}\u{672c}".as_bytes();
        assert_eq!(valid_utf8_prefix(&ja[..5]), Some("\u{65e5}"));
        assert_eq!(valid_utf8_prefix(&ja[1..]), None);
        assert_eq!(valid_utf8_prefix(&[b'a', 0xFF, b'b', b'c', b'd']), None);
        assert_eq!(valid_utf8_prefix(&[b'a', b'b', 0xFF]), Some("ab"));
        assert_eq!(valid_utf8_prefix(&[0xE6]), None);
        assert_eq!(valid_utf8_prefix(&[]), None);
        // A surrogate is not valid UTF-8 in either decoder.
        assert_eq!(valid_utf8_prefix(&[b'a', 0xED, 0xA0, 0x80, b'b']), None);
    }
}
