//! Health through the same installed pack and call door as the other reads. Load
//! rows in dependency order so Memory itself makes each lineage over standing rows.
use super::*;
use core_memory::shapes::{KIND_CLAIM, KIND_LINEAGE, KIND_RECORD};
use core_memory::{
    Writer, WriterClass, claim_id, claim_key, lineage_for, lineage_key, record_id, record_key,
};
use core_pack_api::rows::memory::{ApprovalState, BeliefState, RecordBody};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Change, Draft, Op, Stamp, TABLE_LAST_USE, View};
use pack_memory_consolidation::body::strength_key;
use std::time::Instant;

fn stamp(v: &mut Vault) -> Stamp {
    Stamp {
        who: v.owner_person().0,
        when: Moment(v.now()),
        basis: Id::of(TEST, &[b"health records"]),
        machine: Id::of(TEST, &[b"writer"]),
    }
}

fn writer(stamp: Stamp) -> Writer {
    Writer {
        id: stamp.who,
        class: WriterClass::Human,
    }
}

fn put(draft: Draft, stamp: Stamp) -> Op {
    let (key, row) = draft.stamped(&stamp);
    Op::Put { key, row }
}

fn derived(view: &dyn View, draft: Draft, from: &[RowKey], stamp: Stamp) -> [Op; 2] {
    let lineage = lineage_for(view, from).expect("standing sources");
    let side = Draft::of(lineage_key(&draft.key), KIND_LINEAGE, draft.place, &lineage);
    [put(draft, stamp), put(side, stamp)]
}

fn fact(subject: EntityId, place: Place, n: usize, kind: Name, stamp: Stamp) -> Draft {
    let predicate = Name::new("fact.drinks");
    let key = claim_key(subject, claim_id(subject, &predicate, &n.to_be_bytes()));
    let claim = ClaimBody {
        subject,
        predicate,
        value: format!("blend {n}"),
        holds: Window::ALWAYS,
        believed: Window {
            from: Some(stamp.when),
            until: None,
        },
        writer: writer(stamp),
        source: Source::UserStated,
        level: level::PRIVATE,
        belief: BeliefState::Believed,
        approval: ApprovalState::Approved,
        supersedes: None,
        replaced_by: None,
    };
    Draft::of(key, kind, place, &claim)
}

fn strength(view: &dyn View, claim: &RowKey, place: Place, stamp: Stamp) -> [Op; 2] {
    let mut from = vec![claim.clone()];
    from.extend(core_memory::lineage_of(view, claim).unwrap().written_from);
    let value = StrengthRow {
        distinct_sources: (from.len() - 1) as u32,
        sittings_and_speakers: 1,
        last_activity: stamp.when.0,
        ..StrengthRow::default()
    };
    let row = Draft::in_form(strength_key(claim), kinds::STRENGTH, place, &value).unwrap();
    derived(view, row, &from, stamp)
}

#[test]
fn consolidate_health_write_invalidates_kept_count_and_recomputes() {
    let mut vault = vault();
    let a = home();
    let ana = entity(&mut vault, "ana", a);
    claim(&mut vault, ana, "tea", Source::UserStated, &[], "one", a);
    let before: Health = vault.owner(verbs::HEALTH, &(), a);
    assert_eq!(
        before,
        Health {
            believed: 1,
            ..Health::default()
        }
    );

    claim(&mut vault, ana, "water", Source::UserStated, &[], "two", a);
    let after: Health = vault.owner(verbs::HEALTH, &(), a);
    assert_eq!(
        after,
        Health {
            believed: 2,
            ..before
        }
    );
}

#[test]
fn invalidating_health_does_not_use_an_unrelated_claims_lineage() {
    let mut vault = vault();
    let a = home();
    let ana = entity(&mut vault, "ana", a);
    let sam = entity(&mut vault, "sam", a);
    let note = vault.keep_record("tea at lunch", a);
    let tea = claim(
        &mut vault,
        ana,
        "tea",
        Source::UserStated,
        &[note],
        "one",
        a,
    );
    let side = lineage_key(&tea);
    let written = vault.last_use_of(&side).expect("standing lineage");
    vault.machine.later(DAY + 1);

    // Isolate the write between samples: no health read has run yet.
    claim(&mut vault, sam, "water", Source::UserStated, &[], "two", a);
    assert_eq!(vault.last_use_of(&side), Some(written));
}

