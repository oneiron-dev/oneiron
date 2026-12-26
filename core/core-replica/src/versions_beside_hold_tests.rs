//! Regression tests for the Neon HOLD findings in `core-replica` (Findings 3, 4, 5, 8, 9).

use crate::behind::{move_copy, take_replacement_with, units_for_peer};
use crate::bytes::{BytesBound, BytesHere};
use crate::holding::Carriage;
use crate::life::{BehindMove, BehindState};
use crate::merge::MergeRule;
use crate::receive::{Handed, Outcome, receive, receive_with_all_bytes};
use crate::tests::{Copy, Vault, id, mid, pack_kinds, world};
use crate::unit::{CarriedRow, CarriedUse, MarkUnit, Unit, mark_key_in};
use crate::versions_beside::{
    TABLE_VERSION_BESIDE, TABLE_VERSIONS_SEEN, VersionId, VersionsSeen, read_beside, read_seen,
    seen_draft, seen_key, version_beside_key, version_beside_row,
};
use crate::{KIND_DELETE_MARK, TABLE_DELETE_MARK, draft_in_form, words};
use core_base::register::{Name, Register, RegisterBuilder};

use core_memory::shapes::{
    KIND_DELETE_MARK as MEM_KIND_DELETE_MARK, KIND_ERASE_MARK, KIND_LINEAGE,
};
use core_memory::{
    Lineage, Mark, PresenceState, SealCause, SourceMark, entity_key, holders_key, lineage_key,
    lineage_of, mark_key_of,
};
use core_rows::memory::{
    ClaimId, EntityBody, EntityId, Holder, Holders, KIND_HOLDERS, TABLE_CLAIM, TABLE_ENTITY,
    TABLE_RECORD,
};
use core_rows::readers::Readers;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{
    Batch, BlobHash, Change, Draft, KindDecl, ReaderRule, Row, RowKey, Shape, Stamp, View,
};
use core_store::Store;
use std::collections::{BTreeMap, BTreeSet};

const BS_TASK: Name = Name::new("tasks.item");
const BS_NOTE: Name = Name::new("notes.both");
const BS_ENTITY: Name = Name::new("notes.entity_both");
const BS_CLAIM: Name = Name::new("notes.claim_both");

fn both_stand_kinds() -> Register<KindDecl> {
    let mut b = RegisterBuilder::new("kind");
    let lists: Vec<(&str, Vec<KindDecl>)> = vec![
        ("store", core_rows::store::kinds()),
        ("memory", core_memory::kinds()),
        ("replica", crate::notion::kinds()),
        ("vault", core_vault::kinds()),
        ("notes", {
            let mut ks = pack_kinds();
            ks.push(KindDecl::new(BS_NOTE, BS_NOTE, Shape::Table).both_stand());
            ks.push(
                KindDecl::new(BS_ENTITY, TABLE_ENTITY, Shape::Entity { document: None })
                    .read_by(ReaderRule::Holders)
                    .both_stand(),
            );
            ks.push(KindDecl::new(BS_CLAIM, TABLE_CLAIM, Shape::Claim).both_stand());
            ks
        }),
        (
            "tasks",
            vec![KindDecl::new(BS_TASK, BS_TASK, Shape::Table).both_stand()],
        ),
    ];
    for (owner, kinds) in lists {
        for k in kinds {
            b.declare(&Name::new(owner), k.name.clone(), k)
                .expect("a kind declared once");
        }
    }
    b.close()
}

fn copy_with_both_stand(name: &str) -> Copy {
    let (store, mut handle) = Store::open_in_memory();
    let kinds = both_stand_kinds();
    handle.set_kinds(&kinds).expect("kinds set");
    let mut copy = Copy {
        me: mid(name),
        store,
        handle,
        kinds,
        clock: 0,
    };
    copy.write(
        0,
        Batch::new().put(core_rows::store::storage_id_draft(
            id(&format!("storage of {name}")),
            world("w1"),
        )),
    );
    copy
}

fn stamp_of(machine: &str, who: &str, when: u64, basis: &str) -> Stamp {
    Stamp {
        who: id(who),
        when: Moment(when),
        basis: id(basis),
        machine: id(machine),
    }
}

fn handed_for<'a>(copy: &'a Copy, v: &'a Vault, from: core_machine::MachineId) -> Handed<'a> {
    Handed {
        this: copy.me,
        from,
        machines: &v.machines,
        this_carries: &v.carries[&copy.me],
        sender_carries: &v.carries[&from],
        kinds: &copy.kinds,
        under_hold: &v.under_hold,
        sweep_owed: false,
        protected: &v.protected,
        removed_through: &v.removed_through,
        pins: &v.pins,
        proves: crate::tests::proved_by_its_digest,
        catalogue_table: None,
        at: Moment(1_000_000),
    }
}

fn lineage_row(place: Place, stamp: Stamp, lin: &Lineage, readers: Option<Readers>) -> Row {
    Row::new(
        KIND_LINEAGE,
        place,
        stamp,
        postcard::to_allocvec(lin).expect("lineage encodes"),
    )
    .with_readers(readers)
}

fn holders_row(place: Place, stamp: Stamp, named: Vec<Holder>) -> Row {
    Row::new(
        KIND_HOLDERS,
        place,
        stamp,
        postcard::to_allocvec(&Holders { named }).expect("holders encode"),
    )
}

/// Finding 3: an arriving `Mark::Deleted` (`TABLE_MARK`) for an already-erased `BothStand` Entity
/// or a `BothStand` Claim whose owning Entity was erased must never write `replica.version_beside`,
/// lineage, holders, blobs, or `replica.versions_seen` back into the erased store.
#[test]
fn erased_both_stand_entity_and_claim_reject_arriving_delete_mark_metadata() {
    let v = Vault::of(&["a", "b"]);
    let mut a = copy_with_both_stand("a");
    let w = world("w1");

    let eid = EntityId::of(&[b"erased-entity"]);
    let ekey = entity_key(eid);
    let cid = ClaimId::of(&[b"claim-on-erased-entity"]);
    let ckey = core_rows::memory::claim_key(eid, cid);

    // A holds `Mark::Erased` on the Entity (note: Claim has no mark of its own, only its owning
    // Entity is erased -> caught by `admit_way_in`).
    let erase_mark = Mark::Erased {
        at: Moment(50),
        case: ekey.clone(),
        stage: PresenceState::ErasedCompleteOnMachine,
        detail: None,
        kind: Some(BS_ENTITY),
    };
    a.write(
        50,
        Batch::new().put(Draft::of(
            mark_key_of(&ekey),
            KIND_ERASE_MARK,
            w,
            &erase_mark,
        )),
    );

    // 1. Arriving `Mark::Deleted` for the erased Entity carrying `version_beside`, lineage,
    //    holders, `versions_seen`, and a `beside_uses` blob reference.
    let ent_row = Row::new(
        BS_ENTITY,
        w,
        stamp_of("b", "b", 10, "act-ent"),
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "ghost")).unwrap(),
    );
    let (evb_key, evb_outer) = version_beside_row(&ekey, &ent_row);
    let elin = lineage_row(w, ent_row.stamp, &Lineage::default(), None);
    let ehol = holders_row(w, ent_row.stamp, vec![Holder::Person(id("b"))]);
    let mut evs = VersionsSeen::default();
    evs.record(id("b"), Moment(10));
    let del_id = VersionId {
        machine: id("b"),
        moment: Moment(20),
    };
    evs.record(del_id.machine, del_id.moment);
    evs.deletes.insert(del_id);
    let eseen_d = seen_draft(&ekey, w, &evs);
    let eseen_row = Row::new(
        eseen_d.kind,
        eseen_d.place,
        stamp_of("b", "b", 20, "act-del"),
        eseen_d.body,
    );
    let ent_del_mark = Row::new(
        MEM_KIND_DELETE_MARK,
        w,
        stamp_of("b", "b", 20, "act-del"),
        postcard::to_allocvec(&Mark::Deleted {
            at: Moment(20),
            by_retention: false,
            parts: Vec::new(),
            kind: Some(BS_ENTITY),
        })
        .unwrap(),
    );
    let ent_unit = Unit::DeleteMark(
        MarkUnit::with_beside(
            mark_key_of(&ekey),
            ent_del_mark,
            vec![
                (evb_key.clone(), evb_outer),
                (lineage_key(&evb_key), elin),
                (holders_key(&evb_key), ehol),
                (seen_key(&ekey), eseen_row),
            ],
        )
        .using_beside(vec![(
            evb_key.clone(),
            vec![CarriedUse {
                hash: BlobHash::of(b"erased-ghost-blob"),
                len: 17,
            }],
        )]),
    );

    let view = a.view();
    let h = handed_for(&a, &v, mid("b"));
    let bound = BytesBound {
        max_bytes: 1_000_000,
        setting: &Name::new("test.bound"),
    };
    let received = receive_with_all_bytes(
        &view,
        &ent_unit,
        &h,
        &BytesHere {
            used: &[],
            gathered: &[],
        },
        &BTreeMap::new(),
        bound,
    )
    .expect("erased entity ignores stale delete mark cleanly");
    assert_eq!(received.taken.outcome, Outcome::Unchanged);
    assert!(
        received.taken.is_empty(),
        "must write nothing for erased entity"
    );
    assert!(
        received.lacking.is_empty(),
        "must not request blobs for erased entity"
    );

    // 2. Arriving `Mark::Deleted` for a `BothStand` Claim whose owning Entity is erased.
    let clm_row = Row::new(
        BS_CLAIM,
        w,
        stamp_of("b", "b", 12, "act-clm"),
        b"ghost-claim".to_vec(),
    );
    let (cvb_key, cvb_outer) = version_beside_row(&ckey, &clm_row);
    let mut cvs = VersionsSeen::default();
    cvs.record(id("b"), Moment(12));
    cvs.record(id("b"), Moment(22));
    cvs.deletes.insert(VersionId {
        machine: id("b"),
        moment: Moment(22),
    });
    let cseen_d = seen_draft(&ckey, w, &cvs);
    let cseen_row = Row::new(
        cseen_d.kind,
        cseen_d.place,
        stamp_of("b", "b", 22, "act-cdel"),
        cseen_d.body,
    );
    let clm_del_mark = Row::new(
        MEM_KIND_DELETE_MARK,
        w,
        stamp_of("b", "b", 22, "act-cdel"),
        postcard::to_allocvec(&Mark::Deleted {
            at: Moment(22),
            by_retention: false,
            parts: Vec::new(),
            kind: Some(BS_CLAIM),
        })
        .unwrap(),
    );
    let clm_unit = Unit::DeleteMark(MarkUnit::with_beside(
        mark_key_of(&ckey),
        clm_del_mark,
        vec![(cvb_key, cvb_outer), (seen_key(&ckey), cseen_row)],
    ));
    let taken_clm = receive(&view, &clm_unit, &h)
        .expect("claim whose owning entity is erased ignores delete mark cleanly");
    assert_eq!(taken_clm.outcome, Outcome::Unchanged);
    assert!(taken_clm.is_empty());
    assert!(a.view().scan(&TABLE_VERSION_BESIDE, b"").is_empty());
    assert!(a.view().scan(&TABLE_VERSIONS_SEEN, b"").is_empty());
}

/// Finding 4: validate every `TABLE_HOLDERS` companion through `holders_as_memory_made` in BOTH
/// `take_both_stand_delete_mark` and `take_both_stand_row` (including source holders lists of
/// `version_beside` lineages), land valid on-the-way source holders lists on delete marks, and
/// enforce `Stands::Same` when `local_live_id == Some(arr_main_id)`.
#[test]
fn both_stand_arrival_validates_all_holders_and_lands_delete_mark_source_holders() {
    let v = Vault::of(&["a", "b"]);
    let mut a = copy_with_both_stand("a");
    let w = world("w1");

    let eid = EntityId::of(&[b"held-bs-entity"]);
    let ekey = entity_key(eid);
    let src_key = RowKey::by_id(TABLE_RECORD, id("held-source-rec"));

    let v1_stamp = stamp_of("b", "writer-b", 10, "act-v1");
    let v1_row = Row::new(
        BS_ENTITY,
        w,
        v1_stamp,
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "v1")).unwrap(),
    );
    let (vb_key, vb_outer) = version_beside_row(&ekey, &v1_row);
    let mut vb_lin = Lineage::default();
    vb_lin.written_from.insert(src_key.clone());
    vb_lin.sources.insert(src_key.clone(), SourceMark::Unknown);
    let vb_lin_row = lineage_row(w, v1_stamp, &vb_lin, None);

    let mut vs_del = VersionsSeen::default();
    vs_del.record(id("b"), Moment(10));
    vs_del.record(id("b"), Moment(20));
    vs_del.deletes.insert(VersionId {
        machine: id("b"),
        moment: Moment(20),
    });
    let seen_d = seen_draft(&ekey, w, &vs_del);
    let seen_row = Row::new(
        seen_d.kind,
        seen_d.place,
        stamp_of("b", "writer-b", 20, "act-del"),
        seen_d.body,
    );
    let del_mark = Row::new(
        MEM_KIND_DELETE_MARK,
        w,
        stamp_of("b", "writer-b", 20, "act-del"),
        postcard::to_allocvec(&Mark::Deleted {
            at: Moment(20),
            by_retention: false,
            parts: Vec::new(),
            kind: Some(BS_ENTITY),
        })
        .unwrap(),
    );

    // 4a. Forged `version_beside` holders list on `DeleteMark` (names attacker != stamp.who) MUST be refused.
    let forged_vb_holders = holders_row(
        w,
        v1_stamp,
        vec![
            Holder::Person(id("writer-b")),
            Holder::Person(id("attacker")),
        ],
    );
    let bad_dm_own = Unit::DeleteMark(MarkUnit::with_beside(
        mark_key_of(&ekey),
        del_mark.clone(),
        vec![
            (vb_key.clone(), vb_outer.clone()),
            (holders_key(&vb_key), forged_vb_holders),
            (seen_key(&ekey), seen_row.clone()),
        ],
    ));
    let err = a.take(&v, mid("b"), &bad_dm_own).unwrap_err();
    assert_eq!(err.word, words::HOLDERS_NOT_AS_MEMORY_MADE);

    // 4b. Forged source holders list of a `version_beside` lineage MUST be refused on BOTH
    //     `DeleteMark` AND `Row`!
    let forged_src_holders = holders_row(
        w,
        stamp_of("b", "src-writer", 5, "act-src"),
        vec![
            Holder::Person(id("src-writer")),
            Holder::Person(id("attacker")),
        ],
    );
    let bad_dm_src = Unit::DeleteMark(MarkUnit::with_beside(
        mark_key_of(&ekey),
        del_mark.clone(),
        vec![
            (vb_key.clone(), vb_outer.clone()),
            (lineage_key(&vb_key), vb_lin_row.clone()),
            (holders_key(&src_key), forged_src_holders.clone()),
            (seen_key(&ekey), seen_row.clone()),
        ],
    ));
    let err = a.take(&v, mid("b"), &bad_dm_src).unwrap_err();
    assert_eq!(err.word, words::HOLDERS_NOT_AS_MEMORY_MADE);

    let main_stamp = stamp_of("b", "writer-b", 30, "act-main");
    let main_row = Row::new(
        BS_ENTITY,
        w,
        main_stamp,
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "main")).unwrap(),
    );
    let bad_row_src = Unit::Row(CarriedRow::new(
        ekey.clone(),
        main_row,
        MergeRule::BothStand,
        vec![
            (vb_key.clone(), vb_outer.clone()),
            (lineage_key(&vb_key), vb_lin_row.clone()),
            (holders_key(&src_key), forged_src_holders),
        ],
    ));
    let err = a.take(&v, mid("b"), &bad_row_src).unwrap_err();
    assert_eq!(err.word, words::HOLDERS_NOT_AS_MEMORY_MADE);

    // 4c. Valid on-the-way source holders list on `DeleteMark` MUST land via `take_list_on_the_way`.
    let valid_src_holders = holders_row(
        w,
        stamp_of("b", "src-writer", 5, "act-src"),
        vec![Holder::Person(id("src-writer"))],
    );
    let valid_vb_holders = holders_row(w, v1_stamp, vec![Holder::Person(id("writer-b"))]);
    let good_dm = Unit::DeleteMark(MarkUnit::with_beside(
        mark_key_of(&ekey),
        del_mark,
        vec![
            (vb_key.clone(), vb_outer),
            (lineage_key(&vb_key), vb_lin_row),
            (holders_key(&vb_key), valid_vb_holders),
            (holders_key(&src_key), valid_src_holders.clone()),
            (seen_key(&ekey), seen_row),
        ],
    ));
    let (outcome, _) = a
        .take(&v, mid("b"), &good_dm)
        .expect("valid delete mark with source holders must land");
    assert_eq!(outcome, Outcome::Applied);
    assert_eq!(
        a.view().get(&holders_key(&src_key)),
        Some(valid_src_holders),
        "valid on-the-way source holders list must land from BothStand delete mark"
    );

    // 4d. `take_both_stand_row` must pass `Stands::Same` when `local_live_id == Some(arr_main_id)`
    //     so a later mutated holders list for the SAME write is refused.
    let e2_key = entity_key(EntityId::of(&[b"held-same-write"]));
    let same_stamp = stamp_of("b", "writer-b", 40, "act-same");
    let same_row = Row::new(
        BS_ENTITY,
        w,
        same_stamp,
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "same")).unwrap(),
    );
    let orig_holders = holders_row(w, same_stamp, vec![Holder::Person(id("writer-b"))]);
    let first_unit = Unit::Row(CarriedRow::new(
        e2_key.clone(),
        same_row.clone(),
        MergeRule::BothStand,
        vec![(holders_key(&e2_key), orig_holders)],
    ));
    a.take(&v, mid("b"), &first_unit)
        .expect("first arrival lands");

    let mutated_holders = holders_row(w, stamp_of("b", "writer-b", 45, "act-mut"), Vec::new());
    let mutated_unit = Unit::Row(CarriedRow::new(
        e2_key.clone(),
        same_row,
        MergeRule::BothStand,
        vec![(holders_key(&e2_key), mutated_holders)],
    ));
    let err = a.take(&v, mid("b"), &mutated_unit).unwrap_err();
    assert_eq!(
        err.word,
        words::HOLDERS_NOT_AS_MEMORY_MADE,
        "mutated later holders list for same BothStand write must be refused under Stands::Same"
    );
}

/// Finding 5: `replacement_taken` must merge `BothStand` rows atomically regardless of table sort
/// order (`tasks.item` sorts AFTER `replica.versions_seen`), unconditionally overwrite stale
/// `old_sk` even when `old_sk.stamp > new.stamp`, and never write back superseded `version_beside`
/// keys from `fresh`.
#[test]
fn replacement_taken_merges_both_stand_regardless_of_table_order_stamps_and_superseded_beside() {
    let v = Vault::of(&["a", "b", "c"]);
    let mut b = copy_with_both_stand("b");
    let w = world("w1");

    // "tasks.item" sorts strictly AFTER "replica.versions_seen" and "replica.version_beside"!
    let key = RowKey::new(BS_TASK, b"task-1".to_vec());
    assert!(key > seen_key(&key));

    // Local copy B has an unsent write `v_b` (moment 30) and a `versions_seen` row `old_sk` stamped
    // at moment 50 (`old_sk.stamp > new.stamp`) that ALREADY saw and superseded C's version (C, 10).
    let v_b_stamp = stamp_of("b", "b", 30, "act-b");
    let v_b = Row::new(BS_TASK, w, v_b_stamp, b"local-b".to_vec());
    let mut local_vs = VersionsSeen::default();
    local_vs.record(id("b"), Moment(30));
    local_vs.record(id("c"), Moment(10));
    let old_sk_d = seen_draft(&key, w, &local_vs);
    b.handle
        .apply(Change::from_batch(
            Batch::new().put(Draft::new(key.clone(), BS_TASK, w, b"local-b".to_vec())),
            &v_b_stamp,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new().put(old_sk_d),
            &stamp_of("b", "b", 50, "act-old-sk"),
        ))
        .unwrap();
    let fill = move_copy(
        &b.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    b.write(51, fill);
    let behind = move_copy(
        &b.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    b.write(52, behind);

    // Home machine A sends a fresh state with:
    // - `v_a` at moment 20 (stamp < `old_sk.stamp`!)
    // - `v_c` at moment 10 in `version_beside` (SUPERSEDED by local's `old_sk`!)
    // - `fresh_sk` covering `(A, 20)` and `(C, 10)`
    let v_a = Row::new(
        BS_TASK,
        w,
        stamp_of("a", "a", 20, "act-a"),
        b"home-a".to_vec(),
    );
    let v_c = Row::new(
        BS_TASK,
        w,
        stamp_of("c", "c", 10, "act-c"),
        b"old-c".to_vec(),
    );
    let (vb_c_key, vb_c_outer) = version_beside_row(&key, &v_c);
    let mut fresh_vs = VersionsSeen::default();
    fresh_vs.record(id("a"), Moment(20));
    fresh_vs.record(id("c"), Moment(10));
    let fresh_sk_d = seen_draft(&key, w, &fresh_vs);
    let fresh_sk_row = Row::new(
        fresh_sk_d.kind,
        fresh_sk_d.place,
        stamp_of("a", "a", 20, "act-a"),
        fresh_sk_d.body,
    );
    let fresh_units = vec![Unit::Row(CarriedRow::new(
        key.clone(),
        v_a.clone(),
        MergeRule::BothStand,
        vec![
            (vb_c_key.clone(), vb_c_outer),
            (seen_key(&key), fresh_sk_row),
        ],
    ))];

    let unsent = BTreeSet::from([key.clone(), seen_key(&key)]);
    let taken = take_replacement_with(
        &b.view(),
        &b.kinds,
        &BTreeMap::new(),
        mid("a"),
        &v.carries[&mid("b")],
        &fresh_units,
        &unsent,
    )
    .expect("replacement succeeds");
    b.handle
        .apply(taken.into_change(&b.stamp(60)))
        .expect("replacement applies");

    let after = b.view();
    assert_eq!(
        after.get(&key),
        Some(v_b),
        "later local unsent version stands at key"
    );
    let beside = read_beside(&after, &key);
    let beside_ids: BTreeSet<VersionId> = beside.iter().map(|(_, vid, _)| *vid).collect();
    assert_eq!(
        beside_ids,
        BTreeSet::from([VersionId::of_row(&v_a)]),
        "home version stands beside and superseded v_c must NOT be written back: {beside_ids:?}"
    );
    assert!(
        after.get(&vb_c_key).is_none(),
        "superseded fresh version_beside key must never land"
    );
    let merged_vs = read_seen(&after, &key).expect("merged versions_seen must stand");
    assert_eq!(merged_vs.seen.get(&id("a")), Some(&Moment(20)));
    assert_eq!(merged_vs.seen.get(&id("b")), Some(&Moment(30)));
    assert_eq!(merged_vs.seen.get(&id("c")), Some(&Moment(10)));
}

/// Finding 8: `both_stand_with` must never leak an unadmitted `Place` or `Stamp` from
/// `snapshot.get(&sk)` into outgoing `versions_seen` companions.
#[test]
fn both_stand_with_never_leaks_unadmitted_place_or_stamp_in_versions_seen() {
    let mut v = Vault::of(&["a", "b"]);
    let w = world("w-shared");
    let place_shared = Place {
        world: w.world,
        facet: Axis::One(id("facet-shared")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let place_secret = Place {
        world: w.world,
        facet: Axis::One(id("facet-secret")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    v.carries.insert(mid("b"), Carriage::at(&[place_shared]));

    let mut a = copy_with_both_stand("a");
    let key = RowKey::new(BS_NOTE, b"meta-leak".to_vec());

    let secret_stamp = stamp_of("a", "secret-user", 30, "act-secret");
    let shared_stamp_1 = stamp_of("a", "shared-user", 10, "act-sh1");
    let shared_stamp_2 = stamp_of("b", "shared-user", 15, "act-sh2");
    let secret_row = Row::new(BS_NOTE, place_secret, secret_stamp, b"secret".to_vec());
    let shared_row_1 = Row::new(BS_NOTE, place_shared, shared_stamp_1, b"shared-1".to_vec());
    let shared_row_2 = Row::new(BS_NOTE, place_shared, shared_stamp_2, b"shared-2".to_vec());

    let (vb1_key, vb1_outer) = version_beside_row(&key, &shared_row_1);
    let (vb2_key, vb2_outer) = version_beside_row(&key, &shared_row_2);
    let mut full_vs = VersionsSeen::default();
    full_vs.record(id("a"), Moment(30));
    full_vs.record(id("b"), Moment(15));
    let sk_draft = seen_draft(&key, place_secret, &full_vs);

    a.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    key.clone(),
                    BS_NOTE,
                    place_secret,
                    secret_row.body.clone(),
                ))
                .put(sk_draft),
            &secret_stamp,
        ))
        .unwrap();
    a.handle
        .apply(Change::from_batch(
            Batch::new().put(Draft::new(
                vb1_key,
                vb1_outer.kind,
                vb1_outer.place,
                vb1_outer.body,
            )),
            &shared_stamp_1,
        ))
        .unwrap();
    a.handle
        .apply(Change::from_batch(
            Batch::new().put(Draft::new(
                vb2_key,
                vb2_outer.kind,
                vb2_outer.place,
                vb2_outer.body,
            )),
            &shared_stamp_2,
        ))
        .unwrap();

    // 1. Promoted `Unit::Row` path: `versions_seen` must use admitted `place_shared` and `shared_stamp_2`.
    let units = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    let row_unit = units
        .iter()
        .find_map(|u| match u {
            Unit::Row(c) if c.key == key => Some(c),
            _ => None,
        })
        .expect("admitted promoted unit sent to B");
    let sent_sk = row_unit
        .with
        .iter()
        .find_map(|(k, r)| (k.table == TABLE_VERSIONS_SEEN).then_some(r))
        .expect("non-implicit versions_seen sent to B");
    assert_eq!(sent_sk.place, place_shared);
    assert_ne!(sent_sk.place, place_secret);
    assert_eq!(sent_sk.stamp, shared_stamp_2);
    assert_ne!(sent_sk.stamp, secret_stamp);

    // 2. `Unit::DeleteMark` path: mark lives at world `w` (admitted by world), while stored `sk`
    //    sits at `place_secret` (unadmitted!) with `secret_stamp`.
    let key2 = RowKey::new(BS_NOTE, b"meta-leak-del".to_vec());
    let (vb_d_key, vb_d_outer) = version_beside_row(&key2, &shared_row_1);
    let del_stamp = stamp_of("a", "del-user", 40, "act-del");
    let mut del_vs = VersionsSeen::default();
    del_vs.record(id("a"), Moment(40));
    del_vs.deletes.insert(VersionId::of_stamp(&del_stamp));
    let del_mark_d = draft_in_form(
        mark_key_in(TABLE_DELETE_MARK, &key2),
        KIND_DELETE_MARK,
        w,
        &crate::merge::DeleteMark {
            at: Moment(40),
            by_stamp: true,
        },
    );
    a.handle
        .apply(Change::from_batch(Batch::new().put(del_mark_d), &del_stamp))
        .unwrap();
    a.handle
        .apply(Change::from_batch(
            Batch::new().put(Draft::new(
                vb_d_key,
                vb_d_outer.kind,
                vb_d_outer.place,
                vb_d_outer.body,
            )),
            &shared_stamp_1,
        ))
        .unwrap();
    a.handle
        .apply(Change::from_batch(
            Batch::new().put(seen_draft(&key2, place_secret, &del_vs)),
            &secret_stamp,
        ))
        .unwrap();

    let units2 = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    let dm_unit = units2
        .iter()
        .find_map(|u| match u {
            Unit::DeleteMark(m) if m.key == mark_key_in(TABLE_DELETE_MARK, &key2) => Some(m),
            _ => None,
        })
        .expect("delete mark sent to B");
    let dm_sk = dm_unit
        .with
        .iter()
        .find_map(|(k, r)| (k.table == TABLE_VERSIONS_SEEN).then_some(r))
        .expect("versions_seen sent with delete mark");
    assert_eq!(dm_sk.place, w);
    assert_ne!(dm_sk.place, place_secret);
    assert_eq!(dm_sk.stamp, del_stamp);
    assert_ne!(dm_sk.stamp, secret_stamp);
}

/// Finding 9:
/// - Independent arriving version `v_B` replacing local `v_A` at `c.key` (while `v_A` moves to
///   `version_beside`) must NOT inherit `v_A`'s lineage seal, sources, or readers floor.
/// - Migrating a version `v` between `c.key` and `version_beside` (in either direction, and in
///   `take_both_stand_delete_mark`) while `v` is also in `arriving` must compute `Stands::Same`
///   and apply arriving lineage seals/updates.
#[test]
fn both_stand_lineage_isolates_independent_versions_and_applies_migrated_seals() {
    let v = Vault::of(&["a", "b"]);
    let w = world("w1");
    let src_secret = RowKey::by_id(TABLE_RECORD, id("secret-source"));

    // --- 9a. Independent v_B replaces sealed v_A at c.key: ZERO seal/readers contamination! ---
    let mut copy_a = copy_with_both_stand("a");
    let key = RowKey::new(BS_NOTE, b"iso-1".to_vec());
    let va_stamp = stamp_of("a", "a", 10, "act-va");
    let va_row = Row::new(BS_NOTE, w, va_stamp, b"version-a".to_vec());
    let mut sealed_la = Lineage::default();
    sealed_la.written_from.insert(src_secret.clone());
    sealed_la
        .sources
        .insert(src_secret.clone(), SourceMark::Unknown);
    sealed_la.sealed = Some(SealCause::SourceRedacted);
    let restricted_readers = Some(Readers::named([id("only-alice")]));

    copy_a
        .handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(key.clone(), BS_NOTE, w, va_row.body.clone()))
                .put(
                    Draft::of(lineage_key(&key), KIND_LINEAGE, w, &sealed_la)
                        .with_readers(restricted_readers.clone()),
                ),
            &va_stamp,
        ))
        .unwrap();

    let vb_stamp = stamp_of("b", "b", 20, "act-vb");
    let vb_row = Row::new(BS_NOTE, w, vb_stamp, b"version-b-independent".to_vec());
    let clean_lb = Lineage::default();
    let lb_row = lineage_row(w, vb_stamp, &clean_lb, None);
    let unit_vb = Unit::Row(CarriedRow::new(
        key.clone(),
        vb_row.clone(),
        MergeRule::BothStand,
        vec![(lineage_key(&key), lb_row)],
    ));
    copy_a.take(&v, mid("b"), &unit_vb).expect("v_B arrives");

    let snap = copy_a.view();
    assert_eq!(snap.get(&key), Some(vb_row.clone()));
    let live_lin_row = snap
        .get(&lineage_key(&key))
        .expect("v_B keeps its own lineage");
    let live_lin = live_lin_row.read::<Lineage>().unwrap();
    assert_eq!(
        live_lin.sealed, None,
        "independent v_B must NOT inherit v_A's seal"
    );
    assert!(
        live_lin.sources.is_empty(),
        "independent v_B must NOT inherit v_A's sources"
    );
    assert_eq!(
        live_lin_row.readers, None,
        "independent v_B must NOT inherit v_A's readers floor"
    );

    let va_beside_key = version_beside_key(&key, VersionId::of_row(&va_row));
    let moved_la_row = snap
        .get(&lineage_key(&va_beside_key))
        .expect("v_A's lineage migrated to version_beside");
    assert_eq!(
        moved_la_row.read::<Lineage>().unwrap().sealed,
        Some(SealCause::SourceRedacted)
    );
    assert_eq!(moved_la_row.readers, restricted_readers);

    // --- 9b. Migrating v_A from c.key -> version_beside while arriving with a new seal ---
    let mut copy_b = copy_with_both_stand("b");
    let unsealed_la = Lineage {
        written_from: BTreeSet::from([src_secret.clone()]),
        sources: BTreeMap::from([(src_secret, SourceMark::Unknown)]),
        sealed: None,
        kept_levels: BTreeMap::new(),
    };
    copy_b
        .handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(key.clone(), BS_NOTE, w, va_row.body.clone()))
                .put(Draft::of(lineage_key(&key), KIND_LINEAGE, w, &unsealed_la)),
            &va_stamp,
        ))
        .unwrap();

    let (va_vb_key, va_vb_outer) = version_beside_row(&key, &va_row);
    let mut vs_both = VersionsSeen::default();
    vs_both.record(id("a"), Moment(10));
    vs_both.record(id("b"), Moment(20));
    let sk_d = seen_draft(&key, w, &vs_both);
    let sk_row = Row::new(sk_d.kind, sk_d.place, vb_stamp, sk_d.body);
    let sealed_la_row = lineage_row(w, stamp_of("a", "a", 15, "act-seal"), &sealed_la, None);
    let unit_migrate_down = Unit::Row(CarriedRow::new(
        key.clone(),
        vb_row,
        MergeRule::BothStand,
        vec![
            (va_vb_key.clone(), va_vb_outer.clone()),
            (lineage_key(&va_vb_key), sealed_la_row.clone()),
            (seen_key(&key), sk_row),
        ],
    ));
    copy_b
        .take(&v, mid("a"), &unit_migrate_down)
        .expect("migrate down applies");
    assert_eq!(
        lineage_of(&copy_b.view(), &va_vb_key).and_then(|l| l.sealed),
        Some(SealCause::SourceRedacted),
        "arriving seal MUST apply when v_A migrates c.key -> version_beside"
    );

    // --- 9c. Migrating v_A from version_beside -> c.key while arriving with a new seal ---
    let mut copy_c = copy_with_both_stand("b");
    let vc_stamp = stamp_of("b", "b", 25, "act-vc");
    let mut vs_ac = VersionsSeen::default();
    vs_ac.record(id("a"), Moment(10));
    vs_ac.record(id("b"), Moment(25));
    copy_c
        .handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(key.clone(), BS_NOTE, w, b"temp-c".to_vec()))
                .put(seen_draft(&key, w, &vs_ac)),
            &vc_stamp,
        ))
        .unwrap();
    copy_c
        .handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    va_vb_key.clone(),
                    va_vb_outer.kind.clone(),
                    va_vb_outer.place,
                    va_vb_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&va_vb_key),
                    KIND_LINEAGE,
                    w,
                    &unsealed_la,
                )),
            &va_stamp,
        ))
        .unwrap();
    let mut vs_settled = VersionsSeen::default();
    vs_settled.record(id("a"), Moment(10));
    vs_settled.record(id("b"), Moment(25));
    let sk_s_d = seen_draft(&key, w, &vs_settled);
    let sk_s_row = Row::new(
        sk_s_d.kind,
        sk_s_d.place,
        stamp_of("a", "a", 30, "act-s"),
        sk_s_d.body,
    );
    let unit_migrate_up = Unit::Row(CarriedRow::new(
        key.clone(),
        va_row.clone(),
        MergeRule::BothStand,
        vec![
            (lineage_key(&key), sealed_la_row.clone()),
            (seen_key(&key), sk_s_row),
        ],
    ));
    copy_c
        .take(&v, mid("a"), &unit_migrate_up)
        .expect("migrate up applies");
    assert_eq!(copy_c.view().get(&key), Some(va_row.clone()));
    assert_eq!(
        lineage_of(&copy_c.view(), &key).and_then(|l| l.sealed),
        Some(SealCause::SourceRedacted),
        "arriving seal MUST apply when v_A migrates version_beside -> c.key"
    );

    // --- 9d. Migrating v_A from marked -> version_beside in `take_both_stand_delete_mark` ---
    let mut copy_d = copy_with_both_stand("b");
    copy_d
        .handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(key.clone(), BS_NOTE, w, va_row.body.clone()))
                .put(Draft::of(lineage_key(&key), KIND_LINEAGE, w, &unsealed_la)),
            &va_stamp,
        ))
        .unwrap();
    let del_stamp = stamp_of("a", "a", 35, "act-dm");
    let del_mark_d = draft_in_form(
        mark_key_in(TABLE_DELETE_MARK, &key),
        KIND_DELETE_MARK,
        w,
        &crate::merge::DeleteMark {
            at: Moment(35),
            by_stamp: true,
        },
    );
    let del_mark_row = Row::new(
        del_mark_d.kind,
        del_mark_d.place,
        del_stamp,
        del_mark_d.body,
    );
    let mut vs_dm = VersionsSeen::default();
    vs_dm.record(id("a"), Moment(10));
    vs_dm.record(id("a"), Moment(35));
    vs_dm.deletes.insert(VersionId::of_stamp(&del_stamp));
    let dm_sk_d = seen_draft(&key, w, &vs_dm);
    let dm_sk_row = Row::new(dm_sk_d.kind, dm_sk_d.place, del_stamp, dm_sk_d.body);
    let dm_unit = Unit::DeleteMark(MarkUnit::with_beside(
        mark_key_in(TABLE_DELETE_MARK, &key),
        del_mark_row,
        vec![
            (va_vb_key.clone(), va_vb_outer),
            (lineage_key(&va_vb_key), sealed_la_row),
            (seen_key(&key), dm_sk_row),
        ],
    ));
    copy_d
        .take(&v, mid("a"), &dm_unit)
        .expect("delete mark migration applies");
    assert_eq!(
        lineage_of(&copy_d.view(), &va_vb_key).and_then(|l| l.sealed),
        Some(SealCause::SourceRedacted),
        "arriving seal MUST apply when v_A migrates marked -> version_beside on delete mark"
    );
}

