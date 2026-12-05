//! The doors of the third mend run: no row of the pack is written from nothing while it holds an id of this
//! vault. Terms that show nothing are refused; an opening, a party or a link that is the id of a project or a
//! person of this vault is refused; an invite made at one project goes with that project's erase, revoked or
//! not; a link goes with the erase of either person. Each erase runs with the pack's body switched off, and every
//! table is looked at for the marker once, at the erase's own state, before the vault is reopened.

use crate::mends::fed_rows_holding;
use crate::sentences::{garden, garden_id, id, level, party, rows_of_the_pack, terms, vault};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{GuestPower, PactShare, PactTerms};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Axis;
use core_pack_api::rows::store::RowKey;
use pack_vault_federation::forms::{InviteAnswer, InviteRef, InviteState, LinkAnswer, LinkArgs, OfferAnswer, OfferArgs, RedeemArgs};
use pack_vault_federation::{PACK, verbs};
use proofs_host::{Vault, done, refused};
use std::collections::BTreeSet;

/// The tables of the whole store whose rows hold `value`, looked at once before any reopen; then the reopen.
fn anywhere(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let holding = vault.tables_holding(value);
    vault.reopen();
    holding
}

/// Terms of epoch 1 under `opening` between the vaults `a` and `b`, in which `a` shows the vault's started project.
fn terms_between(opening: Id, a: Id, b: Id) -> PactTerms {
    let shown: BTreeSet<PactShare> = [PactShare { place: garden(), powers: [GuestPower::Read].into() }].into();
    let (mut first, mut second) = (party("a"), party("b"));
    (first.vault, second.vault) = (a, b);
    PactTerms::new(opening, 1, (first, shown), (second, BTreeSet::new()))
}

fn switch_off(vault: &mut Vault) {
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, level()), &core_pack::verbs::SWITCH_OFF);
}

/// Terms that show NOTHING on either side name no place, so no erase would ever reach a row of them: a make and a
/// redeem of them are refused `fed.terms_show_nothing`, and no stored row of any table keeps their opening, a
/// party's vault id or the redeem's link.
#[test]
fn terms_that_show_nothing_on_either_side_are_refused_by_a_make_and_a_redeem_and_no_table_keeps_their_ids() {
    let mut vault = vault();
    let (opening, link) = (id("opening-that-shows-nothing"), id("the hash of a link that redeems nothing"));
    let nothing = PactTerms::new(opening, 1, (party("vault-of-nothing-a"), BTreeSet::new()), (party("vault-of-nothing-b"), BTreeSet::new()));
    let made = vault.owner_answer(verbs::OFFER_MAKE, &OfferArgs { terms: nothing.clone() }, level());
    let redeemed = vault.owner_answer(verbs::INVITE_REDEEM, &RedeemArgs { link, terms: nothing }, level());
    for answer in [made, redeemed] {
        assert_eq!(refused(answer).word.as_str(), "fed.terms_show_nothing");
    }
    for marker in [opening, id("vault-of-nothing-a"), id("vault-of-nothing-b"), link] {
        assert_eq!(anywhere(&mut vault, &marker.to_stored()), Vec::<String>::new(), "no stored row of any table holds {marker:?}");
    }
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "nothing was kept");
}

/// An opening, a party's vault or a link is an id of the pact and of vaults, never of a place or a person here: one
/// that IS the id of a project or a person of this vault the act is shown is refused `fed.id_of_this_vault` by a
/// make, a redeem and an invite, and no row of the pack is written. The same terms under ids of their own are kept.
#[test]
fn an_opening_a_party_or_a_link_that_is_a_project_or_a_person_of_this_vault_is_refused_and_nothing_is_kept() {
    let mut vault = vault();
    let person = vault.let_in("person-p", Some(level())).person.0;
    let (a, b) = (id("vault-a"), id("vault-b"));
    for (what, terms) in [
        ("an opening that is the project", terms_between(garden_id(), a, b)),
        ("an opening that is the person", terms_between(person, a, b)),
        ("a party that is the person", terms_between(id("opening-p"), person, b)),
        ("a party that is the project", terms_between(id("opening-q"), a, garden_id())),
    ] {
        let made = vault.owner_answer(verbs::OFFER_MAKE, &OfferArgs { terms }, level());
        assert_eq!(refused(made).word.as_str(), "fed.id_of_this_vault", "{what}");
    }
    for link in [person, garden_id()] {
        let redeemed = vault.owner_answer(verbs::INVITE_REDEEM, &RedeemArgs { link, terms: terms("opening-r") }, level());
        assert_eq!(refused(redeemed).word.as_str(), "fed.id_of_this_vault", "a redeem's link that is an id of this vault");
        let invited = vault.owner_answer(verbs::INVITE_MAKE, &InviteRef { link }, level());
        assert_eq!(refused(invited).word.as_str(), "fed.id_of_this_vault", "an invite's link that is an id of this vault");
    }
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "nothing was kept");
    let kept: OfferAnswer = vault.owner(verbs::OFFER_MAKE, &OfferArgs { terms: terms_between(id("opening-s"), a, b) }, level());
    assert!(kept.changed, "the same terms under ids of their own are kept");
}

