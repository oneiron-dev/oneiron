//! Proof that ordinary (`SetBy::Normal`) ordered keys resolve by nearest rank (not strictest wins),
//! while risky (`SetBy::Risky` or moved via `MarkRow`) ordered keys keep strictest wins,
//! authorized holders move ordinary keys in either direction, and equal-distance parent conflicts
//! still fail closed to the key's strictest value.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, Value};
use core_rows::act::{ActParts, FoldRule, ParentRef};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, Change, Draft, Stamp};
use core_scope::ParentChain;
use core_setting::{
    ACT_SET, ActProofs, Actor, Caller, Direction, Doubt, InForce, KIND_MARK, KeyTable, Kin,
    MayChange, ReadAt, SettingActPayload, SettingFold, SettingHanded, SettingPart, SettingPlace,
    SlotStanding, SlotWrite, Source, classify_change, first_commit, mark_in_force, mark_row_key,
    may_change, move_mark, no_wider_of, projection, set, store_place, value_in_force,
};
use core_store::{Store, WriteHandle};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

const P: Purpose = Purpose::new("test.ordinary_nearest_wins");
const OWNER_PACK: Name = Name::new("test");
/// Mirrors `board.budget.total`: `Int(1_200)`, strictest `Int(1_200)`, `SmallerIsStricter`,
/// ordinary (`SetBy::Normal`), places `[Vault, Project, Person]`.
const BUDGET_TOTAL: Name = Name::new("test.board.budget.total");
/// Mirrors `model.prefer_local`: `Bool(false)`, strictest `Bool(true)`, `TrueIsStricter`,
/// ordinary (`SetBy::Normal`), places `[Vault, Project, Machine]`.
const PREFER_LOCAL: Name = Name::new("test.model.prefer_local");
/// Risky numeric counterpart (`SetBy::Risky`, `SmallerIsStricter`).
const RISKY_BUDGET: Name = Name::new("test.risky.budget");
/// Risky boolean counterpart (`SetBy::Risky`, `TrueIsStricter`).
const RISKY_GUARD: Name = Name::new("test.risky.guard");

fn id(label: &str) -> Id {
    Id::of(P, &[label.as_bytes()])
}

fn project(label: &str) -> SettingPlace {
    SettingPlace::Project(id(label))
}

fn stamp(basis: &str) -> Stamp {
    Stamp {
        who: id("owner"),
        when: Moment(1),
        basis: id(basis),
        machine: id("machine-1"),
    }
}

fn apply(w: &mut WriteHandle, batch: Batch, basis: &str) {
    w.apply(Change::from_batch(batch, &stamp(basis)))
        .expect("batch applies");
}

fn keys() -> KeyTable {
    use PlaceKind::{Machine, Person, Project, Vault};
    KeyTable::build(vec![
        (
            OWNER_PACK,
            KeyDecl::new(
                BUDGET_TOTAL,
                Value::Int(1_200),
                Value::Int(1_200),
                CompareRule::SmallerIsStricter,
            )
            .at(&[Vault, Project, Person]),
        ),
        (
            OWNER_PACK,
            KeyDecl::new(
                PREFER_LOCAL,
                Value::Bool(false),
                Value::Bool(true),
                CompareRule::TrueIsStricter,
            )
            .at(&[Vault, Project, Machine]),
        ),
        (
            OWNER_PACK,
            KeyDecl::new(
                RISKY_BUDGET,
                Value::Int(1_200),
                Value::Int(0),
                CompareRule::SmallerIsStricter,
            )
            .at(&[Vault, Project])
            .risky(),
        ),
        (
            OWNER_PACK,
            KeyDecl::new(
                RISKY_GUARD,
                Value::Bool(false),
                Value::Bool(true),
                CompareRule::TrueIsStricter,
            )
            .at(&[Vault, Project])
            .risky(),
        ),
    ])
    .expect("test key table builds")
}