/// Finding 3 (SECURITY): `replacement_taken` must isolate and migrate `lineage_key` and
/// `holders_key` per surviving `BothStand` version in both winner directions, when the winner has
/// no companions, and when `winner.is_none()` (deleted-with-beside) — never stripping seals or
/// swapping holders lists across concurrent versions.
#[test]
fn replacement_taken_isolates_and_migrates_both_stand_lineage_and_holders() {
    use core_memory::Body;

    let v = Vault::of(&["a", "b"]);
    let mut b = copy_with_both_stand("b");
    let w = world("w1");

    let secret_src = RowKey::by_id(TABLE_RECORD, id("secret-repl-src"));
    let sealed_lin = Lineage {
        written_from: BTreeSet::from([secret_src.clone()]),
        sources: BTreeMap::from([(secret_src, SourceMark::Unknown)]),
        sealed: Some(SealCause::SourceRedacted),
        kept_levels: BTreeMap::new(),
    };
    let sealed_readers = Some(Readers::named([id("alice")]));
    let unsealed_lin = Lineage::default();
    let holders_alice = Holders {
        named: vec![Holder::Person(id("alice"))],
    };
    let holders_bob = Holders {
        named: vec![Holder::Person(id("bob"))],
    };

    // Use BS_TASK ("tasks.item"), which also sorts after "replica.*"!
    let k_local_wins = RowKey::new(BS_TASK, b"repl-local-wins".to_vec());
    let k_home_wins = RowKey::new(BS_TASK, b"repl-home-wins".to_vec());
    let k_bare_wins = RowKey::new(BS_TASK, b"repl-bare-wins".to_vec());
    let k_deleted = RowKey::new(BS_TASK, b"repl-deleted-beside".to_vec());

    // Local copy B holds unsent sealed writes by alice for all four keys.
    let s_b30 = stamp_of("b", "alice", 30, "act-b-30");
    let s_b10 = stamp_of("b", "alice", 10, "act-b-10");
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    k_local_wins.clone(),
                    BS_TASK,
                    w,
                    b"local-sealed-win".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&k_local_wins), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&k_local_wins),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                ))
                .put(Draft::new(
                    k_deleted.clone(),
                    BS_TASK,
                    w,
                    b"local-sealed-beside-del".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&k_deleted), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&k_deleted),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                )),
            &s_b30,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    k_home_wins.clone(),
                    BS_TASK,
                    w,
                    b"local-sealed-lose".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&k_home_wins), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&k_home_wins),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                ))
                .put(Draft::new(
                    k_bare_wins.clone(),
                    BS_TASK,
                    w,
                    b"local-sealed-lose-bare".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&k_bare_wins), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&k_bare_wins),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                )),
            &s_b10,
        ))
        .unwrap();

    let fill = move_copy(
        &b.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    b.write(51, fill);
    let behind = move_copy(
        &b.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    b.write(52, behind);

    // Home A's fresh state:
    // 1. k_local_wins: home has earlier v_home (20) with unsealed lineage + bob holders stamped
    //    LATER (35 > 30) so an unisolated loop would clobber local's sealed companions!
    let vh_lw = Row::new(
        BS_TASK,
        w,
        stamp_of("a", "bob", 20, "act-a-lw"),
        b"home-unsealed-lose".to_vec(),
    );
    let u_local_wins = Unit::Row(CarriedRow::new(
        k_local_wins.clone(),
        vh_lw.clone(),
        MergeRule::BothStand,
        vec![
            (
                lineage_key(&k_local_wins),
                lineage_row(
                    w,
                    stamp_of("a", "bob", 35, "act-a-lw-l"),
                    &unsealed_lin,
                    None,
                ),
            ),
            (
                holders_key(&k_local_wins),
                holders_row(
                    w,
                    stamp_of("a", "bob", 35, "act-a-lw-h"),
                    vec![Holder::Person(id("bob"))],
                ),
            ),
        ],
    ));

    // 2. k_home_wins: home has later v_home (25 > 10) with unsealed lineage + bob holders.
    let vh_hw = Row::new(
        BS_TASK,
        w,
        stamp_of("a", "bob", 25, "act-a-hw"),
        b"home-unsealed-win".to_vec(),
    );
    let u_home_wins = Unit::Row(CarriedRow::new(
        k_home_wins.clone(),
        vh_hw.clone(),
        MergeRule::BothStand,
        vec![
            (
                lineage_key(&k_home_wins),
                lineage_row(w, vh_hw.stamp, &unsealed_lin, None),
            ),
            (
                holders_key(&k_home_wins),
                holders_row(w, vh_hw.stamp, vec![Holder::Person(id("bob"))]),
            ),
        ],
    ));

    // 3. k_bare_wins: home has later v_home (25 > 10) with NO lineage and NO holders.
    let vh_bw = Row::new(
        BS_TASK,
        w,
        stamp_of("a", "bob", 25, "act-a-bw"),
        b"home-bare-win".to_vec(),
    );
    let u_bare_wins = Unit::Row(CarriedRow::new(
        k_bare_wins.clone(),
        vh_bw.clone(),
        MergeRule::BothStand,
        Vec::new(),
    ));

    // 4. k_deleted: home deleted at (a, 20) with versions_seen.deletes (winner.is_none(); local's
    //    unseen sealed write at (b, 30) moves to version_beside with its sealed companions!).
    let del_stamp = stamp_of("a", "bob", 20, "act-a-del");
    let del_mark_d = draft_in_form(
        mark_key_in(TABLE_DELETE_MARK, &k_deleted),
        KIND_DELETE_MARK,
        w,
        &crate::merge::DeleteMark {
            at: Moment(20),
            by_stamp: true,
        },
    );
    let del_mark_row = Row::new(
        del_mark_d.kind,
        del_mark_d.place,
        del_stamp,
        del_mark_d.body,
    );
    let mut del_vs = VersionsSeen::default();
    del_vs.record(id("a"), Moment(20));
    del_vs.deletes.insert(VersionId::of_stamp(&del_stamp));
    let del_sk_d = seen_draft(&k_deleted, w, &del_vs);
    let del_sk_row = Row::new(del_sk_d.kind, del_sk_d.place, del_stamp, del_sk_d.body);
    let u_deleted = Unit::DeleteMark(MarkUnit::with_beside(
        mark_key_in(TABLE_DELETE_MARK, &k_deleted),
        del_mark_row,
        vec![(seen_key(&k_deleted), del_sk_row)],
    ));

    let fresh_units = vec![u_local_wins, u_home_wins, u_bare_wins, u_deleted];
    let unsent = BTreeSet::from([
        k_local_wins.clone(),
        k_home_wins.clone(),
        k_bare_wins.clone(),
        k_deleted.clone(),
    ]);
    let taken = take_replacement_with(
        &b.view(),
        &b.kinds,
        &BTreeMap::new(),
        mid("a"),
        &v.carries[&mid("b")],
        &fresh_units,
        &unsent,
    )
    .expect("replacement succeeds");
    b.handle
        .apply(taken.into_change(&b.stamp(60)))
        .expect("replacement applies");

    let after = b.view();

    // 1. k_local_wins: local sealed version keeps its exact seal, readers, and alice holders;
    //    home version moved to vb_home keeps its unsealed lineage and bob holders.
    assert_eq!(after.get(&k_local_wins).unwrap().body, b"local-sealed-win");
    let lw_lin = after
        .get(&lineage_key(&k_local_wins))
        .expect("local winner keeps lineage");
    assert_eq!(lw_lin.read::<Lineage>(), Some(sealed_lin.clone()));
    assert_eq!(lw_lin.readers, sealed_readers);
    assert_eq!(
        after
            .get(&holders_key(&k_local_wins))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_alice.clone())
    );
    let vb_home = version_beside_key(&k_local_wins, VersionId::of_row(&vh_lw));
    assert!(after.get(&vb_home).is_some());
    let vb_home_lin = after
        .get(&lineage_key(&vb_home))
        .expect("vb_home keeps its unsealed lineage");
    assert_eq!(vb_home_lin.read::<Lineage>(), Some(unsealed_lin.clone()));
    assert_eq!(vb_home_lin.readers, None);
    assert_eq!(
        after
            .get(&holders_key(&vb_home))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_bob.clone())
    );

    // 2. k_home_wins: home winner gets its own unsealed lineage + bob holders;
    //    local sealed version moved to vb_local keeps its exact seal, readers, and alice holders.
    assert_eq!(after.get(&k_home_wins), Some(vh_hw));
    let hw_lin = after
        .get(&lineage_key(&k_home_wins))
        .expect("home winner keeps its unsealed lineage");
    assert_eq!(hw_lin.read::<Lineage>(), Some(unsealed_lin.clone()));
    assert_eq!(hw_lin.readers, None);
    assert_eq!(
        after
            .get(&holders_key(&k_home_wins))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_bob.clone())
    );
    let vb_local = version_beside_key(
        &k_home_wins,
        VersionId {
            machine: id("b"),
            moment: Moment(10),
        },
    );
    assert!(after.get(&vb_local).is_some());
    let vb_local_lin = after
        .get(&lineage_key(&vb_local))
        .expect("migrated local vb keeps its sealed lineage");
    assert_eq!(vb_local_lin.read::<Lineage>(), Some(sealed_lin.clone()));
    assert_eq!(vb_local_lin.readers, sealed_readers);
    assert_eq!(
        after
            .get(&holders_key(&vb_local))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_alice.clone())
    );

    // 3. k_bare_wins: bare home winner has NO lineage/holders at key;
    //    local sealed version migrated to vb_local_bare keeps its exact sealed lineage & holders.
    assert_eq!(after.get(&k_bare_wins), Some(vh_bw));
    assert!(
        after.get(&lineage_key(&k_bare_wins)).is_none(),
        "bare winner must not inherit stale lineage"
    );
    assert!(
        after.get(&holders_key(&k_bare_wins)).is_none(),
        "bare winner must not inherit stale holders"
    );
    let vb_local_bare = version_beside_key(
        &k_bare_wins,
        VersionId {
            machine: id("b"),
            moment: Moment(10),
        },
    );
    let vb_lb_lin = after
        .get(&lineage_key(&vb_local_bare))
        .expect("migrated local vb keeps its sealed lineage");
    assert_eq!(vb_lb_lin.read::<Lineage>(), Some(sealed_lin.clone()));
    assert_eq!(vb_lb_lin.readers, sealed_readers);
    assert_eq!(
        after
            .get(&holders_key(&vb_local_bare))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_alice.clone())
    );

    // 4. k_deleted (winner.is_none()): key, lineage_key(&key), holders_key(&key) all deleted;
    //    local sealed version migrated to vb_del keeps its exact sealed lineage & holders!
    assert!(
        after.get(&k_deleted).is_none(),
        "deleted key must not stand at key"
    );
    assert!(
        after.get(&lineage_key(&k_deleted)).is_none(),
        "deleted key must not leave stale lineage at key"
    );
    assert!(
        after.get(&holders_key(&k_deleted)).is_none(),
        "deleted key must not leave stale holders at key"
    );
    assert!(
        after
            .get(&mark_key_in(TABLE_DELETE_MARK, &k_deleted))
            .is_some(),
        "delete mark stands"
    );
    let vb_del = version_beside_key(
        &k_deleted,
        VersionId {
            machine: id("b"),
            moment: Moment(30),
        },
    );
    assert!(
        after.get(&vb_del).is_some(),
        "unseen local version stands beside delete"
    );
    let vb_del_lin = after
        .get(&lineage_key(&vb_del))
        .expect("migrated beside-delete version MUST keep its sealed lineage");
    assert_eq!(vb_del_lin.read::<Lineage>(), Some(sealed_lin));
    assert_eq!(vb_del_lin.readers, sealed_readers);
    assert_eq!(
        after
            .get(&holders_key(&vb_del))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_alice)
    );
    let del_merged_vs = read_seen(&after, &k_deleted).expect("versions_seen stands");
    assert_eq!(del_merged_vs.seen.get(&id("a")), Some(&Moment(20)));
    assert_eq!(del_merged_vs.seen.get(&id("b")), Some(&Moment(30)));
    assert!(
        del_merged_vs
            .deletes
            .contains(&VersionId::of_stamp(&del_stamp))
    );
}

/// Finding 4 (HOLD-3): `replacement_taken` must NOT exclude unsent `BothStand` rows from
/// `both_stand_unsent` when `fresh` holds `Mark::Deleted` (Entity/Claim at any timestamp) or
/// `TABLE_DELETE_MARK` (`when <= del_mark.at`) — migrating unseen local writes to `version_beside`
/// with sealed lineage/holders intact (or keeping settled-alive rows alive cleanly) and NEVER
/// routing them into unsealed `keep_conflict`.
#[test]
fn replacement_taken_handles_unsent_both_stand_against_entity_delete_and_older_plain_delete() {
    use core_memory::Body;

    let v = Vault::of(&["a", "b"]);
    let mut b = copy_with_both_stand("b");
    let w = world("w1");

    let secret_src = RowKey::by_id(TABLE_RECORD, id("h3-f4-secret-src"));
    let sealed_lin = Lineage {
        written_from: BTreeSet::from([secret_src.clone()]),
        sources: BTreeMap::from([(secret_src, SourceMark::Unknown)]),
        sealed: Some(SealCause::SourceRedacted),
        kept_levels: BTreeMap::new(),
    };
    let sealed_readers = Some(Readers::named([id("alice")]));
    let holders_alice = Holders {
        named: vec![Holder::Person(id("alice"))],
    };

    // (a) BothStand Entity where fresh holds Mark::Deleted at (a, 20) and local holds an unseen
    //     unsent sealed write at (b, 30).
    let k_ent_del = entity_key(EntityId::of(&[b"h3-f4-ent-deleted"]));
    let ent_del_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "local-sealed-ent")).unwrap();

    // (a2) BothStand Entity where local ALREADY observed fresh's stale Mark::Deleted at (a, 20)
    //      and settled back alive at (b, 35) (unsent, sealed).
    let k_ent_settled = entity_key(EntityId::of(&[b"h3-f4-ent-settled"]));
    let ent_settled_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "local-settled-alive-ent")).unwrap();
    let mut settled_vs = VersionsSeen::default();
    settled_vs.record(id("a"), Moment(20));
    settled_vs.record(id("b"), Moment(35));

    // (b) Plain-table BothStand row where fresh holds TABLE_DELETE_MARK at t=20 and local holds
    //     an unsent sealed write stamped when = 15 <= 20.
    let k_plain_older = RowKey::new(BS_TASK, b"h3-f4-plain-older-15".to_vec());

    let s_b30 = stamp_of("b", "alice", 30, "act-h3-f4-b30");
    let s_b35 = stamp_of("b", "alice", 35, "act-h3-f4-b35");
    let s_b15 = stamp_of("b", "alice", 15, "act-h3-f4-b15");

    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    k_ent_del.clone(),
                    BS_ENTITY,
                    w,
                    ent_del_body.clone(),
                ))
                .put(
                    Draft::of(lineage_key(&k_ent_del), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&k_ent_del),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                )),
            &s_b30,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    k_ent_settled.clone(),
                    BS_ENTITY,
                    w,
                    ent_settled_body.clone(),
                ))
                .put(
                    Draft::of(lineage_key(&k_ent_settled), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&k_ent_settled),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                ))
                .put(seen_draft(&k_ent_settled, w, &settled_vs)),
            &s_b35,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    k_plain_older.clone(),
                    BS_TASK,
                    w,
                    b"local-older-plain-15".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&k_plain_older), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&k_plain_older),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                )),
            &s_b15,
        ))
        .unwrap();

    let fill = move_copy(
        &b.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    b.write(51, fill);
    let behind = move_copy(
        &b.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    b.write(52, behind);

    // Home A's fresh state:
    let del_stamp = stamp_of("a", "bob", 20, "act-h3-f4-a20-del");
    let mut del_vs = VersionsSeen::default();
    del_vs.record(id("a"), Moment(20));
    del_vs.deletes.insert(VersionId::of_stamp(&del_stamp));

    let mk_entity_del_unit = |ekey: &RowKey| {
        let mem_mk = mark_key_of(ekey);
        let md = Draft::of(
            mem_mk.clone(),
            MEM_KIND_DELETE_MARK,
            w,
            &Mark::Deleted {
                at: Moment(20),
                by_retention: false,
                parts: Vec::new(),
                kind: Some(BS_ENTITY),
            },
        );
        let mrow = Row::new(md.kind, md.place, del_stamp, md.body);
        let sd = seen_draft(ekey, w, &del_vs);
        let srow = Row::new(sd.kind, sd.place, del_stamp, sd.body);
        Unit::DeleteMark(MarkUnit::with_beside(
            mem_mk,
            mrow,
            vec![(seen_key(ekey), srow)],
        ))
    };

    let u_ent_del = mk_entity_del_unit(&k_ent_del);
    let u_ent_settled = mk_entity_del_unit(&k_ent_settled);

    let rep_mk = mark_key_in(TABLE_DELETE_MARK, &k_plain_older);
    let rep_md = draft_in_form(
        rep_mk.clone(),
        KIND_DELETE_MARK,
        w,
        &crate::merge::DeleteMark {
            at: Moment(20),
            by_stamp: true,
        },
    );
    let rep_mrow = Row::new(rep_md.kind, rep_md.place, del_stamp, rep_md.body);
    let rep_sd = seen_draft(&k_plain_older, w, &del_vs);
    let rep_srow = Row::new(rep_sd.kind, rep_sd.place, del_stamp, rep_sd.body);
    let u_plain_older = Unit::DeleteMark(MarkUnit::with_beside(
        rep_mk.clone(),
        rep_mrow,
        vec![(seen_key(&k_plain_older), rep_srow)],
    ));

    let fresh_units = vec![u_ent_del, u_ent_settled, u_plain_older];
    let unsent = BTreeSet::from([
        k_ent_del.clone(),
        k_ent_settled.clone(),
        k_plain_older.clone(),
    ]);
    let taken = take_replacement_with(
        &b.view(),
        &b.kinds,
        &BTreeMap::new(),
        mid("a"),
        &v.carries[&mid("b")],
        &fresh_units,
        &unsent,
    )
    .expect("replacement succeeds");
    b.handle
        .apply(taken.into_change(&b.stamp(60)))
        .expect("replacement applies");

    let after = b.view();

    // Zero unsealed keep_conflict entries across all three cases!
    assert!(
        after.scan(&crate::TABLE_CONFLICT, b"").is_empty(),
        "unsent BothStand writes against fresh delete marks MUST NOT fall through to keep_conflict"
    );

    // (a) BothStand Entity against fresh Mark::Deleted: target & companions removed, Mark::Deleted
    //     stands, and unsent sealed write migrates cleanly into version_beside with seal intact.
    assert!(after.get(&k_ent_del).is_none());
    assert!(after.get(&lineage_key(&k_ent_del)).is_none());
    assert!(after.get(&holders_key(&k_ent_del)).is_none());
    assert!(after.get(&mark_key_of(&k_ent_del)).is_some());
    let vb_ent = version_beside_key(&k_ent_del, VersionId::of_stamp(&s_b30));
    assert!(
        after.get(&vb_ent).is_some(),
        "unseen local BothStand Entity must migrate to version_beside"
    );
    let vb_ent_lin = after
        .get(&lineage_key(&vb_ent))
        .expect("migrated BothStand Entity MUST keep its sealed lineage");
    assert_eq!(vb_ent_lin.read::<Lineage>(), Some(sealed_lin.clone()));
    assert_eq!(vb_ent_lin.readers, sealed_readers);
    assert_eq!(
        after
            .get(&holders_key(&vb_ent))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_alice.clone())
    );
    let ent_vs = read_seen(&after, &k_ent_del).expect("entity versions_seen stands");
    assert_eq!(ent_vs.seen.get(&id("a")), Some(&Moment(20)));
    assert_eq!(ent_vs.seen.get(&id("b")), Some(&Moment(30)));
    assert_eq!(
        ent_vs.deletes,
        BTreeSet::from([VersionId::of_stamp(&del_stamp)])
    );

    // (a2) Settled-alive BothStand Entity against stale fresh Mark::Deleted: stays alive cleanly,
    //      stale Mark::Deleted is NOT written and did NOT delete the live row or its seal.
    assert_eq!(
        after.get(&k_ent_settled).map(|r| r.body),
        Some(ent_settled_body),
        "settled-alive BothStand Entity must stay alive over stale fresh Mark::Deleted"
    );
    assert!(
        after.get(&mark_key_of(&k_ent_settled)).is_none(),
        "stale Mark::Deleted must NOT land over settled-alive BothStand Entity"
    );
    let settled_lin = after
        .get(&lineage_key(&k_ent_settled))
        .expect("settled-alive entity keeps its sealed lineage");
    assert_eq!(settled_lin.read::<Lineage>(), Some(sealed_lin.clone()));
    assert_eq!(settled_lin.readers, sealed_readers);
    assert_eq!(
        after
            .get(&holders_key(&k_ent_settled))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_alice.clone())
    );
    assert!(read_beside(&after, &k_ent_settled).is_empty());
    let settled_after_vs = read_seen(&after, &k_ent_settled).expect("versions_seen stands");
    assert_eq!(settled_after_vs.seen.get(&id("a")), Some(&Moment(20)));
    assert_eq!(settled_after_vs.seen.get(&id("b")), Some(&Moment(35)));
    assert!(settled_after_vs.deletes.is_empty());

    // (b) Plain-table BothStand row with unsent when = 15 <= 20 against fresh TABLE_DELETE_MARK
    //     at t = 20: target & companions removed, TABLE_DELETE_MARK stands, unsent sealed write
    //     migrates to version_beside with seal & holders intact, merged versions_seen stands.
    assert!(after.get(&k_plain_older).is_none());
    assert!(after.get(&lineage_key(&k_plain_older)).is_none());
    assert!(after.get(&holders_key(&k_plain_older)).is_none());
    assert!(after.get(&rep_mk).is_some());
    let vb_plain = version_beside_key(&k_plain_older, VersionId::of_stamp(&s_b15));
    assert!(
        after.get(&vb_plain).is_some(),
        "unsent plain-table BothStand row with when <= del_mark.at must migrate to version_beside"
    );
    let vb_plain_lin = after
        .get(&lineage_key(&vb_plain))
        .expect("migrated plain-table version_beside MUST keep its sealed lineage");
    assert_eq!(vb_plain_lin.read::<Lineage>(), Some(sealed_lin));
    assert_eq!(vb_plain_lin.readers, sealed_readers);
    assert_eq!(
        after
            .get(&holders_key(&vb_plain))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_alice)
    );
    let plain_vs = read_seen(&after, &k_plain_older).expect("plain versions_seen stands");
    assert_eq!(plain_vs.seen.get(&id("a")), Some(&Moment(20)));
    assert_eq!(plain_vs.seen.get(&id("b")), Some(&Moment(15)));
    assert_eq!(
        plain_vs.deletes,
        BTreeSet::from([VersionId::of_stamp(&del_stamp)])
    );
}

