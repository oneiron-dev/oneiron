//! The doors of the last mend run. An offer is kept only where every place it names is a project the act is shown
//! (the offer is written from that project's row); no stored row and no held call keeps bytes a caller put in a
//! party's key record; no verb declares an undo that could take the row of an earlier act; and a frame the pack
//! cannot read is refused before a hold.

use crate::mends::{fed_rows_holding, mode_of_class};
use crate::sentences::{garden, id, level, offer, offers, project, rows_of_the_pack, terms, terms_showing, vault, withdraw};
use core_checkin::Mode;
use core_gate::types::CallAnswer;
use core_pack_api::{Access, Undo};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::PactTerms;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_vault_federation::forms::{InviteAnswer, InviteRef, OfferAnswer, OfferArgs, OfferOrigin, OfferRef, OfferState, RedeemArgs};
use pack_vault_federation::{declaration, verbs};
use proofs_host::{Vault, refused};

/// How a make and a redeem of `terms` by the Owner end, at the vault's level.
fn make_and_redeem(vault: &mut Vault, terms: &PactTerms) -> [CallAnswer; 2] {
    let made = vault.owner_answer(verbs::OFFER_MAKE, &OfferArgs { terms: terms.clone() }, level());
    let redeemed = vault.owner_answer(verbs::INVITE_REDEEM, &RedeemArgs { link: id("the hash of a link's token"), terms: terms.clone() }, level());
    [made, redeemed]
}

/// FAIL CLOSED: terms are kept only if every share names one project the act's view shows, and nothing finer. A
/// project that was ERASED before the draft, a project that never was, a room (the relationship axis) and a facet,
/// each also inside a project that lives: a make and a redeem of each are refused `fed.place_not_resolved`, no
/// row of the pack stands, and no stored row of the pack holds the id that was named (for the ids this test made
/// up, no stored row of ANY table; the erased project's id is looked for in the pack's rows alone).
#[test]
fn terms_that_name_an_erased_project_a_project_that_is_not_there_a_room_or_a_facet_are_refused_and_no_row_keeps_the_id() {
    let mut vault = vault();
    let orchard = vault.start_project("the orchard", level().world);
    let Axis::One(erased) = orchard.project else { panic!("a started project is one project") };
    vault.erase(&RowKey::by_id(TABLE_ENTITY, erased), orchard);
    let (room, facet, absent) = (id("a room of two people"), id("a facet of a person"), id("no such project"));
    let named = [
        ("a project erased before the draft", orchard, erased),
        ("a project that is not there", project("world-a", "no such project"), absent),
        ("a room alone", Place { relationship: Axis::One(room), ..Place::whole_world(level().world) }, room),
        ("a room inside a project that lives", Place { relationship: Axis::One(room), ..garden() }, room),
        ("a facet inside a project that lives", Place { facet: Axis::One(facet), ..garden() }, facet),
    ];
    for (n, (what, place, kept)) in named.into_iter().enumerate() {
        for answer in make_and_redeem(&mut vault, &terms_showing(place, &format!("opening-{n}"))) {
            assert_eq!(refused(answer).word.as_str(), "fed.place_not_resolved", "{what}");
        }
        assert_eq!(fed_rows_holding(&mut vault, &kept.to_stored()), Vec::<String>::new(), "{what}: no stored row of the pack holds its id");
        if kept != erased {
            // An id made up for this test stands in no row of the core's either: a refused call's input is kept nowhere.
            let anywhere = vault.tables_holding(&kept.to_stored());
            vault.reopen();
            assert_eq!(anywhere, Vec::<String>::new(), "{what}: no stored row of any table holds its id");
        }
    }
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "nothing was kept");
    assert!(offer(&mut vault, &terms("opening-of-the-garden")).changed, "terms that name a project the act is shown are kept");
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