fn opened() -> (Store, WriteHandle, KeyTable) {
    let (store, mut w) = Store::open_in_memory();
    let table = keys();
    apply(&mut w, first_commit(&table), "first commit");
    (store, w, table)
}

fn chain(links: &[(u32, &str)]) -> ParentChain {
    let whole = Place::whole_world(id("world"));
    ParentChain {
        ancestors: links
            .iter()
            .map(|(d, label)| {
                (
                    *d,
                    Place {
                        project: Axis::One(id(label)),
                        ..whole
                    },
                )
            })
            .collect(),
    }
}

fn at_projects(links: &[(u32, &str)]) -> ReadAt {
    ReadAt {
        chain: chain(links),
        ..ReadAt::vault()
    }
}

fn set_value(
    store: &Store,
    w: &mut WriteHandle,
    table: &KeyTable,
    key: &Name,
    place: SettingPlace,
    value: Value,
) {
    let batch = set(&store.snapshot(), table, key, place, value).expect("setting writes");
    apply(w, batch, "set");
}

fn read(store: &Store, table: &KeyTable, key: &Name, at: &ReadAt) -> InForce {
    value_in_force(&store.snapshot(), table, key, at).expect("declared key reads")
}

fn owner() -> Caller<'static> {
    Caller {
        is_owner: true,
        owner_grants: &[],
    }
}

/// Case 1: Project P loosens an ordinary numeric knob (`SmallerIsStricter`, default `1_200`)
/// to `5_000` with nothing set at the vault; P reads `5_000`, while vault and Project Q read `1_200`.
#[test]
fn project_loosens_ordinary_numeric_knob_past_shipped_default() {
    let (store, mut w, table) = opened();
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P"),
        Value::Int(5_000),
    );

    let at_p = read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")]));
    assert_eq!(at_p.value, Value::Int(5_000));
    assert_eq!(at_p.source, Source::Row(project("P")));
    assert_eq!(at_p.standing, SlotStanding::Settled);

    let at_vault = read(&store, &table, &BUDGET_TOTAL, &ReadAt::vault());
    assert_eq!(at_vault.value, Value::Int(1_200));
    assert_eq!(at_vault.source, Source::Default);

    let at_q = read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "Q")]));
    assert_eq!(at_q.value, Value::Int(1_200));
    assert_eq!(at_q.source, Source::Default);

    // Child project C inherits P's 5_000 until C sets its own value (looser or tighter).
    let at_c_inherited = read(
        &store,
        &table,
        &BUDGET_TOTAL,
        &at_projects(&[(0, "C"), (1, "P")]),
    );
    assert_eq!(at_c_inherited.value, Value::Int(5_000));
    assert_eq!(at_c_inherited.source, Source::Row(project("P")));

    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("C"),
        Value::Int(8_000),
    );
    let at_c_looser = read(
        &store,
        &table,
        &BUDGET_TOTAL,
        &at_projects(&[(0, "C"), (1, "P")]),
    );
    assert_eq!(at_c_looser.value, Value::Int(8_000));
    assert_eq!(at_c_looser.source, Source::Row(project("C")));
}

#[test]
fn ordinary_project_cannot_hide_an_unreadable_ordered_ancestor() {
    use core_scope::acts::Rosters;
    use core_setting::{KIND_VALUE, ReadContext, value_row_key};

    for wider in [SettingPlace::Vault, project("P")] {
        let (store, mut w, table) = opened();
        let at = at_projects(&[(0, "C"), (1, "P")]);
        let key = &BUDGET_TOTAL;
        set_value(&store, &mut w, &table, key, project("C"), Value::Int(8_000));
        assert_eq!(read(&store, &table, key, &at).value, Value::Int(8_000));

        let broken = Draft {
            key: value_row_key(key, &wider),
            kind: KIND_VALUE,
            place: store_place(&wider),
            body: vec![0xff],
            readers: None,
        };
        apply(&mut w, Batch::new().put(broken), "unreadable ancestor");
        let effective = read(&store, &table, key, &at);
        assert_eq!(effective.source, Source::Unreadable(Some(wider)));
        assert_eq!(effective.standing, SlotStanding::Unreadable);
        assert_eq!(effective.value, Value::Int(1_200));

        let scope = Rosters::default();
        let cx = ReadContext::new(None, Place::whole_world(id("world")), None, &scope);
        let why = cx.explain(&store.snapshot(), &table, key, &at).unwrap();
        assert!(why.sources.contains(&effective.source));
        assert_eq!(why.effective, effective);
    }
}

