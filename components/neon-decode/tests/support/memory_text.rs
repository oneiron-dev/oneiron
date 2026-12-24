// SPDX-License-Identifier: Apache-2.0
//! An in-memory model of the exact index, the differential oracle of the seam `ExactText`: turns as
//! `(scope, turn_id, bytes)`, every occurrence of an anchor found by scanning every turn of the granted scopes,
//! sorted newest first (turn_id, scope, offset descending: B4) and cut at `max_hits`, turn-ending occurrences
//! included (N1). `max_stride` is settable per scope. Every call is written to a shared log, so a test can
//! count what one step asked of the index after the model has moved into a `Box<dyn ExactText + Send>`.
#![allow(dead_code)]
use neon_decode::index::{AnchorHit, ExactText, IndexError, LookupStats};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

/// One turn of the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryTurn {
    pub scope: u64,
    pub turn_id: u64,
    pub bytes: Vec<u8>,
}

/// One call of `anchor_hits`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnchorCall {
    pub anchor: Vec<u8>,
    pub max_hits: usize,
    pub returned: usize,
}

/// One call of `turn_bytes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BytesCall {
    pub hit: AnchorHit,
    pub from: u32,
    pub len: u32,
    pub returned: usize,
}

/// The calls the model has answered, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CallLog {
    pub anchor_calls: Vec<AnchorCall>,
    pub bytes_calls: Vec<BytesCall>,
}

impl CallLog {
    /// Distinct hits whose bytes before `hit.off` were read.
    pub fn backward_hits(&self) -> usize {
        let mut hits: Vec<(u64, u64, u32)> = self.bytes_calls.iter().filter(|c| c.from < c.hit.off)
            .map(|c| (c.hit.scope, c.hit.turn_id, c.hit.off)).collect();
        hits.sort_unstable();
        hits.dedup();
        hits.len()
    }

    /// Calls that read bytes at or after `hit.off + anchor_len` (continuation reads).
    pub fn continuation_reads(&self, anchor_len: u32) -> usize {
        self.bytes_calls.iter().filter(|c| c.from >= c.hit.off + anchor_len).count()
    }
}

/// The in-memory model. Turns keep the order they were added in; `(scope, turn_id)` is unique.
#[derive(Clone, Debug, Default)]
pub struct MemoryText {
    turns: Vec<MemoryTurn>,
    keys: HashSet<(u64, u64)>,
    /// Stream offset of each turn's first byte in its scope: the scope's turns in turn_id order, each followed
    /// by one sentinel byte. Computed at the first lookup after a push.
    starts: OnceLock<Vec<u64>>,
    strides: Vec<(u64, u32)>,
    log: Arc<Mutex<CallLog>>,
}

impl MemoryText {
    pub fn new() -> Self { Self::default() }

    /// A model of the given turns.
    pub fn with_turns(turns: impl IntoIterator<Item = (u64, u64, Vec<u8>)>) -> Self {
        let mut m = Self::new();
        for (scope, turn_id, bytes) in turns {
            m.push(scope, turn_id, bytes);
        }
        m
    }

    /// Add a turn. Panics on a duplicate `(scope, turn_id)`, a turn holding 0xFF or one above `u32::MAX` bytes.
    pub fn push(&mut self, scope: u64, turn_id: u64, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        assert!(!bytes.contains(&0xFF), "a turn holds no 0xFF");
        assert!(u32::try_from(bytes.len()).is_ok(), "a turn is below 4 GiB");
        assert!(self.keys.insert((scope, turn_id)), "duplicate turn");
        self.turns.push(MemoryTurn { scope, turn_id, bytes });
        self.starts = OnceLock::new();
    }

    fn starts(&self) -> &[u64] {
        self.starts.get_or_init(|| {
            let mut order: Vec<usize> = (0..self.turns.len()).collect();
            order.sort_by_key(|&i| (self.turns[i].scope, self.turns[i].turn_id));
            let mut starts = vec![0; self.turns.len()];
            let mut scope = None;
            let mut at = 0u64;
            for i in order {
                if scope != Some(self.turns[i].scope) {
                    scope = Some(self.turns[i].scope);
                    at = 0;
                }
                starts[i] = at;
                at += self.turns[i].bytes.len() as u64 + 1;
            }
            starts
        })
    }

