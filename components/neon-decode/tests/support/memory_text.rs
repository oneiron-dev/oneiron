// SPDX-License-Identifier: Apache-2.0
//! Plain scan oracle for ExactText. Keep insertion order for seeded cursor generation and
//! (scope, turn_id) order for reconstructing the stream offsets, including each 0xFF.
#![allow(dead_code)]
use neon_decode::index::{AnchorHit, ExactText, IndexError, LookupStats};
use std::{
    cmp::Reverse,
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

#[derive(Default, Debug)]
pub struct CallLog {
    pub anchors: Vec<(Vec<u8>, usize, usize)>,
    pub reads: usize,
}

#[derive(Clone, Debug, Default)]
pub struct MemoryText {
    turns: Vec<Vec<u8>>,
    order: BTreeMap<(u64, u64), usize>,
    strides: BTreeMap<u64, u32>,
    log: Option<Arc<Mutex<CallLog>>>,
}

impl MemoryText {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_turns(turns: impl IntoIterator<Item = (u64, u64, Vec<u8>)>) -> Self {
        let mut model = Self::new();
        for (scope, id, bytes) in turns {
            model.push(scope, id, bytes);
        }
        model
    }

    pub fn push(&mut self, scope: u64, id: u64, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        assert!(!bytes.contains(&0xFF) && u32::try_from(bytes.len()).is_ok());
        assert!(self.order.insert((scope, id), self.turns.len()).is_none(), "duplicate turn");
        self.turns.push(bytes);
    }

    pub fn set_stride(&mut self, scope: u64, stride: u32) {
        self.strides.insert(scope, stride);
    }

    pub fn turns(&self) -> &[Vec<u8>] {
        &self.turns
    }

    pub fn record(&mut self) -> Arc<Mutex<CallLog>> {
        self.log.get_or_insert_with(Default::default).clone()
    }

    pub fn all_hits(&self, scopes: &[u64], anchor: &[u8]) -> Vec<AnchorHit> {
        let mut hits = Vec::new();
        if anchor.is_empty() {
            return hits;
        }
        let (mut prev, mut start) = (None, 0u64);
        for (&(scope, turn_id), &i) in &self.order {
            if !scopes.contains(&scope) {
                continue;
            }
            if prev != Some(scope) {
                prev = Some(scope);
                start = 0;
            }
            let bytes = &self.turns[i];
            for (off, window) in bytes.windows(anchor.len()).enumerate() {
                if window == anchor {
                    hits.push(AnchorHit {
                        scope,
                        turn_id,
                        off: off as u32,
                        turn_len: bytes.len() as u32,
                        global_off: start + off as u64,
                        source: i as u32,
                        turn_rel_start: start as u32,
                    });
                }
            }
            start += bytes.len() as u64 + 1;
        }
        hits.sort_by_key(|h| Reverse((h.turn_id, h.scope, h.off)));
        hits
    }
}

impl ExactText for MemoryText {
    fn anchor_hits(
        &mut self,
        scopes: &[u64],
        anchor: &[u8],
        max_hits: usize,
        out: &mut Vec<AnchorHit>,
    ) -> Result<LookupStats, IndexError> {
        out.clear();
        if anchor.is_empty() || anchor.contains(&0xFF) {
            return Err(IndexError::BadCue);
        }
        let stride = self.max_stride(scopes);
        if anchor.len() < stride as usize {
            return Err(IndexError::MinLen { cue_len: anchor.len() as u32, stride });
        }
        *out = self.all_hits(scopes, anchor);
        out.truncate(max_hits);
        if let Some(log) = &self.log {
            log.lock().unwrap().anchors.push((anchor.to_vec(), max_hits, out.len()));
        }
        Ok(LookupStats { hits_examined: out.len() as u32, probes: 1, ..LookupStats::default() })
    }

    fn turn_bytes(
        &mut self,
        hit: &AnchorHit,
        from: u32,
        len: u32,
        out: &mut Vec<u8>,
    ) -> Result<LookupStats, IndexError> {
        out.clear();
        let i = hit.source as usize;
        if self.order.get(&(hit.scope, hit.turn_id)) != Some(&i) {
            return Err(IndexError::Invalid("a hit this model did not give".into()));
        }
        let bytes = &self.turns[i];
        let start = (from as usize).min(bytes.len());
        let end = (from.saturating_add(len) as usize).min(bytes.len());
        out.extend_from_slice(&bytes[start..end]);
        if let Some(log) = &self.log {
            log.lock().unwrap().reads += 1;
        }
        Ok(LookupStats::default())
    }

    fn max_stride(&self, scopes: &[u64]) -> u32 {
        scopes.iter().filter_map(|scope| self.strides.get(scope)).copied().max().unwrap_or(1)
    }
}
