//! The sentences of the pack's gate (its brief, section 6), each named as the sentence, as far as the core and the
//! stand-in box carry them. "One press" is counted at the far side: the rows of the test site's own table. A
//! sentence that needs the real box is NOT PASSED until browser-automation lands (NOTES.md says which).

use super::the_box::{PRESSED, Pressed, Site};
use super::*;
use core_gate::types::{CallAnswer, CallId};
use pack_linkedin::forms::{SeatRow, SeatUnset, SeatUnsetArgs};
use proofs_host::refused;

/// One send by the Owner under a call id of the test's choosing, so that the same call can be made again.
fn send_under(vault: &mut Vault, call: &str, frame: &ActInput) -> CallAnswer {
    vault.host().call_with_this_machines_key(CallId::of(&[call.as_bytes()]), pack_channels::verbs::SEND, frame.encode(), home()).expect("this machine keeps the Owner's key")
}

fn presses(vault: &mut Vault) -> Vec<Pressed> {
    vault.rows_of::<Pressed>(&PRESSED)
}

/// Every stored row of this pack's own two tables. The read closes the vault: reopen it.
fn own_rows(vault: &mut Vault) -> Vec<(RowKey, Vec<u8>)> {
    let tables = [pack_linkedin::kinds::SEND, pack_linkedin::kinds::SEAT];
    vault.stored_rows().into_iter().filter(|(key, _)| tables.contains(&key.table)).map(|(key, row)| (key, row.body.clone())).collect()
}

/// A bound thread, a turn and the member's seat: the frame of one send of `word`.
fn ready(vault: &mut Vault, word: &str, outside: &str) -> ActInput {
    a_seat(vault);
    let (turn, thread) = (a_turn(vault, WORDS), a_thread(vault, outside));
    send_frame(word, &thread, &turn)
}

/// THE FIFTH RUN, item 1 (the outside reader's HIGH 1 to 4), through the base host: a send and a request to connect
/// through the channels pack are refused by this filler with its own word, `linkedin.send_not_offered`, BEFORE its
/// first call of the box (the look that came first is refused for a missing power, G74: that word is not reached).
/// Nothing is pressed, nothing journalled, no delivery row. Sentences 1, 2, 5, 6 and 7 stay NOT PASSED behind it.
#[test]
fn a_send_and_a_connect_through_the_base_host_are_refused_with_linkedin_send_not_offered_before_the_box_is_called() {
    for (site, word, outside) in [(Site::Shows, "send", the_box::THREAD), (Site::ProfilePending, "connect", the_box::COUNTERPARTY.1)] {
        let mut vault = vault_with(site);
        let frame = ready(&mut vault, word, outside);
        let refusal = refused(send_under(&mut vault, "one send", &frame));
        assert_eq!(refusal.word, pack_channels::words::NO_PLATFORM, "{refusal:?}");
        assert!(refusal.why.contains(pack_linkedin::words::SEND_NOT_OFFERED.as_str()), "the filler refuses with its own word: {refusal:?}");
        assert!(!refusal.why.contains("grant.missing_power"), "no call of the box was made: {refusal:?}");
        assert_eq!(presses(&mut vault).len(), 0, "nothing pressed");
        assert!(own_rows(&mut vault).iter().all(|(key, _)| key.table != pack_linkedin::kinds::SEND), "nothing journalled");
        assert!(deliveries(&mut vault).is_empty(), "no delivery row");
    }
}

