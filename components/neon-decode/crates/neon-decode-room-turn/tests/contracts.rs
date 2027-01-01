// SPDX-License-Identifier: Apache-2.0
#![forbid(unsafe_code)]
use neon_decode_room_turn::{
    batch_suffix::{batch_suffix, serial},
    cow_pool::Hybrid,
    digest::{hex, ids_sha256},
    draft_list::DraftList,
    generate::{Config, Drafter, Proposal, Receipt, Run, Target},
    verify::Prng,
    CacheIdentity, CacheMode, DraftKind,
    DraftKind::*,
    Pool, Result, Session,
};
use std::time::Instant;

#[test]
fn every_batch_extent_matches_independent_forks_without_allocating_a_page() -> Result<()> {
    for size in [16, 256] {
        for mode in [CacheMode::Fp16, CacheMode::Q8_0] {
            let pool = Pool::new(size, 4)?;
            let room = pool.create(
                CacheIdentity::fixture(mode, DraftKind::NgramCopy),
                &[123; 513],
            )?;
            let cp = room.checkpoint()?;
            for k in 1..=32 {
                let rows: Vec<Vec<_>> = (0..k)
                    .map(|i| {
                        (1..=1 + (i * 13 + k * 7) % 64)
                            .map(|n| n * 127 + i)
                            .collect()
                    })
                    .collect();
                let before = pool.stats();
                let batch = batch_suffix(&cp, &rows)?;
                assert_eq!(batch.prefix_pages_read, 513usize.div_ceil(size));
                assert_eq!(pool.stats(), before);
                for (i, suffix) in rows.iter().enumerate() {
                    assert_eq!(serial(&room, &cp, suffix)?, batch.outputs[i]);
                }
            }
            for bad in [
                vec![],
                vec![vec![]],
                vec![vec![1; 65]],
                vec![vec![1; 2]; 33],
            ] {
                assert!(batch_suffix(&cp, &bad).is_err());
            }
            cp.audit(&[123; 513])?;
        }
    }
    Ok(())
}
struct Logits(Vec<f32>);

impl Target for Logits {
    fn logits(&mut self, _: Hybrid, _: usize, _: usize) -> &[f32] {
        &self.0
    }
}

enum Head {
    Disabled,
    Decline,
    Point,
    TrackRare,
}

impl Drafter for Head {
    fn draft(&mut self, _: Hybrid, i: usize, list: &DraftList, n: usize) -> Result<Vec<Proposal>> {
        let q = match self {
            Head::Disabled => panic!("head used despite per-call disable"),
            Head::Decline => return Ok(vec![]),
            Head::Point => {
                let mut p = vec![0.; 16];
                p[7] = 1.;
                Some(p)
            }
            Head::TrackRare => {
                assert_eq!(list.contains(50001), i > 0);
                None
            }
        };
        Ok((0..n)
            .map(|_| Proposal {
                id: 7,
                q: q.clone(),
            })
            .collect())
    }
}

fn play(
    room: &Session,
    board: &[u32],
    target: Vec<f32>,
    mut head: Option<Head>,
    cfg: Config,
    seed: u64,
) -> Result<Run> {
    let cp = room.checkpoint()?;
    let mut branch = room.fork(&cp)?;
    let mut prompt = cp.ids();
    prompt.extend(board);
    let (count, report) = (cfg.count, cfg.return_token_ids);
    let run = branch.generate(
        Instant::now(),
        board,
        &mut Logits(target),
        head.as_mut().map(|h| h as &mut dyn Drafter),
        cfg,
        &mut Prng::new(seed),
    )?;
    let r = &run.receipt;
    assert_eq!(r.cached_tokens, cp.len());
    assert_eq!(r.prompt_tokens, prompt.len());
    assert_eq!(r.output_tokens, count);
    assert_eq!(run.ids.len(), count);
    assert_eq!(r.token_ids.as_ref(), report.then_some(&run.ids));
    assert_eq!(
        r.prompt_ids_sha256,
        report.then(|| hex(&ids_sha256(&prompt)))
    );
    let json = r.json();
    assert_eq!(json.contains("token_ids"), report);
    assert_eq!(json.contains("prompt_ids_sha256"), report);
    for field in ["thermal", "power", "queue_wait"] {
        assert!(!json.contains(field), "{field}");
    }
    if r.drafts.is_none() {
        assert!(r.drafts_by_kind.is_empty() && !json.contains("drafts_"));
    }
    if r.drafts_by_kind.len() == 1 {
        let (kind, by) = r.drafts_by_kind.first_key_value().unwrap();
        assert_eq!(Some(by), r.drafts.as_ref());
        assert!(by.proposed > 0);
        assert!(json.contains(&format!(
            r#""drafts_by_kind":{{"{}":{{"proposed":{},"accepted":{}}}}}"#,
            kind.name(),
            by.proposed,
            by.accepted
        )));
    }
    prompt.extend(&run.ids);
    branch.audit(&prompt)?;
    assert_eq!(branch.draft_list().contains(50001), prompt.contains(&50001));
    assert!(!cp.draft_list().contains(50001));
    Ok(run)
}