/// Case 2: Vault sets an ordinary `TrueIsStricter` boolean knob to `true`, Project P overrides it
/// to `false`; P reads `false`, while vault and Project Q read `true`.
#[test]
fn project_overrides_vault_level_ordinary_true_is_stricter_boolean_knob() {
    let (store, mut w, table) = opened();
    set_value(
        &store,
        &mut w,
        &table,
        &PREFER_LOCAL,
        SettingPlace::Vault,
        Value::Bool(true),
    );
    set_value(
        &store,
        &mut w,
        &table,
        &PREFER_LOCAL,
        project("P"),
        Value::Bool(false),
    );

    let at_p = read(&store, &table, &PREFER_LOCAL, &at_projects(&[(0, "P")]));
    assert_eq!(at_p.value, Value::Bool(false));
    assert_eq!(at_p.source, Source::Row(project("P")));

    let at_vault = read(&store, &table, &PREFER_LOCAL, &ReadAt::vault());
    assert_eq!(at_vault.value, Value::Bool(true));
    assert_eq!(at_vault.source, Source::Row(SettingPlace::Vault));

    let at_q = read(&store, &table, &PREFER_LOCAL, &at_projects(&[(0, "Q")]));
    assert_eq!(at_q.value, Value::Bool(true));
    assert_eq!(at_q.source, Source::Row(SettingPlace::Vault));
}

