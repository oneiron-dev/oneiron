use crate::{garden, id, log_place, no_stored_rows};
use core_checkin::{Mode, Whom};
use core_gate::CallAnswer;
use core_pack_api::decls::checkin::classes;
use pack_vault_federation::forms::{OfferArgs, RedeemArgs};
use pack_vault_federation::verbs::{INVITE_REDEEM, OFFER_MAKE};
use proofs_host::refused;

#[test]
fn terms_that_carry_a_key_record_are_refused_and_no_stored_row_and_no_held_call_keeps_its_bytes() {
    let (mut v, terms) = garden();
    let marker = b"marker-bytes-a-caller-put-in-a-key-record-0001";
    let mut keyed = terms("opening-with-a-key-record");
    keyed.parties[1].key = marker.to_vec();
    let make = OfferArgs {
        terms: keyed.clone(),
    };
    let redeem = RedeemArgs {
        link: id("link"),
        terms: keyed,
    };
    for (hold, word) in [
        (false, "fed.key_record_not_kept"),
        (true, "gate.input_unreadable"),
    ] {
        if hold {
            v.class_row(classes::REVERSIBLE_WORK, Whom::Everyone, Mode::AlwaysAsk);
        }
        for call in [
            v.owner_answer(OFFER_MAKE, &make, log_place()),
            v.owner_answer(INVITE_REDEEM, &redeem, log_place()),
        ] {
            assert_eq!(refused(call).word.as_str(), word);
        }
        assert!(v.tables_holding(marker).is_empty());
        v.reopen();
    }
    let plain = OfferArgs {
        terms: terms("no-key-record"),
    };
    assert!(matches!(
        v.owner_answer(OFFER_MAKE, &plain, log_place()),
        CallAnswer::Held { .. }
    ));
    no_stored_rows(&mut v);
}