#[test]
fn receipts_omit_absent_fields_and_target_can_win_outside_shortlist() -> Result<()> {
    let pool = Pool::new(16, 4)?;
    let mut logits = vec![-10.; 50002];
    logits[50001] = 10.;
    for kind in DraftKind::ALL {
        let id = CacheIdentity::fixture(CacheMode::Q8_0, kind);
        let head = (!matches!(kind, Plain | NgramCopy)).then_some(Head::TrackRare);
        let room = pool.create(id, &[7, 8, 9, 1])?;
        let cfg = Config {
            count: 9,
            width: 4,
            draft_kinds: Some(if kind == Plain { vec![] } else { vec![kind] }),
            temperature: 0.,
            return_token_ids: kind != Plain,
        };
        let run = play(&room, &[7, 8, 9], logits.clone(), head, cfg, 1)?;
        assert_eq!(run.ids, [50001; 9]);
        let r = &run.receipt;
        assert_eq!(r.drafts.is_some(), kind != Plain);
        assert_eq!(r.drafts_by_kind.len(), usize::from(kind != Plain));
        assert_eq!(r.drafts_by_kind.contains_key(&kind), kind != Plain);
        if matches!(kind, Plain | NgramCopy) {
            println!("{} receipt {}", kind.name(), r.json());
        }
    }
    Ok(())
}

#[test]
fn sampled_copy_does_not_leave_rejected_kv_and_is_replayable() -> Result<()> {
    let id = CacheIdentity::fixture(CacheMode::Fp16, NgramCopy);
    let room = Pool::new(16, 4)?.create(id, &[1, 2, 3, 0, 0, 0])?;
    let replay = || -> Result<_> {
        let cfg = Config {
            draft_kinds: Some(vec![NgramCopy]),
            count: 128,
            width: 4,
            temperature: 0.85,
            return_token_ids: false,
        };
        let run = play(&room, &[1, 2, 3], vec![0., 1., 2., 3.], None, cfg, 219)?;
        let counts = &run.receipt.drafts_by_kind[&NgramCopy];
        assert!(counts.proposed > counts.accepted && counts.accepted > 0);
        assert!(counts.resumes.is_some());
        assert_eq!(run.receipt.drafts_by_kind.len(), 1);
        Ok(run.ids)
    };
    assert_eq!(replay()?, replay()?);
    Ok(())
}

fn drive(
    room: &Session,
    board: &[u32],
    kinds: Option<&[DraftKind]>,
    head: Option<Head>,
    temperature: f64,
) -> Result<Receipt> {
    let mut logits = vec![-1000.; 16];
    logits[7] = 0.;
    let cfg = Config {
        count: 4,
        width: 4,
        draft_kinds: kinds.map(<[_]>::to_vec),
        temperature,
        return_token_ids: false,
    };
    let run = play(room, board, logits, head, cfg, 1)?;
    assert_eq!(run.ids, [7; 4]);
    Ok(run.receipt)
}

