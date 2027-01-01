use crate::{garden, log_place};
use pack_vault_federation::forms::{OfferAnswer, OfferArgs, OfferRef};
use pack_vault_federation::verbs::{OFFER_MAKE, OFFER_WITHDRAW};
use proofs_host::{Vault, refused};

#[test]
fn a_place_keeps_sixty_four_open_offers_and_the_next_is_refused_until_one_is_withdrawn() {
    let (mut v, terms) = garden();
    let args = |n| OfferArgs {
        terms: terms(&format!("opening-{n}")),
    };
    let offer = |v: &mut Vault, n| -> OfferAnswer { v.owner(OFFER_MAKE, &args(n), log_place()) };
    let first = offer(&mut v, 0);
    for n in 1..64 {
        assert!(offer(&mut v, n).changed);
    }
    let over = refused(v.owner_answer(OFFER_MAKE, &args(64), log_place()));
    assert_eq!(over.word.as_str(), "fed.too_many_open_offers");
    assert!(!offer(&mut v, 7).changed);
    let answer = v.owner_answer(
        OFFER_WITHDRAW,
        &OfferRef { offer: first.offer },
        log_place(),
    );
    v.done_or_confirmed(answer, &OFFER_WITHDRAW);
    assert!(offer(&mut v, 64).changed);
}
