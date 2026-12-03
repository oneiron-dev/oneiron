//! A call that names a voice with no provider: it is a voice of the provider of the role's FIRST bound offer, able
//! or passed over for whatever this machine says of it, and of no other provider. (The doors of a voice written
//! `<provider>/<voice>` are in `gate`.)

use super::fillers::*;
use super::gate::serve_also;
use pack_model_routing::forms::{AttemptAsked, CallAnswered, CallAsked, CallKind, PaidBy};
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
