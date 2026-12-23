// SPDX-License-Identifier: Apache-2.0
//! Answer-4 proof for the batched room read on the small context.
//!
//! The entry point is `answer4`. It drives the real
//! `Session::score_batched` entry point with the same argument shape as
//! `Session::score`, except that the target is the batched engine
//! supplied by the context. Labels in every fault case avoid vocab
//! row 256, so a refusal there proves the scan covers non-label rows.
//!
//! Every scenario, success or refusal, ends with the same no-trace
//! finale: pool counters and the checkpoint snapshot are unchanged by
//! the read, a prepared board still attaches in full, a staged suffix
//! still commits, and a forked generation matches a clean room that
//! never performed a read.

use crate::{
    generate::DecodeProjection, DecodeInput, DecodeSdpaSession, Neon3abcContext, ScoreEngine3abc,
};
use neon_decode_room_turn::{
    cow_pool::{Append, Background, Hybrid, PoolStats},
    generate::Config,
    session_score::{Reason, ScoreBatchTarget, ScoreOutput, ScoreRefusal, Tail, TailScore},
    snapshot_oirs::Snapshot,
    verify::Prng,
    CacheIdentity, CacheMode, Checkpoint, DraftKind, Pool, Session,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

const MAX_WIDTH: usize = 32;

fn map_room<T>(value: neon_decode_room_turn::Result<T>) -> Result<T, String> {
    value.map_err(|e| e.to_string())
}

fn require(cond: bool, msg: &str) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(msg.to_string())
    }
}

fn identity() -> CacheIdentity {
    CacheIdentity::fixture(CacheMode::Q8_0, DraftKind::Plain)
}

fn encode_label(label: &str) -> Vec<u32> {
    match label {
        "yes" | "also yes" => vec![1],
        "no" => vec![3],
        "other" => vec![0],
        "outside" => vec![257],
        "" => vec![],
        _ => vec![1, 3],
    }
}

fn make_tails(k: usize) -> Vec<Tail> {
    (0..k)
        .map(|i| {
            let closing_len = 1 + (i * 23) % 83;
            Tail {
                closing_tokens: (0..closing_len).map(|j| (7 * j + i) as u32).collect(),
                labels: if i % 2 == 0 {
                    vec!["no".to_string(), "yes".to_string()]
                } else {
                    vec!["other".to_string(), "yes".to_string(), "no".to_string()]
                },
            }
        })
        .collect()
}

fn shared_path() -> Vec<u32> {
    let mut path: Vec<u32> = (0..77).collect();
    path[19] = 99;
    path
}

struct Fixture {
    pool: Pool,
    room: Session,
    cp: Checkpoint,
    stage: Append,
    board: Vec<u32>,
    staged_ids: Vec<u32>,
    base_ids: Vec<u32>,
    before_stats: PoolStats,
    before_snap: Snapshot,
}

fn fixture() -> Result<Fixture, String> {
    let pool = map_room(Pool::new(16, 8))?;
    let base_ids: Vec<u32> = (0..77).collect();
    let room = map_room(pool.create(identity(), &base_ids))?;
    let cp = map_room(room.checkpoint())?;
    let board: Vec<u32> = (100..140).collect();
    let job = map_room(room.prepare(
        &cp,
        board.clone(),
        Background {
            chunk: 16,
            priority: 1,
        },
    ))?;
    if !map_room(job.join())? {
        return Err("prepared board did not finish".to_string());
    }
    let staged_ids = vec![50333];
    let stage = map_room(Session::append(&room, &cp, &staged_ids))?;
    let before_snap = map_room(cp.export())?;
    Ok(Fixture {
        before_stats: pool.stats(),
        pool,
        room,
        cp,
        stage,
        board,
        staged_ids,
        base_ids,
        before_snap,
    })
}