/// THE DOORS AGAINST THE REAL BOX (the third mend run, item 4: LI-RB1 TURNED ROUND). The root of LI-RB1 was this
/// pack's Grant: an inner act's view is narrowed to the reader of every holder on the way, the calling pack included,
/// and the seat's row takes the readers of its run's private record; with the core's `read` in the Grant asked, the
/// Owner opens a seat (`browser.open`) and `linkedin.seat.set`, called by the same Owner for his own address, reads it
/// through the real `browser.seat.read` and names it. What the real box now proves: the member's own seat is named
/// (the step before sentences 1, 2, 4 and 5). Each sentence's send is then refused by this filler before it calls the
/// box (`linkedin.send_not_offered`, the fifth run), nothing is journalled. The held press is
/// NOT reached through the real Gate today; the run again after a yes or a no is proved on the bench only.
#[test]
fn with_the_real_box_the_members_own_seat_is_named_and_a_send_is_refused_with_linkedin_send_not_offered() {
    use pack_browser_automation::forms::{OpenArgs, SeatSeen};
    let mut vault = vault_with_the_real_box();
    let _: Id = vault.owner(BIND, &(), home());
    let seen: SeatSeen = vault.owner(pack_browser_automation::verbs::OPEN, &OpenArgs::default(), home());
    let set: pack_linkedin::forms::SeatSet = vault.owner(pack_linkedin::verbs::SEAT_SET, &SeatArgs { identity: identity(), seat: seen.seat }, home());
    assert_eq!(set.seat, seen.seat, "the member's own seat is read and named");
    let frame = send_frame("send", &a_thread(&mut vault, the_box::THREAD), &a_turn(&mut vault, WORDS));
    let refusal = refused(send_under(&mut vault, "one send", &frame));
    assert_eq!(refusal.word, pack_channels::words::NO_PLATFORM, "{refusal:?}");
    assert!(refusal.why.contains(pack_linkedin::words::SEND_NOT_OFFERED.as_str()), "refused before the box is called: {refusal:?}");
    assert!(!refusal.why.contains("grant.missing_power"), "the box's driver is not reached: {refusal:?}");
    assert!(own_rows(&mut vault).iter().all(|(key, _)| key.table != pack_linkedin::kinds::SEND), "nothing journalled");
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
    let mine::ReadAnswer::Addresses(read) = &read;
    assert_eq!((read[0].shape, read[0].state, read[0].address.as_str()), (mine::AddressShape::Delegated, mine::StateSeen::Bound, "mo-member"));
    assert_eq!(postcard::to_allocvec(&mine::ReadAnswer::Addresses(read.clone())).unwrap(), bytes, "byte for byte");
}

/// Sentence 3, the half this pack holds: the rows it would bring to `delivery.pace` are taken by that key as the
/// Owner sets them. The sixteenth send waiting by them is NOT PASSED (LI-N1, and the delivery pack's G33).
#[test]
fn sentence_3_the_pace_rows_of_linkedin_are_taken_by_the_key_of_the_delivery_pack() {
    let build = Build::default().with_pack(pack_delivery_policy::declaration(), pack_delivery_policy::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_delivery_policy::declaration());
    let set = vault.set(None, pack_linkedin::keys::DELIVERY_PACE, pack_linkedin::pace_rows());
    assert!(matches!(set, CallAnswer::Done { .. }), "{set:?}");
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

fn seat_rows(vault: &mut Vault) -> Vec<SeatRow> {
    vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_linkedin::kinds::SEAT).map(|(_, row)| row.read_in_form::<SeatRow>().expect("a seat row reads")).collect()
}

/// HIGH body.rs:130 (A3): the member takes their seat back with the pack's own verb, and the row is UNBOUND at its
/// key with its moment, not deleted: on a vault of two machines the other copy holds it unbound after the next
/// exchange (a plain delete would not travel, and the other copy would keep the binding). A send after it is refused
/// before any seat is read (the fifth run); that a send and a pull then find no seat is proved on the bench.
#[test]
fn a_seat_taken_back_on_one_machine_is_unbound_on_the_other_after_an_exchange() {
    let mut vault = vault_with(Site::Shows);
    a_seat(&mut vault);
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    let travelled = seat_rows(&mut second);
    assert_eq!(travelled.iter().map(|row| row.unbound_at.is_none()).collect::<Vec<_>>(), vec![true], "the mapping travelled to the other copy");
    second.reopen();
    vault.reopen();
    let unset: SeatUnset = vault.owner(pack_linkedin::verbs::SEAT_UNSET, &SeatUnsetArgs { identity: identity() }, home());
    assert!(unset.removed);
    vault.exchange_with(&mut second);
    let on_the_other = seat_rows(&mut second);
    assert_eq!(on_the_other.iter().map(|row| row.unbound_at.is_some()).collect::<Vec<_>>(), vec![true], "the other copy holds the row unbound");
    let here = seat_rows(&mut vault);
    assert_eq!(here.iter().map(|row| row.unbound_at.is_some()).collect::<Vec<_>>(), vec![true], "this copy too");
    vault.reopen();
    let frame = {
        let (turn, thread) = (a_turn(&mut vault, WORDS), a_thread(&mut vault, the_box::THREAD));
        send_frame("send", &thread, &turn)
    };
    let refusal = refused(send_under(&mut vault, "after unset", &frame));
    assert!(refusal.why.contains(pack_linkedin::words::SEND_NOT_OFFERED.as_str()), "{refusal:?}");
}
