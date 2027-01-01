use crate::{harness::*, peer};
use pack_hubs::{forms::*, kinds, verbs, words};
use proofs_host::{done, refused};

fn shown(v: &mut Vault, r: &RefArgs) -> UpdateSeen {
    let [only]: [UpdateSeen; 1] =
        v.owner::<_, Vec<UpdateSeen>>(verbs::UPDATES, &HubArgs { hub: r.hub }, home()).try_into().unwrap();
    only
}

fn check(v: &mut Vault, r: &RefArgs, rev: &str, files: Vec<PackageFile>, expected: UpdateState) -> UpdateSeen {
    let hash = hash_of(&files);
    v.shelve(&r.ref_string, rev, files);
    let checked: UpdatesChecked = v.owner(verbs::UPDATE_CHECK, r, home());
    assert_eq!(
        checked,
        UpdatesChecked { refs: 1, proposed: u32::from(expected == UpdateState::Proposed), refused: 0 }
    );
    let seen = shown(v, r);
    assert_eq!(seen.update.state, expected);
    assert_eq!(seen.update.content_hash, hash);
    seen
}

#[test]
fn a_settlement_of_a_proposal_that_was_replaced_or_whose_refs_pin_changed_is_refused_and_nothing_is_taken() {
    use pack_agent_definitions::{
        PACK,
        forms::{DefinitionListed, ListArgs},
        verbs::LIST,
    };
    let mut v = Vault::installed();
    let r = v.reference("agents/otter-watcher", HubTrust::Verified);
    let follow = |v: &mut Vault, tag: &str| v.follow(&r, HubPin::Tag(tag.into()), DEFINITION, PACK, false);
    let count = |v: &mut Vault| {
        v.owner::<_, Vec<DefinitionListed>>(LIST, &ListArgs { words: None, with_retired: false }, home()).len()
    };
    let settle = |seen: &UpdateSeen, take| UpdateSettle {
        hub: r.hub,
        ref_string: r.ref_string.clone(),
        take,
        proposal: seen.proposal,
        ref_version: seen.ref_version,
    };
    follow(&mut v, "stable");
    v.shelve(&r.ref_string, "rev-7", definition_files("Count the otters at dusk."));
    let in_use = v.fetch(&r).content_hash;
    done(v.take(&r, &in_use), &verbs::TAKE);

    let first = definition_files("Count the otters at dawn and at dusk.");
    let second = definition_files("Count the otters and send the tally to the lighthouse keeper.");
    let old = check(&mut v, &r, "rev-8", first, UpdateState::Proposed);
    let new = check(&mut v, &r, "rev-9", second, UpdateState::Proposed);
    for (seen, tag_changed) in [(&old, false), (&new, true)] {
        if tag_changed {
            follow(&mut v, "beta");
        }
        for take in [true, false] {
            let answer = v.owner_answer(verbs::UPDATE_SETTLE, &settle(seen, take), home());
            assert_eq!(refused(answer).word, words::UPDATE_CHANGED);
            assert_eq!(count(&mut v), 1);
            assert_eq!(v.list()[0].refs[0].latest_taken.as_ref(), Some(&in_use));
        }
    }

    let latest = shown(&mut v, &r);
    let settled: UpdateSettled = v.owner(verbs::UPDATE_SETTLE, &settle(&latest, true), home());
    assert_eq!(settled.state, UpdateState::Taken);
    assert_eq!(count(&mut v), 2);
    assert_eq!(v.list()[0].refs[0].latest_taken.as_ref(), Some(&new.update.content_hash));
}

#[test]
fn a_new_commit_with_the_same_bytes_needs_one_fetch_to_refresh_the_held_origin() {
    let mut v = Vault::installed();
    let r = v.reference(REF, HubTrust::Community);
    let change = |v: &mut Vault, rev: &str| {
        v.follow(&r, HubPin::Commit(rev.into()), peer::KIND, peer::KEEPER, false);
        v.shelve(REF, rev, skill_files());
    };
    change(&mut v, &"a".repeat(40));
    let hash = v.fetch(&r).content_hash;
    let (_, taken) = done(v.take(&r, &hash), &verbs::TAKE);
    let b = "b".repeat(40);
    change(&mut v, &b);
    assert_eq!(refused(v.take(&r, &hash)).word, words::UPDATE_CHANGED);
    let fetched = v.fetch(&r);
    assert_eq!(fetched.content_hash, hash);
    assert!(fetched.origin_written);

    // The next take could write the holder back.
    let rows = v.rows_and_reopen();
    let origins: Vec<_> = rows.iter().filter(|(k, _)| k.table == kinds::ORIGIN).collect();
    let [(key, row)] = origins.as_slice() else { panic!("expected one held origin") };
    let origin: OriginKept = row.read_in_form().unwrap();
    assert!(taken.changed.contains(key));
    assert_eq!(origin.revision, b);
    assert_eq!(origin.pin, HubPin::Commit(b));
    assert_eq!(origin.holder, Some(OriginHolder { taker: peer::KEEPER, version: Some(peer::version_of(&hash)) }));
    done(v.take(&r, &hash), &verbs::TAKE);
    assert!(!v.fetch(&r).origin_written);
}

#[test]
fn only_an_opted_in_ref_with_a_readable_non_widening_update_can_auto_take() {
    use UpdateState::{Proposed, Taken};
    for (opted_in, tools, expected) in [
        (true, r#"["mail.read"]"#, Taken),
        (true, r#"["mail.read","mail.send"]"#, Proposed),
        (false, r#"["mail.read","mail.list"]"#, Proposed),
        (true, "[not a list", Proposed),
    ] {
        let mut v = Vault::installed();
        let (r, old) = v.tagged_skill_in_use(opted_in);
        v.reopen();
        if !opted_in {
            v.fetch(&r);
        }
        let files = tagged_skill("2.0.0", tools);
        let record = files[0].content.clone();
        let update = check(&mut v, &r, "v2", files, expected).update;
        assert_eq!(update.in_use, old);
        let latest = if expected == Taken { &update.content_hash } else { &old };
        assert_eq!(v.list()[0].refs[0].latest_taken.as_ref(), Some(latest));
        let calls = v.kept.lock().unwrap();
        assert_eq!(calls.len(), if expected == Taken { 2 } else { 1 });
        if expected == Taken {
            assert_eq!(calls[1].content_hash, update.content_hash);
            assert_eq!(calls[1].bytes, record);
            assert_eq!(calls[1].scan.unwrap().risk, ScanRisk::Low);
        }
    }
}

#[test]
fn a_missing_baseline_needs_settlement_and_a_flagged_update_never_reaches_the_taker() {
    let mut v = Vault::installed();
    let (r, v1) = v.tagged_skill_in_use(true);
    let mut flagged = tagged_skill("2.0.0", "[]");
    flagged.push(file("notes/key.txt", &format!("sk-{}", "a1B2c3D4".repeat(6))));
    v.shelve(REF, "v2", flagged);
    let checked: UpdatesChecked = v.owner(verbs::JOB_UPDATE, &Nothing {}, home());
    assert_eq!(checked.refused, 1);
    assert_eq!(v.list()[0].refs[0].latest_taken.as_ref(), Some(&v1));
    assert_eq!(v.kept.lock().unwrap().len(), 1);
    v.owner::<_, PackageDone>(verbs::DROP, &package(&r, &v1), home());
    check(&mut v, &r, "v3", tagged_skill("3.0.0", "[]"), UpdateState::Proposed);
    assert_eq!(v.kept.lock().unwrap().len(), 1);
}