/// Finding 1 (HOLD-4): `replacement_taken` must preserve unsent local `BothStand` child/part/
/// `erased_with` rows reached by a parent's surviving `Mark::Deleted` (whether the parent is
/// non-`BothStand` / already-sent or an unsent `BothStand` row with concurrent delete, and even
/// when the child also holds a concurrent fresh row or local `versions_seen`/`version_beside`),
/// migrating them cleanly to `TABLE_VERSION_BESIDE` with sealed lineage & holders intact and
/// consistent `TABLE_VERSIONS_SEEN.deletes` — while NOT cascading when an unsent `BothStand`
/// parent's stale `Mark::Deleted` is lifted.
#[test]
fn replacement_taken_preserves_unsent_both_stand_children_on_parent_delete_and_lifts_stale_parent()
{
    use core_memory::Body;

    const PLAIN_ENTITY: Name = Name::new("notes.entity_plain_h4");
    const BS_ERASED_WITH: Name = Name::new("notes.erased_with_both_h4");

    let mut reg_builder = RegisterBuilder::new("kind");
    let mut plain_ent_decl =
        KindDecl::new(PLAIN_ENTITY, TABLE_ENTITY, Shape::Entity { document: None });
    plain_ent_decl.erased_with.push(BS_ERASED_WITH);
    let mut bs_ent_decl = KindDecl::new(BS_ENTITY, TABLE_ENTITY, Shape::Entity { document: None })
        .read_by(ReaderRule::Holders)
        .both_stand();
    bs_ent_decl.erased_with.push(BS_ERASED_WITH);
    let lists: Vec<(&str, Vec<KindDecl>)> = vec![
        ("store", core_rows::store::kinds()),
        ("memory", core_memory::kinds()),
        ("replica", crate::notion::kinds()),
        ("vault", core_vault::kinds()),
        ("notes", {
            let mut ks = pack_kinds();
            ks.push(plain_ent_decl);
            ks.push(bs_ent_decl);
            ks.push(KindDecl::new(BS_CLAIM, TABLE_CLAIM, Shape::Claim).both_stand());
            ks.push(KindDecl::new(BS_ERASED_WITH, BS_ERASED_WITH, Shape::Table).both_stand());
            ks
        }),
    ];
    for (owner, ks) in lists {
        for k in ks {
            reg_builder
                .declare(&Name::new(owner), k.name.clone(), k)
                .expect("a kind declared once");
        }
    }
    let kinds = reg_builder.close();

    let v = Vault::of(&["a", "b"]);
    let (store, mut handle) = Store::open_in_memory();
    handle.set_kinds(&kinds).expect("kinds set");
    let mut b = Copy {
        me: mid("b"),
        store,
        handle,
        kinds,
        clock: 0,
    };
    let w = world("w1");
    b.write(
        0,
        Batch::new().put(core_rows::store::storage_id_draft(id("storage of b"), w)),
    );

    let secret_src = RowKey::by_id(TABLE_RECORD, id("h4-f1-secret-src"));
    let mk_sealed_lin = |extra_src: Option<&RowKey>| {
        let mut written_from = BTreeSet::from([secret_src.clone()]);
        let mut sources = BTreeMap::from([(secret_src.clone(), SourceMark::Unknown)]);
        if let Some(src) = extra_src {
            written_from.insert(src.clone());
            sources.insert(src.clone(), SourceMark::Unknown);
        }
        Lineage {
            written_from,
            sources,
            sealed: Some(SealCause::SourceRedacted),
            kept_levels: BTreeMap::new(),
        }
    };
    let sealed_lin = mk_sealed_lin(None);
    let unsealed_lin = Lineage::default();
    let sealed_readers = Some(Readers::named([id("alice")]));
    let holders_alice = Holders {
        named: vec![Holder::Person(id("alice"))],
    };
    let holders_carol = Holders {
        named: vec![Holder::Person(id("carol"))],
    };
    let holders_dave = Holders {
        named: vec![Holder::Person(id("dave"))],
    };

    // 1. Non-BothStand / already-sent parent Entity E_sent deleted in fresh at (a, 20).
    let eid_sent = EntityId::of(&[b"h4-f1-ent-sent"]);
    let e_sent = entity_key(eid_sent);
    let c_sent_claim = core_rows::memory::claim_key(eid_sent, ClaimId::of(&[b"h4-f1-claim-sent"]));
    let c_sent_ew = RowKey::new(BS_ERASED_WITH, b"h4-f1-ew-sent".to_vec());
    let c_sent_ew_lin = mk_sealed_lin(Some(&e_sent));
    // Child claim with local versions_seen (covering (a, 20) via a:25!), local version_beside (c, 10),
    // AND a concurrent fresh row (d, 28).
    let c_sent_rich = core_rows::memory::claim_key(eid_sent, ClaimId::of(&[b"h4-f1-claim-rich"]));

    // 2. Unsent BothStand parent Entity E_unsent with concurrent Mark::Deleted in fresh at (a, 20).
    let eid_unsent = EntityId::of(&[b"h4-f1-ent-unsent"]);
    let e_unsent = entity_key(eid_unsent);
    let c_unsent_claim =
        core_rows::memory::claim_key(eid_unsent, ClaimId::of(&[b"h4-f1-claim-unsent"]));
    let c_unsent_ew = RowKey::new(BS_ERASED_WITH, b"h4-f1-ew-unsent".to_vec());
    let c_unsent_ew_lin = mk_sealed_lin(Some(&e_unsent));

    // 3. Non-regression: unsent BothStand parent Entity E_lifted already settled over (a, 20).
    let eid_lifted = EntityId::of(&[b"h4-f1-ent-lifted"]);
    let e_lifted = entity_key(eid_lifted);
    let e_lifted_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "lifted-parent-alive")).unwrap();
    let c_lifted_claim =
        core_rows::memory::claim_key(eid_lifted, ClaimId::of(&[b"h4-f1-claim-lifted"]));
    let c_lifted_ew = RowKey::new(BS_ERASED_WITH, b"h4-f1-ew-lifted".to_vec());
    let c_lifted_ew_lin = mk_sealed_lin(Some(&e_lifted));

    let s_a10 = stamp_of("a", "alice", 10, "act-h4-f1-a10");
    let s_c10 = stamp_of("c", "carol", 10, "act-h4-f1-c10");
    let s_d28 = stamp_of("d", "dave", 28, "act-h4-f1-d28");
    let s_b30 = stamp_of("b", "alice", 30, "act-h4-f1-b30");
    let s_b31 = stamp_of("b", "alice", 31, "act-h4-f1-b31");
    let s_b32 = stamp_of("b", "alice", 32, "act-h4-f1-b32");
    let s_b33 = stamp_of("b", "alice", 33, "act-h4-f1-b33");
    let s_b34 = stamp_of("b", "alice", 34, "act-h4-f1-b34");
    let s_b35 = stamp_of("b", "alice", 35, "act-h4-f1-b35");
    let s_b36 = stamp_of("b", "alice", 36, "act-h4-f1-b36");
    let s_b37 = stamp_of("b", "alice", 37, "act-h4-f1-b37");
    let s_b38 = stamp_of("b", "alice", 38, "act-h4-f1-b38");

    // Seed E_sent (already sent, non-BothStand).
    b.handle
        .apply(Change::from_batch(
            Batch::new().put(Draft::new(
                e_sent.clone(),
                PLAIN_ENTITY,
                w,
                postcard::to_allocvec(&EntityBody::new(PLAIN_ENTITY, "sent-parent")).unwrap(),
            )),
            &s_a10,
        ))
        .unwrap();

    // Seed unsent BothStand children of E_sent.
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    c_sent_claim.clone(),
                    BS_CLAIM,
                    w,
                    b"unsent-claim-under-sent-parent".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&c_sent_claim), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&c_sent_claim),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                )),
            &s_b30,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    c_sent_ew.clone(),
                    BS_ERASED_WITH,
                    w,
                    b"unsent-ew-under-sent-parent".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&c_sent_ew), KIND_LINEAGE, w, &c_sent_ew_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&c_sent_ew),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                )),
            &s_b31,
        ))
        .unwrap();

    let rich_vb_c10_row = Row::new(BS_CLAIM, w, s_c10, b"local-beside-c10".to_vec());
    let (rich_vb_c10_key, rich_vb_c10_outer) = version_beside_row(&c_sent_rich, &rich_vb_c10_row);
    let mut rich_local_vs = VersionsSeen::default();
    rich_local_vs.record(id("a"), Moment(25));
    rich_local_vs.record(id("b"), Moment(32));
    rich_local_vs.record(id("c"), Moment(10));
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    c_sent_rich.clone(),
                    BS_CLAIM,
                    w,
                    b"unsent-rich-claim-b32".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&c_sent_rich), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&c_sent_rich),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                ))
                .put(seen_draft(&c_sent_rich, w, &rich_local_vs)),
            &s_b32,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    rich_vb_c10_key.clone(),
                    rich_vb_c10_outer.kind.clone(),
                    rich_vb_c10_outer.place,
                    rich_vb_c10_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&rich_vb_c10_key),
                    KIND_LINEAGE,
                    w,
                    &unsealed_lin,
                ))
                .put(Draft::of(
                    holders_key(&rich_vb_c10_key),
                    KIND_HOLDERS,
                    w,
                    &holders_carol,
                )),
            &s_c10,
        ))
        .unwrap();

    // Seed unsent BothStand parent E_unsent and its unsent BothStand children.
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    e_unsent.clone(),
                    BS_ENTITY,
                    w,
                    postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "unsent-parent")).unwrap(),
                ))
                .put(
                    Draft::of(lineage_key(&e_unsent), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&e_unsent),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                )),
            &s_b33,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    c_unsent_claim.clone(),
                    BS_CLAIM,
                    w,
                    b"unsent-claim-under-unsent-parent".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&c_unsent_claim), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&c_unsent_claim),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                )),
            &s_b34,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    c_unsent_ew.clone(),
                    BS_ERASED_WITH,
                    w,
                    b"unsent-ew-under-unsent-parent".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&c_unsent_ew), KIND_LINEAGE, w, &c_unsent_ew_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&c_unsent_ew),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                )),
            &s_b35,
        ))
        .unwrap();

    // Seed unsent settled-alive BothStand parent E_lifted and its unsent BothStand children.
    let mut lifted_vs = VersionsSeen::default();
    lifted_vs.record(id("a"), Moment(20));
    lifted_vs.record(id("b"), Moment(36));
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    e_lifted.clone(),
                    BS_ENTITY,
                    w,
                    e_lifted_body.clone(),
                ))
                .put(
                    Draft::of(lineage_key(&e_lifted), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&e_lifted),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                ))
                .put(seen_draft(&e_lifted, w, &lifted_vs)),
            &s_b36,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    c_lifted_claim.clone(),
                    BS_CLAIM,
                    w,
                    b"lifted-child-stays-alive".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&c_lifted_claim), KIND_LINEAGE, w, &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&c_lifted_claim),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                )),
            &s_b37,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    c_lifted_ew.clone(),
                    BS_ERASED_WITH,
                    w,
                    b"lifted-ew-stays-alive".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&c_lifted_ew), KIND_LINEAGE, w, &c_lifted_ew_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&c_lifted_ew),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                )),
            &s_b38,
        ))
        .unwrap();

    // Put copy B into BehindErase state.
    let fill = move_copy(
        &b.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    b.write(51, fill);
    let behind = move_copy(
        &b.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    b.write(52, behind);

    // Home A's fresh replacement units: Mark::Deleted at (a, 20) on E_sent, E_unsent, and E_lifted,
    // plus a concurrent fresh row (d, 28) on c_sent_rich (no direct mark on any child).
    let del_stamp = stamp_of("a", "bob", 20, "act-h4-f1-a20-del");
    let del_id = VersionId::of_stamp(&del_stamp);
    let mut del_vs = VersionsSeen::default();
    del_vs.record(del_id.machine, del_id.moment);
    del_vs.deletes.insert(del_id);

    let mk_del_unit = |ekey: &RowKey, kind: Name, with_vs: bool| {
        let mem_mk = mark_key_of(ekey);
        let md = Draft::of(
            mem_mk.clone(),
            MEM_KIND_DELETE_MARK,
            w,
            &Mark::Deleted {
                at: Moment(20),
                by_retention: false,
                parts: Vec::new(),
                kind: Some(kind),
            },
        );
        let mrow = Row::new(md.kind, md.place, del_stamp, md.body);
        let beside = if with_vs {
            let sd = seen_draft(ekey, w, &del_vs);
            vec![(
                seen_key(ekey),
                Row::new(sd.kind, sd.place, del_stamp, sd.body),
            )]
        } else {
            Vec::new()
        };
        Unit::DeleteMark(MarkUnit::with_beside(mem_mk, mrow, beside))
    };

    let fresh_rich_row = Row::new(BS_CLAIM, w, s_d28, b"fresh-rich-claim-d28".to_vec());
    let fresh_rich_lin = lineage_row(w, s_d28, &unsealed_lin, None);
    let fresh_rich_hol = holders_row(w, s_d28, holders_dave.named.clone());
    let u_fresh_rich = Unit::Row(CarriedRow::new(
        c_sent_rich.clone(),
        fresh_rich_row,
        MergeRule::BothStand,
        vec![
            (lineage_key(&c_sent_rich), fresh_rich_lin),
            (holders_key(&c_sent_rich), fresh_rich_hol),
        ],
    ));

    let fresh_units = vec![
        mk_del_unit(&e_sent, PLAIN_ENTITY, false),
        mk_del_unit(&e_unsent, BS_ENTITY, true),
        mk_del_unit(&e_lifted, BS_ENTITY, true),
        u_fresh_rich,
    ];
    let unsent = BTreeSet::from([
        c_sent_claim.clone(),
        c_sent_ew.clone(),
        c_sent_rich.clone(),
        e_unsent.clone(),
        c_unsent_claim.clone(),
        c_unsent_ew.clone(),
        e_lifted.clone(),
        c_lifted_claim.clone(),
        c_lifted_ew.clone(),
    ]);

    let taken = take_replacement_with(
        &b.view(),
        &b.kinds,
        &BTreeMap::new(),
        mid("a"),
        &v.carries[&mid("b")],
        &fresh_units,
        &unsent,
    )
    .expect("replacement with parent deletes and unsent BothStand children must succeed");
    b.handle
        .apply(taken.into_change(&b.stamp(60)))
        .expect("replacement batch must apply cleanly without collision");

    let after = b.view();
    assert!(
        after.scan(&crate::TABLE_CONFLICT, b"").is_empty(),
        "unsent BothStand children MUST NOT fall through to unsealed keep_conflict"
    );

    let assert_migrated = |label: &str, key: &RowKey, stamp: Stamp, expected_lin: &Lineage| {
        assert!(
            after.get(key).is_none(),
            "{label}: target must be deleted by parent's surviving Mark::Deleted"
        );
        assert!(
            after.get(&lineage_key(key)).is_none(),
            "{label}: target lineage must be removed"
        );
        assert!(
            after.get(&holders_key(key)).is_none(),
            "{label}: target holders must be removed"
        );
        assert!(
            matches!(
                after.get(&mark_key_of(key)).and_then(|r| r.read::<Mark>()),
                Some(Mark::Deleted { .. })
            ),
            "{label}: Mark::Deleted must stand at mark_key_of(key)"
        );
        let vb_key = version_beside_key(key, VersionId::of_stamp(&stamp));
        assert!(
            after.get(&vb_key).is_some(),
            "{label}: unsent BothStand row must be preserved in TABLE_VERSION_BESIDE"
        );
        let vb_lin = after
            .get(&lineage_key(&vb_key))
            .unwrap_or_else(|| panic!("{label}: migrated version_beside must keep sealed lineage"));
        assert_eq!(vb_lin.read::<Lineage>(), Some(expected_lin.clone()));
        assert_eq!(vb_lin.readers, sealed_readers);
        assert_eq!(
            after
                .get(&holders_key(&vb_key))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_alice.clone()),
            "{label}: migrated version_beside must keep holders"
        );
        let vs = read_seen(&after, key)
            .unwrap_or_else(|| panic!("{label}: TABLE_VERSIONS_SEEN must stand"));
        assert!(
            vs.deletes.contains(&del_id),
            "{label}: TABLE_VERSIONS_SEEN.deletes must record parent delete consistently with Mark::Deleted"
        );
        assert_eq!(vs.seen.get(&stamp.machine), Some(&stamp.when));
    };

    // Parent E_sent deleted; its unsent BothStand claim & erased_with child preserved in version_beside.
    assert!(after.get(&e_sent).is_none());
    assert!(after.get(&mark_key_of(&e_sent)).is_some());
    assert_migrated("c_sent_claim", &c_sent_claim, s_b30, &sealed_lin);
    assert_migrated("c_sent_ew", &c_sent_ew, s_b31, &c_sent_ew_lin);

    // c_sent_rich: deleted at target with Mark::Deleted, consistent non-empty deletes even though
    // local seen[a] = 25 >= 20, and ALL THREE versions (b32, c10, d28) preserved in version_beside.
    assert_migrated("c_sent_rich", &c_sent_rich, s_b32, &sealed_lin);
    let rich_beside_ids: BTreeSet<VersionId> = read_beside(&after, &c_sent_rich)
        .into_iter()
        .map(|(_, vid, _)| vid)
        .collect();
    assert_eq!(
        rich_beside_ids,
        BTreeSet::from([
            VersionId::of_stamp(&s_b32),
            VersionId::of_stamp(&s_c10),
            VersionId::of_stamp(&s_d28),
        ]),
        "c_sent_rich must preserve local b32, local beside c10, and fresh d28 in version_beside"
    );
    let rich_vb_d28_key = version_beside_key(&c_sent_rich, VersionId::of_stamp(&s_d28));
    assert_eq!(
        after
            .get(&holders_key(&rich_vb_d28_key))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_dave),
        "fresh concurrent version d28 must keep its own holders in version_beside"
    );
    assert_eq!(
        after
            .get(&holders_key(&rich_vb_c10_key))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_carol),
        "existing local version_beside c10 must keep its own holders"
    );
    let rich_vs = read_seen(&after, &c_sent_rich).expect("c_sent_rich versions_seen stands");
    assert_eq!(rich_vs.seen.get(&id("a")), Some(&Moment(25)));
    assert_eq!(rich_vs.seen.get(&id("b")), Some(&Moment(32)));
    assert_eq!(rich_vs.seen.get(&id("c")), Some(&Moment(10)));
    assert_eq!(rich_vs.seen.get(&id("d")), Some(&Moment(28)));
    assert_eq!(rich_vs.deletes, BTreeSet::from([del_id]));

    // Unsent BothStand parent E_unsent and its unsent BothStand children all preserved cleanly.
    assert_migrated("e_unsent", &e_unsent, s_b33, &sealed_lin);
    assert_migrated("c_unsent_claim", &c_unsent_claim, s_b34, &sealed_lin);
    assert_migrated("c_unsent_ew", &c_unsent_ew, s_b35, &c_unsent_ew_lin);

    // Non-regression: lifted stale Mark::Deleted on E_lifted MUST NOT cascade to its children.
    for (label, key, expected_body, expected_lin) in [
        ("e_lifted", &e_lifted, e_lifted_body.as_slice(), &sealed_lin),
        (
            "c_lifted_claim",
            &c_lifted_claim,
            b"lifted-child-stays-alive".as_slice(),
            &sealed_lin,
        ),
        (
            "c_lifted_ew",
            &c_lifted_ew,
            b"lifted-ew-stays-alive".as_slice(),
            &c_lifted_ew_lin,
        ),
    ] {
        assert_eq!(
            after.get(key).map(|r| r.body),
            Some(expected_body.to_vec()),
            "{label}: must stay alive at target when parent's stale Mark::Deleted is lifted"
        );
        assert!(
            after.get(&mark_key_of(key)).is_none(),
            "{label}: no Mark::Deleted must be written when parent's delete is lifted"
        );
        assert!(
            read_beside(&after, key).is_empty(),
            "{label}: no spurious version_beside when alive"
        );
        let lin = after
            .get(&lineage_key(key))
            .unwrap_or_else(|| panic!("{label}: sealed lineage stays intact"));
        assert_eq!(lin.read::<Lineage>(), Some(expected_lin.clone()));
        assert_eq!(lin.readers, sealed_readers);
        assert_eq!(
            after
                .get(&holders_key(key))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_alice.clone())
        );
    }
}

/// Finding 2 (HOLD-4): `keeps_out` must apply symmetrically to incoming `version_beside` rows and
/// `vs.seen` must NEVER be copied verbatim when any incoming version is kept out — across
/// `restore_opened` (`copies/image.rs`), `approve_retained` (`copies/archive.rs`), and
/// `replacement_taken` (`behind.rs`), for both non-empty and empty `vs.deletes`.
#[test]
fn kept_out_incoming_versions_never_promote_beside_or_advance_seen_across_all_three_paths() {
    use crate::copies::{
        BringIn, Fullness, ImageForm, KeyCustody, NoOpenForms, RestoreFacts, TakeOut,
        approve_retained, bring_in, restore_over_live, seal_image, take_out,
    };
    use crate::merge::DeleteMark;
    use core_secret::{FileKey, Keystore};
    use core_store::WriteHandle;

    let w = world("w1");
    let v = Vault::of(&["a", "b"]);
    let kinds_reg = both_stand_kinds();
    let mut kinds_vec = Vec::new();
    kinds_vec.extend(core_rows::store::kinds());
    kinds_vec.extend(core_vault::kinds());
    kinds_vec.extend(core_memory::kinds());
    kinds_vec.extend(core_schedule::kinds());
    kinds_vec.extend(core_grant::kinds());
    kinds_vec.extend(crate::notion::kinds());
    kinds_vec.extend(pack_kinds());
    kinds_vec.push(KindDecl::new(BS_NOTE, BS_NOTE, Shape::Table).both_stand());
    kinds_vec.push(
        KindDecl::new(BS_ENTITY, TABLE_ENTITY, Shape::Entity { document: None })
            .read_by(ReaderRule::Holders)
            .both_stand(),
    );
    kinds_vec.push(KindDecl::new(BS_CLAIM, TABLE_CLAIM, Shape::Claim).both_stand());
    kinds_vec.push(KindDecl::new(BS_TASK, BS_TASK, Shape::Table).both_stand());

    let custody = KeyCustody::default();
    let facts = RestoreFacts {
        kinds: &kinds_vec,
        custody: &custody,
        now: Moment(100),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let fkey = FileKey::generate();

    let s_b5 = stamp_of("b", "owner", 5, "act-h4-f2-b5");
    let s_c10 = stamp_of("c", "carol", 10, "act-h4-f2-c10");
    let s_a15 = stamp_of("a", "alice", 15, "act-h4-f2-a15");
    let s_d20 = stamp_of("d", "dave", 20, "act-h4-f2-d20");
    let del_d20_id = VersionId::of_stamp(&s_d20);

    let ekey = entity_key(EntityId::of(&[b"h4-f2-entity"]));
    let pkey = RowKey::new(BS_TASK, b"h4-f2-plain".to_vec());

    let ent_b5_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "live-settled-b5")).unwrap();
    let ent_a15_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "kept-out-target-a15")).unwrap();
    let ent_c10_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "kept-out-beside-c10")).unwrap();
    let plain_b5_body = b"plain-live-settled-b5".to_vec();
    let plain_a15_body = b"plain-kept-out-target-a15".to_vec();
    let plain_c10_body = b"plain-kept-out-beside-c10".to_vec();

    let ent_a15_row = Row::new(BS_ENTITY, w, s_a15, ent_a15_body.clone());
    let ent_c10_row = Row::new(BS_ENTITY, w, s_c10, ent_c10_body);
    let (ent_vb_c10_key, ent_vb_c10_outer) = version_beside_row(&ekey, &ent_c10_row);

    let plain_a15_row = Row::new(BS_TASK, w, s_a15, plain_a15_body.clone());
    let plain_c10_row = Row::new(BS_TASK, w, s_c10, plain_c10_body);
    let (plain_vb_c10_key, plain_vb_c10_outer) = version_beside_row(&pkey, &plain_c10_row);

    let mut live_settled_vs = VersionsSeen::default();
    live_settled_vs.record(id("b"), Moment(5));
    live_settled_vs.record(id("d"), Moment(20));

    let populate_live = |wh: &mut WriteHandle| {
        wh.apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(ekey.clone(), BS_ENTITY, w, ent_b5_body.clone()))
                .put(seen_draft(&ekey, w, &live_settled_vs))
                .put(Draft::new(pkey.clone(), BS_TASK, w, plain_b5_body.clone()))
                .put(seen_draft(&pkey, w, &live_settled_vs)),
            &s_b5,
        ))
        .expect("live settled state lands");
    };

    let incoming_vs_for = |vs_has_deletes: bool| {
        let mut vs = VersionsSeen::default();
        vs.record(id("a"), Moment(15));
        vs.record(id("c"), Moment(10));
        vs.record(id("d"), Moment(20));
        if vs_has_deletes {
            vs.deletes.insert(del_d20_id);
        }
        vs
    };

    let populate_incoming_store = |wh: &mut WriteHandle, vs_has_deletes: bool| {
        let inc_vs = incoming_vs_for(vs_has_deletes);
        // Kept-out targets (a, 15).
        wh.apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(ekey.clone(), BS_ENTITY, w, ent_a15_body.clone()))
                .put(Draft::new(pkey.clone(), BS_TASK, w, plain_a15_body.clone())),
            &s_a15,
        ))
        .unwrap();
        // Kept-out older version_beside (c, 10).
        wh.apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    ent_vb_c10_key.clone(),
                    ent_vb_c10_outer.kind.clone(),
                    ent_vb_c10_outer.place,
                    ent_vb_c10_outer.body.clone(),
                ))
                .put(Draft::new(
                    plain_vb_c10_key.clone(),
                    plain_vb_c10_outer.kind.clone(),
                    plain_vb_c10_outer.place,
                    plain_vb_c10_outer.body.clone(),
                )),
            &s_c10,
        ))
        .unwrap();
        // Delete marks at (d, 20) + versions_seen.
        wh.apply(Change::from_batch(
            Batch::new()
                .put(Draft::of(
                    mark_key_of(&ekey),
                    MEM_KIND_DELETE_MARK,
                    w,
                    &Mark::Deleted {
                        at: Moment(20),
                        by_retention: false,
                        parts: Vec::new(),
                        kind: Some(BS_ENTITY),
                    },
                ))
                .put(draft_in_form(
                    mark_key_in(TABLE_DELETE_MARK, &pkey),
                    KIND_DELETE_MARK,
                    w,
                    &DeleteMark {
                        at: Moment(20),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&ekey, w, &inc_vs))
                .put(seen_draft(&pkey, w, &inc_vs)),
            &s_d20,
        ))
        .unwrap();
    };

    let assert_post_join_and_subsequent_receive = |label: &str, copy: &mut Copy| {
        let after = copy.view();
        for (klabel, key, expected_b5, mk) in [
            ("entity", &ekey, &ent_b5_body, mark_key_of(&ekey)),
            (
                "plain",
                &pkey,
                &plain_b5_body,
                mark_key_in(TABLE_DELETE_MARK, &pkey),
            ),
        ] {
            let live = after
                .get(key)
                .unwrap_or_else(|| panic!("{label}/{klabel}: live (b, 5) must remain winner"));
            assert_eq!(
                live.stamp, s_b5,
                "{label}/{klabel}: (b, 5) must stay winner — kept-out (c, 10) must NOT be promoted"
            );
            assert_eq!(&live.body, expected_b5, "{label}/{klabel}: winner body");
            assert!(
                after.get(&mk).is_none(),
                "{label}/{klabel}: stale delete mark (d, 20) must be lifted"
            );
            assert!(
                read_beside(&after, key).is_empty(),
                "{label}/{klabel}: kept-out (c, 10) must NOT be stored in version_beside"
            );
            let vs = read_seen(&after, key)
                .unwrap_or_else(|| panic!("{label}/{klabel}: versions_seen stands"));
            assert_eq!(vs.seen.get(&id("b")), Some(&Moment(5)));
            assert_eq!(vs.seen.get(&id("d")), Some(&Moment(20)));
            assert!(vs.deletes.is_empty(), "{label}/{klabel}: deletes lifted");
            assert_eq!(
                vs.seen.get(&id("a")),
                None,
                "{label}/{klabel}: seen[a] MUST NOT advance to 15 for dropped target"
            );
            assert_eq!(
                vs.seen.get(&id("c")),
                None,
                "{label}/{klabel}: seen[c] MUST NOT advance to 10 for dropped version_beside"
            );
        }

        // Subsequent sync delivering (a, 15) must NOT be suppressed!
        for (klabel, key, a15_row) in [
            ("entity", &ekey, &ent_a15_row),
            ("plain", &pkey, &plain_a15_row),
        ] {
            let h = handed_for(copy, &v, mid("a"));
            let unit = Unit::Row(CarriedRow::new(
                key.clone(),
                a15_row.clone(),
                MergeRule::BothStand,
                Vec::new(),
            ));
            let view = copy.view();
            let taken = receive(&view, &unit, &h)
                .unwrap_or_else(|e| panic!("{label}/{klabel}: subsequent receive failed: {e:?}"));
            assert_eq!(
                taken.outcome,
                Outcome::Applied,
                "{label}/{klabel}: subsequent delivery of (a, 15) MUST NOT be suppressed"
            );
            copy.handle
                .apply(taken.into_change(&copy.stamp(80)))
                .expect("subsequent receive applies");

            let final_view = copy.view();
            let win = final_view
                .get(key)
                .unwrap_or_else(|| panic!("{label}/{klabel}: (a, 15) must land as winner"));
            assert_eq!(win.stamp, s_a15, "{label}/{klabel}: (a, 15) now wins");
            let beside = read_beside(&final_view, key);
            assert_eq!(
                beside.len(),
                1,
                "{label}/{klabel}: (b, 5) now stands beside (a, 15)"
            );
            assert_eq!(beside[0].1, VersionId::of_stamp(&s_b5));
            let final_vs = read_seen(&final_view, key).expect("final versions_seen stands");
            assert_eq!(final_vs.seen.get(&id("a")), Some(&Moment(15)));
            assert_eq!(final_vs.seen.get(&id("b")), Some(&Moment(5)));
            assert_eq!(final_vs.seen.get(&id("d")), Some(&Moment(20)));
            assert!(final_vs.deletes.is_empty());
        }
    };

    for vs_has_deletes in [true, false] {
        let mode = if vs_has_deletes {
            "vs_deletes_non_empty"
        } else {
            "vs_deletes_empty"
        };

        // --- Path 1: restore_opened (copies/image.rs) ---
        {
            let mut live = copy_with_both_stand("b");
            populate_live(&mut live.handle);
            let mut img_copy = copy_with_both_stand("img");
            populate_incoming_store(&mut img_copy.handle, vs_has_deletes);
            let image = seal_image(
                &img_copy.view(),
                ImageForm::Backup,
                &kinds_vec,
                &fkey,
                None,
                Moment(40),
            )
            .expect("image seals");
            let restored = restore_over_live(&live.view(), &image, &fkey, &facts)
                .expect("restore_over_live succeeds");
            live.handle
                .apply(restored.into_change(&stamp_of("b", "owner", 50, "act-h4-f2-restore")))
                .expect("restore applies");
            assert_post_join_and_subsequent_receive(&format!("restore_opened/{mode}"), &mut live);
        }

        // --- Path 2: approve_retained (copies/archive.rs) ---
        {
            let mut live = copy_with_both_stand("b");
            populate_live(&mut live.handle);

            let mut src = copy_with_both_stand("arch-src");
            let mut ks = Keystore::in_memory();
            let owner = ks.generate();
            let chain = core_vault::start::start_a(&ks, &owner, [9; 32], Moment(1))
                .expect("start archive source vault");
            let rooting = chain
                .rooting_batch(&src.view())
                .expect("archive source rooting batch");
            src.write(1, rooting);
            populate_incoming_store(&mut src.handle, vs_has_deletes);

            let out = TakeOut {
                kinds: &kinds_vec,
                open_forms: &NoOpenForms,
                secrets: &[],
                secrets_not_opened: &[],
                attached: &[],
                fullness: Fullness::ProvedFull,
                at: Moment(40),
                by: id("owner"),
            };
            let archive = take_out(&src.view(), &out, &ks, &owner)
                .expect("archive exports")
                .0;
            let nobody = BTreeSet::new();
            let cx = BringIn {
                kinds: &kinds_vec,
                owner_keys: &nobody,
                now: Moment(45),
                by: id("owner"),
            };
            let brought = bring_in(&live.view(), &archive, &cx).expect("bring_in retains");
            live.handle
                .apply(Change::from_batch(
                    brought.batch(),
                    &stamp_of("b", "owner", 45, "act-h4-f2-bring"),
                ))
                .expect("bring_in applies");
            let approved = approve_retained(&live.view(), brought.report.brought_back, &kinds_vec)
                .expect("approve_retained succeeds");
            live.handle
                .apply(approved.into_change(&stamp_of("b", "owner", 46, "act-h4-f2-approve")))
                .expect("approved applies");
            assert_post_join_and_subsequent_receive(&format!("approve_retained/{mode}"), &mut live);
        }

        // --- Path 3: replacement_taken (behind.rs) ---
        {
            let mut live = copy_with_both_stand("b");
            populate_live(&mut live.handle);
            let fill = move_copy(
                &live.view(),
                mid("a"),
                BehindMove::Fill,
                BehindState::Behind,
                None,
            )
            .unwrap();
            live.write(51, fill);
            let behind = move_copy(
                &live.view(),
                mid("a"),
                BehindMove::FallBehindErase,
                BehindState::BehindErase,
                None,
            )
            .unwrap();
            live.write(52, behind);

            let inc_vs = incoming_vs_for(vs_has_deletes);
            let ent_sd = seen_draft(&ekey, w, &inc_vs);
            let ent_srow = Row::new(ent_sd.kind, ent_sd.place, s_d20, ent_sd.body);
            let plain_sd = seen_draft(&pkey, w, &inc_vs);
            let plain_srow = Row::new(plain_sd.kind, plain_sd.place, s_d20, plain_sd.body);

            let ent_md = Draft::of(
                mark_key_of(&ekey),
                MEM_KIND_DELETE_MARK,
                w,
                &Mark::Deleted {
                    at: Moment(20),
                    by_retention: false,
                    parts: Vec::new(),
                    kind: Some(BS_ENTITY),
                },
            );
            let ent_mrow = Row::new(ent_md.kind, ent_md.place, s_d20, ent_md.body);
            let plain_md = draft_in_form(
                mark_key_in(TABLE_DELETE_MARK, &pkey),
                KIND_DELETE_MARK,
                w,
                &DeleteMark {
                    at: Moment(20),
                    by_stamp: true,
                },
            );
            let plain_mrow = Row::new(plain_md.kind, plain_md.place, s_d20, plain_md.body);

            let fresh_units = vec![
                Unit::Row(CarriedRow::new(
                    ekey.clone(),
                    ent_a15_row.clone(),
                    MergeRule::BothStand,
                    vec![
                        (ent_vb_c10_key.clone(), ent_vb_c10_outer.clone()),
                        (seen_key(&ekey), ent_srow),
                    ],
                )),
                Unit::DeleteMark(MarkUnit::new(mark_key_of(&ekey), ent_mrow)),
                Unit::Row(CarriedRow::new(
                    pkey.clone(),
                    plain_a15_row.clone(),
                    MergeRule::BothStand,
                    vec![
                        (plain_vb_c10_key.clone(), plain_vb_c10_outer.clone()),
                        (seen_key(&pkey), plain_srow),
                    ],
                )),
                Unit::DeleteMark(MarkUnit::new(
                    mark_key_in(TABLE_DELETE_MARK, &pkey),
                    plain_mrow,
                )),
            ];
            let unsent = BTreeSet::from([ekey.clone(), pkey.clone()]);
            let taken = take_replacement_with(
                &live.view(),
                &kinds_reg,
                &BTreeMap::new(),
                mid("a"),
                &v.carries[&mid("b")],
                &fresh_units,
                &unsent,
            )
            .expect("take_replacement_with succeeds");
            live.handle
                .apply(taken.into_change(&live.stamp(60)))
                .expect("replacement applies");
            assert_post_join_and_subsequent_receive(
                &format!("replacement_taken/{mode}"),
                &mut live,
            );
        }
    }
}

