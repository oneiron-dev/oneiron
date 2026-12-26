//! The catalogue names a pack whose declaration cannot be read as one that asks for nothing it knows of, and names
//! apart the rows it cannot read at all.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_gate::core_body::part_a::pack::listing_here;
use core_store::{Change, Op, Row, RowKey, Store};
use laboratory::*;

const PLAIN: Name = Name::new("plain");

#[test]
fn an_unreadable_declaration_is_not_an_empty_request_or_an_unreadable_row() {
    let plain = pack_of(declared(PLAIN, &[]), |_| Ok(Default::default()));
    let lab = Lab::with_packs(vec![plain.clone()]);
    // The damage is in a copy of the rows alone: the kept bytes of one declaration, and one row whole.
    let held = lab.rows();
    let put = |(key, row): (&RowKey, &Row)| Op::Put {
        key: key.clone(),
        row: row.clone(),
    };
    let mut ops: Vec<Op> = held
        .raw_rows()
        .map(|(key, row)| put((&key, &row)))
        .collect();
    let (mut row, mut pack) = core_pack::read_row(&held, &PLAIN).unwrap().unwrap();
    pack.held.get_mut(&plain.0.pin().hash).unwrap().clear();
    row.body = encode(&pack);
    ops.push(put((&core_pack::row_key(&PLAIN), &row)));
    let broken = core_pack::row_key(&Name::new("broken"));
    row.body.clear();
    ops.push(put((&broken, &row)));
    let (copy, mut writer) = Store::open_in_memory();
    let expects = Vec::new();
    writer.apply(Change { expects, ops }).unwrap();

    let listing = listing_here(&copy.snapshot(), &lab.gate.verbs, &[]);
    let listed = listing.packs.iter().find(|p| p.name == PLAIN).unwrap();
    assert_eq!(listed.pin_in_force, Some(plain.0.pin()));
    assert_eq!(listed.setting_classes_asked, None);
    assert_eq!(listing.unreadable, vec![broken]);
}
