//! A row of ANOTHER notion of the core is no row a delete, an erase or an arriving mark of Memory's takes (the
//! second reading of the second fan-out run, MED 1): a Grant, a Setting, a head of the vault are taken out by their
//! own notion's moves and judgement. The fence stands where the asked way and the arriving way meet, with and
//! without a register of kinds in hand, so no caller has to stand guard before Memory.

use super::body_moves::{Vault, human, id, page, page_kind, whole, word};
use super::erased_with::{declared, register, vault as declared_vault};
use core_base::register::Name;
use core_memory::shapes::{KIND_DELETE_MARK, KIND_ERASE_MARK, KIND_REDACTION_MARK};
use core_memory::words as w;
use core_memory::*;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, KindDecl, Row, RowKey, Shape, Stamp, View};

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

/// The promise "each notion takes its own rows out by its own verbs": Memory's delete and erase, asked with the key
/// of another notion's row, answer as for a row that is not there, with the kinds in force in hand and without.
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

/// The same promise on the way in: a delete, an erase or a redaction mark that ARRIVES for another notion's row is
/// no mark Memory takes in, so a machine that wrote one takes no Grant, Setting or head out here.
#[test]
fn a_mark_that_arrives_for_another_notions_row_is_refused_and_the_row_stands() {
    let (v, grant, in_force) = with_a_grant();
    let arriving = |kind: Name, mark: &Mark| {
        let sender = Stamp { who: id("a"), when: Moment(30), basis: id("a-act"), machine: id("a") };
        Row { kind, place: whole(), stamp: sender, body: core_memory::stored::bytes(mark), readers: None }
    };
    let mk = mark_key_of(&grant);
    let deleted = arriving(KIND_DELETE_MARK, &Mark::Deleted { at: Moment(30), by_retention: false, parts: Vec::new(), kind: None });
    let erased = arriving(KIND_ERASE_MARK, &Mark::Erased { at: Moment(30), case: grant.clone(), stage: PresenceState::ErasedSweepOwed, detail: Some(EraseCase { reach: vec![grant.clone()], ..EraseCase::default() }), kind: None });
    let redacted = arriving(KIND_REDACTION_MARK, &Mark::Redacted { at: Moment(30) });
    for landing in [MarkLanding::InBatch, MarkLanding::ByCaller] {
        assert_eq!(word(delete_arrived_with(&v.view(), &in_force, &mk, &deleted, landing)), w::NOT_A_MARK);
        assert_eq!(word(delete_arrived(&v.view(), &mk, &deleted, landing)), w::NOT_A_MARK);
        assert_eq!(word(erase_arrived_with(&v.view(), &in_force, &mk, &erased, landing)), w::NOT_A_MARK);
        assert_eq!(word(erase_arrived(&v.view(), &mk, &erased, landing)), w::NOT_A_MARK);
        assert_eq!(word(redaction_arrived(&v.view(), &mk, &redacted, landing)), w::NOT_A_MARK);
    }
    assert!(v.view().get(&grant).is_some(), "the grant stands");
}

/// The fence takes nothing from a pack: a row of a pack's own plain table is deleted when asked and when its mark
/// arrives, as before.
#[test]
fn a_packs_own_row_is_still_taken_when_asked_and_when_its_mark_arrives() {
    let (v, rows, _, _) = declared_vault();
    let in_force = register(declared());
    delete_with(&v.view(), &in_force, &human(30), &rows.other_voiceprint, DeleteCause::Asked).expect("a pack's row is deleted when asked");
    let sender = Stamp { who: id("a"), when: Moment(30), basis: id("a-act"), machine: id("a") };
    let deleted = Row { kind: KIND_DELETE_MARK, place: whole(), stamp: sender, body: core_memory::stored::bytes(&Mark::Deleted { at: Moment(30), by_retention: false, parts: Vec::new(), kind: None }), readers: None };
    let arrived = delete_arrived_with(&v.view(), &in_force, &mark_key_of(&rows.voiceprint), &deleted, MarkLanding::InBatch).expect("and when its mark arrives");
    assert_eq!(arrived.reach[0].key, rows.voiceprint);
}