#[test]
fn consolidate_health_50k_store_runs_under_20ms() {
    #[cfg(not(debug_assertions))]
    const LIMIT_MS: f64 = 20.0;
    #[cfg(debug_assertions)]
    const LIMIT_MS: f64 = 2000.0;

    let mut vault = vault();
    let a = vault.start_project("A", home().world);
    let b = vault.start_project("B", home().world);
    let ana = entity(&mut vault, "ana", a);
    let ben = entity(&mut vault, "ben", b);
    let agent = steward_agent(&mut vault);
    let old = stamp(&mut vault);
    vault.machine.later(quiet_ms());
    let fresh = stamp(&mut vault);
    // Last uses are coalesced within a day. Make even fresh rows old enough to
    // expose a use, but short of the quiet threshold.
    vault.machine.later(DAY + 1);
    // Use a fresh subject so stating a claim never reads the old seeded claims
    // or advances their last uses.
    let sam = entity(&mut vault, "sam", a);
    // Include the claim writer's own reads in the last-use baseline without
    // adding to A's counts. Its later uses coalesce within the same day.
    claim(&mut vault, ben, "tea", Source::UserStated, &[], "seed", b);
    let mut expected_use = Vec::new();
    vault.close();
    let uses = {
        let (store, mut out) = vault.machine.closed_store_with_writer();
        let mut notes = Vec::new();
        // 400 shared records in A, 100 in B and 40,000 unrelated records.
        for start in (0usize..40_500).step_by(4096) {
            let mut ops = Vec::new();
            for n in start..(start + 4096).min(40_500) {
                let key = record_key(record_id(&KIND_RECORD, &n.to_be_bytes()));
                let record = RecordBody {
                    text: format!("Tasting notes from visit {n}"),
                    fields: Default::default(),
                    writer: writer(old),
                    source: Source::UserStated,
                    level: level::PRIVATE,
                    occurred: None,
                };
                let place = if n < 400 { a } else { b };
                if n < 500 {
                    notes.push(key.clone());
                    expected_use.push((key.clone(), old.when));
                }
                ops.push(put(Draft::of(key, KIND_RECORD, place, &record), old));
            }
            out.apply(Change {
                expects: vec![],
                ops,
            })
            .unwrap();
        }
        let records = store.snapshot();
        let mut claims = Vec::new();
        let mut ops = Vec::new();
        for n in 0..5000 {
            let (person, place) = if n < 4000 { (ana, a) } else { (ben, b) };
            let at = if n % 2 == 0 { old } else { fresh };
            let draft = fact(person, place, n, KIND_CLAIM, at);
            let source = std::slice::from_ref(&notes[n / 10]);
            claims.push((draft.key.clone(), place, at));
            ops.extend(derived(&records, draft, source, at));
        }
        out.apply(Change {
            expects: vec![],
            ops,
        })
        .unwrap();
        let facts = store.snapshot();
        let mut ops = Vec::new();
        for (key, place, at) in claims {
            ops.extend(strength(&facts, &key, place, at));
            expected_use.push((strength_key(&key), at.when));
            expected_use.push((key, at.when));
        }
        out.apply(Change {
            expects: vec![],
            ops,
        })
        .unwrap();
        let seeded = store.snapshot();
        assert!(seeded.raw_rows().count() >= 50_000);
        seeded.scan(&TABLE_LAST_USE, b"")
    };
    vault.reopen();
    let mut expected = Health {
        believed: 4000,
        quiet: 2000,
        strength_rows: 4000,
        ..Health::default()
    };
    for who in [Some(agent.key), None] {
        let mut last: Health = vault.done_by(who, verbs::HEALTH, &(), a);
        assert_eq!(last, expected);
        let timed_health = |vault: &mut Vault, sample: &mut f64| {
            let start = Instant::now();
            let health: Health = vault.done_by(who, verbs::HEALTH, &(), a);
            *sample = start.elapsed().as_secs_f64() * 1000.0;
            health
        };

        // Invalidate the kept count outside the timer. Each new claim is
        // believed but neither quiet nor scored by upkeep yet.
        let mut uncached = [0.0; 5];
        for sample in &mut uncached {
            let origin = format!("sample-{}", expected.believed);
            claim(&mut vault, sam, "tea", Source::UserStated, &[], &origin, a);
            expected.believed += 1;
            last = timed_health(&mut vault, sample);
            assert_eq!(last, expected);
        }
        let mut replay = [0.0; 5];
        for sample in &mut replay {
            assert_eq!(timed_health(&mut vault, sample), last);
        }

        uncached.sort_by(f64::total_cmp);
        replay.sort_by(f64::total_cmp);
        println!("consolidate_health_50k_uncached_p50_ms={}", uncached[2]);
        println!("consolidate_health_50k_replay_p50_ms={}", replay[2]);
        assert!(uncached[2] < LIMIT_MS, "uncached: {uncached:?}");
        assert!(replay[2] < LIMIT_MS, "replay: {replay:?}");
    }
    for (key, written) in expected_use {
        assert_eq!(vault.last_use_of(&key), Some(written), "{key:?}");
    }
    vault.close();
    let store = vault.machine.closed_store();
    assert_eq!(store.snapshot().scan(&TABLE_LAST_USE, b""), uses);
}

