//! A row of ANOTHER notion of the core is no row a delete, an erase or an arriving mark of Memory's takes (the
//! second reading of the second fan-out run, MED 1): a Grant, a Setting, a head of the vault are taken out by their
//! own notion's moves and judgement. The fence stands where the asked way and the arriving way meet, with and
//! without a register of kinds in hand, so no caller has to stand guard before Memory.

use super::body_moves::{Vault, human, id, whole, word};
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
        Row { kind, place: whole(), stamp: sender, body: core_memory::stored::bytes(mark) }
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
    let deleted = Row { kind: KIND_DELETE_MARK, place: whole(), stamp: sender, body: core_memory::stored::bytes(&Mark::Deleted { at: Moment(30), by_retention: false, parts: Vec::new(), kind: None }) };
    let arrived = delete_arrived_with(&v.view(), &in_force, &mark_key_of(&rows.voiceprint), &deleted, MarkLanding::InBatch).expect("and when its mark arrives");
    assert_eq!(arrived.reach[0].key, rows.voiceprint);
}