/// Defect 1 (HOLD-5): When a surviving parent `Mark::Deleted` `mk_E` `(a, 20)` cascades to an
/// unsent local `BothStand` row `C` while `fresh` also carries a stale direct `Mark::Deleted`
/// `mk_C` `(x, 10)` already lifted by `C`'s `local_state`, Pass 2 must still remove stale `mk_C`
/// (and any stale `rep_mk`) from `fresh` so Phase 2 executes the exact same `Mark::Deleted` set
/// that `probe_cascaded_deletes` probed: `C` gets `mk_E`'s `(a, 20)` mark (not stale `(x, 10)`),
/// an unrelated unsent `BothStand` row `G` reached only by stale `mk_C` stays cleanly alive and
/// unsealed, and a cascaded grandchild `G2` gets `mk_E2`'s `(a, 20)` even when `mk_C2` sorts
/// before `mk_E2`.
#[test]
fn replacement_taken_drops_stale_direct_delete_mark_when_parent_delete_cascades_to_both_stand_child()
 {
    use crate::merge::DeleteMark;
    use core_memory::Body;

    const PLAIN_ENTITY: Name = Name::new("notes.entity_plain_h5");
    const BS_ERASED_WITH: Name = Name::new("notes.erased_with_both_h5");

    let mut reg_builder = RegisterBuilder::new("kind");
    let mut plain_ent_decl =
        KindDecl::new(PLAIN_ENTITY, TABLE_ENTITY, Shape::Entity { document: None });
    plain_ent_decl.erased_with.push(BS_ERASED_WITH);
    plain_ent_decl.erased_with.push(BS_ENTITY);
    let lists: Vec<(&str, Vec<KindDecl>)> = vec![
        ("store", core_rows::store::kinds()),
        ("memory", core_memory::kinds()),
        ("replica", crate::notion::kinds()),
        ("vault", core_vault::kinds()),
        ("notes", {
            let mut ks = pack_kinds();
            ks.push(plain_ent_decl);
            ks.push(
                KindDecl::new(BS_ENTITY, TABLE_ENTITY, Shape::Entity { document: None })
                    .read_by(ReaderRule::Holders)
                    .both_stand(),
            );
            ks.push(KindDecl::new(BS_CLAIM, TABLE_CLAIM, Shape::Claim).both_stand());
            ks.push(KindDecl::new(BS_ERASED_WITH, BS_ERASED_WITH, Shape::Table).both_stand());
            ks
        }),
        (
            "tasks",
            vec![KindDecl::new(BS_TASK, BS_TASK, Shape::Table).both_stand()],
        ),
    ];
    for (owner, ks) in lists {
        for k in ks {
            reg_builder
                .declare(&Name::new(owner), k.name.clone(), k)
                .expect("a kind declared once");
        }
    }
    let kinds = reg_builder.close();

    let v = Vault::of(&["a", "b"]);
    let (store, mut handle) = Store::open_in_memory();
    handle.set_kinds(&kinds).expect("kinds set");
    let mut b = Copy {
        me: mid("b"),
        store,
        handle,
        kinds,
        clock: 0,
    };
    let w = world("w1");
    b.write(
        0,
        Batch::new().put(core_rows::store::storage_id_draft(id("storage of b"), w)),
    );

    let s_a5 = stamp_of("a", "alice", 5, "act-h5-d1-a5");
    let s_x10 = stamp_of("x", "xavier", 10, "act-h5-d1-x10");
    let s_a20 = stamp_of("a", "alice", 20, "act-h5-d1-a20");
    let s_b30 = stamp_of("b", "alice", 30, "act-h5-d1-b30");
    let s_b31 = stamp_of("b", "alice", 31, "act-h5-d1-b31");
    let s_b32 = stamp_of("b", "alice", 32, "act-h5-d1-b32");
    let s_b33 = stamp_of("b", "alice", 33, "act-h5-d1-b33");
    let s_b34 = stamp_of("b", "alice", 34, "act-h5-d1-b34");
    let del_a20_id = VersionId::of_stamp(&s_a20);

    let holders_alice = Holders {
        named: vec![Holder::Person(id("alice"))],
    };
    let sealed_readers = Some(Readers::named([id("alice")]));
    let secret_src = RowKey::by_id(TABLE_RECORD, id("h5-d1-secret"));
    let mk_lin = |sources: &[RowKey], sealed: Option<SealCause>| Lineage {
        written_from: sources.iter().cloned().collect(),
        sources: sources
            .iter()
            .map(|k| (k.clone(), SourceMark::Unknown))
            .collect(),
        sealed,
        kept_levels: BTreeMap::new(),
    };

    // Case A: Parent E (PLAIN_ENTITY) cascades to unsent BothStand claim C and erased_with child
    // C_ew. C has a stale direct Mark::Deleted mk_C (x, 10) with by_retention=true and parts=[G]
    // targeting an unsent BothStand row G derived from C (which mk_E does NOT reach or seal).
    // C_ew also has a stale direct Mark::Deleted AND stale TABLE_DELETE_MARK at (x, 10).
    let eid = EntityId::of(&[b"h5-d1-parent-e"]);
    let e_key = entity_key(eid);
    let c_key = core_rows::memory::claim_key(eid, ClaimId::of(&[b"h5-d1-child-c"]));
    assert!(
        mark_key_of(&c_key) < mark_key_of(&e_key),
        "claim mark sorts before entity mark"
    );
    let g_key = RowKey::new(BS_TASK, b"h5-d1-unrelated-g".to_vec());
    let c_ew_key = RowKey::new(BS_ERASED_WITH, b"h5-d1-child-c-ew".to_vec());

    // Case B: Parent E2 cascades via erased_with to unsent BothStand entity C2 (with mk_C2 < mk_E2)
    // and transitively to C2's unsent BothStand claim G2.
    let cand1 = EntityId::of(&[b"h5-d1-ent-cand-1"]);
    let cand2 = EntityId::of(&[b"h5-d1-ent-cand-2"]);
    let (eid_c2, eid_e2) = if mark_key_of(&entity_key(cand1)) < mark_key_of(&entity_key(cand2)) {
        (cand1, cand2)
    } else {
        (cand2, cand1)
    };
    let e2_key = entity_key(eid_e2);
    let c2_key = entity_key(eid_c2);
    assert!(
        mark_key_of(&c2_key) < mark_key_of(&e2_key),
        "C2 mark sorts before E2 mark"
    );
    let g2_key = core_rows::memory::claim_key(eid_c2, ClaimId::of(&[b"h5-d1-grandchild-g2"]));

    // Seed sent parents E and E2.
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    e_key.clone(),
                    PLAIN_ENTITY,
                    w,
                    postcard::to_allocvec(&EntityBody::new(PLAIN_ENTITY, "parent-e")).unwrap(),
                ))
                .put(Draft::new(
                    e2_key.clone(),
                    PLAIN_ENTITY,
                    w,
                    postcard::to_allocvec(&EntityBody::new(PLAIN_ENTITY, "parent-e2")).unwrap(),
                )),
            &s_a5,
        ))
        .unwrap();

    let settled_over_x10 = |bm: u64| {
        let mut vs = VersionsSeen::default();
        vs.record(id("b"), Moment(bm));
        vs.record(id("x"), Moment(10));
        vs
    };
    let c_lin = mk_lin(&[secret_src.clone()], Some(SealCause::SourceRedacted));
    let g_lin = mk_lin(&[c_key.clone()], None);
    let c_ew_lin = mk_lin(&[e_key.clone()], None);
    let c2_lin = mk_lin(&[e2_key.clone()], None);

    // Seed unsent BothStand C (settled over x:10), G (derived from C), C_ew (settled over x:10),
    // C2 (settled over x:10), and G2 (claim of C2).
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    c_key.clone(),
                    BS_CLAIM,
                    w,
                    b"unsent-child-c-b30".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&c_key), KIND_LINEAGE, w, &c_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&c_key),
                    KIND_HOLDERS,
                    w,
                    &holders_alice,
                ))
                .put(seen_draft(&c_key, w, &settled_over_x10(30))),
            &s_b30,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    g_key.clone(),
                    BS_TASK,
                    w,
                    b"unsent-g-stays-alive".to_vec(),
                ))
                .put(Draft::of(lineage_key(&g_key), KIND_LINEAGE, w, &g_lin)),
            &s_b31,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    c_ew_key.clone(),
                    BS_ERASED_WITH,
                    w,
                    b"unsent-c-ew-b32".to_vec(),
                ))
                .put(Draft::of(
                    lineage_key(&c_ew_key),
                    KIND_LINEAGE,
                    w,
                    &c_ew_lin,
                ))
                .put(seen_draft(&c_ew_key, w, &settled_over_x10(32))),
            &s_b32,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    c2_key.clone(),
                    BS_ENTITY,
                    w,
                    postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "unsent-c2-b33")).unwrap(),
                ))
                .put(Draft::of(lineage_key(&c2_key), KIND_LINEAGE, w, &c2_lin))
                .put(seen_draft(&c2_key, w, &settled_over_x10(33))),
            &s_b33,
        ))
        .unwrap();
    b.handle
        .apply(Change::from_batch(
            Batch::new().put(Draft::new(
                g2_key.clone(),
                BS_CLAIM,
                w,
                b"unsent-grandchild-g2-b34".to_vec(),
            )),
            &s_b34,
        ))
        .unwrap();

    // Move copy into BehindErase so take_replacement_with can apply.
    let fill = move_copy(
        &b.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    b.write(40, fill);
    let behind = move_copy(
        &b.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    b.write(41, behind);

    let mk_mem_del =
        |target: &RowKey, stamp: Stamp, by_retention: bool, parts: Vec<RowKey>, kind: Name| {
            let d = Draft::of(
                mark_key_of(target),
                MEM_KIND_DELETE_MARK,
                w,
                &Mark::Deleted {
                    at: stamp.when,
                    by_retention,
                    parts,
                    kind: Some(kind),
                },
            );
            Unit::DeleteMark(MarkUnit::new(
                mark_key_of(target),
                Row::new(d.kind, d.place, stamp, d.body),
            ))
        };
    let rep_d = draft_in_form(
        mark_key_in(TABLE_DELETE_MARK, &c_ew_key),
        KIND_DELETE_MARK,
        w,
        &DeleteMark {
            at: Moment(10),
            by_stamp: true,
        },
    );
    let stale_rep_c_ew = Unit::DeleteMark(MarkUnit::new(
        mark_key_in(TABLE_DELETE_MARK, &c_ew_key),
        Row::new(rep_d.kind, rep_d.place, s_x10, rep_d.body),
    ));

    let fresh_units = vec![
        mk_mem_del(&e_key, s_a20, false, Vec::new(), PLAIN_ENTITY),
        mk_mem_del(&c_key, s_x10, true, vec![g_key.clone()], BS_CLAIM),
        mk_mem_del(&c_ew_key, s_x10, false, Vec::new(), BS_ERASED_WITH),
        stale_rep_c_ew,
        mk_mem_del(&e2_key, s_a20, false, Vec::new(), PLAIN_ENTITY),
        mk_mem_del(&c2_key, s_x10, false, Vec::new(), BS_ENTITY),
    ];
    let unsent = BTreeSet::from([
        c_key.clone(),
        g_key.clone(),
        c_ew_key.clone(),
        c2_key.clone(),
        g2_key.clone(),
    ]);

    let taken = take_replacement_with(
        &b.view(),
        &b.kinds,
        &BTreeMap::new(),
        mid("a"),
        &v.carries[&mid("b")],
        &fresh_units,
        &unsent,
    )
    .expect("replacement with cascaded parent delete and stale direct mark succeeds");
    b.handle
        .apply(taken.into_change(&b.stamp(60)))
        .expect("replacement batch applies cleanly");

    let after = b.view();

    // C: deleted at target, preserved in version_beside, and TABLE_MARK gets mk_E's at=20
    // (by_retention=false), NOT stale mk_C (x, 10).
    assert!(after.get(&c_key).is_none(), "C deleted by cascaded mk_E");
    let c_mark_row = after
        .get(&mark_key_of(&c_key))
        .expect("C gets Mark::Deleted from mk_E");
    assert_ne!(
        c_mark_row.stamp, s_x10,
        "stale direct mk_C stamp (x, 10) must NOT land on C"
    );
    assert!(
        matches!(
            c_mark_row.read::<Mark>(),
            Some(Mark::Deleted {
                at: Moment(20),
                by_retention: false,
                ..
            })
        ),
        "C must get mk_E's Moment(20) non-retention Mark::Deleted, got {:?}",
        c_mark_row.read::<Mark>()
    );
    let c_vs = read_seen(&after, &c_key).expect("C versions_seen stands");
    assert_eq!(
        c_vs.deletes,
        BTreeSet::from([del_a20_id]),
        "C versions_seen.deletes must match mk_E (a, 20)"
    );
    let c_vb = version_beside_key(&c_key, VersionId::of_stamp(&s_b30));
    assert!(
        after.get(&c_vb).is_some(),
        "C's unsent write preserved in version_beside"
    );
    assert_eq!(
        after
            .get(&lineage_key(&c_vb))
            .and_then(|r| r.read::<Lineage>()),
        Some(c_lin)
    );
    assert_eq!(
        after
            .get(&holders_key(&c_vb))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_alice)
    );

    // G: NOT reached by mk_E; must NOT be destroyed or sealed by stale mk_C.
    let g_row = after
        .get(&g_key)
        .expect("G must stay cleanly alive when stale mk_C is dropped");
    assert_eq!(g_row.body, b"unsent-g-stays-alive");
    assert!(
        after.get(&mark_key_of(&g_key)).is_none(),
        "G must have no delete mark"
    );
    assert!(
        read_beside(&after, &g_key).is_empty(),
        "G must have no spurious version_beside"
    );
    let g_after_lin = lineage_of(&after, &g_key).expect("G keeps its lineage");
    assert_eq!(
        g_after_lin.sealed, None,
        "G must NOT be sealed by stale mk_C (by_retention=true)"
    );

    // C_ew: gets mk_E's Moment(20) mark and stale TABLE_DELETE_MARK at (x, 10) does NOT land.
    assert!(after.get(&c_ew_key).is_none());
    let c_ew_mark = after
        .get(&mark_key_of(&c_ew_key))
        .expect("C_ew gets Mark::Deleted from mk_E");
    assert_ne!(c_ew_mark.stamp, s_x10);
    assert!(matches!(
        c_ew_mark.read::<Mark>(),
        Some(Mark::Deleted { at: Moment(20), .. })
    ));
    assert!(
        after
            .get(&mark_key_in(TABLE_DELETE_MARK, &c_ew_key))
            .is_none(),
        "stale directly-lifted TABLE_DELETE_MARK for C_ew must NOT land"
    );

    // Case B (E2 -> C2 -> G2): stale mk_C2 sorted before mk_E2 must NOT stamp C2 or G2 with at=10.
    for (label, key) in [("C2", &c2_key), ("G2", &g2_key)] {
        assert!(after.get(key).is_none(), "{label} deleted by mk_E2");
        let mrow = after
            .get(&mark_key_of(key))
            .unwrap_or_else(|| panic!("{label}: Mark::Deleted must stand"));
        assert_ne!(
            mrow.stamp, s_x10,
            "{label}: must NOT get stale (x, 10) stamp"
        );
        assert!(
            matches!(
                mrow.read::<Mark>(),
                Some(Mark::Deleted { at: Moment(20), .. })
            ),
            "{label}: must get mk_E2's Moment(20) mark, got {:?}",
            mrow.read::<Mark>()
        );
        let vs = read_seen(&after, key).expect("versions_seen stands");
        assert_eq!(vs.deletes, BTreeSet::from([del_a20_id]));
    }
}

/// Defect 2 (HOLD-5, `archive.rs` & empty-store copies): When the live vault has NO existing
/// state for `target`, `approve_retained` (as well as owner `bring_in` and `land_into_empty`)
/// must STILL filter kept-out `target`, kept-out `version_beside` (and their lineage/holders
/// companions), and verbatim `versions_seen`, so a subsequent `receive` of settled-alive `(b, 5)`
/// lifts `(d, 20)` without resurrecting kept-out `(c, 10)` and `(a, 15)` is not suppressed.
#[test]
fn approve_retained_and_empty_copies_drop_kept_out_both_stand_beside_and_seen_with_empty_live_state()
 {
    use crate::copies::{
        BringIn, Fullness, ImageForm, KeyCustody, NoOpenForms, RestoreFacts, TakeOut,
        approve_retained, bring_in, land_into_empty, seal_image, take_out,
    };
    use crate::merge::DeleteMark;
    use core_secret::{FileKey, Keystore};
    use core_store::WriteHandle;

    let w = world("w1");
    let v = Vault::of(&["a", "b"]);
    let mut kinds_vec = Vec::new();
    kinds_vec.extend(core_rows::store::kinds());
    kinds_vec.extend(core_vault::kinds());
    kinds_vec.extend(core_memory::kinds());
    kinds_vec.extend(core_schedule::kinds());
    kinds_vec.extend(core_grant::kinds());
    kinds_vec.extend(crate::notion::kinds());
    kinds_vec.extend(pack_kinds());
    kinds_vec.push(KindDecl::new(BS_NOTE, BS_NOTE, Shape::Table).both_stand());
    kinds_vec.push(
        KindDecl::new(BS_ENTITY, TABLE_ENTITY, Shape::Entity { document: None })
            .read_by(ReaderRule::Holders)
            .both_stand(),
    );
    kinds_vec.push(KindDecl::new(BS_CLAIM, TABLE_CLAIM, Shape::Claim).both_stand());
    kinds_vec.push(KindDecl::new(BS_TASK, BS_TASK, Shape::Table).both_stand());

    let custody = KeyCustody::default();
    let facts = RestoreFacts {
        kinds: &kinds_vec,
        custody: &custody,
        now: Moment(100),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let fkey = FileKey::generate();

    let s_b5 = stamp_of("b", "owner", 5, "act-h5-d2a-b5");
    let s_c10 = stamp_of("c", "carol", 10, "act-h5-d2a-c10");
    let s_a15 = stamp_of("a", "alice", 15, "act-h5-d2a-a15");
    let s_d20 = stamp_of("d", "dave", 20, "act-h5-d2a-d20");
    let del_d20_id = VersionId::of_stamp(&s_d20);

    let ekey = entity_key(EntityId::of(&[b"h5-d2a-entity"]));
    let pkey = RowKey::new(BS_TASK, b"h5-d2a-plain".to_vec());

    let ent_b5_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "settled-alive-b5")).unwrap();
    let ent_a15_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "kept-out-a15")).unwrap();
    let ent_c10_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "kept-out-c10")).unwrap();
    let plain_b5_body = b"plain-settled-alive-b5".to_vec();
    let plain_a15_body = b"plain-kept-out-a15".to_vec();
    let plain_c10_body = b"plain-kept-out-c10".to_vec();

    let ent_b5_row = Row::new(BS_ENTITY, w, s_b5, ent_b5_body.clone());
    let ent_a15_row = Row::new(BS_ENTITY, w, s_a15, ent_a15_body.clone());
    let ent_c10_row = Row::new(BS_ENTITY, w, s_c10, ent_c10_body);
    let (ent_vb_c10_key, ent_vb_c10_outer) = version_beside_row(&ekey, &ent_c10_row);

    let plain_b5_row = Row::new(BS_TASK, w, s_b5, plain_b5_body.clone());
    let plain_a15_row = Row::new(BS_TASK, w, s_a15, plain_a15_body.clone());
    let plain_c10_row = Row::new(BS_TASK, w, s_c10, plain_c10_body);
    let (plain_vb_c10_key, plain_vb_c10_outer) = version_beside_row(&pkey, &plain_c10_row);

    let sample_lin = Lineage::default();
    let sample_holders = Holders {
        named: vec![Holder::Person(id("carol"))],
    };

    let populate_copy_source = |wh: &mut WriteHandle, vs_has_deletes: bool| {
        let mut inc_vs = VersionsSeen::default();
        inc_vs.record(id("a"), Moment(15));
        inc_vs.record(id("c"), Moment(10));
        inc_vs.record(id("d"), Moment(20));
        if vs_has_deletes {
            inc_vs.deletes.insert(del_d20_id);
        }
        // Kept-out targets (a, 15) with lineage & holders companions.
        wh.apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(ekey.clone(), BS_ENTITY, w, ent_a15_body.clone()))
                .put(Draft::of(lineage_key(&ekey), KIND_LINEAGE, w, &sample_lin))
                .put(Draft::of(
                    holders_key(&ekey),
                    KIND_HOLDERS,
                    w,
                    &sample_holders,
                ))
                .put(Draft::new(pkey.clone(), BS_TASK, w, plain_a15_body.clone()))
                .put(Draft::of(lineage_key(&pkey), KIND_LINEAGE, w, &sample_lin))
                .put(Draft::of(
                    holders_key(&pkey),
                    KIND_HOLDERS,
                    w,
                    &sample_holders,
                )),
            &s_a15,
        ))
        .unwrap();
        // Kept-out version_beside (c, 10) with lineage & holders companions.
        wh.apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    ent_vb_c10_key.clone(),
                    ent_vb_c10_outer.kind.clone(),
                    ent_vb_c10_outer.place,
                    ent_vb_c10_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&ent_vb_c10_key),
                    KIND_LINEAGE,
                    w,
                    &sample_lin,
                ))
                .put(Draft::of(
                    holders_key(&ent_vb_c10_key),
                    KIND_HOLDERS,
                    w,
                    &sample_holders,
                ))
                .put(Draft::new(
                    plain_vb_c10_key.clone(),
                    plain_vb_c10_outer.kind.clone(),
                    plain_vb_c10_outer.place,
                    plain_vb_c10_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&plain_vb_c10_key),
                    KIND_LINEAGE,
                    w,
                    &sample_lin,
                ))
                .put(Draft::of(
                    holders_key(&plain_vb_c10_key),
                    KIND_HOLDERS,
                    w,
                    &sample_holders,
                )),
            &s_c10,
        ))
        .unwrap();
        // Delete marks (d, 20) + versions_seen.
        wh.apply(Change::from_batch(
            Batch::new()
                .put(Draft::of(
                    mark_key_of(&ekey),
                    MEM_KIND_DELETE_MARK,
                    w,
                    &Mark::Deleted {
                        at: Moment(20),
                        by_retention: false,
                        parts: Vec::new(),
                        kind: Some(BS_ENTITY),
                    },
                ))
                .put(draft_in_form(
                    mark_key_in(TABLE_DELETE_MARK, &pkey),
                    KIND_DELETE_MARK,
                    w,
                    &DeleteMark {
                        at: Moment(20),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&ekey, w, &inc_vs))
                .put(seen_draft(&pkey, w, &inc_vs)),
            &s_d20,
        ))
        .unwrap();
    };

    let mut settled_b5_vs = VersionsSeen::default();
    settled_b5_vs.record(id("b"), Moment(5));
    settled_b5_vs.record(id("d"), Moment(20));

    let assert_clean_then_receive_b5_and_a15 = |label: &str, copy: &mut Copy| {
        let after = copy.view();
        for (klabel, key, vb_key, mk) in [
            ("entity", &ekey, &ent_vb_c10_key, mark_key_of(&ekey)),
            (
                "plain",
                &pkey,
                &plain_vb_c10_key,
                mark_key_in(TABLE_DELETE_MARK, &pkey),
            ),
        ] {
            assert!(
                after.get(key).is_none(),
                "{label}/{klabel}: kept-out target (a, 15) must NOT land"
            );
            assert!(
                after.get(&lineage_key(key)).is_none(),
                "{label}/{klabel}: kept-out target lineage must NOT land"
            );
            assert!(
                after.get(&holders_key(key)).is_none(),
                "{label}/{klabel}: kept-out target holders must NOT land"
            );
            assert!(
                after.get(vb_key).is_none() && read_beside(&after, key).is_empty(),
                "{label}/{klabel}: kept-out version_beside (c, 10) must NOT land"
            );
            assert!(
                after.get(&lineage_key(vb_key)).is_none(),
                "{label}/{klabel}: kept-out version_beside lineage must NOT land"
            );
            assert!(
                after.get(&holders_key(vb_key)).is_none(),
                "{label}/{klabel}: kept-out version_beside holders must NOT land"
            );
            assert!(
                after.get(&mk).is_some(),
                "{label}/{klabel}: delete mark (d, 20) must stand"
            );
            let vs = read_seen(&after, key)
                .unwrap_or_else(|| panic!("{label}/{klabel}: versions_seen stands"));
            assert_eq!(
                vs.seen.get(&id("a")),
                None,
                "{label}/{klabel}: seen[a] must NOT record kept-out (a, 15)"
            );
            assert_eq!(
                vs.seen.get(&id("c")),
                None,
                "{label}/{klabel}: seen[c] must NOT record kept-out (c, 10)"
            );
            assert_eq!(vs.seen.get(&id("d")), Some(&Moment(20)));
            assert_eq!(vs.deletes, BTreeSet::from([del_d20_id]));
        }

        // Subsequent receive of settled-alive (b, 5) lifts (d, 20) without resurrecting (c, 10).
        for (klabel, key, b5_row, a15_row, mk) in [
            (
                "entity",
                &ekey,
                &ent_b5_row,
                &ent_a15_row,
                mark_key_of(&ekey),
            ),
            (
                "plain",
                &pkey,
                &plain_b5_row,
                &plain_a15_row,
                mark_key_in(TABLE_DELETE_MARK, &pkey),
            ),
        ] {
            let sd = seen_draft(key, w, &settled_b5_vs);
            let srow = Row::new(sd.kind, sd.place, s_b5, sd.body);
            let u_b5 = Unit::Row(CarriedRow::new(
                key.clone(),
                b5_row.clone(),
                MergeRule::BothStand,
                vec![(seen_key(key), srow)],
            ));
            let h = handed_for(copy, &v, mid("a"));
            let view = copy.view();
            let taken = receive(&view, &u_b5, &h).expect("receive settled-alive (b, 5) succeeds");
            assert_eq!(taken.outcome, Outcome::Applied);
            copy.handle
                .apply(taken.into_change(&copy.stamp(70)))
                .expect("apply settled-alive (b, 5)");

            let after_b5 = copy.view();
            let win = after_b5
                .get(key)
                .unwrap_or_else(|| panic!("{label}/{klabel}: (b, 5) must stand as winner"));
            assert_eq!(
                win.stamp, s_b5,
                "{label}/{klabel}: (b, 5) must win; kept-out (c, 10) must NOT resurrect"
            );
            assert!(
                after_b5.get(&mk).is_none(),
                "{label}/{klabel}: delete mark (d, 20) lifted by settled-alive (b, 5)"
            );
            assert!(
                read_beside(&after_b5, key).is_empty(),
                "{label}/{klabel}: no kept-out (c, 10) in version_beside after lifting (d, 20)"
            );

            // Subsequent receive of (a, 15) must NOT be suppressed.
            let u_a15 = Unit::Row(CarriedRow::new(
                key.clone(),
                a15_row.clone(),
                MergeRule::BothStand,
                Vec::new(),
            ));
            let h2 = handed_for(copy, &v, mid("a"));
            let view2 = copy.view();
            let taken2 = receive(&view2, &u_a15, &h2).expect("receive (a, 15) succeeds");
            assert_eq!(
                taken2.outcome,
                Outcome::Applied,
                "{label}/{klabel}: (a, 15) must NOT be suppressed"
            );
            copy.handle
                .apply(taken2.into_change(&copy.stamp(80)))
                .expect("apply (a, 15)");
            let after_a15 = copy.view();
            assert_eq!(after_a15.get(key).unwrap().stamp, s_a15);
            assert_eq!(read_beside(&after_a15, key).len(), 1);
            assert_eq!(
                read_beside(&after_a15, key)[0].1,
                VersionId::of_stamp(&s_b5)
            );
        }
    };

    for vs_has_deletes in [true, false] {
        let mode = if vs_has_deletes {
            "vs_deletes_non_empty"
        } else {
            "vs_deletes_empty"
        };

        let mut src = copy_with_both_stand("arch-src");
        let mut ks = Keystore::in_memory();
        let owner = ks.generate();
        let chain = core_vault::start::start_a(&ks, &owner, [11; 32], Moment(1))
            .expect("start archive source vault");
        let rooting = chain
            .rooting_batch(&src.view())
            .expect("archive source rooting batch");
        src.write(1, rooting);
        populate_copy_source(&mut src.handle, vs_has_deletes);

        let out = TakeOut {
            kinds: &kinds_vec,
            open_forms: &NoOpenForms,
            secrets: &[],
            secrets_not_opened: &[],
            attached: &[],
            fullness: Fullness::ProvedFull,
            at: Moment(40),
            by: id("owner"),
        };
        let archive = take_out(&src.view(), &out, &ks, &owner)
            .expect("archive exports")
            .0;

        // 1. approve_retained into a live vault with NO state for ekey / pkey.
        {
            let mut live = copy_with_both_stand("b");
            let nobody = BTreeSet::new();
            let cx = BringIn {
                kinds: &kinds_vec,
                owner_keys: &nobody,
                now: Moment(45),
                by: id("owner"),
            };
            let brought = bring_in(&live.view(), &archive, &cx).expect("bring_in retains");
            live.handle
                .apply(Change::from_batch(
                    brought.batch(),
                    &stamp_of("b", "owner", 45, "act-h5-d2a-bring"),
                ))
                .expect("bring_in applies");
            let approved = approve_retained(&live.view(), brought.report.brought_back, &kinds_vec)
                .expect("approve_retained succeeds");
            live.handle
                .apply(approved.into_change(&stamp_of("b", "owner", 46, "act-h5-d2a-approve")))
                .expect("approved applies");
            assert_clean_then_receive_b5_and_a15(
                &format!("approve_retained_empty_live/{mode}"),
                &mut live,
            );
        }

        // 2. Owner bring_in into an empty store.
        {
            let mut empty = copy_with_both_stand("b");
            let owner_keys = BTreeSet::from([ks.public(&owner).expect("owner public key")]);
            let cx = BringIn {
                kinds: &kinds_vec,
                owner_keys: &owner_keys,
                now: Moment(45),
                by: id("owner"),
            };
            let brought = bring_in(&empty.view(), &archive, &cx).expect("owner bring_in succeeds");
            assert!(brought.report.own);
            empty
                .handle
                .apply(brought.into_change(&stamp_of("b", "owner", 45, "act-h5-d2a-own-bring")))
                .expect("owner bring_in applies");
            assert_clean_then_receive_b5_and_a15(&format!("own_bring_in/{mode}"), &mut empty);
        }

        // 3. land_into_empty (image.rs) into an empty store.
        {
            let mut empty = copy_with_both_stand("b");
            let image = seal_image(
                &src.view(),
                ImageForm::Backup,
                &kinds_vec,
                &fkey,
                None,
                Moment(40),
            )
            .expect("image seals");
            let landed =
                land_into_empty(&empty.view(), &image, &fkey, &facts).expect("land_into_empty ok");
            empty
                .handle
                .apply(landed.into_change(&stamp_of("b", "owner", 45, "act-h5-d2a-land")))
                .expect("land_into_empty applies");
            assert_clean_then_receive_b5_and_a15(&format!("land_into_empty/{mode}"), &mut empty);
        }
    }
}

