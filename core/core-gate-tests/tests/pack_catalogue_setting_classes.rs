//! The catalogue reports requests from the pin in force, not grants or pending upgrades.

use core_base::register::Name;
use core_gate::core_body::part_a::pack::{
    CatalogueEntry, CatalogueListing, LIST_CATALOGUE, Nothing, listing_here,
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Times};
use core_pack::verbs;
use core_pack_api::{ActInput, Declaration, Version};
use core_rows::scope::Moment;
use core_secret::Keystore;
use core_store::Overlay;

const PROBE: Name = Name::new("probe");
const PLAIN: Name = Name::new("plain");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn open() -> Gate {
    OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1000))
        .start(Start::OwnersKey)
        .first_person("Owner")
        .open()
        .unwrap()
}

fn call(gate: &mut Gate, ms: u64, verb: Name, args: Vec<u8>) -> Vec<u8> {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let req = CallReq {
        call,
        verb,
        input: ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
        presented: gate.present_signing_key(call, at(ms)).unwrap(),
        for_whom: None,
        place: vault_place(),
    };
    match gate.call(req, at(ms)) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected a completed call, got {other:?}"),
    }
}

fn catalogue(gate: &mut Gate, ms: u64) -> CatalogueListing {
    let args = postcard::to_allocvec(&Nothing).unwrap();
    postcard::from_bytes(&call(gate, ms, LIST_CATALOGUE, args)).unwrap()
}

fn entry(listing: &CatalogueListing, name: Name) -> &CatalogueEntry {
    listing.packs.iter().find(|p| p.name == name).unwrap()
}

#[test]
fn an_unreadable_declaration_is_not_an_empty_request_or_an_unreadable_row() {
    let mut gate = open();
    let plain = Declaration::new(PLAIN, Version::new(1, 0, 0));
    call(&mut gate, 1100, verbs::INSTALL, plain.encode());

    // Damage only the held bytes in a snapshot. A separate broken row must still be named.
    let mut view = Overlay::go_off_the_record(gate.store.snapshot()).unwrap();
    let (mut row, mut pack) = core_pack::read_row(&view, &PLAIN).unwrap().unwrap();
    pack.held.get_mut(&plain.pin().hash).unwrap().clear();
    row.body = postcard::to_allocvec(&pack).unwrap();
    view.write(core_pack::row_key(&PLAIN), row.clone()).unwrap();
    let broken = core_pack::row_key(&PROBE);
    row.body.clear();
    view.write(broken.clone(), row).unwrap();

    let listing = listing_here(&view, &gate.verbs, &[]);
    let listed = entry(&listing, PLAIN);
    assert_eq!(listed.pin_in_force, Some(plain.pin()));
    assert_eq!(listed.setting_classes_asked, None);
    assert_eq!(listing.unreadable, vec![broken]);
}
