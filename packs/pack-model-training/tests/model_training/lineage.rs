//! What enters a set by its lineage (the lead's group B, line 4; old `training_pack/export.rs` lines 66 to 95): rows
//! derived with the core's `memory.put_record` and its `written_from`, cut through the Gate.

use crate::harness::{home, note, notes, open, prepare};
use core_gate::core_body::part_a::memory::{PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;

/// The core's own kind of a plain record (`core-memory`'s `shapes::KIND_RECORD`).
const KIND_RECORD: Name = Name::new("memory.record");
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use proofs_host::Vault;

/// The Owner writes a record derived from `from` with the core's own verb: a row whose sources are real.
pub fn derived(vault: &mut Vault, text: &str, from: Vec<RowKey>) -> RowKey {
    let input = PutRecordInput { kind: KIND_RECORD, text: text.into(), fields: Default::default(), source: Source::UserStated, level: level::PRIVATE, written_from: from, origin: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&input).expect("encodes"), ..core_pack_api::ActInput::default() };
    proofs_host::decode(&proofs_host::done(vault.owner_frame(PUT_RECORD, frame, home()), &PUT_RECORD).0)
}

/// A row with two parents, one the Owner's and one a member's, is left out by its own word until the cut accounts for
/// every parent: its words are in no part, while the member's source is off.
#[test]
fn a_row_with_two_parents_is_left_out_by_its_own_word_and_its_words_are_in_no_part() {
    let mut vault = open();
    let member = vault.let_in("a member", Some(home()));
    let mut rows = notes(&mut vault, 12, "the owner's own words");
    let owners = rows[0].clone();
    let theirs = note(&mut vault, Some(member.key), "a member's words");
    let both = derived(&mut vault, "quail-cobalt-4417 drawn from both", vec![owners, theirs]);
    rows.push(both);
    let cut = prepare(&mut vault, rows);
    assert!(cut.left_out.contains(&(pack_model_training::pure::LEFT_MANY_PARENTS, 1)), "{:?}", cut.left_out);
    assert!(vault.large_bytes_holding(b"quail-cobalt-4417").is_empty(), "no stored part holds the row's words");
}

/// Only a record of Memory's enters a set, by its text (old `training_pack/export.rs` lines 86 to 95 took one kind of
/// row and no other): an entity of the core's (a contact) is left out by its word, and its raw body is copied into
/// no part. (A row of a plain table is not given by Memory's read at all: it is left out as not shown.)
#[test]
fn a_row_that_is_not_a_record_is_left_out_by_its_word_and_no_raw_body_is_copied() {
    let mut vault = open();
    let mut rows = notes(&mut vault, 12, "the owner's own words");
    let input = PutEntityInput { kind: Name::new("memory.contact"), origin: b"a contact".to_vec(), label: "heron-slate-5521 a contact".into(), fields: Default::default(), level: level::PRIVATE, written_from: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&input).expect("encodes"), ..core_pack_api::ActInput::default() };
    let contact: RowKey = proofs_host::decode(&proofs_host::done(vault.owner_frame(PUT_ENTITY, frame, home()), &PUT_ENTITY).0);
    rows.push(contact.clone());
    // Whatever its source's switch: the Owner switches the entity's family on.
    let on = core_pack_api::decls::setting::Value::List(vec![core_pack_api::decls::setting::Value::Text(pack_model_training::pure::source_id(&contact))]);
    let set = vault.set(None, pack_model_training::keys::SOURCES_OTHERS, on);
    vault.done_or_confirmed(set, &core_gate::core_body::part_a::setting::SET);
    let cut = prepare(&mut vault, rows);
    assert!(cut.left_out.contains(&(pack_model_training::pure::LEFT_KIND_NOT_TAKEN, 1)), "{:?}", cut.left_out);
    assert!(vault.large_bytes_holding(b"heron-slate-5521").is_empty(), "no stored part holds the entity's body");
}

/// HIGH 5's half: a record derived from a SEALED entity never enters, whatever its source's switch (old
/// `training_pack/export.rs` lines 86 to 95: sealed families never feed training). The level is read from every row
/// of the family, whatever its table.
#[test]
fn a_record_written_from_a_sealed_entity_never_enters_even_with_its_family_switched_on() {
    let mut vault = open();
    let mut rows = notes(&mut vault, 12, "the owner's own words");
    let input = PutEntityInput { kind: Name::new("memory.contact"), origin: b"contact one".to_vec(), label: "a sealed contact".into(), fields: Default::default(), level: level::SEALED, written_from: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&input).expect("encodes"), ..core_pack_api::ActInput::default() };
    let sealed: RowKey = proofs_host::decode(&proofs_host::done(vault.owner_frame(PUT_ENTITY, frame, home()), &PUT_ENTITY).0);
    let from_it = derived(&mut vault, "ember-flint-9032 drawn from a sealed contact", vec![sealed.clone()]);
    rows.push(from_it);
    let on = core_pack_api::decls::setting::Value::List(vec![core_pack_api::decls::setting::Value::Text(pack_model_training::pure::source_id(&sealed))]);
    let set = vault.set(None, pack_model_training::keys::SOURCES_OTHERS, on);
    vault.done_or_confirmed(set, &core_gate::core_body::part_a::setting::SET);
    let cut = prepare(&mut vault, rows);
    assert!(cut.left_out.contains(&(pack_model_training::pure::LEFT_SEALED, 1)), "{:?}", cut.left_out);
    assert!(vault.large_bytes_holding(b"ember-flint-9032").is_empty(), "no stored part holds the record's words");
}
