// SPDX-License-Identifier: Apache-2.0
//! Synthetic room. The host creates all text locally, compares IDs, derives
//! rates from receipts, and is the only component that keeps snapshot bytes.
use crate::{
    batch_suffix::{batch_suffix, serial},
    cow_pool::{Background, Hybrid},
    digest::hex,
    draft_list::DraftList,
    generate::{Config, Drafter, Proposal, Run, Target},
    session_score::{ScoreTarget, Tail},
    verify::Prng,
    CacheIdentity, CacheMode, Checkpoint, DraftKind, Pool, Result, Session,
};
use std::{
    hint::black_box,
    sync::mpsc,
    time::{Duration, Instant},
};

pub const DEPTHS: [usize; 3] = [8192, 32768, 131072];
const VOCAB: usize = 65536;
const OUTPUT: usize = 80;
const WIDTH: usize = 8;
const POLICY: Background = Background {
    chunk: 128,
    priority: 1,
};
fn text(s: &str) -> Vec<u32> {
    s.bytes().map(u32::from).collect()
}
fn block(kind: &str, seed: usize, n: usize) -> Vec<u32> {
    let mut ids = text(&format!("[{kind}:{seed}]"));
    let mut rng = Prng::new(seed as u64);
    ids.extend((ids.len()..n).map(|_| 256 + (rng.next_u64() % 20000) as u32));
    ids.truncate(n);
    ids
}
pub fn initial(depth: usize) -> Vec<u32> {
    let mut ids = block("deploy", 7, depth / 2);
    ids.extend(block("keyframe", 1, depth / 4));
    ids.extend(block("log", 31, depth - ids.len()));
    ids
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Fresh,
    Board,
    Edit,
}
struct Turn {
    board: Vec<u32>,
    source: Vec<u32>,
    shape: Shape,
    reply: Vec<u32>,
}
impl Turn {
    fn new(t: usize) -> Self {
        let shape = match t % 4 {
            0 | 2 => Shape::Fresh,
            1 => Shape::Board,
            _ => Shape::Edit,
        };
        let mut board=text(&format!("|part|qty|holder|\n|---|---:|---|\n|r{t}|{}|@u{t}|\n{{\"tool\":\"move_{t}\",\"args\":[{t}]}}\n- let p={t};\n+ let p={t}+1;\n",t+10));
        // Tokenized synthetic table body: each row includes a turn-specific rare handle.
        let mut source: Vec<_> = (0..112).map(|i| 24000 + (128 * t + i) as u32).collect();
        source[13] = 50000 + t as u32;
        source[26] = 54000 + t as u32;
        board.extend(&source);
        board.resize(253, 10);
        board.extend([61_000 + t as u32, 511, 61000 + t as u32]);
        let mut reply = source[..OUTPUT].to_vec();
        if shape == Shape::Edit {
            let jump = [2, 8, 20][(t / 4) % 3];
            let gap = [0, 4, 10][(t / 12) % 3];
            reply.truncate(35);
            reply.extend((0..gap).map(|j| 57000 + t as u32 * 12 + j));
            reply.extend(&source[35 + jump..]);
            reply.truncate(OUTPUT);
        }
        Self {
            board,
            source,
            shape,
            reply,
        }
    }
}
/// A full-vocabulary retrieval fixture, NOT a transformer. Echo turns
/// reproduce table rows with optional insertions/deletions. Novel tokens and
/// the last checksum token always depend on the actual recurrent frontier.
struct Synthetic<'a> {
    turn: &'a Turn,
    logits: Vec<f32>,
    last: usize,
}
impl<'a> Synthetic<'a> {
    fn new(turn: &'a Turn) -> Self {
        Self {
            turn,
            logits: vec![-8.; VOCAB],
            last: 0,
        }
    }
}
impl Target for Synthetic<'_> {
    fn logits(&mut self, s: Hybrid, i: usize, width: usize) -> &[f32] {
        assert_eq!(width, WIDTH);
        let id = if self.turn.shape == Shape::Fresh || i == OUTPUT - 1 {
            ((s.gdn[2] ^ s.conv[0].rotate_left(7) ^ s.gdn[0]) as usize) % VOCAB
        } else {
            self.turn.reply[i] as usize
        };
        self.logits[self.last] = -8.;
        self.logits[id] = 8.;
        self.last = id;
        &self.logits
    }
}
/// Deliberately identical, untrained table-echo control for every weighted
/// kind. Exercises the caller/verify boundary, not the quality of any head.
struct Echo<'a>(&'a [u32]);
impl Drafter for Echo<'_> {
    fn draft(&mut self, _: Hybrid, i: usize, list: &DraftList, n: usize) -> Result<Vec<Proposal>> {
        Ok(self.0[i..i + n]
            .iter()
            .take_while(|&&id| list.contains(id))
            .map(|&id| Proposal { id, q: None })
            .collect())
    }
}
fn decode(
    branch: &mut crate::Branch,
    arrival: Instant,
    board: &[u32],
    target: &mut Synthetic<'_>,
    kind: DraftKind,
) -> Result<Run> {
    let mut head = Echo(&target.turn.source);
    let provided = if matches!(kind, DraftKind::Plain | DraftKind::NgramCopy) {
        None
    } else {
        Some(&mut head as &mut dyn Drafter)
    };
    branch.generate(
        arrival,
        board,
        target,
        provided,
        Config {
            count: OUTPUT,
            width: WIDTH,
            temperature: 0.,
            draft_kinds: Some(if kind == DraftKind::Plain {
                vec![]
            } else {
                vec![kind]
            }),
            return_token_ids: false,
        },
        &mut Prng::new(77),
    )
}