/// Defect 2 (HOLD-5, `behind.rs`): `replacement_taken` must apply `marked_here` symmetrically to
/// ALL `BothStand` targets arriving in `fresh` — including targets ABSENT from `snapshot` and
/// targets ALREADY SENT in `snapshot` (not in `unsent`) — dropping kept-out `target`, kept-out
/// `version_beside` (and their companions), sanitizing `TABLE_VERSIONS_SEEN`, and preserving any
/// surviving non-kept-out `version_beside` entries.
#[test]
fn replacement_taken_drops_kept_out_both_stand_beside_and_seen_when_absent_or_already_sent() {
    use crate::merge::DeleteMark;
    use core_memory::Body;

    let w = world("w1");
    let v = Vault::of(&["a", "b"]);
    let kinds_reg = both_stand_kinds();

    let s_old3 = stamp_of("a", "alice", 3, "act-h5-d2b-old3");
    let s_b5 = stamp_of("b", "owner", 5, "act-h5-d2b-b5");
    let s_c10 = stamp_of("c", "carol", 10, "act-h5-d2b-c10");
    let s_a15 = stamp_of("a", "alice", 15, "act-h5-d2b-a15");
    let s_d20 = stamp_of("d", "dave", 20, "act-h5-d2b-d20");
    let s_e25 = stamp_of("e", "eve", 25, "act-h5-d2b-e25");
    let del_d20_id = VersionId::of_stamp(&s_d20);

    let ekey = entity_key(EntityId::of(&[b"h5-d2b-entity"]));
    let pkey = RowKey::new(BS_TASK, b"h5-d2b-plain".to_vec());
    let pkey_partial = RowKey::new(BS_TASK, b"h5-d2b-partial".to_vec());

    let ent_old3_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "sent-old3")).unwrap();
    let ent_b5_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "settled-alive-b5")).unwrap();
    let ent_a15_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "kept-out-a15")).unwrap();
    let ent_c10_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "kept-out-c10")).unwrap();
    let plain_old3_body = b"plain-sent-old3".to_vec();
    let plain_b5_body = b"plain-settled-alive-b5".to_vec();
    let plain_a15_body = b"plain-kept-out-a15".to_vec();
    let plain_c10_body = b"plain-kept-out-c10".to_vec();
    let plain_e25_body = b"plain-surviving-e25".to_vec();

    let ent_b5_row = Row::new(BS_ENTITY, w, s_b5, ent_b5_body.clone());
    let ent_a15_row = Row::new(BS_ENTITY, w, s_a15, ent_a15_body);
    let ent_c10_row = Row::new(BS_ENTITY, w, s_c10, ent_c10_body);
    let (ent_vb_c10_key, ent_vb_c10_outer) = version_beside_row(&ekey, &ent_c10_row);

    let plain_b5_row = Row::new(BS_TASK, w, s_b5, plain_b5_body.clone());
    let plain_a15_row = Row::new(BS_TASK, w, s_a15, plain_a15_body.clone());
    let plain_c10_row = Row::new(BS_TASK, w, s_c10, plain_c10_body.clone());
    let (plain_vb_c10_key, plain_vb_c10_outer) = version_beside_row(&pkey, &plain_c10_row);

    let partial_a15_row = Row::new(BS_TASK, w, s_a15, plain_a15_body);
    let partial_c10_row = Row::new(BS_TASK, w, s_c10, plain_c10_body);
    let partial_e25_row = Row::new(BS_TASK, w, s_e25, plain_e25_body.clone());
    let (partial_vb_c10_key, partial_vb_c10_outer) =
        version_beside_row(&pkey_partial, &partial_c10_row);
    let (partial_vb_e25_key, partial_vb_e25_outer) =
        version_beside_row(&pkey_partial, &partial_e25_row);

    let sample_lin = Lineage::default();
    let holders_carol = vec![Holder::Person(id("carol"))];
    let holders_eve = vec![Holder::Person(id("eve"))];

    let mut settled_b5_vs = VersionsSeen::default();
    settled_b5_vs.record(id("b"), Moment(5));
    settled_b5_vs.record(id("d"), Moment(20));

    for already_sent in [false, true] {
        for vs_has_deletes in [true, false] {
            let label = format!(
                "{}/{}",
                if already_sent {
                    "already_sent"
                } else {
                    "absent_from_snapshot"
                },
                if vs_has_deletes {
                    "vs_deletes_non_empty"
                } else {
                    "vs_deletes_empty"
                }
            );

            let mut live = copy_with_both_stand("b");
            if already_sent {
                let mut old_vs = VersionsSeen::default();
                old_vs.record(id("a"), Moment(3));
                old_vs.record(id("x"), Moment(2));
                live.handle
                    .apply(Change::from_batch(
                        Batch::new()
                            .put(Draft::new(
                                ekey.clone(),
                                BS_ENTITY,
                                w,
                                ent_old3_body.clone(),
                            ))
                            .put(Draft::of(lineage_key(&ekey), KIND_LINEAGE, w, &sample_lin))
                            .put(Draft::of(
                                holders_key(&ekey),
                                KIND_HOLDERS,
                                w,
                                &Holders {
                                    named: holders_carol.clone(),
                                },
                            ))
                            .put(seen_draft(&ekey, w, &old_vs))
                            .put(Draft::new(
                                pkey.clone(),
                                BS_TASK,
                                w,
                                plain_old3_body.clone(),
                            ))
                            .put(Draft::of(lineage_key(&pkey), KIND_LINEAGE, w, &sample_lin))
                            .put(Draft::of(
                                holders_key(&pkey),
                                KIND_HOLDERS,
                                w,
                                &Holders {
                                    named: holders_carol.clone(),
                                },
                            ))
                            .put(seen_draft(&pkey, w, &old_vs)),
                        &s_old3,
                    ))
                    .unwrap();
            }

            let fill = move_copy(
                &live.view(),
                mid("a"),
                BehindMove::Fill,
                BehindState::Behind,
                None,
            )
            .unwrap();
            live.write(51, fill);
            let behind = move_copy(
                &live.view(),
                mid("a"),
                BehindMove::FallBehindErase,
                BehindState::BehindErase,
                None,
            )
            .unwrap();
            live.write(52, behind);

            let mut inc_vs = VersionsSeen::default();
            inc_vs.record(id("a"), Moment(15));
            inc_vs.record(id("c"), Moment(10));
            inc_vs.record(id("d"), Moment(20));
            if vs_has_deletes {
                inc_vs.deletes.insert(del_d20_id);
            }
            let mut partial_vs = inc_vs.clone();
            partial_vs.record(id("e"), Moment(25));

            let ent_sd = seen_draft(&ekey, w, &inc_vs);
            let ent_srow = Row::new(ent_sd.kind, ent_sd.place, s_d20, ent_sd.body);
            let plain_sd = seen_draft(&pkey, w, &inc_vs);
            let plain_srow = Row::new(plain_sd.kind, plain_sd.place, s_d20, plain_sd.body);
            let partial_sd = seen_draft(&pkey_partial, w, &partial_vs);
            let partial_srow = Row::new(partial_sd.kind, partial_sd.place, s_e25, partial_sd.body);

            let ent_md = Draft::of(
                mark_key_of(&ekey),
                MEM_KIND_DELETE_MARK,
                w,
                &Mark::Deleted {
                    at: Moment(20),
                    by_retention: false,
                    parts: Vec::new(),
                    kind: Some(BS_ENTITY),
                },
            );
            let ent_mrow = Row::new(ent_md.kind, ent_md.place, s_d20, ent_md.body);
            let mk_rep_del = |key: &RowKey| {
                let d = draft_in_form(
                    mark_key_in(TABLE_DELETE_MARK, key),
                    KIND_DELETE_MARK,
                    w,
                    &DeleteMark {
                        at: Moment(20),
                        by_stamp: true,
                    },
                );
                Unit::DeleteMark(MarkUnit::new(
                    mark_key_in(TABLE_DELETE_MARK, key),
                    Row::new(d.kind, d.place, s_d20, d.body),
                ))
            };

            let fresh_units = vec![
                Unit::Row(CarriedRow::new(
                    ekey.clone(),
                    ent_a15_row.clone(),
                    MergeRule::BothStand,
                    vec![
                        (lineage_key(&ekey), lineage_row(w, s_a15, &sample_lin, None)),
                        (
                            holders_key(&ekey),
                            holders_row(w, s_a15, holders_carol.clone()),
                        ),
                        (ent_vb_c10_key.clone(), ent_vb_c10_outer.clone()),
                        (
                            lineage_key(&ent_vb_c10_key),
                            lineage_row(w, s_c10, &sample_lin, None),
                        ),
                        (
                            holders_key(&ent_vb_c10_key),
                            holders_row(w, s_c10, holders_carol.clone()),
                        ),
                        (seen_key(&ekey), ent_srow),
                    ],
                )),
                Unit::DeleteMark(MarkUnit::new(mark_key_of(&ekey), ent_mrow)),
                Unit::Row(CarriedRow::new(
                    pkey.clone(),
                    plain_a15_row.clone(),
                    MergeRule::BothStand,
                    vec![
                        (lineage_key(&pkey), lineage_row(w, s_a15, &sample_lin, None)),
                        (
                            holders_key(&pkey),
                            holders_row(w, s_a15, holders_carol.clone()),
                        ),
                        (plain_vb_c10_key.clone(), plain_vb_c10_outer.clone()),
                        (
                            lineage_key(&plain_vb_c10_key),
                            lineage_row(w, s_c10, &sample_lin, None),
                        ),
                        (
                            holders_key(&plain_vb_c10_key),
                            holders_row(w, s_c10, holders_carol.clone()),
                        ),
                        (seen_key(&pkey), plain_srow),
                    ],
                )),
                mk_rep_del(&pkey),
                Unit::Row(CarriedRow::new(
                    pkey_partial.clone(),
                    partial_a15_row.clone(),
                    MergeRule::BothStand,
                    vec![
                        (partial_vb_c10_key.clone(), partial_vb_c10_outer.clone()),
                        (
                            holders_key(&partial_vb_c10_key),
                            holders_row(w, s_c10, holders_carol.clone()),
                        ),
                        (partial_vb_e25_key.clone(), partial_vb_e25_outer.clone()),
                        (
                            holders_key(&partial_vb_e25_key),
                            holders_row(w, s_e25, holders_eve.clone()),
                        ),
                        (seen_key(&pkey_partial), partial_srow),
                    ],
                )),
                mk_rep_del(&pkey_partial),
            ];

            // Empty `unsent`: targets are either absent from snapshot or already sent!
            let unsent = BTreeSet::new();
            let taken = take_replacement_with(
                &live.view(),
                &kinds_reg,
                &BTreeMap::new(),
                mid("a"),
                &v.carries[&mid("b")],
                &fresh_units,
                &unsent,
            )
            .expect("take_replacement_with succeeds");
            live.handle
                .apply(taken.into_change(&live.stamp(60)))
                .expect("replacement applies");

            let after = live.view();
            for (klabel, key, vb_key, mk) in [
                ("entity", &ekey, &ent_vb_c10_key, mark_key_of(&ekey)),
                (
                    "plain",
                    &pkey,
                    &plain_vb_c10_key,
                    mark_key_in(TABLE_DELETE_MARK, &pkey),
                ),
            ] {
                assert!(
                    after.get(key).is_none(),
                    "{label}/{klabel}: kept-out (a, 15) must NOT land (and old sent row removed)"
                );
                assert!(
                    after.get(&lineage_key(key)).is_none(),
                    "{label}/{klabel}: target lineage must not remain"
                );
                assert!(
                    after.get(&holders_key(key)).is_none(),
                    "{label}/{klabel}: target holders must not remain"
                );
                assert!(
                    after.get(vb_key).is_none() && read_beside(&after, key).is_empty(),
                    "{label}/{klabel}: kept-out version_beside (c, 10) must NOT land"
                );
                assert!(
                    after.get(&lineage_key(vb_key)).is_none(),
                    "{label}/{klabel}: kept-out version_beside lineage must NOT land"
                );
                assert!(
                    after.get(&holders_key(vb_key)).is_none(),
                    "{label}/{klabel}: kept-out version_beside holders must NOT land"
                );
                assert!(
                    after.get(&mk).is_some(),
                    "{label}/{klabel}: delete mark (d, 20) must stand"
                );
                let vs = read_seen(&after, key)
                    .unwrap_or_else(|| panic!("{label}/{klabel}: sanitized versions_seen stands"));
                assert_eq!(
                    vs.seen.get(&id("a")),
                    None,
                    "{label}/{klabel}: seen[a] must NOT record kept-out (a, 15)"
                );
                assert_eq!(
                    vs.seen.get(&id("c")),
                    None,
                    "{label}/{klabel}: seen[c] must NOT record kept-out (c, 10)"
                );
                assert_eq!(vs.seen.get(&id("d")), Some(&Moment(20)));
                assert_eq!(vs.deletes, BTreeSet::from([del_d20_id]));
            }

            // Partial keep-out: (a, 15) and (c, 10) dropped; surviving (e, 25) stands in
            // version_beside with its holders, and seen records ONLY {d: 20, e: 25}.
            assert!(after.get(&pkey_partial).is_none());
            assert!(after.get(&partial_vb_c10_key).is_none());
            assert!(after.get(&holders_key(&partial_vb_c10_key)).is_none());
            let partial_beside = read_beside(&after, &pkey_partial);
            assert_eq!(partial_beside.len(), 1);
            assert_eq!(partial_beside[0].1, VersionId::of_stamp(&s_e25));
            assert_eq!(partial_beside[0].2.body, plain_e25_body);
            assert_eq!(
                after
                    .get(&holders_key(&partial_vb_e25_key))
                    .and_then(|r| r.body::<Holders>()),
                Some(Holders {
                    named: holders_eve.clone()
                })
            );
            let pvs = read_seen(&after, &pkey_partial).expect("partial versions_seen stands");
            assert_eq!(pvs.seen.get(&id("a")), None);
            assert_eq!(pvs.seen.get(&id("c")), None);
            assert_eq!(pvs.seen.get(&id("d")), Some(&Moment(20)));
            assert_eq!(pvs.seen.get(&id("e")), Some(&Moment(25)));
            assert_eq!(pvs.deletes, BTreeSet::from([del_d20_id]));

            // Subsequent receive of settled-alive (b, 5) makes (b, 5) winner without resurrecting
            // kept-out (c, 10), and subsequent receive of (a, 15) is not suppressed.
            for (klabel, key, b5_row, a15_row, mk) in [
                (
                    "entity",
                    &ekey,
                    &ent_b5_row,
                    &ent_a15_row,
                    mark_key_of(&ekey),
                ),
                (
                    "plain",
                    &pkey,
                    &plain_b5_row,
                    &plain_a15_row,
                    mark_key_in(TABLE_DELETE_MARK, &pkey),
                ),
            ] {
                let sd = seen_draft(key, w, &settled_b5_vs);
                let srow = Row::new(sd.kind, sd.place, s_b5, sd.body);
                let u_b5 = Unit::Row(CarriedRow::new(
                    key.clone(),
                    b5_row.clone(),
                    MergeRule::BothStand,
                    vec![(seen_key(key), srow)],
                ));
                let h = handed_for(&live, &v, mid("a"));
                let view = live.view();
                let taken = receive(&view, &u_b5, &h).expect("receive settled-alive (b, 5) ok");
                assert_eq!(taken.outcome, Outcome::Applied);
                live.handle
                    .apply(taken.into_change(&live.stamp(70)))
                    .expect("apply settled-alive (b, 5)");

                let after_b5 = live.view();
                let win = after_b5
                    .get(key)
                    .unwrap_or_else(|| panic!("{label}/{klabel}: (b, 5) must win"));
                assert_eq!(
                    win.stamp, s_b5,
                    "{label}/{klabel}: (b, 5) wins; kept-out (c, 10) must NOT resurrect"
                );
                assert!(after_b5.get(&mk).is_none());
                assert!(read_beside(&after_b5, key).is_empty());

                let u_a15 = Unit::Row(CarriedRow::new(
                    key.clone(),
                    a15_row.clone(),
                    MergeRule::BothStand,
                    Vec::new(),
                ));
                let h2 = handed_for(&live, &v, mid("a"));
                let view2 = live.view();
                let taken2 = receive(&view2, &u_a15, &h2).expect("receive (a, 15) ok");
                assert_eq!(
                    taken2.outcome,
                    Outcome::Applied,
                    "{label}/{klabel}: (a, 15) must NOT be suppressed"
                );
                live.handle
                    .apply(taken2.into_change(&live.stamp(80)))
                    .expect("apply (a, 15)");
                let after_a15 = live.view();
                assert_eq!(after_a15.get(key).unwrap().stamp, s_a15);
                assert_eq!(read_beside(&after_a15, key).len(), 1);
                assert_eq!(
                    read_beside(&after_a15, key)[0].1,
                    VersionId::of_stamp(&s_b5)
                );
            }
        }
    }
}

/// Finding 1 (HOLD-6): A sealed-only `BothStand` row (reached by `Mark::Deleted { by_retention: true }`
/// on a lineage source, so in `chain.reached` but NOT `chain.deleted`) must keep its `old_target`,
/// all `local_beside` versions (+ companions), and `old_sk` intact during `take_replacement_with`.
#[test]
fn replacement_taken_preserves_sealed_only_both_stand_beside_and_companions() {
    use core_memory::Body;

    let w = world("w1");
    let v = Vault::of(&["a", "b"]);
    let kinds_reg = both_stand_kinds();

    let s_src = stamp_of("a", "alice", 5, "act-h6-f1-src");
    let s_c10 = stamp_of("c", "carol", 10, "act-h6-f1-c10");
    let s_a15 = stamp_of("a", "alice", 15, "act-h6-f1-a15");
    let s_ret = stamp_of("a", "alice", 20, "act-h6-f1-ret");

    let src_key = entity_key(EntityId::of(&[b"h6-f1-source"]));
    let target = RowKey::new(BS_TASK, b"h6-f1-derived".to_vec());

    let src_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "source-entity")).unwrap();
    let a15_row = Row::new(BS_TASK, w, s_a15, b"derived-a15".to_vec());
    let c10_row = Row::new(BS_TASK, w, s_c10, b"concurrent-c10".to_vec());
    let (vb_c10_key, vb_c10_outer) = version_beside_row(&target, &c10_row);

    let derived_lin = Lineage {
        written_from: BTreeSet::from([src_key.clone()]),
        sources: BTreeMap::from([(src_key.clone(), SourceMark::Unknown)]),
        sealed: None,
        kept_levels: BTreeMap::new(),
    };
    let c10_lin = Lineage::default();
    let c10_holders = vec![Holder::Person(id("carol"))];

    let mut old_vs = VersionsSeen::default();
    old_vs.record(id("a"), Moment(15));
    old_vs.record(id("c"), Moment(10));

    let mut live = copy_with_both_stand("b");
    live.handle
        .apply(Change::from_batch(
            Batch::new().put(Draft::new(src_key.clone(), BS_ENTITY, w, src_body)),
            &s_src,
        ))
        .unwrap();
    live.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    vb_c10_key.clone(),
                    vb_c10_outer.kind.clone(),
                    vb_c10_outer.place,
                    vb_c10_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&vb_c10_key),
                    KIND_LINEAGE,
                    w,
                    &c10_lin,
                ))
                .put(Draft::of(
                    holders_key(&vb_c10_key),
                    KIND_HOLDERS,
                    w,
                    &Holders {
                        named: c10_holders.clone(),
                    },
                )),
            &s_c10,
        ))
        .unwrap();
    live.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(target.clone(), BS_TASK, w, a15_row.body.clone()))
                .put(Draft::of(
                    lineage_key(&target),
                    KIND_LINEAGE,
                    w,
                    &derived_lin,
                ))
                .put(seen_draft(&target, w, &old_vs)),
            &s_a15,
        ))
        .unwrap();

    let fill = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    live.write(30, fill);
    let behind = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    live.write(31, behind);

    let ret_mark_row = Row::new(
        MEM_KIND_DELETE_MARK,
        w,
        s_ret,
        postcard::to_allocvec(&Mark::Deleted {
            at: Moment(20),
            by_retention: true,
            parts: Vec::new(),
            kind: Some(BS_ENTITY),
        })
        .unwrap(),
    );
    let sk_d = seen_draft(&target, w, &old_vs);
    let sk_row = Row::new(sk_d.kind, sk_d.place, s_a15, sk_d.body);

    let fresh_units = vec![
        Unit::DeleteMark(MarkUnit::new(mark_key_of(&src_key), ret_mark_row)),
        Unit::Row(CarriedRow::new(
            target.clone(),
            a15_row.clone(),
            MergeRule::BothStand,
            vec![
                (
                    lineage_key(&target),
                    lineage_row(w, s_a15, &derived_lin, None),
                ),
                (vb_c10_key.clone(), vb_c10_outer.clone()),
                (
                    lineage_key(&vb_c10_key),
                    lineage_row(w, s_c10, &c10_lin, None),
                ),
                (
                    holders_key(&vb_c10_key),
                    holders_row(w, s_c10, c10_holders.clone()),
                ),
                (seen_key(&target), sk_row),
            ],
        )),
    ];

    let taken = take_replacement_with(
        &live.view(),
        &kinds_reg,
        &BTreeMap::new(),
        mid("a"),
        &v.carries[&mid("b")],
        &fresh_units,
        &BTreeSet::new(),
    )
    .expect("take_replacement_with succeeds");
    live.handle
        .apply(taken.into_change(&live.stamp(40)))
        .expect("replacement applies");

    let after = live.view();
    assert!(
        after.get(&src_key).is_none(),
        "source entity dropped by retention"
    );
    assert!(
        matches!(
            after
                .get(&mark_key_of(&src_key))
                .and_then(|r| r.read::<Mark>()),
            Some(Mark::Deleted {
                by_retention: true,
                ..
            })
        ),
        "retention delete mark stands on source"
    );
    assert_eq!(
        after.get(&target).expect("sealed target stays alive").stamp,
        s_a15
    );
    assert_eq!(
        lineage_of(&after, &target).and_then(|l| l.sealed),
        Some(SealCause::SourceDropped),
        "target lineage must be sealed by SourceDropped"
    );
    let kept_beside = read_beside(&after, &target);
    assert_eq!(
        kept_beside.len(),
        1,
        "sealed-only BothStand row must NOT lose local version_beside"
    );
    assert_eq!(kept_beside[0].0, vb_c10_key);
    assert_eq!(kept_beside[0].2.stamp, s_c10);
    assert!(
        after.get(&lineage_key(&vb_c10_key)).is_some(),
        "version_beside lineage companion preserved"
    );
    let kept_h = after
        .get(&holders_key(&vb_c10_key))
        .and_then(|r| r.body::<Holders>())
        .expect("version_beside holders companion preserved");
    assert_eq!(kept_h.named, c10_holders);
    let seen = read_seen(&after, &target).expect("old_sk preserved");
    assert_eq!(seen.seen.get(&id("a")), Some(&Moment(15)));
    assert_eq!(seen.seen.get(&id("c")), Some(&Moment(10)));
}

/// Finding 2 (HOLD-6): `other_both_stand_targets` must respect `carriage.admits` and `travels` —
/// never deleting or overwriting local `BothStand` state outside `carriage` (`old_target` or
/// `local_beside` in unadmitted places, or non-travelling local rows) or losing their companions
/// and `versions_seen` entries.
#[test]
fn replacement_taken_preserves_both_stand_versions_outside_carriage_and_non_travelling() {
    use crate::merge::DeleteMark;
    use crate::versions_beside::read_local_state;
    use core_memory::Body;

    let w = world("w1");
    let place_shared = Place {
        world: w.world,
        facet: Axis::One(id("facet-shared")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let place_secret = Place {
        world: w.world,
        facet: Axis::One(id("facet-secret")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let carriage = Carriage::at(&[place_shared]);

    const LOCAL_ONLY: Name = Name::new("local.only_item");
    let mut reg_builder = RegisterBuilder::new("kind");
    for (owner, ks) in [
        ("store", core_rows::store::kinds()),
        ("memory", core_memory::kinds()),
        ("replica", crate::notion::kinds()),
        ("vault", core_vault::kinds()),
        ("notes", {
            let mut ks = pack_kinds();
            ks.push(KindDecl::new(BS_NOTE, BS_NOTE, Shape::Table).both_stand());
            ks.push(
                KindDecl::new(BS_ENTITY, TABLE_ENTITY, Shape::Entity { document: None })
                    .read_by(ReaderRule::Holders)
                    .both_stand(),
            );
            ks
        }),
        (
            "tasks",
            vec![KindDecl::new(BS_TASK, BS_TASK, Shape::Table).both_stand()],
        ),
        (
            "local",
            vec![
                KindDecl::new(LOCAL_ONLY, LOCAL_ONLY, Shape::Table)
                    .stays_on_one_machine("local only"),
            ],
        ),
    ] {
        for k in ks {
            reg_builder
                .declare(&Name::new(owner), k.name.clone(), k)
                .unwrap();
        }
    }
    let kinds_reg = reg_builder.close();

    let (store, mut handle) = Store::open_in_memory();
    handle.set_kinds(&kinds_reg).unwrap();
    let mut live = Copy {
        me: mid("b"),
        store,
        handle,
        kinds: kinds_reg.clone(),
        clock: 0,
    };
    live.write(
        0,
        Batch::new().put(core_rows::store::storage_id_draft(id("storage of b"), w)),
    );

    let s_c8 = stamp_of("c", "carol", 8, "act-h6-f2-c8");
    let s_b10 = stamp_of("b", "bob", 10, "act-h6-f2-b10");
    let s_a15 = stamp_of("a", "alice", 15, "act-h6-f2-a15");
    let s_d20 = stamp_of("d", "dave", 20, "act-h6-f2-d20");
    let s_e25 = stamp_of("e", "eve", 25, "act-h6-f2-e25");
    let s_b30 = stamp_of("b", "bob", 30, "act-h6-f2-b30");
    let del_d20_id = VersionId::of_stamp(&s_d20);

    let secret_lin = Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..Lineage::default()
    };
    let secret_holders = vec![Holder::Person(id("bob"))];

    // Sub-case 2a: `old_target (b, 30)` in unadmitted `place_secret` (even unsent!) + `old_sk`,
    // while `fresh` for `place_shared` brings `TABLE_DELETE_MARK (d, 20)` + kept-out `(a, 15)` / `(c, 8)`.
    let k_del = RowKey::new(BS_TASK, b"h6-f2-secret-vs-del".to_vec());
    let mut k_del_old_vs = VersionsSeen::default();
    k_del_old_vs.record(id("b"), Moment(30));
    k_del_old_vs.record(id("z"), Moment(5));

    // Sub-case 2b: `old_target (b, 30)` in unadmitted `place_secret`, while `fresh` for
    // `place_shared` brings surviving `target (e, 25)` + kept-out `vb(c, 8)` + `TABLE_DELETE_MARK (d, 20)`.
    let k_win = RowKey::new(BS_TASK, b"h6-f2-secret-vs-win".to_vec());

    // Sub-case 2c: admitted `old_target (a, 15)` in `place_shared` + unadmitted `local_beside`
    // `vb(b, 10)` in `place_secret`, against `fresh` `TABLE_DELETE_MARK (d, 20)` + kept-out `(a, 15)`.
    let k_beside = RowKey::new(BS_TASK, b"h6-f2-secret-beside".to_vec());
    let k_beside_b10 = Row::new(BS_TASK, place_secret, s_b10, b"secret-beside-b10".to_vec());
    let (k_beside_vb_key, k_beside_vb_outer) = version_beside_row(&k_beside, &k_beside_b10);
    let mut k_beside_old_vs = VersionsSeen::default();
    k_beside_old_vs.record(id("a"), Moment(15));
    k_beside_old_vs.record(id("b"), Moment(10));

    // Sub-case 2d: non-travelling local `old_target (b, 30)` in admitted `place_shared`, while
    // `fresh` brings `TABLE_DELETE_MARK (d, 20)` + kept-out `(a, 15)` for the same key.
    let k_notravel = RowKey::new(LOCAL_ONLY, b"h6-f2-notravel".to_vec());

    live.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    k_del.clone(),
                    BS_TASK,
                    place_secret,
                    b"secret-b30-del".to_vec(),
                ))
                .put(Draft::of(
                    lineage_key(&k_del),
                    KIND_LINEAGE,
                    place_secret,
                    &secret_lin,
                ))
                .put(Draft::of(
                    holders_key(&k_del),
                    KIND_HOLDERS,
                    place_secret,
                    &Holders {
                        named: secret_holders.clone(),
                    },
                ))
                .put(seen_draft(&k_del, place_secret, &k_del_old_vs))
                .put(Draft::new(
                    k_win.clone(),
                    BS_TASK,
                    place_secret,
                    b"secret-b30-win".to_vec(),
                ))
                .put(Draft::of(
                    lineage_key(&k_win),
                    KIND_LINEAGE,
                    place_secret,
                    &secret_lin,
                ))
                .put(Draft::of(
                    holders_key(&k_win),
                    KIND_HOLDERS,
                    place_secret,
                    &Holders {
                        named: secret_holders.clone(),
                    },
                ))
                .put(Draft::new(
                    k_notravel.clone(),
                    LOCAL_ONLY,
                    place_shared,
                    b"local-only-b30".to_vec(),
                )),
            &s_b30,
        ))
        .unwrap();
    live.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    k_beside_vb_key.clone(),
                    k_beside_vb_outer.kind.clone(),
                    k_beside_vb_outer.place,
                    k_beside_vb_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&k_beside_vb_key),
                    KIND_LINEAGE,
                    place_secret,
                    &secret_lin,
                ))
                .put(Draft::of(
                    holders_key(&k_beside_vb_key),
                    KIND_HOLDERS,
                    place_secret,
                    &Holders {
                        named: secret_holders.clone(),
                    },
                )),
            &s_b10,
        ))
        .unwrap();
    live.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    k_beside.clone(),
                    BS_TASK,
                    place_shared,
                    b"shared-a15".to_vec(),
                ))
                .put(seen_draft(&k_beside, place_shared, &k_beside_old_vs)),
            &s_a15,
        ))
        .unwrap();

    let fill = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    live.write(40, fill);
    let behind = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    live.write(41, behind);

    let mk_rep_del = |k: &RowKey| {
        let d = draft_in_form(
            mark_key_in(TABLE_DELETE_MARK, k),
            KIND_DELETE_MARK,
            place_shared,
            &DeleteMark {
                at: Moment(20),
                by_stamp: true,
            },
        );
        Unit::DeleteMark(MarkUnit::new(
            d.key,
            Row::new(d.kind, d.place, s_d20, d.body),
        ))
    };
    let mk_sk = |k: &RowKey, vs: &VersionsSeen, stamp: Stamp| {
        let d = seen_draft(k, place_shared, vs);
        (d.key, Row::new(d.kind, d.place, stamp, d.body))
    };

    let mut del_inc_vs = VersionsSeen::default();
    del_inc_vs.record(id("a"), Moment(15));
    del_inc_vs.record(id("c"), Moment(8));
    del_inc_vs.record(id("d"), Moment(20));
    del_inc_vs.deletes.insert(del_d20_id);

    let mut win_inc_vs = VersionsSeen::default();
    win_inc_vs.record(id("e"), Moment(25));
    win_inc_vs.record(id("c"), Moment(8));

    let k_del_c8 = Row::new(BS_TASK, place_shared, s_c8, b"kept-out-c8".to_vec());
    let (k_del_vb_c8_key, k_del_vb_c8_outer) = version_beside_row(&k_del, &k_del_c8);
    let k_win_c8 = Row::new(BS_TASK, place_shared, s_c8, b"kept-out-c8".to_vec());
    let (k_win_vb_c8_key, k_win_vb_c8_outer) = version_beside_row(&k_win, &k_win_c8);

    let fresh_units = vec![
        // 2a: k_del
        Unit::Row(CarriedRow::new(
            k_del.clone(),
            Row::new(BS_TASK, place_shared, s_a15, b"kept-out-a15".to_vec()),
            MergeRule::BothStand,
            vec![
                (k_del_vb_c8_key, k_del_vb_c8_outer),
                mk_sk(&k_del, &del_inc_vs, s_d20),
            ],
        )),
        mk_rep_del(&k_del),
        // 2b: k_win
        Unit::Row(CarriedRow::new(
            k_win.clone(),
            Row::new(BS_TASK, place_shared, s_e25, b"shared-e25".to_vec()),
            MergeRule::BothStand,
            vec![
                (k_win_vb_c8_key, k_win_vb_c8_outer),
                mk_sk(&k_win, &win_inc_vs, s_e25),
            ],
        )),
        mk_rep_del(&k_win),
        // 2c: k_beside
        Unit::Row(CarriedRow::new(
            k_beside.clone(),
            Row::new(BS_TASK, place_shared, s_a15, b"shared-a15".to_vec()),
            MergeRule::BothStand,
            vec![mk_sk(&k_beside, &del_inc_vs, s_d20)],
        )),
        mk_rep_del(&k_beside),
        // 2d: k_notravel
        Unit::Row(CarriedRow::new(
            k_notravel.clone(),
            Row::new(BS_TASK, place_shared, s_a15, b"remote-a15".to_vec()),
            MergeRule::BothStand,
            vec![mk_sk(&k_notravel, &del_inc_vs, s_d20)],
        )),
        mk_rep_del(&k_notravel),
    ];

    // Mark `k_del` as unsent too (verifying `both_stand_unsent` skips `!in_part` and
    // `other_both_stand_targets` still preserves it!).
    let unsent = BTreeSet::from([k_del.clone()]);
    let taken = take_replacement_with(
        &live.view(),
        &kinds_reg,
        &BTreeMap::new(),
        mid("a"),
        &carriage,
        &fresh_units,
        &unsent,
    )
    .expect("take_replacement_with succeeds");
    live.handle
        .apply(taken.into_change(&live.stamp(50)))
        .expect("replacement applies");

    let after = live.view();

    // 2a assertions: (b, 30) in `place_secret` preserved alongside delete (d, 20), with companions
    // and non-superseded `old_sk` history (`b: 30`, `z: 5`) intact, and no kept-out `a`/`c`.
    let del_state = read_local_state(&after, &k_del);
    let b30_id = VersionId::of_stamp(&s_b30);
    assert!(
        del_state.versions.contains_key(&b30_id),
        "2a: unadmitted old_target (b, 30) must be preserved"
    );
    assert_eq!(del_state.versions[&b30_id].place, place_secret);
    assert_eq!(del_state.versions[&b30_id].body, b"secret-b30-del");
    let k_del_vb_b30 = version_beside_key(&k_del, b30_id);
    assert_eq!(
        lineage_of(&after, &k_del_vb_b30).and_then(|l| l.sealed),
        Some(SealCause::SourceRedacted),
        "2a: unadmitted old_target lineage companion preserved"
    );
    assert_eq!(
        after
            .get(&holders_key(&k_del_vb_b30))
            .and_then(|r| r.body::<Holders>())
            .unwrap()
            .named,
        secret_holders,
        "2a: unadmitted old_target holders companion preserved"
    );
    let k_del_seen = read_seen(&after, &k_del).expect("2a: versions_seen preserved");
    assert_eq!(k_del_seen.seen.get(&id("b")), Some(&Moment(30)));
    assert_eq!(k_del_seen.seen.get(&id("z")), Some(&Moment(5)));
    assert_eq!(k_del_seen.seen.get(&id("d")), Some(&Moment(20)));
    assert!(!k_del_seen.seen.contains_key(&id("a")));
    assert!(!k_del_seen.seen.contains_key(&id("c")));

    // 2b assertions: (b, 30) in `place_secret` stays winner at `k_win` (NOT overwritten by (e, 25)),
    // while surviving `(e, 25)` stands in `version_beside` and kept-out `(c, 8)` + stale `rep_mk` drop.
    let win_row = after
        .get(&k_win)
        .expect("2b: unadmitted old_target stays winner");
    assert_eq!(win_row.stamp, s_b30);
    assert_eq!(win_row.place, place_secret);
    assert_eq!(win_row.body, b"secret-b30-win");
    assert_eq!(
        lineage_of(&after, &k_win).and_then(|l| l.sealed),
        Some(SealCause::SourceRedacted)
    );
    let win_beside = read_beside(&after, &k_win);
    assert_eq!(win_beside.len(), 1);
    assert_eq!(win_beside[0].2.stamp, s_e25);
    assert!(after.get(&mark_key_in(TABLE_DELETE_MARK, &k_win)).is_none());
    let k_win_seen = read_seen(&after, &k_win).expect("2b: versions_seen");
    assert_eq!(k_win_seen.seen.get(&id("b")), Some(&Moment(30)));
    assert_eq!(k_win_seen.seen.get(&id("e")), Some(&Moment(25)));
    assert!(!k_win_seen.seen.contains_key(&id("c")));

    // 2c assertions: unadmitted `local_beside` `vb(b, 10)` in `place_secret` + companions survive!
    assert!(
        after.get(&k_beside).is_none(),
        "2c: admitted kept-out old_target removed"
    );
    let kept_beside = read_beside(&after, &k_beside);
    assert_eq!(
        kept_beside.len(),
        1,
        "2c: unadmitted local_beside vb(b, 10) must NOT be deleted"
    );
    assert_eq!(kept_beside[0].0, k_beside_vb_key);
    assert_eq!(kept_beside[0].2.place, place_secret);
    assert_eq!(kept_beside[0].2.body, b"secret-beside-b10");
    assert_eq!(
        lineage_of(&after, &k_beside_vb_key).and_then(|l| l.sealed),
        Some(SealCause::SourceRedacted),
        "2c: unadmitted local_beside lineage preserved"
    );
    assert_eq!(
        after
            .get(&holders_key(&k_beside_vb_key))
            .and_then(|r| r.body::<Holders>())
            .unwrap()
            .named,
        secret_holders,
        "2c: unadmitted local_beside holders preserved"
    );
    let k_beside_seen = read_seen(&after, &k_beside).expect("2c: versions_seen");
    assert_eq!(k_beside_seen.seen.get(&id("b")), Some(&Moment(10)));
    assert_eq!(k_beside_seen.seen.get(&id("d")), Some(&Moment(20)));
    assert!(!k_beside_seen.seen.contains_key(&id("a")));

    // 2d assertions: non-travelling local version `(b, 30)` preserved!
    let nt_state = read_local_state(&after, &k_notravel);
    assert!(
        nt_state.versions.contains_key(&b30_id),
        "2d: non-travelling local version must be preserved"
    );
    assert_eq!(nt_state.versions[&b30_id].body, b"local-only-b30");
}

