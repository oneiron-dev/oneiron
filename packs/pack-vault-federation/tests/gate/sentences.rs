use crate::{garden, id, log_place, no_stored_rows};
use core_gate::core_body::part_a::memory::{KindSelection, READ_BY_KIND, READ_ROW, SeenRow};
use core_pack_api::decls::grant::{GuestPower, Holder, PactShare, PactTerms, Reach};
use core_pack_api::rows::scope::Place;
use pack_vault_federation::forms::{
    InviteAnswer, InviteRef, LinkAnswer, LinkArgs, OfferAnswer, OfferArgs, ReadAnswer,
};
use pack_vault_federation::verbs::{INVITE_MAKE, LINK_PUT, OFFER_MAKE, READ};
use proofs_host::{Vault, refused};
use std::collections::BTreeSet;

fn read(v: &mut Vault) -> ReadAnswer {
    v.owner(READ, &(), log_place())
}

#[test]
fn terms_with_no_epoch_with_one_vault_twice_or_with_a_base_place_are_refused_and_nothing_is_kept() {
    let (mut v, terms) = garden();
    let good = terms("opening");
    let mut alone = good.clone();
    alone.parties[1] = alone.parties[0].clone();
    let mut base = good.clone();
    base.shows[0].insert(PactShare {
        place: Place::whole_world(id("world-a")),
        powers: [GuestPower::Read].into(),
    });
    for terms in [PactTerms { epoch: 0, ..good }, alone, base] {
        let error = refused(v.owner_answer(OFFER_MAKE, &OfferArgs { terms }, log_place()));
        assert_eq!(error.word.as_str(), "fed.terms_malformed");
        assert!(read(&mut v).offers.is_empty());
    }
    no_stored_rows(&mut v);
}

type Changes = (OfferAnswer, InviteAnswer, LinkAnswer);

fn write(v: &mut Vault, terms: PactTerms, link: &LinkArgs) -> Changes {
    let invite = InviteRef { link: id("invite") };
    (
        v.owner(OFFER_MAKE, &OfferArgs { terms }, log_place()),
        v.owner(INVITE_MAKE, &invite, log_place()),
        v.owner(LINK_PUT, link, log_place()),
    )
}

fn link(here: core_pack_api::base::fingerprint::Id) -> LinkArgs {
    LinkArgs {
        here,
        vault: id("vault-b"),
        there: id("there"),
    }
}

#[test]
fn closed_reopened_and_ticked_the_offer_the_invite_and_the_link_read_the_same_once() {
    let (mut v, terms) = garden();
    let link = link(v.let_in("Sam", Some(log_place())).person.0);
    let add = |v: &mut Vault| write(v, terms("opening"), &link);
    let (offer, invite, linked) = add(&mut v);
    assert!(offer.changed && invite.changed && linked.changed);
    let before = read(&mut v);
    assert_eq!(before.offers[0].offer, offer.offer);
    assert_eq!(before.invites[0].link, invite.link);
    assert_eq!(before.links[0].persons, link);
    assert_eq!(before.links[0].state, linked.state);
    assert!(before.guests.is_empty());
    v.reopen();
    v.ticks(3);
    assert_eq!(read(&mut v), before);
    let (again, invited, put) = add(&mut v);
    assert_eq!(again.offer, offer.offer);
    assert!(!again.changed && !invited.changed);
    assert_eq!(
        put,
        LinkAnswer {
            changed: false,
            ..linked
        }
    );
    let after = read(&mut v);
    assert_eq!(
        (after.offers.len(), after.invites.len(), after.links.len()),
        (1, 1, 1)
    );
    assert_eq!(after, before);
}

#[test]
fn a_member_and_the_linked_person_read_no_offer_no_invite_and_no_link_by_the_packs_read_given_by_name()
 {
    let (mut v, terms) = garden();
    let linked = v.let_in("person-p", Some(log_place()));
    write(&mut v, terms("opening"), &link(linked.person.0));
    let shown = read(&mut v);
    assert_eq!(
        (shown.offers.len(), shown.invites.len(), shown.links.len()),
        (1, 1, 1)
    );
    let stored: Vec<_> = v
        .rows_and_reopen()
        .into_iter()
        .filter(|(_, r)| r.kind.as_str().starts_with("fed."))
        .collect();
    let kinds: BTreeSet<_> = stored.iter().map(|(_, r)| r.kind.as_str()).collect();
    assert_eq!(kinds, ["fed.invite", "fed.offer", "fed.person_link"].into());
    let plain = v.let_in("member-m", Some(log_place()));
    let given = v.let_in("member-n", Some(log_place()));
    v.give(
        Holder::person(given.person),
        None,
        &[READ_BY_KIND, READ_ROW, READ],
        Reach::Vault,
    );
    let denied = |v: &mut Vault, key| {
        let answer = v.call_signed(key, READ, &(), log_place());
        v.deny_held_power(answer, &READ);
    };
    for who in [&plain, &linked, &given] {
        denied(&mut v, &who.key);
    }
    v.give(Holder::person(linked.person), None, &[READ], Reach::Vault);
    v.tick_after(86_400_001);
    denied(&mut v, &linked.key);

    // Memory exposes none of these rows, even to the Owner.
    for who in [None, Some(plain.key), Some(given.key)] {
        for (key, row) in &stored {
            let select = KindSelection {
                kind: row.kind.clone(),
                limit: 0,
            };
            let rows: Vec<SeenRow> = v.done_by(who, READ_BY_KIND, &select, log_place());
            let found: Option<SeenRow> = v.done_by(who, READ_ROW, key, log_place());
            assert!(rows.is_empty() && found.is_none());
        }
    }
}
