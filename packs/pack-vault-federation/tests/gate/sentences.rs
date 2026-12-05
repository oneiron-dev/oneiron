//! The doors of the gate's sentences, each named for the part of its sentence that it proves, and the four tests
//! every pack owes on the pack's own rows.

use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{GuestPower, Holder, PactEndKind, PactParty, PactShare, PactTerms, Reach};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_vault_federation::forms::{AcceptArgs, EndArgs, InviteAnswer, InviteRef, InviteState, LinkAnswer, LinkArgs, LinkStateSeen, OfferAnswer, OfferArgs, OfferOrigin, OfferRef, OfferState, ReadAnswer, RedeemArgs};
use pack_vault_federation::{PACK, body, declaration, verbs};
use crate::mends::fed_rows_holding;
use proofs_host::{Build, LetIn, Vault, done, refused};
use serde::Serialize;
use std::collections::BTreeSet;

pub(crate) const TEST: Purpose = Purpose::new("fed.gate_test");

pub(crate) fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

/// The vault's own level, where the rows of its people sit: the Owner's offers, invites and links are made here.
pub(crate) fn level() -> Place {
    core_vault::log::log_place()
}

std::thread_local! {
    /// The project the vault of this test started for its offers (a test runs on its own thread).
    static GARDEN: std::cell::Cell<Option<Place>> = const { std::cell::Cell::new(None) };
}

/// A rooted vault with the pack installed by the core's verb, on the shipped defaults, and one started project of
/// its own, [`garden`]: an offer is kept only where each place it names is a project the act is shown.
pub(crate) fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    GARDEN.set(Some(vault.start_project("the shared garden", level().world)));
    vault
}

/// The place of the project the vault of this test started.
pub(crate) fn garden() -> Place {
    GARDEN.get().expect("the test opened its vault first")
}

/// The id of that project.
pub(crate) fn garden_id() -> Id {
    let Axis::One(project) = garden().project else { panic!("a started project is one project") };
    project
}

/// A party of the terms: a vault's id and NO key record (this build keeps no key bytes a caller chose).
pub(crate) fn party(name: &str) -> PactParty {
    PactParty { vault: id(name), key: Vec::new() }
}

/// A named place of a vault: one project of its world, never the whole world.
pub(crate) fn project(world: &str, name: &str) -> Place {
    Place { project: Axis::One(id(name)), ..Place::whole_world(id(world)) }
}

/// Terms of epoch 1 in which the first party shows `place` to read and the other shows nothing.
pub(crate) fn terms_showing(place: Place, opening: &str) -> PactTerms {
    let shown: BTreeSet<PactShare> = [PactShare { place, powers: [GuestPower::Read].into() }].into();
    PactTerms::new(id(opening), 1, (party("vault-a"), shown), (party("vault-b"), BTreeSet::new()))
}

/// Terms of epoch 1: this vault shows its started project to read, the other vault shows nothing.
pub(crate) fn terms(opening: &str) -> PactTerms {
    terms_showing(garden(), opening)
}

pub(crate) fn offer(vault: &mut Vault, terms: &PactTerms) -> OfferAnswer {
    vault.owner(verbs::OFFER_MAKE, &OfferArgs { terms: terms.clone() }, level())
}

pub(crate) fn read(vault: &mut Vault) -> ReadAnswer {
    vault.owner(verbs::READ, &(), level())
}

/// The offers a read shows, as (id, origin, state).
pub(crate) fn offers(vault: &mut Vault) -> Vec<(Id, OfferOrigin, OfferState)> {
    read(vault).offers.into_iter().map(|offer| (offer.offer, offer.origin, offer.state)).collect()
}

/// The word `answer` ends refused with: at once, or, when the Gate holds the act for its ask, the word of THIS
/// call's own refused receipt after the Owner's yes to that ask (found by the held call's id, not by its order).
pub(crate) fn end_word(vault: &mut Vault, answer: CallAnswer, verb: &Name) -> String {
    match answer {
        CallAnswer::Held { held, receipt } => {
            assert_eq!(&receipt.verb, verb, "the act that is held is the {verb} that was asked for");
            vault.answer_the_ask_of(held);
            let receipts = vault.ticks_and_refusals(8).0;
            let ends: Vec<_> = receipts.iter().filter(|end| end.call == receipt.call && end.end == ReceiptEnd::Refused).collect();
            assert_eq!(ends.len(), 1, "the held {verb} ends refused once: {receipts:?}");
            ends[0].word.as_ref().unwrap_or_else(|| panic!("the refused {verb} names its word")).to_string()
        }
        other => refused(other).word.to_string(),
    }
}

