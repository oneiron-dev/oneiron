//! The doors of the gate's sentences, each named for the part of its sentence that it proves, and the four tests
//! every pack owes on the pack's own rows.

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{GuestPower, Holder, PactEndKind, PactParty, PactShare, PactTerms, Reach};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_vault_federation::forms::{AcceptArgs, EndArgs, InviteAnswer, InviteRef, InviteState, LinkAnswer, LinkArgs, LinkSeen, LinkStateSeen, OfferAnswer, OfferArgs, OfferOrigin, OfferRef, OfferState, ReadAnswer, RedeemArgs};
use pack_vault_federation::{PACK, body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault, done, refused};
use serde::Serialize;
use std::collections::BTreeSet;

const TEST: Purpose = Purpose::new("fed.gate_test");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

/// The vault's own level, where the rows of its people sit: the Owner's offers, invites and links are made here.
fn level() -> Place {
    core_vault::log::log_place()
}

/// A rooted vault with the pack installed by the core's verb, on the shipped defaults.
fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn party(name: &str) -> PactParty {
    PactParty { vault: id(name), key: format!("stand-in-key-record-of-{name}").into_bytes() }
}

/// A named place of a vault: one project of its world, never the whole world.
fn project(world: &str, name: &str) -> Place {
    Place { project: Axis::One(id(name)), ..Place::whole_world(id(world)) }
}

/// Terms of epoch 1: this vault shows one project to read, the other vault shows nothing (one place, one way).
fn terms(opening: &str) -> PactTerms {
    let shown: BTreeSet<PactShare> = [PactShare { place: project("world-a", "garden"), powers: [GuestPower::Read].into() }].into();
    PactTerms::new(id(opening), 1, (party("vault-a"), shown), (party("vault-b"), BTreeSet::new()))
}

fn offer(vault: &mut Vault, terms: &PactTerms) -> OfferAnswer {
    vault.owner(verbs::OFFER_MAKE, &OfferArgs { terms: terms.clone() }, level())
}

fn read(vault: &mut Vault) -> ReadAnswer {
    vault.owner(verbs::READ, &(), level())
}

/// The offers a read shows, as (id, origin, state).
fn offers(vault: &mut Vault) -> Vec<(Id, OfferOrigin, OfferState)> {
    read(vault).offers.into_iter().map(|(id, offer)| (id, offer.origin, offer.state)).collect()
}

/// The word a call of `who` ends refused with: at once, or, when the Gate holds the act for its ask, after the
/// Owner's yes to that ask.
fn refusal_word<T: Serialize>(vault: &mut Vault, who: &LetIn, verb: Name, args: &T) -> String {
    match vault.call_signed(&who.key, verb.clone(), args, level()) {
        CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            let refusals = vault.ticks_and_refusals(8).1;
            refusals.last().unwrap_or_else(|| panic!("the resumed {verb} ends refused")).word.to_string()
        }
        other => refused(other).word.to_string(),
    }
}

/// The stored rows of the pack's own kinds that still hold a body, as "table (kind)".
fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(_, row)| row.kind.as_str().starts_with("fed.") && !row.body.is_empty());
    let named = rows.map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    vault.reopen();
    named
}

/// Owed 1: installed and used with no step by hand. The Owner prepares an offer; it is open, names the pact its
/// terms would make, and a read shows these terms, prepared here.
#[test]
fn installed_with_no_step_by_hand_the_owner_prepares_an_offer_and_reads_it_open() {
    let mut vault = vault();
    let terms = terms("opening-1");
    let made = offer(&mut vault, &terms);
    assert_eq!((made.pact, made.epoch, made.state), (terms.pact_id(), 1, OfferState::Open));
    let shown = read(&mut vault);
    assert_eq!(shown.offers.iter().map(|(id, offer)| (*id, offer.terms.clone(), offer.origin, offer.state)).collect::<Vec<_>>(), vec![(made.offer, terms, OfferOrigin::MadeHere, OfferState::Open)]);
    assert_eq!(rows_of_the_pack(&mut vault), vec!["fed.offer (fed.offer)".to_string()], "one row, an offer: the pack wrote no state of a pact");
}