/// Deterministic conformance projection. For the row-oriented room loop
/// W=8 replays the previous seven frontiers and reads only the last row;
/// Suite 1 separately measures a complete W=8 window in one FFI call.
struct RoomProjection {
    prompt: usize,
    states: Vec<Hybrid>,
    q: Vec<f32>,
    k: Vec<f32>,
    v: Vec<f32>,
    logits: Vec<f32>,
}
impl RoomProjection {
    fn new(cp: &Checkpoint, board: &[u32]) -> Self {
        let mut ids = cp.ids();
        ids.extend_from_slice(board);
        let mut states = Vec::new();
        for end in ids.len() - 7..ids.len() {
            states.push(Hybrid::from_ids(&ids[..end]));
        }
        Self {
            prompt: ids.len(),
            states,
            q: Vec::new(),
            k: Vec::new(),
            v: Vec::new(),
            logits: Vec::new(),
        }
    }
}
impl DecodeProjection for RoomProjection {
    fn window(
        &mut self,
        state: Hybrid,
        index: usize,
        width: usize,
    ) -> Result<(DecodeInput<'_>, usize), String> {
        if index + 7 != self.states.len() || !matches!(width, 1 | 8) {
            return Err("bad generation frontier".into());
        }
        self.states.push(state);
        self.q.clear();
        self.k.clear();
        self.v.clear();
        for s in &self.states[self.states.len() - width..] {
            let project = |j: usize| {
                let v = s.gdn[j % 4].rotate_left(j as u32)
                    ^ s.conv[(j + s.phase as usize) % 4].wrapping_mul(1 + j as u32);
                (v as i32) as f32 / 2147483648.
            };
            self.q.extend((0..4096).map(project));
            self.k.extend((4096..5120).map(project));
            self.v.extend((5120..6144).map(project));
        }
        Ok((
            DecodeInput {
                base: (self.prompt + index - width) as u32,
                width: width as u32,
                q8: true,
                q: &self.q,
                key: &self.k,
                value: &self.v,
                gate: None,
            },
            width - 1,
        ))
    }
    fn readout(&mut self, _: Hybrid, _: usize, row: &[f32]) -> &[f32] {
        self.logits.clear();
        self.logits.extend_from_slice(&row[..257]);
        &self.logits
    }
}

fn generate_ids(
    room: &Session,
    cp: &Checkpoint,
    board: &[u32],
    want_attached: usize,
    width: usize,
) -> Result<Vec<u32>, String> {
    let mut branch = map_room(room.fork(cp))?;
    let mut sdpa = DecodeSdpaSession::edges()?;
    let mut target = sdpa.target(RoomProjection::new(cp, board));
    let mut rng = Prng::new(11);
    let run = map_room(branch.generate(
        Instant::now(),
        board,
        &mut target,
        None,
        Config {
            count: 12,
            width,
            temperature: 0.,
            draft_kinds: Some(vec![DraftKind::NgramCopy]),
            return_token_ids: false,
        },
        &mut rng,
    ))?;
    require(
        run.attached == want_attached,
        &format!(
            "generate attached {} tokens, want {want_attached}",
            run.attached
        ),
    )?;
    let ids = run.ids.clone();
    let mut expected = cp.ids();
    expected.extend_from_slice(board);
    expected.extend_from_slice(&ids);
    map_room(branch.audit(&expected))?;
    branch.discard();
    Ok(ids)
}

/// No-trace finale, run after every scenario. The read must have left
/// pool counters, the published checkpoint, and its snapshot exactly
/// as captured. The prepared board and the staged suffix are then
/// consumed deliberately: full attachment and a successful commit
/// prove neither was disturbed, and the forked generation must match
/// a clean room token for token.
fn finish_no_trace(fx: Fixture) -> Result<(), String> {
    let Fixture {
        pool,
        room,
        cp,
        stage,
        board,
        staged_ids,
        base_ids,
        before_stats,
        before_snap,
    } = fx;
    require(pool.stats() == before_stats, "score changed pool counters")?;
    let snap_now = map_room(cp.export())?;
    require(snap_now == before_snap, "score changed checkpoint snapshot")?;
    let current = map_room(room.checkpoint())?;
    require(
        current.epoch() == cp.epoch(),
        "score changed checkpoint epoch",
    )?;
    require(
        map_room(current.export())? == before_snap,
        "published checkpoint changed during score",
    )?;
    require(
        current.ids() == base_ids && cp.ids() == base_ids,
        "score changed checkpoint ids",
    )?;
    let clean_pool = map_room(Pool::new(16, 4))?;
    let clean_room = map_room(clean_pool.create(identity(), &base_ids))?;
    let clean_cp = map_room(clean_room.checkpoint())?;
    let want_ids = generate_ids(&clean_room, &clean_cp, &board, 0, 1)?;
    let got_ids = generate_ids(&room, &cp, &board, board.len(), 1)?;
    require(
        got_ids == want_ids,
        "post-score generation differs from clean room",
    )?;
    let published = map_room(room.suffix_commit(stage))?;
    let mut committed = base_ids.clone();
    committed.extend_from_slice(&staged_ids);
    map_room(published.audit(&committed))?;
    require(
        published.epoch() == cp.epoch() + 1,
        "staged suffix commit did not publish the next epoch",
    )?;
    require(
        map_room(room.checkpoint())?.epoch() == published.epoch(),
        "published checkpoint is not the current checkpoint",
    )?;
    Ok(())
}

