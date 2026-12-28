//! Scope resolution, risky value authority, and the disclosure rule for an arriving Owner.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, Value, ValueBound};
use core_rows::act::{ActParts, FoldRule, ParentRef, VaultRef};
use core_rows::store::{Change, Stamp};
use core_scope::acts::Rosters;
use core_scope::disclosure::{Clamp, Presence, Tier};
use core_scope::roles::RoomRoles;
use core_scope::room::RoomRoster;
use core_scope::{
    ActorKind, Axis, Moment, ParentChain, Place, ScopeValue, ScopeValueRules, Sight, Window, level,
};
use core_setting::{
    ACT_MOVE_MARK, ACT_SET, ActProofs, Actor, Caller, CircleAccess, CircleRecord, Combination,
    Doubt, GovernanceAt, GovernanceProof, GovernanceReviewPayload, Governors, KeyTable, Kin,
    MarkMove, MayChange, OwnerGrant, ReadAt, ReadContext, SettingActPayload, SettingFold,
    SettingHanded, SettingPart, SettingPlace, SlotId, SlotStanding, SlotWrite, Source,
    first_commit, may_change, move_mark, no_wider_of, set, value_in_force, words,
};
use core_store::{Snapshot, Store};
use proptest::prelude::*;
use proptest::test_runner::TestCaseResult;
use std::collections::{BTreeMap, BTreeSet};

const NORMAL_CAP: Name = Name::new("test.normal_cap");
const RISKY_CAP: Name = Name::new("test.risky_cap");
const RISKY_MODE: Name = Name::new("test.risky_mode");
const CIRCLE_CAP: Name = Name::new("test.circle_cap");
const DEFAULT_CAP: i64 = 1_200;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.scope_resolution"), &[label.as_bytes()])
}

fn mode_value(index: u8) -> Value {
    Value::Text(["relay", "none", "host"][usize::from(index)].into())
}

fn keys() -> KeyTable {
    use PlaceKind::{Circle, Person, Project, Vault};
    let cap = |name| {
        KeyDecl::new(
            name,
            Value::Int(DEFAULT_CAP),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[Vault, Project, Person])
    };
    let mode = KeyDecl::new(
        RISKY_MODE,
        mode_value(0),
        mode_value(1),
        CompareRule::NotComparable,
    )
    .at(&[Vault, Project])
    .risky();
    let circles = cap(CIRCLE_CAP)
        .at(&[Vault, Circle])
        .combination(Combination::StrictestWithinArea)
        .risky();
    const PACK: Name = Name::new("test");
    KeyTable::build([
        (PACK, cap(NORMAL_CAP)),
        (PACK, cap(RISKY_CAP).risky()),
        (PACK, mode),
        (PACK, circles),
    ])
    .unwrap()
}

fn snapshot(
    keys: &KeyTable,
    rows: impl IntoIterator<Item = (Name, SettingPlace, Value)>,
) -> Snapshot {
    let (store, mut writer) = Store::open_in_memory();
    let stamp = Stamp {
        who: id("owner"),
        when: Moment(1),
        basis: id("set"),
        machine: id("machine"),
    };
    let mut apply = |batch| {
        writer.apply(Change::from_batch(batch, &stamp)).unwrap();
    };
    apply(first_commit(keys));
    for (key, place, value) in rows {
        apply(set(&store.snapshot(), keys, &key, place, value).unwrap());
    }
    store.snapshot()
}

fn project(label: &str) -> SettingPlace {
    SettingPlace::Project(id(label))
}

fn area(label: &str) -> Place {
    Place {
        project: Axis::One(id(label)),
        ..Place::whole_world(id("w"))
    }
}

fn at(links: &[(u32, &str)]) -> ReadAt {
    ReadAt {
        chain: ParentChain {
            ancestors: links.iter().map(|&(d, label)| (d, area(label))).collect(),
        },
        ..ReadAt::vault()
    }
}