fn median(values: &[u128]) -> u128 {
    let mut v = values.to_vec();
    v.sort_unstable();
    v[(v.len() - 1) / 2]
}
fn rate(run: &Run) -> f64 {
    (run.ids.len() - 1) as f64 / (run.receipt.elapsed - run.receipt.ttft).as_secs_f64()
}
fn us(d: Duration) -> u128 {
    d.as_micros()
}

struct Arm {
    kind: DraftKind,
    session: Session,
    pool: Pool,
    times: Vec<u128>,
    proposed: usize,
    accepted: usize,
}
impl Arm {
    fn new(kind: DraftKind, initial: &[u32]) -> Result<Self> {
        let pool = Pool::new(16, 64)?;
        let session = pool.create(CacheIdentity::fixture(CacheMode::Fp16, kind), initial)?;
        Ok(Self {
            kind,
            session,
            pool,
            times: Vec::new(),
            proposed: 0,
            accepted: 0,
        })
    }
    fn run(
        &mut self,
        t: usize,
        cp: &Checkpoint,
        turn: &Turn,
        canonical: &[u32],
        verbose: bool,
    ) -> Result<Run> {
        let session = &self.session;
        let mut target = Synthetic::new(turn);
        let mut want = 0;
        let mut paused = None;
        let before = self.pool.stats();
        let mut prep_us = None;
        if matches!(t, 6 | 26 | 43) {
            let mut board = turn.board.clone();
            want = board.len();
            if t == 43 {
                want = 103;
                board[want] ^= 7;
            }
            let now = Instant::now();
            assert!(session.prepare(cp, board, POLICY)?.join()?);
            prep_us = Some(us(now.elapsed()));
        } else if matches!(t, 12 | 38) {
            let (notice, rx) = mpsc::sync_channel(0);
            let (go, resume) = mpsc::sync_channel(0);
            let job = session.prepare_observed(cp, turn.board.clone(), POLICY, move |done| {
                if done == 73 {
                    notice.send(()).unwrap();
                    resume.recv().unwrap();
                }
            })?;
            rx.recv().unwrap();
            assert!(self.pool.stats().live_pages > before.live_pages);
            paused = Some((job, go));
        }
        let arrival = Instant::now();
        let mut branch = session.fork(cp)?;
        let fork_ns = arrival.elapsed().as_nanos();
        let mut cancel_ns = None;
        if let Some((job, go)) = paused {
            assert!(job.cancel_flag().load(std::sync::atomic::Ordering::Acquire));
            go.send(()).unwrap();
            assert!(!job.join()?);
            cancel_ns = Some(arrival.elapsed().as_nanos());
            assert_eq!(before, self.pool.stats());
            assert_eq!(cp.frontier(), session.checkpoint()?.frontier());
        }
        let run = decode(&mut branch, arrival, &turn.board, &mut target, self.kind)?;
        assert_eq!(run.attached, want);
        let mut full = canonical.to_vec();
        full.extend(&turn.board);
        full.extend(&run.ids);
        branch.audit(&full)?;
        let discard = Instant::now();
        branch.discard();
        let discard_ns = discard.elapsed().as_nanos();
        assert_eq!(self.pool.stats().live_pages, before.live_pages);
        assert_eq!(session.checkpoint()?.frontier(), cp.frontier());
        let mut suffix = vec![5, t as u32, 6];
        suffix.extend(&run.ids);
        let commit = Instant::now();
        let new = session.suffix_commit(session.append(cp, &suffix)?)?;
        let commit_us = us(commit.elapsed());
        full.truncate(canonical.len());
        full.extend(&suffix);
        new.audit(&full)?;
        assert_eq!(new.draft_list(), &DraftList::new(&full));
        let r = &run.receipt;
        self.times.push(us(r.elapsed));
        if let Some(d) = &r.drafts {
            self.proposed += d.proposed;
            self.accepted += d.accepted;
        }
        if verbose {
            let mut line=format!("turn={t:02} {:?} {} frontier={} fork_ns={fork_ns} board={} prefill_us={} ttft_us={} gen_us={} tok_s={:.0} commit={} commit_us={commit_us} discard_ns={discard_ns}",turn.shape,self.kind.name(),cp.len(),turn.board.len(),us(r.prefill[0]),us(r.ttft),us(r.generate.iter().sum()),rate(&run),suffix.len());
            line += &format!(" call_ns={}", r.elapsed.as_nanos());
            if let Some(elapsed) = run.matcher_time {
                line += &format!(" matcher_ns={}", elapsed.as_nanos());
            }
            if let Some(d) = &r.drafts {
                line += &format!(" accepted={}/{}", d.accepted, d.proposed);
                if let Some(n) = d.resumes {
                    line += &format!(" resumes={n}");
                }
            }
            if let Some(n) = prep_us {
                line += &format!(" prepare_us={n} hit={want}");
            }
            if let Some(n) = cancel_ns {
                line += &format!(" cancel_join_ns={n} leak_pages=0");
            }
            println!("{line}");
        }
        Ok(run)
    }
}

