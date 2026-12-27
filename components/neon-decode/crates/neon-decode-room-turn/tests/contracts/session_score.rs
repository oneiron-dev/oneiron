// SPDX-License-Identifier: Apache-2.0
#![forbid(unsafe_code)]
use neon_decode_room_turn::{
    cow_pool::{Background, Hybrid},
    generate::{Config, Target},
    session_score::{Reason, ScoreRefusal, ScoreTarget, Tail},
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

// Observe every projected position. Values depend on the actual frontier,
// including both the convolution ring and the recurrent state.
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
        self.row.clear();
        self.row.extend((0..257).map(|j| {
            let v = s.gdn[j % 4].rotate_left(j as u32) ^ s.conv[(j + s.phase as usize) % 4];
            (v as i32) as f32 / 1e8
        }));
        &self.row
    }
}
impl Target for Model {
    fn logits(&mut self, s: Hybrid, _: usize, _: usize) -> &[f32] {
        ScoreTarget::logits(self, s)
    }
}

pub(super) fn singles_match_packed_reversed_and_ragged_passes_bit_for_bit() -> Result<()> {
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
        let mut target = Model::default();
        let mut read = room
            .score(
                &cp,
                &path,
                std::slice::from_ref(tail),
                1,
                encode,
                &mut target,
                None,
            )
            .unwrap();
        let full = [path.as_slice(), &tail.closing_tokens].concat();
        assert_eq!(target.seen, [Hybrid::from_ids(&full)]);
        singles.push(read.results.pop().unwrap());
    }
    assert_ne!(singles[0].logprobs, singles[2].logprobs);
    for k in [1, 8, 32, 37] {
        for width in [4, 32, usize::MAX] {
            for reverse in [false, true] {
                let mut rows = tails[..k].to_vec();
                if reverse {
                    rows.reverse();
                }
                let mut target = Model::default();
                let read = room
                    .score(&cp, &path, &rows, width, encode, &mut target, None)
                    .unwrap();
                assert_eq!(read.results.len(), k);
                assert_eq!(target.seen.len(), k);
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

pub(super) fn actual_lcp_and_last_position_match_cold_replay_at_page_cuts() -> Result<()> {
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
                let mut target = Model::default();
                let out = room
                    .score(&cp, &path, &rows, 2, encode, &mut target, None)
                    .unwrap();
                assert_eq!(out.receipt.cached_tokens, cut);
                for (row, state) in rows.iter().zip(&target.seen) {
                    let full = [path.as_slice(), &row.closing_tokens].concat();
                    assert_eq!(*state, Hybrid::from_ids(&full));
                }
                assert_eq!(pool.stats(), before);
            }
        }
    }
    Ok(())
}

struct Fixed([f32; 4]);
impl ScoreTarget for Fixed {
    fn vocab_size(&self) -> usize {
        self.0.len()
    }
    fn logits(&mut self, _: Hybrid) -> &[f32] {
        &self.0
    }
}
pub(super) fn ordered_whole_vocab_natural_logs_and_read_only_receipt() -> Result<()> {
    let pool = Pool::new(16, 0)?;
    let room = pool.create(fixture(), &[])?;
    let cp = room.checkpoint()?;
    let rows = questions(1);
    let mut model = Fixed([0., 0., 0., -1000.]);
    let out = room
        .score(&cp, &[9, 8], &rows, 4, encode, &mut model, None)
        .unwrap();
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
    model.0 = [f32::MAX; 4];
    let out = room
        .score(&cp, &[], &rows, 1, encode, &mut model, None)
        .unwrap();
    assert_eq!(out.results[0].logprobs, [-4f64.ln() as f32; 2]);
    model.0[3] = -f32::MAX;
    let err = room
        .score(&cp, &[], &rows, 1, encode, &mut model, None)
        .unwrap_err();
    assert_eq!(
        err,
        ScoreRefusal {
            tail: Some(0),
            reason: Reason::NonFiniteLogit
        }
    );
    assert_eq!(pool.stats().live_pages, 0);
    Ok(())
}

