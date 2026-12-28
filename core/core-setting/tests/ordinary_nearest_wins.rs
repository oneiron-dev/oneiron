//! Proof that ordinary (`SetBy::Normal`) ordered keys resolve by nearest rank (not strictest wins),
//! while risky (`SetBy::Risky` or moved via `MarkRow`) ordered keys keep strictest wins,
//! authorized holders move ordinary keys in either direction, and equal-distance parent conflicts
//! still fail closed to the key's strictest value.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::setting::{ChangeSigner, CompareRule, KeyDecl, PlaceKind, SetBy, Value};
use core_rows::act::{ActParts, FoldRule, ParentRef};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, Change, Draft, Stamp};
use core_scope::ParentChain;
use core_setting::{
    ACT_SET, ActProofs, Actor, Caller, Direction, Doubt, InForce, KIND_MARK, KeyTable, Kin,
    MayChange, ReadAt, SettingActPayload, SettingFold, SettingHanded, SettingPart, SettingPlace,
    SlotStanding, SlotWrite, Source, classify_change, classify_pin_change, clear, clear_pin_as,
    first_commit, mark_in_force, mark_row_key, may_change, move_mark, no_wider_of, pin_as,
    pin_value_row_key, projection, set, store_place, value_in_force,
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
/// Unordered key (`NotComparable`) to verify conflict handling on equal-distance parents.
const UNORDERED_MODE: Name = Name::new("test.unordered.mode");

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
        (
            OWNER_PACK,
            KeyDecl::new(
                UNORDERED_MODE,
                Value::Text("default".into()),
                Value::Text("strict".into()),
                CompareRule::NotComparable,
            )
            .at(&[Vault, Project]),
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

fn clear_value(
    store: &Store,
    w: &mut WriteHandle,
    table: &KeyTable,
    key: &Name,
    place: SettingPlace,
) {
    let batch = clear(&store.snapshot(), table, key, place).expect("setting clears");
    apply(w, batch, "clear");
}

fn pin_value(
    store: &Store,
    w: &mut WriteHandle,
    table: &KeyTable,
    key: &Name,
    place: SettingPlace,
    value: Value,
) {
    let batch = pin_as(
        &store.snapshot(),
        table,
        key,
        place,
        value,
        ChangeSigner::Owner,
        None,
    )
    .expect("pin writes");
    apply(w, batch, "pin");
}

fn unpin_value(
    store: &Store,
    w: &mut WriteHandle,
    table: &KeyTable,
    key: &Name,
    place: SettingPlace,
) {
    let batch = clear_pin_as(
        &store.snapshot(),
        table,
        key,
        place,
        ChangeSigner::Owner,
        None,
    )
    .expect("pin clears");
    apply(w, batch, "unpin");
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
    // 1. Ordinary Value rows wider than default (1_200) stay clamped to 1_200.
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P"),
        Value::Int(5_000),
    );
    let clamped_p = read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (clamped_p.value, clamped_p.source, clamped_p.standing),
        (Value::Int(1_200), Source::Default, SlotStanding::Settled)
    );
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("C"),
        Value::Int(8_000),
    );
    let clamped_c = read(
        &store,
        &table,
        &BUDGET_TOTAL,
        &at_projects(&[(0, "C"), (1, "P")]),
    );
    assert_eq!(
        (clamped_c.value, clamped_c.source),
        (Value::Int(1_200), Source::Default)
    );

    // 2. Explicit Pin at P (5_000) widens P and child C cleanly (Source::Pin(P)), while vault and
    // Q stay 1_200; C's wider ordinary Value (8_000) stays clamped to P's Pin (5_000).
    pin_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P"),
        Value::Int(5_000),
    );
    let at_p = read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (at_p.value, at_p.source, at_p.standing),
        (
            Value::Int(5_000),
            Source::Pin(project("P")),
            SlotStanding::Settled
        )
    );
    assert_eq!(
        read(&store, &table, &BUDGET_TOTAL, &ReadAt::vault()).value,
        Value::Int(1_200)
    );
    assert_eq!(
        read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "Q")])).value,
        Value::Int(1_200)
    );
    let at_c_inherited = read(
        &store,
        &table,
        &BUDGET_TOTAL,
        &at_projects(&[(0, "C"), (1, "P")]),
    );
    assert_eq!(
        (at_c_inherited.value, at_c_inherited.source),
        (Value::Int(5_000), Source::Pin(project("P")))
    );

    // 3. A stricter child Value row (3_000) narrows P's Pin (Source::Row(C)); clearing C's Value
    // restores P's Pin; explicit Pin at C (8_000) widens C; clearing Pins restores default 1_200.
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("C"),
        Value::Int(3_000),
    );
    let at_c_narrowed = read(
        &store,
        &table,
        &BUDGET_TOTAL,
        &at_projects(&[(0, "C"), (1, "P")]),
    );
    assert_eq!(
        (at_c_narrowed.value, at_c_narrowed.source),
        (Value::Int(3_000), Source::Row(project("C")))
    );
    clear_value(&store, &mut w, &table, &BUDGET_TOTAL, project("C"));
    assert_eq!(
        read(
            &store,
            &table,
            &BUDGET_TOTAL,
            &at_projects(&[(0, "C"), (1, "P")])
        )
        .source,
        Source::Pin(project("P"))
    );

    pin_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("C"),
        Value::Int(8_000),
    );
    let at_c_pinned = read(
        &store,
        &table,
        &BUDGET_TOTAL,
        &at_projects(&[(0, "C"), (1, "P")]),
    );
    assert_eq!(
        (at_c_pinned.value, at_c_pinned.source),
        (Value::Int(8_000), Source::Pin(project("C")))
    );

    unpin_value(&store, &mut w, &table, &BUDGET_TOTAL, project("C"));
    assert_eq!(
        read(
            &store,
            &table,
            &BUDGET_TOTAL,
            &at_projects(&[(0, "C"), (1, "P")])
        )
        .value,
        Value::Int(5_000)
    );
    unpin_value(&store, &mut w, &table, &BUDGET_TOTAL, project("P"));
    let restored = read(
        &store,
        &table,
        &BUDGET_TOTAL,
        &at_projects(&[(0, "C"), (1, "P")]),
    );
    assert_eq!(
        (restored.value, restored.source),
        (Value::Int(1_200), Source::Default)
    );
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
        assert_eq!(read(&store, &table, key, &at).value, Value::Int(1_200));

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
    // An unreadable Pin anywhere on the scope chain fails closed immediately (SG-2).
    for pin_at in [SettingPlace::Vault, project("P"), project("C")] {
        let (store, mut w, table) = opened();
        let at = at_projects(&[(0, "C"), (1, "P")]);
        pin_value(
            &store,
            &mut w,
            &table,
            &BUDGET_TOTAL,
            project("C"),
            Value::Int(8_000),
        );
        let broken_pin = Draft {
            key: pin_value_row_key(&BUDGET_TOTAL, &pin_at),
            kind: KIND_VALUE,
            place: store_place(&pin_at),
            body: vec![0xff],
            readers: None,
        };
        apply(&mut w, Batch::new().put(broken_pin), "unreadable pin");
        let effective = read(&store, &table, &BUDGET_TOTAL, &at);
        assert_eq!(effective.source, Source::Unreadable(Some(pin_at)));
        assert_eq!(effective.standing, SlotStanding::Unreadable);
        assert_eq!(effective.value, Value::Int(1_200));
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
    // 1. Ordinary child Value = false stays clamped to Vault's stricter true.
    set_value(
        &store,
        &mut w,
        &table,
        &PREFER_LOCAL,
        project("P"),
        Value::Bool(false),
    );
    let clamped_p = read(&store, &table, &PREFER_LOCAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (clamped_p.value, clamped_p.source),
        (Value::Bool(true), Source::Row(SettingPlace::Vault))
    );

    // 2. Explicit Pin = false at P widens cleanly (Source::Pin(P)), while vault and Q stay true.
    pin_value(
        &store,
        &mut w,
        &table,
        &PREFER_LOCAL,
        project("P"),
        Value::Bool(false),
    );
    let at_p = read(&store, &table, &PREFER_LOCAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (at_p.value, at_p.source),
        (Value::Bool(false), Source::Pin(project("P")))
    );
    let at_vault = read(&store, &table, &PREFER_LOCAL, &ReadAt::vault());
    assert_eq!(
        (at_vault.value, at_vault.source),
        (Value::Bool(true), Source::Row(SettingPlace::Vault))
    );
    let at_q = read(&store, &table, &PREFER_LOCAL, &at_projects(&[(0, "Q")]));
    assert_eq!(
        (at_q.value, at_q.source),
        (Value::Bool(true), Source::Row(SettingPlace::Vault))
    );

    // 3. Stricter same-scope Value = true at P narrows the Pin; clearing Value restores Pin;
    // clearing Pin restores Vault true.
    set_value(
        &store,
        &mut w,
        &table,
        &PREFER_LOCAL,
        project("P"),
        Value::Bool(true),
    );
    let narrowed = read(&store, &table, &PREFER_LOCAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (narrowed.value, narrowed.source),
        (Value::Bool(true), Source::Row(project("P")))
    );
    clear_value(&store, &mut w, &table, &PREFER_LOCAL, project("P"));
    assert_eq!(
        read(&store, &table, &PREFER_LOCAL, &at_projects(&[(0, "P")])).source,
        Source::Pin(project("P"))
    );
    unpin_value(&store, &mut w, &table, &PREFER_LOCAL, project("P"));
    let restored = read(&store, &table, &PREFER_LOCAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (restored.value, restored.source),
        (Value::Bool(true), Source::Row(SettingPlace::Vault))
    );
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

    // Ordinary ordered keys stay strictly clamped under SetBy::Normal AND SetBy::Risky;
    // explicit Pins widen cleanly and clearing Pins restores the ceiling.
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
        Value::Int(1_200)
    );
    assert_eq!(
        read(&store, &table, &PREFER_LOCAL, &at_projects(&[(0, "P")])).value,
        Value::Bool(true)
    );
    pin_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P"),
        Value::Int(5_000),
    );
    pin_value(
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
    unpin_value(&store, &mut w, &table, &BUDGET_TOTAL, project("P"));
    unpin_value(&store, &mut w, &table, &PREFER_LOCAL, project("P"));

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
        "moving ordinary numeric key to Risky keeps strictest wins"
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
        "moving ordinary boolean key to Risky keeps strictest wins"
    );

    // Unreadable MarkRow on an ordinary key reads as Risky (SG-2) and keeps strictest wins.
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
        Value::Int(1_200)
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

    // 1. Ordinary Value rows wider than default (1_200) stay clamped to 1_200, while tighter 400 narrows.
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
        Value::Int(1_200)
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
        Value::Int(1_200)
    );

    // 2. Explicit Pin classifies as Direction::Loosens and widens cleanly; stricter Value narrows it;
    // clearing Value + Pin restores default 1_200.
    let pin_class = classify_pin_change(
        &table,
        &holder,
        &Kin::default(),
        &BUDGET_TOTAL,
        project("P"),
    )
    .unwrap();
    assert_eq!(pin_class.direction, Direction::Loosens);
    pin_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P"),
        Value::Int(9_000),
    );
    let pinned_p = read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (pinned_p.value, pinned_p.source),
        (Value::Int(9_000), Source::Pin(project("P")))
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
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P"),
        Value::Int(400),
    );
    let narrowed_p = read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (narrowed_p.value, narrowed_p.source),
        (Value::Int(400), Source::Row(project("P")))
    );

    clear_value(&store, &mut w, &table, &BUDGET_TOTAL, project("P"));
    assert_eq!(
        read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")])).value,
        Value::Int(9_000)
    );
    unpin_value(&store, &mut w, &table, &BUDGET_TOTAL, project("P"));
    assert_eq!(
        read(&store, &table, &BUDGET_TOTAL, &at_projects(&[(0, "P")])).value,
        Value::Int(1_200)
    );

    // Rooted signed acts by an authorized non-Owner holder (`power_live: true`, `signer_is_owner: false`):
    // ordinary Value 9_000 stays clamped to 1_200; signed PinSet 9_000 widens to 9_000 (Source::Pin);
    // signed Value 400 narrows it to 400 (Source::Row); signed Value clear + PinClear restore 1_200.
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
        (
            after_loosen.value,
            after_loosen.source,
            after_loosen.standing
        ),
        (Value::Int(1_200), Source::Default, SlotStanding::Settled)
    );

    let act_pin = ActParts {
        id: id("signed-pin-loosen"),
        vault: None,
        kind: ACT_SET,
        signer: id("member-p-key"),
        seq: 2,
        parents: vec![ParentRef(id("signed-loosen"))],
        at: Moment(2),
        payload: SettingActPayload {
            writes: vec![SlotWrite::pin_set(
                BUDGET_TOTAL,
                project("P"),
                &Value::Int(9_000),
                vec![],
            )],
        }
        .encode(),
    };
    SettingFold.fold_act(&mut part, &act_pin, &handed).unwrap();
    apply(
        &mut r_w,
        projection(&r_store.snapshot(), &part, &r_table),
        "proj-pin",
    );
    let after_pin = read(&r_store, &r_table, &BUDGET_TOTAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (after_pin.value, after_pin.source, after_pin.standing),
        (
            Value::Int(9_000),
            Source::Pin(project("P")),
            SlotStanding::Settled
        )
    );

    let act2 = ActParts {
        id: id("signed-tighten"),
        vault: None,
        kind: ACT_SET,
        signer: id("member-p-key"),
        seq: 3,
        parents: vec![ParentRef(id("signed-pin-loosen"))],
        at: Moment(3),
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
        (
            after_tighten.value,
            after_tighten.source,
            after_tighten.standing
        ),
        (
            Value::Int(400),
            Source::Row(project("P")),
            SlotStanding::Settled
        )
    );

    let act_clear_val = ActParts {
        id: id("signed-clear-val"),
        vault: None,
        kind: ACT_SET,
        signer: id("member-p-key"),
        seq: 4,
        parents: vec![ParentRef(id("signed-tighten"))],
        at: Moment(4),
        payload: SettingActPayload {
            writes: vec![SlotWrite::clear(
                BUDGET_TOTAL,
                project("P"),
                vec![id("signed-tighten")],
            )],
        }
        .encode(),
    };
    let act_clear_pin = ActParts {
        id: id("signed-clear-pin"),
        vault: None,
        kind: ACT_SET,
        signer: id("member-p-key"),
        seq: 5,
        parents: vec![ParentRef(id("signed-clear-val"))],
        at: Moment(5),
        payload: SettingActPayload {
            writes: vec![SlotWrite::pin_clear(
                BUDGET_TOTAL,
                project("P"),
                vec![id("signed-pin-loosen")],
            )],
        }
        .encode(),
    };
    SettingFold
        .fold_act(&mut part, &act_clear_val, &handed)
        .unwrap();
    SettingFold
        .fold_act(&mut part, &act_clear_pin, &handed)
        .unwrap();
    apply(
        &mut r_w,
        projection(&r_store.snapshot(), &part, &r_table),
        "proj-clear",
    );
    let after_clear = read(&r_store, &r_table, &BUDGET_TOTAL, &at_projects(&[(0, "P")]));
    assert_eq!(
        (after_clear.value, after_clear.source),
        (Value::Int(1_200), Source::Default)
    );
}