/// Results use integer nanoseconds in ratios until the last division.
#[derive(Default, Debug)]
pub struct Replay {
    pub turns: usize,
    pub compared_tokens: usize,
    pub resumes: usize,
    pub board: [usize; 2],
    pub edit: [usize; 2],
    pub fresh: [usize; 2],
    pub fresh_ratios: Vec<u128>,
    pub matcher_ns: u128,
    pub plain_ns: u128,
}
impl Replay {
    pub fn fresh_delta_pct(&self) -> f64 {
        median(&self.fresh_ratios) as f64 / 10000. - 100.
    }
}
pub fn replay(depth: usize, all_kinds: bool, verbose: bool) -> Result<Replay> {
    if !DEPTHS.contains(&depth) {
        return Err("depth");
    }
    let mut canonical = initial(depth);
    let mut arms = vec![
        Arm::new(DraftKind::Plain, &canonical)?,
        Arm::new(DraftKind::NgramCopy, &canonical)?,
    ];
    if all_kinds {
        for k in [
            DraftKind::Mtp,
            DraftKind::DFlash2,
            DraftKind::DSpark,
            DraftKind::SoloSpec,
        ] {
            arms.push(Arm::new(k, &canonical)?);
        }
    }
    let mut report = Replay::default();
    let mut cold_us = Vec::new();
    println!(
        "depth={depth} page_size=16 initial_pages={} W={WIDTH} V={VOCAB} out={OUTPUT}",
        depth / 16
    );
    for t in 1..=50 {
        if t == 25 {
            let keep = depth / 2;
            let keyframe = block("keyframe", 2, depth - keep);
            let old = canonical.len();
            canonical.truncate(keep);
            canonical.extend(&keyframe);
            for a in &arms {
                let cp = a.session.checkpoint()?;
                if a.kind == DraftKind::NgramCopy {
                    // A second room pins exactly the pre-fold log. No generated
                    // branch is used; compare ready-keyframe vs foreground fold.
                    let gift = a.pool.donate(&cp, cp.len())?;
                    let other = a.pool.adopt(&gift, cp.identity(), &cp.ids())?;
                    let prior = other.checkpoint()?;
                    let start = Instant::now();
                    assert!(other
                        .prepare_fold(&prior, keep, keyframe.clone(), POLICY)?
                        .join()?);
                    let prepared = us(start.elapsed());
                    let stats = a.pool.stats();
                    let start = Instant::now();
                    let ready = other.fold(&prior, keep, &keyframe)?;
                    let publish = us(start.elapsed());
                    assert_eq!(a.pool.stats(), stats);
                    ready.audit(&canonical)?;
                    println!("fold turn=25 ngram_copy prepare_us={prepared} publish_us={publish} ready_exact=true");
                }
                let now = Instant::now();
                let next = a.session.fold(&cp, keep, &keyframe)?;
                let time = us(now.elapsed());
                next.audit(&canonical)?;
                assert!(a.session.fork(&cp).is_err());
                println!(
                    "fold turn=25 {} rewind={old}->{keep} keyframe={} us={time} exact=true",
                    a.kind.name(),
                    keyframe.len()
                );
            }
        }
        let turn = Turn::new(t);
        let mut full = canonical.clone();
        full.extend(&turn.board);
        let mut target = Synthetic::new(&turn);
        let empty = Pool::new(16, 0)?.create(
            CacheIdentity::fixture(CacheMode::Fp16, DraftKind::Plain),
            &[],
        )?;
        let start = Instant::now();
        let mut b = empty.fork(&empty.checkpoint()?)?;
        let reference = decode(&mut b, start, &full, &mut target, DraftKind::Plain)?;
        cold_us.push(us(reference.receipt.elapsed));
        if verbose {
            println!(
                "turn={t:02} cold prompt={} prefill_us={} ttft_us={} tok_s={:.0} total_us={}",
                full.len(),
                us(reference.receipt.prefill[0]),
                us(reference.receipt.ttft),
                rate(&reference),
                us(reference.receipt.elapsed)
            );
        }
        b.discard();
        let mut pair = [Duration::ZERO; 2];
        for slot in 0..arms.len() {
            let idx = if (t / 2) % 2 == 0 && slot < 2 {
                1 - slot
            } else {
                slot
            };
            let arm = &mut arms[idx];
            let cp = arm.session.checkpoint()?;
            let run = arm.run(t, &cp, &turn, &canonical, verbose)?;
            assert_eq!(
                run.ids, reference.ids,
                "depth {depth} turn {t} {:?}",
                arm.kind
            );
            report.compared_tokens += run.ids.len();
            if idx < 2 {
                pair[idx] = run.receipt.elapsed;
            }
            if idx == 1 {
                let d = run.receipt.drafts.as_ref().unwrap();
                let counts = match turn.shape {
                    Shape::Board => &mut report.board,
                    Shape::Edit => &mut report.edit,
                    Shape::Fresh => {
                        report.matcher_ns += run.matcher_time.unwrap().as_nanos();
                        &mut report.fresh
                    }
                };
                counts[0] += d.accepted;
                counts[1] += d.proposed;
                if turn.shape == Shape::Edit {
                    report.resumes += d.resumes.unwrap();
                }
            }
            drop(cp);
            let live = arm.pool.stats().live_pages;
            assert_eq!(live, (canonical.len() + 3 + OUTPUT).div_ceil(16));
        }
        if turn.shape == Shape::Fresh {
            report.plain_ns += pair[0].as_nanos();
            report
                .fresh_ratios
                .push(pair[1].as_nanos() * 1_000_000 / pair[0].as_nanos());
        }
        canonical.extend([5, t as u32, 6]);
        canonical.extend(&reference.ids);
        report.turns += 1;
    }
    assert!(report.board[0] > 0 && report.edit[0] > 0 && report.resumes > 0);
    println!(
        "depth={depth} turns={} matched_tokens={} flips=0 cold_us_p50={}",
        report.turns,
        report.compared_tokens,
        median(&cold_us)
    );
    for a in &arms {
        let mut row = format!("{} call_us_p50={}", a.kind.name(), median(&a.times));
        if a.kind != DraftKind::Plain {
            row += &format!(" accepted={}/{}", a.accepted, a.proposed);
        }
        println!("{row}");
    }
    println!("copy accepted/proposed board={}/{} edit={}/{} edit_resumes={} fresh={}/{} fresh_paired_delta_pct={:+.3} matcher_pct={:.3}",report.board[0],report.board[1],report.edit[0],report.edit[1],report.resumes,report.fresh[0],report.fresh[1],report.fresh_delta_pct(),100.*report.matcher_ns as f64/report.plain_ns as f64);
    Ok(report)
}