/// The offer's life, and the undo each verb declares: withdrawn, the offer reads withdrawn; made again by the same
/// terms it is the SAME offer, open again, in one row; an id that names no offer here is refused.
#[test]
fn an_offer_withdrawn_reads_withdrawn_and_the_same_terms_made_again_open_the_same_offer() {
    let mut vault = vault();
    let terms = terms("opening-1");
    let made = offer(&mut vault, &terms);
    let withdrawn: OfferAnswer = vault.owner(verbs::OFFER_WITHDRAW, &OfferRef { offer: made.offer }, level());
    assert_eq!((withdrawn.offer, withdrawn.state), (made.offer, OfferState::Withdrawn));
    assert_eq!(offers(&mut vault), vec![(made.offer, OfferOrigin::MadeHere, OfferState::Withdrawn)]);
    let again = offer(&mut vault, &terms);
    assert_eq!((again.offer, again.state), (made.offer, OfferState::Open));
    assert_eq!(offers(&mut vault), vec![(made.offer, OfferOrigin::MadeHere, OfferState::Open)]);
    let none = refused(vault.owner_answer(verbs::OFFER_WITHDRAW, &OfferRef { offer: id("no offer") }, level()));
    assert_eq!(none.word.as_str(), "fed.no_such_offer");
}

/// Terms that do not hold on their own are refused and nothing is kept: an epoch of 0, a vault with itself, and a
/// side that shows its whole world (old FIX 3016).
#[test]
fn terms_with_no_epoch_with_one_vault_twice_or_with_a_base_place_are_refused_and_nothing_is_kept() {
    let mut vault = vault();
    let good = terms("opening-1");
    let no_epoch = PactTerms { epoch: 0, ..good.clone() };
    let alone = PactTerms { parties: [party("vault-a"), party("vault-a")], ..good.clone() };
    let mut base = good.clone();
    base.shows[0].insert(PactShare { place: Place::whole_world(id("world-a")), powers: [GuestPower::Read].into() });
    for bad in [no_epoch, alone, base] {
        let refusal = refused(vault.owner_answer(verbs::OFFER_MAKE, &OfferArgs { terms: bad }, level()));
        assert_eq!(refusal.word.as_str(), "fed.terms_malformed");
    }
    assert_eq!(offers(&mut vault), Vec::new());
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new());
}

/// An invite's life: made open, revoked, opened again by the same link; a link that names no invite here is
/// refused. Redeeming: a link this vault made itself is not redeemed here; another vault's link opens an offer
/// whose origin names that invite.
#[test]
fn an_invite_is_made_revoked_and_made_again_and_only_another_vaults_link_is_redeemed_into_an_offer() {
    let mut vault = vault();
    let ours = InviteRef { link: id("the hash of our link's token") };
    let made: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &ours, level());
    assert_eq!(made, InviteAnswer { link: ours.link, state: InviteState::Open });
    let revoked: InviteAnswer = vault.owner(verbs::INVITE_REVOKE, &ours, level());
    assert_eq!(revoked.state, InviteState::Revoked);
    assert_eq!(read(&mut vault).invites.iter().map(|invite| (invite.link, invite.state)).collect::<Vec<_>>(), vec![(ours.link, InviteState::Revoked)]);
    let unknown = refused(vault.owner_answer(verbs::INVITE_REVOKE, &InviteRef { link: id("no invite") }, level()));
    assert_eq!(unknown.word.as_str(), "fed.no_such_invite");
    let own = refused(vault.owner_answer(verbs::INVITE_REDEEM, &RedeemArgs { link: ours.link, terms: terms("opening-1") }, level()));
    assert_eq!(own.word.as_str(), "fed.invite_not_redeemable", "a revoked invite of this vault's own is not redeemed here");
    let again: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &ours, level());
    assert_eq!(again.state, InviteState::Open);
    let theirs = id("the hash of the other vault's link's token");
    let redeemed: OfferAnswer = vault.owner(verbs::INVITE_REDEEM, &RedeemArgs { link: theirs, terms: terms("opening-2") }, level());
    assert_eq!(redeemed.state, OfferState::Open);
    assert_eq!(offers(&mut vault), vec![(redeemed.offer, OfferOrigin::Invite(theirs), OfferState::Open)]);
}

