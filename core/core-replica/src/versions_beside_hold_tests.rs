//! Concurrent writes, tombstones and their companions across live sync and restored copies.

use crate::behind::{take_replacement_with, units_for_peer};
use crate::holding::Carriage;
use crate::merge::{DeleteMark, MergeRule};
use crate::receive::Outcome;
use crate::tests::{Copy, Vault, id, mid, pack_kinds, world};
use crate::unit::{CarriedRow, MarkUnit, Unit, mark_key_in};
use crate::versions_beside::{
    VersionId, VersionsSeen, read_beside, read_local_state, read_seen, seen_draft, seen_key,
    version_beside_key, version_beside_row,
};
use crate::{KIND_DELETE_MARK, TABLE_DELETE_MARK, draft_in_form, words};
use core_base::register::{Name, Register};

use core_memory::shapes::{KIND_DELETE_MARK as MEM_KIND_DELETE_MARK, KIND_ERASE_MARK};
use core_memory::{
    Body, Lineage, Mark, PresenceState, SealCause, SourceMark, entity_key, holders_key,
    lineage_draft, lineage_key, lineage_of, mark_key_of,
};
use core_rows::memory::{
    ClaimId, EntityBody, EntityId, Holder, Holders, KIND_HOLDERS, TABLE_CLAIM, TABLE_ENTITY,
    TABLE_RECORD,
};
use core_rows::readers::Readers;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Change, Draft, KindDecl, ReaderRule, Row, RowKey, Shape, Stamp, View};
use core_store::Snapshot;
use std::collections::{BTreeMap, BTreeSet};

mod arrival;
mod copies;
mod owner_archive;
mod parent_delete;
mod replacement;
mod retention;

const BS_TASK: Name = Name::new("tasks.item");
const BS_NOTE: Name = Name::new("notes.both");
const BS_ENTITY: Name = Name::new("notes.entity_both");
const BS_CLAIM: Name = Name::new("notes.claim_both");

fn both_stand_notes() -> Vec<KindDecl> {
    let mut kinds = pack_kinds();
    kinds.extend([
        KindDecl::new(BS_NOTE, BS_NOTE, Shape::Table).both_stand(),
        KindDecl::new(BS_ENTITY, TABLE_ENTITY, Shape::Entity { document: None })
            .read_by(ReaderRule::Holders)
            .both_stand(),
        KindDecl::new(BS_CLAIM, TABLE_CLAIM, Shape::Claim).both_stand(),
    ]);
    kinds
}

fn both_stand_kinds(notes: Vec<KindDecl>) -> Register<KindDecl> {
    crate::tests::registered(
        true,
        [
            ("notes", notes),
            (
                "tasks",
                vec![KindDecl::new(BS_TASK, BS_TASK, Shape::Table).both_stand()],
            ),
        ],
    )
}

fn copy_with_both_stand(name: &str) -> Copy {
    Copy::with_kinds(name, both_stand_kinds(both_stand_notes()))
}

fn stamp_of(machine: &str, who: &str, when: u64, basis: &str) -> Stamp {
    Stamp {
        who: id(who),
        when: Moment(when),
        basis: id(basis),
        machine: id(machine),
    }
}

fn written(machine: &str, at: u64) -> Stamp {
    stamp_of(machine, machine, at, "act")
}

fn facet(name: &str) -> Place {
    Place {
        facet: Axis::One(id(name)),
        ..world("w1")
    }
}

fn derived_from(source: &RowKey) -> Lineage {
    Lineage {
        written_from: BTreeSet::from([source.clone()]),
        sources: BTreeMap::from([(source.clone(), SourceMark::Unknown)]),
        ..Lineage::default()
    }
}

fn side(key: &RowKey, stamp: Stamp) -> RowKey {
    version_beside_key(key, VersionId::of_stamp(&stamp))
}

fn clock(key: &RowKey, stamp: Stamp, stamps: &[Stamp]) -> (RowKey, Row) {
    seen_draft(key, world("w1"), &history(stamps)).stamped(&stamp)
}

fn lineage(key: &RowKey, stamp: Stamp, lin: &Lineage) -> (RowKey, Row) {
    lineage_draft(key, world("w1"), lin).stamped(&stamp)
}

