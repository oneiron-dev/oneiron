// SPDX-License-Identifier: Apache-2.0
#![forbid(unsafe_code)]
use neon_decode_room_turn::{
    cow_pool::{Background, Hybrid},
    generate::{Config, Target},
    session_score::{Reason, ScoreBatchTarget, ScoreRefusal, ScoreTarget, Tail},
    verify::Prng,
    CacheIdentity, CacheMode, DraftKind, Pool, Result, Session,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

fn fixture() -> CacheIdentity {
    CacheIdentity::fixture(CacheMode::Fp16, DraftKind::Plain)
}
fn encode(label: &str) -> Vec<u32> {
    match label {
        "yes" | "also yes" => vec![1],
        "no" => vec![3],
        "other" => vec![0],
        "outside" => vec![257],
        "" => vec![],
        _ => vec![1, 3],
    }
}
fn questions(k: usize) -> Vec<Tail> {
    (0..k)
        .map(|i| Tail {
            closing_tokens: (0..1 + (i * 23) % 83).map(|j| (7 * j + i) as u32).collect(),
            labels: if i % 2 == 0 {
                vec!["no".into(), "yes".into()]
            } else {
                vec!["other".into(), "yes".into(), "no".into()]
            },
        })
        .collect()
}

// Same deterministic row as the scalar model in tests/contracts/session_score.rs.
fn fake_logits(s: Hybrid) -> Vec<f32> {
    (0..257)
        .map(|j| {
            let v = s.gdn[j % 4].rotate_left(j as u32) ^ s.conv[(j + s.phase as usize) % 4];
            (v as i32) as f32 / 1e8
        })
        .collect()
}
fn label_logprobs(logits: &[f32], labels: &[u32]) -> Vec<f32> {
    let mut peak = f64::NEG_INFINITY;
    for &x in logits {
        peak = peak.max(f64::from(x));
    }
    let mut sum = 0.;
    for &x in logits {
        sum += (f64::from(x) - peak).exp();
    }
    let log_sum = sum.ln();
    labels
        .iter()
        .map(|&id| (f64::from(logits[id as usize]) - peak - log_sum) as f32)
        .collect()
}
fn batch_rows(states: &[Hybrid], label_ids: &[&[u32]]) -> Vec<Vec<f32>> {
    states
        .iter()
        .zip(label_ids)
        .map(|(s, labels)| label_logprobs(&fake_logits(*s), labels))
        .collect()
}

// Observe every projected position through the scalar interface.
#[derive(Default)]
struct Model {
    seen: Vec<Hybrid>,
    row: Vec<f32>,
}
impl ScoreTarget for Model {
    fn vocab_size(&self) -> usize {
        257
    }
    fn logits(&mut self, s: Hybrid) -> &[f32] {
        self.seen.push(s);
        self.row = fake_logits(s);
        &self.row
    }
}

#[derive(Debug)]
struct BatchCall {
    prefix_len: usize,
    states: Vec<Hybrid>,
    closing_lens: Vec<usize>,
    label_ids: Vec<Vec<u32>>,
}
#[derive(Default)]
struct BatchModel {
    calls: Vec<BatchCall>,
    row: Vec<f32>,
}
impl ScoreBatchTarget for BatchModel {
    fn vocab_size(&self) -> usize {
        257
    }
    fn score_batch(
        &mut self,
        prefix_len: usize,
        states: &[Hybrid],
        closing_lens: &[usize],
        label_ids: &[&[u32]],
        _cancel: Option<&AtomicBool>,
    ) -> std::result::Result<Vec<Vec<f32>>, ScoreRefusal> {
        self.calls.push(BatchCall {
            prefix_len,
            states: states.to_vec(),
            closing_lens: closing_lens.to_vec(),
            label_ids: label_ids.iter().map(|ids| ids.to_vec()).collect(),
        });
        Ok(batch_rows(states, label_ids))
    }
}
impl Target for BatchModel {
    fn logits(&mut self, s: Hybrid, _: usize, _: usize) -> &[f32] {
        self.row = fake_logits(s);
        &self.row
    }
}

struct RefusingBatch {
    calls: usize,
    fail_call: usize,
    lane: usize,
    reason: Reason,
}
impl ScoreBatchTarget for RefusingBatch {
    fn vocab_size(&self) -> usize {
        257
    }
    fn score_batch(
        &mut self,
        _prefix_len: usize,
        states: &[Hybrid],
        _closing_lens: &[usize],
        label_ids: &[&[u32]],
        _cancel: Option<&AtomicBool>,
    ) -> std::result::Result<Vec<Vec<f32>>, ScoreRefusal> {
        let call = self.calls;
        self.calls += 1;
        if call == self.fail_call {
            return Err(ScoreRefusal {
                tail: Some(self.lane),
                reason: self.reason,
            });
        }
        Ok(batch_rows(states, label_ids))
    }
}

struct StopBatch<'a> {
    flag: &'a AtomicBool,
    calls: usize,
    set_on_call: usize,
}
impl ScoreBatchTarget for StopBatch<'_> {
    fn vocab_size(&self) -> usize {
        257
    }
    fn score_batch(
        &mut self,
        _prefix_len: usize,
        states: &[Hybrid],
        _closing_lens: &[usize],
        label_ids: &[&[u32]],
        _cancel: Option<&AtomicBool>,
    ) -> std::result::Result<Vec<Vec<f32>>, ScoreRefusal> {
        if self.calls == self.set_on_call {
            self.flag.store(true, Ordering::Release);
        }
        self.calls += 1;
        Ok(batch_rows(states, label_ids))
    }
}

