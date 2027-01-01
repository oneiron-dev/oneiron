// SPDX-License-Identifier: Apache-2.0
#![forbid(unsafe_code)]
use neon_decode_room_turn::{
    cow_pool::{Background, Hybrid},
    generate::{Config, Target},
    session_score::{
        Reason, Reason::*, ScoreBatchTarget, ScoreRefusal, ScoreTarget, Tail, TailScore,
    },
    verify::Prng,
    CacheIdentity, CacheMode, Checkpoint, DraftKind, Pool, Result, Session,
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

fn fake_logits(s: Hybrid) -> Vec<f32> {
    (0..257)
        .map(|j| {
            let v = s.gdn[j % 4].rotate_left(j as u32) ^ s.conv[(j + s.phase as usize) % 4];
            (v as i32) as f32 / 1e8
        })
        .collect()
}

fn logprobs(state: Hybrid, labels: &[u32]) -> Vec<f32> {
    let logits = fake_logits(state);
    let peak = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max) as f64;
    let shifted = |x: f32| f64::from(x) - peak;
    let log_sum = logits.iter().map(|&x| shifted(x).exp()).sum::<f64>().ln();
    labels
        .iter()
        .map(|&i| (shifted(logits[i as usize]) - log_sum) as f32)
        .collect()
}

struct Scalar<F> {
    seen: Vec<Hybrid>,
    row: Vec<f32>,
    emit: F,
}

fn scalar<F: FnMut(usize, Hybrid) -> Vec<f32>>(vocab: usize, emit: F) -> Scalar<F> {
    Scalar {
        seen: vec![],
        row: vec![0.; vocab],
        emit,
    }
}

impl<F: FnMut(usize, Hybrid) -> Vec<f32>> ScoreTarget for Scalar<F> {
    fn vocab_size(&self) -> usize {
        self.row.len()
    }
    fn logits(&mut self, s: Hybrid) -> &[f32] {
        self.row = (self.emit)(self.seen.len(), s);
        self.seen.push(s);
        &self.row
    }
}

impl<F> Target for Scalar<F>
where
    Self: ScoreTarget,
{
    fn logits(&mut self, s: Hybrid, _: usize, _: usize) -> &[f32] {
        ScoreTarget::logits(self, s)
    }
}

fn fault_at_sixth(
    stop: Option<&AtomicBool>,
    bad: f32,
) -> Scalar<impl FnMut(usize, Hybrid) -> Vec<f32> + '_> {
    scalar(4, move |i, _| {
        let mut row = vec![0.; 4];
        if i == 5 {
            if let Some(flag) = stop {
                flag.store(true, Ordering::Release);
            } else {
                row[2] = bad; // Not a requested label.
            }
        }
        row
    })
}

fn refusal(tail: Option<usize>, reason: Reason) -> ScoreRefusal {
    ScoreRefusal { tail, reason }
}

enum Fault {
    Refuse(Option<usize>, Reason),
    Stop,
    ShortBatch,
    ShortRow,
    NonFinite,
}

#[derive(Default)]
struct Batch {
    calls: Vec<usize>,
    lanes: Vec<(usize, Hybrid, usize, Vec<u32>)>,
    fault: Option<(usize, Fault)>,
}

impl ScoreBatchTarget for Batch {
    fn vocab_size(&self) -> usize {
        257
    }
    fn score_batch(
        &mut self,
        prefix: usize,
        states: &[Hybrid],
        lengths: &[usize],
        labels: &[&[u32]],
        cancel: Option<&AtomicBool>,
    ) -> std::result::Result<Vec<Vec<f32>>, ScoreRefusal> {
        let pass = self.calls.len();
        self.calls.push(states.len());
        assert_eq!(states.len(), labels.len());
        assert_eq!(states.len(), lengths.len());
        let mut rows = Vec::new();
        for (lane, &state) in states.iter().enumerate() {
            self.lanes
                .push((prefix, state, lengths[lane], labels[lane].to_vec()));
            rows.push(logprobs(state, labels[lane]));
        }
        if let Some((_, fault)) = self.fault.as_ref().filter(|(at, _)| *at == pass) {
            match *fault {
                Fault::Refuse(tail, reason) => return Err(ScoreRefusal { tail, reason }),
                Fault::Stop => cancel.unwrap().store(true, Ordering::Release),
                Fault::ShortBatch => {
                    rows.pop();
                }
                Fault::ShortRow => {
                    rows[0].pop();
                }
                Fault::NonFinite => rows[0][0] = f32::NAN,
            }
        }
        Ok(rows)
    }
}

