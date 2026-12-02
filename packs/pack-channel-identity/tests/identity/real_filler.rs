//! One request through the base host against the REAL filler of `identity.provider`, the mailbox provider's pack
//! (the test provider of `harness` takes any name; this one makes only the local part it derives from the
//! address's id). What is proved: the two packs read each other's forms, the address the identity pack reserves
//! for a request that names the domain alone is byte for byte the one the filler derives, and the filler takes
//! that name and no other. The make itself is not reached: no server stands behind this vault, and the filler's
//! first read of its server is refused by the Gate (with a stand-in reached, by the filler's own need G19: a host
//! a Setting names; its doors against a provider-shaped stand-in are its own tests). The row stays reserved.

use crate::harness::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_channel_identity::forms::*;
use pack_channel_identity::{derived_local_part, kinds, own_address_id, verbs};
use proofs_host::{Build, Vault, done};

const DOMAIN: &str = "mail.example.net";

#[test]
fn a_request_that_names_the_domain_alone_reserves_the_address_the_real_filler_derives_the_real_filler_takes_that_name_and_no_other_and_a_reservation_it_refuses_is_withdrawn() {
    let mut vault = Vault::open(Build::default().with_pack(pack_channel_identity::declaration(), pack_channel_identity::body()).with_pack(pack_native_mail::declaration(), pack_native_mail::body()));
    vault.install(&pack_channel_identity::declaration());
    vault.install(&pack_native_mail::declaration());
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let request = |address: &str| RequestArgs { provider: pack_native_mail::PACK, platform: EMAIL, address: address.into(), shape: AddressShape::OwnAddress, face: Face::AgentNamedAddress, speaks_for: scout, facet: None };
    // With no server named the real filler describes no shape: nothing is reserved.
    let none = refusal(&mut vault, None, verbs::REQUEST, &request(DOMAIN));
    assert_eq!(none.word, pack_channel_identity::words::NOT_OFFERED, "{none:?}");
    assert!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).is_empty());
    done(vault.set_signed(None, pack_native_mail::keys::SERVER, Value::Text("mail-server.example.net".into())), &Name::new("setting.set"));
    // The reservation, under a key of the caller's so that the id is known here: the row's address is the derived one.
    let key = login_handle("the key of one request");
    let identity = own_address_id(scout, key);
    let reserved: Changed = call(&mut vault, None, verbs::RESERVE, &ReserveArgs { request: request(DOMAIN), key });
    assert_eq!((reserved.identity, reserved.state), (identity, StateSeen::Requested));
    let derived = format!("{}@{DOMAIN}", pack_native_mail::wire::derived_local_part(identity));
    assert_eq!(derived, format!("{}@{DOMAIN}", derived_local_part(identity)), "the two packs derive the same local part");
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [row] if row.address == derived && !row.asked), "the row holds the address the filler derives: {rows:?}");
    // The make, opened first: the real filler takes the derived name (it is past its own check of the name) and
    // its first read of the server is what the Gate refuses. The row stays reserved, its make opened.
    let _: Changed = call(&mut vault, None, verbs::OPEN_MAKE, &AddressRef { identity });
    let made = refusal(&mut vault, None, verbs::MAKE, &AddressRef { identity });
    assert!(made.word.as_str().starts_with("gate.") && made.why.contains("nativemail.server_api"), "the Gate refuses the filler's request to its server, not the filler the name: {made:?}");
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [row] if row.life.state == AddressState::Requested && row.make_opened && !row.asked && !row.no_make), "{rows:?}");
    // A named address: the real filler makes no name but the derived one, and says so before it reads anything.
    let named: Changed = call(&mut vault, None, verbs::RESERVE, &ReserveArgs { request: request(&format!("scout@{DOMAIN}")), key: login_handle("another key") });
    let _: Changed = call(&mut vault, None, verbs::OPEN_MAKE, &AddressRef { identity: named.identity });
    let not_derived = refusal(&mut vault, None, verbs::MAKE, &AddressRef { identity: named.identity });
    assert_eq!(not_derived.word, Name::new("nativemail.name_not_derived"), "{not_derived:?}");
    // TODAY'S TRUTH with the real filler: a make that was opened is given up only on the provider's proof, and
    // this filler's `prove` proves nothing without a reference of its own (and never "not held"): the withdraw
    // is refused and the row stands, its make open. A refusal of a fill is no proof that nothing left.
    let open_still = refusal(&mut vault, None, verbs::WITHDRAW, &AddressRef { identity: named.identity });
    assert_eq!(open_still.word, pack_channel_identity::words::MAKE_UNRESOLVED, "{open_still:?}");
    // A reservation whose make was never opened is withdrawn: its row says "not made", and its text is free again.
    let named: Changed = call(&mut vault, None, verbs::RESERVE, &ReserveArgs { request: request(&format!("ranger@{DOMAIN}")), key: login_handle("a key never opened") });
    let withdrawn: Changed = call(&mut vault, None, verbs::WITHDRAW, &AddressRef { identity: named.identity });
    assert_eq!(withdrawn.state, StateSeen::NotMade);
    let never: Changed = call(&mut vault, None, verbs::MAKE, &AddressRef { identity: named.identity });
    assert_eq!(never.state, StateSeen::NotMade, "a withdrawn reservation is made by nobody");
    let courier = id_of(&vault.let_in_agent("Courier", Some(home())));
    let free: Changed = call(&mut vault, None, verbs::RESERVE, &ReserveArgs { request: RequestArgs { speaks_for: courier, ..request(&format!("ranger@{DOMAIN}")) }, key: login_handle("a third key") });
    assert_eq!(free.state, StateSeen::Requested, "the withdrawn text is reserved by another agent: a new row");
    assert_ne!(free.identity, named.identity);
}