fn holders_at(key: &RowKey, place: Place, stamp: Stamp, holders: Holders) -> (RowKey, Row) {
    Draft::of(holders_key(key), KIND_HOLDERS, place, &holders).stamped(&stamp)
}

fn held_by(key: &RowKey, stamp: Stamp, person: &str) -> (RowKey, Row) {
    holders_at(key, world("w1"), stamp, Holders::of_writer(id(person)))
}

fn companions(key: &RowKey, stamp: Stamp, holder: &str) -> [(RowKey, Row); 2] {
    [
        lineage(key, stamp, &Lineage::default()),
        held_by(key, stamp, holder),
    ]
}

fn restricted_lineage(source: &str) -> Lineage {
    let source = RowKey::by_id(TABLE_RECORD, id(source));
    Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..derived_from(&source)
    }
}

fn restricted(key: &RowKey, stamp: Stamp, lineage: &Lineage) -> [(RowKey, Row); 2] {
    let lin = lineage_draft(key, world("w1"), lineage)
        .with_readers(Some(Readers::named([id("alice")])));
    [lin.stamped(&stamp), held_by(key, stamp, "alice")]
}

#[track_caller]
fn assert_lineage(
    view: &dyn View,
    key: &RowKey,
    expected: &Lineage,
    readers: Option<Readers>,
    holder: &str,
) {
    let row = view.get(&lineage_key(key)).unwrap();
    assert_eq!(row.read::<Lineage>().as_ref(), Some(expected));
    assert_eq!(row.readers, readers);
    assert_holder(view, key, holder);
}

#[track_caller]
fn assert_restricted(view: &dyn View, key: &RowKey, lineage: &Lineage) {
    assert_lineage(
        view,
        key,
        lineage,
        Some(Readers::named([id("alice")])),
        "alice",
    );
}

fn deleted_unit(key: &RowKey, stamp: Stamp) -> Unit {
    let d = deletion(key, stamp);
    let clock = seen_draft(key, world("w1"), &deletion_history(stamp, &[])).stamped(&stamp);
    Unit::DeleteMark(MarkUnit::with_beside(d.key, d.mark, vec![clock]))
}

fn carried(key: &RowKey, row: &Row, with: Vec<(RowKey, Row)>) -> Unit {
    Unit::Row(CarriedRow::new(
        key.clone(),
        row.clone(),
        MergeRule::BothStand,
        with,
    ))
}

fn erased(key: &RowKey, place: Place, stamp: Stamp) -> MarkUnit {
    let mark = Mark::Erased {
        at: stamp.when,
        case: key.clone(),
        stage: PresenceState::ErasedCompleteOnMachine,
        detail: None,
        kind: Some(if key.table == TABLE_ENTITY {
            BS_ENTITY
        } else {
            key.table.clone()
        }),
    };
    let (key, row) = Draft::of(mark_key_of(key), KIND_ERASE_MARK, place, &mark).stamped(&stamp);
    MarkUnit::new(key, row)
}

#[track_caller]
fn replace(
    live: &mut Copy,
    carriage: &Carriage,
    units: &[Unit],
    unsent: &BTreeSet<RowKey>,
) -> Snapshot {
    live.miss_erase(mid("a"), 51);
    let taken = take_replacement_with(
        &live.view(),
        &live.kinds,
        &BTreeMap::new(),
        mid("a"),
        carriage,
        units,
        unsent,
    )
    .unwrap();
    let change = taken.into_change(&live.stamp(60));
    assert_no_duplicate_row_writes(&change);
    live.handle.apply(change).unwrap();
    live.view()
}

#[track_caller]
fn assert_no_duplicate_row_writes(change: &Change) {
    use core_rows::store::Op;
    let mut written = BTreeSet::new();
    for op in &change.ops {
        if let Op::Put { key, .. } | Op::Delete { key } = op {
            assert!(written.insert(key), "duplicate write of {key:?}");
        }
    }
    let mut expects = BTreeMap::new();
    for exp in &change.expects {
        if let Some(prev) = expects.insert(&exp.key, &exp.is) {
            assert_eq!(prev, &exp.is, "conflicting expectations for {:?}", exp.key);
            assert!(
                core_memory::index::INDEX_TABLES.contains(&exp.key.table),
                "duplicate non-index expectation for {:?}",
                exp.key
            );
        }
    }
}