// One member in all three rooms: only the area can separate the two sets of caps.
fn circles() -> (Rosters, [SettingPlace; 3]) {
    let mut scope = Rosters::default();
    let maker = core_scope::Actor {
        who: id("ana"),
        kind: ActorKind::Human,
    };
    let slots = [("P", 1), ("P", 2), ("Q", 3)].map(|(label, when)| {
        let room = RoomRoster::make_at(area(label), RoomRoles::shipped(), &maker, Moment(when))
            .unwrap()
            .roster;
        let slot = CircleRecord::of(id("vault"), &room, None).place();
        scope.rooms.insert(room.room(), room);
        slot
    });
    (scope, slots)
}

// Install the reviewed delegation, then try each candidate at the very same revision.
fn check_steward(
    owner: &GovernanceAt<'_>,
    steward: Id,
    review: GovernanceReviewPayload,
    candidates: &[Value; 3],
    allowed: [bool; 3],
) -> TestCaseResult {
    let mut part = SettingPart::new();
    let SlotId { key, place } = review.scope.clone();
    let version = id("delegate");
    let initial = &owner.keys.require(&key).unwrap().default;
    let payload = SettingActPayload {
        writes: vec![SlotWrite::set(key.clone(), place, initial, vec![])],
    };
    let delegate = ActParts {
        id: version,
        vault: Some(VaultRef(id("vault"))),
        kind: ACT_SET,
        signer: owner.signer,
        seq: 1,
        parents: vec![],
        at: Moment(owner.now),
        payload: payload.encode_governed(
            owner.area,
            &GovernanceProof::Delegate {
                previous: None,
                review,
            },
        ),
    };
    let proofs = |who| ActProofs {
        decider: Some(Actor::Person(who)),
        power_live: true,
        doubt: Doubt::None,
        kin: Kin::default(),
    };
    let handed = SettingHanded {
        keys: owner.keys,
        proofs: &proofs(owner.signer),
        signer_is_owner: true,
        owner_grants: &[],
        ancestors: owner.ancestors,
        rows: &BTreeMap::new(),
        rootings_batch: false,
    };
    SettingFold
        .fold_governed(&mut part, &delegate, &handed, owner, 1, None)
        .unwrap();

    let at = GovernanceAt {
        signer: steward,
        owner: false,
        ancestors: &BTreeSet::from([version]),
        now: owner.now + 1,
        ..*owner
    };
    let decision = GovernanceProof::Decide {
        version,
        votes: vec![],
    };
    for (candidate, admit) in candidates.iter().zip(allowed) {
        let write = SlotWrite::set(key.clone(), place, candidate, vec![version]);
        let result = part.check_governance(&at, &write, &decision);
        let expected = if admit {
            Ok(())
        } else {
            Err(words::BOUND_REFUSED)
        };
        prop_assert_eq!(
            result.map_err(|r| r.word),
            expected,
            "{}: {:?}",
            key,
            candidate
        );
    }

    // The same steward, looking at the same delegation, cannot demote the key.
    let change = ActParts {
        id: id("move"),
        kind: ACT_MOVE_MARK,
        signer: steward,
        parents: vec![ParentRef(version)],
        at: Moment(at.now),
        payload: MarkMove {
            key,
            to: SetBy::Normal,
        }
        .encode(),
        ..delegate
    };
    let holder = SettingHanded {
        proofs: &proofs(steward),
        signer_is_owner: false,
        ancestors: at.ancestors,
        ..handed
    };
    let moved = SettingFold.fold_act(&mut part, &change, &holder);
    prop_assert_eq!(moved.unwrap_err().word, words::MARK_NEEDS_OWNER);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn ordinary_nearest_against_risky_meet_on_identical_rows(
        vault in proptest::option::of(1i64..10_000),
        parent in proptest::option::of(1i64..10_000),
        child in proptest::option::of(1i64..10_000),
        person in proptest::option::of(1i64..10_000),
        pin_c in proptest::option::of(1i64..10_000),
    ) {
        let keys = keys();
        let (store, mut writer) = Store::open_in_memory();
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(1),
            basis: id("set"),
            machine: id("machine"),
        };
        let apply = |writer: &mut core_store::WriteHandle, batch| {
            writer.apply(Change::from_batch(batch, &stamp)).unwrap();
        };
        apply(&mut writer, first_commit(&keys));
        for (place, value) in [
            (SettingPlace::Vault, vault),
            (project("P"), parent),
            (project("C"), child),
            (SettingPlace::Person(id("ana")), person),
        ] {
            if let Some(v) = value {
                let n = set(&store.snapshot(), &keys, &NORMAL_CAP, place, Value::Int(v)).unwrap();
                let r = set(&store.snapshot(), &keys, &RISKY_CAP, place, Value::Int(v)).unwrap();
                apply(&mut writer, n);
                apply(&mut writer, r);
            }
        }
        let view = store.snapshot();
        let reader = ReadAt {
            person: Some(id("ana")),
            ..at(&[(0, "C"), (1, "P")])
        };
        let start = vault.unwrap_or(DEFAULT_CAP);
        let bounds = [Some(start), parent, child, person].into_iter().flatten();
        let expected_meet = bounds.clone().min().unwrap();

        // 1. Without Pins: BOTH Normal and Risky ordered keys enforce the exact same strict meet.
        let normal = value_in_force(&view, &keys, &NORMAL_CAP, &reader).unwrap();
        let risky_read = value_in_force(&view, &keys, &RISKY_CAP, &reader).unwrap();
        prop_assert_eq!(&normal.value, &Value::Int(expected_meet));
        prop_assert_eq!(&risky_read.value, &Value::Int(expected_meet));
        let decl = keys.require(&NORMAL_CAP).unwrap();
        for v in bounds.map(Value::Int) {
            prop_assert!(no_wider_of(decl, &normal.value, &v));
        }

        // 2. With explicit Pin at child C: releases Vault and parent P, meets with C and Person;
        // clearing the Pin restores the strict ceiling.
        if let Some(pv) = pin_c {
            apply(
                &mut writer,
                core_setting::pin_as(
                    &store.snapshot(),
                    &keys,
                    &NORMAL_CAP,
                    project("C"),
                    Value::Int(pv),
                    core_decls::setting::ChangeSigner::Owner,
                    None,
                )
                .unwrap(),
            );
            let pinned = value_in_force(&store.snapshot(), &keys, &NORMAL_CAP, &reader).unwrap();
            let expected_pinned = [Some(pv), child, person].into_iter().flatten().min().unwrap();
            prop_assert_eq!(pinned.value, Value::Int(expected_pinned));
            if expected_pinned == pv {
                prop_assert_eq!(pinned.source, Source::Pin(project("C")));
            } else {
                prop_assert!(matches!(pinned.source, Source::Row(_)));
            }
            apply(
                &mut writer,
                core_setting::clear_pin_as(
                    &store.snapshot(),
                    &keys,
                    &NORMAL_CAP,
                    project("C"),
                    core_decls::setting::ChangeSigner::Owner,
                    None,
                )
                .unwrap(),
            );
            let restored = value_in_force(&store.snapshot(), &keys, &NORMAL_CAP, &reader).unwrap();
            prop_assert_eq!(restored.value, Value::Int(expected_meet));
        }
    }

    #[test]
    fn risky_mode_nearest_rank_and_area_isolation(
        vault in proptest::option::of(0u8..3),
        local in proptest::option::of(0u8..3),
        x in 1i64..DEFAULT_CAP,
        y in 1i64..DEFAULT_CAP,
        z in 1i64..DEFAULT_CAP,
    ) {
        let keys = keys();
        let modes = [(SettingPlace::Vault, vault), (project("P"), local)];
        let view = snapshot(&keys, modes.into_iter().filter_map(|(place, value)| {
            Some((RISKY_MODE, place, mode_value(value?)))
        }));
        let p = value_in_force(&view, &keys, &RISKY_MODE, &at(&[(0, "P")])).unwrap();
        let q = value_in_force(&view, &keys, &RISKY_MODE, &at(&[(0, "Q")])).unwrap();
        let inherited = vault.unwrap_or(0);
        let source = match vault {
            Some(_) => Source::Row(SettingPlace::Vault),
            None => Source::Default,
        };
        prop_assert_eq!(q.value, mode_value(inherited));
        prop_assert_eq!(q.source, source);
        prop_assert_eq!(p.value, mode_value(local.unwrap_or(inherited)));
        let nearest = if local.is_some() { Source::Row(project("P")) } else { source };
        prop_assert_eq!(p.source, nearest);

        let (scope, [a, b, other]) = circles();
        for order in [[(a, x), (b, y)], [(b, y), (a, x)]] {
            let rows = order.into_iter().chain([(other, z)]);
            let view = snapshot(&keys, rows.map(|(place, v)| (CIRCLE_CAP, place, Value::Int(v))));
            let cap = |label| {
                let mut cx = ReadContext::new(
                    Some(id("vault")), area(label), Some(id("ana")), &scope,
                );
                cx.access = CircleAccess { visibility: true, inspect: true };
                let reader = ReadAt {
                    person: Some(id("ana")),
                    ..at(&[(0, label)])
                };
                cx.value_in_force(&view, &keys, &CIRCLE_CAP, &reader).unwrap()
            };
            let here = cap("P");
            let there = cap("Q");
            prop_assert_eq!(here.value, Value::Int(x.min(y)));
            prop_assert!(matches!(here.source, Source::Row(SettingPlace::Circle(_))));
            prop_assert_eq!(there.value, Value::Int(z));
            prop_assert_eq!(there.source, Source::Row(other));
        }
    }

    #[test]
    fn risky_mode_equal_distance_parents_conflict_fails_closed(a in 0u8..3, b in 0u8..3) {
        let keys = keys();
        let view = snapshot(&keys, [
            (RISKY_MODE, project("P1"), mode_value(a)),
            (RISKY_MODE, project("P2"), mode_value(b)),
        ]);
        let child = at(&[(0, "C"), (1, "P1"), (1, "P2")]);
        let read = value_in_force(&view, &keys, &RISKY_MODE, &child).unwrap();
        if a != b {
            prop_assert_eq!(read.value, Value::Text("none".into()));
            prop_assert_eq!(read.source, Source::Conflict);
            prop_assert_eq!(read.standing, SlotStanding::Conflict);
        } else {
            prop_assert_eq!(read.value, mode_value(a));
            prop_assert_ne!(read.source, Source::Conflict);
            prop_assert_eq!(read.standing, SlotStanding::Settled);
        }
    }

    #[test]
    fn may_change_risky_grant_legacy_direct_and_scoped_value_bounds(
        n in 0u8..64,
        limit in 2i64..10_000,
    ) {
        let keys = keys();
        let grant = id(&format!("mode-grant-{n}"));
        let cap_grant = id(&format!("cap-grant-{n}"));
        let mode_holder = Caller {
            is_owner: false,
            owner_grants: &[OwnerGrant { grant, keys: vec![RISKY_MODE] }],
        };
        let cap_holder = Caller {
            is_owner: false,
            owner_grants: &[OwnerGrant { grant: cap_grant, keys: vec![RISKY_CAP] }],
        };
        let owner = Caller { is_owner: true, owner_grants: &[] };
        prop_assert_eq!(
            may_change(&RISKY_MODE, SetBy::Risky, &mode_holder),
            Ok(MayChange::UnderOwnerGrant(grant))
        );
        prop_assert!(may_change(&RISKY_MODE, SetBy::Risky, &cap_holder).is_err());
        prop_assert_eq!(
            may_change(&RISKY_CAP, SetBy::Risky, &cap_holder),
            Ok(MayChange::UnderOwnerGrant(cap_grant))
        );
        prop_assert_eq!(may_change(&RISKY_MODE, SetBy::Risky, &owner), Ok(MayChange::Owner));
        prop_assert_eq!(
            may_change(&NORMAL_CAP, SetBy::Normal, &cap_holder),
            Ok(MayChange::Ordinary)
        );
        let view = snapshot(&keys, []);
        for (key, holder) in [(RISKY_MODE, mode_holder), (RISKY_CAP, cap_holder)] {
            let moved = move_mark(&view, &keys, &key, SetBy::Normal, &holder);
            prop_assert_eq!(moved.unwrap_err().word, words::MARK_NEEDS_OWNER);
        }

        let steward = id(&format!("steward-{n}"));
        let owner_at = GovernanceAt {
            keys: &keys,
            ancestors: &BTreeSet::new(),
            now: 1,
            area: area("P"),
            signer: id("owner"),
            owner: true,
            owners: &BTreeSet::from([id("owner")]),
            live: &|who, _| who == steward || who == id("owner"),
        };
        let review = |key, bound| {
            SettingPart::new().review_delegation(
                &owner_at,
                SlotId { key, place: project("P") },
                Governors::Steward(steward),
                bound,
                true,
            )
        };
        for bound in [
            None,
            Some(ValueBound::Meet),
            Some(ValueBound::NoWiderThan(mode_value(n % 3))),
        ] {
            let refusal = review(RISKY_MODE, bound).unwrap_err();
            prop_assert_eq!(refusal.word, words::BOUND_REFUSED);
        }

        let caps = [limit - 1, limit, limit + 1].map(Value::Int);
        let modes = [0, 1, 2].map(mode_value);
        let ceiling = ValueBound::NoWiderThan(Value::Int(limit));
        let cap_list = ValueBound::OneOf(vec![Value::Int(limit - 1), Value::Int(limit + 1)]);
        let mode_list = ValueBound::OneOf(vec![mode_value(2), mode_value(0)]); // host, relay
        for (key, bound, values, allowed) in [
            (RISKY_CAP, ceiling, &caps, [true, true, false]),
            (RISKY_CAP, cap_list, &caps, [true, false, true]),
            (RISKY_CAP, ValueBound::Any, &caps, [true; 3]),
            (RISKY_MODE, mode_list, &modes, [true, false, true]),
            (RISKY_MODE, ValueBound::Any, &modes, [true; 3]),
        ] {
            let policy = review(key, Some(bound)).unwrap();
            check_steward(&owner_at, steward, policy, values, allowed)?;
        }
    }

    #[test]
    fn owner_arrival_changes_tier_b_but_not_the_every_reader_meet(
        guests in 1usize..6,
        written in 1u64..100,
    ) {
        let place = Place::whole_world(id("w"));
        let now = Moment(100);
        let reader = |label| ScopeValue {
            reader: id(label),
            at: now,
            sights: vec![Sight { place, window: Window::ALWAYS, floor: level::PRIVATE }],
        };
        let caller = reader("caller");
        let owner = reader("owner");
        let others: Vec<_> = (0..guests)
            .map(|i| ScopeValue::nothing(id(&format!("guest-{i}")), now))
            .collect();
        let before = Clamp::of(&caller, None, &others);
        let after = Clamp::of(&caller, Some(&owner), &others);
        let reads = |clamp: &Clamp, tier| {
            clamp.scope(tier).admits(&place, Moment(written), level::PRIVATE)
        };
        prop_assert_eq!(before.presence, Presence::NoOwner);
        prop_assert_eq!(after.presence, Presence::OwnerWithOthers);
        prop_assert!(!reads(&before, Tier::A));
        prop_assert!(!reads(&after, Tier::A));
        prop_assert!(!reads(&before, Tier::B));
        prop_assert!(reads(&after, Tier::B));
    }
}