#[test]
fn consolidate_health_matches_archived_sealed_and_cross_place_visibility_after_optimization() {
    let mut vault = vault();
    let a = vault.start_project("A", home().world);
    let b = vault.start_project("B", home().world);
    let ana = entity(&mut vault, "ana", a);
    let ben = entity(&mut vault, "ben", b);
    let other = entity(&mut vault, "other", elsewhere());
    let agent = steward_agent(&mut vault);
    let live = vault.keep_record("two drinks", a);
    let later_archived = vault.keep_record("archived after the count", a);
    let sealed = record(&mut vault, "private", "sealed note", level::SEALED);
    let sibling = vault.keep_record("project B", b);
    let away = vault.keep_record("another world", elsewhere());
    let at = stamp(&mut vault);
    vault.close();
    let mut claims = Vec::new();
    {
        let (store, mut out) = vault.machine.closed_store_with_writer();
        let records = store.snapshot();
        let mut ops = Vec::new();
        for (n, (person, place, source)) in [
            (ana, a, &live),
            (ana, a, &live),
            (ana, a, &later_archived),
            (ana, a, &sealed),
            (ana, a, &live), // the claim itself will be archived
            (ana, a, &live), // strength outside A
            (ben, b, &sibling),
            (other, elsewhere(), &away),
        ]
        .into_iter()
        .enumerate()
        {
            let draft = fact(person, place, n, KIND_CLAIM, at);
            claims.push(draft.key.clone());
            ops.extend(derived(&records, draft, std::slice::from_ref(source), at));
        }
        out.apply(Change {
            expects: vec![],
            ops,
        })
        .unwrap();
        let facts = store.snapshot();
        let mut ops = Vec::new();
        for (n, key) in claims.iter().enumerate() {
            let place = if n == 5 {
                b
            } else {
                facts.get(key).unwrap().place
            };
            ops.extend(strength(&facts, key, place, at));
        }
        for (n, kind) in [(8, kinds::CONFLICT_OPEN), (9, kinds::CONFLICT_RESOLVED)] {
            let marker = fact(ana, a, n, kind, at);
            ops.extend(derived(&facts, marker, &claims[..2], at));
        }
        out.apply(Change {
            expects: vec![],
            ops,
        })
        .unwrap();
    }
    vault.reopen();
    let mut expected = Health {
        believed: 6,
        strength_rows: 5,
        open_markers: 1,
        answered_markers: 1,
        ..Health::default()
    };
    assert_eq!(vault.owner::<_, Health>(verbs::HEALTH, &(), a), expected);
    for key in [&later_archived, &claims[4]] {
        let _: RowKey = core_verb(&mut vault, powers::ARCHIVE, key, a);
    }
    // The archived claim is gone. The live claim whose source was archived is
    // still believed but no longer supports a count of its strength.
    expected.believed = 5;
    expected.strength_rows = 3;
    assert_eq!(vault.owner::<_, Health>(verbs::HEALTH, &(), a), expected);
    let member: Health = vault.done_by(Some(agent.key), verbs::HEALTH, &(), a);
    assert_eq!(
        member,
        Health {
            believed: 4,
            strength_rows: 2,
            ..expected.clone()
        }
    );
    assert_eq!(vault.owner::<_, Health>(verbs::HEALTH, &(), a), expected);
    vault.machine.later(quiet_ms());
    expected.quiet = 5;
    assert_eq!(vault.owner::<_, Health>(verbs::HEALTH, &(), a), expected);
    for place in [b, elsewhere()] {
        let health: Health = vault.owner(verbs::HEALTH, &(), place);
        assert_eq!(
            health,
            Health {
                believed: 1,
                quiet: 1,
                strength_rows: 1,
                ..Health::default()
            }
        );
    }
}
