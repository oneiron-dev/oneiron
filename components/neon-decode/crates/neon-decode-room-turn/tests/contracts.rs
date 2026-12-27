// SPDX-License-Identifier: Apache-2.0
#![forbid(unsafe_code)]
use neon_decode_room_turn::{
    batch_suffix::{batch_suffix, serial},
    cow_pool::Hybrid,
    digest::{hex, ids_sha256, sha256},
    draft_list::DraftList,
    generate::{Config, Drafter, Proposal, Run, Target},
    verify::Prng,
    CacheIdentity, CacheMode, DraftKind, Pool, Result, Session,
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
#[test]
fn oirs_has_one_encoding_for_a_pin_and_rejects_resigned_corruption() -> Result<()> {
    for size in [16, 256] {
        for mode in [CacheMode::Fp16, CacheMode::Q8_0] {
            let pool = Pool::new(size, 0)?;
            let id = CacheIdentity::fixture(mode, DraftKind::SoloSpec);
            let mut ids = vec![1, 2, 3, 4, 5, 65537];
            ids.extend([u32::MAX; 253]);
            let s = pool.create(id.clone(), &ids)?;
            let cp = s.checkpoint()?;
            let snap = cp.export()?;
            let raw = &snap.bytes;
            assert_eq!(&raw[..4], b"OIRS");
            assert_eq!(raw[4..8], 1u32.to_le_bytes());
            let end = 16 + u64::from_le_bytes(raw[8..16].try_into().unwrap()) as usize;
            assert_eq!(raw.len(), end + 36 + ids.len() * (mode.kv_bytes() + 8));
            let other = Pool::new(size, 0)?;
            let restored = other.import(&id, &ids, raw, snap.sha256)?;
            assert_eq!(snap, restored.checkpoint()?.export()?);
            let tail = vec![9, 42, 65536];
            let next = s.suffix_commit(s.append(&cp, &tail)?)?;
            let after = restored.suffix_commit(restored.append(&restored.checkpoint()?, &tail)?)?;
            assert_eq!(next.export()?, after.export()?);
            let empty = Pool::new(size, 0)?;
            for pos in [
                0,
                4,
                8,
                15,
                16,
                end - 1,
                end,
                end + 16,
                end + 20,
                end + 36,
                raw.len() - 1,
            ] {
                let mut bad = raw.clone();
                bad[pos] ^= 1;
                assert!(
                    empty.import(&id, &ids, &bad, sha256(&bad)).is_err(),
                    "byte {pos}"
                );
            }
            for len in [0, 15, end, raw.len() - 1] {
                assert!(empty
                    .import(&id, &ids, &raw[..len], sha256(&raw[..len]))
                    .is_err());
            }
            let mut extra = raw.clone();
            extra.push(0);
            assert!(empty.import(&id, &ids, &extra, sha256(&extra)).is_err());
            assert!(empty.import(&id, &ids, raw, [0; 32]).is_err());
            let mut fields = vec![id.clone(); 7];
            fields[0].model_digest[1] ^= 1;
            fields[1].runtime_digest[3] ^= 1;
            fields[2].template_digest[0] ^= 1;
            fields[3].tokenizer_digest[0] ^= 1;
            fields[4].cache_mode = if mode == CacheMode::Fp16 {
                CacheMode::Q8_0
            } else {
                CacheMode::Fp16
            };
            fields[5].draft_kind = Some(DraftKind::Mtp);
            fields[6].draft_weights_digest = Some(format!("load-set-blake3:{}", "1".repeat(64)));
            for changed in fields {
                changed.validate()?;
                assert!(empty.import(&changed, &ids, raw, snap.sha256).is_err());
            }
            assert!(Pool::new(272 - size, 0)?
                .import(&id, &ids, raw, snap.sha256)
                .is_err());
            assert_eq!(empty.stats().live_pages, 0);
        }
    }
    Ok(())
}
struct RareTarget(Vec<f32>);
impl Target for RareTarget {
    fn logits(&mut self, _: Hybrid, _: usize, _: usize) -> &[f32] {
        &self.0
    }
}
struct FakeHead;
impl Drafter for FakeHead {
    fn draft(&mut self, _: Hybrid, i: usize, list: &DraftList, n: usize) -> Result<Vec<Proposal>> {
        assert_eq!(list.contains(50001), i > 0);
        Ok((0..n).map(|_| Proposal { id: 7, q: None }).collect())
    }
}
#[test]
fn receipts_omit_absent_fields_and_target_can_win_outside_shortlist() -> Result<()> {
    let pool = Pool::new(16, 4)?;
    let mut target = RareTarget(vec![-10.; 50002]);
    target.0[50001] = 10.;
    for kind in DraftKind::ALL {
        let id = CacheIdentity::fixture(CacheMode::Q8_0, kind);
        let room = pool.create(id, &[7, 8, 9, 1])?;
        let cp = room.checkpoint()?;
        let mut branch = room.fork(&cp)?;
        let mut h = FakeHead;
        let head = if matches!(kind, DraftKind::Plain | DraftKind::NgramCopy) {
            None
        } else {
            Some(&mut h as &mut dyn Drafter)
        };
        let run = branch.generate(
            Instant::now(),
            &[7, 8, 9],
            &mut target,
            head,
            Config {
                count: 9,
                width: 4,
                draft_kinds: if kind == DraftKind::Plain {
                    Some(vec![])
                } else {
                    Some(vec![kind])
                },
                temperature: 0.,
                return_token_ids: kind != DraftKind::Plain,
            },
            &mut Prng::new(1),
        )?;
        assert_eq!(run.ids, vec![50001; 9]);
        assert!(branch.draft_list().contains(50001));
        assert!(!cp.draft_list().contains(50001));
        let r = &run.receipt;
        let json = r.json();
        assert!(!json.contains("queue_wait"));
        assert_eq!(r.cached_tokens, 4);
        assert_eq!(r.output_tokens, 9);
        if kind == DraftKind::Plain {
            assert!(r.drafts.is_none() && r.drafts_by_kind.is_empty());
            assert!(!json.contains("drafts_"));
            assert!(!json.contains("token_ids") && !json.contains("prompt_ids_sha256"));
        } else {
            assert_eq!(r.token_ids.as_ref(), Some(&run.ids));
            assert_eq!(
                r.prompt_ids_sha256,
                Some(hex(&ids_sha256(&[7, 8, 9, 1, 7, 8, 9])))
            );
            let totals = r.drafts.as_ref().unwrap();
            assert!(totals.proposed > 0);
            assert_eq!(r.drafts_by_kind.len(), 1);
            let by_kind = r.drafts_by_kind.get(&kind).expect("draft kind entry");
            assert_eq!(
                (by_kind.proposed, by_kind.accepted),
                (totals.proposed, totals.accepted)
            );
            assert!(json.contains(&format!(
                r#""drafts_by_kind":{{"{}":{{"proposed":{},"accepted":{}}}}}"#,
                kind.name(),
                by_kind.proposed,
                by_kind.accepted
            )));
        }
        if kind == DraftKind::Plain || kind == DraftKind::NgramCopy {
            println!("{} receipt {json}", kind.name());
        }
    }
    Ok(())
}
#[test]
fn sampled_copy_does_not_leave_rejected_kv_and_is_replayable() -> Result<()> {
    let pool = Pool::new(16, 4)?;
    let s = pool.create(
        CacheIdentity::fixture(CacheMode::Fp16, DraftKind::NgramCopy),
        &[1, 2, 3, 0, 0, 0],
    )?;
    let cp = s.checkpoint()?;
    let mut previous = None;
    for _ in 0..2 {
        let mut branch = s.fork(&cp)?;
        let mut rng = Prng::new(219);
        let run = branch.generate(
            Instant::now(),
            &[1, 2, 3],
            &mut RareTarget(vec![0., 1., 2., 3.]),
            None,
            Config {
                draft_kinds: Some(vec![DraftKind::NgramCopy]),
                count: 128,
                width: 4,
                temperature: 0.85,
                return_token_ids: false,
            },
            &mut rng,
        )?;
        let json = run.receipt.json();
        let copy_counts = run
            .receipt
            .drafts_by_kind
            .get(&DraftKind::NgramCopy)
            .cloned();
        let d = run.receipt.drafts.unwrap();
        assert!(d.proposed > d.accepted && d.accepted > 0);
        let kc = copy_counts.expect("copy kind entry");
        assert_eq!((kc.proposed, kc.accepted), (d.proposed, d.accepted));
        assert_eq!(kc.resumes, d.resumes);
        assert!(kc.resumes.is_some());
        assert!(json.contains(&format!(
            r#""drafts_by_kind":{{"ngram_copy":{{"proposed":{},"accepted":{}}}}}"#,
            kc.proposed, kc.accepted
        )));
        let mut ids = cp.ids();
        ids.extend([1, 2, 3]);
        ids.extend(&run.ids);
        branch.audit(&ids)?;
        if let Some(want) = previous {
            assert_eq!(run.ids, want);
        }
        previous = Some(run.ids);
    }
    Ok(())
}

// A weighted head can also decline the window. When it does propose,
// q is its true point mass, usable for both greedy and sampled verification.
struct FixedHead(Option<u32>);
impl Drafter for FixedHead {
    fn draft(&mut self, _: Hybrid, _: usize, _: &DraftList, n: usize) -> Result<Vec<Proposal>> {
        let Some(id) = self.0 else {
            return Ok(Vec::new());
        };
        let mut q = vec![0.; 16];
        q[id as usize] = 1.;
        Ok((0..n)
            .map(|_| Proposal {
                id,
                q: Some(q.clone()),
            })
            .collect())
    }
}
struct DisabledHead;
impl Drafter for DisabledHead {
    fn draft(&mut self, _: Hybrid, _: usize, _: &DraftList, _: usize) -> Result<Vec<Proposal>> {
        panic!("head used despite per-call disable")
    }
}
fn drive(
    room: &Session,
    board: &[u32],
    draft_kinds: Option<Vec<DraftKind>>,
    head: Option<&mut dyn Drafter>,
    temperature: f64,
) -> Result<Run> {
    let mut target = RareTarget(vec![-1000.; 16]);
    target.0[7] = 0.;
    let mut branch = room.fork(&room.checkpoint()?)?;
    let run = branch.generate(
        Instant::now(),
        board,
        &mut target,
        head,
        Config {
            count: 4,
            width: 4,
            draft_kinds,
            temperature,
            return_token_ids: false,
        },
        &mut Prng::new(1),
    )?;
    assert_eq!(run.ids, [7; 4]);
    let mut ids = room.checkpoint()?.ids();
    ids.extend(board);
    ids.extend(&run.ids);
    branch.audit(&ids)?;
    let json = run.receipt.json();
    assert!(!json.contains("thermal") && !json.contains("power"));
    Ok(run)
}

#[test]
fn identity_validation_and_hello_advertise_only_weighted_pins() -> Result<()> {
    use DraftKind::*;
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
fn oirs_snapshot_crosses_the_copy_toggle_but_not_a_weighted_pin() -> Result<()> {
    use DraftKind::*;
    let ids = [1, 2, 3, 7, 9];
    for mode in [CacheMode::Fp16, CacheMode::Q8_0] {
        let plain = CacheIdentity::fixture(mode, Plain);
        let copy = CacheIdentity::fixture(mode, NgramCopy);
        let mtp = CacheIdentity::fixture(mode, Mtp);
        let pool = Pool::new(16, 4)?;
        let snap = pool.create(plain.clone(), &ids)?.checkpoint()?.export()?;
        assert_eq!(
            snap,
            pool.create(copy.clone(), &ids)?.checkpoint()?.export()?
        );
        let n = u64::from_le_bytes(snap.bytes[8..16].try_into().unwrap()) as usize;
        let header = std::str::from_utf8(&snap.bytes[16..16 + n]).unwrap();
        assert!(!header.contains("draft_") && !header.contains("ngram_copy"));
        let other = Pool::new(16, 4)?;
        let restored = other.import(&copy, &ids, &snap.bytes, snap.sha256)?;
        let a = drive(&restored, &ids[..3], Some(vec![]), None, 0.)?;
        let b = drive(&restored, &ids[..3], Some(vec![NgramCopy]), None, 0.)?;
        assert_eq!(a.ids, b.ids);
        assert!(a.receipt.drafts.is_none());
        assert!(b.receipt.drafts_by_kind[&NgramCopy].proposed > 0);
        assert_eq!(snap, restored.checkpoint()?.export()?);
        assert!(other.import(&mtp, &ids, &snap.bytes, snap.sha256).is_err());
        let weighted = pool.create(mtp, &ids)?.checkpoint()?.export()?;
        assert!(other
            .import(&plain, &ids, &weighted.bytes, weighted.sha256)
            .is_err());
    }
    Ok(())
}

#[test]
fn per_call_draft_kinds_defaults_explicit_and_ignored_head() -> Result<()> {
    use DraftKind::*;
    let pool = Pool::new(16, 8)?;
    for kind in [Plain, Mtp] {
        let room = pool.create(
            CacheIdentity::fixture(CacheMode::Fp16, kind),
            &[1, 2, 3, 7, 9],
        )?;
        let board = &[1, 2, 3];
        let default = drive(&room, board, None, Some(&mut FixedHead(Some(7))), 0.)?;
        let explicit = drive(
            &room,
            board,
            Some(if kind == Plain { vec![] } else { vec![kind] }),
            Some(&mut FixedHead(Some(7))),
            0.,
        )?;
        assert_eq!(
            explicit.receipt.drafts_by_kind,
            default.receipt.drafts_by_kind
        );
        assert_eq!(default.receipt.drafts.is_some(), kind == Mtp);
        let plain = drive(&room, board, Some(vec![]), Some(&mut DisabledHead), 0.)?;
        assert!(!plain.receipt.json().contains("drafts_"));
        let copy = drive(
            &room,
            board,
            Some(vec![NgramCopy]),
            Some(&mut DisabledHead),
            0.,
        )?;
        assert_eq!(copy.receipt.drafts_by_kind.len(), 1);
        assert!(copy.receipt.drafts_by_kind[&NgramCopy].proposed > 0);
    }
    Ok(())
}

#[test]
fn per_call_draft_kinds_reject_invalid_and_unpinned_inputs() -> Result<()> {
    use DraftKind::*;
    let pool = Pool::new(16, 4)?;
    let room = pool.create(CacheIdentity::fixture(CacheMode::Fp16, Mtp), &[1])?;
    for kinds in [
        vec![Plain],
        vec![Mtp, Plain],
        vec![NgramCopy, NgramCopy],
        vec![Mtp, Mtp],
        vec![Mtp, DFlash2],
        vec![DFlash2],
        vec![NgramCopy, DSpark],
    ] {
        assert!(drive(&room, &[], Some(kinds), Some(&mut DisabledHead), 0.).is_err());
    }
    assert!(drive(&room, &[], None, None, 0.).is_err());
    let plain = pool.create(CacheIdentity::fixture(CacheMode::Fp16, Plain), &[1])?;
    assert!(drive(&plain, &[], Some(vec![Mtp]), Some(&mut DisabledHead), 0.).is_err());
    Ok(())
}

#[test]
fn combined_copy_then_weighted_receipts_split_by_kind() -> Result<()> {
    use DraftKind::*;
    let pool = Pool::new(16, 4)?;
    let room = pool.create(
        CacheIdentity::fixture(CacheMode::Fp16, Mtp),
        &[1, 2, 3, 7, 9],
    )?;
    // Copy proposes 7,9,1,2. Accept 7, correct 9 to 7. No 3,7,7 trigram:
    // the MTP head now supplies both remaining tokens. Test both q paths.
    for (kinds, temperature) in [(vec![Mtp, NgramCopy], 0.), (vec![NgramCopy, Mtp], 1.)] {
        let run = drive(
            &room,
            &[1, 2, 3],
            Some(kinds),
            Some(&mut FixedHead(Some(7))),
            temperature,
        )?;
        let by = &run.receipt.drafts_by_kind;
        assert_eq!(by.len(), 2);
        assert_eq!((by[&Mtp].proposed, by[&Mtp].accepted), (2, 2));
        assert_eq!((by[&NgramCopy].proposed, by[&NgramCopy].accepted), (4, 1));
        let totals = run.receipt.drafts.as_ref().unwrap();
        assert_eq!((totals.proposed, totals.accepted), (6, 3));
        let json = run.receipt.json();
        assert!(json.contains(r#""drafts_by_kind":{"mtp":{"proposed":2,"accepted":2},"ngram_copy":{"proposed":4,"accepted":1}}"#));
        println!("combined receipt {json}");
    }
    Ok(())
}

#[test]
fn draft_receipts_omit_by_kind_when_nothing_is_proposed() -> Result<()> {
    use DraftKind::*;
    let pool = Pool::new(16, 4)?;
    let room = pool.create(CacheIdentity::fixture(CacheMode::Fp16, Mtp), &[1, 2, 3])?;
    for kinds in [vec![Mtp], vec![NgramCopy], vec![Mtp, NgramCopy]] {
        let run = drive(
            &room,
            &[4, 5, 6],
            Some(kinds),
            Some(&mut FixedHead(None)),
            0.,
        )?;
        assert!(run.receipt.drafts_by_kind.is_empty());
        let json = run.receipt.json();
        assert!(json.contains(r#""drafts_proposed":0,"drafts_accepted":0"#));
        assert!(!json.contains("drafts_by_kind"));
    }
    Ok(())
}

include!("../../../tests/support/cases.rs");

cases!(
    room_replay_50, "contracts/room_replay_50.rs",
    replay_50_against_no_cache_at_three_depths,
);

cases!(
    score_batched, "contracts/score_batched.rs",
    batched_matches_singles_and_scalar_score_bit_for_bit,
    batched_actual_lcp_and_last_position_match_cold_replay,
    batched_preflight_refusals_name_the_tail_and_skip_the_backend,
    batched_invalid_shape_or_unpublished_pin_does_not_read,
    batched_backend_lane_maps_to_global_tail_across_passes,
    batched_bad_backend_rows_refuse_wholly,
    batched_cancel_before_and_during_passes_refuses_wholly,
    batched_no_trace_prepared_attach_staged_append_and_next_generation,
);

cases!(
    session_score, "contracts/session_score.rs",
    singles_match_packed_reversed_and_ragged_passes_bit_for_bit,
    actual_lcp_and_last_position_match_cold_replay_at_page_cuts,
    ordered_whole_vocab_natural_logs_and_read_only_receipt,
    late_label_projection_and_stop_faults_refuse_everything_and_name_the_tail,
    no_trace_prepared_attach_staged_append_and_next_generation,
    invalid_shape_or_unpublished_pin_does_not_read,
);
