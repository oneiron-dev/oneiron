//! The sentences of the pack's gate (its brief, section 6), each named as the sentence, as far as the core and the
//! stand-in box carry them. "One press" is counted at the far side: the rows of the test site's own table. A
//! sentence that needs the real box is NOT PASSED until browser-automation lands (NOTES.md says which).

use super::the_box::{PRESSED, Pressed, Site};
use super::*;
use core_gate::types::{CallId};
use pack_linkedin::forms::{SeatUnset, SeatUnsetArgs};
use proofs_host::refused;

fn presses(vault: &mut Vault) -> Vec<Pressed> {
    vault.rows_of::<Pressed>(&PRESSED)
}

/// Every stored row of this pack's own two tables. The read closes the vault: reopen it.
fn own_rows(vault: &mut Vault) -> Vec<(RowKey, Vec<u8>)> {
    let tables = [pack_linkedin::kinds::SEND, pack_linkedin::kinds::SEAT];
    vault.stored_rows().into_iter().filter(|(key, _)| tables.contains(&key.table)).map(|(key, row)| (key, row.body.clone())).collect()
}

/// The port's answer through the real channels pack: `channels.read` (`Carried`) asks this filler's `describe`, and
/// what it answers is what this pack declares it carries, read with the channels pack's own form.
#[test]
fn the_channels_pack_reads_what_linkedin_carries_through_its_describe() {
    let mut vault = vault_with(Site::Shows);
    let answer: pack_channels::forms::ReadAnswer = vault.owner(pack_channels::verbs::READ, &pack_channels::forms::ReadArgs::Carried { platform: pack_linkedin::PACK }, home());
    let pack_channels::forms::ReadAnswer::Carried(described) = answer else { panic!("the read answers what is carried: {answer:?}") };
    assert_eq!(postcard::to_allocvec(&described).unwrap(), postcard::to_allocvec(&pack_linkedin::body::described()).unwrap(), "byte for byte");
    assert_eq!(described.words.iter().map(|w| w.word.as_str()).collect::<Vec<_>>(), vec!["send", "connect"]);
    assert!(described.words.iter().all(|w| !w.metered && w.repeat == pack_channels::forms::Repeat::NonIdempotentInterrupt));
}

/// The forms of the port spelled again in this pack read as the channels pack's own, byte for byte: one request and
/// one answer of each operation it fills.
#[test]
fn the_forms_of_the_port_read_byte_for_byte_as_the_channels_packs_own() {
    use pack_linkedin::forms as mine;
    fn same<A: serde::Serialize, B: serde::Serialize + serde::de::DeserializeOwned>(value: &A) {
        let bytes = postcard::to_allocvec(value).unwrap();
        let theirs: B = postcard::from_bytes(&bytes).expect("the channels pack reads this pack's bytes");
        assert_eq!(postcard::to_allocvec(&theirs).unwrap(), bytes);
    }
    let key = identity();
    let source = RowKey::by_id(Name::new("memory.record"), key);
    same::<_, pack_channels::forms::EncodeRequest>(&mine::EncodeRequest {
        word: "send".into(),
        key,
        identity: key,
        from: "mo-member".into(),
        thread: "2-abc".into(),
        text: WORDS.into(),
        about: Some("x".into()),
        mark: None,
        take_back: false,
        source,
        source_revision: key,
    });
    for encoded in [mine::Encoded::Delivered { service_id: "m".into() }, mine::Encoded::Leaving, mine::Encoded::Unknown, mine::Encoded::Failed { reason: "already_pending".into() }] {
        same::<_, pack_channels::forms::Encoded>(&encoded);
    }
    same::<_, pack_channels::forms::LookupRequest>(&mine::LookupRequest { identity: key, key });
    for looked in [mine::LookedUp::Taken { service_id: "m".into() }, mine::LookedUp::Refused { reason: "r".into() }, mine::LookedUp::NotThere, mine::LookedUp::CannotTell, mine::LookedUp::StillLeaving, mine::LookedUp::WaitsForAPerson] {
        same::<_, pack_channels::forms::LookedUp>(&looked);
    }
    same::<_, pack_channels::forms::PullRequest>(&mine::PullRequest { identity: key, from: "mo-member".into(), cursor: Some("c".into()) });
    same::<_, pack_channels::forms::Pulled>(&mine::Pulled { bytes: vec![1, 2], cursor: None, more: true });
    same::<_, pack_channels::forms::DecodeRequest>(&mine::DecodeRequest { identity: key, bytes: vec![3] });
    let event = mine::EventIn { id: "m".into(), thread: "t".into(), from: "Ada".into(), sort: mine::EventSort::Message, text: "w".into(), about: None, mark: None, taken_back: false, at: core_pack_api::rows::scope::Moment(5), reaction_id: None };
    same::<_, pack_channels::forms::Decoded>(&mine::Decoded { events: vec![event] });
}

