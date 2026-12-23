//! What enters a set by its lineage (the lead's group B, line 4; old `training_pack/export.rs` lines 66 to 95): rows
//! derived with the core's `memory.put_record` and its `written_from`, cut through the Gate.

use crate::harness::{home, notes, open, prepare};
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
    let input = PutRecordInput {
        kind: KIND_RECORD,
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: from,
        origin: Vec::new(),
        occurred: None,
    };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&input).expect("encodes"), ..core_pack_api::ActInput::default() };
    proofs_host::decode(&proofs_host::done(vault.owner_frame(PUT_RECORD, frame, home()), &PUT_RECORD).0)
}

/// The old rule's name: a readable row that is no record (an entity of the core's, a contact) is TAKEN now, by its
/// words and never as its raw body. A sealed one, and one that Memory's read does not give, are left out by their
/// words, and nothing of them is in a part.
#[test]
fn a_row_that_is_not_a_record_is_left_out_by_its_word_and_no_raw_body_is_copied() {
    let mut vault = open();
    let mut rows = notes(&mut vault, 12, "the owner's own words");
    let mut contact = |origin: &[u8], label: &str, level: u8| -> RowKey {
        let input = PutEntityInput {
            kind: Name::new("memory.contact"),
            origin: origin.to_vec(),
            label: label.into(),
            fields: Default::default(),
            level,
            written_from: Vec::new(),
        };
        let frame = core_pack_api::ActInput {
            place: Some(home()),
            args: postcard::to_allocvec(&input).expect("encodes"),
            ..core_pack_api::ActInput::default()
        };
        let put = vault.owner_frame(PUT_ENTITY, frame, home());
        proofs_host::decode(&proofs_host::done(put, &PUT_ENTITY).0)
    };
    let readable = contact(b"a contact", "heron-slate-5521 a contact", level::PRIVATE);
    let sealed = contact(b"a sealed contact", "heron-slate-5522 a sealed contact", level::SEALED);
    // No row of Memory's stands at this key: its read gives none.
    let unreadable = RowKey::new(Name::new("notes.note"), b"heron-slate-5523".to_vec());
    rows.extend([readable.clone(), sealed.clone(), unreadable]);
    let cut = prepare(&mut vault, rows);
    use pack_model_training::pure::{LEFT_NOT_SHOWN, LEFT_SEALED};
    let left_out = vec![(LEFT_NOT_SHOWN, 1), (LEFT_SEALED, 1)];
    assert_eq!(cut.left_out, left_out, "the readable entity is in a part");
    assert_eq!(cut.training.rows + cut.held_out.rows, 13);
    let holding = vault.large_bytes_holding(b"heron-slate-5521 a contact\n");
    assert_eq!(holding.len(), 1, "one stored part holds its words, as one line: {holding:?}");
    for (key, row) in vault.stored_rows() {
        if [&readable, &sealed].contains(&&key) {
            let holding = vault.large_bytes_holding(&row.body);
            assert!(holding.is_empty(), "no stored part holds an entity's raw body: {holding:?}");
        }
    }
    for left_out in [&b"heron-slate-5522"[..], b"heron-slate-5523"] {
        let holding = vault.large_bytes_holding(left_out);
        assert!(holding.is_empty(), "no large bytes hold anything of a row left out: {holding:?}");
    }
}

/// HIGH 5's half: a record derived from a SEALED entity never enters (old `training_pack/export.rs` lines 86 to 95:
/// sealed families never feed training). The level is read from every row of the family, whatever its table. No
/// setting switches a family on any more; nothing else lets this one in either.
#[test]
fn a_record_written_from_a_sealed_entity_never_enters_even_with_its_family_switched_on() {
    let mut vault = open();
    let mut rows = notes(&mut vault, 12, "the owner's own words");
    let input = PutEntityInput { kind: Name::new("memory.contact"), origin: b"contact one".to_vec(), label: "a sealed contact".into(), fields: Default::default(), level: level::SEALED, written_from: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&input).expect("encodes"), ..core_pack_api::ActInput::default() };
    let sealed: RowKey = proofs_host::decode(&proofs_host::done(vault.owner_frame(PUT_ENTITY, frame, home()), &PUT_ENTITY).0);
    let from_it = derived(&mut vault, "ember-flint-9032 drawn from a sealed contact", vec![sealed.clone()]);
    rows.push(from_it);
    let cut = prepare(&mut vault, rows);
    assert!(cut.left_out.contains(&(pack_model_training::pure::LEFT_SEALED, 1)), "{:?}", cut.left_out);
    assert!(vault.large_bytes_holding(b"ember-flint-9032").is_empty(), "no stored part holds the record's words");
}