/// Finding 3 (HOLD-6): When a surviving `winner` lands in `other_both_stand_targets` with
/// `deletes.is_empty()` and implicit `versions_seen`, stale `snapshot` `TABLE_DELETE_MARK`
/// (`rep_mk`) and stale `Mark::Deleted` (`mem_mk`) must be deleted so `units_for_peer` does not
/// emit a stale `Unit::DeleteMark` that demotes the winner to `version_beside` on peers.
#[test]
fn replacement_taken_deletes_stale_snapshot_delete_mark_and_roundtrips_for_peer() {
    use crate::merge::DeleteMark;

    let w = world("w1");
    let v = Vault::of(&["a", "b", "c"]);
    let kinds_reg = both_stand_kinds();

    let s_c10 = stamp_of("c", "carol", 10, "act-h6-f3-c10");
    let s_d20 = stamp_of("d", "dave", 20, "act-h6-f3-d20");
    let s_e25 = stamp_of("e", "eve", 25, "act-h6-f3-e25");
    let del_d20_id = VersionId::of_stamp(&s_d20);

    let pkey_kept = RowKey::new(BS_TASK, b"h6-f3-plain-kept".to_vec());
    let pkey_solo = RowKey::new(BS_TASK, b"h6-f3-plain-solo".to_vec());

    let mut old_vs = VersionsSeen::default();
    old_vs.record(id("d"), Moment(20));
    old_vs.deletes.insert(del_d20_id);

    let mut live = copy_with_both_stand("b");
    live.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(draft_in_form(
                    mark_key_in(TABLE_DELETE_MARK, &pkey_kept),
                    KIND_DELETE_MARK,
                    w,
                    &DeleteMark {
                        at: Moment(20),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&pkey_kept, w, &old_vs))
                .put(draft_in_form(
                    mark_key_in(TABLE_DELETE_MARK, &pkey_solo),
                    KIND_DELETE_MARK,
                    w,
                    &DeleteMark {
                        at: Moment(20),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&pkey_solo, w, &old_vs)),
            &s_d20,
        ))
        .unwrap();

    let fill = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    live.write(30, fill);
    let behind = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    live.write(31, behind);

    let e25_kept_row = Row::new(BS_TASK, w, s_e25, b"settled-e25-kept".to_vec());
    let c10_kept_row = Row::new(BS_TASK, w, s_c10, b"kept-out-c10".to_vec());
    let (vb_c10_key, vb_c10_outer) = version_beside_row(&pkey_kept, &c10_kept_row);
    let mut fresh_vs = VersionsSeen::default();
    fresh_vs.record(id("e"), Moment(25));
    fresh_vs.record(id("c"), Moment(10));
    let sk_d = seen_draft(&pkey_kept, w, &fresh_vs);
    let sk_row = Row::new(sk_d.kind, sk_d.place, s_e25, sk_d.body);

    let e25_solo_row = Row::new(BS_TASK, w, s_e25, b"settled-e25-solo".to_vec());

    let fresh_units = vec![
        Unit::Row(CarriedRow::new(
            pkey_kept.clone(),
            e25_kept_row.clone(),
            MergeRule::BothStand,
            vec![(vb_c10_key, vb_c10_outer), (seen_key(&pkey_kept), sk_row)],
        )),
        Unit::Row(CarriedRow::new(
            pkey_solo.clone(),
            e25_solo_row.clone(),
            MergeRule::BothStand,
            Vec::new(),
        )),
    ];

    let taken = take_replacement_with(
        &live.view(),
        &kinds_reg,
        &BTreeMap::new(),
        mid("a"),
        &v.carries[&mid("b")],
        &fresh_units,
        &BTreeSet::new(),
    )
    .expect("take_replacement_with succeeds");
    live.handle
        .apply(taken.into_change(&live.stamp(40)))
        .expect("replacement applies");

    let after = live.view();
    for (label, key, expected_body) in [
        (
            "with_kept_out_vb",
            &pkey_kept,
            b"settled-e25-kept".as_slice(),
        ),
        ("solo_winner", &pkey_solo, b"settled-e25-solo".as_slice()),
    ] {
        let row = after
            .get(key)
            .unwrap_or_else(|| panic!("{label}: settled winner (e, 25) must land"));
        assert_eq!(row.stamp, s_e25);
        assert_eq!(row.body, expected_body);
        assert!(
            after.get(&seen_key(key)).is_none(),
            "{label}: old_sk deleted (implicit for solo winner)"
        );
        assert!(
            after.get(&mark_key_in(TABLE_DELETE_MARK, key)).is_none(),
            "{label}: stale snapshot TABLE_DELETE_MARK must be deleted"
        );
        assert!(read_beside(&after, key).is_empty());
    }

    // Round-trip through `units_for_peer` -> `receive` on a fresh peer `c`.
    let units = units_for_peer(&after, &v.machines, &v.full(mid("c")), None);
    for key in [&pkey_kept, &pkey_solo] {
        assert!(
            !units
                .iter()
                .any(|u| matches!(u, Unit::DeleteMark(m) if m.marked().as_ref() == Some(key))),
            "for_peer must NOT emit a stale DeleteMark for {key:?}"
        );
    }
    let mut peer_c = copy_with_both_stand("c");
    for u in &units {
        if let Unit::Row(c) = u
            && (c.key == pkey_kept || c.key == pkey_solo)
        {
            let h = handed_for(&peer_c, &v, mid("b"));
            let view = peer_c.view();
            let t = receive(&view, u, &h).expect("peer receives settled winner");
            assert_eq!(t.outcome, Outcome::Applied);
            peer_c
                .handle
                .apply(t.into_change(&peer_c.stamp(50)))
                .unwrap();
        }
    }
    let c_view = peer_c.view();
    for key in [&pkey_kept, &pkey_solo] {
        assert_eq!(
            c_view.get(key).expect("peer holds winner live").stamp,
            s_e25
        );
        assert!(
            read_beside(&c_view, key).is_empty(),
            "peer must NOT demote winner to version_beside"
        );
        assert!(c_view.get(&mark_key_in(TABLE_DELETE_MARK, key)).is_none());
    }
}

/// Finding 4 (HOLD-6): When `target` is absent from `snapshot` and `fresh` carries `Mark::Erased`
/// at `mem_mk`, `other_both_stand_targets` must recognize the erase via `fresh_erased` and drop
/// `TABLE_VERSIONS_SEEN` / `TABLE_VERSION_BESIDE` / `target` in BOTH sub-cases:
/// (a) `Mark::Erased` + `target`/`vb` + `sk` with non-empty `vs.deletes`, and
/// (b) `Mark::Erased` + `sk` alone (without `target`/`vb`).
#[test]
fn replacement_taken_drops_versions_seen_when_fresh_erases_absent_target() {
    use crate::merge::DeleteMark;

    let w = world("w1");
    let v = Vault::of(&["a", "b"]);
    let kinds_reg = both_stand_kinds();

    let s_c10 = stamp_of("c", "carol", 10, "act-h6-f4-c10");
    let s_a15 = stamp_of("a", "alice", 15, "act-h6-f4-a15");
    let s_d20 = stamp_of("d", "dave", 20, "act-h6-f4-d20");
    let s_er = stamp_of("a", "alice", 30, "act-h6-f4-erase");
    let del_d20_id = VersionId::of_stamp(&s_d20);

    let key_with_rows = RowKey::new(BS_TASK, b"h6-f4-erased-with-rows".to_vec());
    let key_sk_only = RowKey::new(BS_TASK, b"h6-f4-erased-sk-only".to_vec());

    let mut live = copy_with_both_stand("b");
    // Both targets are ABSENT from `snapshot`.
    let fill = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    live.write(35, fill);
    let behind = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    live.write(36, behind);

    let mk_erase = |k: &RowKey| {
        let mark = Mark::Erased {
            at: Moment(30),
            case: k.clone(),
            stage: PresenceState::ErasedCompleteOnMachine,
            detail: None,
            kind: Some(BS_TASK),
        };
        Unit::EraseMark(MarkUnit::new(
            mark_key_of(k),
            Row::new(
                KIND_ERASE_MARK,
                w,
                s_er,
                postcard::to_allocvec(&mark).unwrap(),
            ),
        ))
    };

    let mut vs_with_deletes = VersionsSeen::default();
    vs_with_deletes.record(id("a"), Moment(15));
    vs_with_deletes.record(id("c"), Moment(10));
    vs_with_deletes.record(id("d"), Moment(20));
    vs_with_deletes.deletes.insert(del_d20_id);

    let a15_row = Row::new(BS_TASK, w, s_a15, b"erased-target".to_vec());
    let c10_row = Row::new(BS_TASK, w, s_c10, b"erased-vb".to_vec());
    let (vb_key, vb_outer) = version_beside_row(&key_with_rows, &c10_row);
    let sk_rows_d = seen_draft(&key_with_rows, w, &vs_with_deletes);
    let sk_rows = Row::new(sk_rows_d.kind, sk_rows_d.place, s_d20, sk_rows_d.body);

    let sk_only_d = seen_draft(&key_sk_only, w, &vs_with_deletes);
    let sk_only_row = Row::new(sk_only_d.kind, sk_only_d.place, s_d20, sk_only_d.body);
    let rep_del_d = draft_in_form(
        mark_key_in(TABLE_DELETE_MARK, &key_sk_only),
        KIND_DELETE_MARK,
        w,
        &DeleteMark {
            at: Moment(20),
            by_stamp: true,
        },
    );
    let rep_del_row = Row::new(rep_del_d.kind, rep_del_d.place, s_d20, rep_del_d.body);

    let fresh_units = vec![
        // Sub-case 4a: Mark::Erased + target + vb + sk (with non-empty vs.deletes)
        mk_erase(&key_with_rows),
        Unit::Row(CarriedRow::new(
            key_with_rows.clone(),
            a15_row,
            MergeRule::BothStand,
            vec![(vb_key, vb_outer), (seen_key(&key_with_rows), sk_rows)],
        )),
        // Sub-case 4b: Mark::Erased + sk alone (via DeleteMark carrying sk, no target/vb)
        mk_erase(&key_sk_only),
        Unit::DeleteMark(MarkUnit::with_beside(
            rep_del_d.key,
            rep_del_row,
            vec![(seen_key(&key_sk_only), sk_only_row)],
        )),
    ];

    let taken = take_replacement_with(
        &live.view(),
        &kinds_reg,
        &BTreeMap::new(),
        mid("a"),
        &v.carries[&mid("b")],
        &fresh_units,
        &BTreeSet::new(),
    )
    .expect("take_replacement_with succeeds");
    live.handle
        .apply(taken.into_change(&live.stamp(40)))
        .expect("replacement applies");

    let after = live.view();
    for (label, key) in [
        ("erased_with_rows_and_deletes", &key_with_rows),
        ("erased_with_sk_only", &key_sk_only),
    ] {
        assert!(
            matches!(
                after.get(&mark_key_of(key)).and_then(|r| r.read::<Mark>()),
                Some(Mark::Erased { .. })
            ),
            "{label}: Mark::Erased must stand"
        );
        assert!(after.get(key).is_none(), "{label}: target must not land");
        assert!(
            read_beside(&after, key).is_empty(),
            "{label}: version_beside must not land"
        );
        assert!(
            after.get(&seen_key(key)).is_none(),
            "{label}: TABLE_VERSIONS_SEEN must not land for an erased key"
        );
        assert!(
            after.get(&mark_key_in(TABLE_DELETE_MARK, key)).is_none(),
            "{label}: TABLE_DELETE_MARK must not land beside Mark::Erased"
        );
    }
}

/// Finding 5 (HOLD-6): Owner `bring_in` must NOT bypass `sanitize_empty_copy_both_stand` for
/// `FromOwnArchive::RetainedNotLive` `BothStand` kinds, and must route surviving
/// `TABLE_VERSION_BESIDE`, companions, and `TABLE_VERSIONS_SEEN` rows of those kinds to
/// `WhyRetained::KindRetainedNotLive` so nothing lands live before `approve_retained`,
/// `drop_retained` leaves zero live residue, and `approve_retained` cleanly merges all retained
/// `BothStand` rows.
#[test]
fn owner_bring_in_sanitizes_and_retains_both_stand_retained_not_live_rows() {
    use crate::copies::rows::{TABLE_RETAINED, WhyRetained, retained_rows};
    use crate::copies::{
        BringIn, Fullness, NoOpenForms, TakeOut, approve_retained, bring_in, drop_retained,
        take_out,
    };
    use crate::merge::DeleteMark;
    use core_memory::Body;
    use core_rows::store::FromOwnArchive;
    use core_secret::Keystore;

    const BS_RETAINED: Name = Name::new("finance.retained_both");
    let w = world("w1");

    let mut retained_decl = KindDecl::new(BS_RETAINED, BS_RETAINED, Shape::Table).both_stand();
    retained_decl.from_own_archive = FromOwnArchive::RetainedNotLive;

    let mut kinds_vec = Vec::new();
    kinds_vec.extend(core_rows::store::kinds());
    kinds_vec.extend(core_vault::kinds());
    kinds_vec.extend(core_memory::kinds());
    kinds_vec.extend(core_schedule::kinds());
    kinds_vec.extend(core_grant::kinds());
    kinds_vec.extend(crate::notion::kinds());
    kinds_vec.extend(pack_kinds());
    kinds_vec.push(KindDecl::new(BS_TASK, BS_TASK, Shape::Table).both_stand());
    kinds_vec.push(retained_decl.clone());

    let mut reg_builder = RegisterBuilder::new("kind");
    for (owner, ks) in [
        ("store", core_rows::store::kinds()),
        ("memory", core_memory::kinds()),
        ("replica", crate::notion::kinds()),
        ("vault", core_vault::kinds()),
        ("schedule", core_schedule::kinds()),
        ("grant", core_grant::kinds()),
        ("notes", pack_kinds()),
        (
            "tasks",
            vec![KindDecl::new(BS_TASK, BS_TASK, Shape::Table).both_stand()],
        ),
        ("finance", vec![retained_decl]),
    ] {
        for k in ks {
            reg_builder
                .declare(&Name::new(owner), k.name.clone(), k)
                .unwrap();
        }
    }
    let kinds_reg = reg_builder.close();

    let new_empty = |name: &str| {
        let (store, mut handle) = Store::open_in_memory();
        handle.set_kinds(&kinds_reg).unwrap();
        let mut copy = Copy {
            me: mid(name),
            store,
            handle,
            kinds: kinds_reg.clone(),
            clock: 0,
        };
        copy.write(
            0,
            Batch::new().put(core_rows::store::storage_id_draft(
                id(&format!("storage of {name}")),
                w,
            )),
        );
        copy
    };

    let s_c10 = stamp_of("c", "carol", 10, "act-h6-f5-c10");
    let s_a15 = stamp_of("a", "alice", 15, "act-h6-f5-a15");
    let s_d20 = stamp_of("d", "dave", 20, "act-h6-f5-d20");
    let s_b22 = stamp_of("b", "bob", 22, "act-h6-f5-b22");
    let s_e25 = stamp_of("e", "eve", 25, "act-h6-f5-e25");
    let s_f30 = stamp_of("f", "frank", 30, "act-h6-f5-f30");

    let k_kept = RowKey::new(BS_RETAINED, b"h6-f5-kept".to_vec());
    let k_erased = RowKey::new(BS_RETAINED, b"h6-f5-erased".to_vec());

    let e25_row = Row::new(BS_RETAINED, w, s_e25, b"kept-live-e25".to_vec());
    let b22_row = Row::new(BS_RETAINED, w, s_b22, b"kept-beside-b22".to_vec());
    let c10_row = Row::new(BS_RETAINED, w, s_c10, b"kept-out-c10".to_vec());
    let (vb_b22_key, vb_b22_outer) = version_beside_row(&k_kept, &b22_row);
    let (vb_c10_key, vb_c10_outer) = version_beside_row(&k_kept, &c10_row);

    let er_a15_row = Row::new(BS_RETAINED, w, s_a15, b"erased-a15".to_vec());
    let er_c10_row = Row::new(BS_RETAINED, w, s_c10, b"erased-c10".to_vec());
    let (er_vb_c10_key, er_vb_c10_outer) = version_beside_row(&k_erased, &er_c10_row);

    let lin_e25 = Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..Lineage::default()
    };
    let lin_b22 = Lineage::default();
    let holders_eve = vec![Holder::Person(id("eve"))];
    let holders_bob = vec![Holder::Person(id("bob"))];
    let holders_carol = vec![Holder::Person(id("carol"))];

    let mut kept_vs = VersionsSeen::default();
    kept_vs.record(id("e"), Moment(25));
    kept_vs.record(id("b"), Moment(22));
    kept_vs.record(id("c"), Moment(10));

    let mut erased_vs = VersionsSeen::default();
    erased_vs.record(id("a"), Moment(15));
    erased_vs.record(id("c"), Moment(10));

    let mut src = new_empty("arch-src");
    let mut ks = Keystore::in_memory();
    let owner = ks.generate();
    let chain = core_vault::start::start_a(&ks, &owner, [22; 32], Moment(1)).unwrap();
    let rooting = chain.rooting_batch(&src.view()).unwrap();
    src.write(1, rooting);

    // Populate source store with both `k_kept` (surviving e25 + b22, kept-out c10 + stale rep_mk d20)
    // and `k_erased` (a15 + c10 + companions + sk + Mark::Erased).
    src.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    vb_c10_key.clone(),
                    vb_c10_outer.kind.clone(),
                    vb_c10_outer.place,
                    vb_c10_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&vb_c10_key),
                    KIND_LINEAGE,
                    w,
                    &lin_b22,
                ))
                .put(Draft::of(
                    holders_key(&vb_c10_key),
                    KIND_HOLDERS,
                    w,
                    &Holders {
                        named: holders_carol.clone(),
                    },
                ))
                .put(Draft::new(
                    er_vb_c10_key.clone(),
                    er_vb_c10_outer.kind.clone(),
                    er_vb_c10_outer.place,
                    er_vb_c10_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&er_vb_c10_key),
                    KIND_LINEAGE,
                    w,
                    &lin_b22,
                ))
                .put(Draft::of(
                    holders_key(&er_vb_c10_key),
                    KIND_HOLDERS,
                    w,
                    &Holders {
                        named: holders_carol.clone(),
                    },
                )),
            &s_c10,
        ))
        .unwrap();
    src.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    k_erased.clone(),
                    BS_RETAINED,
                    w,
                    er_a15_row.body.clone(),
                ))
                .put(Draft::of(lineage_key(&k_erased), KIND_LINEAGE, w, &lin_b22))
                .put(Draft::of(
                    holders_key(&k_erased),
                    KIND_HOLDERS,
                    w,
                    &Holders {
                        named: holders_carol,
                    },
                ))
                .put(seen_draft(&k_erased, w, &erased_vs)),
            &s_a15,
        ))
        .unwrap();
    src.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(draft_in_form(
                    mark_key_in(TABLE_DELETE_MARK, &k_kept),
                    KIND_DELETE_MARK,
                    w,
                    &DeleteMark {
                        at: Moment(20),
                        by_stamp: true,
                    },
                ))
                .put(Draft::of(
                    mark_key_of(&k_erased),
                    KIND_ERASE_MARK,
                    w,
                    &Mark::Erased {
                        at: Moment(20),
                        case: k_erased.clone(),
                        stage: PresenceState::ErasedCompleteOnMachine,
                        detail: None,
                        kind: Some(BS_RETAINED),
                    },
                )),
            &s_d20,
        ))
        .unwrap();
    src.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    vb_b22_key.clone(),
                    vb_b22_outer.kind.clone(),
                    vb_b22_outer.place,
                    vb_b22_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&vb_b22_key),
                    KIND_LINEAGE,
                    w,
                    &lin_b22,
                ))
                .put(Draft::of(
                    holders_key(&vb_b22_key),
                    KIND_HOLDERS,
                    w,
                    &Holders {
                        named: holders_bob.clone(),
                    },
                )),
            &s_b22,
        ))
        .unwrap();
    src.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    k_kept.clone(),
                    BS_RETAINED,
                    w,
                    e25_row.body.clone(),
                ))
                .put(Draft::of(lineage_key(&k_kept), KIND_LINEAGE, w, &lin_e25))
                .put(Draft::of(
                    holders_key(&k_kept),
                    KIND_HOLDERS,
                    w,
                    &Holders {
                        named: holders_eve.clone(),
                    },
                ))
                .put(seen_draft(&k_kept, w, &kept_vs)),
            &s_e25,
        ))
        .unwrap();

    let out = TakeOut {
        kinds: &kinds_vec,
        open_forms: &NoOpenForms,
        secrets: &[],
        secrets_not_opened: &[],
        attached: &[],
        fullness: Fullness::ProvedFull,
        at: Moment(40),
        by: id("owner"),
    };
    let archive = take_out(&src.view(), &out, &ks, &owner)
        .expect("archive exports")
        .0;
    let owner_keys = BTreeSet::from([ks.public(&owner).expect("owner public key")]);

    let bring_owner_into = |name: &str| {
        let mut dst = new_empty(name);
        let cx = BringIn {
            kinds: &kinds_vec,
            owner_keys: &owner_keys,
            now: Moment(45),
            by: id("owner"),
        };
        let brought = bring_in(&dst.view(), &archive, &cx).expect("owner bring_in succeeds");
        assert!(brought.report.own);
        let brought_id = brought.report.brought_back;
        dst.handle
            .apply(brought.into_change(&stamp_of(name, "owner", 45, "act-h6-f5-bring")))
            .expect("owner bring_in applies");
        (dst, brought_id)
    };

    // 1. Verify NOTHING of `k_kept` or `k_erased` lands live after owner `bring_in`, and
    //    `drop_retained` leaves zero live residue.
    {
        let (mut dst, brought_id) = bring_owner_into("drop-dst");
        let mid_view = dst.view();

        // Live checks for `k_kept`: NOTHING live before approval!
        assert!(
            mid_view.get(&k_kept).is_none(),
            "k_kept target must not land live"
        );
        assert!(
            mid_view.get(&vb_b22_key).is_none(),
            "k_kept surviving version_beside must not land live"
        );
        assert!(
            mid_view.get(&vb_c10_key).is_none(),
            "k_kept kept-out version_beside must not land live"
        );
        assert!(
            mid_view.get(&seen_key(&k_kept)).is_none(),
            "k_kept versions_seen must not land live"
        );
        assert!(
            mid_view.get(&lineage_key(&k_kept)).is_none()
                && mid_view.get(&holders_key(&k_kept)).is_none()
                && mid_view.get(&lineage_key(&vb_b22_key)).is_none()
                && mid_view.get(&holders_key(&vb_b22_key)).is_none()
                && mid_view.get(&lineage_key(&vb_c10_key)).is_none()
                && mid_view.get(&holders_key(&vb_c10_key)).is_none(),
            "no k_kept companion may land live"
        );
        assert!(
            mid_view
                .get(&mark_key_in(TABLE_DELETE_MARK, &k_kept))
                .is_none(),
            "stale TABLE_DELETE_MARK stripped by sanitize_empty_copy_both_stand"
        );

        // Live checks for `k_erased`: Mark::Erased stands live; ZERO payload/meta live!
        assert!(
            matches!(
                mid_view
                    .get(&mark_key_of(&k_erased))
                    .and_then(|r| r.read::<Mark>()),
                Some(Mark::Erased { .. })
            ),
            "k_erased Mark::Erased must stand live"
        );
        assert!(mid_view.get(&k_erased).is_none());
        assert!(mid_view.get(&er_vb_c10_key).is_none());
        assert!(mid_view.get(&seen_key(&k_erased)).is_none());
        assert!(mid_view.get(&lineage_key(&k_erased)).is_none());
        assert!(mid_view.get(&holders_key(&k_erased)).is_none());

        // Inspect retained rows: ONLY sanitized `k_kept` rows (e25, b22, their companions, sk);
        // ZERO kept-out `c10` and ZERO `k_erased` rows (ME-9)!
        let retained = retained_rows(&mid_view, brought_id);
        let retained_keys: BTreeSet<RowKey> = retained.iter().map(|(_, r)| r.key.clone()).collect();
        for (_, r) in &retained {
            assert_eq!(r.why, WhyRetained::KindRetainedNotLive);
        }
        assert!(retained_keys.contains(&k_kept));
        assert!(retained_keys.contains(&lineage_key(&k_kept)));
        assert!(retained_keys.contains(&holders_key(&k_kept)));
        assert!(retained_keys.contains(&vb_b22_key));
        assert!(retained_keys.contains(&lineage_key(&vb_b22_key)));
        assert!(retained_keys.contains(&holders_key(&vb_b22_key)));
        assert!(retained_keys.contains(&seen_key(&k_kept)));
        assert!(
            !retained_keys.contains(&vb_c10_key),
            "kept-out vb_c10 must NOT be retained"
        );
        assert!(!retained_keys.contains(&lineage_key(&vb_c10_key)));
        assert!(!retained_keys.contains(&holders_key(&vb_c10_key)));
        assert!(
            !retained_keys.contains(&k_erased),
            "ME-9: erased target must NOT be retained"
        );
        assert!(
            !retained_keys.contains(&er_vb_c10_key),
            "ME-9: erased vb must NOT be retained"
        );
        assert!(
            !retained_keys.contains(&seen_key(&k_erased)),
            "ME-9: erased sk must NOT be retained"
        );

        let ret_sk = retained
            .iter()
            .find(|(_, r)| r.key == seen_key(&k_kept))
            .map(|(_, r)| {
                Row::new(r.kind.clone(), r.place, r.stamp, r.body.clone())
                    .read_in_form::<VersionsSeen>()
                    .expect("retained sk reads")
            })
            .expect("sanitized sk is retained");
        assert_eq!(ret_sk.seen.get(&id("e")), Some(&Moment(25)));
        assert_eq!(ret_sk.seen.get(&id("b")), Some(&Moment(22)));
        assert!(
            !ret_sk.seen.contains_key(&id("c")),
            "retained sk must NOT carry kept-out c:10"
        );

        // `drop_retained`: removes all retained rows and leaves zero live residue!
        let drop_batch = drop_retained(&dst.view(), brought_id).expect("drop_retained succeeds");
        dst.handle
            .apply(Change::from_batch(
                drop_batch,
                &stamp_of("drop-dst", "owner", 46, "act-h6-f5-drop"),
            ))
            .expect("drop applies");
        let after_drop = dst.view();
        assert!(after_drop.scan(&TABLE_RETAINED, b"").is_empty());
        assert!(after_drop.get(&k_kept).is_none());
        assert!(read_beside(&after_drop, &k_kept).is_empty());
        assert!(after_drop.get(&seen_key(&k_kept)).is_none());
        assert!(after_drop.get(&lineage_key(&k_kept)).is_none());
        assert!(after_drop.get(&holders_key(&k_kept)).is_none());
        assert!(after_drop.get(&lineage_key(&vb_b22_key)).is_none());
        assert!(after_drop.get(&holders_key(&vb_b22_key)).is_none());
    }

    // 2. `approve_retained` into empty live store cleanly lands all retained BothStand rows
    //    (target, version_beside, isolated companions, sanitized versions_seen).
    {
        let (mut dst, brought_id) = bring_owner_into("approve-empty");
        let approved =
            approve_retained(&dst.view(), brought_id, &kinds_vec).expect("approve_retained ok");
        dst.handle
            .apply(approved.into_change(&stamp_of("approve-empty", "owner", 46, "act-h6-f5-appr")))
            .expect("approve applies");

        let after = dst.view();
        assert!(after.scan(&TABLE_RETAINED, b"").is_empty());
        let win = after.get(&k_kept).expect("approved target stands");
        assert_eq!(win.stamp, s_e25);
        assert_eq!(win.body, b"kept-live-e25");
        assert_eq!(
            lineage_of(&after, &k_kept).and_then(|l| l.sealed),
            Some(SealCause::SourceRedacted)
        );
        assert_eq!(
            after
                .get(&holders_key(&k_kept))
                .and_then(|r| r.body::<Holders>())
                .unwrap()
                .named,
            holders_eve
        );
        let beside = read_beside(&after, &k_kept);
        assert_eq!(beside.len(), 1);
        assert_eq!(beside[0].0, vb_b22_key);
        assert_eq!(beside[0].2.stamp, s_b22);
        assert_eq!(
            after
                .get(&holders_key(&vb_b22_key))
                .and_then(|r| r.body::<Holders>())
                .unwrap()
                .named,
            holders_bob
        );
        let sk = read_seen(&after, &k_kept).expect("approved sk stands");
        assert_eq!(sk.seen.get(&id("e")), Some(&Moment(25)));
        assert_eq!(sk.seen.get(&id("b")), Some(&Moment(22)));
        assert!(!sk.seen.contains_key(&id("c")));
        assert!(after.get(&k_erased).is_none());
        assert!(after.get(&seen_key(&k_erased)).is_none());
    }

    // 3. `approve_retained` over a concurrent live write `(f, 30)` merges cleanly!
    {
        let (mut dst, brought_id) = bring_owner_into("approve-merge");
        dst.handle
            .apply(Change::from_batch(
                Batch::new().put(Draft::new(
                    k_kept.clone(),
                    BS_RETAINED,
                    w,
                    b"concurrent-live-f30".to_vec(),
                )),
                &s_f30,
            ))
            .unwrap();
        let approved = approve_retained(&dst.view(), brought_id, &kinds_vec)
            .expect("approve_retained merge ok");
        dst.handle
            .apply(approved.into_change(&stamp_of("approve-merge", "owner", 46, "act-h6-f5-mrg")))
            .expect("approve merge applies");

        let after = dst.view();
        assert_eq!(after.get(&k_kept).unwrap().stamp, s_f30);
        let beside = read_beside(&after, &k_kept);
        assert_eq!(
            beside.len(),
            2,
            "e25 and b22 both preserved beside live f30"
        );
        let sk = read_seen(&after, &k_kept).unwrap();
        assert_eq!(sk.seen.get(&id("f")), Some(&Moment(30)));
        assert_eq!(sk.seen.get(&id("e")), Some(&Moment(25)));
        assert_eq!(sk.seen.get(&id("b")), Some(&Moment(22)));
        assert!(!sk.seen.contains_key(&id("c")));
    }
}

fn assert_no_duplicate_row_writes(label: &str, change: &Change) {
    let mut seen_ops: BTreeSet<RowKey> = BTreeSet::new();
    for op in &change.ops {
        match op {
            core_rows::store::Op::Put { key, .. } | core_rows::store::Op::Delete { key } => {
                assert!(
                    seen_ops.insert(key.clone()),
                    "{label}: colliding duplicate row op for {key:?}"
                );
            }
            _ => {}
        }
    }
    let mut seen_expects: BTreeMap<RowKey, core_rows::store::Expected> = BTreeMap::new();
    for exp in &change.expects {
        if let Some(prev) = seen_expects.insert(exp.key.clone(), exp.is.clone()) {
            assert_eq!(
                prev, exp.is,
                "{label}: conflicting expectations for {:?}",
                exp.key
            );
            assert!(
                core_memory::index::INDEX_TABLES.contains(&exp.key.table),
                "{label}: duplicate non-index expectation for {:?}",
                exp.key
            );
        }
    }
}

