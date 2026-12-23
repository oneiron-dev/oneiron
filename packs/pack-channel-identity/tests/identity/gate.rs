//! The sentences of the pack's gate, one test each, named as the sentence (or as the part of it that the core
//! carries today; `NOTES.md` says which sentence is not passed, and for which need).

use crate::harness::*;
use core_gate::host::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use pack_channel_identity::forms::*;
use pack_channel_identity::{address_id, kinds, verbs, words};
use proofs_host::{done, refused};

/// Sentence 3 is not passed (a Grant at the row of one address is need G20). What holds today, on the side that
/// matters: an address that speaks for another person is never selected for a caller and never pinned by one who
/// is not shown it, and one address has one holder in the vault.
#[test]
fn an_address_that_speaks_for_another_person_is_never_selected_for_a_caller_and_an_address_has_one_holder() {
    let mut vault = open(Provides::AtOnce);
    let (bea, dee) = (vault.let_in("Bea", Some(home())), vault.let_in("Dee", Some(home())));
    let account = bind(&mut vault, Some(&bea), "bea@example.com");
    let thread = thread(&mut vault, Some(&dee), "the lease");
    for relationship in [None, Some(Relationship::WorkDeal)] {
        let none = refusal(&mut vault, Some(&dee), verbs::SELECT, &select(&thread, relationship));
        assert_eq!(none.word, words::NONE_FITS, "Bea's account does not speak for Dee: {none:?}");
    }
    let pin = refusal(&mut vault, Some(&dee), verbs::PIN, &PinArgs { thread: thread.clone(), identity: account });
    assert_eq!(pin.word, words::NO_SUCH_ADDRESS, "a sender pins no address that speaks for another: {pin:?}");
    assert!(stored::<PassportRow>(&mut vault, &kinds::PASSPORT).is_empty(), "and no passport was written");
    let taken = refusal(&mut vault, Some(&dee), verbs::BIND, &BindArgs { platform: EMAIL, address: " BEA@example.com ".into(), login: login_handle("dee"), facet: None });
    assert_eq!(taken.word, words::ADDRESS_TAKEN, "the same address in another spelling is the same address: {taken:?}");
    assert_eq!(address_id("email", " bea@EXAMPLE.com"), account);
    let unbind = refusal(&mut vault, Some(&dee), verbs::UNBIND, &AddressRef { identity: account });
    assert_eq!(unbind.word, words::NO_SUCH_ADDRESS, "another person's account is not hers to unbind: {unbind:?}");
}

/// The make is a send with no way back, and `identity.request` says so: an agent's request for an address of its
/// own waits for the Owner, nothing is reserved and nothing is asked of the provider before his yes, and ONE make
/// is asked whatever he is asked. Need CHID-N6, mended in the core (turned round): the Owner's one yes covers the
/// acts of the request's own pack below it of a laxer class (the reservation and the opening of the make, reversible
/// work) and the make: he is asked once.
#[test]
fn an_agents_request_reserves_nothing_and_asks_no_provider_before_the_owners_yes_and_one_make_is_asked_under_his_one_yes() {
    let mut vault = open(Provides::AtOnce);
    let scout = vault.let_in_agent("Scout", Some(home()));
    vault.give(Holder::person(scout.person), None, &[verbs::REQUEST, verbs::RESERVE, verbs::OPEN_MAKE, verbs::MAKE], Reach::Vault);
    let CallAnswer::Held { held, .. } = vault.call_as(&scout.key, verbs::REQUEST, &request_for(id_of(&scout), "scout@example.net"), home()) else { panic!("an agent's request waits for the Owner") };
    assert_eq!(provider_count(&mut vault, "provisions"), 0, "nothing is asked of the provider before the Owner's yes");
    assert!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).is_empty(), "and no row is reserved before it");
    vault.answer_the_ask_of(held);
    vault.ticks(8);
    let mut asked_again = Vec::new();
    while let Some(ask) = vault.open_asks().first().cloned() {
        asked_again.push(ask.class.clone());
        assert_eq!(provider_count(&mut vault, "provisions"), 0, "no make before the last yes");
        vault.confirm_every_open_ask();
        assert!(asked_again.len() < 6, "{asked_again:?}");
    }
    assert_eq!(asked_again, Vec::<Name>::new(), "one yes: no second ask for the reservation, the opening or the make");
    assert_eq!(provider_count(&mut vault, "provisions"), 1);
    let seen = addresses(&mut vault, None);
    assert!(matches!(seen.as_slice(), [seen] if (seen.state, seen.speaks_for, seen.address.as_str()) == (StateSeen::Bound, id_of(&scout), "scout@example.net")), "the agent's address: {seen:?}");
    assert_eq!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).len(), 1, "one row was reserved, before the one make");
}

/// The telling of a make is heard only from the pack that provides the address: another pack's own act that tells
/// "nothing was made" under the right key is refused, the requested address stands, and the look-up settles it.
#[test]
fn a_make_told_by_a_pack_that_does_not_provide_the_address_is_refused_and_the_requested_address_stands() {
    let mut vault = open_beside_a_meddler(Provides::WithNoAnswer);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    let key = rows.first().and_then(|row| row.asked_under).expect("the row says under which key the make was journalled");
    // The Owner hands the other pack the key; its own job then tells, as a provider's would.
    done(vault.owner_answer(MEDDLER_NOTE, &AddressRef { identity: key }, home()), &MEDDLER_NOTE);
    let (_, refused) = vault.ticks_and_refusals(3);
    assert!(refused.iter().any(|refusal| refusal.word == words::NO_SUCH_ADDRESS), "the other pack's telling is refused: {refused:?}");
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| seen.state), Some(StateSeen::Requested), "the requested address stands");
    vault.tick_after(60_000);
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| seen.state), Some(StateSeen::Provisioned), "and the provider's `prove` settles it");
}