fn same(a: &TailScore, b: &TailScore) {
    assert_eq!(a.label_ids, b.label_ids);
    assert_eq!(a.tail_tokens, b.tail_tokens);
    let bits = |row: &TailScore| row.logprobs.iter().map(|p| p.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(a), bits(b));
}

struct Room {
    pool: Pool,
    session: Session,
    cp: Checkpoint,
}

impl Room {
    fn new(size: usize, ids: &[u32]) -> Result<Self> {
        let pool = Pool::new(size, 8)?;
        let session = pool.create(fixture(), ids)?;
        let cp = session.checkpoint()?;
        Ok(Self { pool, session, cp })
    }

    fn preflight(
        &self,
        pin: &Checkpoint,
        path: &[u32],
        rows: &[Tail],
        width: usize,
        tail: Option<usize>,
        reason: Reason,
    ) {
        let Self { pool, session, .. } = self;
        let before = pool.stats();
        let mut scalar = scalar(257, |_, s| fake_logits(s));
        let mut batch = Batch::default();
        let want = ScoreRefusal { tail, reason };
        let a = session.score(pin, path, rows, width, encode, &mut scalar, None);
        assert_eq!(a.unwrap_err(), want);
        assert!(scalar.seen.is_empty());
        assert_eq!(pool.stats(), before);
        let b = session.score_batched(pin, path, rows, width, encode, &mut batch, None);
        assert_eq!(b.unwrap_err(), want);
        assert!(batch.calls.is_empty());
        assert_eq!(pool.stats(), before);
    }

    fn paired(&self, path: &[u32], tails: &[Tail], width: usize, cached: usize) -> Vec<TailScore> {
        let before = self.pool.stats();
        let mut scalar = scalar(257, |_, s| fake_logits(s));
        let mut batch = Batch::default();
        let a = self
            .session
            .score(&self.cp, path, tails, width, encode, &mut scalar, None)
            .unwrap();
        assert_eq!(self.pool.stats(), before);
        let b = self
            .session
            .score_batched(&self.cp, path, tails, width, encode, &mut batch, None)
            .unwrap();
        assert_eq!(self.pool.stats(), before);

        let closing = tails.iter().map(|t| t.closing_tokens.len()).sum::<usize>();
        for out in [&a, &b] {
            let r = &out.receipt;
            assert_eq!(r.cached_tokens, cached);
            assert_eq!(r.prompt_tokens, path.len() - cached + closing);
            assert_eq!(r.num_passes, tails.len().div_ceil(width));
            assert_eq!(r.num_tails, tails.len());
            assert_eq!(out.results.len(), tails.len());
        }
        assert!(batch
            .calls
            .into_iter()
            .eq(tails.chunks(width).map(|pass| pass.len())));
        assert_eq!(scalar.seen.len(), tails.len());
        assert_eq!(batch.lanes.len(), tails.len());
        for (i, tail) in tails.iter().enumerate() {
            let cold = Hybrid::from_ids(&[path, &tail.closing_tokens].concat());
            let labels: Vec<_> = tail.labels.iter().flat_map(|s| encode(s)).collect();
            assert_eq!(scalar.seen[i], cold);
            assert_eq!(a.results[i].label_ids, labels);
            assert_eq!(a.results[i].logprobs.len(), labels.len());
            assert_eq!(a.results[i].tail_tokens, tail.closing_tokens.len());
            assert_eq!(
                batch.lanes[i],
                (path.len(), cold, tail.closing_tokens.len(), labels)
            );
            same(&a.results[i], &b.results[i]);
        }
        a.results
    }
}

pub(super) fn batched_matches_singles_and_scalar_score_bit_for_bit() -> Result<()> {
    let mut path: Vec<_> = (0..117).collect();
    let room = Room::new(16, &path)?;
    path[83] += 1; // Equal tokens after the first mismatch must not revive a hit.
    path.extend([10, 12, 13]);
    let tails = questions(37);
    let singles: Vec<_> = tails
        .iter()
        .map(|t| {
            room.paired(&path, std::slice::from_ref(t), 1, 83)
                .pop()
                .unwrap()
        })
        .collect();
    assert_ne!(singles[0].logprobs, singles[2].logprobs);
    for k in [1, 8, 32, 37] {
        for width in [4, 32, usize::MAX] {
            let mut rows = tails[..k].to_vec();
            let mut expected: Vec<_> = singles[..k].iter().collect();
            for _ in 0..2 {
                for (got, want) in room.paired(&path, &rows, width, 83).iter().zip(&expected) {
                    same(got, want);
                }
                rows.reverse();
                expected.reverse();
            }
        }
    }
    Ok(())
}