/// Case 3: Declared risky keys and ordinary keys moved to `SetBy::Risky` via `MarkRow`
/// (including an unreadable `MarkRow`, SG-2) keep "the strictest wins".
#[test]
fn risky_keys_and_keys_moved_to_risky_keep_strictest_wins() {
    let (store, mut w, table) = opened();

    // Declared risky numeric key: Project P cannot loosen past default or vault.
    set_value(
        &store,
        &mut w,
        &table,
        &RISKY_BUDGET,
        project("P"),
        Value::Int(5_000),
    );
    assert_eq!(
        read(&store, &table, &RISKY_BUDGET, &at_projects(&[(0, "P")])).value,
        Value::Int(1_200),
        "declared risky key cannot loosen past shipped default"
    );
    set_value(
        &store,
        &mut w,
        &table,
        &RISKY_BUDGET,
        SettingPlace::Vault,
        Value::Int(600),
    );
    assert_eq!(
        read(&store, &table, &RISKY_BUDGET, &at_projects(&[(0, "P")])).value,
        Value::Int(600),
        "declared risky key cannot loosen past vault row"
    );
    set_value(
        &store,
        &mut w,
        &table,
        &RISKY_BUDGET,
        project("P"),
        Value::Int(300),
    );
    assert_eq!(
        read(&store, &table, &RISKY_BUDGET, &at_projects(&[(0, "P")])).value,
        Value::Int(300),
        "declared risky key still allows tightening at a narrower place"
    );

    // Declared risky TrueIsStricter key: Project P cannot turn off vault's `true`.
    set_value(
        &store,
        &mut w,
        &table,
        &RISKY_GUARD,
        SettingPlace::Vault,
        Value::Bool(true),
    );
    set_value(
        &store,
        &mut w,
        &table,
        &RISKY_GUARD,
        project("P"),
        Value::Bool(false),
    );
    assert_eq!(
        read(&store, &table, &RISKY_GUARD, &at_projects(&[(0, "P")])).value,
        Value::Bool(true),
        "declared risky TrueIsStricter key keeps vault true"
    );

    // Ordinary keys loosened at Project P switch to strictest wins as soon as MarkRow moves them to Risky.
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P"),
        Value::Int(5_000),
    );
    set_value(
        &store,
        &mut w,
        &table,
        &PREFER_LOCAL,
        SettingPlace::Vault,
        Value::Bool(true),
    );
    set_value(
        &store,
        &mut w,
        &table,
        &PREFER_LOCAL,
        project("P"),
        Value::Bool(false),
    );
    assert_eq!(
        read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")])).value,
        Value::Int(5_000)
    );
    assert_eq!(
        read(&store, &table, &PREFER_LOCAL, &at_projects(&[(0, "P")])).value,
        Value::Bool(false)
    );

    let mark_budget = move_mark(
        &store.snapshot(),
        &table,
        &BUDGET_TOTAL,
        SetBy::Risky,
        &owner(),
    )
    .unwrap();
    apply(&mut w, mark_budget, "move budget to risky");
    assert_eq!(
        mark_in_force(&store.snapshot(), &table, &BUDGET_TOTAL).unwrap(),
        SetBy::Risky
    );
    assert_eq!(
        read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")])).value,
        Value::Int(1_200),
        "moving ordinary numeric key to Risky restores strictest wins immediately"
    );

    let mark_prefer = move_mark(
        &store.snapshot(),
        &table,
        &PREFER_LOCAL,
        SetBy::Risky,
        &owner(),
    )
    .unwrap();
    apply(&mut w, mark_prefer, "move prefer_local to risky");
    assert_eq!(
        read(&store, &table, &PREFER_LOCAL, &at_projects(&[(0, "P")])).value,
        Value::Bool(true),
        "moving ordinary boolean key to Risky restores strictest wins immediately"
    );

    // Unreadable MarkRow on an ordinary key reads as Risky (SG-2) and enforces strictest wins.
    let back_normal = move_mark(
        &store.snapshot(),
        &table,
        &BUDGET_TOTAL,
        SetBy::Normal,
        &owner(),
    )
    .unwrap();
    apply(&mut w, back_normal, "move budget back to normal");
    assert_eq!(
        read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")])).value,
        Value::Int(5_000)
    );
    let corrupted_mark = Draft {
        key: mark_row_key(&BUDGET_TOTAL),
        kind: KIND_MARK,
        place: store_place(&SettingPlace::Vault),
        body: vec![0xff, 0x00, 0xde, 0xad],
        readers: None,
    };
    apply(
        &mut w,
        Batch::new().put(corrupted_mark),
        "corrupted mark row",
    );
    assert_eq!(
        mark_in_force(&store.snapshot(), &table, &BUDGET_TOTAL).unwrap(),
        SetBy::Risky
    );
    assert_eq!(
        read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")])).value,
        Value::Int(1_200),
        "unreadable mark row fails closed to Risky and strictest wins"
    );
}