#[track_caller]
fn assert_absent(view: &dyn View, key: &RowKey) {
    for row in [key, &lineage_key(key), &holders_key(key)] {
        assert_eq!(view.get(row), None, "{row:?} survived");
    }
}

#[track_caller]
fn assert_beside(view: &dyn View, key: &RowKey, expected: &[&Row]) {
    let mut actual = read_beside(view, key);
    let mut rows: Vec<_> = expected
        .iter()
        .map(|r| (side(key, r.stamp), VersionId::of_row(r), (**r).clone()))
        .collect();
    actual.sort_by_key(|(_, id, _)| *id);
    rows.sort_by_key(|(_, id, _)| *id);
    assert_eq!(actual, rows, "{key:?}");
}

#[track_caller]
fn assert_solo(view: &dyn View, key: &RowKey, row: Option<&Row>) {
    assert_eq!(view.get(key).as_ref(), row);
    assert_beside(view, key, &[]);
    assert!(view.get(&seen_key(key)).is_none());
    let expected: BTreeMap<_, _> = row
        .into_iter()
        .map(|r| (VersionId::of_row(r), r.clone()))
        .collect();
    assert_eq!(read_local_state(view, key).versions, expected);
}

#[track_caller]
fn assert_holder(view: &dyn View, key: &RowKey, person: &str) {
    let holders = view
        .get(&holders_key(key))
        .unwrap()
        .body::<Holders>()
        .unwrap();
    assert_eq!(holders.named, [Holder::Person(id(person))]);
}

fn history(stamps: &[Stamp]) -> VersionsSeen {
    let mut events = stamps.to_vec();
    events.sort_unstable_by_key(|s| s.when);
    VersionsSeen {
        seen: events.iter().map(|s| (s.machine, s.when)).collect(),
        deletes: BTreeSet::new(),
    }
}

fn version(key: &RowKey, stamp: Stamp, label: &str) -> Row {
    version_at(key, world("w1"), stamp, label)
}

fn version_at(key: &RowKey, place: Place, stamp: Stamp, label: &str) -> Row {
    if key.table == TABLE_ENTITY {
        let entity = EntityBody::new(BS_ENTITY, label);
        Draft::of(key.clone(), BS_ENTITY, place, &entity)
            .stamped(&stamp)
            .1
    } else {
        Row::new(key.table.clone(), place, stamp, label.as_bytes().to_vec())
    }
}

fn deletion(key: &RowKey, stamp: Stamp) -> MarkUnit {
    deletion_at(key, world("w1"), stamp)
}

fn deletion_at(key: &RowKey, place: Place, stamp: Stamp) -> MarkUnit {
    if key.table == TABLE_ENTITY {
        return memory_delete(key, place, stamp, false);
    }
    let mark = DeleteMark {
        at: stamp.when,
        by_stamp: true,
    };
    let draft = draft_in_form(
        mark_key_in(TABLE_DELETE_MARK, key),
        KIND_DELETE_MARK,
        place,
        &mark,
    );
    let (key, row) = draft.stamped(&stamp);
    MarkUnit::new(key, row)
}

fn memory_delete(key: &RowKey, place: Place, stamp: Stamp, by_retention: bool) -> MarkUnit {
    let (key, row) = memory_delete_row(key, place, stamp, Some(BS_ENTITY), by_retention);
    MarkUnit::new(key, row)
}

fn memory_delete_row(
    key: &RowKey,
    place: Place,
    stamp: Stamp,
    kind: Option<Name>,
    by_retention: bool,
) -> (RowKey, Row) {
    let mark = Mark::Deleted {
        at: stamp.when,
        by_retention,
        parts: vec![],
        kind,
    };
    Draft::of(mark_key_of(key), MEM_KIND_DELETE_MARK, place, &mark).stamped(&stamp)
}

fn deletion_history(delete: Stamp, seen: &[Stamp]) -> VersionsSeen {
    let stamps = [seen, std::slice::from_ref(&delete)].concat();
    let mut vector = history(&stamps);
    vector.deletes.insert(VersionId::of_stamp(&delete));
    vector
}

#[track_caller]
fn assert_memory_delete(view: &dyn View, key: &RowKey) {
    assert!(matches!(
        view.get(&mark_key_of(key)).and_then(|r| r.read::<Mark>()),
        Some(Mark::Deleted { .. })
    ));
}
