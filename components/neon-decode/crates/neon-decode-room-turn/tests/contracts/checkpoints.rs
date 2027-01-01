// SPDX-License-Identifier: Apache-2.0
use super::drive;
use neon_decode_room_turn::{
    cow_pool::Background, digest::sha256, CacheIdentity, CacheMode, DraftKind::*, Pool, Result,
};
use std::thread;

#[test]
fn oirs_has_one_encoding_for_a_pin_and_rejects_resigned_corruption() -> Result<()> {
    use CacheMode::{Fp16, Q8_0};
    for (size, other_size) in [(16, 256), (256, 16)] {
        for (mode, other_mode) in [(Fp16, Q8_0), (Q8_0, Fp16)] {
            let pool = Pool::new(size, 0)?;
            let id = CacheIdentity::fixture(mode, SoloSpec);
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
            let corrupt = |raw: &[u8]| empty.import(&id, &ids, raw, sha256(raw)).is_err();
            let mut bad = raw.clone();
            for pos in 0..raw.len() {
                bad[pos] ^= 1;
                assert!(corrupt(&bad), "byte {pos}");
                bad[pos] = raw[pos];
                assert!(corrupt(&raw[..pos]), "length {pos}");
            }
            bad.push(0);
            assert!(corrupt(&bad));
            assert!(empty.import(&id, &ids, raw, [0; 32]).is_err());
            let mut fields = vec![id.clone(); 7];
            fields[0].model_digest[1] ^= 1;
            fields[1].runtime_digest[3] ^= 1;
            fields[2].template_digest[0] ^= 1;
            fields[3].tokenizer_digest[0] ^= 1;
            fields[4].cache_mode = other_mode;
            fields[5].draft_kind = Some(Mtp);
            fields[6].draft_weights_digest = Some(format!("load-set-blake3:{}", "1".repeat(64)));
            let donation = pool.donate(&cp, ids.len())?;
            for changed in fields {
                changed.validate()?;
                assert!(pool.adopt(&donation, &changed, &ids).is_err());
                assert!(empty.import(&changed, &ids, raw, snap.sha256).is_err());
            }
            assert!(Pool::new(other_size, 0)?
                .import(&id, &ids, raw, snap.sha256)
                .is_err());
            assert_eq!(empty.stats().live_pages, 0);
        }
    }
    Ok(())
}

