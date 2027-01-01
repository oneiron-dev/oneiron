//! Scope resolution, risky value authority, and the disclosure rule for an arriving Owner.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::setting::{
    ChangeSigner, CompareRule, KeyDecl, PlaceKind, SetBy, Value, ValueBound,
};
use core_rows::act::{ActParts, FoldRule, ParentRef, VaultRef};
use core_rows::store::{Batch, Draft};
use core_scope::acts::Rosters;
use core_scope::disclosure::{Clamp, Presence, Tier};
use core_scope::roles::RoomRoles;
use core_scope::room::RoomRoster;
use core_scope::{
    ActorKind, Axis, Moment, ParentChain, Place, ScopeValue, ScopeValueRules, Sight, Window, level,
};
use core_setting::SettingPlace::Vault;
use core_setting::{
    ACT_MOVE_MARK, ACT_SET, ActProofs, Actor, Caller, CircleAccess, CircleRecord, Combination,
    Direction, Doubt, GovernanceAt, GovernanceProof, GovernanceReviewPayload, Governors, InForce,
    KIND_MARK, KIND_VALUE, KeyTable, Kin, MarkMove, MayChange, OwnerGrant, ReadAt, ReadContext,
    SettingActPayload, SettingFold, SettingHanded, SettingPart, SettingPlace, SlotId, SlotStanding,
    SlotWrite, Source, classify_change, classify_pin_change, clear, clear_pin_as, first_commit,
    mark_in_force, mark_row_key, may_change, move_mark, no_wider_of, pin_as, pin_value_row_key,
    projection, set, store_place, value_in_force, value_row_key, words,
};
use core_store::Snapshot;
use proptest::prelude::*;
use proptest::test_runner::TestCaseResult;
use std::collections::{BTreeMap, BTreeSet};

mod support;
use support::Settings;

const NORMAL_CAP: Name = Name::new("test.normal_cap");
const RISKY_CAP: Name = Name::new("test.risky_cap");
const RISKY_MODE: Name = Name::new("test.risky_mode");
const CIRCLE_CAP: Name = Name::new("test.circle_cap");
const PREFER_LOCAL: Name = Name::new("test.prefer_local");
const RISKY_GUARD: Name = Name::new("test.risky_guard");
const UNORDERED_MODE: Name = Name::new("test.unordered_mode");
const DEFAULT_CAP: i64 = 1_200;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.scope_resolution"), &[label.as_bytes()])
}

fn mode_value(index: u8) -> Value {
    Value::Text(["relay", "none", "host"][usize::from(index)].into())
}