fn continuation(room: &Session, kind: DraftKind) -> Result<(Vec<u32>, Vec<u8>)> {
    let cp = room.checkpoint()?;
    let turn = Turn::new(1);
    let mut b = room.fork(&cp)?;
    let run = decode(
        &mut b,
        Instant::now(),
        &turn.board,
        &mut Synthetic::new(&turn),
        kind,
    )?;
    if kind == DraftKind::NgramCopy {
        assert!(run.receipt.drafts_by_kind[&kind].accepted > 0);
    }
    b.discard();
    let next = room.suffix_commit(room.append(&cp, &run.ids)?)?;
    Ok((run.ids, next.export()?.bytes))
}
/// Snapshot round trip with independently pinned host data; no worker storage.
pub fn snapshot_probe(depth: usize, mode: CacheMode) -> Result<()> {
    let ids = initial(depth);
    let id = CacheIdentity::fixture(mode, DraftKind::NgramCopy);
    let p = Pool::new(16, 16)?;
    let room = p.create(id.clone(), &ids)?;
    let cp = room.checkpoint()?;
    let now = Instant::now();
    let snap = cp.export()?;
    let export_us = us(now.elapsed());
    let fresh = Pool::new(16, 16)?;
    let plain = CacheIdentity::fixture(mode, DraftKind::Plain);
    let now = Instant::now();
    let imported = fresh.import(&plain, &ids, &snap.bytes, snap.sha256)?;
    let import_us = us(now.elapsed());
    assert_eq!(snap, imported.checkpoint()?.export()?);
    assert_eq!(
        continuation(&room, DraftKind::Plain)?,
        continuation(&imported, DraftKind::NgramCopy)?
    );
    let mut other = id.clone();
    other.cache_mode = if mode == CacheMode::Fp16 {
        CacheMode::Q8_0
    } else {
        CacheMode::Fp16
    };
    assert!(fresh
        .import(&other, &ids, &snap.bytes, snap.sha256)
        .is_err());
    let wrong = CacheIdentity::fixture(mode, DraftKind::Mtp);
    assert!(fresh
        .import(&wrong, &ids, &snap.bytes, snap.sha256)
        .is_err());
    let mut mismatch = ids.clone();
    mismatch[0] ^= 1;
    assert!(fresh
        .import(&id, &mismatch, &snap.bytes, snap.sha256)
        .is_err());
    println!("OIRS depth={depth} mode={} bytes={} export_us={export_us} import_us={import_us} sha256={} continuation_token_diffs=0 byte_diffs=0 cross_toggle=true refused=mode,weighted_pin,frontier",mode.name(),snap.bytes.len(),hex(&snap.sha256));
    Ok(())
}

