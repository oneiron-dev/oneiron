use crate::harness::{contact, home, notes, open, prepare, record};
use core_gate::core_body::part_a::memory::{PUT_ENTITY, PUT_RECORD, PutRecordInput};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use pack_model_training::pure::{LEFT_NOT_SHOWN, LEFT_SEALED};

#[test]
fn a_row_that_is_not_a_record_is_left_out_by_its_word_and_no_raw_body_is_copied() {
    let mut vault = open();
    let mut rows = notes(&mut vault, 12, "the owner's own words");
    let readable: RowKey = vault.owner_at(
        PUT_ENTITY,
        &contact(b"contact one", "heron-slate-5521 a contact", level::PRIVATE),
        home(),
    );
    let sealed: RowKey = vault.owner_at(
        PUT_ENTITY,
        &contact(b"contact two", "heron-slate-5522 a sealed contact", level::SEALED),
        home(),
    );
    let derived = PutRecordInput {
        source: Source::UserStated,
        written_from: vec![sealed.clone()],
        ..record("ember-flint-9032 drawn from a sealed contact")
    };
    let child: RowKey = vault.owner_at(PUT_RECORD, &derived, home());
    let absent = RowKey::new(Name::new("notes.note"), b"heron-slate-5523".to_vec());
    rows.extend([readable.clone(), sealed.clone(), absent, child]);
    let cut = prepare(&mut vault, rows);
    assert_eq!(cut.left_out, [(LEFT_NOT_SHOWN, 1), (LEFT_SEALED, 2)]);
    assert_eq!(cut.training.rows + cut.held_out.rows, 13);
    assert_eq!(vault.large_bytes_holding(b"heron-slate-5521 a contact\n").len(), 1);
    let stored = vault.stored_rows();
    for key in [readable, sealed] {
        let (_, row) = stored.iter().find(|(at, _)| at == &key).expect("contact stored");
        assert!(vault.large_bytes_holding(&row.body).is_empty());
    }
    for hidden in ["heron-slate-5522", "heron-slate-5523", "ember-flint-9032"] {
        let holding = vault.large_bytes_holding(hidden.as_bytes());
        assert!(holding.is_empty(), "{hidden} should be absent from {holding:?}");
    }
}
