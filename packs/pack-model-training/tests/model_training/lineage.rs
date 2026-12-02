//! What enters a set by its lineage (the lead's group B, line 4; old `training_pack/export.rs` lines 66 to 95): rows
//! derived with the core's `memory.put_record` and its `written_from`, cut through the Gate.

use crate::harness::{home, note, notes, open, prepare};
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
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