// Like Synthetic, keep one full raw row and change only the state-dependent
// entries. In particular the normalization must include all the other IDs.
struct ReadTarget(Vec<f32>);
impl ScoreTarget for ReadTarget {
    fn vocab_size(&self) -> usize {
        self.0.len()
    }
    fn logits(&mut self, s: Hybrid) -> &[f32] {
        self.0[b'Y' as usize] = (s.gdn[1] % 1024) as f32 / 128.;
        self.0[b'N' as usize] = (s.conv[s.phase as usize] % 1024) as f32 / 128.;
        &self.0
    }
}
fn score_probe(room: &Session, cp: &Checkpoint, ids: &[u32]) {
    const LANES: usize = 8;
    let mut path = ids.to_vec();
    path.extend(block("board", 13, 256));
    let tails: Vec<_> = (1..=32)
        .map(|i| Tail {
            closing_tokens: block("judge", i, 2 * i),
            labels: vec!["Y".into(), "N".into()],
        })
        .collect();
    let mut target = ReadTarget(vec![-8.; VOCAB]);
    let mut read = |rows: &[Tail]| {
        room.score(cp, &path, rows, LANES, text, &mut target, None)
            .expect("valid judge inputs")
    };
    for k in [1, 8, 32] {
        let rows = &tails[..k];
        let check = read(rows);
        assert_eq!(check.receipt.cached_tokens, ids.len());
        assert_eq!(check.receipt.num_passes, k.div_ceil(LANES));
        for (row, batched) in rows.iter().zip(&check.results) {
            let single = read(std::slice::from_ref(row));
            let one = &single.results[0];
            assert_eq!(one.label_ids, batched.label_ids);
            assert_eq!(one.tail_tokens, batched.tail_tokens);
            assert!(one
                .logprobs
                .iter()
                .map(|x| x.to_bits())
                .eq(batched.logprobs.iter().map(|x| x.to_bits())));
        }
        // Both paths include prompt verification, label encoding, projection
        // and normalization. Warm/check above, then alternate measurement order.
        let mut packed = Vec::new();
        let mut singles = Vec::new();
        for i in 0..11 {
            for slot in 0..2 {
                let start = Instant::now();
                if (i + slot) % 2 == 0 {
                    black_box(read(rows));
                    packed.push(start.elapsed().as_nanos());
                } else {
                    for row in rows {
                        black_box(read(std::slice::from_ref(row)));
                    }
                    singles.push(start.elapsed().as_nanos());
                }
            }
        }
        println!("session.score depth={} K={k} width={LANES} passes={} V={VOCAB} packed_p50_ns={} singles_p50_ns={} bit_diffs=0",
            ids.len(), check.receipt.num_passes, median(&packed), median(&singles));
    }
}

