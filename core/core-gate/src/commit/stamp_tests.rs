//! The stamp of EVERY commit is raised in the one commit function (need ART-N5, `core_replica::stamp_from`): a row a
//! tick or an open writes again under a key whose delete mark is ordered by stamps is stamped past the mark, so the
//! mark does not take it away on any machine, whatever the clock of the machine that writes it says.

use super::tests::{gate, note, plan, times};
use super::*;
use core_decls::grant::Holder;
use core_rows::scope::Moment;
use core_rows::store::{Batch, RowKey, View, Want};

/// A note written at 10 and deleted by a body at 50 through the commit door's `deletes_that_travel`: gives the key of
/// the note and the key of its delete mark, which is ordered by stamps.
fn deleted_at_50(g: &mut Gate) -> (RowKey, RowKey) {
    let first = note("a", "first");
    let key = first.key.clone();
    commit_at(g, plan("c1", ReceiptEnd::Applied, Batch::new().put(first)), times(10)).expect("the note lands");
    let gone = core_replica::deletes_that_travel(&g.store.snapshot(), &g.tables.kinds, Batch::new().delete(key.clone()), Moment(50)).expect("a plain delete passes");
    let mark = gone
        .wants
        .iter()
        .find_map(|w| match w {
            Want::Put(d) if d.key.table == core_replica::TABLE_DELETE_MARK => Some(d.key.clone()),
            _ => None,
        })
        .expect("the delete gets Replica's mark");
    commit_at(g, plan("c2", ReceiptEnd::Applied, gone), times(50)).expect("the delete lands");
    assert!(g.store.snapshot().get(&key).is_none(), "the note is gone here");
    (key, mark)
}

/// The note at `key` stands, stamped past the mark at `mark`, which no longer keeps it out.
fn stands_past_the_mark(g: &Gate, key: &RowKey, mark: &RowKey) {
    let view = g.store.snapshot();
    let row = view.get(key).expect("the note written again stands");
    let mark: core_replica::DeleteMark = view.get(mark).expect("the mark stays").read_in_form().expect("a delete mark reads");
    assert!(mark.by_stamp && mark.at == Moment(50), "the mark is ordered by stamps: {mark:?}");
    assert!(row.stamp.when > mark.at, "stamped past the mark, not at the clock's {:?}", row.stamp.when);
    assert!(!mark.keeps_out(&row.stamp), "the mark keeps the note written again out on no machine");
}

#[test]
fn an_opens_commit_under_a_key_deleted_by_stamp_is_stamped_past_the_mark_in_the_same_millisecond() {
    let mut g = gate();
    let (key, mark) = deleted_at_50(&mut g);
    // The open's plan (open.rs, `plan_of`), committed in the very millisecond of the delete.
    let call = crate::types::CallId(Id::of(core_base::fingerprint::Purpose::new("test.g5"), &[b"open again"]));
    let open = crate::open::plan_of(call, Name::new("gate.open"), Holder::machine(g.machine), Origin::Host, ReceiptEnd::Applied, Batch::new().put(note("a", "again")));
    commit_at(&mut g, open, times(50)).expect("the open's commit lands");
    stands_past_the_mark(&g, &key, &mark);
}