enum BadShape {
    OuterShort,
    InnerShort,
    NonFiniteRow,
}
struct BadShapeBatch {
    mode: BadShape,
}
impl ScoreBatchTarget for BadShapeBatch {
    fn vocab_size(&self) -> usize {
        257
    }
    fn score_batch(
        &mut self,
        _prefix_len: usize,
        states: &[Hybrid],
        _closing_lens: &[usize],
        label_ids: &[&[u32]],
        _cancel: Option<&AtomicBool>,
    ) -> std::result::Result<Vec<Vec<f32>>, ScoreRefusal> {
        let mut rows = batch_rows(states, label_ids);
        match self.mode {
            BadShape::OuterShort => {
                rows.pop();
            }
            BadShape::InnerShort => {
                rows[0].pop();
            }
            BadShape::NonFiniteRow => {
                rows[0][0] = f32::NAN;
            }
        }
        Ok(rows)
    }
}

pub(super) fn batched_matches_singles_and_scalar_score_bit_for_bit() -> Result<()> {
    let pool = Pool::new(16, 8)?;
    let ids: Vec<_> = (0..117).collect();
    let room = pool.create(fixture(), &ids)?;
    let cp = room.checkpoint()?;
    let before = pool.stats();
    let mut path = ids.clone();
    path[83] += 1; // not a page boundary; equal suffixes must not revive a hit
    path.extend([10, 12, 13]);
    let tails = questions(37);
    let mut singles = Vec::new();
    for tail in &tails {
        let full = [path.as_slice(), &tail.closing_tokens].concat();
        let mut scalar = Model::default();
        let scalar_read = room
            .score(
                &cp,
                &path,
                std::slice::from_ref(tail),
                1,
                encode,
                &mut scalar,
                None,
            )
            .unwrap();
        assert_eq!(scalar.seen, [Hybrid::from_ids(&full)]);
        let mut model = BatchModel::default();
        let mut read = room
            .score_batched(
                &cp,
                &path,
                std::slice::from_ref(tail),
                1,
                encode,
                &mut model,
                None,
            )
            .unwrap();
        assert_eq!(model.calls.len(), 1);
        assert_eq!(model.calls[0].prefix_len, path.len());
        assert_eq!(model.calls[0].closing_lens, [tail.closing_tokens.len()]);
        assert_eq!(model.calls[0].states, [Hybrid::from_ids(&full)]);
        let batched_single = read.results.pop().unwrap();
        let scalar_single = &scalar_read.results[0];
        assert_eq!(batched_single.label_ids, scalar_single.label_ids);
        assert!(batched_single
            .logprobs
            .iter()
            .map(|p| p.to_bits())
            .eq(scalar_single.logprobs.iter().map(|p| p.to_bits())));
        singles.push(batched_single);
    }
    assert_ne!(singles[0].logprobs, singles[2].logprobs);
    for k in [1, 8, 32, 37] {
        for width in [4, 32, usize::MAX] {
            for reverse in [false, true] {
                let mut rows = tails[..k].to_vec();
                if reverse {
                    rows.reverse();
                }
                let mut model = BatchModel::default();
                let read = room
                    .score_batched(&cp, &path, &rows, width, encode, &mut model, None)
                    .unwrap();
                assert_eq!(read.results.len(), k);
                assert_eq!(model.calls.len(), k.div_ceil(width));
                let mut base = 0;
                for call in &model.calls {
                    assert_eq!(call.prefix_len, path.len());
                    for (lane, state) in call.states.iter().enumerate() {
                        let row = base + lane;
                        let orig = if reverse { k - 1 - row } else { row };
                        assert_eq!(call.closing_lens[lane], rows[row].closing_tokens.len());
                        assert_eq!(call.label_ids[lane], singles[orig].label_ids);
                        let full = [path.as_slice(), &rows[row].closing_tokens].concat();
                        assert_eq!(*state, Hybrid::from_ids(&full));
                    }
                    base += call.states.len();
                }
                assert_eq!(base, k);
                let r = read.receipt;
                assert_eq!(r.cached_tokens, 83);
                assert_eq!(
                    r.prompt_tokens,
                    path.len() - 83 + rows.iter().map(|t| t.closing_tokens.len()).sum::<usize>()
                );
                assert_eq!((r.num_tails, r.num_passes), (k, k.div_ceil(width)));
                for (i, got) in read.results.iter().enumerate() {
                    let want = &singles[if reverse { k - 1 - i } else { i }];
                    assert_eq!(got.tail_tokens, rows[i].closing_tokens.len());
                    assert_eq!(got.label_ids, want.label_ids);
                    assert!(got
                        .logprobs
                        .iter()
                        .map(|p| p.to_bits())
                        .eq(want.logprobs.iter().map(|p| p.to_bits())));
                }
                assert_eq!(pool.stats(), before);
            }
        }
    }
    Ok(())
}