pub fn probes(depth: usize) -> Result<()> {
    let id = CacheIdentity::fixture(CacheMode::Fp16, DraftKind::Plain);
    let p = Pool::new(16, 64)?;
    let ids = initial(depth);
    let room = p.create(id.clone(), &ids)?;
    let cp = room.checkpoint()?;
    cp.audit(&ids)?;
    let before = p.stats();
    let mut ns = Vec::new();
    for _ in 0..1024 {
        let now = Instant::now();
        let b = black_box(room.fork(&cp)?);
        ns.push(now.elapsed().as_nanos());
        b.discard();
    }
    assert_eq!(p.stats(), before);
    println!(
        "fork depth={depth} p50_ns={} full_page_copies=0 allocation_delta=0",
        median(&ns)
    );
    for span in [256, 1024, 4096] {
        let board = block("span", span, span);
        let mut times = Vec::new();
        for _ in 0..11 {
            let mut branch = room.fork(&cp)?;
            let now = Instant::now();
            branch.prefill(&board)?;
            times.push(now.elapsed().as_nanos());
            black_box(branch.state());
            branch.discard();
        }
        println!("span depth={depth} n={span} p50_ns={}", median(&times));
    }
    let before = p.stats();
    score_probe(&room, &cp, &ids);
    assert_eq!(p.stats(), before);
    let suffixes: Vec<_> = (1..=16).map(|i| block("question", i, 4 * i)).collect();
    let before = p.stats();
    let now = Instant::now();
    let batch = batch_suffix(&cp, &suffixes)?;
    let batch_us = us(now.elapsed());
    assert_eq!(batch.prefix_pages_read, depth / 16);
    assert_eq!(p.stats(), before);
    let now = Instant::now();
    for (s, want) in suffixes.iter().zip(&batch.outputs) {
        assert_eq!(&serial(&room, &cp, s)?, want);
    }
    println!("judge depth={depth} K=16 prefix_pages={} batch_us={batch_us} serial_us={} copies=0 id_and_score_bit_diffs=0",batch.prefix_pages_read,us(now.elapsed()));
    // Exactly half a room on the deploy clock, each tail computed independently.
    let head = p.donate(&cp, depth / 2)?;
    let mut rooms = vec![room];
    let mut pins = vec![cp];
    for n in [1, 8, 32] {
        while rooms.len() < n {
            let s = p.adopt(&head, &id, &ids[..depth / 2])?;
            let suffix = block("private", 100 + rooms.len(), depth / 2);
            let next = s.suffix_commit(s.append(&s.checkpoint()?, &suffix)?)?;
            pins.push(next);
            rooms.push(s);
        }
        let (r, views) = p.breakdown(&pins.iter().collect::<Vec<_>>())?;
        let shared = if n == 1 { 0 } else { depth / 32 };
        let unique = n * depth / 16 - n * shared;
        assert_eq!((r.unique_pages, r.shared_pages), (unique, shared));
        assert_eq!(r.shared_bytes, shared * 16 * 12);
        assert_eq!(r.unique_bytes, unique * 16 * 12 + Hybrid::BYTES * n);
        for view in views {
            assert_eq!(view.shared_bytes, r.shared_bytes);
            assert_eq!(view.unique_bytes * n, r.unique_bytes);
        }
        assert_eq!(p.stats().live_pages, unique + shared);
        println!(
            "rooms depth={depth} n={n} unique_bytes={} shared_bytes={} live_pages={}",
            r.unique_bytes,
            r.shared_bytes,
            p.stats().live_pages
        );
    }
    drop((pins, rooms, head));
    assert_eq!(p.stats().live_pages, 0);
    Ok(())
}

