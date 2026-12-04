//! A person's act of a pack takes away a row of that pack's own kind that another writer put (needs
//! SHARE-PIECE-PURGE, CAL-N3, CE1-N2): `delete_of_own_kind` answers Memory's delete as one batch the body joins to
//! its own, whoever wrote the row, and one word for a row of another kind or one its reader is not shown.

use super::body_moves::{Vault, human, id, whole, word};
use super::erased_with::register;
use core_base::register::Name;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::TABLE_RECORD;
use core_rows::scope::Moment;
use core_rows::store::{KindDecl, RowKey, Shape};
use std::collections::BTreeMap;

fn piece_kind() -> KindDecl {
    KindDecl::new(Name::new("test.share.piece"), TABLE_RECORD, Shape::Record)
}
fn the_job(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("the pack's job"), class: WriterClass::Agent }, at: Moment(at) }
}
fn put(v: &mut Vault, kind: &KindDecl, cx: &WriteContext, origin: &str) -> RowKey {
    let new = NewRecord { place: whole(), text: "a piece of the batch".into(), fields: BTreeMap::new(), source: Source::Observed, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() };
    let (rid, batch) = put_record(&v.view(), kind, cx, new).expect("the record is put");
    v.apply(cx, batch);
    record_key(rid)
}

/// The promise: the Admin's act deletes the piece the pack's JOB wrote, in one batch of Memory's, and it is gone;
/// the door: a record of another kind (the core's) and a piece the reader is not shown are answered the one word
/// `memory.not_shown`, and a piece already deleted is answered it too.
#[test]
fn a_persons_act_deletes_a_row_of_its_packs_kind_whoever_wrote_it_and_no_row_of_another_kind() {
    let mut v = Vault::new();
    let kinds = register(core_memory::kinds().into_iter().chain([piece_kind()]).collect());
    let piece = put(&mut v, &piece_kind(), &the_job(10), "job-1/piece");
    let core_kind = kinds.get(&core_memory::shapes::KIND_RECORD).expect("Memory's record kind").clone();
    let others = put(&mut v, &core_kind, &the_job(11), "job-1/core");
    let own = |kind: &Name| kind.is_under(&Name::new("test.share"));
    let all = |_: &RowKey| true;
    let view = v.view();

    assert_eq!(word(delete_of_own_kind(SideRows(&view), &all, &own, &kinds, &human(20), &others)), w::NOT_SHOWN, "a row of another kind");
    assert_eq!(word(delete_of_own_kind(SideRows(&view), &|key| *key != piece, &own, &kinds, &human(20), &piece)), w::NOT_SHOWN, "a row the reader is not shown");
    let batch = delete_of_own_kind(SideRows(&view), &all, &own, &kinds, &human(20), &piece).expect("the person's act deletes the job's piece");
    v.apply(&human(20), batch);
    assert_eq!(presence(&v.view(), &piece), Some(PresenceState::Deleted), "the piece is gone in the act's own batch");
    assert_eq!(presence(&v.view(), &others), Some(PresenceState::Shown), "the other row stands");
    let view = v.view();
    assert_eq!(word(delete_of_own_kind(SideRows(&view), &all, &own, &kinds, &human(21), &piece)), w::NOT_SHOWN, "a piece already deleted");
}