pub(super) fn batched_actual_lcp_and_last_position_match_cold_replay() -> Result<()> {
    for size in [16, 256] {
        let pool = Pool::new(size, 4)?;
        let ids: Vec<_> = (0..2 * size as u32 + 3).collect();
        let room = pool.create(fixture(), &ids)?;
        let cp = room.checkpoint()?;
        let before = pool.stats();
        let rows = questions(3);
        for cut in [0, 1, size - 1, size, size + 1, 2 * size, ids.len()] {
            let mut path = ids[..cut].to_vec();
            for suffix in [&[][..], &[997, 1, 1]] {
                path.extend(suffix);
                let mut model = BatchModel::default();
                let out = room
                    .score_batched(&cp, &path, &rows, 2, encode, &mut model, None)
                    .unwrap();
                assert_eq!(out.receipt.cached_tokens, cut);
                assert_eq!(out.receipt.num_passes, 2);
                let seen: Vec<Hybrid> = model.calls.iter().flat_map(|c| c.states.clone()).collect();
                assert_eq!(seen.len(), rows.len());
                for (row, state) in rows.iter().zip(&seen) {
                    let full = [path.as_slice(), &row.closing_tokens].concat();
                    assert_eq!(*state, Hybrid::from_ids(&full));
                }
                assert_eq!(pool.stats(), before);
            }
        }
    }
    Ok(())
}

pub(super) fn batched_preflight_refusals_name_the_tail_and_skip_the_backend() -> Result<()> {
    let pool = Pool::new(16, 8)?;
    let room = pool.create(fixture(), &[9; 67])?;
    let cp = room.checkpoint()?;
    let before = pool.stats();
    let path = [9; 100];
    for (labels, reason) in [
        (vec![], Reason::EmptyLabels),
        (vec![""], Reason::NotOneToken),
        (vec!["yes no"], Reason::NotOneToken),
        (vec!["yes", "also yes"], Reason::LabelsNotApart),
        (vec!["outside"], Reason::LabelOutOfVocab),
    ] {
        let mut tails = questions(10);
        tails[8].labels = labels.into_iter().map(String::from).collect();
        let mut model = BatchModel::default();
        let err = room
            .score_batched(&cp, &path, &tails, 4, encode, &mut model, None)
            .unwrap_err();
        assert_eq!(
            err,
            ScoreRefusal {
                tail: Some(8),
                reason
            }
        );
        assert!(model.calls.is_empty());
        assert_eq!(pool.stats(), before);
    }
    Ok(())
}

