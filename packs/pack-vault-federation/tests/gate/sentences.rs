//! The doors of the gate's sentences, each named for the part of its sentence that it proves, and the four tests
//! every pack owes on the pack's own rows.

use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{GuestPower, Holder, PactParty, PactShare, PactTerms, Reach};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_vault_federation::forms::{InviteAnswer, InviteRef, LinkAnswer, LinkArgs, OfferAnswer, OfferArgs, OfferOrigin, OfferRef, OfferState, ReadAnswer};
use pack_vault_federation::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault, refused};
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

/// The stored rows of the pack's own kinds that still hold a body, as "table (kind)".
pub(crate) fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(_, row)| row.kind.as_str().starts_with("fed.") && !row.body.is_empty());
    let named = rows.map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    vault.reopen();
    named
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
