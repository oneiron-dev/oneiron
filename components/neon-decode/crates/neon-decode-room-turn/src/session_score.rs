// SPDX-License-Identifier: Apache-2.0
//! `session.score`: a read of final positions, not a set of generations.
//! The caller has rendered the prompts into an exact shared token prefix and
//! closing tokens (including the generation prompt). No label IDs go in.
use crate::{cow_pool::Hybrid, Checkpoint, Session};
use std::{
    collections::HashSet,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

#[derive(Clone, Debug)]
pub struct Tail {
    pub closing_tokens: Vec<u32>,
    pub labels: Vec<String>,
}

/// A raw, unmasked row in token-ID order. Implementations may reuse scratch,
/// but the values must depend only on this state and the pinned model.
pub trait ScoreTarget {
    fn vocab_size(&self) -> usize;
    fn logits(&mut self, state: Hybrid) -> &[f32];
}

/// Batched analogue of `ScoreTarget` for `Session::score_batched`.
///
/// `prefix_len` is the length of the shared path, before any closing
/// tokens. `states[lane]` has already been stepped through that lane's
/// closing tokens at positions `prefix_len` onward, and `closing_lens`
/// and `label_ids` are in the same lane order. Every label ID has been
/// validated as a single in-vocabulary token, apart within its tail.
///
/// Return one row per lane: `rows[lane][j]` is the natural-log
/// probability of `label_ids[lane][j]` under the full-vocabulary
/// normalization for that lane, in label order. Row and lane counts
/// must match the inputs exactly. A lane's values must depend only on
/// that lane's state and labels and the pinned model, never on the
/// batch width, lane position, or neighbouring lanes.
///
/// The backend owns the whole-vocabulary scan: any non-finite logit,
/// on a label row or not, must refuse the whole call with
/// `ScoreRefusal { tail: Some(lane), reason: NonFiniteLogit }` using
/// the pass-local lane index. `Session::score_batched` remaps that
/// lane to the global tail index. A refusal with `tail: None` is
/// call-level and passes through unchanged. Poll `cancel` at backend
/// boundaries and refuse with `Reason::Cancelled` the same way.
pub trait ScoreBatchTarget {
    fn vocab_size(&self) -> usize;
    fn score_batch(
        &mut self,
        prefix_len: usize,
        states: &[Hybrid],
        closing_lens: &[usize],
        label_ids: &[&[u32]],
        cancel: Option<&AtomicBool>,
    ) -> Result<Vec<Vec<f32>>, ScoreRefusal>;
}

/// Map a pass-local backend refusal to its global request tail.
/// A lane outside the pass, or arithmetic overflow, is a backend
/// contract violation and becomes a call-level `InvalidInput`.
fn global_refusal(base: usize, pass_len: usize, refusal: ScoreRefusal) -> ScoreRefusal {
    match refusal.tail {
        None => refusal,
        Some(lane) if lane < pass_len => match base.checked_add(lane) {
            Some(tail) => ScoreRefusal {
                tail: Some(tail),
                reason: refusal.reason,
            },
            None => ScoreRefusal {
                tail: None,
                reason: Reason::InvalidInput,
            },
        },
        Some(_) => ScoreRefusal {
            tail: None,
            reason: Reason::InvalidInput,
        },
    }
}

#[derive(Debug, PartialEq)]
pub struct TailScore {
    pub label_ids: Vec<u32>,
    pub logprobs: Vec<f32>,
    pub tail_tokens: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ScoreReceipt {
    /// New work: the shared remainder once, plus all closing tokens.
    pub prompt_tokens: usize,
    pub cached_tokens: usize,
    pub prefill_us: u128,
    pub num_tails: usize,
    pub num_passes: usize,
}
impl ScoreReceipt {
    pub fn json(&self) -> String {
        format!(
            r#"{{"prompt_tokens":{},"cached_tokens":{},"prefill_us":{},"num_tails":{},"num_passes":{}}}"#,
            self.prompt_tokens,
            self.cached_tokens,
            self.prefill_us,
            self.num_tails,
            self.num_passes
        )
    }
}

#[derive(Debug)]
pub struct ScoreOutput {
    pub results: Vec<TailScore>,
    pub receipt: ScoreReceipt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    InvalidCheckpoint,
    InvalidInput,
    NotOneToken,
    LabelsNotApart,
    EmptyLabels,
    LabelOutOfVocab,
    NonFiniteLogit,
    Cancelled,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScoreRefusal {
    /// Zero-based request index, never a pass-local lane. None for call-level errors.
    pub tail: Option<usize>,
    pub reason: Reason,
}
fn at(tail: usize, reason: Reason) -> ScoreRefusal {
    ScoreRefusal {
        tail: Some(tail),
        reason,
    }
}
fn poll(cancel: Option<&AtomicBool>, tail: usize) -> Result<(), ScoreRefusal> {
    if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
        return Err(at(tail, Reason::Cancelled));
    }
    Ok(())
}

// Fixed vocabulary order, independent of the number, lengths and order of
// neighbouring rows. Subtract the max *before* the log normalizer, even for
// very large equal logits. Never take ln of an underflowed label probability.
fn logprobs(
    logits: &[f32],
    labels: &[u32],
    tail: usize,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<f32>, ScoreRefusal> {
    let mut peak = f64::NEG_INFINITY;
    for chunk in logits.chunks(1024) {
        poll(cancel, tail)?;
        for &x in chunk {
            if !x.is_finite() {
                return Err(at(tail, Reason::NonFiniteLogit));
            }
            peak = peak.max(f64::from(x));
        }
    }
    let mut sum = 0.;
    for chunk in logits.chunks(1024) {
        poll(cancel, tail)?;
        for &x in chunk {
            sum += (f64::from(x) - peak).exp();
        }
    }
    let log_sum = sum.ln();
    let mut out = Vec::with_capacity(labels.len());
    for &id in labels {
        let lp = (f64::from(logits[id as usize]) - peak - log_sum) as f32;
        if !lp.is_finite() {
            return Err(at(tail, Reason::NonFiniteLogit));
        }
        out.push(lp);
    }
    Ok(out)
}

impl Session {
    /// Read from a published pin. The tokenizer callback encodes a label alone
    /// without special tokens. A deadline can set the same flag as a stop.
    /// The pin is checked at admission; no session lock spans a callback.
    #[allow(clippy::too_many_arguments)]
    pub fn score(
        &self,
        cp: &Checkpoint,
        shared_path: &[u32],
        tails: &[Tail],
        max_batch_width: usize,
        mut encode_label_alone: impl FnMut(&str) -> Vec<u32>,
        target: &mut dyn ScoreTarget,
        cancel: Option<&AtomicBool>,
    ) -> Result<ScoreOutput, ScoreRefusal> {
        let start = Instant::now();
        self.check(cp).map_err(|_| ScoreRefusal {
            tail: None,
            reason: Reason::InvalidCheckpoint,
        })?;
        if tails.is_empty() || max_batch_width == 0 {
            return Err(ScoreRefusal {
                tail: None,
                reason: Reason::InvalidInput,
            });
        }
        poll(cancel, 0)?;
        let vocab = target.vocab_size();
        let mut results = Vec::with_capacity(tails.len());
        let mut tail_tokens = 0;
        // Preflight every label before projecting even the first row.
        for (i, tail) in tails.iter().enumerate() {
            poll(cancel, i)?;
            if tail.labels.is_empty() {
                return Err(at(i, Reason::EmptyLabels));
            }
            if shared_path.is_empty() && tail.closing_tokens.is_empty() {
                return Err(at(i, Reason::InvalidInput));
            }
            let mut label_ids = Vec::with_capacity(tail.labels.len());
            let mut seen = HashSet::with_capacity(tail.labels.len());
            for label in &tail.labels {
                let ids = encode_label_alone(label);
                poll(cancel, i)?;
                let &[id] = ids.as_slice() else {
                    return Err(at(i, Reason::NotOneToken));
                };
                if id as usize >= vocab {
                    return Err(at(i, Reason::LabelOutOfVocab));
                }
                if !seen.insert(id) {
                    return Err(at(i, Reason::LabelsNotApart));
                }
                label_ids.push(id);
            }
            tail_tokens += tail.closing_tokens.len();
            results.push(TailScore {
                label_ids,
                logprobs: Vec::new(),
                tail_tokens: tail.closing_tokens.len(),
            });
        }

        let cached_tokens = cp
            .ids()
            .iter()
            .zip(shared_path)
            .take_while(|(a, b)| a == b)
            .count();
        let mut shared = cp.state_at(cached_tokens);
        for (pos, &id) in shared_path.iter().enumerate().skip(cached_tokens) {
            poll(cancel, 0)?;
            shared.step(id, pos);
        }

        let mut num_passes = 0;
        for pass in tails.chunks(max_batch_width) {
            let base = num_passes * max_batch_width;
            num_passes += 1;
            // Only recurrent state is private to a lane. No page, staging
            // slot, speculative journal, matcher or sampler participates.
            let mut states = vec![shared; pass.len()];
            let depth = pass.iter().map(|t| t.closing_tokens.len()).max().unwrap();
            for pos in 0..depth {
                for (lane, tail) in pass.iter().enumerate() {
                    if let Some(&id) = tail.closing_tokens.get(pos) {
                        poll(cancel, base + lane)?;
                        states[lane].step(id, shared_path.len() + pos);
                    }
                }
            }
            for (lane, state) in states.into_iter().enumerate() {
                let i = base + lane;
                poll(cancel, i)?;
                let logits = target.logits(state);
                poll(cancel, i)?;
                if logits.len() != vocab {
                    return Err(at(i, Reason::InvalidInput));
                }
                results[i].logprobs = logprobs(logits, &results[i].label_ids, i, cancel)?;
                poll(cancel, i)?;
            }
        }
        Ok(ScoreOutput {
            results,
            receipt: ScoreReceipt {
                prompt_tokens: shared_path.len() - cached_tokens + tail_tokens,
                cached_tokens,
                prefill_us: start.elapsed().as_micros(),
                num_tails: tails.len(),
                num_passes,
            },
        })
    }

    /// Batched read from a published pin, with one backend call per pass.
    /// Preflight, the exact token prefix match, the shared remainder, the
    /// receipt, and the no-trace guarantee match `Session::score`. Only
    /// recurrent state is private to a lane. No page, staging slot,
    /// speculative journal, matcher or sampler participates, so pool
    /// counters, the checkpoint, a prepared tail, and a staged append
    /// are all untouched, and a post-score fork and generate matches a
    /// room where no score call happened.
    #[allow(clippy::too_many_arguments)]
    pub fn score_batched(
        &self,
        cp: &Checkpoint,
        shared_path: &[u32],
        tails: &[Tail],
        max_batch_width: usize,
        mut encode_label_alone: impl FnMut(&str) -> Vec<u32>,
        target: &mut dyn ScoreBatchTarget,
        cancel: Option<&AtomicBool>,
    ) -> Result<ScoreOutput, ScoreRefusal> {
        let start = Instant::now();
        self.check(cp).map_err(|_| ScoreRefusal {
            tail: None,
            reason: Reason::InvalidCheckpoint,
        })?;
        if tails.is_empty() || max_batch_width == 0 {
            return Err(ScoreRefusal {
                tail: None,
                reason: Reason::InvalidInput,
            });
        }
        poll(cancel, 0)?;
        let vocab = target.vocab_size();
        let mut results = Vec::with_capacity(tails.len());
        let mut tail_tokens = 0;
        // Preflight every label before projecting even the first row.
        for (i, tail) in tails.iter().enumerate() {
            poll(cancel, i)?;
            if tail.labels.is_empty() {
                return Err(at(i, Reason::EmptyLabels));
            }
            if shared_path.is_empty() && tail.closing_tokens.is_empty() {
                return Err(at(i, Reason::InvalidInput));
            }
            let mut label_ids = Vec::with_capacity(tail.labels.len());
            let mut seen = HashSet::with_capacity(tail.labels.len());
            for label in &tail.labels {
                let ids = encode_label_alone(label);
                poll(cancel, i)?;
                let &[id] = ids.as_slice() else {
                    return Err(at(i, Reason::NotOneToken));
                };
                if id as usize >= vocab {
                    return Err(at(i, Reason::LabelOutOfVocab));
                }
                if !seen.insert(id) {
                    return Err(at(i, Reason::LabelsNotApart));
                }
                label_ids.push(id);
            }
            tail_tokens += tail.closing_tokens.len();
            results.push(TailScore {
                label_ids,
                logprobs: Vec::new(),
                tail_tokens: tail.closing_tokens.len(),
            });
        }

        let cached_tokens = cp
            .ids()
            .iter()
            .zip(shared_path)
            .take_while(|(a, b)| a == b)
            .count();
        let mut shared = cp.state_at(cached_tokens);
        for (pos, &id) in shared_path.iter().enumerate().skip(cached_tokens) {
            poll(cancel, 0)?;
            shared.step(id, pos);
        }

        let mut num_passes = 0;
        for pass in tails.chunks(max_batch_width) {
            let base = num_passes * max_batch_width;
            num_passes += 1;
            poll(cancel, base)?;
            let mut states = vec![shared; pass.len()];
            let depth = pass.iter().map(|t| t.closing_tokens.len()).max().unwrap();
            for pos in 0..depth {
                for (lane, tail) in pass.iter().enumerate() {
                    if let Some(&id) = tail.closing_tokens.get(pos) {
                        poll(cancel, base + lane)?;
                        states[lane].step(id, shared_path.len() + pos);
                    }
                }
            }
            poll(cancel, base)?;
            let closing_lens: Vec<usize> =
                pass.iter().map(|t| t.closing_tokens.len()).collect();
            let label_ids: Vec<&[u32]> = results[base..base + pass.len()]
                .iter()
                .map(|row| row.label_ids.as_slice())
                .collect();
            let rows = target
                .score_batch(shared_path.len(), &states, &closing_lens, &label_ids, cancel)
                .map_err(|refusal| global_refusal(base, pass.len(), refusal))?;
            if rows.len() != pass.len() {
                return Err(ScoreRefusal {
                    tail: None,
                    reason: Reason::InvalidInput,
                });
            }
            for (lane, row) in rows.into_iter().enumerate() {
                let i = base + lane;
                poll(cancel, i)?;
                if row.len() != results[i].label_ids.len() {
                    return Err(at(i, Reason::InvalidInput));
                }
                if row.iter().any(|x| !x.is_finite()) {
                    return Err(at(i, Reason::NonFiniteLogit));
                }
                results[i].logprobs = row;
                poll(cancel, i)?;
            }
        }
        Ok(ScoreOutput {
            results,
            receipt: ScoreReceipt {
                prompt_tokens: shared_path.len() - cached_tokens + tail_tokens,
                cached_tokens,
                prefill_us: start.elapsed().as_micros(),
                num_tails: tails.len(),
                num_passes,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{global_refusal, Reason, ScoreRefusal};

    fn refusal(tail: Option<usize>, reason: Reason) -> ScoreRefusal {
        ScoreRefusal { tail, reason }
    }

    #[test]
    fn pass_local_lane_maps_to_global_tail() {
        assert_eq!(
            global_refusal(32, 5, refusal(Some(0), Reason::NonFiniteLogit)),
            refusal(Some(32), Reason::NonFiniteLogit)
        );
        assert_eq!(
            global_refusal(32, 5, refusal(Some(4), Reason::Cancelled)),
            refusal(Some(36), Reason::Cancelled)
        );
        assert_eq!(
            global_refusal(0, 1, refusal(None, Reason::InvalidInput)),
            refusal(None, Reason::InvalidInput)
        );
    }

    #[test]
    fn out_of_pass_lane_is_call_level_invalid_input() {
        assert_eq!(
            global_refusal(4, 4, refusal(Some(4), Reason::NonFiniteLogit)),
            refusal(None, Reason::InvalidInput)
        );
        assert_eq!(
            global_refusal(usize::MAX, 2, refusal(Some(1), Reason::NonFiniteLogit)),
            refusal(None, Reason::InvalidInput)
        );
    }
}