/// Owed 2: close, reopen and tick with the same result once. The offer, the invite and the link read the same
/// after it, and the same offer and invite made again write no second row.
#[test]
fn closed_reopened_and_ticked_the_offer_the_invite_and_the_link_read_the_same_once() {
    let mut vault = vault();
    let person = vault.let_in("person-p", Some(level())).person.0;
    let terms = terms("opening-1");
    let made = offer(&mut vault, &terms);
    let invite = InviteRef { link: id("the hash of our link's token") };
    let _: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &invite, level());
    let link = LinkArgs { here: person, vault: id("vault-b"), there: id("that person there") };
    let linked: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    let before = read(&mut vault);
    vault.reopen();
    vault.ticks(3);
    assert_eq!(read(&mut vault), before);
    assert_eq!(offer(&mut vault, &terms).offer, made.offer);
    let _: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &invite, level());
    let again: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    assert_eq!(again, linked, "the link that stands is answered again, not stated twice");
    let after = read(&mut vault);
    assert_eq!((after.offers.len(), after.invites.len(), after.links.len()), (1, 1, 1));
    assert_eq!(after, before);
}

/// Sentence 7, the part the Gate and the body decide today (the SIGNED half waits for Grant's signed acts): a
/// member who is not an Owner can neither offer, accept nor end, and reads no offer. First the Owner can: his
/// offer stands, and his accept and end reach the body (its own word says they are closed). A member in the same
/// place holds no power of the pack's and is refused at the Grant. A member whom the Owner GAVE the four powers by
/// name, at the whole vault, is refused by the body: these are the Owner's own. After all of it the one offer
/// stands as the Owner left it.
#[test]
fn a_member_who_is_not_an_owner_can_neither_offer_accept_nor_end_and_reads_no_offer() {
    let mut vault = vault();
    let terms = terms("opening-1");
    let made = offer(&mut vault, &terms);
    let (accept, end) = (AcceptArgs { offer: made.offer }, EndArgs { pact: made.pact, kind: PactEndKind::Disconnect });
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &accept, level())).word.as_str(), "fed.pact_act_not_joined");
    assert_eq!(refused(vault.owner_answer(verbs::END, &end, level())).word.as_str(), "fed.pact_act_not_joined");

    let other_terms = OfferArgs { terms: self::terms("opening-of-a-member") };
    let member = vault.let_in("member-m", Some(level()));
    let named = vault.let_in("member-n", Some(level()));
    vault.give(Holder::person(named.person), None, &[verbs::OFFER_MAKE, verbs::ACCEPT, verbs::END, verbs::READ], Reach::Vault);
    for (who, word) in [(&member, "grant.missing_power"), (&named, "fed.owner_only")] {
        assert_eq!(refusal_word(&mut vault, who, verbs::OFFER_MAKE, &other_terms), word, "offer");
        assert_eq!(refusal_word(&mut vault, who, verbs::ACCEPT, &accept), word, "accept");
        assert_eq!(refusal_word(&mut vault, who, verbs::END, &end), word, "end");
        assert_eq!(refusal_word(&mut vault, who, verbs::READ, &()), word, "read");
    }
    assert_eq!(offers(&mut vault), vec![(made.offer, OfferOrigin::MadeHere, OfferState::Open)]);
    assert_eq!(rows_of_the_pack(&mut vault), vec!["fed.offer (fed.offer)".to_string()], "no member's call left a row");
}