pub(super) fn actual_lcp_and_last_position_match_cold_replay_at_page_cuts() -> Result<()> {
    let rows = questions(3);
    for size in [16, 256] {
        let ids: Vec<_> = (0..2 * size as u32 + 3).collect();
        let room = Room::new(size, &ids)?;
        for cut in 0..=ids.len() {
            for suffix in [&[][..], &[997, 1, 1]] {
                room.paired(&[&ids[..cut], suffix].concat(), &rows, 2, cut);
            }
        }
    }
    Ok(())
}

pub(super) fn ordered_whole_vocab_natural_logs_and_read_only_receipt() -> Result<()> {
    let pool = Pool::new(16, 0)?;
    let room = pool.create(fixture(), &[])?;
    let cp = room.checkpoint()?;
    let rows = questions(1);
    let project = |path: &[u32], width, values: [f32; 4]| {
        let mut model = scalar(4, |_, _| values.to_vec());
        room.score(&cp, path, &rows, width, encode, &mut model, None)
    };
    let out = project(&[9, 8], 4, [0., 0., 0., -1000.]).unwrap();
    let row = &out.results[0];
    assert_eq!(row.label_ids, [3, 1]);
    assert_eq!(
        row.logprobs,
        [(-1000. - 3f64.ln()) as f32, -3f64.ln() as f32]
    );
    let json = out.receipt.json();
    assert_eq!(
        json,
        format!(
            r#"{{"prompt_tokens":3,"cached_tokens":0,"prefill_us":{},"num_tails":1,"num_passes":1}}"#,
            out.receipt.prefill_us
        )
    );
    println!("session.score receipt {json}");
    let out = project(&[], 1, [f32::MAX; 4]).unwrap();
    assert_eq!(out.results[0].logprobs, [-4f64.ln() as f32; 2]);
    let mut extreme = [f32::MAX; 4];
    extreme[3] = -f32::MAX;
    let err = project(&[], 1, extreme).unwrap_err();
    assert_eq!(err, refusal(Some(0), NonFiniteLogit));
    assert_eq!(pool.stats().live_pages, 0);
    Ok(())
}

pub(super) fn invalid_shape_or_unpublished_pin_does_not_read() -> Result<()> {
    let room = Room::new(16, &[1, 2])?;
    let other = room.pool.create(fixture(), &[1, 2])?;
    let mut tails = questions(1);
    room.preflight(&room.cp, &[], &[], 1, None, InvalidInput);
    room.preflight(&room.cp, &[], &tails, 0, None, InvalidInput);
    tails[0].closing_tokens.clear();
    room.preflight(&room.cp, &[], &tails, 1, Some(0), InvalidInput);
    room.session
        .suffix_commit(room.session.append(&room.cp, &[3])?)?;
    for pin in [&room.cp, &other.checkpoint()?] {
        room.preflight(pin, &[], &questions(1), 1, None, InvalidCheckpoint);
    }
    Ok(())
}

pub(super) fn batched_preflight_refusals_name_the_tail_and_skip_the_backend() -> Result<()> {
    let room = Room::new(16, &[9; 67])?;
    let mut tails = questions(10);
    for (labels, reason) in [
        (vec![], EmptyLabels),
        (vec![""], NotOneToken),
        (vec!["yes no"], NotOneToken),
        (vec!["yes", "also yes"], LabelsNotApart),
        (vec!["outside"], LabelOutOfVocab),
    ] {
        tails[8].labels = labels.into_iter().map(String::from).collect();
        room.preflight(&room.cp, &[9; 100], &tails, 4, Some(8), reason);
    }
    Ok(())
}