#[test]
fn oirs_snapshot_crosses_the_copy_toggle_but_not_a_weighted_pin() -> Result<()> {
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
        let a = drive(&restored, &ids[..3], Some(&[]), None, 0.)?;
        let b = drive(&restored, &ids[..3], Some(&[NgramCopy]), None, 0.)?;
        assert!(a.drafts.is_none());
        assert!(b.drafts_by_kind[&NgramCopy].proposed > 0);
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
fn competing_commits_pin_old_generation_and_cannot_aba() -> Result<()> {
    let p = Pool::new(16, 8)?;
    let id = CacheIdentity::fixture(CacheMode::Fp16, NgramCopy);
    let s = p.create(id, &[1; 33])?;
    let zero = s.checkpoint()?;
    // Stage the losing write before any thread can publish.
    let staged = s.append(&zero, &[0])?;
    let contenders = (50000..50008)
        .map(|id| s.append(&zero, &[id]))
        .collect::<Result<Vec<_>>>()?;
    let barrier = std::sync::Barrier::new(contenders.len());
    thread::scope(|scope| {
        let compete = |stage| {
            barrier.wait();
            s.suffix_commit(stage)
        };
        let jobs: Vec<_> = contenders
            .into_iter()
            .map(|stage| scope.spawn(move || compete(stage)))
            .collect();
        let results = jobs.into_iter().map(|j| j.join().unwrap());
        assert_eq!(results.filter(Result::is_ok).count(), 1);
    });
    let one = s.checkpoint()?;
    assert_eq!(one.epoch(), 1);
    assert_eq!(one.draft_list().rare().len(), 1);
    let mut pinned = s.fork(&one)?;
    let two = s.restore(&one, &zero)?;
    assert_eq!(two.frontier(), zero.frontier());
    assert!(two.draft_list().rare().is_empty());
    assert!(s.suffix_commit(staged).is_err());
    assert!(s.fork(&zero).is_err());
    assert_eq!(pinned.state(), one.state());
    pinned.prefill(&[42])?;
    assert_eq!(s.checkpoint()?.epoch(), 2);
    assert_eq!(two.ids(), vec![1; 33]);
    drop(s);
    assert!(pinned.cancelled());
    assert!(pinned.prefill(&[9]).is_err());
    drop((one, two, zero, pinned));
    assert_eq!(p.stats().live_pages, 0);
    Ok(())
}

#[test]
fn same_metadata_never_bypasses_tokens_or_lineage() -> Result<()> {
    assert!(Pool::new(32, 0).is_err());
    let p = Pool::new(16, 0)?;
    let ids = vec![4; 33];
    let id = CacheIdentity::fixture(CacheMode::Fp16, NgramCopy);
    let a = p.create(id.clone(), &ids)?;
    let cp = a.checkpoint()?;
    let donation = p.donate(&cp, 33)?;
    let b = p.adopt(&donation, &id, &ids)?;
    assert!(b.fork(&cp).is_err());
    assert!(b.restore(&b.checkpoint()?, &cp).is_err());
    for i in 0..ids.len() {
        let mut bad = ids.clone();
        bad[i] = 1;
        assert!(p.adopt(&donation, &id, &bad).is_err());
        assert!(a.fork_prompt(&cp, &id, &bad).is_err());
    }
    assert!(Pool::new(16, 0)?.adopt(&donation, &id, &ids).is_err());
    let plain = CacheIdentity::fixture(CacheMode::Fp16, Plain);
    p.adopt(&donation, &plain, &ids)?;
    a.fork_prompt(&cp, &plain, &ids)?;
    for wrong in [
        CacheIdentity::fixture(CacheMode::Q8_0, NgramCopy),
        CacheIdentity::fixture(CacheMode::Fp16, Mtp),
    ] {
        assert!(p.adopt(&donation, &wrong, &ids).is_err());
        assert!(a.fork_prompt(&cp, &wrong, &ids).is_err());
    }
    let folded = b.fold(&b.checkpoint()?, 19, &[55555, 5])?;
    folded.audit(&[&ids[..19], &[55555, 5]].concat())?;
    cp.audit(&ids)?;
    assert!(b.fold(&folded, 22, &[]).is_err());
    Ok(())
}

#[test]
fn prepared_keyframe_cannot_cross_cut_board_or_token_frontier() -> Result<()> {
    let p = Pool::new(16, 2)?;
    let id = CacheIdentity::fixture(CacheMode::Fp16, NgramCopy);
    let s = p.create(id, &[11; 80])?;
    let mut cp = s.checkpoint()?;
    let policy = Background {
        chunk: 8,
        priority: 1,
    };
    let key = vec![44; 40];
    let mut other = key.clone();
    other[39] = 59;
    assert!(s.prepare_fold(&cp, 19, key.clone(), policy)?.join()?);
    assert_eq!(s.fork(&cp)?.prefill(&key)?, 0);
    for (cut, keep, tokens) in [(19, 19, &other), (19, 17, &key), (11, 11, &key)] {
        assert!(s.prepare_fold(&cp, cut, key.clone(), policy)?.join()?);
        let before = p.stats();
        let next = s.fold(&cp, keep, tokens)?;
        if cut == keep && tokens == &key {
            assert_eq!(p.stats(), before);
        }
        next.audit(&[&[11; 19][..keep], &tokens[..]].concat())?;
        cp = next;
    }
    Ok(())
}