fn score_plain(
    ctx: &mut Neon3abcContext,
    room: &Session,
    cp: &Checkpoint,
    shared: &[u32],
    tails: &[Tail],
    width: usize,
    cancel: Option<&AtomicBool>,
) -> Result<ScoreOutput, ScoreRefusal> {
    let mut engine = ctx.engine();
    room.score_batched(cp, shared, tails, width, encode_label, &mut engine, cancel)
}

fn require_refusal(
    got: &ScoreRefusal,
    tail: Option<usize>,
    reason: Reason,
    what: &str,
) -> Result<(), String> {
    require(
        got.tail == tail && got.reason == reason,
        &format!(
            "{what}: refusal tail={:?} reason={:?}, want tail={tail:?} reason={reason:?}",
            got.tail, got.reason
        ),
    )
}

fn require_receipt(
    out: &ScoreOutput,
    cached: usize,
    prompt: usize,
    num_tails: usize,
    num_passes: usize,
    what: &str,
) -> Result<(), String> {
    require(
        out.receipt.cached_tokens == cached
            && out.receipt.prompt_tokens == prompt
            && out.receipt.num_tails == num_tails
            && out.receipt.num_passes == num_passes,
        &format!(
            "{what}: receipt {:?}, want cached={cached} prompt={prompt} tails={num_tails} passes={num_passes}",
            out.receipt
        ),
    )
}

fn require_finite(results: &[TailScore], what: &str) -> Result<(), String> {
    for row in results {
        for &x in &row.logprobs {
            require(x.is_finite(), &format!("{what}: non-finite logprob"))?;
        }
    }
    Ok(())
}

fn result_bits(results: &[TailScore]) -> Vec<u32> {
    let mut bits = Vec::new();
    for row in results {
        bits.extend(row.logprobs.iter().map(|x| x.to_bits()));
    }
    bits
}

/// Wrapper around the context engine. It counts backend passes and,
/// in faulting mode, refuses one chosen pass with a pass-local lane,
/// exactly as a backend refusing its own scan would. The session
/// remapping of that lane to a global tail is what the faulting mode
/// exercises; real engine faults are exercised separately through
/// fault injection and the armed cancel on the context itself.
struct PassWrapper<'a> {
    engine: ScoreEngine3abc<'a>,
    calls: usize,
    fault_pass: Option<usize>,
    fault_lane: usize,
    fault_reason: Reason,
}

impl<'a> PassWrapper<'a> {
    fn counting(engine: ScoreEngine3abc<'a>) -> Self {
        Self {
            engine,
            calls: 0,
            fault_pass: None,
            fault_lane: 0,
            fault_reason: Reason::NonFiniteLogit,
        }
    }

    fn faulting(
        engine: ScoreEngine3abc<'a>,
        fault_pass: usize,
        fault_lane: usize,
        fault_reason: Reason,
    ) -> Self {
        Self {
            engine,
            calls: 0,
            fault_pass: Some(fault_pass),
            fault_lane,
            fault_reason,
        }
    }
}

impl ScoreBatchTarget for PassWrapper<'_> {
    fn vocab_size(&self) -> usize {
        self.engine.vocab_size()
    }

    fn score_batch(
        &mut self,
        prefix_len: usize,
        states: &[Hybrid],
        closing_lens: &[usize],
        label_ids: &[&[u32]],
        cancel: Option<&AtomicBool>,
    ) -> Result<Vec<Vec<f32>>, ScoreRefusal> {
        let pass = self.calls;
        self.calls += 1;
        if self.fault_pass == Some(pass) {
            return Err(ScoreRefusal {
                tail: Some(self.fault_lane),
                reason: self.fault_reason,
            });
        }
        self.engine
            .score_batch(prefix_len, states, closing_lens, label_ids, cancel)
    }
}

/// A refusal that must be decided before any backend pass runs:
/// checkpoint admission, call shape, label preflight, or a cancel
/// flag that is already set on entry.
fn expect_backend_free_refusal(
    ctx: &mut Neon3abcContext,
    fx: Fixture,
    cp: Checkpoint,
    shared: &[u32],
    tails: &[Tail],
    width: usize,
    cancel: Option<&AtomicBool>,
    want_tail: Option<usize>,
    want_reason: Reason,
    what: &str,
) -> Result<(), String> {
    let mut wrapper = PassWrapper::counting(ctx.engine());
    let result = fx.room.score_batched(
        &cp,
        shared,
        tails,
        width,
        encode_label,
        &mut wrapper,
        cancel,
    );
    let calls = wrapper.calls;
    drop(wrapper);
    let err = match result {
        Ok(_) => return Err(format!("{what}: score unexpectedly succeeded")),
        Err(e) => e,
    };
    require_refusal(&err, want_tail, want_reason, what)?;
    require(
        calls == 0,
        &format!("{what}: backend score_batch called {calls} times"),
    )?;
    finish_no_trace(fx)
}