/// Case 5: On ordered keys, equal-distance parent rows (and tying Pins) meet via `meet_many`,
/// while on unordered keys disagreeing equal-distance parents (Values or Pins) yield Conflict.
#[test]
fn equal_distance_parent_conflict_on_ordinary_key_resolves_to_strictest() {
    let (store, mut w, table) = opened();
    let child_with_two_parents = at_projects(&[(0, "C"), (1, "P1"), (1, "P2")]);

    // Ordered numeric key: ordinary parent Value rows meet with default 1_200 -> clamped to 1_200.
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
    let clamped = read(&store, &table, &BUDGET_TOTAL, &child_with_two_parents);
    assert_eq!(
        (clamped.value, clamped.source, clamped.standing),
        (Value::Int(1_200), Source::Default, SlotStanding::Settled)
    );

    // Tying Pins at equal-distance parents P1 (5_000) and P2 (3_000) meet via meet_many -> 3_000
    // (Source::Pin(P2)), and a stricter Value at C (2_000) narrows it (Source::Row(C)).
    pin_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P1"),
        Value::Int(5_000),
    );
    pin_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("P2"),
        Value::Int(3_000),
    );
    let met_pins = read(&store, &table, &BUDGET_TOTAL, &child_with_two_parents);
    assert_eq!(
        (met_pins.value, met_pins.source, met_pins.standing),
        (
            Value::Int(3_000),
            Source::Pin(project("P2")),
            SlotStanding::Settled
        )
    );
    set_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("C"),
        Value::Int(2_000),
    );
    let narrowed_c = read(&store, &table, &BUDGET_TOTAL, &child_with_two_parents);
    assert_eq!(
        (narrowed_c.value, narrowed_c.source),
        (Value::Int(2_000), Source::Row(project("C")))
    );
    clear_value(&store, &mut w, &table, &BUDGET_TOTAL, project("C"));

    // Narrower Pin at C (4_000) releases both parent Pins.
    pin_value(
        &store,
        &mut w,
        &table,
        &BUDGET_TOTAL,
        project("C"),
        Value::Int(4_000),
    );
    let pinned_c = read(&store, &table, &BUDGET_TOTAL, &child_with_two_parents);
    assert_eq!(
        (pinned_c.value, pinned_c.source),
        (Value::Int(4_000), Source::Pin(project("C")))
    );

    // Ordered boolean key: equal-distance parents true vs false meet -> true (Source::Row(P1)).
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
    let bool_met = read(&store, &table, &PREFER_LOCAL, &child_with_two_parents);
    assert_eq!(
        (bool_met.value, bool_met.source, bool_met.standing),
        (
            Value::Bool(true),
            Source::Row(project("P1")),
            SlotStanding::Settled
        )
    );

    // Unordered key: disagreeing equal-distance parents yield Conflict at strictest ("strict").
    set_value(
        &store,
        &mut w,
        &table,
        &UNORDERED_MODE,
        project("P1"),
        Value::Text("a".into()),
    );
    set_value(
        &store,
        &mut w,
        &table,
        &UNORDERED_MODE,
        project("P2"),
        Value::Text("b".into()),
    );
    let mode_conflict = read(&store, &table, &UNORDERED_MODE, &child_with_two_parents);
    assert_eq!(
        (
            mode_conflict.value,
            mode_conflict.source,
            mode_conflict.standing
        ),
        (
            Value::Text("strict".into()),
            Source::Conflict,
            SlotStanding::Conflict
        )
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Law property: on an ordered numeric key, BOTH `SetBy::Normal` and `SetBy::Risky` enforce
    /// strict ordered ceilings across ordinary Value rows, while explicit Pins release strictly
    /// wider Value rows and still meet with Value rows at/below the Pin scope.
    #[test]
    fn law_ordinary_nearest_wins_and_risky_strictest_wins(
        vault_v in proptest::option::of(1i64..10_000),
        parent_v in proptest::option::of(1i64..10_000),
        child_v in proptest::option::of(1i64..10_000),
        parent_pin in proptest::option::of(1i64..10_000),
        child_pin in proptest::option::of(1i64..10_000),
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
        let decl = table.require(&BUDGET_TOTAL).unwrap();

        // 1. Without Pins: SetBy::Normal strictly meets start + parent + child (identical to Risky).
        let start = vault_v.unwrap_or(1_200);
        let mut expected_meet = start;
        if let Some(v) = parent_v {
            expected_meet = expected_meet.min(v);
        }
        if let Some(v) = child_v {
            expected_meet = expected_meet.min(v);
        }
        let normal_read = read(&store, &table, &BUDGET_TOTAL, &reader);
        prop_assert_eq!(&normal_read.value, &Value::Int(expected_meet));
        prop_assert!(no_wider_of(decl, &normal_read.value, &Value::Int(start)));
        if let Some(v) = parent_v {
            prop_assert!(no_wider_of(decl, &normal_read.value, &Value::Int(v)));
        }
        if let Some(v) = child_v {
            prop_assert!(no_wider_of(decl, &normal_read.value, &Value::Int(v)));
        }

        // 2. With Pins: narrowest Pin sets start and releases strictly wider Value rows, while
        // meeting with Value rows at/below the Pin scope.
        if let Some(v) = parent_pin {
            pin_value(&store, &mut w, &table, &BUDGET_TOTAL, project("P"), Value::Int(v));
        }
        if let Some(v) = child_pin {
            pin_value(&store, &mut w, &table, &BUDGET_TOTAL, project("C"), Value::Int(v));
        }
        let (expected_pinned, expected_src_is_pin) = if let Some(cp) = child_pin {
            let final_v = child_v.map_or(cp, |cv| cp.min(cv));
            (final_v, final_v == cp)
        } else if let Some(pp) = parent_pin {
            let mut final_v = pp;
            if let Some(pv) = parent_v {
                final_v = final_v.min(pv);
            }
            if let Some(cv) = child_v {
                final_v = final_v.min(cv);
            }
            (final_v, final_v == pp)
        } else {
            (expected_meet, false)
        };
        let pinned_read = read(&store, &table, &BUDGET_TOTAL, &reader);
        prop_assert_eq!(&pinned_read.value, &Value::Int(expected_pinned));
        if child_pin.is_some() || parent_pin.is_some() {
            if expected_src_is_pin {
                let expected_pin_place = if child_pin.is_some() {
                    project("C")
                } else {
                    project("P")
                };
                prop_assert_eq!(pinned_read.source, Source::Pin(expected_pin_place));
            } else {
                prop_assert!(matches!(pinned_read.source, Source::Row(_)));
            }
        }

        // 3. Clearing Pins and marking Risky matches the exact same unpinned strict ceiling.
        if child_pin.is_some() {
            unpin_value(&store, &mut w, &table, &BUDGET_TOTAL, project("C"));
        }
        if parent_pin.is_some() {
            unpin_value(&store, &mut w, &table, &BUDGET_TOTAL, project("P"));
        }
        let to_risky = move_mark(
            &store.snapshot(),
            &table,
            &BUDGET_TOTAL,
            SetBy::Risky,
            &owner(),
        )
        .unwrap();
        apply(&mut w, to_risky, "mark risky");
        let risky_read = read(&store, &table, &BUDGET_TOTAL, &reader);
        prop_assert_eq!(&risky_read.value, &Value::Int(expected_meet));
        prop_assert_eq!(&risky_read.value, &normal_read.value);
    }
}