/// A link's life: the Owner states it and it stands; his yes leaves it confirmed; removed, it reads removed and
/// can be removed no more; stated again it stands again. A person who is not in the vault is no person to link.
#[test]
fn a_link_stands_is_confirmed_is_removed_and_stated_again_stands_again() {
    let mut vault = vault();
    let person = vault.let_in("person-p", Some(level())).person.0;
    let link = LinkArgs { here: person, vault: id("vault-b"), there: id("that person there") };
    let put: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    assert_ne!(put.state, LinkStateSeen::Removed);
    let confirmed: LinkAnswer = vault.owner(verbs::LINK_CONFIRM, &link, level());
    assert_eq!((confirmed.link, confirmed.state), (put.link, LinkStateSeen::Confirmed));
    let removed: LinkAnswer = vault.owner(verbs::LINK_REMOVE, &link, level());
    assert_eq!((removed.link, removed.state), (put.link, LinkStateSeen::Removed));
    assert_eq!(read(&mut vault).links.iter().map(|seen| (seen.link, seen.state)).collect::<Vec<_>>(), vec![(put.link, LinkStateSeen::Removed)]);
    assert_eq!(refused(vault.owner_answer(verbs::LINK_REMOVE, &link, level())).word.as_str(), "fed.no_such_link");
    let again: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    assert_ne!(again.state, LinkStateSeen::Removed);
    let standing: Vec<Id> = read(&mut vault).links.iter().filter(|seen| seen.state != LinkStateSeen::Removed).map(|seen| seen.link).collect();
    assert_eq!(standing, vec![again.link]);
    let nobody = LinkArgs { here: id("nobody of this vault"), ..link };
    assert_eq!(refused(vault.owner_answer(verbs::LINK_PUT, &nobody, level())).word.as_str(), "fed.no_such_person");
}

/// Sentence 8, its first half, and owed 4 (an erase reaches everything, with the body switched off): an erase of a
/// person removes their `fed.person_link`. The link's distinctive bytes (the other vault's id and its id of the
/// person, as the claim's value holds them) are found in the claim's stored row first; after the erase of the
/// person's row no stored row of any table holds them, and no row of the kind stands.
#[test]
fn an_erase_of_a_person_removes_their_person_link_from_every_stored_row() {
    let mut vault = vault();
    let person = vault.let_in("person-p", Some(level())).person.0;
    let link = LinkArgs { here: person, vault: id("vault-b"), there: id("that person there") };
    let put: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    let other = format!("{}/{}", link.vault.to_hex(), link.there.to_hex());
    assert_eq!(read(&mut vault).links, vec![LinkSeen { link: put.link, here: person, other: other.clone(), state: put.state }]);
    let before = vault.tables_holding(other.as_bytes());
    assert!(before.contains(&"memory.claim (fed.person_link)".to_string()), "the link's bytes sit in its claim before the erase: {before:?}");
    assert_eq!(rows_of_the_pack(&mut vault), vec!["memory.claim (fed.person_link)".to_string()]);
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, level()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, person), level());
    assert_eq!(vault.tables_holding(other.as_bytes()), Vec::<String>::new(), "no stored row holds the link's value after the erase");
    // The claim's own id (a fingerprint of the person, the predicate and the act; no word of the link) stays in
    // two tables of the CORE's and in no other: the erase marks that keep an erased key shut, and receipt lines.
    let naming: BTreeSet<String> = vault.tables_holding(&put.link.to_stored()).into_iter().collect();
    assert_eq!(naming, ["gate.receipt_line (gate.receipt_line)".to_string(), "memory.mark (memory.erase_mark)".to_string()].into(), "only the core's erase marks and receipt lines name the erased claim");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no row of the pack's kinds stands after the erase of the person");
}
