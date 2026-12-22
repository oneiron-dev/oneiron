//! The doors of the last mend run. An offer is kept only where every place it names is a project the act is shown
//! (the offer is written from that project's row); no stored row and no held call keeps bytes a caller put in a
//! party's key record; no verb declares an undo that could take the row of an earlier act; and a frame the pack
//! cannot read is refused before a hold.

use crate::mends::{mode_of_class};
use crate::sentences::{id, level, rows_of_the_pack, terms, vault};
use core_checkin::Mode;
use core_gate::types::CallAnswer;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::PactTerms;
use pack_vault_federation::forms::{OfferArgs, RedeemArgs};
use pack_vault_federation::{verbs};
use proofs_host::{Vault, refused};

/// How a make and a redeem of `terms` by the Owner end, at the vault's level.
fn make_and_redeem(vault: &mut Vault, terms: &PactTerms) -> [CallAnswer; 2] {
    let made = vault.owner_answer(verbs::OFFER_MAKE, &OfferArgs { terms: terms.clone() }, level());
    let redeemed = vault.owner_answer(verbs::INVITE_REDEEM, &RedeemArgs { link: id("the hash of a link's token"), terms: terms.clone() }, level());
    [made, redeemed]
}

/// No key bytes of a caller's choosing are kept before the core gives a checked public-key record: terms that carry
/// a party's key record are refused by the body, `fed.key_record_not_kept`, for a make and a redeem, and where the
/// Owner's policy would HOLD the write, the Gate refuses the frame before the hold (`gate.input_unreadable`: the
/// pack's own reading of its input says no). After each, no stored row of ANY table holds the marker bytes: not a
/// row of the pack, not a held call.
#[test]
fn terms_that_carry_a_key_record_are_refused_and_no_stored_row_and_no_held_call_keeps_its_bytes() {
    let mut vault = vault();
    let marker = b"marker-bytes-a-caller-put-in-a-key-record-0001";
    let mut keyed = terms("opening-with-a-key-record");
    keyed.parties[1].key = marker.to_vec();
    for answer in make_and_redeem(&mut vault, &keyed) {
        assert_eq!(refused(answer).word.as_str(), "fed.key_record_not_kept");
    }
    let kept = vault.tables_holding(marker);
    vault.reopen();
    assert_eq!(kept, Vec::<String>::new(), "no stored row holds the key record after the refusals");
    mode_of_class(&mut vault, classes::REVERSIBLE_WORK, Mode::AlwaysAsk);
    for answer in make_and_redeem(&mut vault, &keyed) {
        assert!(!matches!(answer, CallAnswer::Held { .. }), "terms with a key record are never held: {answer:?}");
        assert_eq!(refused(answer).word.as_str(), "gate.input_unreadable");
    }
    let held = vault.tables_holding(marker);
    vault.reopen();
    assert_eq!(held, Vec::<String>::new(), "no stored row, a held call's among them, holds the key record");
    let plain = vault.owner_answer(verbs::OFFER_MAKE, &OfferArgs { terms: terms("opening-with-no-key-record") }, level());
    assert!(matches!(plain, CallAnswer::Held { .. }), "the positive control: terms with no key record are held under this policy: {plain:?}");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new());
}