/// Case 4: An authorized non-Owner holder moves an ordinary ordered key both looser and tighter at
/// Project P without refusal, on both direct writes and rooted signed acts.
#[test]
fn authorized_holder_moves_ordinary_ordered_key_looser_and_tighter_without_refusal() {
    let (store, mut w, table) = opened();
    let holder = Actor::Person(id("member-p"));
    let non_owner = Caller {
        is_owner: false,
        owner_grants: &[],
    };

    let mark = mark_in_force(&store.snapshot(), &table, &BUDGET_TOTAL).unwrap();
    assert_eq!(
        may_change(&BUDGET_TOTAL, mark, &non_owner),
        Ok(MayChange::Ordinary)
    );

    // Move looser past default (1_200 -> 5_000 -> 9_000), then tighter (9_000 -> 400).
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P"),
        Value::Int(5_000),
    );
    assert_eq!(
        read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")])).value,
        Value::Int(5_000)
    );

    let looser_class = classify_change(
        &store.snapshot(),
        &table,
        &holder,
        &Kin::default(),
        &BUDGET_TOTAL,
        project("P"),
        Some(&Value::Int(9_000)),
    )
    .unwrap();
    assert_eq!(looser_class.direction, Direction::Loosens);
    assert_eq!(
        may_change(&BUDGET_TOTAL, mark, &non_owner),
        Ok(MayChange::Ordinary)
    );
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P"),
        Value::Int(9_000),
    );
    assert_eq!(
        read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")])).value,
        Value::Int(9_000)
    );

    let tighter_class = classify_change(
        &store.snapshot(),
        &table,
        &holder,
        &Kin::default(),
        &BUDGET_TOTAL,
        project("P"),
        Some(&Value::Int(400)),
    )
    .unwrap();
    assert_eq!(tighter_class.direction, Direction::Tightens);
    assert_eq!(
        may_change(&BUDGET_TOTAL, mark, &non_owner),
        Ok(MayChange::Ordinary)
    );
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P"),
        Value::Int(400),
    );
    assert_eq!(
        read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")])).value,
        Value::Int(400)
    );

    // Rooted signed acts by an authorized non-Owner holder (`power_live: true`, `signer_is_owner: false`):
    // both looser (9_000) and tighter (400) fold as Settled and take effect at Project P.
    let (r_store, mut r_w, r_table) = opened();
    let mut part = SettingPart::new();
    let proofs = ActProofs {
        decider: Some(holder),
        power_live: true,
        doubt: Doubt::None,
        kin: Kin::default(),
    };
    let empty_ancestors = BTreeSet::new();
    let empty_rows = BTreeMap::new();
    let handed = SettingHanded {
        keys: &r_table,
        proofs: &proofs,
        signer_is_owner: false,
        owner_grants: &[],
        ancestors: &empty_ancestors,
        rows: &empty_rows,
        rootings_batch: false,
    };

    let act1 = ActParts {
        id: id("signed-loosen"),
        vault: None,
        kind: ACT_SET,
        signer: id("member-p-key"),
        seq: 1,
        parents: Vec::new(),
        at: Moment(1),
        payload: SettingActPayload {
            writes: vec![SlotWrite::set(
                BUDGET_TOTAL,
                project("P"),
                &Value::Int(9_000),
                vec![],
            )],
        }
        .encode(),
    };
    SettingFold.fold_act(&mut part, &act1, &handed).unwrap();
    apply(
        &mut r_w,
        projection(&r_store.snapshot(), &part, &r_table),
        "proj-1",
    );
    let after_loosen = read(&r_store, &r_table, &BUDGET_TOTAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (after_loosen.value, after_loosen.standing),
        (Value::Int(9_000), SlotStanding::Settled)
    );

    let act2 = ActParts {
        id: id("signed-tighten"),
        vault: None,
        kind: ACT_SET,
        signer: id("member-p-key"),
        seq: 2,
        parents: vec![ParentRef(id("signed-loosen"))],
        at: Moment(2),
        payload: SettingActPayload {
            writes: vec![SlotWrite::set(
                BUDGET_TOTAL,
                project("P"),
                &Value::Int(400),
                vec![id("signed-loosen")],
            )],
        }
        .encode(),
    };
    SettingFold.fold_act(&mut part, &act2, &handed).unwrap();
    apply(
        &mut r_w,
        projection(&r_store.snapshot(), &part, &r_table),
        "proj-2",
    );
    let after_tighten = read(&r_store, &r_table, &BUDGET_TOTAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (after_tighten.value, after_tighten.standing),
        (Value::Int(400), SlotStanding::Settled)
    );
}