#[test]
fn identity_validation_and_hello_advertise_only_weighted_pins() -> Result<()> {
    let fixture = |kind| CacheIdentity::fixture(CacheMode::Fp16, kind);
    let pinned = fixture(Mtp);
    assert_eq!(fixture(Plain), fixture(NgramCopy));
    for kind in DraftKind::ALL {
        let id = fixture(kind);
        let hello = id.hello(16)?;
        assert!(hello.contains(r#""v":1"#));
        assert!(hello.contains(r#""sessions":{"score":true,"snapshot":true}"#));
        if matches!(kind, Plain | NgramCopy) {
            assert!(id.draft_kind.is_none() && id.draft_weights_digest.is_none());
            assert!(!hello.contains("draft_kind") && !hello.contains("draft_weights_digest"));
            assert!(hello.contains(r#""kinds":["ngram_copy"]"#));
        } else {
            assert_eq!(id.draft_kind, Some(kind));
            assert!(id.draft_weights_digest.is_some());
            assert!(hello.contains(&format!(r#""draft_kind":"{}""#, kind.name())));
            assert!(hello.contains(r#""draft_weights_digest":"manifest-sha256:"#));
            assert!(hello.contains(&format!(r#""kinds":["{}","ngram_copy"]"#, kind.name())));
        }
    }
    println!("weighted hello {}", pinned.hello(16)?);
    let digest = pinned.draft_weights_digest.as_deref();
    for (kind, pin) in [
        (Some(Plain), None),
        (Some(NgramCopy), None),
        (Some(Plain), digest),
        (Some(NgramCopy), digest),
        (None, digest),
        (Some(Mtp), None),
        (Some(Mtp), Some("none")),
        (Some(Mtp), Some("manifest-sha256:none")),
    ] {
        let bad = CacheIdentity {
            draft_kind: kind,
            draft_weights_digest: pin.map(String::from),
            ..pinned.clone()
        };
        assert!(bad.validate().is_err());
        assert!(bad.hello(16).is_err());
    }
    Ok(())
}

#[test]
fn per_call_defaults_and_copy_only_ignore_inactive_heads() -> Result<()> {
    let pool = Pool::new(16, 8)?;
    for kind in DraftKind::ALL {
        let id = CacheIdentity::fixture(CacheMode::Fp16, kind);
        let room = pool.create(id, &[1, 2, 3, 7, 9])?;
        let run = |kinds, head| drive(&room, &[1, 2, 3], kinds, Some(head), 0.);
        let default = run(None, Head::Point)?;
        let expected = match kind {
            Plain | NgramCopy => None,
            k => Some(k),
        };
        let explicit = run(Some(expected.as_slice()), Head::Point)?;
        assert_eq!(explicit.drafts_by_kind, default.drafts_by_kind);
        assert_eq!(default.drafts.is_some(), expected.is_some());
        let plain = run(Some(&[]), Head::Disabled)?;
        assert!(plain.drafts.is_none());
        let copy = run(Some(&[NgramCopy]), Head::Disabled)?;
        assert_eq!(copy.drafts_by_kind.len(), 1);
        assert!(copy.drafts_by_kind[&NgramCopy].proposed > 0);
    }
    Ok(())
}

#[test]
fn per_call_draft_kinds_reject_invalid_and_unpinned_inputs() -> Result<()> {
    let pool = Pool::new(16, 4)?;
    for (pin, kinds) in [
        (Mtp, &[Plain][..]),
        (Mtp, &[Mtp, Plain]),
        (Mtp, &[NgramCopy, NgramCopy]),
        (Mtp, &[Mtp, Mtp]),
        (Mtp, &[Mtp, DFlash2]),
        (Mtp, &[DFlash2]),
        (Mtp, &[NgramCopy, DSpark]),
        (Plain, &[Mtp]),
    ] {
        let room = pool.create(CacheIdentity::fixture(CacheMode::Fp16, pin), &[1])?;
        let invalid = drive(&room, &[], Some(kinds), Some(Head::Disabled), 0.);
        assert_eq!(invalid.unwrap_err(), "invalid or unpinned draft kind");
    }
    let mtp = pool.create(CacheIdentity::fixture(CacheMode::Fp16, Mtp), &[1])?;
    assert_eq!(
        drive(&mtp, &[], None, None, 0.).unwrap_err(),
        "drafter binding"
    );
    Ok(())
}

#[test]
fn combined_copy_then_weighted_receipts_split_by_kind() -> Result<()> {
    let pool = Pool::new(16, 4)?;
    let id = CacheIdentity::fixture(CacheMode::Fp16, Mtp);
    let room = pool.create(id.clone(), &[1, 2, 3, 7, 9])?;
    // Copy proposes 7,9,1,2. After correction to 7 the head supplies both remaining tokens.
    for (kinds, temp) in [([Mtp, NgramCopy], 0.), ([NgramCopy, Mtp], 1.)] {
        let r = drive(&room, &[1, 2, 3], Some(&kinds), Some(Head::Point), temp)?;
        let by = &r.drafts_by_kind;
        assert_eq!(by.len(), 2);
        assert_eq!((by[&Mtp].proposed, by[&Mtp].accepted), (2, 2));
        assert_eq!((by[&NgramCopy].proposed, by[&NgramCopy].accepted), (4, 1));
        let total = r.drafts.as_ref().unwrap();
        assert_eq!((total.proposed, total.accepted), (6, 3));
        let json = r.json();
        assert!(json.contains(r#""drafts_by_kind":{"mtp":{"proposed":2,"accepted":2},"ngram_copy":{"proposed":4,"accepted":1}}"#));
        println!("combined receipt {json}");
    }
    let miss = pool.create(id, &[1, 2, 3])?;
    for kinds in [&[Mtp][..], &[NgramCopy], &[Mtp, NgramCopy]] {
        let r = drive(&miss, &[4, 5, 6], Some(kinds), Some(Head::Decline), 0.)?;
        assert!(r.drafts_by_kind.is_empty());
        let json = r.json();
        assert!(json.contains(r#""drafts_proposed":0,"drafts_accepted":0"#));
        assert!(!json.contains("drafts_by_kind"));
    }
    Ok(())
}

#[path = "contracts/checkpoints.rs"]
mod checkpoints;
#[path = "contracts/context.rs"]
mod context;
#[path = "contracts/digest.rs"]
mod digest;
#[path = "contracts/verify.rs"]
mod verify;

include!("../../../tests/support/cases.rs");

cases!(
    room_replay_50,
    "contracts/room_replay_50.rs",
    replay_50_against_no_cache_at_three_depths,
);

cases!(
    session_score,
    "contracts/session_score.rs",
    batched_matches_singles_and_scalar_score_bit_for_bit,
    actual_lcp_and_last_position_match_cold_replay_at_page_cuts,
    ordered_whole_vocab_natural_logs_and_read_only_receipt,
    invalid_shape_or_unpublished_pin_does_not_read,
    batched_preflight_refusals_name_the_tail_and_skip_the_backend,
    scalar_projection_and_stop_faults_name_the_tail,
    batched_backend_lane_maps_to_global_tail_across_passes,
    no_trace_prepared_attach_staged_append_and_next_generation,
);
