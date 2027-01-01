use crate::laboratory::*;
use core_base::register::Name;
use core_gate::core_body::part_a::pack::{CatalogueListing, LIST_CATALOGUE, Nothing};
use core_rows::store::{Batch, Draft};

#[test]
fn an_unreadable_declaration_is_not_an_empty_request_or_an_unreadable_row() {
    const PLAIN: Name = Name::new("plain");
    let plain = pack_of(declared(PLAIN, &[]), |_| Ok(Default::default()));
    let pin = plain.0.pin();
    let mut lab = Lab::with_packs(vec![plain]);
    let listed = |lab: &mut Lab, unreadable: Vec<_>| {
        let listing: CatalogueListing = lab.read(OWNER, LIST_CATALOGUE, &Nothing);
        assert_eq!(listing.unreadable, unreadable);
        let pack = listing.packs.into_iter().find(|p| p.name == PLAIN).unwrap();
        assert_eq!(pack.pin_in_force.as_ref(), Some(&pin));
        pack.setting_classes_asked
    };
    assert_eq!(listed(&mut lab, vec![]), Some(vec![]));

    let (row, mut pack) = core_pack::read_row(&lab.rows(), &PLAIN).unwrap().unwrap();
    pack.held.get_mut(&pin.hash).unwrap().clear();
    let broken = core_pack::row_key(&Name::new("broken"));
    lab.plant(
        Batch::new()
            .put(Draft::of(
                core_pack::row_key(&PLAIN),
                row.kind.clone(),
                row.place,
                &pack,
            ))
            .put(Draft::new(broken.clone(), row.kind, row.place, vec![])),
    );
    assert_eq!(listed(&mut lab, vec![broken]), None);
}
