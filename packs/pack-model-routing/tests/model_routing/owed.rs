//! What every pack owes: used with no step by hand; the same result once after a close, a reopen and a tick; a
//! reader who must not see does not see; and nothing of a person's left in a row of the pack's.

use super::fillers::*;
use pack_model_routing::forms::{Bind, CallAnswered, CallKind, Cooldown, Named, Offer, OffersAsked, OffersShown, RowsChanged};
use pack_model_routing::{kinds, verbs, words};
use core_gate::types::{CallAnswer, CallId};
use core_pack_api::ActInput;
use proofs_host::{decode, done, refused};

#[test]
fn installed_with_the_cores_verb_and_one_tick_the_pack_serves_a_members_call_with_no_step_by_hand() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let answered: CallAnswered = vault.done_by(Some(member.key), verbs::GENERATE, &chat(), home());
    assert_eq!((answered.served.offer, answered.served.passed_over.len()), (offer_of("filler-a"), 0));
    assert_eq!(answered.usage.map(|usage| usage.input.cache_read), Some(4), "the cached tokens are read back as a line of their own");
}

#[test]
fn a_call_repeated_with_the_same_call_id_also_after_a_close_a_reopen_and_a_tick_gives_the_same_answer_and_hands_the_filler_one_request() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let frame = ActInput { args: postcard::to_allocvec(&chat()).expect("plain data"), ..ActInput::default() }.encode();
    let call = |vault: &mut proofs_host::Vault, id: &str| -> CallAnswered {
        let answer = vault.host().call_with_this_machines_key(CallId::of(&[id.as_bytes()]), verbs::GENERATE, frame.clone(), home()).expect("this machine keeps the Owner's key");
        decode(&done(answer, &verbs::GENERATE).0)
    };
    let first = call(&mut vault, "one call");
    assert_eq!(call(&mut vault, "one call"), first);
    vault.reopen();
    assert!(vault.tick_after(100).refused.is_empty());
    assert_eq!(call(&mut vault, "one call"), first, "after a close, a reopen and a tick");
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "one call, one request at the filler");
}

#[test]
fn a_person_without_the_power_is_refused_and_a_member_in_another_place_is_shown_no_offer_of_this_place() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    // In the same place without the power: a person let in with no role there.
    let guest = vault.let_in("guest-a", None);
    let asked = OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate };
    let refusal = refused(vault.call_as(&guest.key, verbs::OFFERS, &asked, home()));
    assert!(!refusal.word.is_under(&pack_model_routing::PACK), "the Gate refused before the body ran: {refusal}");
    // In another place with the power: the catalogue of `home()` is not hers to read or to use there.
    let member = vault.let_in("member-b", Some(elsewhere()));
    // She is shown no offer of the other place: an empty answer, or the word that nothing is bound here.
    match vault.call_as(&member.key, verbs::OFFERS, &asked, elsewhere()) {
        CallAnswer::Done { output, .. } => {
            let shown: OffersShown = decode(&output);
            assert!(shown.able.is_empty() && shown.unable.is_empty(), "an offer of another place is shown: {shown:?}");
        }
        other => assert_eq!(refused(other).word, words::NO_OFFER),
    }
    let refusal = refused(vault.call_as(&member.key, verbs::GENERATE, &chat(), elsewhere()));
    assert_eq!(refusal.word, words::NO_OFFER, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 0);
}

#[test]
fn the_owner_puts_a_resting_offer_back_with_a_put_and_removes_an_offer_and_its_row_is_gone() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", serves)]);
    let _: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    let asked = OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate };
    let resting: OffersShown = vault.owner(verbs::OFFERS, &asked, home());
    assert_eq!((resting.able.len(), resting.unable.len()), (1, 1), "{resting:?}");
    let cleared: RowsChanged = vault.owner(verbs::COOLDOWN_CLEAR, &Named { name: offer_of("filler-a") }, home());
    assert_eq!(cleared, RowsChanged { put: 1, removed: 0 });
    let back: OffersShown = vault.owner(verbs::OFFERS, &asked, home());
    assert_eq!((back.able.len(), back.unable.len()), (2, 0), "the offer rests no more: {back:?}");
    assert_eq!(rows_in_form::<Cooldown>(&mut vault, &kinds::COOLDOWN).len(), 2, "the rest and the clear: nothing was deleted");
    let removed: RowsChanged = vault.owner(verbs::OFFER_REMOVE, &Named { name: offer_of("filler-a") }, home());
    assert_eq!(removed, RowsChanged { put: 0, removed: 1 });
    let left: Vec<String> = rows_in_form::<Offer>(&mut vault, &kinds::OFFER).into_iter().map(|offer| offer.name).collect();
    assert_eq!(left, vec![offer_of("filler-b")]);
    let again = refused(vault.owner_answer(verbs::OFFER_REMOVE, &Named { name: offer_of("filler-a") }, home()));
    assert_eq!(again.word, words::NO_SUCH_ROW, "{again}");
}
