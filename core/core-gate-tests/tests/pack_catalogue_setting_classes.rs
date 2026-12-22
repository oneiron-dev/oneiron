//! The catalogue names a pack whose declaration cannot be read as one that asks for nothing it knows of, and names
//! apart the rows it cannot read at all.

mod laboratory;
use core_base::register::Name;
use core_gate::core_body::part_a::pack::listing_here;
use core_rows::store::View;
use core_store::Overlay;
use laboratory::*;

const PLAIN: Name = Name::new("plain");

#[test]
fn an_unreadable_declaration_is_not_an_empty_request_or_an_unreadable_row() {
    let plain = pack_of(declared(PLAIN, &[]), |_| Ok(Default::default()));
    let lab = Lab::with_packs(vec![plain.clone()]);
    // The damage is in a copy of the rows alone: the kept bytes of one declaration, and one row whole.
    let mut view = Overlay::go_off_the_record(lab.rows()).unwrap();
    let (mut row, mut pack) = core_pack::read_row(&view, &PLAIN).unwrap().unwrap();
    pack.held.get_mut(&plain.0.pin().hash).unwrap().clear();
    row.body = encode(&pack);
    view.write(core_pack::row_key(&PLAIN), row.clone()).unwrap();
    let broken = core_pack::row_key(&Name::new("broken"));
    row.body.clear();
    view.write(broken.clone(), row).unwrap();

    let listing = listing_here(&view, &lab.gate.verbs, &[]);
    let listed = listing.packs.iter().find(|p| p.name == PLAIN).unwrap();
    assert_eq!(listed.pin_in_force, Some(plain.0.pin()));
    assert_eq!(listed.setting_classes_asked, None);
    assert_eq!(listing.unreadable, vec![broken]);
}