/// The word a call of `who` ends refused with.
pub(crate) fn refusal_word<T: Serialize>(vault: &mut Vault, who: &LetIn, verb: Name, args: &T) -> String {
    let answer = vault.call_signed(&who.key, verb.clone(), args, level());
    end_word(vault, answer, &verb)
}

/// The Owner withdraws an offer: done at once, or held for his own confirm and then confirmed.
pub(crate) fn withdraw(vault: &mut Vault, offer: Id) {
    let answer = vault.owner_answer(verbs::OFFER_WITHDRAW, &OfferRef { offer }, level());
    vault.done_or_confirmed(answer, &verbs::OFFER_WITHDRAW);
}

/// The word a call of the Owner's ends refused with: at once, or after his own confirm of the act.
fn owner_refusal<T: Serialize>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> String {
    let answer = vault.owner_answer(verb.clone(), args, place);
    end_word(vault, answer, &verb)
}

/// The stored rows of the pack's own kinds that still hold a body, as "table (kind)".
pub(crate) fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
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
    assert_eq!(shown.offers.iter().map(|offer| (offer.offer, offer.terms.clone(), offer.origin, offer.state)).collect::<Vec<_>>(), vec![(made.offer, terms, OfferOrigin::MadeHere, OfferState::Open)]);
    assert_eq!(rows_of_the_pack(&mut vault), vec!["fed.offer (fed.offer)".to_string()], "one row, an offer: the pack wrote no state of a pact");
}

/// The offer's life: withdrawn (one-way: the row forgets what it showed), the offer reads withdrawn and its stored row names
/// no place any more (the id of the shared project is found in the offer's stored row first, and in no stored row
/// of the pack after; that NO row ever holds a key record is the door of `fail_closed.rs`); made again by the same terms it is the SAME offer, open again, in one row; an id that names no offer
/// here is refused.
#[test]
fn an_offer_withdrawn_keeps_no_place_and_no_key_record_and_the_same_terms_made_again_open_it_again() {
    let mut vault = vault();
    let terms = terms("opening-1");
    let garden = garden_id().to_stored();
    let made = offer(&mut vault, &terms);
    assert_eq!(fed_rows_holding(&mut vault, &garden), vec!["fed.offer (fed.offer)".to_string()], "the shared project's id sits in the open offer");
    withdraw(&mut vault, made.offer);
    assert_eq!(offers(&mut vault), vec![(made.offer, OfferOrigin::MadeHere, OfferState::Withdrawn)]);
    assert_eq!(fed_rows_holding(&mut vault, &garden), Vec::<String>::new(), "no stored row of the pack names the project after the withdrawal");
    let again = offer(&mut vault, &terms);
    assert_eq!((again.offer, again.state), (made.offer, OfferState::Open));
    let shown = read(&mut vault).offers;
    assert_eq!(shown.iter().map(|offer| (offer.offer, offer.terms.clone(), offer.state)).collect::<Vec<_>>(), vec![(made.offer, terms, OfferState::Open)]);
    assert_eq!(owner_refusal(&mut vault, verbs::OFFER_WITHDRAW, &OfferRef { offer: id("no offer") }, level()), "fed.no_such_offer");
    let longer = owner_refusal(&mut vault, verbs::OFFER_WITHDRAW, &(OfferRef { offer: made.offer }, 7u8), level());
    assert_eq!(longer, "fed.unreadable", "a frame with a byte past the form is refused whole");
    assert_eq!(offers(&mut vault), vec![(made.offer, OfferOrigin::MadeHere, OfferState::Open)]);
}