struct Fault<'a> {
    reads: usize,
    stop: Option<&'a AtomicBool>,
    bad: f32,
    row: [f32; 4],
}
impl ScoreTarget for Fault<'_> {
    fn vocab_size(&self) -> usize {
        self.row.len()
    }
    fn logits(&mut self, _: Hybrid) -> &[f32] {
        if self.reads == 5 {
            if let Some(flag) = self.stop {
                flag.store(true, Ordering::Release);
            } else {
                self.row[2] = self.bad; // not a requested label
            }
        }
        self.reads += 1;
        &self.row
    }
}

pub(super) fn late_label_projection_and_stop_faults_refuse_everything_and_name_the_tail() -> Result<()> {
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
        let mut model = Model::default();
        let err = room
            .score(&cp, &path, &tails, 4, encode, &mut model, None)
            .unwrap_err();
        assert_eq!(
            err,
            ScoreRefusal {
                tail: Some(8),
                reason
            }
        );
        assert!(model.seen.is_empty());
        assert_eq!(pool.stats(), before);
    }
    let tails = questions(10);
    for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 0.] {
        let flag = AtomicBool::new(false);
        let stop = (bad == 0.).then_some(&flag);
        let mut model = Fault {
            reads: 0,
            stop,
            bad,
            row: [0.; 4],
        };
        let err = room
            .score(&cp, &path, &tails, 4, encode, &mut model, stop)
            .unwrap_err();
        let reason = if stop.is_some() {
            Reason::Cancelled
        } else {
            Reason::NonFiniteLogit
        };
        assert_eq!(
            err,
            ScoreRefusal {
                tail: Some(5),
                reason
            }
        );
        assert_eq!(model.reads, 6); // second lane in pass two
        assert_eq!(pool.stats(), before);
    }
    cp.audit(&[9; 67])?;
    drop((room, cp));
    assert_eq!(pool.stats().live_pages, 0);
    Ok(())
}

pub(super) fn no_trace_prepared_attach_staged_append_and_next_generation() -> Result<()> {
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
    room.score(&cp, &path, &rows, 4, encode, &mut Model::default(), None)
        .unwrap();
    assert_eq!(pool.stats(), before);
    let flag = AtomicBool::new(false);
    let mut model = Fault {
        reads: 0,
        stop: Some(&flag),
        bad: 0.,
        row: [0.; 4],
    };
    let err = room
        .score(&cp, &path, &rows, 4, encode, &mut model, Some(&flag))
        .unwrap_err();
    assert_eq!(err.reason, Reason::Cancelled);
    assert_eq!(pool.stats(), before);
    assert_eq!(room.checkpoint()?.export()?, snap);
    let generate = |s: &Session, want: usize| -> Result<Vec<u32>> {
        let pin = s.checkpoint()?;
        let mut b = s.fork(&pin)?;
        let run = b.generate(
            Instant::now(),
            &board,
            &mut Model::default(),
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

pub(super) fn invalid_shape_or_unpublished_pin_does_not_read() -> Result<()> {
    let pool = Pool::new(16, 0)?;
    let room = pool.create(fixture(), &[1, 2])?;
    let other = pool.create(fixture(), &[1, 2])?;
    let cp = room.checkpoint()?;
    let mut target = Model::default();
    let tails = questions(1);
    for (rows, width) in [(&tails[..0], 1), (&tails[..], 0)] {
        let err = room
            .score(&cp, &[], rows, width, encode, &mut target, None)
            .unwrap_err();
        assert_eq!(err.reason, Reason::InvalidInput);
    }
    room.suffix_commit(room.append(&cp, &[3])?)?;
    for bad in [cp, other.checkpoint()?] {
        let err = room
            .score(&bad, &[], &tails, 1, encode, &mut target, None)
            .unwrap_err();
        assert_eq!(err.reason, Reason::InvalidCheckpoint);
    }
    assert!(target.seen.is_empty());
    Ok(())
}