/// The fence in two steps (the second reading of the third fan-out run, MED 1): a delete mark that arrives for an
/// ORDINARY row of Memory's may name any key in its `parts`, another notion's row and a side row of Memory's among
/// them. A mark's parts pass the same fence as an asked key: such a key is not kept on the mark Memory lands, and
/// where the caller landed the mark as it was sent (Replica does), a later erase of the marked row, asked or
/// arriving, does not walk it into its reach. The Grant stands and carries no mark of Memory's.
#[test]
fn a_delete_mark_that_names_another_notions_row_in_its_parts_takes_that_row_out_at_no_later_erase() {
    for landing in [MarkLanding::InBatch, MarkLanding::ByCaller] {
        let (mut v, grant, in_force) = with_a_grant();
        let (note, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(12), page("act-1/note", Some("the heron stands"), vec![])).expect("the note is put");
        v.apply(&human(12), batch);
        let (note, side_row) = (entity_key(note), lineage_key(&grant));
        let sender = Stamp { who: id("a"), when: Moment(30), basis: id("a-act"), machine: id("a") };
        let sent = Mark::Deleted { at: Moment(30), by_retention: false, parts: vec![grant.clone(), side_row.clone()], kind: None };
        let mk = mark_key_of(&note);
        let deleted = Row { kind: KIND_DELETE_MARK, place: whole(), stamp: sender, body: core_memory::stored::bytes(&sent), readers: None };
        let arrived = delete_arrived_with(&v.view(), &in_force, &mk, &deleted, landing).expect("the delete of the note is taken in");
        v.apply(&human(30), arrived.batch);
        if landing == MarkLanding::ByCaller {
            v.apply(&human(30), Batch::new().put(Draft::of(mk.clone(), KIND_DELETE_MARK, whole(), &sent)));
        } else {
            let Some(Mark::Deleted { parts, .. }) = mark_of(&v.view(), &note) else { panic!("the delete mark of the note stands") };
            assert!(!parts.contains(&grant) && !parts.contains(&side_row), "the mark Memory lands keeps no key the fence refuses: {parts:?}");
        }
        assert!(v.view().get(&grant).is_some(), "the delete took the note, not the grant ({landing:?})");

        // A later erase of the note: asked (the statement its batch is made from) and arriving.
        for reach in [erase_statement(&v.view(), &note).keys(), erased_with(&v.view(), &in_force, &|_: &RowKey| Vec::new(), &note, Walk::Erase(DERIVED_ON_ERASE)).statement.keys()] {
            assert!(reach.contains(&note) && !reach.contains(&grant) && !reach.contains(&side_row), "an erase of the note reaches the note and its own parts, and no key the fence refuses ({landing:?})");
        }
        let erased = Mark::Erased { at: Moment(40), case: note.clone(), stage: PresenceState::ErasedSweepOwed, detail: Some(EraseCase { reach: vec![note.clone(), grant.clone()], ..EraseCase::default() }), kind: None };
        let erased = Row { kind: KIND_ERASE_MARK, place: whole(), stamp: Stamp { when: Moment(40), ..sender }, body: core_memory::stored::bytes(&erased), readers: None };
        let arrived = erase_arrived_with(&v.view(), &in_force, &mk, &erased, MarkLanding::InBatch).expect("the erase of the note is taken in");
        assert!(arrived.retire.contains(&note) && !arrived.retire.contains(&grant), "no key of the grant is retired ({landing:?})");
        v.apply(&human(40), arrived.batch);
        assert!(v.view().get(&grant).is_some() && mark_of(&v.view(), &grant).is_none(), "the grant stands and carries no mark of Memory's ({landing:?})");
    }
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

/// The same fence for the third way a key enters a reach: LINEAGE. A lineage row that sits under another notion's
/// key and names a note as its source (no move of Memory's writes one; a row that arrives can) does not walk that
/// notion's row into the erase or the delete of the note.
#[test]
fn a_lineage_row_under_another_notions_key_walks_that_row_into_no_erase_of_its_source() {
    let (mut v, grant, in_force) = with_a_grant();
    let (note, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(12), page("act-1/note", Some("the heron stands"), vec![])).expect("the note is put");
    v.apply(&human(12), batch);
    let note = entity_key(note);
    let names_the_note = Lineage { written_from: [note.clone()].into(), sources: [(note.clone(), SourceMark::Seen { place: whole(), written: Moment(12), level: 0 })].into(), ..Lineage::default() };
    v.apply(&human(13), Batch::new().put(Draft::of(lineage_key(&grant), core_memory::shapes::KIND_LINEAGE, whole(), &names_the_note)));

    for reach in [erase_statement(&v.view(), &note).keys(), erased_with(&v.view(), &in_force, &|_: &RowKey| Vec::new(), &note, Walk::Erase(DERIVED_ON_ERASE)).statement.keys()] {
        assert!(reach.contains(&note) && !reach.contains(&grant), "an erase of the note does not reach the Grant: {reach:?}");
    }
    let taken = erase_taken_with(&v.view(), &in_force, &human(30), &note).expect("the note is erased");
    v.apply(&human(30), taken.1);
    assert!(v.view().get(&note).is_none() && v.view().get(&grant).is_some() && mark_of(&v.view(), &grant).is_none(), "the note is gone; the Grant stands and carries no mark of Memory's");
}