    /// The stride of the attached parts of `scope` (1 when never set).
    pub fn set_stride(&mut self, scope: u64, stride: u32) {
        self.strides.retain(|s| s.0 != scope);
        self.strides.push((scope, stride));
    }

    pub fn turns(&self) -> &[MemoryTurn] { &self.turns }

    /// The shared call log (a clone of the handle; it stays valid after the model moves).
    pub fn log(&self) -> Arc<Mutex<CallLog>> { Arc::clone(&self.log) }

    /// Forget the calls answered so far.
    pub fn clear_log(&self) { *self.log.lock().unwrap() = CallLog::default(); }

    /// Every occurrence of `anchor` in the turns of `scopes`, in the order of B4, uncut.
    pub fn all_hits(&self, scopes: &[u64], anchor: &[u8]) -> Vec<AnchorHit> {
        let mut hits = Vec::new();
        if anchor.is_empty() {
            return hits;
        }
        let starts = self.starts();
        for (i, t) in self.turns.iter().enumerate() {
            if !scopes.contains(&t.scope) || t.bytes.len() < anchor.len() {
                continue;
            }
            for off in 0..=t.bytes.len() - anchor.len() {
                if t.bytes[off] == anchor[0] && &t.bytes[off..off + anchor.len()] == anchor {
                    hits.push(AnchorHit {
                        scope: t.scope,
                        turn_id: t.turn_id,
                        off: off as u32,
                        turn_len: t.bytes.len() as u32,
                        global_off: starts[i] + off as u64,
                        source: i as u32,
                        turn_rel_start: starts[i] as u32,
                    });
                }
            }
        }
        hits.sort_by_key(AnchorHit::newest_first_key);
        hits
    }
}

impl ExactText for MemoryText {
    fn anchor_hits(&mut self, scopes: &[u64], anchor: &[u8], max_hits: usize, out: &mut Vec<AnchorHit>)
        -> Result<LookupStats, IndexError> {
        out.clear();
        if anchor.is_empty() || anchor.contains(&0xFF) {
            return Err(IndexError::BadCue);
        }
        let stride = self.max_stride(scopes);
        if (anchor.len() as u64) < u64::from(stride) {
            return Err(IndexError::MinLen { cue_len: anchor.len() as u32, stride });
        }
        let mut hits = self.all_hits(scopes, anchor);
        hits.truncate(max_hits);
        out.extend_from_slice(&hits);
        self.log.lock().unwrap().anchor_calls.push(AnchorCall {
            anchor: anchor.to_vec(), max_hits, returned: out.len(),
        });
        Ok(LookupStats { hits_examined: out.len() as u32, probes: 1, ..LookupStats::default() })
    }

    fn turn_bytes(&mut self, hit: &AnchorHit, from: u32, len: u32, out: &mut Vec<u8>)
        -> Result<LookupStats, IndexError> {
        out.clear();
        let t = self.turns.get(hit.source as usize)
            .filter(|t| t.scope == hit.scope && t.turn_id == hit.turn_id)
            .ok_or_else(|| IndexError::Invalid("a hit this model did not give".into()))?;
        let start = (from as usize).min(t.bytes.len());
        let end = (from as u64 + len as u64).min(t.bytes.len() as u64) as usize;
        out.extend_from_slice(&t.bytes[start..end.max(start)]);
        self.log.lock().unwrap().bytes_calls.push(BytesCall { hit: *hit, from, len, returned: out.len() });
        Ok(LookupStats::default())
    }

    fn max_stride(&self, scopes: &[u64]) -> u32 {
        self.strides.iter().filter(|s| scopes.contains(&s.0)).map(|s| s.1).max().unwrap_or(1)
    }
}