pub(super) fn batched_invalid_shape_or_unpublished_pin_does_not_read() -> Result<()> {
    let pool = Pool::new(16, 0)?;
    let room = pool.create(fixture(), &[1, 2])?;
    let other = pool.create(fixture(), &[1, 2])?;
    let cp = room.checkpoint()?;
    let mut model = BatchModel::default();
    let tails = questions(1);
    for (rows, width) in [(&tails[..0], 1), (&tails[..], 0)] {
        let err = room
            .score_batched(&cp, &[], rows, width, encode, &mut model, None)
            .unwrap_err();
        assert_eq!(err.reason, Reason::InvalidInput);
    }
    room.suffix_commit(room.append(&cp, &[3])?)?;
    for bad in [cp, other.checkpoint()?] {
        let err = room
            .score_batched(&bad, &[], &tails, 1, encode, &mut model, None)
            .unwrap_err();
        assert_eq!(err.reason, Reason::InvalidCheckpoint);
    }
    assert!(model.calls.is_empty());
    Ok(())
}

pub(super) fn batched_backend_lane_maps_to_global_tail_across_passes() -> Result<()> {
    let pool = Pool::new(16, 8)?;
    let room = pool.create(fixture(), &[9; 67])?;
    let cp = room.checkpoint()?;
    let before = pool.stats();
    let path = [9; 100];
    let tails = questions(10);
    let mut model = RefusingBatch {
        calls: 0,
        fail_call: 1,
        lane: 1,
        reason: Reason::NonFiniteLogit,
    };
    let err = room
        .score_batched(&cp, &path, &tails, 4, encode, &mut model, None)
        .unwrap_err();
    assert_eq!(
        err,
        ScoreRefusal {
            tail: Some(5),
            reason: Reason::NonFiniteLogit
        }
    );
    assert_eq!(model.calls, 2);
    assert_eq!(pool.stats(), before);

    let tails = questions(37);
    let mut model = RefusingBatch {
        calls: 0,
        fail_call: 1,
        lane: 0,
        reason: Reason::Cancelled,
    };
    let err = room
        .score_batched(&cp, &path, &tails, 32, encode, &mut model, None)
        .unwrap_err();
    assert_eq!(
        err,
        ScoreRefusal {
            tail: Some(32),
            reason: Reason::Cancelled
        }
    );
    assert_eq!(model.calls, 2);
    assert_eq!(pool.stats(), before);

    let tails = questions(3);
    let mut model = RefusingBatch {
        calls: 0,
        fail_call: 0,
        lane: 3,
        reason: Reason::NonFiniteLogit,
    };
    let err = room
        .score_batched(&cp, &path, &tails, 4, encode, &mut model, None)
        .unwrap_err();
    assert_eq!(
        err,
        ScoreRefusal {
            tail: None,
            reason: Reason::InvalidInput
        }
    );
    assert_eq!(pool.stats(), before);
    Ok(())
}

pub(super) fn batched_bad_backend_rows_refuse_wholly() -> Result<()> {
    let pool = Pool::new(16, 8)?;
    let room = pool.create(fixture(), &[9; 67])?;
    let cp = room.checkpoint()?;
    let before = pool.stats();
    let path = [9; 100];
    let tails = questions(3);
    for (mode, want) in [
        (
            BadShape::OuterShort,
            ScoreRefusal {
                tail: None,
                reason: Reason::InvalidInput,
            },
        ),
        (
            BadShape::InnerShort,
            ScoreRefusal {
                tail: Some(0),
                reason: Reason::InvalidInput,
            },
        ),
        (
            BadShape::NonFiniteRow,
            ScoreRefusal {
                tail: Some(0),
                reason: Reason::NonFiniteLogit,
            },
        ),
    ] {
        let mut model = BadShapeBatch { mode };
        let err = room
            .score_batched(&cp, &path, &tails, 4, encode, &mut model, None)
            .unwrap_err();
        assert_eq!(err, want);
        assert_eq!(pool.stats(), before);
    }
    Ok(())
}