fn expect_wrapper_fault(
    ctx: &mut Neon3abcContext,
    fx: Fixture,
    shared: &[u32],
    tails: &[Tail],
    width: usize,
    fault_pass: usize,
    fault_lane: usize,
    fault_reason: Reason,
    want_tail: usize,
    want_calls: usize,
    what: &str,
) -> Result<(), String> {
    let mut wrapper = PassWrapper::faulting(ctx.engine(), fault_pass, fault_lane, fault_reason);
    let result = fx.room.score_batched(
        &fx.cp,
        shared,
        tails,
        width,
        encode_label,
        &mut wrapper,
        None,
    );
    let calls = wrapper.calls;
    drop(wrapper);
    let err = match result {
        Ok(_) => return Err(format!("{what}: score unexpectedly succeeded")),
        Err(e) => e,
    };
    require_refusal(&err, Some(want_tail), fault_reason, what)?;
    require(
        calls == want_calls,
        &format!("{what}: backend passes {calls}, want {want_calls}"),
    )?;
    finish_no_trace(fx)
}

fn non_label_fault_case(
    ctx: &mut Neon3abcContext,
    value: f32,
    want_bits: &[u32],
    what: &str,
) -> Result<(), String> {
    let fx = fixture()?;
    let shared = shared_path();
    let tails = make_tails(3);
    for tail in &tails {
        for label in &tail.labels {
            for id in encode_label(label) {
                require(id != 256, "test label unexpectedly uses fault row 256")?;
            }
        }
    }
    ctx.inject_non_label(value)?;
    let result = score_plain(ctx, &fx.room, &fx.cp, &shared, &tails, MAX_WIDTH, None);
    ctx.clear_fault();
    let err = match result {
        Ok(_) => return Err(format!("{what}: faulted score unexpectedly succeeded")),
        Err(e) => e,
    };
    require_refusal(&err, Some(0), Reason::NonFiniteLogit, what)?;
    let out = match score_plain(ctx, &fx.room, &fx.cp, &shared, &tails, MAX_WIDTH, None) {
        Ok(o) => o,
        Err(e) => {
            return Err(format!(
                "{what}: rescore after clear refused tail={:?} reason={:?}",
                e.tail, e.reason
            ))
        }
    };
    require(
        result_bits(&out.results).as_slice() == want_bits,
        &format!("{what}: rescore bits differ from clean baseline"),
    )?;
    require_finite(&out.results, what)?;
    finish_no_trace(fx)
}

fn armed_cancel_case(
    ctx: &mut Neon3abcContext,
    want_bits: &[u32],
    what: &str,
) -> Result<(), String> {
    let fx = fixture()?;
    let shared = shared_path();
    let tails = make_tails(3);
    let baseline_out = match score_plain(ctx, &fx.room, &fx.cp, &shared, &tails, MAX_WIDTH, None) {
        Ok(o) => o,
        Err(e) => {
            return Err(format!(
                "{what}: baseline refused tail={:?} reason={:?}",
                e.tail, e.reason
            ))
        }
    };
    let baseline = result_bits(&baseline_out.results);
    require(
        baseline.as_slice() == want_bits,
        &format!("{what}: baseline bits differ from clean baseline"),
    )?;
    let flag = AtomicBool::new(false);
    ctx.cancel_after_layer(7);
    let result = score_plain(
        ctx,
        &fx.room,
        &fx.cp,
        &shared,
        &tails,
        MAX_WIDTH,
        Some(&flag),
    );
    let err = match result {
        Ok(_) => return Err(format!("{what}: cancelled score unexpectedly succeeded")),
        Err(e) => e,
    };
    require_refusal(&err, Some(0), Reason::Cancelled, what)?;
    require(
        flag.load(Ordering::Acquire),
        &format!("{what}: armed pass did not set the cancel flag"),
    )?;
    let fresh = AtomicBool::new(false);
    let out = match score_plain(
        ctx,
        &fx.room,
        &fx.cp,
        &shared,
        &tails,
        MAX_WIDTH,
        Some(&fresh),
    ) {
        Ok(o) => o,
        Err(e) => {
            return Err(format!(
                "{what}: recovery refused tail={:?} reason={:?}",
                e.tail, e.reason
            ))
        }
    };
    require(
        result_bits(&out.results).as_slice() == baseline.as_slice(),
        &format!("{what}: recovery bits differ from baseline"),
    )?;
    require(
        !fresh.load(Ordering::Acquire),
        &format!("{what}: recovery pass set a fresh cancel flag"),
    )?;
    require_finite(&out.results, what)?;
    finish_no_trace(fx)
}