/// Defect 1 (HOLD-7): An unadmitted `snapshot_delete_mark` (`TABLE_DELETE_MARK` or `TABLE_MARK`
/// `Mark::Deleted` outside `carriage`) with `old_target == None` and `local_beside == []` must
/// enter `local_outside_both_stand_state` (both when `old_sk == None` and when `old_sk` sits in
/// an admitted place), preserving the outside delete mark, placing concurrent `fresh` write
/// `(e, 25)` in `TABLE_VERSION_BESIDE`, and recording `deletes = {(d, 20)}` in `TABLE_VERSIONS_SEEN`.
#[test]
fn replacement_taken_preserves_unadmitted_snapshot_delete_mark_against_concurrent_write() {
    use crate::merge::DeleteMark;
    use crate::versions_beside::read_local_state;

    let w = world("w1");
    let place_shared = Place {
        world: w.world,
        facet: Axis::One(id("facet-shared-h7-d1")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let place_secret = Place {
        world: w.world,
        facet: Axis::One(id("facet-secret-h7-d1")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let carriage = Carriage::at(&[place_shared]);

    let s_d20 = stamp_of("d", "dave", 20, "act-h7-d1-d20");
    let s_e25 = stamp_of("e", "eve", 25, "act-h7-d1-e25");
    let del_d20_id = VersionId::of_stamp(&s_d20);
    let e25_id = VersionId::of_stamp(&s_e25);

    let k_rep_implicit = RowKey::new(BS_TASK, b"h7-d1-rep-implicit".to_vec());
    let k_rep_admitted_sk = RowKey::new(BS_TASK, b"h7-d1-rep-admitted-sk".to_vec());
    let k_mem_implicit = entity_key(EntityId::of(&[b"h7-d1-mem-implicit"]));
    let k_mem_admitted_sk = entity_key(EntityId::of(&[b"h7-d1-mem-admitted-sk"]));

    let mut admitted_old_vs = VersionsSeen::default();
    admitted_old_vs.record(id("d"), Moment(20));
    admitted_old_vs.record(id("z"), Moment(5));
    admitted_old_vs.deletes.insert(del_d20_id);

    let mut live = copy_with_both_stand("b");
    let kinds_reg = live.kinds.clone();
    live.handle
        .apply(Change::from_batch(
            Batch::new()
                // 1a: implicit single delete via TABLE_DELETE_MARK in unadmitted place_secret
                .put(draft_in_form(
                    mark_key_in(TABLE_DELETE_MARK, &k_rep_implicit),
                    KIND_DELETE_MARK,
                    place_secret,
                    &DeleteMark {
                        at: Moment(20),
                        by_stamp: true,
                    },
                ))
                // 1b: unadmitted TABLE_DELETE_MARK + admitted old_sk in place_shared
                .put(draft_in_form(
                    mark_key_in(TABLE_DELETE_MARK, &k_rep_admitted_sk),
                    KIND_DELETE_MARK,
                    place_secret,
                    &DeleteMark {
                        at: Moment(20),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(
                    &k_rep_admitted_sk,
                    place_shared,
                    &admitted_old_vs,
                ))
                // 1c: implicit single delete via TABLE_MARK Mark::Deleted in unadmitted place_secret
                .put(Draft::of(
                    mark_key_of(&k_mem_implicit),
                    MEM_KIND_DELETE_MARK,
                    place_secret,
                    &Mark::Deleted {
                        at: Moment(20),
                        by_retention: false,
                        parts: Vec::new(),
                        kind: Some(BS_ENTITY),
                    },
                ))
                // 1d: unadmitted TABLE_MARK Mark::Deleted + admitted old_sk in place_shared
                .put(Draft::of(
                    mark_key_of(&k_mem_admitted_sk),
                    MEM_KIND_DELETE_MARK,
                    place_secret,
                    &Mark::Deleted {
                        at: Moment(20),
                        by_retention: false,
                        parts: Vec::new(),
                        kind: Some(BS_ENTITY),
                    },
                ))
                .put(seen_draft(
                    &k_mem_admitted_sk,
                    place_shared,
                    &admitted_old_vs,
                )),
            &s_d20,
        ))
        .unwrap();

    let fill = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    live.write(30, fill);
    let behind = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    live.write(31, behind);

    let ent_e25_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "concurrent-e25")).unwrap();
    let fresh_units = vec![
        Unit::Row(CarriedRow::new(
            k_rep_implicit.clone(),
            Row::new(BS_TASK, place_shared, s_e25, b"rep-implicit-e25".to_vec()),
            MergeRule::BothStand,
            Vec::new(),
        )),
        Unit::Row(CarriedRow::new(
            k_rep_admitted_sk.clone(),
            Row::new(
                BS_TASK,
                place_shared,
                s_e25,
                b"rep-admitted-sk-e25".to_vec(),
            ),
            MergeRule::BothStand,
            Vec::new(),
        )),
        Unit::Row(CarriedRow::new(
            k_mem_implicit.clone(),
            Row::new(BS_ENTITY, place_shared, s_e25, ent_e25_body.clone()),
            MergeRule::BothStand,
            Vec::new(),
        )),
        Unit::Row(CarriedRow::new(
            k_mem_admitted_sk.clone(),
            Row::new(BS_ENTITY, place_shared, s_e25, ent_e25_body),
            MergeRule::BothStand,
            Vec::new(),
        )),
    ];

    let taken = take_replacement_with(
        &live.view(),
        &kinds_reg,
        &BTreeMap::new(),
        mid("a"),
        &carriage,
        &fresh_units,
        &BTreeSet::new(),
    )
    .expect("take_replacement_with succeeds");
    let change = taken.into_change(&live.stamp(40));
    assert_no_duplicate_row_writes("defect1", &change);
    live.handle.apply(change).expect("replacement applies");

    let after = live.view();
    for (label, key, mk, expect_z) in [
        (
            "rep_implicit",
            &k_rep_implicit,
            mark_key_in(TABLE_DELETE_MARK, &k_rep_implicit),
            false,
        ),
        (
            "rep_admitted_sk",
            &k_rep_admitted_sk,
            mark_key_in(TABLE_DELETE_MARK, &k_rep_admitted_sk),
            true,
        ),
        (
            "mem_implicit",
            &k_mem_implicit,
            mark_key_of(&k_mem_implicit),
            false,
        ),
        (
            "mem_admitted_sk",
            &k_mem_admitted_sk,
            mark_key_of(&k_mem_admitted_sk),
            true,
        ),
    ] {
        let mark_row = after
            .get(&mk)
            .unwrap_or_else(|| panic!("{label}: unadmitted delete mark in place_secret must stay"));
        assert_eq!(mark_row.place, place_secret);
        assert!(
            after.get(key).is_none(),
            "{label}: concurrent write (e, 25) must NOT land as sole live winner"
        );
        let beside = read_beside(&after, key);
        assert_eq!(
            beside.len(),
            1,
            "{label}: concurrent write (e, 25) must stand in TABLE_VERSION_BESIDE"
        );
        assert_eq!(beside[0].1, e25_id);
        assert_eq!(beside[0].2.place, place_shared);
        let vs = read_seen(&after, key)
            .unwrap_or_else(|| panic!("{label}: TABLE_VERSIONS_SEEN must stand"));
        assert_eq!(vs.deletes, BTreeSet::from([del_d20_id]));
        assert_eq!(vs.seen.get(&id("d")), Some(&Moment(20)));
        assert_eq!(vs.seen.get(&id("e")), Some(&Moment(25)));
        if expect_z {
            assert_eq!(vs.seen.get(&id("z")), Some(&Moment(5)));
        }
        let state = read_local_state(&after, key);
        assert_eq!(state.deletes, BTreeSet::from([del_d20_id]));
        assert!(state.versions.contains_key(&e25_id));
    }
}

/// Defect 2 (HOLD-7): Incoming `TABLE_MARK` `Mark::Deleted` (both direct with no `fresh_sk` and
/// parent-cascaded via `delete_arrived_with` into `chain.deleted`) must preserve local `BothStand`
/// rows outside `carriage` (migrating `old_target` with its lineage/holders to `version_beside`
/// and preserving `old_sk` for unadmitted `local_beside`) with zero `Store::apply` collision.
#[test]
fn replacement_taken_preserves_outside_both_stand_under_memory_delete_and_cascade() {
    use core_memory::Body;

    let w = world("w1");
    let place_shared = Place {
        world: w.world,
        facet: Axis::One(id("facet-shared-h7-d2")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let place_secret = Place {
        world: w.world,
        facet: Axis::One(id("facet-secret-h7-d2")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let carriage = Carriage::at(&[place_shared]);

    let s_b10 = stamp_of("b", "bob", 10, "act-h7-d2-b10");
    let s_a15 = stamp_of("a", "alice", 15, "act-h7-d2-a15");
    let s_d20 = stamp_of("d", "dave", 20, "act-h7-d2-d20");
    let s_b30 = stamp_of("b", "bob", 30, "act-h7-d2-b30");
    let s_b31 = stamp_of("b", "bob", 31, "act-h7-d2-b31");
    let del_d20_id = VersionId::of_stamp(&s_d20);
    let b10_id = VersionId::of_stamp(&s_b10);
    let b30_id = VersionId::of_stamp(&s_b30);
    let b31_id = VersionId::of_stamp(&s_b31);

    let secret_lin = Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..Lineage::default()
    };
    let secret_holders = vec![Holder::Person(id("bob"))];

    // 2a: direct TABLE_MARK Mark::Deleted (no fresh_sk) against unadmitted old_target (old_sk == None)
    let e_direct = entity_key(EntityId::of(&[b"h7-d2-direct-secret-entity"]));
    let e_direct_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "secret-direct-b30")).unwrap();

    // 2b: parent Entity Mark::Deleted cascading via delete_arrived_with into chain.deleted for
    // child BothStand Claim outside carriage (old_sk == None)
    let parent_eid = EntityId::of(&[b"h7-d2-parent-entity"]);
    let parent_key = entity_key(parent_eid);
    let parent_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "parent-shared")).unwrap();
    let child_claim =
        core_rows::memory::claim_key(parent_eid, ClaimId::of(&[b"h7-d2-child-claim"]));

    // 2c: old_target in_part (already sent) + unadmitted local_beside + old_sk in_part under
    // incoming direct TABLE_MARK Mark::Deleted (no fresh_sk)
    let e_mixed = entity_key(EntityId::of(&[b"h7-d2-mixed-entity"]));
    let e_mixed_shared_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "mixed-shared-a15")).unwrap();
    let e_mixed_secret_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "mixed-secret-b10")).unwrap();
    let e_mixed_secret_row = Row::new(BS_ENTITY, place_secret, s_b10, e_mixed_secret_body);
    let (e_mixed_vb_key, e_mixed_vb_outer) = version_beside_row(&e_mixed, &e_mixed_secret_row);
    let mut mixed_old_vs = VersionsSeen::default();
    mixed_old_vs.record(id("a"), Moment(15));
    mixed_old_vs.record(id("b"), Moment(10));
    mixed_old_vs.record(id("z"), Moment(5));

    let mut live = copy_with_both_stand("b");
    let kinds_reg = live.kinds.clone();
    live.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    e_direct.clone(),
                    BS_ENTITY,
                    place_secret,
                    e_direct_body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&e_direct),
                    KIND_LINEAGE,
                    place_secret,
                    &secret_lin,
                ))
                .put(Draft::of(
                    holders_key(&e_direct),
                    KIND_HOLDERS,
                    place_secret,
                    &Holders {
                        named: secret_holders.clone(),
                    },
                )),
            &s_b30,
        ))
        .unwrap();
    live.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    parent_key.clone(),
                    BS_ENTITY,
                    place_shared,
                    parent_body,
                ))
                .put(Draft::new(
                    e_mixed.clone(),
                    BS_ENTITY,
                    place_shared,
                    e_mixed_shared_body,
                ))
                .put(seen_draft(&e_mixed, place_shared, &mixed_old_vs)),
            &s_a15,
        ))
        .unwrap();
    live.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    child_claim.clone(),
                    BS_CLAIM,
                    place_secret,
                    b"secret-child-claim-b31".to_vec(),
                ))
                .put(Draft::of(
                    lineage_key(&child_claim),
                    KIND_LINEAGE,
                    place_secret,
                    &secret_lin,
                ))
                .put(Draft::of(
                    holders_key(&child_claim),
                    KIND_HOLDERS,
                    place_secret,
                    &Holders {
                        named: secret_holders.clone(),
                    },
                )),
            &s_b31,
        ))
        .unwrap();
    live.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::new(
                    e_mixed_vb_key.clone(),
                    e_mixed_vb_outer.kind.clone(),
                    e_mixed_vb_outer.place,
                    e_mixed_vb_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&e_mixed_vb_key),
                    KIND_LINEAGE,
                    place_secret,
                    &secret_lin,
                ))
                .put(Draft::of(
                    holders_key(&e_mixed_vb_key),
                    KIND_HOLDERS,
                    place_secret,
                    &Holders {
                        named: secret_holders.clone(),
                    },
                )),
            &s_b10,
        ))
        .unwrap();

    let fill = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    live.write(40, fill);
    let behind = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    live.write(41, behind);

    let mk_mem_del = |target: &RowKey, kind: Name| {
        let d = Draft::of(
            mark_key_of(target),
            MEM_KIND_DELETE_MARK,
            place_shared,
            &Mark::Deleted {
                at: Moment(20),
                by_retention: false,
                parts: Vec::new(),
                kind: Some(kind),
            },
        );
        Unit::DeleteMark(MarkUnit::new(
            mark_key_of(target),
            Row::new(d.kind, d.place, s_d20, d.body),
        ))
    };

    // No `fresh_sk` on any of the three delete marks (normal output of `unit_for_peer` for a
    // single implicit delete). Also mark `e_direct` as unsent to prove `!in_part` unsent works.
    let fresh_units = vec![
        mk_mem_del(&e_direct, BS_ENTITY),
        mk_mem_del(&parent_key, BS_ENTITY),
        mk_mem_del(&e_mixed, BS_ENTITY),
    ];
    let unsent = BTreeSet::from([e_direct.clone()]);
    let taken = take_replacement_with(
        &live.view(),
        &kinds_reg,
        &BTreeMap::new(),
        mid("a"),
        &carriage,
        &fresh_units,
        &unsent,
    )
    .expect("take_replacement_with succeeds");
    let change = taken.into_change(&live.stamp(50));
    assert_no_duplicate_row_writes("defect2", &change);
    live.handle.apply(change).expect("replacement applies");

    let after = live.view();

    // 2a: direct TABLE_MARK Mark::Deleted migrated unadmitted e_direct to version_beside
    assert!(after.get(&e_direct).is_none());
    assert!(matches!(
        after
            .get(&mark_key_of(&e_direct))
            .and_then(|r| r.read::<Mark>()),
        Some(Mark::Deleted { .. })
    ));
    let direct_beside = read_beside(&after, &e_direct);
    assert_eq!(direct_beside.len(), 1);
    assert_eq!(direct_beside[0].1, b30_id);
    assert_eq!(direct_beside[0].2.place, place_secret);
    assert_eq!(direct_beside[0].2.body, e_direct_body);
    let e_direct_vb = version_beside_key(&e_direct, b30_id);
    assert_eq!(
        lineage_of(&after, &e_direct_vb).and_then(|l| l.sealed),
        Some(SealCause::SourceRedacted)
    );
    assert_eq!(
        after
            .get(&holders_key(&e_direct_vb))
            .and_then(|r| r.body::<Holders>())
            .unwrap()
            .named,
        secret_holders
    );
    let direct_vs = read_seen(&after, &e_direct).expect("2a: TABLE_VERSIONS_SEEN written");
    assert_eq!(direct_vs.deletes, BTreeSet::from([del_d20_id]));
    assert_eq!(direct_vs.seen.get(&id("b")), Some(&Moment(30)));
    assert_eq!(direct_vs.seen.get(&id("d")), Some(&Moment(20)));

    // 2b: parent cascade via delete_arrived_with migrated unadmitted child_claim cleanly
    assert!(after.get(&parent_key).is_none());
    assert!(after.get(&child_claim).is_none());
    assert!(matches!(
        after
            .get(&mark_key_of(&child_claim))
            .and_then(|r| r.read::<Mark>()),
        Some(Mark::Deleted { .. })
    ));
    let child_beside = read_beside(&after, &child_claim);
    assert_eq!(child_beside.len(), 1);
    assert_eq!(child_beside[0].1, b31_id);
    assert_eq!(child_beside[0].2.place, place_secret);
    assert_eq!(child_beside[0].2.body, b"secret-child-claim-b31");
    let child_vb = version_beside_key(&child_claim, b31_id);
    assert_eq!(
        lineage_of(&after, &child_vb).and_then(|l| l.sealed),
        Some(SealCause::SourceRedacted)
    );
    assert_eq!(
        after
            .get(&holders_key(&child_vb))
            .and_then(|r| r.body::<Holders>())
            .unwrap()
            .named,
        secret_holders
    );
    let child_vs = read_seen(&after, &child_claim).expect("2b: child TABLE_VERSIONS_SEEN written");
    assert_eq!(
        child_vs.deletes,
        BTreeSet::from([del_d20_id]),
        "2b: child deletes must record real parent delete stamp (d, 20)"
    );
    assert_eq!(child_vs.seen.get(&id("b")), Some(&Moment(31)));
    assert_eq!(child_vs.seen.get(&id("d")), Some(&Moment(20)));

    // 2c: in_part old_target deleted, unadmitted local_beside & old_sk preserved cleanly
    assert!(after.get(&e_mixed).is_none());
    assert!(matches!(
        after
            .get(&mark_key_of(&e_mixed))
            .and_then(|r| r.read::<Mark>()),
        Some(Mark::Deleted { .. })
    ));
    let mixed_beside = read_beside(&after, &e_mixed);
    assert_eq!(mixed_beside.len(), 1);
    assert_eq!(mixed_beside[0].0, e_mixed_vb_key);
    assert_eq!(mixed_beside[0].1, b10_id);
    assert_eq!(mixed_beside[0].2.place, place_secret);
    assert_eq!(
        lineage_of(&after, &e_mixed_vb_key).and_then(|l| l.sealed),
        Some(SealCause::SourceRedacted)
    );
    assert_eq!(
        after
            .get(&holders_key(&e_mixed_vb_key))
            .and_then(|r| r.body::<Holders>())
            .unwrap()
            .named,
        secret_holders
    );
    let mixed_vs = read_seen(&after, &e_mixed)
        .expect("2c: old_sk must NOT be dropped under unadmitted version_beside");
    assert_eq!(mixed_vs.deletes, BTreeSet::from([del_d20_id]));
    assert_eq!(mixed_vs.seen.get(&id("b")), Some(&Moment(10)));
    assert_eq!(mixed_vs.seen.get(&id("d")), Some(&Moment(20)));
    assert_eq!(mixed_vs.seen.get(&id("z")), Some(&Moment(5)));
    assert!(!mixed_vs.seen.contains_key(&id("a")));
}

/// Defect 3 (HOLD-7): A sealed-only `local_beside` row (`old_vb_key` in `reached && !chain.deleted`
/// when its lineage source is dropped by `Mark::Deleted { by_retention: true }`) — and
/// symmetrically a sealed-only `target` — must commit cleanly without `Put`/`Put` or `Put`/`Delete`
/// batch collisions when surviving (Cases A & B) and must cancel `chain`'s sealed lineage write
/// and delete `old_vb_key` (+ companions) without leaving zombie `version_beside` rows when
/// superseded (Cases C & D).
#[test]
fn replacement_taken_handles_sealed_only_version_beside_without_collision_or_zombies() {
    use crate::merge::DeleteMark;
    use crate::versions_beside::read_local_state;
    use core_memory::Body;

    let w = world("w1");
    let v = Vault::of(&["a", "b"]);
    let kinds_reg = both_stand_kinds();

    let s_src = stamp_of("a", "alice", 5, "act-h7-d3-src");
    let s_x8 = stamp_of("x", "xavier", 8, "act-h7-d3-x8");
    let s_c10 = stamp_of("c", "carol", 10, "act-h7-d3-c10");
    let s_a15 = stamp_of("a", "alice", 15, "act-h7-d3-a15");
    let s_d20 = stamp_of("d", "dave", 20, "act-h7-d3-d20");
    let s_e25 = stamp_of("e", "eve", 25, "act-h7-d3-e25");
    let s_ret = stamp_of("a", "alice", 22, "act-h7-d3-ret");

    let src_key = entity_key(EntityId::of(&[b"h7-d3-source"]));
    let target = RowKey::new(BS_TASK, b"h7-d3-target".to_vec());
    let src_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "source-entity")).unwrap();

    let a15_row = Row::new(BS_TASK, w, s_a15, b"target-a15".to_vec());
    let c10_row = Row::new(BS_TASK, w, s_c10, b"derived-beside-c10".to_vec());
    let x8_row = Row::new(BS_TASK, w, s_x8, b"kept-out-x8".to_vec());
    let e25_row = Row::new(BS_TASK, w, s_e25, b"settled-winner-e25".to_vec());
    let (vb_c10_key, vb_c10_outer) = version_beside_row(&target, &c10_row);
    let (vb_x8_key, vb_x8_outer) = version_beside_row(&target, &x8_row);

    let unsealed_derived_lin = Lineage {
        written_from: BTreeSet::from([src_key.clone()]),
        sources: BTreeMap::from([(src_key.clone(), SourceMark::Unknown)]),
        sealed: None,
        kept_levels: BTreeMap::new(),
    };
    let peer_sealed_lin = Lineage {
        written_from: BTreeSet::from([src_key.clone()]),
        sources: BTreeMap::from([(src_key.clone(), SourceMark::Unknown)]),
        sealed: Some(SealCause::SourceDropped),
        kept_levels: BTreeMap::new(),
    };
    let c10_holders = vec![Holder::Person(id("carol"))];

    let mut old_vs = VersionsSeen::default();
    old_vs.record(id("a"), Moment(15));
    old_vs.record(id("c"), Moment(10));
    let sk_d = seen_draft(&target, w, &old_vs);
    let sk_row = Row::new(sk_d.kind, sk_d.place, s_a15, sk_d.body);

    let ret_mark_row = Row::new(
        MEM_KIND_DELETE_MARK,
        w,
        s_ret,
        postcard::to_allocvec(&Mark::Deleted {
            at: Moment(22),
            by_retention: true,
            parts: Vec::new(),
            kind: Some(BS_ENTITY),
        })
        .unwrap(),
    );

    let setup_vb_derived = |with_stale_rep_mk: bool| {
        let mut live = copy_with_both_stand("b");
        live.handle
            .apply(Change::from_batch(
                Batch::new().put(Draft::new(src_key.clone(), BS_ENTITY, w, src_body.clone())),
                &s_src,
            ))
            .unwrap();
        live.handle
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(
                        vb_c10_key.clone(),
                        vb_c10_outer.kind.clone(),
                        vb_c10_outer.place,
                        vb_c10_outer.body.clone(),
                    ))
                    .put(Draft::of(
                        lineage_key(&vb_c10_key),
                        KIND_LINEAGE,
                        w,
                        &unsealed_derived_lin,
                    ))
                    .put(Draft::of(
                        holders_key(&vb_c10_key),
                        KIND_HOLDERS,
                        w,
                        &Holders {
                            named: c10_holders.clone(),
                        },
                    )),
                &s_c10,
            ))
            .unwrap();
        if with_stale_rep_mk {
            let mut del_vs = VersionsSeen::default();
            del_vs.record(id("c"), Moment(10));
            del_vs.record(id("d"), Moment(20));
            del_vs.deletes.insert(VersionId::of_stamp(&s_d20));
            live.handle
                .apply(Change::from_batch(
                    Batch::new()
                        .put(draft_in_form(
                            mark_key_in(TABLE_DELETE_MARK, &target),
                            KIND_DELETE_MARK,
                            w,
                            &DeleteMark {
                                at: Moment(20),
                                by_stamp: true,
                            },
                        ))
                        .put(seen_draft(&target, w, &del_vs)),
                    &s_d20,
                ))
                .unwrap();
        } else {
            live.handle
                .apply(Change::from_batch(
                    Batch::new()
                        .put(Draft::new(target.clone(), BS_TASK, w, a15_row.body.clone()))
                        .put(seen_draft(&target, w, &old_vs)),
                    &s_a15,
                ))
                .unwrap();
        }
        let fill = move_copy(
            &live.view(),
            mid("a"),
            BehindMove::Fill,
            BehindState::Behind,
            None,
        )
        .unwrap();
        live.write(30, fill);
        let behind = move_copy(
            &live.view(),
            mid("a"),
            BehindMove::FallBehindErase,
            BehindState::BehindErase,
            None,
        )
        .unwrap();
        live.write(31, behind);
        live
    };

    // Case A: fresh brings retention delete on source + target + old_vb_key + sk + peer's
    // already-sealed lineage_key(&old_vb_key) -> single Put, Store::apply OK, sealed lineage stands.
    {
        let mut live = setup_vb_derived(false);
        let fresh_units = vec![
            Unit::DeleteMark(MarkUnit::new(mark_key_of(&src_key), ret_mark_row.clone())),
            Unit::Row(CarriedRow::new(
                target.clone(),
                a15_row.clone(),
                MergeRule::BothStand,
                vec![
                    (vb_c10_key.clone(), vb_c10_outer.clone()),
                    (
                        lineage_key(&vb_c10_key),
                        lineage_row(w, s_ret, &peer_sealed_lin, None),
                    ),
                    (
                        holders_key(&vb_c10_key),
                        holders_row(w, s_c10, c10_holders.clone()),
                    ),
                    (seen_key(&target), sk_row.clone()),
                ],
            )),
        ];
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &v.carries[&mid("b")],
            &fresh_units,
            &BTreeSet::new(),
        )
        .expect("Case A: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("defect3_case_a", &change);
        live.handle.apply(change).expect("Case A: Store::apply OK");

        let after = live.view();
        assert!(after.get(&src_key).is_none());
        assert_eq!(after.get(&target).unwrap().stamp, s_a15);
        assert_eq!(read_beside(&after, &target).len(), 1);
        assert_eq!(
            lineage_of(&after, &vb_c10_key).and_then(|l| l.sealed),
            Some(SealCause::SourceDropped)
        );
        assert_eq!(
            after
                .get(&holders_key(&vb_c10_key))
                .and_then(|r| r.body::<Holders>())
                .unwrap()
                .named,
            c10_holders
        );
        assert!(read_seen(&after, &target).is_some());
    }

    // Case B1: fresh brings retention delete on source + target + old_vb_key + sk WITHOUT
    // lineage_key(&old_vb_key) -> Store::apply OK, sealed lineage preserved, no Put+Delete collision.
    {
        let mut live = setup_vb_derived(false);
        let fresh_units = vec![
            Unit::DeleteMark(MarkUnit::new(mark_key_of(&src_key), ret_mark_row.clone())),
            Unit::Row(CarriedRow::new(
                target.clone(),
                a15_row.clone(),
                MergeRule::BothStand,
                vec![
                    (vb_c10_key.clone(), vb_c10_outer.clone()),
                    (
                        holders_key(&vb_c10_key),
                        holders_row(w, s_c10, c10_holders.clone()),
                    ),
                    (seen_key(&target), sk_row.clone()),
                ],
            )),
        ];
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &v.carries[&mid("b")],
            &fresh_units,
            &BTreeSet::new(),
        )
        .expect("Case B1: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("defect3_case_b1", &change);
        live.handle.apply(change).expect("Case B1: Store::apply OK");

        let after = live.view();
        assert!(after.get(&src_key).is_none());
        assert_eq!(read_beside(&after, &target).len(), 1);
        assert_eq!(
            lineage_of(&after, &vb_c10_key).and_then(|l| l.sealed),
            Some(SealCause::SourceDropped),
            "Case B1: old_vb_key sealed lineage must be preserved"
        );
        assert!(read_seen(&after, &target).is_some());
    }

    // Case B2: fresh brings ONLY retention delete on source (no target/old_vb_key/sk/lineage)
    // -> `reached` collector finds target via `parse_version_beside_key`, no Put+Delete collision,
    // old_vb_key's sealed lineage preserved cleanly.
    {
        let mut live = setup_vb_derived(false);
        let fresh_units = vec![Unit::DeleteMark(MarkUnit::new(
            mark_key_of(&src_key),
            ret_mark_row.clone(),
        ))];
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &v.carries[&mid("b")],
            &fresh_units,
            &BTreeSet::new(),
        )
        .expect("Case B2: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("defect3_case_b2", &change);
        live.handle.apply(change).expect("Case B2: Store::apply OK");

        let after = live.view();
        assert!(after.get(&src_key).is_none());
        assert_eq!(after.get(&target).unwrap().stamp, s_a15);
        assert_eq!(read_beside(&after, &target).len(), 1);
        assert_eq!(
            lineage_of(&after, &vb_c10_key).and_then(|l| l.sealed),
            Some(SealCause::SourceDropped),
            "Case B2: old_vb_key sealed lineage must be preserved"
        );
        assert!(read_seen(&after, &target).is_some());
    }

    // Case C1: retention delete on source + settled winner (e, 25) + kept-out (x, 8) & rep_mk
    // superseding old_vb_key -> old_vb_key + lineage + holders deleted (chain seal cancelled),
    // no zombie version_beside, read_local_state returns ONLY (e, 25).
    {
        let mut live = setup_vb_derived(false);
        let rep_d = draft_in_form(
            mark_key_in(TABLE_DELETE_MARK, &target),
            KIND_DELETE_MARK,
            w,
            &DeleteMark {
                at: Moment(20),
                by_stamp: true,
            },
        );
        let mut fresh_vs = VersionsSeen::default();
        fresh_vs.record(id("e"), Moment(25));
        fresh_vs.record(id("x"), Moment(8));
        let fsk_d = seen_draft(&target, w, &fresh_vs);
        let fresh_units = vec![
            Unit::DeleteMark(MarkUnit::new(mark_key_of(&src_key), ret_mark_row.clone())),
            Unit::Row(CarriedRow::new(
                target.clone(),
                e25_row.clone(),
                MergeRule::BothStand,
                vec![
                    (vb_x8_key.clone(), vb_x8_outer.clone()),
                    (
                        seen_key(&target),
                        Row::new(fsk_d.kind, fsk_d.place, s_e25, fsk_d.body),
                    ),
                ],
            )),
            Unit::DeleteMark(MarkUnit::new(
                mark_key_in(TABLE_DELETE_MARK, &target),
                Row::new(rep_d.kind, rep_d.place, s_d20, rep_d.body),
            )),
        ];
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &v.carries[&mid("b")],
            &fresh_units,
            &BTreeSet::new(),
        )
        .expect("Case C1: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("defect3_case_c1", &change);
        live.handle.apply(change).expect("Case C1: Store::apply OK");

        let after = live.view();
        assert_eq!(after.get(&target).unwrap().stamp, s_e25);
        assert!(
            after.get(&vb_c10_key).is_none(),
            "Case C1: no zombie old_vb_key"
        );
        assert!(after.get(&lineage_key(&vb_c10_key)).is_none());
        assert!(after.get(&holders_key(&vb_c10_key)).is_none());
        assert!(read_beside(&after, &target).is_empty());
        assert!(after.get(&seen_key(&target)).is_none());
        let state = read_local_state(&after, &target);
        assert_eq!(
            state.versions.keys().copied().collect::<Vec<_>>(),
            vec![VersionId::of_stamp(&s_e25)],
            "Case C1: read_local_state must NOT resurrect superseded c10"
        );
    }

    // Case C2: retention delete on source + settled solo winner (e, 25) against stale snapshot
    // rep_mk -> old_vb_key + lineage + holders deleted cleanly, stale rep_mk & old_sk deleted.
    {
        let mut live = setup_vb_derived(true);
        let fresh_units = vec![
            Unit::DeleteMark(MarkUnit::new(mark_key_of(&src_key), ret_mark_row.clone())),
            Unit::Row(CarriedRow::new(
                target.clone(),
                e25_row.clone(),
                MergeRule::BothStand,
                Vec::new(),
            )),
        ];
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &v.carries[&mid("b")],
            &fresh_units,
            &BTreeSet::new(),
        )
        .expect("Case C2: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("defect3_case_c2", &change);
        live.handle.apply(change).expect("Case C2: Store::apply OK");

        let after = live.view();
        assert_eq!(after.get(&target).unwrap().stamp, s_e25);
        assert!(
            after.get(&vb_c10_key).is_none(),
            "Case C2: no zombie old_vb_key"
        );
        assert!(after.get(&lineage_key(&vb_c10_key)).is_none());
        assert!(after.get(&holders_key(&vb_c10_key)).is_none());
        assert!(after.get(&seen_key(&target)).is_none());
        assert!(
            after
                .get(&mark_key_in(TABLE_DELETE_MARK, &target))
                .is_none()
        );
        let state = read_local_state(&after, &target);
        assert_eq!(
            state.versions.keys().copied().collect::<Vec<_>>(),
            vec![VersionId::of_stamp(&s_e25)]
        );
    }

    // Case D (symmetric target sealed-only superseded): old_target itself derived from src_key,
    // fresh brings retention delete on src_key + new settled winner (e, 25) superseding old_target
    // -> chain's pending sealed Put on lineage_key(&target) cancelled, Store::apply OK.
    {
        let mut live = copy_with_both_stand("b");
        live.handle
            .apply(Change::from_batch(
                Batch::new().put(Draft::new(src_key.clone(), BS_ENTITY, w, src_body)),
                &s_src,
            ))
            .unwrap();
        live.handle
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(target.clone(), BS_TASK, w, a15_row.body.clone()))
                    .put(Draft::of(
                        lineage_key(&target),
                        KIND_LINEAGE,
                        w,
                        &unsealed_derived_lin,
                    ))
                    .put(seen_draft(&target, w, &old_vs)),
                &s_a15,
            ))
            .unwrap();
        let fill = move_copy(
            &live.view(),
            mid("a"),
            BehindMove::Fill,
            BehindState::Behind,
            None,
        )
        .unwrap();
        live.write(30, fill);
        let behind = move_copy(
            &live.view(),
            mid("a"),
            BehindMove::FallBehindErase,
            BehindState::BehindErase,
            None,
        )
        .unwrap();
        live.write(31, behind);

        let fresh_units = vec![
            Unit::DeleteMark(MarkUnit::new(mark_key_of(&src_key), ret_mark_row)),
            Unit::Row(CarriedRow::new(
                target.clone(),
                e25_row,
                MergeRule::BothStand,
                Vec::new(),
            )),
        ];
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &v.carries[&mid("b")],
            &fresh_units,
            &BTreeSet::new(),
        )
        .expect("Case D: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("defect3_case_d", &change);
        live.handle.apply(change).expect("Case D: Store::apply OK");

        let after = live.view();
        assert_eq!(after.get(&target).unwrap().stamp, s_e25);
        assert!(after.get(&lineage_key(&target)).is_none());
        assert!(after.get(&seen_key(&target)).is_none());
        let state = read_local_state(&after, &target);
        assert_eq!(
            state.versions.keys().copied().collect::<Vec<_>>(),
            vec![VersionId::of_stamp(&s_e25)]
        );
    }
}