/// Findings 2 & 4: writing `proved_catalogue/<pack>` carrying a peer `winner` with a future stamp
/// advances `pack.catalogue/<pack>` strictly past `winner.stamp`, subsequent local mutations also
/// advance strictly past `saved.stamp`, and a received delete of `pack.catalogue/<pack>` cleans up
/// `proved_catalogue/<pack>`.
#[test]
fn proved_catalogue_stamp_advances_past_winner_and_received_delete_cleans_proved_catalogue() {
    let mut g = gate();
    std::sync::Arc::make_mut(&mut g.folded).rooted = true;

    let pack_name = Name::new("lantern");
    let v1_ver = core_pack_api::Version::new(1, 0, 0);
    let mut v1 = core_pack_api::Declaration::new(pack_name.clone(), v1_ver);
    v1.body = core_pack_api::BodyForm::Compiled;
    let mut v2 = v1.clone();
    v2.version = core_pack_api::Version::new(1, 1, 0);
    let pins = std::collections::BTreeSet::from([v1.content_hash().0]);
    std::sync::Arc::make_mut(&mut g.folded).pins.insert(pack_name.clone(), pins);

    let cat_key = core_pack::row_key(&pack_name);
    let proved_key = crate::open::proved_catalogue_key(&pack_name);
    let vp = crate::open::vault_place();

    // Install v1 locally at t=10, then auto-land v2 locally at t=20.
    let (_, install_b) =
        core_pack::install_given(&g.store.snapshot(), &v1, false, vp).unwrap();
    commit_at(&mut g, plan("c-install", ReceiptEnd::Applied, install_b), times(10)).unwrap();
    let v1_row = g.store.snapshot().get(&cat_key).unwrap();
    let (_, auto_b) = core_pack::auto_land_upgrade(&g.store.snapshot(), &v2, vp).unwrap();
    let auto_batch = auto_b.put(crate::open::proved_catalogue_draft(&pack_name, &v1_row));
    let purpose = core_base::fingerprint::Purpose::new("test.g5");
    let auto_call = crate::types::CallId(Id::of(purpose, &[b"auto"]));
    let auto_plan = crate::open::plan_of(
        auto_call,
        crate::open::VERB_PACK_AUTO_LANDED,
        Holder::machine(g.machine),
        Origin::Host,
        ReceiptEnd::Applied,
        auto_batch,
    );
    commit_at(&mut g, auto_plan, times(20)).unwrap();

    // Simulate receiving a peer `winner` stamped at t=5000 while local clock is t=50.
    let peer_machine = Id::of(purpose, &[b"peer-a"]);
    let mut off_body = core_pack::read_body(&v1_row.body).unwrap();
    off_body.state = core_pack::PackState::Off;
    let winner_stamp = core_rows::store::Stamp {
        who: peer_machine,
        when: Moment(5_000),
        basis: peer_machine,
        machine: peer_machine,
    };
    let winner_row = core_rows::store::Row::new(
        core_pack::KIND_CATALOGUE,
        vp,
        winner_stamp,
        postcard::to_allocvec(&off_body).unwrap(),
    );
    let (_, local_body) = core_pack::read_row(&g.store.snapshot(), &pack_name)
        .unwrap()
        .unwrap();
    let local_row = g.store.snapshot().get(&cat_key).unwrap();
    let saved_body = core_pack::read_body(&v1_row.body).unwrap();
    let merged_local = core_pack::apply_proved_to_auto_landed(
        &local_body,
        local_row.stamp,
        &off_body,
        &saved_body,
    )
    .unwrap();
    let merged_draft = core_rows::store::Draft::of(
        cat_key.clone(),
        core_pack::KIND_CATALOGUE,
        vp,
        &merged_local,
    );
    let recv_batch = Batch::new()
        .put(merged_draft)
        .put(crate::open::proved_catalogue_draft(&pack_name, &winner_row));
    commit_at(&mut g, plan("c-recv", ReceiptEnd::Received, recv_batch), times(50)).unwrap();

    let after_recv_cat = g.store.snapshot().get(&cat_key).unwrap();
    assert!(
        after_recv_cat.stamp.when > Moment(5_000),
        "pack.catalogue must advance strictly past winner.stamp (5000), got {:?}",
        after_recv_cat.stamp.when
    );
    let saved_after_recv =
        crate::open::read_proved_catalogue(&g.store.snapshot(), &pack_name).unwrap();
    assert_eq!(saved_after_recv.stamp.when, Moment(5_000));

    // Subsequent local `switch_on` at t=60 (< 5000) must stamp both strictly past 5000.
    let on_batch = core_pack::switch_on(&g.store.snapshot(), &pack_name, vp).unwrap();
    commit_at(&mut g, plan("c-on", ReceiptEnd::Applied, on_batch), times(60)).unwrap();
    let after_on_cat = g.store.snapshot().get(&cat_key).unwrap();
    let after_on_proved =
        crate::open::read_proved_catalogue(&g.store.snapshot(), &pack_name).unwrap();
    assert!(after_on_cat.stamp.when > Moment(5_000));
    assert!(after_on_proved.stamp.when > Moment(5_000));
    assert_eq!(
        core_pack::read_body(&after_on_proved.body).unwrap().state,
        core_pack::PackState::Active
    );

    // Received delete of `pack.catalogue/lantern` must delete `proved_catalogue/lantern`.
    assert!(g.store.snapshot().get(&proved_key).is_some());
    let del_batch = Batch::new().delete(cat_key.clone());
    commit_at(&mut g, plan("c-recv-del", ReceiptEnd::Received, del_batch), times(70)).unwrap();
    assert!(g.store.snapshot().get(&cat_key).is_none());
    assert!(
        g.store.snapshot().get(&proved_key).is_none(),
        "received delete of pack.catalogue must delete gate.local/proved_catalogue/<pack>"
    );
}