fn snapshot_cross_toggle_case(ctx: &mut Neon3abcContext, want_bits: &[u32]) -> Result<(), String> {
    let fx = fixture()?;
    let snap = map_room(fx.cp.export())?;
    require(
        snap == fx.before_snap,
        "fixture snapshot differs from captured snapshot",
    )?;
    let copy_id = CacheIdentity::fixture(CacheMode::Q8_0, DraftKind::NgramCopy);
    let other_pool = map_room(Pool::new(16, 4))?;
    let restored = map_room(other_pool.import(&copy_id, &fx.base_ids, &snap.bytes, snap.sha256))?;
    let restored_cp = map_room(restored.checkpoint())?;
    require(
        map_room(restored_cp.export())? == snap,
        "restored snapshot differs after copy toggle",
    )?;
    let before_other = other_pool.stats();
    let shared = shared_path();
    let tails = make_tails(3);
    let out = match score_plain(
        ctx,
        &restored,
        &restored_cp,
        &shared,
        &tails,
        MAX_WIDTH,
        None,
    ) {
        Ok(o) => o,
        Err(e) => {
            return Err(format!(
                "restored score refused tail={:?} reason={:?}",
                e.tail, e.reason
            ))
        }
    };
    require(
        result_bits(&out.results).as_slice() == want_bits,
        "restored score bits differ from original room",
    )?;
    require_finite(&out.results, "restored score")?;
    require(
        other_pool.stats() == before_other,
        "restored score changed pool counters",
    )?;
    require(
        map_room(restored_cp.export())? == snap,
        "restored score changed restored snapshot",
    )?;
    let mtp_id = CacheIdentity::fixture(CacheMode::Q8_0, DraftKind::Mtp);
    require(
        other_pool
            .import(&mtp_id, &fx.base_ids, &snap.bytes, snap.sha256)
            .is_err(),
        "weighted identity unexpectedly imported plain snapshot",
    )?;
    let mut wrong_mode = copy_id.clone();
    wrong_mode.cache_mode = CacheMode::Fp16;
    require(
        other_pool
            .import(&wrong_mode, &fx.base_ids, &snap.bytes, snap.sha256)
            .is_err(),
        "wrong cache mode unexpectedly imported snapshot",
    )?;
    drop(restored_cp);
    drop(restored);
    finish_no_trace(fx)
}

