// SPDX-License-Identifier: Apache-2.0
//! Live draft/target loop. Per-call kinds select copy, a pinned head, both or neither.
use crate::{
    cow_pool::Hybrid,
    digest::{hex, ids_sha256},
    draft_list::DraftList,
    verify::{verify_row, Prng},
    Branch, DraftKind, Result,
};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub struct Config {
    pub count: usize,
    pub width: usize,
    pub temperature: f64,
    /// Per-call draft kinds: `None` = launch default (the checkpoint's
    /// pinned weighted kind, if any); `Some([])` = plain decode.
    pub draft_kinds: Option<Vec<DraftKind>>,
    pub return_token_ids: bool,
}
pub struct Proposal {
    pub id: u32,
    /// Actual proposal weights over the target vocabulary at T>0.
    pub q: Option<Vec<f32>>,
}
/// Weighted heads are supplied at the backend boundary, never inferred from shapes.
pub trait Drafter {
    fn draft(
        &mut self,
        state: Hybrid,
        output_index: usize,
        list: &DraftList,
        limit: usize,
    ) -> Result<Vec<Proposal>>;
}
/// Full unsliced target row at the causal state BEFORE ingesting this token.
pub trait Target {
    fn logits(&mut self, state: Hybrid, output_index: usize, width: usize) -> &[f32];
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftCounts {
    pub proposed: usize,
    pub accepted: usize,
    pub resumes: Option<usize>,
}
#[derive(Debug)]
pub struct Receipt {
    pub prompt_tokens: usize,
    pub cached_tokens: usize,
    pub prefill: Vec<Duration>,
    pub generate: Vec<Duration>,
    pub ttft: Duration,
    pub elapsed: Duration,
    pub output_tokens: usize,
    pub drafts: Option<DraftCounts>,
    /// Per-kind actuals; an entry exists only for a kind that proposed > 0.
    pub drafts_by_kind: BTreeMap<DraftKind, DraftCounts>,
    pub queue_wait: Option<Duration>,
    pub prefill_queue_wait: Option<Duration>,
    pub token_ids: Option<Vec<u32>>,
    pub prompt_ids_sha256: Option<String>,
}
impl Receipt {
    /// JSON diagnostic rendering. Absence isn't zero. Only the supported length
    /// stop is reported; the host derives rates and collects machine conditions.
    pub fn json(&self) -> String {
        let us = |ds: &[Duration]| ds.iter().map(|d| d.as_micros()).collect::<Vec<_>>();
        let mut s = format!(
            r#"{{"prompt_tokens":{},"cached_tokens":{},"output_tokens":{},"end_reason":"length","prefill_us":{:?},"generate_us":{:?},"ttft_us":{}"#,
            self.prompt_tokens,
            self.cached_tokens,
            self.output_tokens,
            us(&self.prefill),
            us(&self.generate),
            self.ttft.as_micros()
        );
        if let Some(d) = &self.drafts {
            s += &format!(
                r#","drafts_proposed":{},"drafts_accepted":{}"#,
                d.proposed, d.accepted
            );
        }
        if self.drafts_by_kind.values().any(|d| d.proposed > 0) {
            let by_kind = self
                .drafts_by_kind
                .iter()
                .filter(|(_, d)| d.proposed > 0)
                .map(|(kind, d)| {
                    format!(
                        r#""{}":{{"proposed":{},"accepted":{}}}"#,
                        kind.name(),
                        d.proposed,
                        d.accepted
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            s += &format!(r#","drafts_by_kind":{{{by_kind}}}"#);
        }
        if let Some(d) = self.queue_wait {
            s += &format!(r#","queue_wait_us":{}"#, d.as_micros());
        }
        if let Some(d) = self.prefill_queue_wait {
            s += &format!(r#","prefill_queue_wait_us":{}"#, d.as_micros());
        }
        if let Some(ids) = &self.token_ids {
            s += &format!(r#","token_ids":{ids:?}"#);
        }
        if let Some(hash) = &self.prompt_ids_sha256 {
            s += &format!(r#","prompt_ids_sha256":"{hash}""#);
        }
        s.push('}');
        s
    }
}
pub struct Run {
    pub ids: Vec<u32>,
    pub receipt: Receipt,
    pub attached: usize,
    pub matcher_time: Option<Duration>,
}

impl Branch {
    /// Admit one fresh board and stream verified tokens. On any error discard
    /// this private branch. `arrival` can include the caller's fork and wait time.
    pub fn generate(
        &mut self,
        arrival: Instant,
        board: &[u32],
        target: &mut impl Target,
        mut head: Option<&mut dyn Drafter>,
        cfg: Config,
        rng: &mut Prng,
    ) -> Result<Run> {
        if cfg.count == 0 || cfg.width == 0 || !cfg.temperature.is_finite() || cfg.temperature < 0.
        {
            return Err("decode config");
        }
        let pinned = self.checkpoint().identity().draft_kind;
        let kinds = cfg.draft_kinds.as_deref().unwrap_or(pinned.as_slice());
        let mut copy = false;
        let mut weighted = None;
        for &kind in kinds {
            match kind {
                DraftKind::NgramCopy if !copy => copy = true,
                k if Some(k) == pinned && weighted.is_none() => {
                    weighted = Some((k, head.take().ok_or("drafter binding")?));
                }
                _ => return Err("invalid or unpinned draft kind"),
            }
        }
        let start = Instant::now();
        let attached = self.prefill(board)?;
        let prefill = start.elapsed();
        let prompt_tokens = self.len();
        let mut receipt = Receipt {
            prompt_tokens,
            cached_tokens: self.checkpoint().len() + attached,
            prefill: vec![prefill],
            generate: Vec::new(),
            ttft: Duration::ZERO,
            elapsed: Duration::ZERO,
            output_tokens: cfg.count,
            drafts: (copy || weighted.is_some()).then(DraftCounts::default),
            drafts_by_kind: BTreeMap::new(),
            queue_wait: None,
            prefill_queue_wait: None,
            token_ids: None,
            prompt_ids_sha256: cfg.return_token_ids.then(|| hex(&ids_sha256(&self.ids()))),
        };
        let start = Instant::now();
        let mut matcher = copy.then(|| self.matcher());
        let initial = matcher.as_ref().map_or(0, |m| m.resumes());
        let mut matcher_time = start.elapsed();
        // Only the weighted head needs a shortlist. Copy draws from verified IDs.
        let mut weighted = weighted.map(|(kind, h)| (kind, h, self.draft_list()));
        let mut ids = Vec::with_capacity(cfg.count);
        let mut q_point = Vec::new();
        let mut indexed = 0;
        while ids.len() < cfg.count {
            let pass = Instant::now();
            let limit = cfg.width.min(cfg.count - ids.len());
            // Pick one source for the entire window. A copy miss can use the
            // weighted head, but never the other way around within a window.
            let copied = if let Some(m) = matcher.as_mut() {
                // Index only verified output that will actually be queried.
                let copied = m.extend_and_propose(&ids[indexed..], limit);
                indexed = ids.len();
                matcher_time += pass.elapsed();
                copied
            } else {
                Vec::new()
            };
            let window = if !copied.is_empty() {
                let proposals = copied
                    .into_iter()
                    .map(|id| Proposal { id, q: None })
                    .collect();
                Some((DraftKind::NgramCopy, proposals))
            } else if let Some((kind, h, list)) = &mut weighted {
                let proposals = h.draft(self.state(), ids.len(), list, limit)?;
                if proposals.len() > limit || proposals.iter().any(|p| !list.contains(p.id)) {
                    return Err("invalid draft");
                }
                (!proposals.is_empty()).then_some((*kind, proposals))
            } else {
                None
            };
            let before = ids.len();
            if let Some((source, proposals)) = window {
                let tentative: Vec<_> = proposals.iter().map(|p| p.id).collect();
                let journal = self.tentative(&tentative)?;
                let mut accepted = 0;
                for (i, p) in proposals.iter().enumerate() {
                    let logits = target.logits(journal.state(i).unwrap(), before + i, cfg.width);
                    // Copy is deterministic: its q is a point mass, including at T>0.
                    let point = source == DraftKind::NgramCopy && cfg.temperature > 0.;
                    let q = if point {
                        q_point.resize(logits.len(), 0f32);
                        *q_point
                            .get_mut(p.id as usize)
                            .ok_or("copy outside vocabulary")? = 1.;
                        Some(&q_point[..])
                    } else {
                        p.q.as_deref()
                    };
                    let out = verify_row(logits, Some(p.id), q, cfg.temperature, rng)?;
                    if point {
                        q_point[p.id as usize] = 0.;
                    }
                    ids.push(out.id);
                    if !out.accepted {
                        break;
                    }
                    accepted += 1;
                }
                journal.retain(accepted)?;
                let d = receipt.drafts_by_kind.entry(source).or_default();
                d.proposed += proposals.len();
                d.accepted += accepted;
                // The verifier emitted the correction. Ingest it *after* rollback, never as tentative KV.
                if accepted < proposals.len() {
                    self.prefill(&ids[before + accepted..])?;
                }
            } else {
                // Keep the undrafted row and a failed lookup on the same path.
                let logits = target.logits(self.state(), before, cfg.width);
                let pick = verify_row(logits, None, None, cfg.temperature, rng)?;
                self.prefill(&[pick.id])?;
                ids.push(pick.id);
            }
            if before == 0 {
                receipt.ttft = arrival.elapsed();
            }
            if let Some((_, _, l)) = &mut weighted {
                l.extend(&ids[before..]);
            }
            receipt.generate.push(pass.elapsed());
        }
        if let Some(totals) = &mut receipt.drafts {
            for counts in receipt.drafts_by_kind.values() {
                totals.proposed += counts.proposed;
                totals.accepted += counts.accepted;
            }
        }
        if let Some(m) = matcher {
            let now = Instant::now();
            let resumes = m.resumes() - initial;
            receipt.drafts.as_mut().unwrap().resumes = Some(resumes);
            if let Some(d) = receipt.drafts_by_kind.get_mut(&DraftKind::NgramCopy) {
                d.resumes = Some(resumes);
            }
            self.recycle(m);
            matcher_time += now.elapsed();
        }
        if cfg.return_token_ids {
            receipt.token_ids = Some(ids.clone());
        }
        receipt.elapsed = arrival.elapsed();
        Ok(Run {
            ids,
            receipt,
            attached,
            matcher_time: copy.then_some(matcher_time),
        })
    }
}