pub(super) fn scalar_projection_and_stop_faults_name_the_tail() -> Result<()> {
    let Room {
        pool,
        session: room,
        cp,
    } = Room::new(16, &[9; 67])?;
    let before = pool.stats();
    let path = [9; 100];
    let tails = questions(10);
    for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 0.] {
        let flag = AtomicBool::new(false);
        let stop = (bad == 0.).then_some(&flag);
        let mut model = fault_at_sixth(stop, bad);
        let result = room.score(&cp, &path, &tails, 4, encode, &mut model, stop);
        let reason = if stop.is_some() {
            Cancelled
        } else {
            NonFiniteLogit
        };
        assert_eq!(result.unwrap_err(), refusal(Some(5), reason));
        assert_eq!(model.seen.len(), 6);
        assert_eq!(pool.stats(), before);
    }
    cp.audit(&[9; 67])?;
    drop((room, cp));
    assert_eq!(pool.stats().live_pages, 0);
    Ok(())
}

pub(super) fn batched_backend_lane_maps_to_global_tail_across_passes() -> Result<()> {
    use Fault::*;
    let Room { pool, session, cp } = Room::new(16, &[9; 67])?;
    let before = pool.stats();
    let path = [9; 100];
    let check = |count, width, pass, fault, want| {
        let mut batch = Batch {
            fault: Some((pass, fault)),
            ..Batch::default()
        };
        let flag = AtomicBool::new(false);
        let tails = questions(count);
        let read =
            session.score_batched(&cp, &path, &tails, width, encode, &mut batch, Some(&flag));
        assert_eq!(read.unwrap_err(), want);
        assert_eq!(batch.calls.len(), pass + 1);
        assert_eq!(pool.stats(), before);
    };
    for (count, width) in [(1, 1), (3, 4), (4, 4), (8, 4), (10, 4), (37, 32)] {
        for (pass, start) in (0..count).step_by(width).enumerate() {
            let n = width.min(count - start);
            for reason in [NonFiniteLogit, Cancelled, InvalidInput] {
                for i in 0..n {
                    let fault = Refuse(Some(i), reason);
                    check(count, width, pass, fault, refusal(Some(start + i), reason));
                }
                check(
                    count,
                    width,
                    pass,
                    Refuse(None, reason),
                    refusal(None, reason),
                );
            }
            for lane in [n, usize::MAX] {
                let bad = Refuse(Some(lane), NonFiniteLogit);
                check(count, width, pass, bad, refusal(None, InvalidInput));
            }
            for (fault, tail, why) in [
                (ShortBatch, None, InvalidInput),
                (ShortRow, Some(start), InvalidInput),
                (NonFinite, Some(start), NonFiniteLogit),
                (Stop, Some(start), Cancelled),
            ] {
                check(count, width, pass, fault, refusal(tail, why));
            }
        }
    }
    let flag = AtomicBool::new(true);
    let mut batch = Batch::default();
    let rows = questions(10);
    let read = session.score_batched(&cp, &path, &rows, 4, encode, &mut batch, Some(&flag));
    assert_eq!(read.unwrap_err(), refusal(Some(0), Cancelled));
    assert!(batch.calls.is_empty());
    assert_eq!(pool.stats(), before);
    Ok(())
}

pub(super) fn no_trace_prepared_attach_staged_append_and_next_generation() -> Result<()> {
    for batched in [false, true] {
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

        let flag = AtomicBool::new(false);
        let (read, tail) = if batched {
            let mut target = Batch::default();
            room.score_batched(&cp, &path, &rows, 4, encode, &mut target, None)
                .unwrap();
            assert_eq!(pool.stats(), before);
            target.fault = Some((target.calls.len(), Fault::Stop));
            let read = room.score_batched(&cp, &path, &rows, 4, encode, &mut target, Some(&flag));
            (read, 0)
        } else {
            let mut target = scalar(257, |_, s| fake_logits(s));
            room.score(&cp, &path, &rows, 4, encode, &mut target, None)
                .unwrap();
            assert_eq!(pool.stats(), before);
            let mut stopped = fault_at_sixth(Some(&flag), 0.);
            let read = room.score(&cp, &path, &rows, 4, encode, &mut stopped, Some(&flag));
            (read, 5)
        };
        assert_eq!(read.unwrap_err(), refusal(Some(tail), Cancelled));
        assert_eq!(pool.stats(), before);
        assert_eq!(room.checkpoint()?.export()?, snap);
        let generate = |s: &Session, want: usize| -> Result<Vec<u32>> {
            let pin = s.checkpoint()?;
            let mut b = s.fork(&pin)?;
            let run = b.generate(
                Instant::now(),
                &board,
                &mut scalar(257, |_, s| fake_logits(s)),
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
    }
    Ok(())
}