/// Case 5: Two equal-distance parent projects that disagree on an ordinary ordered key resolve
/// safely to `SlotStanding::Conflict` at the key's `strictest` value.
#[test]
fn equal_distance_parent_conflict_on_ordinary_key_resolves_to_strictest() {
    let (store, mut w, table) = opened();
    let child_with_two_parents = at_projects(&[(0, "C"), (1, "P1"), (1, "P2")]);

    // Disagreeing numeric values at equal distance -> Conflict -> strictest (1_200).
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P1"),
        Value::Int(5_000),
    );
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P2"),
        Value::Int(3_000),
    );
    let num_conflict = read(&store, &table, &BUDGET_TOTAL, &child_with_two_parents);
    assert_eq!(num_conflict.value, Value::Int(1_200));
    assert_eq!(num_conflict.source, Source::Conflict);
    assert_eq!(num_conflict.standing, SlotStanding::Conflict);

    // Disagreeing boolean values at equal distance -> Conflict -> strictest (true).
    set_value(
        &store,
        &mut w,
        &table,
        &PREFER_LOCAL,
        project("P1"),
        Value::Bool(true),
    );
    set_value(
        &store,
        &mut w,
        &table,
        &PREFER_LOCAL,
        project("P2"),
        Value::Bool(false),
    );
    let bool_conflict = read(&store, &table, &PREFER_LOCAL, &child_with_two_parents);
    assert_eq!(bool_conflict.value, Value::Bool(true));
    assert_eq!(bool_conflict.source, Source::Conflict);
    assert_eq!(bool_conflict.standing, SlotStanding::Conflict);

    // A narrower row on C itself resolves cleanly ahead of the conflicting parents.
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("C"),
        Value::Int(4_000),
    );
    let resolved_at_c = read(&store, &table, &BUDGET_TOTAL, &child_with_two_parents);
    assert_eq!(resolved_at_c.value, Value::Int(4_000));
    assert_eq!(resolved_at_c.source, Source::Row(project("C")));
    assert_eq!(resolved_at_c.standing, SlotStanding::Settled);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Law property: for any vault/parent/child assignment on an ordered numeric key,
    /// `SetBy::Normal` always yields the nearest set value (else default), while moving the mark
    /// to `SetBy::Risky` yields a value no wider than the start and every set row along the chain.
    #[test]
    fn law_ordinary_nearest_wins_and_risky_strictest_wins(
        vault_v in proptest::option::of(1i64..10_000),
        parent_v in proptest::option::of(1i64..10_000),
        child_v in proptest::option::of(1i64..10_000),
    ) {
        let (store, mut w, table) = opened();
        if let Some(v) = vault_v {
            set_value(&store, &mut w, &table, &BUDGET_TOTAL, SettingPlace::Vault, Value::Int(v));
        }
        if let Some(v) = parent_v {
            set_value(&store, &mut w, &table, &BUDGET_TOTAL, project("P"), Value::Int(v));
        }
        if let Some(v) = child_v {
            set_value(&store, &mut w, &table, &BUDGET_TOTAL, project("C"), Value::Int(v));
        }
        let reader = at_projects(&[(0, "C"), (1, "P")]);

        let expected_normal = child_v.or(parent_v).or(vault_v).unwrap_or(1_200);
        let normal_read = read(&store, &table, &BUDGET_TOTAL, &reader);
        prop_assert_eq!(normal_read.value, Value::Int(expected_normal));

        let to_risky = move_mark(
            &store.snapshot(),
            &table,
            &BUDGET_TOTAL,
            SetBy::Risky,
            &owner(),
        )
        .unwrap();
        apply(&mut w, to_risky, "mark risky");
        let decl = table.require(&BUDGET_TOTAL).unwrap();
        let risky_read = read(&store, &table, &BUDGET_TOTAL, &reader);
        let start = vault_v.unwrap_or(1_200);
        let mut expected_risky = start;
        if let Some(v) = parent_v {
            expected_risky = expected_risky.min(v);
        }
        if let Some(v) = child_v {
            expected_risky = expected_risky.min(v);
        }
        prop_assert_eq!(&risky_read.value, &Value::Int(expected_risky));
        prop_assert!(no_wider_of(decl, &risky_read.value, &Value::Int(start)));
        if let Some(v) = parent_v {
            prop_assert!(no_wider_of(decl, &risky_read.value, &Value::Int(v)));
        }
        if let Some(v) = child_v {
            prop_assert!(no_wider_of(decl, &risky_read.value, &Value::Int(v)));
        }
    }
}
