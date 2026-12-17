//! The catalogue reports requests from the pin in force, not grants or pending upgrades.

use core_base::register::Name;
use core_decls::grant::pack_holder;
use core_gate::core_body::part_a::pack::{
    CatalogueEntry, CatalogueListing, LIST_CATALOGUE, Nothing, listing_here,
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Times};
use core_pack::{PackState, verbs};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::{ActInput, Declaration, Version};
use core_rows::scope::Moment;
use core_secret::Keystore;
use core_store::Overlay;
use std::any::type_name;

const PROBE: Name = Name::new("probe");
const PLAIN: Name = Name::new("plain");
const MAIL: Name = Name::new("setting.class.mail");
const VOICE: Name = Name::new("setting.class.voice");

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
fn only_the_pin_in_force_supplies_the_asked_setting_classes() {
    let mut gate = open();
    let mut probe = Declaration::new(PROBE, Version::new(1, 0, 0));
    probe.trust_asked.setting_classes.extend([VOICE, MAIL]);
    let plain = Declaration::new(PLAIN, Version::new(1, 0, 0));
    call(&mut gate, 1100, verbs::INSTALL, probe.encode());
    call(&mut gate, 1200, verbs::INSTALL, plain.encode());

    let installed = catalogue(&mut gate, 1300);
    let before = entry(&installed, PROBE);
    assert_eq!(before.setting_classes_asked, Some(vec![MAIL, VOICE]));
    assert_eq!(before.upgrade, None);
    assert_eq!(entry(&installed, PLAIN).setting_classes_asked, Some(vec![]));

    let mut offer = Declaration::new(PROBE, Version::new(2, 0, 0));
    offer
        .trust_asked
        .setting_classes
        .insert(Name::new("setting.class.chat"));
    call(&mut gate, 1400, verbs::UPGRADE, offer.encode());
    let offered = catalogue(&mut gate, 1500);
    let after = entry(&offered, PROBE);
    assert_eq!(after.upgrade, Some(offer.pin()));
    assert_eq!(after.pin_in_force, Some(probe.pin()));
    assert_eq!(after.setting_classes_asked, before.setting_classes_asked);
    assert_eq!(after.holder_id, pack_holder(&PROBE).id);
    assert_eq!(after.state, PackState::Active);
    assert!(offered.unreadable.is_empty());

    let bytes = postcard::to_allocvec(&offered).unwrap();
    let back: CatalogueListing = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(back, offered);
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

#[test]
fn the_catalogue_form_walks_the_listing_type() {
    let mut forms = FormNames::default();
    core_gate_bodies::forms::all(&mut forms);
    let name = Name::new("pack.catalogue_listing");
    let listing = Walked::Form(type_name::<CatalogueListing>());
    assert!(forms.0.contains(&(name, listing)));
}