/// Answer-4 proof on the small context, for both the live and the
/// CPU-oracle test and bench entry points. Success cases cover the
/// receipt at prefix lengths 0, 77, and 129 plus a chunked call; the
/// refusal cases cover every refusal reason, a non-label fault on
/// row 256 for both NaN and infinity, an armed mid-pass cancel, a
/// preset cancel, pass-local to global tail mapping, and a snapshot
/// restored under the toggled identity. Each case ends with the
/// no-trace finale in `finish_no_trace`.
pub fn answer4(ctx: &mut Neon3abcContext) -> Result<(), String> {
    ctx.clear_fault();
    // Exercise the alternate generation width across a score, not just
    // standalone SDPA dispatch. Drop this fixture after consuming its board.
    {
        let fx = fixture()?;
        let shared = shared_path();
        score_plain(
            ctx,
            &fx.room,
            &fx.cp,
            &shared,
            &make_tails(2),
            MAX_WIDTH,
            None,
        )
        .map_err(|r| format!("verify-width score refused: {r:?}"))?;
        let clean_pool = Pool::new(16, 4)?;
        let clean = clean_pool.create(identity(), &fx.base_ids)?;
        let expected = generate_ids(&clean, &clean.checkpoint()?, &fx.board, 0, 8)?;
        require(
            generate_ids(&fx.room, &fx.cp, &fx.board, fx.board.len(), 8)? == expected,
            "verify-width generation changed after score",
        )?;
    }

    let first_bits = {
        let fx = fixture()?;
        let shared = shared_path();
        let tails = make_tails(3);
        let out = match score_plain(ctx, &fx.room, &fx.cp, &shared, &tails, MAX_WIDTH, None) {
            Ok(o) => o,
            Err(e) => {
                return Err(format!(
                    "basic score refused tail={:?} reason={:?}",
                    e.tail, e.reason
                ))
            }
        };
        let prompt =
            shared.len() - 19 + tails.iter().map(|t| t.closing_tokens.len()).sum::<usize>();
        require_receipt(&out, 19, prompt, 3, 1, "basic score")?;
        require_finite(&out.results, "basic score")?;
        for (row, tail) in out.results.iter().zip(tails.iter()) {
            let want_ids: Vec<u32> = tail.labels.iter().flat_map(|l| encode_label(l)).collect();
            require(row.label_ids == want_ids, "basic score label ids differ")?;
            require(
                row.logprobs.len() == tail.labels.len(),
                "basic score logprob count differs",
            )?;
            require(
                row.tail_tokens == tail.closing_tokens.len(),
                "basic score tail token count differs",
            )?;
        }
        let bits = result_bits(&out.results);
        finish_no_trace(fx)?;
        bits
    };

    {
        let fx = fixture()?;
        let shared_empty: Vec<u32> = Vec::new();
        let tails = make_tails(2);
        let prompt = tails.iter().map(|t| t.closing_tokens.len()).sum::<usize>();
        let out = match score_plain(
            ctx,
            &fx.room,
            &fx.cp,
            &shared_empty,
            &tails,
            MAX_WIDTH,
            None,
        ) {
            Ok(o) => o,
            Err(e) => {
                return Err(format!(
                    "empty shared score refused tail={:?} reason={:?}",
                    e.tail, e.reason
                ))
            }
        };
        require_receipt(&out, 0, prompt, 2, 1, "empty shared score")?;
        require_finite(&out.results, "empty shared score")?;
        finish_no_trace(fx)?;
    }

    {
        let fx = fixture()?;
        let shared: Vec<u32> = (0..129).collect();
        let tails = make_tails(3);
        let prompt =
            shared.len() - 77 + tails.iter().map(|t| t.closing_tokens.len()).sum::<usize>();
        let out = match score_plain(ctx, &fx.room, &fx.cp, &shared, &tails, MAX_WIDTH, None) {
            Ok(o) => o,
            Err(e) => {
                return Err(format!(
                    "prefix 129 score refused tail={:?} reason={:?}",
                    e.tail, e.reason
                ))
            }
        };
        require_receipt(&out, 77, prompt, 3, 1, "prefix 129 score")?;
        require_finite(&out.results, "prefix 129 score")?;
        finish_no_trace(fx)?;
    }

    {
        let fx = fixture()?;
        let shared = shared_path();
        let tails = make_tails(5);
        let prompt =
            shared.len() - 19 + tails.iter().map(|t| t.closing_tokens.len()).sum::<usize>();
        let out = match score_plain(ctx, &fx.room, &fx.cp, &shared, &tails, 2, None) {
            Ok(o) => o,
            Err(e) => {
                return Err(format!(
                    "chunked score refused tail={:?} reason={:?}",
                    e.tail, e.reason
                ))
            }
        };
        require_receipt(&out, 19, prompt, 5, 3, "chunked score")?;
        require_finite(&out.results, "chunked score")?;
        finish_no_trace(fx)?;
    }

    {
        let fx = fixture()?;
        let cp = fx.cp.clone();
        let shared = shared_path();
        let mut tails = make_tails(3);
        tails[1].labels.clear();
        expect_backend_free_refusal(
            ctx,
            fx,
            cp,
            &shared,
            &tails,
            MAX_WIDTH,
            None,
            Some(1),
            Reason::EmptyLabels,
            "empty labels",
        )?;
    }

    {
        let fx = fixture()?;
        let cp = fx.cp.clone();
        let shared = shared_path();
        let mut tails = make_tails(3);
        tails[2].labels = vec!["yes no".to_string()];
        expect_backend_free_refusal(
            ctx,
            fx,
            cp,
            &shared,
            &tails,
            MAX_WIDTH,
            None,
            Some(2),
            Reason::NotOneToken,
            "label is not one token",
        )?;
    }

    {
        let fx = fixture()?;
        let cp = fx.cp.clone();
        let shared = shared_path();
        let mut tails = make_tails(3);
        tails[1].labels = vec!["yes".to_string(), "also yes".to_string()];
        expect_backend_free_refusal(
            ctx,
            fx,
            cp,
            &shared,
            &tails,
            MAX_WIDTH,
            None,
            Some(1),
            Reason::LabelsNotApart,
            "duplicate label token",
        )?;
    }

    {
        let fx = fixture()?;
        let cp = fx.cp.clone();
        let shared = shared_path();
        let mut tails = make_tails(3);
        tails[2].labels = vec!["outside".to_string()];
        expect_backend_free_refusal(
            ctx,
            fx,
            cp,
            &shared,
            &tails,
            MAX_WIDTH,
            None,
            Some(2),
            Reason::LabelOutOfVocab,
            "label outside vocab",
        )?;
    }

    {
        let fx = fixture()?;
        let cp = fx.cp.clone();
        let shared_empty: Vec<u32> = Vec::new();
        let mut tails = make_tails(3);
        tails[1].closing_tokens.clear();
        expect_backend_free_refusal(
            ctx,
            fx,
            cp,
            &shared_empty,
            &tails,
            MAX_WIDTH,
            None,
            Some(1),
            Reason::InvalidInput,
            "empty shared path and empty closing",
        )?;
    }

    {
        let fx = fixture()?;
        let cp = fx.cp.clone();
        let shared = shared_path();
        let tails: Vec<Tail> = Vec::new();
        expect_backend_free_refusal(
            ctx,
            fx,
            cp,
            &shared,
            &tails,
            MAX_WIDTH,
            None,
            None,
            Reason::InvalidInput,
            "empty tail list",
        )?;
    }

    {
        let fx = fixture()?;
        let cp = fx.cp.clone();
        let shared = shared_path();
        let tails = make_tails(2);
        expect_backend_free_refusal(
            ctx,
            fx,
            cp,
            &shared,
            &tails,
            0,
            None,
            None,
            Reason::InvalidInput,
            "zero batch width",
        )?;
    }

    {
        let mut fx = fixture()?;
        let foreign = map_room(fx.pool.create(identity(), &[4, 5]))?;
        let foreign_cp = map_room(foreign.checkpoint())?;
        fx.before_stats = fx.pool.stats();
        let shared = shared_path();
        let tails = make_tails(2);
        expect_backend_free_refusal(
            ctx,
            fx,
            foreign_cp,
            &shared,
            &tails,
            MAX_WIDTH,
            None,
            None,
            Reason::InvalidCheckpoint,
            "foreign checkpoint",
        )?;
    }

    for (value, what) in [
        (f32::NAN, "non-label NaN fault"),
        (f32::INFINITY, "non-label infinity fault"),
    ] {
        non_label_fault_case(ctx, value, &first_bits, what)?;
    }

    armed_cancel_case(ctx, &first_bits, "armed mid-pass cancel")?;

    {
        let fx = fixture()?;
        let cp = fx.cp.clone();
        let shared = shared_path();
        let tails = make_tails(2);
        let flag = AtomicBool::new(true);
        expect_backend_free_refusal(
            ctx,
            fx,
            cp,
            &shared,
            &tails,
            MAX_WIDTH,
            Some(&flag),
            Some(0),
            Reason::Cancelled,
            "preset cancel flag",
        )?;
    }

    {
        let fx = fixture()?;
        let shared = shared_path();
        let tails = make_tails(5);
        expect_wrapper_fault(
            ctx,
            fx,
            &shared,
            &tails,
            2,
            1,
            1,
            Reason::NonFiniteLogit,
            3,
            2,
            "second pass lane mapping",
        )?;
    }

    {
        let fx = fixture()?;
        let shared = shared_path();
        let tails = make_tails(5);
        expect_wrapper_fault(
            ctx,
            fx,
            &shared,
            &tails,
            2,
            2,
            0,
            Reason::Cancelled,
            4,
            3,
            "third pass lane mapping",
        )?;
    }

    snapshot_cross_toggle_case(ctx, &first_bits)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baseline_bits(ctx: &mut Neon3abcContext) -> Result<Vec<u32>, String> {
        let fx = fixture()?;
        let shared = shared_path();
        let tails = make_tails(3);
        let out = match score_plain(ctx, &fx.room, &fx.cp, &shared, &tails, MAX_WIDTH, None) {
            Ok(o) => o,
            Err(e) => {
                return Err(format!(
                    "baseline score refused tail={:?} reason={:?}",
                    e.tail, e.reason
                ))
            }
        };
        let bits = result_bits(&out.results);
        finish_no_trace(fx)?;
        Ok(bits)
    }

    #[test]
    fn batched_success_leaves_no_trace() -> Result<(), String> {
        let mut ctx = Neon3abcContext::small()?;
        let fx = fixture()?;
        let shared = shared_path();
        let tails = make_tails(3);
        let out = match score_plain(&mut ctx, &fx.room, &fx.cp, &shared, &tails, MAX_WIDTH, None) {
            Ok(o) => o,
            Err(e) => {
                return Err(format!(
                    "success score refused tail={:?} reason={:?}",
                    e.tail, e.reason
                ))
            }
        };
        let prompt =
            shared.len() - 19 + tails.iter().map(|t| t.closing_tokens.len()).sum::<usize>();
        require_receipt(&out, 19, prompt, 3, 1, "success score")?;
        require_finite(&out.results, "success score")?;
        finish_no_trace(fx)
    }

    #[test]
    fn preflight_refusals_leave_no_trace_and_never_reach_backend() -> Result<(), String> {
        let mut ctx = Neon3abcContext::small()?;

        {
            let fx = fixture()?;
            let cp = fx.cp.clone();
            let shared = shared_path();
            let mut tails = make_tails(3);
            tails[2].labels = vec![String::new()];
            expect_backend_free_refusal(
                &mut ctx,
                fx,
                cp,
                &shared,
                &tails,
                MAX_WIDTH,
                None,
                Some(2),
                Reason::NotOneToken,
                "empty label text",
            )?;
        }

        {
            let fx = fixture()?;
            let cp = fx.cp.clone();
            let shared = shared_path();
            let mut tails = make_tails(3);
            tails[1].labels.clear();
            expect_backend_free_refusal(
                &mut ctx,
                fx,
                cp,
                &shared,
                &tails,
                MAX_WIDTH,
                None,
                Some(1),
                Reason::EmptyLabels,
                "empty labels",
            )?;
        }

        {
            let fx = fixture()?;
            let cp = fx.cp.clone();
            let shared = shared_path();
            let mut tails = make_tails(3);
            tails[1].labels = vec!["yes".to_string(), "also yes".to_string()];
            expect_backend_free_refusal(
                &mut ctx,
                fx,
                cp,
                &shared,
                &tails,
                MAX_WIDTH,
                None,
                Some(1),
                Reason::LabelsNotApart,
                "duplicate label token",
            )?;
        }

        {
            let fx = fixture()?;
            let cp = fx.cp.clone();
            let shared = shared_path();
            let mut tails = make_tails(3);
            tails[0].labels = vec!["outside".to_string()];
            expect_backend_free_refusal(
                &mut ctx,
                fx,
                cp,
                &shared,
                &tails,
                MAX_WIDTH,
                None,
                Some(0),
                Reason::LabelOutOfVocab,
                "label outside vocab",
            )?;
        }

        {
            let fx = fixture()?;
            let cp = fx.cp.clone();
            let shared_empty: Vec<u32> = Vec::new();
            let mut tails = make_tails(3);
            tails[2].closing_tokens.clear();
            expect_backend_free_refusal(
                &mut ctx,
                fx,
                cp,
                &shared_empty,
                &tails,
                MAX_WIDTH,
                None,
                Some(2),
                Reason::InvalidInput,
                "empty shared path and empty closing",
            )?;
        }

        {
            let fx = fixture()?;
            let cp = fx.cp.clone();
            let shared = shared_path();
            let tails = make_tails(2);
            expect_backend_free_refusal(
                &mut ctx,
                fx,
                cp,
                &shared,
                &tails,
                0,
                None,
                None,
                Reason::InvalidInput,
                "zero batch width",
            )?;
        }
        Ok(())
    }

    #[test]
    fn non_label_nonfinite_refuses_whole_call_and_clearing_restores_bits() -> Result<(), String> {
        let mut ctx = Neon3abcContext::small()?;
        let bits = baseline_bits(&mut ctx)?;
        non_label_fault_case(&mut ctx, f32::NAN, &bits, "unit non-label NaN fault")?;
        non_label_fault_case(
            &mut ctx,
            f32::INFINITY,
            &bits,
            "unit non-label infinity fault",
        )?;
        Ok(())
    }

    #[test]
    fn armed_mid_pass_cancel_refuses_and_next_pass_recovers() -> Result<(), String> {
        let mut ctx = Neon3abcContext::small()?;
        let bits = baseline_bits(&mut ctx)?;
        armed_cancel_case(&mut ctx, &bits, "unit armed mid-pass cancel")?;
        let fx = fixture()?;
        let cp = fx.cp.clone();
        let shared = shared_path();
        let tails = make_tails(2);
        let flag = AtomicBool::new(true);
        expect_backend_free_refusal(
            &mut ctx,
            fx,
            cp,
            &shared,
            &tails,
            MAX_WIDTH,
            Some(&flag),
            Some(0),
            Reason::Cancelled,
            "unit preset cancel flag",
        )
    }

    #[test]
    fn pass_local_refusal_maps_to_global_tail() -> Result<(), String> {
        let mut ctx = Neon3abcContext::small()?;
        {
            let fx = fixture()?;
            let shared = shared_path();
            let tails = make_tails(5);
            expect_wrapper_fault(
                &mut ctx,
                fx,
                &shared,
                &tails,
                2,
                1,
                1,
                Reason::NonFiniteLogit,
                3,
                2,
                "unit second pass lane mapping",
            )?;
        }
        let fx = fixture()?;
        let shared = shared_path();
        let tails = make_tails(5);
        expect_wrapper_fault(
            &mut ctx,
            fx,
            &shared,
            &tails,
            2,
            2,
            0,
            Reason::Cancelled,
            4,
            3,
            "unit third pass lane mapping",
        )
    }

    #[test]
    fn snapshot_crosses_copy_toggle_and_scores_identically() -> Result<(), String> {
        let mut ctx = Neon3abcContext::small()?;
        let bits = baseline_bits(&mut ctx)?;
        snapshot_cross_toggle_case(&mut ctx, &bits)
    }
}