/// A call that found its row standing wrote nothing, and NO verb of the pack declares an undo that would take the
/// row an EARLIER act wrote. Act 1 makes an offer; act 2 makes the same terms and is answered `changed: false`.
/// Whatever undo the declaration names for act 2's verb is called as declared: act 1's offer stands open after it.
/// Every write but the withdrawal (one-way) declares `Undo::Unstated`; the Owner takes an offer back by hand.
#[test]
fn the_declared_undo_of_a_make_that_changed_nothing_does_not_take_the_offer_an_earlier_act_made() {
    let mut vault = vault();
    let first = offer(&mut vault, &terms("opening-1"));
    let second = offer(&mut vault, &terms("opening-1"));
    assert!(first.changed && !second.changed, "the second act wrote nothing");
    let declared = declaration();
    let undo_of = |verb: &core_pack_api::base::register::Name| match &declared.verbs.iter().find(|decl| &decl.name == verb).expect("a verb of the pack").access {
        Access::Write { undo, .. } => undo.clone(),
        Access::Read => panic!("{verb} is a write"),
    };
    if let Undo::ByVerb { verb } = undo_of(&verbs::OFFER_MAKE) {
        let undone = vault.owner_answer(verb.clone(), &OfferRef { offer: second.offer }, level());
        vault.done_or_confirmed(undone, &verb);
    }
    assert_eq!(offers(&mut vault), vec![(first.offer, OfferOrigin::MadeHere, OfferState::Open)], "the offer of the first act stands");
    for verb in [verbs::OFFER_MAKE, verbs::INVITE_MAKE, verbs::INVITE_REVOKE, verbs::INVITE_REDEEM, verbs::LINK_PUT, verbs::LINK_CONFIRM, verbs::LINK_REMOVE] {
        assert_eq!(undo_of(&verb), Undo::Unstated, "{verb} names no undo");
    }
    assert_eq!(undo_of(&verbs::OFFER_WITHDRAW), Undo::OneWay);
    withdraw(&mut vault, first.offer);
    assert_eq!(offers(&mut vault), vec![(first.offer, OfferOrigin::MadeHere, OfferState::Withdrawn)], "taken back by hand: the Owner's withdrawal");
}

/// One decoder reads a verb's arguments for the Gate's question before a hold and for the body: a write whose
/// arguments carry a byte past the form is refused `gate.input_unreadable` where the policy would hold it, and
/// nothing of it is held; the same write in its form is held (the positive control).
#[test]
fn a_write_whose_arguments_do_not_read_as_the_verbs_form_is_refused_before_a_hold() {
    let mut vault = vault();
    mode_of_class(&mut vault, classes::REVERSIBLE_WORK, Mode::AlwaysAsk);
    let invite = InviteRef { link: id("the hash of our link's token") };
    let longer = vault.owner_answer(verbs::INVITE_MAKE, &(invite.clone(), 7u8), level());
    assert_eq!(refused(longer).word.as_str(), "gate.input_unreadable");
    let whole = vault.owner_answer(verbs::INVITE_MAKE, &invite, level());
    assert!(matches!(whole, CallAnswer::Held { .. }), "the same write in its form is held: {whole:?}");
}

/// A link THIS vault made is not redeemed here, at whatever place its invite stands: an invite made inside the
/// started project is found by a redeem at the vault's level, and one made at the level by a redeem inside the
/// project; each is refused `fed.invite_not_redeemable` and no draft is opened.
#[test]
fn a_link_this_vault_made_at_another_place_than_the_redeems_is_refused_as_the_vaults_own() {
    let mut vault = vault();
    let (inside, above) = (InviteRef { link: id("the hash of a link made inside the project") }, InviteRef { link: id("the hash of a link made at the level") });
    let _: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &inside, garden());
    let _: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &above, level());
    for (link, place) in [(inside.link, level()), (above.link, garden())] {
        let answer = vault.owner_answer(verbs::INVITE_REDEEM, &RedeemArgs { link, terms: terms("opening-1") }, place);
        assert_eq!(refused(answer).word.as_str(), "fed.invite_not_redeemable");
    }
    assert_eq!(offers(&mut vault), Vec::new(), "no draft was opened");
}

/// The bound of 64 open offers is per PLACE, counted among the rows at the place the make writes to: 64 open
/// offers at the vault's level refuse the next one there, and leave a make inside the started project free.
#[test]
fn the_bound_on_open_offers_counts_the_rows_at_the_place_of_the_make_alone() {
    let mut vault = vault();
    for n in 0..64 {
        offer(&mut vault, &terms(&format!("opening-{n}")));
    }
    let over = refused(vault.owner_answer(verbs::OFFER_MAKE, &OfferArgs { terms: terms("opening-64") }, level()));
    assert_eq!(over.word.as_str(), "fed.too_many_open_offers");
    let inside: OfferAnswer = vault.owner(verbs::OFFER_MAKE, &OfferArgs { terms: terms("opening-64") }, garden());
    assert!(inside.changed, "the same terms are kept at the project's own place, whose count is its own");
}
