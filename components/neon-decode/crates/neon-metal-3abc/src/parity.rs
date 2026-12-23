// SPDX-License-Identifier: Apache-2.0
//! Identical workload and correctness checks in cargo test and before timing.
use super::*;
use neon_decode_room_turn::{
    session_score::{ScoreOutput, Tail},
    CacheIdentity, CacheMode, Checkpoint, DraftKind, Pool, Session,
};

pub struct Board {
    session: Session,
    pin: Checkpoint,
    shared: Vec<u32>,
    tails: Vec<Tail>,
}
fn encode(label: &str) -> Vec<u32> {
    label.parse::<u32>().into_iter().collect()
}
impl Board {
    pub fn new(depth: usize, vocab: usize) -> Result<Self, String> {
        let pool = Pool::new(16, 8)?;
        let shared: Vec<_> = (0..depth)
            .map(|i| ((i * 137 + 71) % vocab) as u32)
            .collect();
        let session = pool.create(
            CacheIdentity::fixture(CacheMode::Q8_0, DraftKind::Plain),
            &shared,
        )?;
        let pin = session.checkpoint()?;
        let tails = (0..37)
            .map(|i| Tail {
                closing_tokens: (0..1 + i % 5)
                    .map(|j| ((17 * i + 61 * j + 3) % vocab) as u32)
                    .collect(),
                labels: vec!["3".into(), (vocab - 2).to_string(), (vocab / 2).to_string()],
            })
            .collect();
        Ok(Self {
            session,
            pin,
            shared,
            tails,
        })
    }
    fn read(
        &self,
        tails: &[Tail],
        target: &mut dyn ScoreBatchTarget,
    ) -> Result<ScoreOutput, String> {
        self.session
            .score_batched(
                &self.pin,
                &self.shared,
                tails,
                MAX_BATCH_WIDTH,
                encode,
                target,
                None,
            )
            .map_err(|r| format!("unexpected refusal: {r:?}"))
    }
    /// The timed region ends as soon as all outputs (including receipts)
    /// return. Do not inspect, compare, or discard any row before then.
    pub fn run(
        &self,
        ctx: &mut Neon3abcContext,
        k: usize,
        legacy: bool,
    ) -> Result<Vec<ScoreOutput>, String> {
        if legacy {
            let mut a = ctx.legacy();
            self.tails[..k]
                .chunks(1)
                .map(|row| self.read(row, &mut a))
                .collect()
        } else {
            Ok(vec![self.read(&self.tails[..k], &mut ctx.engine())?])
        }
    }
    pub fn bits(&self, out: &[ScoreOutput], k: usize, legacy: bool) -> Result<Vec<u32>, String> {
        if out.len() != if legacy { k } else { 1 } {
            return Err("call count".into());
        }
        let mut bits = Vec::new();
        let mut i = 0;
        for call in out {
            let r = &call.receipt;
            let rows = if legacy { 1 } else { k };
            if r.cached_tokens != self.shared.len()
                || r.num_tails != rows
                || r.num_passes != rows.div_ceil(MAX_BATCH_WIDTH)
                || call.results.len() != rows
                || r.prompt_tokens != call.results.iter().map(|x| x.tail_tokens).sum::<usize>()
            {
                return Err(format!("receipt: {r:?}"));
            }
            for row in &call.results {
                if row.label_ids
                    != self.tails[i]
                        .labels
                        .iter()
                        .flat_map(|l| encode(l))
                        .collect::<Vec<_>>()
                    || row.tail_tokens != self.tails[i].closing_tokens.len()
                    || row.logprobs.len() != 3
                    || row.logprobs.iter().any(|x| !x.is_finite())
                {
                    return Err("row coverage".into());
                }
                bits.extend(row.logprobs.iter().map(|v| v.to_bits()));
                i += 1;
            }
        }
        Ok(bits)
    }
}

/// Run both independent C99 paths on the complete token frontier (no
/// checkpoint/LCP shortcut). The double path rounds only at layer boundaries.
fn oracle(
    ctx: &mut Neon3abcContext,
    b: &Board,
    t: &Tail,
    legacy: bool,
) -> Result<([u32; 3], f64), String> {
    let state = Hybrid::from_ids(&[&b.shared[..], &t.closing_tokens].concat());
    let ids: Vec<_> = t.labels.iter().flat_map(|l| encode(l)).collect();
    let row = Row::new(state, t.closing_tokens.len(), &ids);
    let mut y = Scores {
        nf: u32::MAX,
        lp: [f32::NAN; 64],
    };
    let mut d = [f64::NAN; 64];
    let mut ms = 0.;
    for mode in [1, 2] {
        // One complete input, result row, and reference label workspace.
        let rc = unsafe {
            nm_score(
                ctx.h.raw(),
                b.shared.len() as u32,
                1,
                legacy.into(),
                mode,
                &row,
                &mut y,
                d.as_mut_ptr(),
                &mut ms,
                None,
                ptr::null_mut(),
            )
        };
        if rc != 0 || y.nf != 0 {
            return Err("oracle error".into());
        }
    }
    let mut worst = 0f64;
    for (lp, wide) in y.lp.iter().zip(d).take(3) {
        let diff = (f64::from(*lp) - wide).abs();
        if !diff.is_finite() || diff >= 1e-5 {
            return Err(format!("reference error {diff}"));
        }
        worst = worst.max(diff);
    }
    Ok((std::array::from_fn(|i| y.lp[i].to_bits()), worst))
}

