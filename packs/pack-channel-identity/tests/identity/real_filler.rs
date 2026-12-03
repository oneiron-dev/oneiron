//! One request through the base host against the REAL filler of `identity.provider`, the mailbox provider's pack
//! (the test provider of `harness` takes any name; this one makes only the local part it derives from the
//! address's id). What is proved: the two packs read each other's forms, the address the identity pack reserves
//! for a request that names the domain alone is byte for byte the one the filler derives, and the filler takes
//! that name and no other. The make itself is not reached: no server stands behind this vault, and the filler's
//! first read of its server is refused by the Gate (with a stand-in reached, by the filler's own need G19: a host
//! a Setting names; its doors against a provider-shaped stand-in are its own tests). The row stays reserved, and
//! once its make was opened only the provider's proof gives it up: this filler's `prove` gives none without a
//! reference of its own. The second test is sentence 4's door against the real filler, as far as it goes today.

use crate::harness::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_channel_identity::forms::*;
use pack_channel_identity::{derived_local_part, kinds, own_address_id, verbs};
use proofs_host::{Build, Vault, done};

const DOMAIN: &str = "mail.example.net";

#[test]
fn a_request_that_names_the_domain_alone_reserves_the_address_the_real_filler_derives_the_real_filler_takes_that_name_and_no_other_and_only_a_reservation_whose_make_was_never_opened_is_withdrawn() {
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
    // The filler stops before anything leaves: the Gate refuses its read of the server, or (since native-mail names its
    // kept login by the Owner's risky Setting) the filler itself says no login of the server is named.
    let stopped_before_the_server = (made.word.as_str().starts_with("gate.") && made.why.contains("nativemail.server_api"))
        || (made.word.as_str() == "identity.not_offered" && made.why.contains("nativemail.login"));
    assert!(stopped_before_the_server, "the filler's request to its server is stopped, not the filler the name: {made:?}");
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

/// Sentence 4 against the REAL filler, as far as it goes through the base host today. The usual request (the
/// domain alone) reserves ONE row that holds the address the filler derives, commits that its make is asked and
/// asks the real filler's `provision`; the filler's first read of its server is what the Gate refuses (the
/// filler's own need G19: the base host reaches no host a Setting names). The same request again is answered the
/// same row and reserves no second one. NOT reached against the real filler, all behind G19: an account made,
/// `provisioned` and `bound`, the look-up of an unknown outcome through `prove`, and the count at the provider.
#[test]
fn the_usual_request_against_the_real_filler_reserves_one_row_opens_its_make_and_stops_at_the_fillers_first_read_of_its_server_and_asked_again_it_reserves_no_second_row() {
    let mut vault = Vault::open(Build::default().with_pack(pack_channel_identity::declaration(), pack_channel_identity::body()).with_pack(pack_native_mail::declaration(), pack_native_mail::body()));
    vault.install(&pack_channel_identity::declaration());
    vault.install(&pack_native_mail::declaration());
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    done(vault.set_signed(None, pack_native_mail::keys::SERVER, Value::Text("mail-server.example.net".into())), &Name::new("setting.set"));
    let usual = RequestArgs { provider: pack_native_mail::PACK, platform: EMAIL, address: DOMAIN.into(), shape: AddressShape::OwnAddress, face: Face::AgentNamedAddress, speaks_for: scout, facet: None };
    let mut first = None;
    for _ in 0..2 {
        let stopped = refusal(&mut vault, None, verbs::REQUEST, &usual);
        let stopped_before_the_server = (stopped.word.as_str().starts_with("gate.") && stopped.why.contains("nativemail.server_api"))
            || (stopped.word.as_str() == "identity.not_offered" && stopped.why.contains("nativemail.login"));
        assert!(stopped_before_the_server, "the filler's read of its server is stopped before it leaves: {stopped:?}");
        let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
        let [row] = rows.as_slice() else { panic!("one reservation, whatever the number of requests: {rows:?}") };
        assert!(row.life.state == AddressState::Requested && row.make_opened && !row.asked && !row.no_make, "reserved, its make opened, no outcome: {row:?}");
        let born = row.born_under.expect("the key the address was born under");
        assert_eq!(row.address, format!("{}@{DOMAIN}", pack_native_mail::wire::derived_local_part(own_address_id(scout, born))), "the address the real filler derives");
        assert_eq!(*first.get_or_insert(born), born, "the second request is answered the first reservation");
    }
}