/// An act stays where it was judged: an offer and an invite made at the vault's level are not read, withdrawn or
/// revoked by a call at a place apart from it, and they stand at the level as they were.
#[test]
fn an_offer_and_an_invite_are_not_read_withdrawn_or_revoked_from_a_place_apart() {
    let mut vault = vault();
    let made = offer(&mut vault, &terms("opening-1"));
    let invite = InviteRef { link: id("the hash of our link's token") };
    let _: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &invite, level());
    let apart = Place::whole_world(id("another world"));
    let there: ReadAnswer = vault.owner(verbs::READ, &(), apart);
    assert_eq!((there.offers.len(), there.invites.len(), there.links.len()), (0, 0, 0));
    assert_eq!(owner_refusal(&mut vault, verbs::OFFER_WITHDRAW, &OfferRef { offer: made.offer }, apart), "fed.no_such_offer");
    assert_eq!(refused(vault.owner_answer(verbs::INVITE_REVOKE, &invite, apart)).word.as_str(), "fed.no_such_invite");
    let here = read(&mut vault);
    assert_eq!(here.offers.iter().map(|offer| (offer.offer, offer.state)).collect::<Vec<_>>(), vec![(made.offer, OfferState::Open)]);
    assert_eq!(here.invites.iter().map(|invite| (invite.link, invite.state)).collect::<Vec<_>>(), vec![(invite.link, InviteState::Open)]);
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
/// refused; a revoke of a revoked invite answers that nothing changed. Redeeming is the preparation of a local
/// draft: a link this vault made itself is not redeemed here; any other link opens an offer whose origin names
/// that link as UNVERIFIED (nothing proves where it came from or that its invite lives).
#[test]
fn an_invite_is_made_revoked_and_made_again_and_a_link_that_is_no_invite_of_this_vault_is_prepared_as_an_unverified_draft() {
    let mut vault = vault();
    let ours = InviteRef { link: id("the hash of our link's token") };
    let made: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &ours, level());
    assert_eq!(made, InviteAnswer { link: ours.link, state: InviteState::Open, changed: true });
    let revoked: InviteAnswer = vault.owner(verbs::INVITE_REVOKE, &ours, level());
    assert_eq!((revoked.state, revoked.changed), (InviteState::Revoked, true));
    let revoked_again: InviteAnswer = vault.owner(verbs::INVITE_REVOKE, &ours, level());
    assert_eq!((revoked_again.state, revoked_again.changed), (InviteState::Revoked, false), "a revoke of a revoked invite says that nothing changed");
    assert_eq!(read(&mut vault).invites.iter().map(|invite| (invite.link, invite.state)).collect::<Vec<_>>(), vec![(ours.link, InviteState::Revoked)]);
    let unknown = refused(vault.owner_answer(verbs::INVITE_REVOKE, &InviteRef { link: id("no invite") }, level()));
    assert_eq!(unknown.word.as_str(), "fed.no_such_invite");
    let own = refused(vault.owner_answer(verbs::INVITE_REDEEM, &RedeemArgs { link: ours.link, terms: terms("opening-1") }, level()));
    assert_eq!(own.word.as_str(), "fed.invite_not_redeemable", "a revoked invite of this vault's own is not redeemed here");
    let again: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &ours, level());
    assert_eq!(again.state, InviteState::Open);
    let theirs = id("the hash of the other vault's link's token");
    let redeemed: OfferAnswer = vault.owner(verbs::INVITE_REDEEM, &RedeemArgs { link: theirs, terms: terms("opening-2") }, level());
    assert_eq!((redeemed.state, redeemed.origin, redeemed.changed), (OfferState::Open, OfferOrigin::UnverifiedLink(theirs), true), "the draft names its link as unverified");
    assert_eq!(offers(&mut vault), vec![(redeemed.offer, OfferOrigin::UnverifiedLink(theirs), OfferState::Open)]);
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
    let made_again = offer(&mut vault, &terms);
    assert_eq!((made.changed, made_again.offer, made_again.changed), (true, made.offer, false), "a make of an open offer says that nothing changed");
    let invited_again: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &invite, level());
    assert!(!invited_again.changed, "a make of an open invite says that nothing changed");
    let again: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    assert_eq!((linked.changed, again), (true, LinkAnswer { changed: false, ..linked }), "the link that stands is answered again, not stated twice, and the answer says that nothing changed");
    let after = read(&mut vault);
    assert_eq!((after.offers.len(), after.invites.len(), after.links.len()), (1, 1, 1));
    assert_eq!(after, before);
}