pub(super) fn batched_cancel_before_and_during_passes_refuses_wholly() -> Result<()> {
    let pool = Pool::new(16, 8)?;
    let room = pool.create(fixture(), &[9; 67])?;
    let cp = room.checkpoint()?;
    let before = pool.stats();
    let path = [9; 100];
    let tails = questions(10);

    let flag = AtomicBool::new(true);
    let mut model = BatchModel::default();
    let err = room
        .score_batched(&cp, &path, &tails, 4, encode, &mut model, Some(&flag))
        .unwrap_err();
    assert_eq!(
        err,
        ScoreRefusal {
            tail: Some(0),
            reason: Reason::Cancelled
        }
    );
    assert!(model.calls.is_empty());
    assert_eq!(pool.stats(), before);

    let flag = AtomicBool::new(false);
    let mut model = StopBatch {
        flag: &flag,
        calls: 0,
        set_on_call: 1,
    };
    let err = room
        .score_batched(&cp, &path, &tails, 4, encode, &mut model, Some(&flag))
        .unwrap_err();
    assert_eq!(
        err,
        ScoreRefusal {
            tail: Some(4),
            reason: Reason::Cancelled
        }
    );
    assert_eq!(model.calls, 2);
    assert_eq!(pool.stats(), before);
    Ok(())
}

pub(super) fn batched_no_trace_prepared_attach_staged_append_and_next_generation() -> Result<()> {
    let pool = Pool::new(16, 4)?;
    let ids: Vec<_> = (0..77).collect();
    let room = pool.create(fixture(), &ids)?;
    let cp = room.checkpoint()?;
    let snap = cp.export()?;
    let stage = room.append(&cp, &[50333])?;
    let board: Vec<_> = (100..163).collect();
    let policy = Background {
        chunk: 16,
        priority: 1,
    };
    assert!(room.prepare(&cp, board.clone(), policy)?.join()?);
    let before = pool.stats();
    let rows = questions(10);
    let mut path = ids.clone();
    path[19] = 99;
    room.score_batched(
        &cp,
        &path,
        &rows,
        4,
        encode,
        &mut BatchModel::default(),
        None,
    )
    .unwrap();
    assert_eq!(pool.stats(), before);
    let flag = AtomicBool::new(false);
    let mut model = StopBatch {
        flag: &flag,
        calls: 0,
        set_on_call: 0,
    };
    let err = room
        .score_batched(&cp, &path, &rows, 4, encode, &mut model, Some(&flag))
        .unwrap_err();
    assert_eq!(
        err,
        ScoreRefusal {
            tail: Some(0),
            reason: Reason::Cancelled
        }
    );
    assert_eq!(pool.stats(), before);
    assert_eq!(room.checkpoint()?.export()?, snap);
    let generate = |s: &Session, want: usize| -> Result<Vec<u32>> {
        let pin = s.checkpoint()?;
        let mut b = s.fork(&pin)?;
        let run = b.generate(
            Instant::now(),
            &board,
            &mut BatchModel::default(),
            None,
            Config {
                count: 48,
                width: 4,
                temperature: 0.,
                draft_kinds: Some(vec![DraftKind::NgramCopy]),
                return_token_ids: false,
            },
            &mut Prng::new(11),
        )?;
        assert_eq!(run.attached, want);
        b.audit(&[ids.as_slice(), &board, &run.ids].concat())?;
        Ok(run.ids)
    };
    let after = generate(&room, board.len())?;
    let clean = pool.create(fixture(), &ids)?;
    assert_eq!(after, generate(&clean, 0)?);
    let published = room.suffix_commit(stage)?;
    published.audit(&[ids.as_slice(), &[50333]].concat())?;
    drop((clean, published, cp, room));
    assert_eq!(pool.stats().live_pages, 0);
    Ok(())
}