fn keys() -> KeyTable {
    use PlaceKind::{Circle, Person, Project, Vault};
    let cap = |name, strictest| {
        KeyDecl::new(
            name,
            Value::Int(DEFAULT_CAP),
            Value::Int(strictest),
            CompareRule::SmallerIsStricter,
        )
        .at(&[Vault, Project, Person])
    };
    let mode = |name| {
        KeyDecl::new(
            name,
            mode_value(0),
            mode_value(1),
            CompareRule::NotComparable,
        )
        .at(&[Vault, Project])
    };
    let flag = |name| {
        KeyDecl::new(
            name,
            Value::Bool(false),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .at(&[Vault, Project, PlaceKind::Machine])
    };
    let circles = cap(CIRCLE_CAP, 0)
        .at(&[Vault, Circle])
        .combination(Combination::StrictestWithinArea)
        .risky();
    const PACK: Name = Name::new("test");
    KeyTable::build([
        (PACK, cap(NORMAL_CAP, DEFAULT_CAP)),
        (PACK, cap(RISKY_CAP, 0).risky()),
        (PACK, mode(RISKY_MODE).risky()),
        (PACK, mode(UNORDERED_MODE)),
        (PACK, flag(PREFER_LOCAL)),
        (PACK, flag(RISKY_GUARD).risky()),
        (PACK, circles),
    ])
    .unwrap()
}

fn snapshot(
    keys: &KeyTable,
    rows: impl IntoIterator<Item = (Name, SettingPlace, Value)>,
) -> Snapshot {
    let mut settings = Settings::new(keys);
    for (key, place, value) in rows {
        settings.set(key, place, value);
    }
    settings.store.snapshot()
}

fn settled(value: Value, source: Source) -> InForce {
    InForce {
        value,
        source,
        standing: SlotStanding::Settled,
    }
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

fn live_power(who: Id) -> ActProofs {
    ActProofs {
        decider: Some(Actor::Person(who)),
        power_live: true,
        doubt: Doubt::None,
        kin: Kin::default(),
    }
}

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
    let handed = SettingHanded {
        keys: owner.keys,
        proofs: &live_power(owner.signer),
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
        proofs: &live_power(steward),
        signer_is_owner: false,
        ancestors: at.ancestors,
        ..handed
    };
    let moved = SettingFold.fold_act(&mut part, &change, &holder);
    prop_assert_eq!(moved.unwrap_err().word, words::MARK_NEEDS_OWNER);
    Ok(())
}

#[test]
fn a_pin_releases_only_wider_values_in_its_own_branch() {
    let keys = keys();
    let mut s = Settings::new(&keys);
    let (p, c) = (project("P"), project("C"));
    let parent = at(&[(0, "P")]);
    let child = at(&[(0, "C"), (1, "P")]);
    let default = settled(Value::Int(DEFAULT_CAP), Source::Default);
    let inherited = settled(Value::Int(5000), Source::Pin(p));

    s.set(NORMAL_CAP, p, Value::Int(5000));
    s.set(NORMAL_CAP, c, Value::Int(8000));
    for reader in [&parent, &child] {
        assert_eq!(s.read(NORMAL_CAP, reader), default);
    }
    s.pin(NORMAL_CAP, p, Value::Int(5000));
    for reader in [&parent, &child] {
        assert_eq!(s.read(NORMAL_CAP, reader), inherited);
    }
    for reader in [ReadAt::vault(), at(&[(0, "Q")])] {
        assert_eq!(s.read(NORMAL_CAP, &reader), default);
    }
    s.set(NORMAL_CAP, c, Value::Int(3000));
    assert_eq!(
        s.read(NORMAL_CAP, &child),
        settled(Value::Int(3000), Source::Row(c))
    );
    s.clear(NORMAL_CAP, c);
    assert_eq!(s.read(NORMAL_CAP, &child), inherited);
    s.pin(NORMAL_CAP, c, Value::Int(8000));
    assert_eq!(
        s.read(NORMAL_CAP, &child),
        settled(Value::Int(8000), Source::Pin(c))
    );
    s.unpin(NORMAL_CAP, c);
    assert_eq!(s.read(NORMAL_CAP, &child), inherited);
    s.unpin(NORMAL_CAP, p);
    assert_eq!(s.read(NORMAL_CAP, &child), default);
}

#[test]
fn unreadable_ancestor_or_pin_fails_closed_and_is_explained() {
    let keys = keys();
    let (p, c) = (project("P"), project("C"));
    let reader = at(&[(0, "C"), (1, "P")]);
    let scope = Rosters::default();
    let cx = ReadContext::new(None, Place::whole_world(id("w")), None, &scope);
    for (place, pin) in [
        (Vault, false),
        (p, false),
        (Vault, true),
        (p, true),
        (c, true),
    ] {
        let mut s = Settings::new(&keys);
        let row = if pin {
            s.pin(NORMAL_CAP, c, Value::Int(8000));
            assert_eq!(s.read(NORMAL_CAP, &reader).value, Value::Int(8000));
            pin_value_row_key(&NORMAL_CAP, &place)
        } else {
            s.set(NORMAL_CAP, c, Value::Int(8000));
            assert_eq!(s.read(NORMAL_CAP, &reader).value, Value::Int(DEFAULT_CAP));
            value_row_key(&NORMAL_CAP, &place)
        };
        s.apply(Batch::new().put(Draft::new(row, KIND_VALUE, store_place(&place), vec![0xff])));
        let effective = s.read(NORMAL_CAP, &reader);
        assert_eq!(effective.source, Source::Unreadable(Some(place)));
        assert_eq!(effective.standing, SlotStanding::Unreadable);
        assert_eq!(effective.value, Value::Int(DEFAULT_CAP));
        let why = cx
            .explain(&s.store.snapshot(), &keys, &NORMAL_CAP, &reader)
            .unwrap();
        assert!(why.sources.contains(&effective.source));
        assert_eq!(why.effective, effective);
    }
}

#[test]
fn true_is_stricter_with_both_marks_and_only_the_pin_can_release_it() {
    let keys = keys();
    let mut s = Settings::new(&keys);
    let p = project("P");
    let here = at(&[(0, "P")]);
    let locked = settled(Value::Bool(true), Source::Row(Vault));
    let released = settled(Value::Bool(false), Source::Pin(p));

    for key in [PREFER_LOCAL, RISKY_GUARD] {
        s.set(key.clone(), Vault, Value::Bool(true));
        s.set(key.clone(), p, Value::Bool(false));
        assert_eq!(s.read(key, &here), locked);
    }
    s.pin(PREFER_LOCAL, p, Value::Bool(false));
    assert_eq!(s.read(PREFER_LOCAL, &here), released);
    for reader in [ReadAt::vault(), at(&[(0, "Q")])] {
        assert_eq!(s.read(PREFER_LOCAL, &reader), locked);
    }
    s.set(PREFER_LOCAL, p, Value::Bool(true));
    assert_eq!(
        s.read(PREFER_LOCAL, &here),
        settled(Value::Bool(true), Source::Row(p))
    );
    s.clear(PREFER_LOCAL, p);
    assert_eq!(s.read(PREFER_LOCAL, &here), released);
    s.unpin(PREFER_LOCAL, p);
    assert_eq!(s.read(PREFER_LOCAL, &here), locked);
    s.set(PREFER_LOCAL, p, Value::Bool(false));
    s.mark(PREFER_LOCAL, SetBy::Risky);
    assert_eq!(s.read(PREFER_LOCAL, &here), locked);
}

#[test]
fn a_risky_or_unreadable_mark_keeps_the_numeric_ceiling() {
    let keys = keys();
    let mut s = Settings::new(&keys);
    let p = project("P");
    let here = at(&[(0, "P")]);
    s.set(RISKY_CAP, p, Value::Int(5000));
    assert_eq!(s.read(RISKY_CAP, &here).value, Value::Int(DEFAULT_CAP));
    s.set(RISKY_CAP, Vault, Value::Int(600));
    assert_eq!(s.read(RISKY_CAP, &here).value, Value::Int(600));
    s.set(RISKY_CAP, p, Value::Int(300));
    assert_eq!(s.read(RISKY_CAP, &here).value, Value::Int(300));

    s.set(NORMAL_CAP, p, Value::Int(5000));
    s.pin(NORMAL_CAP, p, Value::Int(5000));
    assert_eq!(s.read(NORMAL_CAP, &here).value, Value::Int(5000));
    s.unpin(NORMAL_CAP, p);
    for mark in [SetBy::Risky, SetBy::Normal] {
        s.mark(NORMAL_CAP, mark);
        assert_eq!(s.read(NORMAL_CAP, &here).value, Value::Int(DEFAULT_CAP));
    }
    let broken = Draft::new(
        mark_row_key(&NORMAL_CAP),
        KIND_MARK,
        store_place(&Vault),
        vec![0xff],
    );
    s.apply(Batch::new().put(broken));
    assert_eq!(
        mark_in_force(&s.store.snapshot(), &keys, &NORMAL_CAP).unwrap(),
        SetBy::Risky
    );
    assert_eq!(s.read(NORMAL_CAP, &here).value, Value::Int(DEFAULT_CAP));
}

#[test]
fn an_ordinary_holder_can_tighten_a_pin_but_a_looser_value_does_not_release_the_limit() {
    let keys = keys();
    let mut s = Settings::new(&keys);
    let p = project("P");
    let reader = at(&[(0, "P")]);
    let holder = Actor::Person(id("member"));
    let member = Caller {
        is_owner: false,
        owner_grants: &[],
    };
    let mark = mark_in_force(&s.store.snapshot(), &keys, &NORMAL_CAP).unwrap();
    assert_eq!(
        may_change(&NORMAL_CAP, mark, &member),
        Ok(MayChange::Ordinary)
    );
    let direction = |s: &Settings, n| {
        classify_change(
            &s.store.snapshot(),
            &keys,
            &holder,
            &Kin::default(),
            &NORMAL_CAP,
            p,
            Some(&Value::Int(n)),
        )
        .unwrap()
        .direction
    };
    s.set(NORMAL_CAP, p, Value::Int(5000));
    assert_eq!(s.read(NORMAL_CAP, &reader).value, Value::Int(DEFAULT_CAP));
    assert_eq!(direction(&s, 9000), Direction::Loosens);
    let pin = classify_pin_change(&keys, &holder, &Kin::default(), &NORMAL_CAP, p).unwrap();
    assert_eq!(pin.direction, Direction::Loosens);

    let proofs = live_power(id("member"));
    let mut signed = Settings::new(&keys);
    let mut part = SettingPart::new();
    let mut ancestors = BTreeSet::new();
    let mut parents = Vec::new();
    let mut step = |s: &Settings, name: &str, write, expected: &InForce| {
        let seq = ancestors.len() as u64 + 1;
        let payload = SettingActPayload { writes: vec![write] };
        let act = ActParts {
            id: id(name),
            vault: None,
            kind: ACT_SET,
            signer: id("member-key"),
            seq,
            parents: std::mem::take(&mut parents),
            at: Moment(seq),
            payload: payload.encode(),
        };
        let handed = SettingHanded {
            keys: &keys,
            proofs: &proofs,
            signer_is_owner: false,
            owner_grants: &[],
            ancestors: &ancestors,
            rows: &BTreeMap::new(),
            rootings_batch: false,
        };
        SettingFold.fold_act(&mut part, &act, &handed).unwrap();
        ancestors.insert(act.id);
        parents.push(ParentRef(act.id));
        signed.apply(projection(&signed.store.snapshot(), &part, &keys));
        assert_eq!(&s.read(NORMAL_CAP, &reader), expected);
        assert_eq!(&signed.read(NORMAL_CAP, &reader), expected);
        act.id
    };
    let default = settled(Value::Int(DEFAULT_CAP), Source::Default);
    let pinned = settled(Value::Int(9000), Source::Pin(p));
    let narrowed = settled(Value::Int(400), Source::Row(p));
    let set = |n, seen| SlotWrite::set(NORMAL_CAP, p, &Value::Int(n), seen);
    s.set(NORMAL_CAP, p, Value::Int(9000));
    let loose = step(&s, "loosen", set(9000, vec![]), &default);
    s.pin(NORMAL_CAP, p, Value::Int(9000));
    let pin = SlotWrite::pin_set(NORMAL_CAP, p, &Value::Int(9000), vec![]);
    let override_id = step(&s, "pin", pin, &pinned);

    assert_eq!(direction(&s, 400), Direction::Tightens);
    s.set(NORMAL_CAP, p, Value::Int(400));
    let tight = step(&s, "tighten", set(400, vec![loose]), &narrowed);
    s.clear(NORMAL_CAP, p);
    step(&s, "clear", SlotWrite::clear(NORMAL_CAP, p, vec![tight]), &pinned);
    s.unpin(NORMAL_CAP, p);
    let unpin = SlotWrite::pin_clear(NORMAL_CAP, p, vec![override_id]);
    step(&s, "unpin", unpin, &default);
}

#[test]
fn equally_distant_parents_meet_ordered_values_and_conflict_on_unordered_values() {
    let keys = keys();
    let (left, right, c) = (project("L"), project("R"), project("C"));
    for (a, b) in [("L", "R"), ("R", "L")] {
        let mut s = Settings::new(&keys);
        let reader = at(&[(0, "C"), (1, a), (1, b)]);
        s.set(NORMAL_CAP, left, Value::Int(5000));
        s.set(NORMAL_CAP, right, Value::Int(3000));
        assert_eq!(
            s.read(NORMAL_CAP, &reader),
            settled(Value::Int(DEFAULT_CAP), Source::Default)
        );
        s.pin(NORMAL_CAP, left, Value::Int(5000));
        s.pin(NORMAL_CAP, right, Value::Int(3000));
        assert_eq!(
            s.read(NORMAL_CAP, &reader),
            settled(Value::Int(3000), Source::Pin(right))
        );
        s.set(NORMAL_CAP, c, Value::Int(2000));
        assert_eq!(
            s.read(NORMAL_CAP, &reader),
            settled(Value::Int(2000), Source::Row(c))
        );
        s.clear(NORMAL_CAP, c);
        s.pin(NORMAL_CAP, c, Value::Int(4000));
        assert_eq!(
            s.read(NORMAL_CAP, &reader),
            settled(Value::Int(4000), Source::Pin(c))
        );
        s.set(PREFER_LOCAL, left, Value::Bool(true));
        s.set(PREFER_LOCAL, right, Value::Bool(false));
        assert_eq!(
            s.read(PREFER_LOCAL, &reader),
            settled(Value::Bool(true), Source::Row(left))
        );
        s.set(UNORDERED_MODE, left, mode_value(0));
        s.set(UNORDERED_MODE, right, mode_value(2));
        let conflict = s.read(UNORDERED_MODE, &reader);
        assert_eq!(conflict.value, mode_value(1));
        assert_eq!(conflict.source, Source::Conflict);
        assert_eq!(conflict.standing, SlotStanding::Conflict);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(192))]

    #[test]
    fn only_the_nearest_pin_releases_wider_ordered_values(
        vault in proptest::option::of(1i64..10_000),
        parent in proptest::option::of(1i64..10_000),
        child in proptest::option::of(1i64..10_000),
        person in proptest::option::of(1i64..10_000),
        pin_p in proptest::option::of(1i64..10_000),
        pin_c in proptest::option::of(1i64..10_000),
    ) {
        let keys = keys();
        let mut s = Settings::new(&keys);
        let (p, c) = (project("P"), project("C"));
        let reader = ReadAt { person: Some(id("ana")), ..at(&[(0, "C"), (1, "P")]) };
        for (place, value) in [(Vault, vault), (p, parent), (c, child), (SettingPlace::Person(id("ana")), person)] {
            if let Some(n) = value {
                s.set(NORMAL_CAP, place, Value::Int(n));
                s.set(RISKY_CAP, place, Value::Int(n));
            }
        }
        let limits = [Some(vault.unwrap_or(DEFAULT_CAP)), parent, child, person];
        let unpinned = limits.into_iter().flatten().min().unwrap();
        let normal = s.read(NORMAL_CAP, &reader);
        prop_assert_eq!(&normal.value, &Value::Int(unpinned));
        prop_assert_eq!(s.read(RISKY_CAP, &reader).value, Value::Int(unpinned));
        let decl = keys.require(&NORMAL_CAP).unwrap();
        for bound in limits.into_iter().flatten() {
            prop_assert!(no_wider_of(decl, &normal.value, &Value::Int(bound)));
        }

        for (place, pin) in [(p, pin_p), (c, pin_c)] {
            if let Some(n) = pin {
                s.pin(NORMAL_CAP, place, Value::Int(n));
            }
        }
        let active = match (pin_c, pin_p) {
            (Some(n), _) => [Some(n), None, child, person],
            (_, Some(n)) => [Some(n), parent, child, person],
            _ => limits,
        };
        let expected = active.into_iter().flatten().min().unwrap();
        let pinned = s.read(NORMAL_CAP, &reader);
        prop_assert_eq!(pinned.value, Value::Int(expected));
        if let Some(pin) = pin_c.or(pin_p) {
            if expected == pin {
                prop_assert_eq!(pinned.source, Source::Pin(if pin_c.is_some() { c } else { p }));
            } else {
                prop_assert!(matches!(pinned.source, Source::Row(_)));
            }
        }
        prop_assert_eq!(s.read(RISKY_CAP, &reader).value, Value::Int(unpinned));
        for (place, pin) in [(c, pin_c), (p, pin_p)] {
            if pin.is_some() {
                s.unpin(NORMAL_CAP, place);
            }
        }
        prop_assert_eq!(s.read(NORMAL_CAP, &reader), normal.clone());
        s.mark(NORMAL_CAP, SetBy::Risky);
        prop_assert_eq!(s.read(NORMAL_CAP, &reader), normal);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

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