/// An address whose row stands at another place is asked for there: a request from elsewhere is refused before
/// anything is asked of a provider (that act could not write the row, and a make would have left for nothing).
/// At the row's own place its last holder is given it again inside the hold: the way back of a release.
#[test]
fn a_request_for_an_address_whose_row_stands_at_another_place_live_or_held_back_is_refused_with_one_word_before_a_make_is_asked_and_at_its_own_place_the_last_holder_is_given_it_again() {
    let mut vault = open(Provides::AtOnce);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    vault.ticks(3);
    // While the row is LIVE at home, a request from elsewhere that names the same holder is told nothing of it:
    // one word, the same as for anyone's address there, before the fast path of an existing row.
    let live_from_elsewhere = refused(vault.owner_answer(verbs::REQUEST, &request_for(scout, "scout@example.net"), elsewhere()));
    assert_eq!(live_from_elsewhere.word, words::ADDRESS_TAKEN, "{live_from_elsewhere:?}");
    let released: Changed = call(&mut vault, None, verbs::RELEASE, &AddressRef { identity: asked.identity });
    assert_eq!(released.state, StateSeen::HeldBack);
    let from_elsewhere = refused(vault.owner_answer(verbs::REQUEST, &request_for(scout, "scout@example.net"), elsewhere()));
    assert_eq!(from_elsewhere.word, words::ADDRESS_TAKEN, "{from_elsewhere:?}");
    assert_eq!(provider_count(&mut vault, "provisions"), 1, "no make left for a row that act could not write");
    let again: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!((again.identity, again.state, provider_count(&mut vault, "provisions")), (asked.identity, StateSeen::Provisioned, 2), "inside the hold the last holder asks for the address again");
    vault.ticks(3);
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| (seen.state, seen.speaks_for)), Some((StateSeen::Bound, scout)));
}

/// A provider whose `describe` names a price is asked to make nothing: no hold of the payer's can be bound to a
/// provider's quote yet (need G73), and the refusal says so. No row is reserved.
#[test]
fn a_provider_that_names_a_price_before_or_after_the_reservation_is_asked_to_make_nothing_and_the_refusal_names_the_need() {
    let mut vault = open(Provides::Priced);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let priced = refusal(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!(priced.word, words::PRICED_MAKE, "{priced:?}");
    assert!(priced.why.contains("G73"), "{}", priced.why);
    assert_eq!(provider_count(&mut vault, "provisions"), 0);
    assert!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).is_empty(), "no row was reserved");
    // A provider that names a price only AFTER the row was reserved: the check stands before `provision` itself.
    let mut vault = open(Provides::PricedLater);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let reserved: Changed = call(&mut vault, None, verbs::RESERVE, &ReserveArgs { request: request_for(scout, "scout@example.net"), key: login_handle("a key") });
    assert_eq!(reserved.state, StateSeen::Requested, "reserved while the provider named no price");
    // A make that was never opened asks no provider: the opening is committed first.
    let unopened = refusal(&mut vault, None, verbs::MAKE, &AddressRef { identity: reserved.identity });
    assert_eq!(unopened.word, words::NO_SUCH_STEP, "{unopened:?}");
    let _: Changed = call(&mut vault, None, verbs::OPEN_MAKE, &AddressRef { identity: reserved.identity });
    vault.tick_after(PRICED_FROM_MS);
    let priced = refusal(&mut vault, None, verbs::MAKE, &AddressRef { identity: reserved.identity });
    assert_eq!(priced.word, words::PRICED_MAKE, "{priced:?}");
    assert_eq!((provider_count(&mut vault, "provisions"), provider_count(&mut vault, "attempts")), (0, 0), "its make was not called");
}

/// Need CHID-N3, mended in the core (turned round): an armed job whose firing arms it again for the very moment it
/// was due at fires once more, as the same arming does when the firing came late. (`identity.settle` still arms
/// itself one millisecond after its firing's own moment; it no longer needs to.)
#[test]
fn an_armed_job_that_arms_itself_again_for_the_very_moment_it_was_due_at_fires_once_more() {
    for (late_by_ms, fired) in [(0, 2), (500, 2)] {
        let mut vault = open_beside_rearm();
        done(vault.owner_answer(REARM_START, &(), home()), &REARM_START);
        vault.tick_after(REARM_DUE_AFTER_MS + late_by_ms);
        vault.ticks(3);
        vault.tick_after(5_000);
        assert_eq!(rearm_fired(&mut vault), fired, "a firing late by {late_by_ms} ms that arms the job again for its own moment");
    }
}

// Loss: a vault-owned address is reserved and made for a human, speaking for them, instead of refused before anything is asked.
#[test]
fn an_address_of_the_vaults_own_for_a_human_is_refused_before_a_row_is_reserved_or_a_make_asked() {
    let mut vault = open(Provides::AtOnce);
    let human = vault.let_in("Bea", Some(home()));
    let refused = refusal(&mut vault, None, verbs::REQUEST, &request_for(id_of(&human), "bea@example.net"));
    assert_eq!(refused.word, words::NOT_AN_AGENTS, "{refused:?}");
    assert_eq!(provider_count(&mut vault, "provisions"), 0, "no make was asked of the provider");
    assert!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).is_empty(), "and no row was written");
}
