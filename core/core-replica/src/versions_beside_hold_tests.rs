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