/// Sentence 7, the part the Gate and the body decide today (the SIGNED half waits for Grant's signed acts): a
/// member who is not an Owner can neither offer, accept nor end, and reads no offer. First the Owner can: his
/// offer stands, and his accept and end reach the body (its own word says they are closed). A member in the same
/// place holds no power of the pack's and is refused at the Grant. A member whom the Owner GAVE the four powers by
/// name, at the whole vault, is refused by the body: these are the Owner's own. After all of it the one offer
/// stands as the Owner left it, and no stored row of any table holds the terms a member handed in.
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
    // Nothing of the terms a member handed in is stored anywhere (a scan that sees the Owner's own opening).
    let theirs = vault.tables_holding(&id("opening-of-a-member").to_stored());
    assert!(vault.tables_holding(&id("opening-1").to_stored()).contains(&"fed.offer (fed.offer)".to_string()));
    assert_eq!(theirs, Vec::<String>::new(), "no stored row of any table holds the terms a member handed in");
    vault.reopen();
    assert_eq!(rows_of_the_pack(&mut vault), vec!["fed.offer (fed.offer)".to_string()], "no member's call left a row");
}

/// A link's life: put, it is proposed; the Owner of this vault says yes and nothing else does; put again while it stands,
/// nothing changes; removed, it reads removed and can be neither removed nor confirmed; put again it is proposed
/// again. A person who is not in the vault is no person to link.
#[test]
fn a_link_is_proposed_confirmed_by_the_owner_removed_and_proposed_again() {
    let mut vault = vault();
    let person = vault.let_in("person-p", Some(level())).person.0;
    let link = LinkArgs { here: person, vault: id("vault-b"), there: id("that person there") };
    let states = |vault: &mut Vault| read(vault).links.iter().map(|seen| (seen.persons, seen.state)).collect::<Vec<_>>();
    let put: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    assert_eq!(put.state, LinkStateSeen::Proposed);
    let confirmed: LinkAnswer = vault.owner(verbs::LINK_CONFIRM, &link, level());
    assert_eq!((confirmed.state, confirmed.changed), (LinkStateSeen::ConfirmedHere, true));
    let stands: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    assert_eq!((stands.state, stands.changed), (LinkStateSeen::ConfirmedHere, false), "a put of a link that stands leaves it as it is and says that nothing changed");
    let confirmed_again: LinkAnswer = vault.owner(verbs::LINK_CONFIRM, &link, level());
    assert_eq!((confirmed_again.state, confirmed_again.changed), (LinkStateSeen::ConfirmedHere, false));
    assert_eq!(states(&mut vault), vec![(link, LinkStateSeen::ConfirmedHere)]);
    let removed: LinkAnswer = vault.owner(verbs::LINK_REMOVE, &link, level());
    assert_eq!(removed.state, LinkStateSeen::Removed);
    assert_eq!(states(&mut vault), vec![(link, LinkStateSeen::Removed)]);
    assert_eq!(refused(vault.owner_answer(verbs::LINK_REMOVE, &link, level())).word.as_str(), "fed.no_such_link");
    assert_eq!(refused(vault.owner_answer(verbs::LINK_CONFIRM, &link, level())).word.as_str(), "fed.no_such_link");
    let again: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    assert_eq!(again.state, LinkStateSeen::Proposed);
    assert_eq!(states(&mut vault), vec![(link, LinkStateSeen::Proposed)]);
    let nobody = LinkArgs { here: id("nobody of this vault"), ..link };
    assert_eq!(refused(vault.owner_answer(verbs::LINK_PUT, &nobody, level())).word.as_str(), "fed.no_such_person");
}