/// Finding 1 (HOLD-8): Admitted (`in_part`) `TABLE_MARK` `Mark::Deleted` at `target` must keep out
/// pre-delete / stale `fresh` `BothStand` rows and `fresh_beside` rows without being deleted as
/// stale or resurrecting the row, while unadmitted (`!in_part`) `TABLE_MARK` `Mark::Deleted`
/// continues to allow concurrent `fresh` writes to stand beside it in `TABLE_VERSION_BESIDE`.
#[test]
fn replacement_taken_preserves_admitted_memory_delete_mark_and_rejects_pre_delete_fresh() {
    let w = world("w1");
    let place_shared = Place {
        world: w.world,
        facet: Axis::One(id("facet-shared-h8-f1")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let place_secret = Place {
        world: w.world,
        facet: Axis::One(id("facet-secret-h8-f1")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let carriage = Carriage::at(&[place_shared]);

    let s_c8 = stamp_of("c", "carol", 8, "act-h8-f1-c8");
    let s_a10 = stamp_of("a", "alice", 10, "act-h8-f1-a10");
    let s_d20 = stamp_of("d", "dave", 20, "act-h8-f1-d20");
    let s_e25 = stamp_of("e", "eve", 25, "act-h8-f1-e25");
    let del_d20_id = VersionId::of_stamp(&s_d20);
    let e25_id = VersionId::of_stamp(&s_e25);

    let k_adm_solo = entity_key(EntityId::of(&[b"h8-f1-adm-solo"]));
    let k_adm_beside = entity_key(EntityId::of(&[b"h8-f1-adm-beside"]));
    let k_unadm = entity_key(EntityId::of(&[b"h8-f1-unadm"]));

    let mut del_vs = VersionsSeen::default();
    del_vs.record(id("d"), Moment(20));
    del_vs.deletes.insert(del_d20_id);

    let del_mark = Mark::Deleted {
        at: Moment(20),
        by_retention: false,
        parts: Vec::new(),
        kind: Some(BS_ENTITY),
    };

    let mut live = copy_with_both_stand("b");
    let kinds_reg = live.kinds.clone();
    live.handle
        .apply(Change::from_batch(
            Batch::new()
                .put(Draft::of(
                    mark_key_of(&k_adm_solo),
                    MEM_KIND_DELETE_MARK,
                    place_shared,
                    &del_mark,
                ))
                .put(Draft::of(
                    mark_key_of(&k_adm_beside),
                    MEM_KIND_DELETE_MARK,
                    place_shared,
                    &del_mark,
                ))
                .put(seen_draft(&k_adm_beside, place_shared, &del_vs))
                .put(Draft::of(
                    mark_key_of(&k_unadm),
                    MEM_KIND_DELETE_MARK,
                    place_secret,
                    &del_mark,
                )),
            &s_d20,
        ))
        .unwrap();

    let fill = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    live.write(30, fill);
    let behind = move_copy(
        &live.view(),
        mid("a"),
        BehindMove::FallBehindErase,
        BehindState::BehindErase,
        None,
    )
    .unwrap();
    live.write(31, behind);

    let ent_a10_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "pre-delete-a10")).unwrap();
    let ent_c8_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "pre-delete-beside-c8")).unwrap();
    let ent_e25_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "concurrent-unadm-e25")).unwrap();

    let a10_row = Row::new(BS_ENTITY, place_shared, s_a10, ent_a10_body);
    let c8_row = Row::new(BS_ENTITY, place_shared, s_c8, ent_c8_body);
    let (vb_c8_key, vb_c8_outer) = version_beside_row(&k_adm_beside, &c8_row);
    let mut fresh_beside_vs = VersionsSeen::default();
    fresh_beside_vs.record(id("a"), Moment(10));
    fresh_beside_vs.record(id("c"), Moment(8));
    let fsk_d = seen_draft(&k_adm_beside, place_shared, &fresh_beside_vs);
    let fsk_row = Row::new(fsk_d.kind, fsk_d.place, s_a10, fsk_d.body);
    let sample_lin = Lineage::default();
    let holders_carol = vec![Holder::Person(id("carol"))];

    let fresh_units = vec![
        // 1a: pre-delete row (a, 10) with no fresh_sk against admitted Mark::Deleted (d, 20)
        Unit::Row(CarriedRow::new(
            k_adm_solo.clone(),
            a10_row.clone(),
            MergeRule::BothStand,
            Vec::new(),
        )),
        // 1b: pre-delete row (a, 10) + fresh_beside (c, 8) + fresh_sk against admitted Mark::Deleted
        Unit::Row(CarriedRow::new(
            k_adm_beside.clone(),
            a10_row,
            MergeRule::BothStand,
            vec![
                (vb_c8_key.clone(), vb_c8_outer),
                (
                    lineage_key(&vb_c8_key),
                    lineage_row(place_shared, s_c8, &sample_lin, None),
                ),
                (
                    holders_key(&vb_c8_key),
                    holders_row(place_shared, s_c8, holders_carol),
                ),
                (seen_key(&k_adm_beside), fsk_row),
            ],
        )),
        // 1c: concurrent write (e, 25) against unadmitted (!in_part) Mark::Deleted (d, 20)
        Unit::Row(CarriedRow::new(
            k_unadm.clone(),
            Row::new(BS_ENTITY, place_shared, s_e25, ent_e25_body),
            MergeRule::BothStand,
            Vec::new(),
        )),
    ];

    let taken = take_replacement_with(
        &live.view(),
        &kinds_reg,
        &BTreeMap::new(),
        mid("a"),
        &carriage,
        &fresh_units,
        &BTreeSet::new(),
    )
    .expect("take_replacement_with succeeds");
    let change = taken.into_change(&live.stamp(40));
    assert_no_duplicate_row_writes("h8_finding1", &change);
    live.handle.apply(change).expect("Store::apply OK");

    let after = live.view();
    for (label, key) in [("adm_solo", &k_adm_solo), ("adm_beside", &k_adm_beside)] {
        let mk_row = after
            .get(&mark_key_of(key))
            .unwrap_or_else(|| panic!("{label}: admitted Mark::Deleted must remain intact"));
        assert_eq!(mk_row.place, place_shared);
        assert!(matches!(mk_row.read::<Mark>(), Some(Mark::Deleted { .. })));
        assert!(
            after.get(key).is_none(),
            "{label}: deleted BothStand row must NOT be resurrected"
        );
        assert!(
            read_beside(&after, key).is_empty(),
            "{label}: pre-delete fresh_beside must NOT land"
        );
        let vs = read_seen(&after, key).expect("versions_seen holds delete");
        assert_eq!(vs.deletes, BTreeSet::from([del_d20_id]));
        assert_eq!(vs.seen.get(&id("a")), None);
        assert_eq!(vs.seen.get(&id("c")), None);
        assert_eq!(vs.seen.get(&id("d")), Some(&Moment(20)));
    }
    assert!(after.get(&vb_c8_key).is_none());
    assert!(after.get(&lineage_key(&vb_c8_key)).is_none());
    assert!(after.get(&holders_key(&vb_c8_key)).is_none());

    // 1c: unadmitted Mark::Deleted stays in place_secret, concurrent (e, 25) stands beside
    let unadm_mk = after
        .get(&mark_key_of(&k_unadm))
        .expect("unadmitted Mark::Deleted must stay");
    assert_eq!(unadm_mk.place, place_secret);
    assert!(after.get(&k_unadm).is_none());
    let unadm_beside = read_beside(&after, &k_unadm);
    assert_eq!(unadm_beside.len(), 1);
    assert_eq!(unadm_beside[0].1, e25_id);
    assert_eq!(unadm_beside[0].2.place, place_shared);
    let unadm_vs = read_seen(&after, &k_unadm).expect("unadmitted versions_seen stands");
    assert_eq!(unadm_vs.deletes, BTreeSet::from([del_d20_id]));
    assert_eq!(unadm_vs.seen.get(&id("d")), Some(&Moment(20)));
    assert_eq!(unadm_vs.seen.get(&id("e")), Some(&Moment(25)));
}

/// Finding 2 (HOLD-8): When Phase 1 erases an unadmitted (`!in_part`) `local_beside` row
/// `old_vb_key` via `Mark::Erased` on its lineage source `src_key`, `old_vb_key` must NEVER enter
/// `KeyState`, NEVER be promoted to `target`, and NEVER remain in `version_beside` or
/// `versions_seen` — whether `fresh` omits `target`, carries an older version, carries a newer
/// version, or `target` is handled via `both_stand_unsent` or unadmitted `old_sk`.
#[test]
fn replacement_taken_never_resurrects_erased_unadmitted_version_beside() {
    use crate::versions_beside::read_local_state;

    let w = world("w1");
    let place_shared = Place {
        world: w.world,
        facet: Axis::One(id("facet-shared-h8-f2")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let place_secret = Place {
        world: w.world,
        facet: Axis::One(id("facet-secret-h8-f2")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let carriage = Carriage::at(&[place_shared]);
    let kinds_reg = both_stand_kinds();

    let s_src = stamp_of("a", "alice", 2, "act-h8-f2-src");
    let s_x5 = stamp_of("x", "xavier", 5, "act-h8-f2-x5");
    let s_c10 = stamp_of("c", "carol", 10, "act-h8-f2-c10");
    let s_a15 = stamp_of("a", "alice", 15, "act-h8-f2-a15");
    let s_e25 = stamp_of("e", "eve", 25, "act-h8-f2-e25");
    let s_erase = stamp_of("a", "alice", 30, "act-h8-f2-erase");

    let src_key = entity_key(EntityId::of(&[b"h8-f2-src-entity"]));
    let target = RowKey::new(BS_TASK, b"h8-f2-target".to_vec());
    let src_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "erased-source")).unwrap();

    let c10_secret_row = Row::new(
        BS_TASK,
        place_secret,
        s_c10,
        b"erased-secret-vb-c10".to_vec(),
    );
    let (old_vb_key, old_vb_outer) = version_beside_row(&target, &c10_secret_row);
    let derived_lin = Lineage {
        written_from: BTreeSet::from([src_key.clone()]),
        sources: BTreeMap::from([(src_key.clone(), SourceMark::Unknown)]),
        sealed: None,
        kept_levels: BTreeMap::new(),
    };
    let c10_holders = vec![Holder::Person(id("carol"))];

    let mut old_vs = VersionsSeen::default();
    old_vs.record(id("a"), Moment(15));
    old_vs.record(id("c"), Moment(10));

    let erase_mark = Mark::Erased {
        at: Moment(30),
        case: src_key.clone(),
        stage: PresenceState::ErasedCompleteOnMachine,
        detail: None,
        kind: Some(BS_ENTITY),
    };
    let erase_mark_row = Row::new(
        KIND_ERASE_MARK,
        place_shared,
        s_erase,
        postcard::to_allocvec(&erase_mark).unwrap(),
    );

    let setup = |target_place: Place, sk_place: Place| {
        let mut live = copy_with_both_stand("b");
        live.handle
            .apply(Change::from_batch(
                Batch::new().put(Draft::new(
                    src_key.clone(),
                    BS_ENTITY,
                    place_shared,
                    src_body.clone(),
                )),
                &s_src,
            ))
            .unwrap();
        live.handle
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(
                        old_vb_key.clone(),
                        old_vb_outer.kind.clone(),
                        old_vb_outer.place,
                        old_vb_outer.body.clone(),
                    ))
                    .put(Draft::of(
                        lineage_key(&old_vb_key),
                        KIND_LINEAGE,
                        place_secret,
                        &derived_lin,
                    ))
                    .put(Draft::of(
                        holders_key(&old_vb_key),
                        KIND_HOLDERS,
                        place_secret,
                        &Holders {
                            named: c10_holders.clone(),
                        },
                    )),
                &s_c10,
            ))
            .unwrap();
        live.handle
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(
                        target.clone(),
                        BS_TASK,
                        target_place,
                        b"old-target-a15".to_vec(),
                    ))
                    .put(seen_draft(&target, sk_place, &old_vs)),
                &s_a15,
            ))
            .unwrap();
        let fill = move_copy(
            &live.view(),
            mid("a"),
            BehindMove::Fill,
            BehindState::Behind,
            None,
        )
        .unwrap();
        live.write(35, fill);
        let behind = move_copy(
            &live.view(),
            mid("a"),
            BehindMove::FallBehindErase,
            BehindState::BehindErase,
            None,
        )
        .unwrap();
        live.write(36, behind);
        live
    };

    // 2a: fresh omits target -> old_vb_key erased, NEVER promoted to target, old_sk gone
    {
        let mut live = setup(place_shared, place_shared);
        let fresh_units = vec![Unit::EraseMark(MarkUnit::new(
            mark_key_of(&src_key),
            erase_mark_row.clone(),
        ))];
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &carriage,
            &fresh_units,
            &BTreeSet::new(),
        )
        .expect("2a: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("h8_f2_2a", &change);
        live.handle.apply(change).expect("2a: Store::apply OK");

        let after = live.view();
        assert!(after.get(&src_key).is_none());
        assert!(
            after.get(&target).is_none(),
            "2a: erased old_vb_key must NOT be resurrected live at target"
        );
        assert!(after.get(&old_vb_key).is_none());
        assert!(after.get(&lineage_key(&old_vb_key)).is_none());
        assert!(after.get(&holders_key(&old_vb_key)).is_none());
        assert!(matches!(
            after
                .get(&mark_key_of(&src_key))
                .and_then(|r| r.read::<Mark>()),
            Some(Mark::Erased { .. })
        ));
        assert!(read_beside(&after, &target).is_empty());
        assert!(read_seen(&after, &target).is_none());
    }

    // 2b: fresh carries older version (x, 5) -> target is (x, 5), old_vb_key erased & never wins
    {
        let mut live = setup(place_shared, place_shared);
        let fresh_units = vec![
            Unit::EraseMark(MarkUnit::new(mark_key_of(&src_key), erase_mark_row.clone())),
            Unit::Row(CarriedRow::new(
                target.clone(),
                Row::new(BS_TASK, place_shared, s_x5, b"older-fresh-x5".to_vec()),
                MergeRule::BothStand,
                Vec::new(),
            )),
        ];
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &carriage,
            &fresh_units,
            &BTreeSet::new(),
        )
        .expect("2b: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("h8_f2_2b", &change);
        live.handle.apply(change).expect("2b: Store::apply OK");

        let after = live.view();
        let row = after.get(&target).expect("2b: fresh (x, 5) stands");
        assert_eq!(row.stamp, s_x5);
        assert_eq!(row.body, b"older-fresh-x5");
        assert!(after.get(&old_vb_key).is_none());
        assert!(after.get(&lineage_key(&old_vb_key)).is_none());
        assert!(after.get(&holders_key(&old_vb_key)).is_none());
        assert!(matches!(
            after
                .get(&mark_key_of(&src_key))
                .and_then(|r| r.read::<Mark>()),
            Some(Mark::Erased { .. })
        ));
        assert!(read_beside(&after, &target).is_empty());
        assert!(read_seen(&after, &target).is_none());
        let state = read_local_state(&after, &target);
        assert_eq!(
            state.versions.keys().copied().collect::<Vec<_>>(),
            vec![VersionId::of_stamp(&s_x5)]
        );
    }

    // 2c: fresh carries newer version (e, 25) -> target is (e, 25), old_vb_key absent from beside/seen
    {
        let mut live = setup(place_shared, place_shared);
        let fresh_units = vec![
            Unit::EraseMark(MarkUnit::new(mark_key_of(&src_key), erase_mark_row.clone())),
            Unit::Row(CarriedRow::new(
                target.clone(),
                Row::new(BS_TASK, place_shared, s_e25, b"newer-fresh-e25".to_vec()),
                MergeRule::BothStand,
                Vec::new(),
            )),
        ];
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &carriage,
            &fresh_units,
            &BTreeSet::new(),
        )
        .expect("2c: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("h8_f2_2c", &change);
        live.handle.apply(change).expect("2c: Store::apply OK");

        let after = live.view();
        let row = after.get(&target).expect("2c: fresh (e, 25) stands");
        assert_eq!(row.stamp, s_e25);
        assert!(after.get(&old_vb_key).is_none());
        assert!(matches!(
            after
                .get(&mark_key_of(&src_key))
                .and_then(|r| r.read::<Mark>()),
            Some(Mark::Erased { .. })
        ));
        assert!(read_beside(&after, &target).is_empty());
        assert!(read_seen(&after, &target).is_none());
        let state = read_local_state(&after, &target);
        assert_eq!(
            state.versions.keys().copied().collect::<Vec<_>>(),
            vec![VersionId::of_stamp(&s_e25)]
        );
    }

    // 2d: unsent old_target alongside erased old_vb_key (`both_stand_unsent` path)
    {
        let mut live = setup(place_shared, place_shared);
        let fresh_units = vec![Unit::EraseMark(MarkUnit::new(
            mark_key_of(&src_key),
            erase_mark_row.clone(),
        ))];
        let unsent = BTreeSet::from([target.clone()]);
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &carriage,
            &fresh_units,
            &unsent,
        )
        .expect("2d: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("h8_f2_2d", &change);
        live.handle.apply(change).expect("2d: Store::apply OK");

        let after = live.view();
        assert_eq!(after.get(&target).unwrap().stamp, s_a15);
        assert!(after.get(&old_vb_key).is_none());
        assert!(matches!(
            after
                .get(&mark_key_of(&src_key))
                .and_then(|r| r.read::<Mark>()),
            Some(Mark::Erased { .. })
        ));
        assert!(read_beside(&after, &target).is_empty());
        assert!(read_seen(&after, &target).is_none());
    }

    // 2e: unadmitted old_target + unadmitted old_sk + erased old_vb_key, fresh omits target
    {
        let mut live = setup(place_secret, place_secret);
        let fresh_units = vec![Unit::EraseMark(MarkUnit::new(
            mark_key_of(&src_key),
            erase_mark_row,
        ))];
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &carriage,
            &fresh_units,
            &BTreeSet::new(),
        )
        .expect("2e: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("h8_f2_2e", &change);
        live.handle.apply(change).expect("2e: Store::apply OK");

        let after = live.view();
        let row = after.get(&target).expect("2e: unadmitted old_target stays");
        assert_eq!(row.stamp, s_a15);
        assert_eq!(row.place, place_secret);
        assert!(after.get(&old_vb_key).is_none());
        assert!(read_beside(&after, &target).is_empty());
        assert!(
            read_seen(&after, &target).is_none(),
            "2e: erased old_vb_key stamp (c, 10) must be clamped out of unadmitted old_sk"
        );
    }
}

/// Finding 3 (HOLD-8): Sealed-only `BothStand` rows in the `both_stand_unsent` pre-pass must
/// preserve `SealCause::SourceDropped` on every version staying or migrated between `target` and
/// `version_beside` and cancel any duplicate Phase 2 `chain` sealed-lineage write so `Store::apply`
/// never collides on `lineage_key`.
#[test]
fn replacement_taken_unsent_both_stand_preserves_retention_seals_without_collision() {
    use crate::merge::DeleteMark;

    let w = world("w1");
    let v = Vault::of(&["a", "b"]);
    let kinds_reg = both_stand_kinds();

    let s_src = stamp_of("a", "alice", 2, "act-h8-f3-src");
    let s_b10 = stamp_of("b", "bob", 10, "act-h8-f3-b10");
    let s_a12 = stamp_of("a", "alice", 12, "act-h8-f3-a12");
    let s_c15 = stamp_of("c", "carol", 15, "act-h8-f3-c15");
    let s_d20 = stamp_of("d", "dave", 20, "act-h8-f3-d20");
    let s_ret = stamp_of("a", "alice", 22, "act-h8-f3-ret");
    let s_e25 = stamp_of("e", "eve", 25, "act-h8-f3-e25");

    let src_key = entity_key(EntityId::of(&[b"h8-f3-ret-source"]));
    let src_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "retention-source")).unwrap();
    let other_src = RowKey::by_id(TABLE_RECORD, id("h8-f3-other-src"));

    let unsealed_derived_lin = Lineage {
        written_from: BTreeSet::from([src_key.clone()]),
        sources: BTreeMap::from([(src_key.clone(), SourceMark::Unknown)]),
        sealed: None,
        kept_levels: BTreeMap::new(),
    };
    let peer_sealed_lin = Lineage {
        written_from: BTreeSet::from([src_key.clone()]),
        sources: BTreeMap::from([(src_key.clone(), SourceMark::Unknown)]),
        sealed: Some(SealCause::SourceDropped),
        kept_levels: BTreeMap::new(),
    };
    let other_lin = Lineage {
        written_from: BTreeSet::from([other_src.clone()]),
        sources: BTreeMap::from([(other_src, SourceMark::Unknown)]),
        sealed: None,
        kept_levels: BTreeMap::new(),
    };
    let ret_mark_row = Row::new(
        MEM_KIND_DELETE_MARK,
        w,
        s_ret,
        postcard::to_allocvec(&Mark::Deleted {
            at: Moment(22),
            by_retention: true,
            parts: Vec::new(),
            kind: Some(BS_ENTITY),
        })
        .unwrap(),
    );

    let enter_behind_erase = |live: &mut Copy| {
        let fill = move_copy(
            &live.view(),
            mid("a"),
            BehindMove::Fill,
            BehindState::Behind,
            None,
        )
        .unwrap();
        live.write(30, fill);
        let behind = move_copy(
            &live.view(),
            mid("a"),
            BehindMove::FallBehindErase,
            BehindState::BehindErase,
            None,
        )
        .unwrap();
        live.write(31, behind);
    };

    // 3a: Unsent old_target pointing to retention-deleted source + newer concurrent fresh winner
    //     (both without fresh lineage and with fresh's own lineage) -> zero lineage_key collision
    //     AND demoted old_target in version_beside carries SealCause::SourceDropped.
    for with_fresh_lin in [false, true] {
        let target = RowKey::new(
            BS_TASK,
            if with_fresh_lin {
                b"h8-f3-3a-with-lin".to_vec()
            } else {
                b"h8-f3-3a-no-lin".to_vec()
            },
        );
        let b10_row = Row::new(BS_TASK, w, s_b10, b"unsent-derived-b10".to_vec());
        let e25_row = Row::new(BS_TASK, w, s_e25, b"fresh-winner-e25".to_vec());
        let (vb_b10_key, _) = version_beside_row(&target, &b10_row);

        let mut live = copy_with_both_stand("b");
        live.handle
            .apply(Change::from_batch(
                Batch::new().put(Draft::new(src_key.clone(), BS_ENTITY, w, src_body.clone())),
                &s_src,
            ))
            .unwrap();
        live.handle
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(target.clone(), BS_TASK, w, b10_row.body.clone()))
                    .put(Draft::of(
                        lineage_key(&target),
                        KIND_LINEAGE,
                        w,
                        &unsealed_derived_lin,
                    )),
                &s_b10,
            ))
            .unwrap();
        enter_behind_erase(&mut live);

        let with_rows = if with_fresh_lin {
            vec![(
                lineage_key(&target),
                lineage_row(w, s_e25, &other_lin, None),
            )]
        } else {
            Vec::new()
        };
        let fresh_units = vec![
            Unit::DeleteMark(MarkUnit::new(mark_key_of(&src_key), ret_mark_row.clone())),
            Unit::Row(CarriedRow::new(
                target.clone(),
                e25_row,
                MergeRule::BothStand,
                with_rows,
            )),
        ];
        let unsent = BTreeSet::from([target.clone()]);
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &v.carries[&mid("b")],
            &fresh_units,
            &unsent,
        )
        .expect("3a: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("h8_f3_3a", &change);
        live.handle.apply(change).expect("3a: Store::apply OK");

        let after = live.view();
        assert_eq!(after.get(&target).unwrap().stamp, s_e25);
        if with_fresh_lin {
            assert_eq!(lineage_of(&after, &target), Some(other_lin.clone()));
        } else {
            assert!(after.get(&lineage_key(&target)).is_none());
        }
        let beside = read_beside(&after, &target);
        assert_eq!(beside.len(), 1);
        assert_eq!(beside[0].0, vb_b10_key);
        assert_eq!(
            lineage_of(&after, &vb_b10_key).and_then(|l| l.sealed),
            Some(SealCause::SourceDropped),
            "3a: demoted unsent old_target in version_beside must carry SourceDropped"
        );
    }

    // 3b: Unsent target AND kept local_beside with unsealed local lineage + fresh carrying peer's
    //     already-sealed lineage -> zero lineage_key collision AND sealed lineage preserved.
    {
        let target_self = RowKey::new(BS_TASK, b"h8-f3-3b-target".to_vec());
        let target_vb = RowKey::new(BS_TASK, b"h8-f3-3b-beside".to_vec());
        let c15_row = Row::new(BS_TASK, w, s_c15, b"unsent-target-c15".to_vec());
        let b10_row = Row::new(BS_TASK, w, s_b10, b"beside-derived-b10".to_vec());
        let (vb_b10_key, vb_b10_outer) = version_beside_row(&target_vb, &b10_row);

        let mut vb_vs = VersionsSeen::default();
        vb_vs.record(id("c"), Moment(15));
        vb_vs.record(id("b"), Moment(10));
        let vb_sk_d = seen_draft(&target_vb, w, &vb_vs);
        let vb_sk_row = Row::new(vb_sk_d.kind, vb_sk_d.place, s_c15, vb_sk_d.body);

        let mut live = copy_with_both_stand("b");
        live.handle
            .apply(Change::from_batch(
                Batch::new().put(Draft::new(src_key.clone(), BS_ENTITY, w, src_body.clone())),
                &s_src,
            ))
            .unwrap();
        live.handle
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(
                        target_self.clone(),
                        BS_TASK,
                        w,
                        c15_row.body.clone(),
                    ))
                    .put(Draft::of(
                        lineage_key(&target_self),
                        KIND_LINEAGE,
                        w,
                        &unsealed_derived_lin,
                    ))
                    .put(Draft::new(
                        target_vb.clone(),
                        BS_TASK,
                        w,
                        c15_row.body.clone(),
                    ))
                    .put(seen_draft(&target_vb, w, &vb_vs)),
                &s_c15,
            ))
            .unwrap();
        live.handle
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(
                        vb_b10_key.clone(),
                        vb_b10_outer.kind.clone(),
                        vb_b10_outer.place,
                        vb_b10_outer.body.clone(),
                    ))
                    .put(Draft::of(
                        lineage_key(&vb_b10_key),
                        KIND_LINEAGE,
                        w,
                        &unsealed_derived_lin,
                    )),
                &s_b10,
            ))
            .unwrap();
        enter_behind_erase(&mut live);

        let fresh_units = vec![
            Unit::DeleteMark(MarkUnit::new(mark_key_of(&src_key), ret_mark_row.clone())),
            Unit::Row(CarriedRow::new(
                target_self.clone(),
                c15_row.clone(),
                MergeRule::BothStand,
                vec![(
                    lineage_key(&target_self),
                    lineage_row(w, s_ret, &peer_sealed_lin, None),
                )],
            )),
            Unit::Row(CarriedRow::new(
                target_vb.clone(),
                c15_row,
                MergeRule::BothStand,
                vec![
                    (vb_b10_key.clone(), vb_b10_outer),
                    (
                        lineage_key(&vb_b10_key),
                        lineage_row(w, s_ret, &peer_sealed_lin, None),
                    ),
                    (seen_key(&target_vb), vb_sk_row),
                ],
            )),
        ];
        let unsent = BTreeSet::from([target_self.clone(), target_vb.clone()]);
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &v.carries[&mid("b")],
            &fresh_units,
            &unsent,
        )
        .expect("3b: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("h8_f3_3b", &change);
        live.handle.apply(change).expect("3b: Store::apply OK");

        let after = live.view();
        assert_eq!(
            lineage_of(&after, &target_self).and_then(|l| l.sealed),
            Some(SealCause::SourceDropped),
            "3b: unsent target sealed lineage must stand"
        );
        assert_eq!(
            lineage_of(&after, &vb_b10_key).and_then(|l| l.sealed),
            Some(SealCause::SourceDropped),
            "3b: kept local_beside sealed lineage must stand"
        );
    }

    // 3c-promote: Unsent old_target (b, 10) + old_vb_key (c, 15) pointing to retention-deleted
    //             source; fresh supersedes (b, 10) with older (a, 12) so old_vb_key promotes to
    //             target -> Store::apply OK AND promoted target carries SealCause::SourceDropped.
    {
        let target = RowKey::new(BS_TASK, b"h8-f3-3c-promote".to_vec());
        let b10_row = Row::new(BS_TASK, w, s_b10, b"superseded-b10".to_vec());
        let a12_row = Row::new(BS_TASK, w, s_a12, b"fresh-beside-a12".to_vec());
        let c15_row = Row::new(BS_TASK, w, s_c15, b"promoted-derived-c15".to_vec());
        let (vb_c15_key, vb_c15_outer) = version_beside_row(&target, &c15_row);

        let mut old_vs = VersionsSeen::default();
        old_vs.record(id("b"), Moment(10));
        old_vs.record(id("c"), Moment(15));
        let mut fresh_vs = VersionsSeen::default();
        fresh_vs.record(id("a"), Moment(12));
        fresh_vs.record(id("b"), Moment(10));
        let fsk_d = seen_draft(&target, w, &fresh_vs);
        let fsk_row = Row::new(fsk_d.kind, fsk_d.place, s_a12, fsk_d.body);

        let mut live = copy_with_both_stand("b");
        live.handle
            .apply(Change::from_batch(
                Batch::new().put(Draft::new(src_key.clone(), BS_ENTITY, w, src_body.clone())),
                &s_src,
            ))
            .unwrap();
        live.handle
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(target.clone(), BS_TASK, w, b10_row.body.clone()))
                    .put(Draft::of(
                        lineage_key(&target),
                        KIND_LINEAGE,
                        w,
                        &unsealed_derived_lin,
                    ))
                    .put(seen_draft(&target, w, &old_vs)),
                &s_b10,
            ))
            .unwrap();
        live.handle
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(
                        vb_c15_key.clone(),
                        vb_c15_outer.kind.clone(),
                        vb_c15_outer.place,
                        vb_c15_outer.body.clone(),
                    ))
                    .put(Draft::of(
                        lineage_key(&vb_c15_key),
                        KIND_LINEAGE,
                        w,
                        &unsealed_derived_lin,
                    )),
                &s_c15,
            ))
            .unwrap();
        enter_behind_erase(&mut live);

        let fresh_units = vec![
            Unit::DeleteMark(MarkUnit::new(mark_key_of(&src_key), ret_mark_row.clone())),
            Unit::Row(CarriedRow::new(
                target.clone(),
                a12_row,
                MergeRule::BothStand,
                vec![(seen_key(&target), fsk_row)],
            )),
        ];
        let unsent = BTreeSet::from([target.clone()]);
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &v.carries[&mid("b")],
            &fresh_units,
            &unsent,
        )
        .expect("3c-promote: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("h8_f3_3c_promote", &change);
        live.handle
            .apply(change)
            .expect("3c-promote: Store::apply OK");

        let after = live.view();
        assert_eq!(after.get(&target).unwrap().stamp, s_c15);
        assert!(after.get(&vb_c15_key).is_none());
        assert!(after.get(&lineage_key(&vb_c15_key)).is_none());
        assert_eq!(
            lineage_of(&after, &target).and_then(|l| l.sealed),
            Some(SealCause::SourceDropped),
            "3c-promote: promoted target must carry SealCause::SourceDropped"
        );
    }

    // 3c-demote: Unsent old_target pointing to retention-deleted source demoted under a fresh
    //            delete mark — both direct Mark::Deleted (in both BTreeMap key orders against
    //            src_key!) and TABLE_DELETE_MARK -> Store::apply OK AND demoted row carries
    //            SealCause::SourceDropped.
    {
        // Pick two entity keys that bracket `bracket_src` (one < bracket_src, one > bracket_src)
        // so Phase 2 runs both `(mk_target then mk_src)` and `(mk_src then mk_target)`.
        let mut ordered = vec![
            entity_key(EntityId::of(&[b"h8-f3-bracket-0"])),
            entity_key(EntityId::of(&[b"h8-f3-bracket-1"])),
            entity_key(EntityId::of(&[b"h8-f3-bracket-2"])),
        ];
        ordered.sort();
        let bracket_low = ordered[0].clone();
        let bracket_src = ordered[1].clone();
        let bracket_high = ordered[2].clone();

        let bracket_lin = Lineage {
            written_from: BTreeSet::from([bracket_src.clone()]),
            sources: BTreeMap::from([(bracket_src.clone(), SourceMark::Unknown)]),
            sealed: None,
            kept_levels: BTreeMap::new(),
        };
        let bracket_ret_mark = Row::new(
            MEM_KIND_DELETE_MARK,
            w,
            s_ret,
            postcard::to_allocvec(&Mark::Deleted {
                at: Moment(22),
                by_retention: true,
                parts: Vec::new(),
                kind: Some(BS_ENTITY),
            })
            .unwrap(),
        );
        let ent_del_mark = Row::new(
            MEM_KIND_DELETE_MARK,
            w,
            s_d20,
            postcard::to_allocvec(&Mark::Deleted {
                at: Moment(20),
                by_retention: false,
                parts: Vec::new(),
                kind: Some(BS_ENTITY),
            })
            .unwrap(),
        );
        let task_demote = RowKey::new(BS_TASK, b"h8-f3-3c-task-demote".to_vec());
        let rep_del_d = draft_in_form(
            mark_key_in(TABLE_DELETE_MARK, &task_demote),
            KIND_DELETE_MARK,
            w,
            &DeleteMark {
                at: Moment(20),
                by_stamp: true,
            },
        );
        let rep_del_row = Row::new(rep_del_d.kind, rep_del_d.place, s_d20, rep_del_d.body);

        let ent_body_low =
            postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "demote-low-b10")).unwrap();
        let ent_body_high =
            postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "demote-high-b10")).unwrap();

        let mut live = copy_with_both_stand("b");
        live.handle
            .apply(Change::from_batch(
                Batch::new().put(Draft::new(bracket_src.clone(), BS_ENTITY, w, src_body)),
                &s_src,
            ))
            .unwrap();
        live.handle
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(
                        bracket_low.clone(),
                        BS_ENTITY,
                        w,
                        ent_body_low.clone(),
                    ))
                    .put(Draft::of(
                        lineage_key(&bracket_low),
                        KIND_LINEAGE,
                        w,
                        &bracket_lin,
                    ))
                    .put(Draft::new(
                        bracket_high.clone(),
                        BS_ENTITY,
                        w,
                        ent_body_high.clone(),
                    ))
                    .put(Draft::of(
                        lineage_key(&bracket_high),
                        KIND_LINEAGE,
                        w,
                        &bracket_lin,
                    ))
                    .put(Draft::new(
                        task_demote.clone(),
                        BS_TASK,
                        w,
                        b"demote-task-b10".to_vec(),
                    ))
                    .put(Draft::of(
                        lineage_key(&task_demote),
                        KIND_LINEAGE,
                        w,
                        &bracket_lin,
                    )),
                &s_b10,
            ))
            .unwrap();
        enter_behind_erase(&mut live);

        let fresh_units = vec![
            Unit::DeleteMark(MarkUnit::new(mark_key_of(&bracket_src), bracket_ret_mark)),
            Unit::DeleteMark(MarkUnit::new(
                mark_key_of(&bracket_low),
                ent_del_mark.clone(),
            )),
            Unit::DeleteMark(MarkUnit::new(mark_key_of(&bracket_high), ent_del_mark)),
            Unit::DeleteMark(MarkUnit::new(
                mark_key_in(TABLE_DELETE_MARK, &task_demote),
                rep_del_row,
            )),
        ];
        let unsent = BTreeSet::from([
            bracket_low.clone(),
            bracket_high.clone(),
            task_demote.clone(),
        ]);
        let taken = take_replacement_with(
            &live.view(),
            &kinds_reg,
            &BTreeMap::new(),
            mid("a"),
            &v.carries[&mid("b")],
            &fresh_units,
            &unsent,
        )
        .expect("3c-demote: take_replacement_with succeeds");
        let change = taken.into_change(&live.stamp(40));
        assert_no_duplicate_row_writes("h8_f3_3c_demote", &change);
        live.handle
            .apply(change)
            .expect("3c-demote: Store::apply OK");

        let after = live.view();
        let b10_id = VersionId::of_stamp(&s_b10);
        for (label, key) in [
            ("low_before_src", &bracket_low),
            ("high_after_src", &bracket_high),
            ("task_rep_del", &task_demote),
        ] {
            assert!(after.get(key).is_none(), "{label}: target deleted");
            assert!(
                after.get(&lineage_key(key)).is_none(),
                "{label}: old target lineage deleted"
            );
            let vb_key = version_beside_key(key, b10_id);
            let beside = read_beside(&after, key);
            assert_eq!(beside.len(), 1, "{label}: demoted row stands beside");
            assert_eq!(beside[0].0, vb_key);
            assert_eq!(
                lineage_of(&after, &vb_key).and_then(|l| l.sealed),
                Some(SealCause::SourceDropped),
                "{label}: demoted row in version_beside must carry SourceDropped"
            );
        }
    }
}
