//! A call that names a voice with no provider: it is a voice of the provider of the role's FIRST bound offer, able
//! or passed over for whatever this machine says of it, and of no other provider. (The doors of a voice written
//! `<provider>/<voice>` are in `gate`.)

use super::fillers::*;
use super::gate::serve_also;
use pack_model_routing::forms::{AttemptAsked, CallAnswered, CallAsked, CallKind, OffersAsked, OffersShown, PaidBy};
use pack_model_routing::{verbs, words};
use proofs_host::refused;

fn speak(voice: &str) -> CallAsked {
    CallAsked { voice: Some(voice.to_string()), ..chat() }
}

// The role's first bound offer is PAID BY USE, which no call is handed today, and the next offer is another
// provider's and can speak. The voice names no provider, so it is the first offer's provider's: the call ends with
// the word of the voice, and the other provider is handed neither the voice nor the words to speak.
#[test]
fn a_voice_that_names_no_provider_is_not_sent_to_the_next_provider_when_the_roles_first_bound_offer_is_passed_over_as_paid_by_use() {
    let mut vault = vault_with(&[Offered { paid: PaidBy::Use, ..offered("filler-a", serves) }, offered("filler-b", serves)]);
    serve_also(&mut vault, CallKind::Speak);
    let refusal = refused(vault.owner_answer(verbs::SPEAK, &speak("voice-one"), home()));
    assert_eq!(refusal.word, words::VOICE_NOT_SERVED, "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 0), "NO request at the other provider's offer: {refusal}");
}

// TWO OFFERS OF ONE PROVIDER around another provider's: the role is [A1 paid by use, B1, A2]. A caller that reads
// `model.offers` sees B's offer as the first that can be asked and sends B's voice with no provider; the role's
// first bound offer is A's. The two do not agree on whose voice it is, so nothing is sent: B's voice id and the
// words to speak never reach A's second offer, and B's own offer is not handed a voice the binding calls A's.
#[test]
fn a_voice_that_names_no_provider_never_reaches_a_second_offer_of_the_first_bound_offers_provider_when_the_first_offer_that_can_be_asked_is_another_providers() {
    let mut vault = vault_with(&[Offered { paid: PaidBy::Use, ..offered("filler-a", serves) }, offered("filler-b", serves)]);
    let second = second_offer_of(&mut vault, "filler-a");
    bind_the_roles_to(&mut vault, &[offer_of("filler-a"), offer_of("filler-b"), second.clone()]);
    serve_also(&mut vault, CallKind::Speak);
    let shown: OffersShown = vault.owner(verbs::OFFERS, &OffersAsked { bind: chat().bind, kind: CallKind::Speak }, home());
    assert_eq!(shown.able.iter().map(|able| (able.offer.clone(), able.provider.as_str())).collect::<Vec<_>>(), [(offer_of("filler-b"), "filler-b"), (second, "filler-a")], "what a caller reads: B's offer is the first that can be asked");
    let refusal = refused(vault.owner_answer(verbs::SPEAK, &speak("a-voice-of-b"), home()));
    assert_eq!(refusal.word, words::VOICE_NOT_SERVED, "{refusal}");
    assert_eq!((voices_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (Vec::new(), 0), "NO request at A's second offer, and none at B's: {refusal}");
}

// The same two offers of one provider, NEXT to each other: the role is [A1 paid by use, A2, B1]. The role's first
// bound offer and the first offer that can be asked are both A's, so the hub and a caller that reads `model.offers`
// agree: a paid offer that leads the role does not silence the voice. A's second offer serves it, and B's is asked
// nothing.
#[test]
fn a_voice_that_names_no_provider_is_served_by_the_next_offer_of_the_same_provider_when_the_roles_first_bound_offer_is_paid_by_use() {
    let mut vault = vault_with(&[Offered { paid: PaidBy::Use, ..offered("filler-a", serves) }, offered("filler-b", serves)]);
    let second = second_offer_of(&mut vault, "filler-a");
    bind_the_roles_to(&mut vault, &[offer_of("filler-a"), second.clone(), offer_of("filler-b")]);
    serve_also(&mut vault, CallKind::Speak);
    let answered: CallAnswered = vault.owner(verbs::SPEAK, &speak("voice-one"), home());
    assert_eq!(answered.served.offer, second, "the second offer of the voice's provider serves");
    assert_eq!((voices_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (vec![Some("voice-one".to_string())], 0));
}

// The role's first bound offer can speak, and the fallback after it, ANOTHER provider's, rests after a rate limit.
// The fallback's rest refuses nothing: the voice's own provider serves, with one request.
#[test]
fn a_voice_that_names_no_provider_is_served_by_the_roles_first_bound_offer_while_another_providers_fallback_rests() {
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", rate_limited)]);
    serve_also(&mut vault, CallKind::Speak);
    let _ = vault.owner_answer(verbs::ATTEMPT_FREE, &AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat(), ends_when_held: false }, home());
    assert_eq!(requests_at(&mut vault, "filler-b"), 1, "the fallback was asked once, answered rate limited and rests");
    let answered: CallAnswered = vault.owner(verbs::SPEAK, &speak("voice-one"), home());
    assert_eq!(answered.served.offer, offer_of("filler-a"), "the voice's own provider serves");
    assert_eq!((requests_at(&mut vault, "filler-a"), voices_at(&mut vault, "filler-a")), (1, vec![Some("voice-one".to_string())]));
}

// Every offer of the role is the voice's provider's, and it answers rate limited: the voice kept the call from no
// offer, so the call ends as any call whose offers all rest, with the word a caller waits a rest out by and its
// moment, at the call that met the limit and at the next one, which finds the offer resting.
#[test]
fn a_call_that_names_a_voice_ends_with_the_word_of_a_rest_when_every_offer_of_the_role_is_the_voices_providers_and_rests() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited)]);
    serve_also(&mut vault, CallKind::Speak);
    for voice in ["voice-one", "filler-a/voice-one"] {
        let refusal = refused(vault.owner_answer(verbs::SPEAK, &speak(voice), home()));
        assert_eq!(refusal.word, words::ALL_COOLING, "{voice}: {refusal}");
        assert!(refusal.why.contains("back at"), "{voice}: the word comes with the moment the offer is back: {refusal}");
    }
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "one request met the limit; the second call found the offer resting");
}