/// The forms of `identity.read.own` spelled again in this pack read as the channel-identity pack's own, byte for
/// byte: the request this pack sends and the answer it reads (the pack has landed).
#[test]
fn the_forms_of_the_identity_read_read_byte_for_byte_as_the_channel_identity_packs_own() {
    use pack_channel_identity::{address_life, forms as theirs, selection, standing};
    use pack_linkedin::forms as mine;
    let ask = postcard::to_allocvec(&mine::ReadArgs::Address { identity: identity() }).unwrap();
    assert_eq!(postcard::to_allocvec(&theirs::ReadArgs::Address { identity: identity() }).unwrap(), ask);
    let seen = theirs::AddressSeen {
        identity: identity(),
        platform: pack_linkedin::PACK,
        address: "mo-member".into(),
        shape: address_life::AddressShape::Delegated,
        face: selection::Face::OwnerAccount,
        speaks_for: identity(),
        facet: None,
        provider: None,
        state: theirs::StateSeen::Bound,
        held_back_until: None,
        standing: standing::Standing::Good,
        start_mode: Some(Name::new("identity.always_ask")),
    };
    let bytes = postcard::to_allocvec(&theirs::ReadAnswer::Addresses(vec![seen])).unwrap();
    let read: mine::ReadAnswer = postcard::from_bytes(&bytes).expect("this pack reads the channel-identity pack's answer");
    let mine::ReadAnswer::Addresses(read) = &read else { panic!("addresses: {read:?}") };
    assert_eq!((read[0].shape, read[0].state, read[0].address.as_str()), (mine::AddressShape::Delegated, mine::StateSeen::Bound, "mo-member"));
    assert_eq!(postcard::to_allocvec(&mine::ReadAnswer::Addresses(read.clone())).unwrap(), bytes, "byte for byte");
}

/// HIGH gate.rs:105 (A4, and A1's seat): what every pack owes, a reader who must not see does not see. A REAL member
/// at the same place, holding the pack's member powers, without that seat: their `linkedin.seat.set` naming the
/// Owner's address and seat is refused (the address is not theirs, and the seat answers only its run), their
/// `linkedin.seat.unset` of that address takes back nothing and tells nothing, and the Owner's mapping stands as it
/// was. A send at another place is refused before any seat is read (`linkedin.send_not_offered`, the fifth run; the
/// seat rule under it is proved on the bench, `a_seat_taken_back_is_unbound_at_its_key_and_a_send_and_a_pull_find_no_seat`).
/// (The kind's declared rule `SubjectAndOwner`: need G95.)
#[test]
fn a_member_with_the_packs_powers_at_the_same_place_names_and_takes_back_no_seat_of_another_member() {
    let mut vault = vault_with(Site::Shows);
    let seat = a_seat(&mut vault);
    let before = own_rows(&mut vault);
    vault.reopen();
    let member = vault.let_in("member", Some(home()));
    let refusal = refused(vault.call_as(&member.key, pack_linkedin::verbs::SEAT_SET, &SeatArgs { identity: identity(), seat }, home()));
    assert_eq!(refusal.word, pack_linkedin::words::NOT_THE_MEMBERS_ADDRESS, "{refusal:?}");
    let unset: SeatUnset = vault.done_by(Some(member.key.clone()), pack_linkedin::verbs::SEAT_UNSET, &SeatUnsetArgs { identity: identity() }, home());
    assert!(!unset.removed, "nothing of the member's own stood");
    assert_eq!(own_rows(&mut vault), before, "the Owner's mapping stands as it was");
    vault.reopen();
    let elsewhere = Place::whole_world(Id::of(Purpose::new("linkedin.test"), &[b"elsewhere"]));
    let turn: proofs_test_client::forms::PutOutput = vault.owner(proofs_test_client::verbs::PUT, &proofs_test_client::forms::PutArgs { text: WORDS.to_string() }, elsewhere);
    let bound: Bound = vault.owner(pack_channels::verbs::THREAD_BIND, &BindArgs { thread: None, to: Some(Binding { platform: pack_linkedin::PACK, outside: the_box::THREAD.to_string() }), contacts: vec![CONTACT.to_string()] }, elsewhere);
    let mut frame = send_frame("send", &bound.thread, &record_key(RecordId(turn.note)));
    frame.place = Some(elsewhere);
    let answer = vault.host().call_with_this_machines_key(CallId::of(&[b"elsewhere"]), pack_channels::verbs::SEND, frame.encode(), elsewhere).expect("the Owner's key");
    let refusal = refused(answer);
    assert!(refusal.why.contains(pack_linkedin::words::SEND_NOT_OFFERED.as_str()), "{refusal:?}");
    assert_eq!(presses(&mut vault).len(), 0);
}