/// Each of 1..=37, both directions, checked against both a standalone
/// Session read and that tail's exact C composite. No float == comparisons.
pub fn matrix(ctx: &mut Neon3abcContext) -> Result<(f64, Vec<[usize; 3]>), String> {
    let mut coverage = Vec::new();
    let b = Board::new(33, 257)?;
    ctx.freeze_inputs()?;
    let mut expected = Vec::new();
    let mut worst = 0f64;
    for t in &b.tails {
        for legacy in [false, true] {
            let (ref_bits, diff) = oracle(ctx, &b, t, legacy)?;
            worst = worst.max(diff);
            let single = std::slice::from_ref(t);
            let y = if legacy {
                b.read(single, &mut ctx.legacy())?
            } else {
                b.read(single, &mut ctx.engine())?
            };
            if y.results[0]
                .logprobs
                .iter()
                .map(|x| x.to_bits())
                .ne(ref_bits)
            {
                return Err(format!("C99 single mismatch legacy={legacy}"));
            }
            if !legacy {
                expected.push(ref_bits);
            }
        }
    }
    if expected.windows(2).all(|p| p[0] == p[1]) {
        return Err("degenerate matrix".into());
    }
    for k in 1..=37 {
        let mut tails = b.tails[..k].to_vec();
        for rev in [false, true] {
            if rev {
                tails.reverse();
            }
            let y = b.read(&tails, &mut ctx.engine())?;
            if y.receipt.num_passes != k.div_ceil(32) || y.results.len() != k {
                return Err("pass count".into());
            }
            coverage.push([k, usize::from(rev), y.receipt.num_passes]);
            for (i, r) in y.results.iter().enumerate() {
                if r.logprobs
                    .iter()
                    .map(|x| x.to_bits())
                    .ne(expected[if rev { k - 1 - i } else { i }])
                {
                    return Err(format!("invariance K={k} rev={rev} row={i}"));
                }
            }
        }
    }
    ctx.check_inputs()?;
    Ok((worst, coverage))
}

pub struct Vectors {
    q: Vec<f32>,
    k: Vec<f32>,
    v: Vec<f32>,
    gate: Vec<f32>,
}
impl Vectors {
    pub fn fixture() -> Self {
        let mut s = 31337u32;
        let mut vector = |n| {
            (0..n)
                .map(|_| {
                    s ^= s << 13;
                    s ^= s >> 17;
                    s ^= s << 5;
                    (s as i32) as f32 / 2147483648.
                })
                .collect()
        };
        Self {
            q: vector(32768),
            k: vector(8192),
            v: vector(8192),
            gate: vector(32768),
        }
    }
    pub fn input(&self, base: u32, width: u32, q8: bool) -> DecodeInput<'_> {
        let n = width as usize * 4096;
        DecodeInput {
            base,
            width,
            q8,
            q: &self.q[..n],
            key: &self.k[..n / 4],
            value: &self.v[..n / 4],
            gate: Some(&self.gate[..n]),
        }
    }
}
pub fn decode_edges() -> Result<(f64, Vec<[u32; 4]>), String> {
    let mut coverage = Vec::new();
    let mut session = DecodeSdpaSession::edges()?;
    let data = Vectors::fixture();
    let mut worst = 0f64;
    for q8 in [false, true] {
        for w in [1, 8] {
            for base in [0, 1, 15, 16, 17, 31, 32, 129] {
                let x = data.input(base, w, q8);
                for splits in [1, 8, 32, 64, 128] {
                    worst = worst.max(session.dispatch(&x, false, splits, 1, true)?.max_error);
                    coverage.push([w, q8.into(), base, splits]);
                }
                worst = worst.max(session.dispatch(&x, true, 0, 1, true)?.max_error);
            }
        }
    }
    Ok((worst, coverage))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_widths_both_directions_vs_c99_and_double() -> Result<(), String> {
        matrix(&mut Neon3abcContext::small()?).map(drop)
    }
    #[test]
    fn answer4_including_empty_prefix_and_chunked_reads() -> Result<(), String> {
        proof::answer4(&mut Neon3abcContext::small()?)
    }
    #[test]
    fn model_frontiers_ragged_and_checked() -> Result<(), String> {
        let mut c = Neon3abcContext::small()?;
        let mut b = Board::new(19, 257)?;
        b.tails[0].closing_tokens.resize(301, 9);
        let fixture = b.run(&mut c, 1, false)?;
        c.set_projection(|s, _, n| {
            Ok(ScoreFrontier {
                query: vec![0.25; 256],
                gate: vec![0.; 256],
                key: vec![0.; n * 64],
                value: vec![(s.gdn[0] as i32) as f32 / 2147483648.; n * 64],
            })
        });
        let one = b.run(&mut c, 1, false)?;
        let packed = b.run(&mut c, 17, false)?;
        assert_ne!(one[0].results[0], fixture[0].results[0]);
        assert_eq!(one[0].results[0], packed[0].results[0]);
        c.set_projection(|_, _, _| {
            Ok(ScoreFrontier {
                query: vec![],
                gate: vec![],
                key: vec![],
                value: vec![],
            })
        });
        assert!(b.run(&mut c, 1, false).is_err());
        Ok(())
    }
    #[test]
    fn sdpa_ffi_edges() -> Result<(), String> {
        decode_edges().map(drop)
    }
    #[test]
    fn label_windows_are_whole_vocab_reads() -> Result<(), String> {
        let mut c = Neon3abcContext::small()?;
        let mut b = Board::new(17, 257)?;
        let three = b.run(&mut c, 2, false)?;
        b.tails[1].labels.extend((4..100).map(|x| x.to_string()));
        let many = b.run(&mut c, 2, false)?;
        assert_eq!(many[0].results[1].logprobs.len(), 99);
        for i in 0..2 {
            assert!(many[0].results[i].logprobs[..3]
                .iter()
                .map(|x| x.to_bits())
                .eq(three[0].results[i].logprobs.iter().map(|x| x.to_bits())));
        }
        Ok(())
    }
}
