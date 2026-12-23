//! A row of ANOTHER notion of the core is no row a delete, an erase or an arriving mark of Memory's takes (the
//! second reading of the second fan-out run, MED 1): a Grant, a Setting, a head of the vault are taken out by their
//! own notion's moves and judgement. The fence stands where the asked way and the arriving way meet, with and
//! without a register of kinds in hand, so no caller has to stand guard before Memory.

use super::body_moves::{Vault, human, id, page, page_kind, whole, word};
use super::erased_with::{declared, register};
use core_base::register::Name;
use core_memory::shapes::{KIND_ERASE_MARK};
use core_memory::words as w;
use core_memory::*;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};

/// One row of another notion's table, and the register in force with a kind of the core's that declares it (the
/// register the Gate hands in holds every notion's kinds).
fn with_a_grant() -> (Vault, RowKey, core_base::register::Register<KindDecl>) {
    let mut v = Vault::new();
    let table = Name::new("grant.grant");
    let grant = RowKey::new(table.clone(), &b"a grant of the Owner's"[..]);
    v.apply(&human(10), Batch::new().put(Draft::of(grant.clone(), table.clone(), whole(), &"the bytes of a grant".to_string())));
    let in_force = register(declared().into_iter().chain([KindDecl::new(table.clone(), table, Shape::Table)]).collect());
    (v, grant, in_force)
}

/// The twin of the delete mark's parts: an ERASE mark names the rows of its case (`EraseCase::reach`), and the purge
/// takes out every row the held case names. An erase of a note is begun here; before its purge lands, a mark of the
/// same case that also names a Grant is landed as it was sent (Replica lands an arriving mark row itself). The case
/// as Memory reads it holds no key the fence refuses: the purge takes the note, no key of the Grant is retired, and
/// the Grant stands.
#[test]
fn an_erase_mark_that_names_another_notions_row_in_its_case_takes_that_row_out_at_no_purge() {
    let (mut v, grant, _) = with_a_grant();
    let (note, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(12), page("act-1/note", Some("the heron stands"), vec![])).expect("the note is put");
    v.apply(&human(12), batch);
    let note = entity_key(note);
    let (_, begun) = erase_begin(&v.view(), &human(20), &note).expect("the erase of the note is begun");
    v.apply(&human(20), begun);
    let Some(Mark::Erased { at, case, stage, detail: Some(mut named), kind }) = mark_of(&v.view(), &note) else { panic!("the note carries the mark of its erase") };
    named.reach.extend([grant.clone(), lineage_key(&grant)]);
    let sent = Mark::Erased { at, case, stage, detail: Some(named), kind };
    v.apply(&human(21), Batch::new().put(Draft::of(mark_key_of(&note), KIND_ERASE_MARK, whole(), &sent)));

    let (_, read) = erase_case(&v.view(), &note).expect("the case of the erase");
    assert!(read.reach.contains(&note) && !read.reach.contains(&grant) && !read.reach.contains(&lineage_key(&grant)), "the case as Memory reads it holds no key the fence refuses: {:?}", read.reach);
    let marker = core_rows::store::Marker { work: w::WORK_ERASE_PURGE, key: erase_marker_key(&note), token: id("token") };
    let step = purge_step(&v.view(), &human(22), &marker).expect("the purge of the note");
    assert!(step.retire.contains(&note) && !step.retire.contains(&grant), "no key of the Grant is retired");
    v.apply(&human(22), step.batch);
    assert!(v.view().get(&note).is_none(), "the purge took the note");
    assert!(v.view().get(&grant).is_some() && mark_of(&v.view(), &grant).is_none(), "the Grant stands and carries no mark of Memory's");
}

// Guards against Memory taking out a Grant row only its own notion may take out.
#[test]
fn a_delete_or_an_erase_asked_of_memory_for_another_notions_row_is_refused_and_the_row_stands() {
    let (v, grant, in_force) = with_a_grant();
    for refused in [
        delete_with(&v.view(), &in_force, &human(30), &grant, DeleteCause::Asked).map(|_| ()),
        delete(&v.view(), &human(30), &grant, DeleteCause::Asked).map(|_| ()),
        erase_taken_with(&v.view(), &in_force, &human(30), &grant).map(|_| ()),
        erase_taken(&v.view(), &human(30), &grant).map(|_| ()),
        erase_begin(&v.view(), &human(30), &grant).map(|_| ()),
    ] {
        assert_eq!(word(refused), w::NO_SUCH_ROW, "another notion's row is no row a delete or an erase of Memory's is asked for");
    }
    assert!(v.view().get(&grant).is_some(), "the grant stands");
}

// Guards against a sender-named unrelated row being purged with no copy left.
#[test]
fn an_unrelated_row_named_in_an_erase_reach_stays_out_of_the_purge() {
    let mut v = Vault::new();
    let (note, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(12), page("act-1/note", Some("the heron stands"), vec![])).expect("the note is put");
    v.apply(&human(12), batch);
    let (other, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(13), page("act-1/other", Some("an unrelated note"), vec![])).expect("the other note is put");
    v.apply(&human(13), batch);
    let note = entity_key(note);
    let other = entity_key(other);
    let (_, begun) = erase_begin(&v.view(), &human(20), &note).expect("the erase of the note is begun");
    v.apply(&human(20), begun);
    let Some(Mark::Erased { at, case, stage, detail: Some(mut named), kind }) = mark_of(&v.view(), &note) else { panic!("the note carries the mark of its erase") };
    named.reach.push(other.clone());
    let sent = Mark::Erased { at, case, stage, detail: Some(named), kind };
    v.apply(&human(21), Batch::new().put(Draft::of(mark_key_of(&note), KIND_ERASE_MARK, whole(), &sent)));
    let (_, read) = erase_case(&v.view(), &note).expect("the case of the erase");
    assert!(read.reach.contains(&note) && !read.reach.contains(&other), "the case reaches the asked row and no unrelated row: {:?}", read.reach);
    let marker = core_rows::store::Marker { work: w::WORK_ERASE_PURGE, key: erase_marker_key(&note), token: id("token") };
    let step = purge_step(&v.view(), &human(22), &marker).expect("the purge of the note");
    assert!(step.retire.contains(&note) && !step.retire.contains(&other), "no unrelated row is retired");
    v.apply(&human(22), step.batch);
    assert!(v.view().get(&note).is_none(), "the purge took the note");
    assert!(v.view().get(&other).is_some(), "the unrelated row stands");
}