/// An invite made AT ONE PROJECT is written from that project's row, and a revoke keeps that lineage: with the
/// pack's body switched off, the Owner's erase of the project takes the invite's row, open or revoked, and no
/// stored row of any table holds the invite's link.
#[test]
fn an_invite_made_at_a_project_goes_with_that_projects_erase_with_the_body_switched_off_open_or_revoked() {
    for revoked in [false, true] {
        let mut vault = vault();
        let link = id("the hash of an invite's token made at the garden");
        let made: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &InviteRef { link }, garden());
        assert!(made.changed);
        if revoked {
            let revoke: InviteAnswer = vault.owner(verbs::INVITE_REVOKE, &InviteRef { link }, garden());
            assert_eq!((revoke.state, revoke.changed), (InviteState::Revoked, true));
        }
        assert_eq!(fed_rows_holding(&mut vault, &link.to_stored()), vec!["fed.invite (fed.invite)".to_string()], "the invite's link sits in its row");
        switch_off(&mut vault);
        vault.erase(&RowKey::by_id(TABLE_ENTITY, garden_id()), garden());
        assert_eq!(anywhere(&mut vault, &link.to_stored()), Vec::<String>::new(), "revoked {revoked}: no stored row of any table holds the invite's link");
        assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "revoked {revoked}: no row of the pack stands after the project's erase");
    }
}

/// A link goes with the erase of EITHER person: a person of this vault named as `there` is a source too. Two
/// links, one with the person as `here` and one with the person as `there`; with the pack's body switched off,
/// the Owner's erase of that person takes both, and no stored row of the pack holds the person's id.
#[test]
fn a_link_that_names_a_person_of_this_vault_as_there_goes_with_that_persons_erase_with_the_body_switched_off() {
    let mut vault = vault();
    let erased = vault.let_in("person-p", Some(level())).person.0;
    let other = vault.let_in("person-q", Some(level())).person.0;
    let as_here = LinkArgs { here: erased, vault: id("vault-b"), there: id("a person of the other vault") };
    let as_there = LinkArgs { here: other, vault: id("vault-b"), there: erased };
    for link in [as_here, as_there] {
        let put: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
        assert!(put.changed);
    }
    assert_eq!(rows_of_the_pack(&mut vault).len(), 2, "both links stand");
    switch_off(&mut vault);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, erased), level());
    assert_eq!(fed_rows_holding(&mut vault, &erased.to_stored()), Vec::<String>::new(), "no stored row of the pack names the erased person");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "both links went with the person's erase");
}

/// The twins in the person link: its other vault and its person there are ids the Owner typed of ANOTHER vault. A
/// link put whose `vault` is a project or a person of this vault, or whose `there` is a row of this vault that is
/// no person (a project), is refused `fed.id_of_this_vault`, and no row of the pack is written.
#[test]
fn a_link_whose_other_vault_is_an_id_of_this_vault_or_whose_there_is_a_project_here_is_refused() {
    let mut vault = vault();
    let person = vault.let_in("person-p", Some(level())).person.0;
    for link in [
        LinkArgs { here: person, vault: garden_id(), there: id("a person of the other vault") },
        LinkArgs { here: person, vault: id("vault-b"), there: garden_id() },
    ] {
        assert_eq!(refused(vault.owner_answer(verbs::LINK_PUT, &link, level())).word.as_str(), "fed.id_of_this_vault");
    }
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "nothing was kept");
}

/// The twin in the offer: an offer made AT one project whose terms show ANOTHER project sits at the first one's
/// place, and is written from that place's project as well: with the body switched off, the erase of the project
/// it was made at takes the offer, and no stored row of the pack names that project.
#[test]
fn an_offer_made_at_one_project_that_shows_another_goes_with_the_erase_of_the_project_it_was_made_at() {
    let mut vault = vault();
    let orchard = vault.start_project("the orchard", level().world);
    let Axis::One(made_at) = orchard.project else { panic!("a started project is one project") };
    let made: OfferAnswer = vault.owner(verbs::OFFER_MAKE, &OfferArgs { terms: terms("opening-made-in-the-orchard") }, orchard);
    assert!(made.changed);
    assert_eq!(rows_of_the_pack(&mut vault), vec!["fed.offer (fed.offer)".to_string()]);
    switch_off(&mut vault);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, made_at), orchard);
    assert_eq!(fed_rows_holding(&mut vault, &made_at.to_stored()), Vec::<String>::new(), "no stored row of the pack names the erased project");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "the erase of the project the offer was made at takes it");
}