/// Owed 3, for every row of the pack: a second reader who must not see does not see. The offer, the invite and the
/// link are stored (found by their kinds in the stored rows) and the Owner's `fed.read` shows all three: the positive
/// control. THE PROOF is the refusal of `fed.read`: to a member by the role alone at the Grant, to a member the
/// Owner gave `fed.read` by name by the body, and the same two words to the LINKED PERSON, of whose row the link is
/// written. The two reads of Memory's are a GUARD, not the proof: Memory's reads give no row of a pack's plain
/// table to anyone (the Owner's own two reads are asserted empty as well), so they hold only that these kinds
/// never become rows of Memory's.
#[test]
fn a_member_and_the_linked_person_read_no_offer_no_invite_and_no_link_by_the_packs_read_given_by_name() {
    use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, SeenRow};
    let mut vault = vault();
    let linked = vault.let_in("person-p", Some(level()));
    let link = LinkArgs { here: linked.person.0, vault: id("vault-b"), there: id("that person there") };
    let _: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    let _: InviteAnswer = vault.owner(verbs::INVITE_MAKE, &InviteRef { link: id("the hash of our link's token") }, level());
    offer(&mut vault, &terms("opening-1"));
    let shown = read(&mut vault);
    assert_eq!((shown.offers.len(), shown.invites.len(), shown.links.len()), (1, 1, 1), "the Owner reads all three");
    let stored: Vec<(RowKey, Name)> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind.as_str().starts_with("fed.")).map(|(key, row)| (key, row.kind)).collect();
    vault.reopen();
    assert_eq!(stored.iter().map(|(_, kind)| kind.as_str()).collect::<BTreeSet<_>>(), ["fed.invite", "fed.offer", "fed.person_link"].into(), "the three rows are stored");
    let plain = vault.let_in("member-m", Some(level()));
    let given = vault.let_in("member-n", Some(level()));
    vault.give(Holder::person(given.person), None, &[memory_verbs::READ_BY_KIND, memory_verbs::READ_ROW, verbs::READ], Reach::Vault);
    for (who, word) in [(&plain, "grant.missing_power"), (&linked, "grant.missing_power"), (&given, "fed.owner_only")] {
        assert_eq!(refusal_word(&mut vault, who, verbs::READ, &()), word);
    }
    vault.give(Holder::person(linked.person), None, &[verbs::READ], Reach::Vault);
    assert_eq!(refusal_word(&mut vault, &linked, verbs::READ, &()), "fed.owner_only", "the linked person, given the read by name, is handed nothing");
    // The guard: no read of Memory's gives a row of these tables, to the Owner (None) or to a member.
    for who in [None, Some(plain.key), Some(given.key)] {
        for (key, kind) in &stored {
            let by_kind = KindSelection { kind: kind.clone(), limit: 0 };
            assert!(vault.done_by::<_, Vec<SeenRow>>(who, memory_verbs::READ_BY_KIND, &by_kind, level()).is_empty(), "no {kind} by its kind");
            assert!(vault.done_by::<_, Option<SeenRow>>(who, memory_verbs::READ_ROW, key, level()).is_none(), "no {kind} by its key");
        }
    }
}

/// Sentence 8, its first half, and owed 4 (an erase reaches everything, with the body switched off): an erase of a
/// person removes their `fed.person_link`. The link's distinctive bytes (the other vault's id of the person, as the
/// row stores it) are found in the link's stored row first; after the erase of the person's row no stored row of
/// any table holds them, and no row of the pack's kinds stands.
#[test]
fn an_erase_of_a_person_removes_their_person_link_from_every_stored_row() {
    let mut vault = vault();
    let person = vault.let_in("person-p", Some(level())).person.0;
    let link = LinkArgs { here: person, vault: id("vault-b"), there: id("that person there") };
    let _: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    let _: LinkAnswer = vault.owner(verbs::LINK_CONFIRM, &link, level());
    let there = link.there.to_stored();
    let before = vault.tables_holding(&there);
    assert!(before.contains(&"fed.person_link (fed.person_link)".to_string()), "the link's bytes sit in its row before the erase: {before:?}");
    assert_eq!(rows_of_the_pack(&mut vault), vec!["fed.person_link (fed.person_link)".to_string()]);
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, level()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, person), level());
    assert_eq!(vault.tables_holding(&there), Vec::<String>::new(), "no stored row holds the other vault's person after the erase");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no row of the pack's kinds stands after the erase of the person");
}