/// Two copies of the same executable, host-mediated via anonymous pipes.
/// Read the fixture inputs from independent deterministic pins in both roles.
pub fn process_probe(mode: CacheMode, child: bool) -> Result<()> {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    let ids = initial(32771);
    let id = CacheIdentity::fixture(mode, DraftKind::NgramCopy);
    let pool = Pool::new(256, 0)?;
    if child {
        let mut bytes = Vec::new();
        std::io::stdin()
            .read_to_end(&mut bytes)
            .map_err(|_| "stdin")?;
        let digest = bytes.get(..32).ok_or("digest missing")?.try_into().unwrap();
        let fresh = pool.import(&id, &ids, &bytes[32..], digest)?;
        let (tokens, snapshot) = continuation(&fresh, DraftKind::NgramCopy)?;
        let mut out = std::io::stdout().lock();
        for t in tokens {
            out.write_all(&t.to_le_bytes()).map_err(|_| "tokens")?;
        }
        out.write_all(&snapshot).map_err(|_| "snapshot")?;
    } else {
        let room = pool.create(id, &ids)?;
        let snap = room.checkpoint()?.export()?;
        let (tokens, snapshot) = continuation(&room, DraftKind::Plain)?;
        let mut process = Command::new(std::env::current_exe().map_err(|_| "exe")?)
            .args(["--child", mode.name()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| "spawn")?;
        let mut input = process.stdin.take().unwrap();
        input
            .write_all(&snap.sha256)
            .and_then(|_| input.write_all(&snap.bytes))
            .map_err(|_| "pipe")?;
        drop(input);
        let result = process.wait_with_output().map_err(|_| "join")?;
        if !result.status.success() {
            return Err("child failed");
        }
        let (raw, bytes) = result.stdout.split_at(tokens.len() * 4);
        assert_eq!(
            raw,
            tokens
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .collect::<Vec<_>>()
        );
        assert_eq!(snapshot, bytes);
        println!("fresh_process mode={} page=256 n={} continuation_tokens={} continuation_bytes={} token_diffs=0 byte_diffs=0",mode.name(),ids.len(),tokens.len(),bytes.len());
    }
    Ok(())
}

/// Isolate the fresh decode question from epoch cuts, cache auditing and
/// scheduling a background job. One discarded pair, then 31 AB/BA pairs;
/// repeat with two independent plain rooms to expose timing noise.
pub fn fresh_pairs(depth: usize, verbose: bool) -> Result<()> {
    let ids = initial(depth);
    for kind in [DraftKind::NgramCopy, DraftKind::Plain] {
        let arms = [Arm::new(DraftKind::Plain, &ids)?, Arm::new(kind, &ids)?];
        let mut ratios = Vec::new();
        let mut a_ns = Vec::new();
        let mut b_ns = Vec::new();
        for i in 0..=31 {
            let t = Turn::new(2 * (1 + i % 25));
            let mut pair = [0u128; 2];
            let mut prev = None;
            for slot in 0..2 {
                let j = if i % 2 == 1 { slot } else { 1 - slot };
                let arm = &arms[j];
                let cp = arm.session.checkpoint()?;
                let mut target = Synthetic::new(&t);
                let now = Instant::now();
                let mut branch = arm.session.fork(&cp)?;
                let run = decode(&mut branch, now, &t.board, &mut target, arm.kind)?;
                pair[j] = run.receipt.elapsed.as_nanos();
                branch.discard();
                if let Some(d) = run.receipt.drafts {
                    assert_eq!(d.proposed, 0);
                }
                if let Some(first) = prev {
                    assert_eq!(run.ids, first);
                }
                prev = Some(run.ids);
            }
            if i != 0 {
                ratios.push(pair[1] * 1_000_000 / pair[0]);
                a_ns.push(pair[0]);
                b_ns.push(pair[1]);
                if verbose {
                    println!(
                        "fresh depth={depth} pair={i} b={} a_ns={} b_ns={}",
                        kind.name(),
                        pair[0],
                        pair[1]
                    );
                }
            }
        }
        ratios.sort_unstable();
        println!("fresh depth={depth} pairs=31 plain_vs={} a_p50_ns={} b_p50_ns={} paired_delta_pct={:+.3} p95_pct={:+.3}",kind.name(),median(&a_ns),median(&b_ns),median(&ratios) as f64/10000.-100.,ratios[29] as f64/10000.-100.);
    }
    Ok(())
}
