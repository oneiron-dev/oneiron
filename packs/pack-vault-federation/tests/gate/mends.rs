//! The doors of the mend run: who is handed a link, what an erase of a shared place takes, which class governs a
//! withdrawal, what a redeem leaves alone, the bound on open offers, and that a link stays provisional.

use crate::sentences::{end_word, id, level, offer, offers, party, read, refusal_word, rows_of_the_pack, terms, vault, withdraw};
use core_checkin::{Author, Mode, ModeRow, Subject, Whom, mode_row_id};
use core_gate::core_body::part_b::checkin::{self, ModeChange};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{GuestPower, Holder, PactShare, PactTerms, Reach};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, read_entity};
use core_pack_api::rows::scope::Axis;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, VerbDecl, Version, read_input};
use pack_vault_federation::forms::{LinkAnswer, LinkArgs, LinkStateSeen, OfferAnswer, OfferArgs, OfferOrigin, OfferRef, OfferState, RedeemArgs};
use pack_vault_federation::{PACK, body, declaration, kinds, verbs};
use proofs_host::{Build, Vault, done, refused};
use std::collections::BTreeSet;

/// A second pack, `ear`, that HEARS `fed.person_link` and asks for the power `fed.read` in its own Grant. Its
/// read `ear.count` counts the links its view gives and says whether its view gives the person's row; its read
/// `ear.ask` calls `fed.read` from its own body and answers how that inner call ended.
const EAR: Name = Name::new("ear");
const EAR_COUNT: Name = Name::new("ear.count");
const EAR_ASK: Name = Name::new("ear.ask");
const EAR_FORM: Name = Name::new("ear.form.count");

fn ear_declaration() -> Declaration {
    let mut d = Declaration::new(EAR, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.hears = vec![kinds::PERSON_LINK];
    d.verbs = vec![VerbDecl::read(EAR_COUNT, EAR_FORM, EAR_FORM), VerbDecl::read(EAR_ASK, EAR_FORM, EAR_FORM)];
    d.grant_asked = GrantAsked { powers: [verbs::READ].into_iter().collect() };
    d
}

struct Ear(Declaration);

impl CompiledBody for Ear {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).expect("a verb of the ear");
        let person: Id = postcard::from_bytes(&read_input(verb, &cx.place, input)?.args).expect("the test hands a person's id");
        if name == &EAR_ASK {
            // `fed.read` acts at the call's place: its frame names none.
            let inner = ActInput { args: postcard::to_allocvec(&()).expect("plain data"), ..ActInput::default() }.encode();
            let end = match core.call_verb(&verbs::READ, &inner) {
                InnerCall::Refused(refusal) => format!("refused {}", refusal.word),
                other => format!("not refused: {other:?}"),
            };
            return Ok(Answer { output: postcard::to_allocvec(&end).expect("plain data"), ..Answer::default() });
        }
        let links = view.scan(&kinds::PERSON_LINK, &[]).len();
        let person_shown = read_entity(view, &EntityId(person)).is_some();
        Ok(Answer { output: postcard::to_allocvec(&(links, person_shown)).expect("plain data"), ..Answer::default() })
    }
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A link is read by `fed`'s own verbs alone: a SECOND pack that hears `fed.person_link`, called by the Owner, whose
/// act is shown the person's own row (the positive control: its view gives that row), is handed NO link. The link
/// stands meanwhile: the Owner's `fed.read` shows it.
#[test]
fn a_second_pack_that_hears_the_person_link_and_whose_reader_reads_the_person_is_handed_no_link() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(ear_declaration(), Ear(ear_declaration())));
    vault.install(&declaration());
    vault.install(&ear_declaration());
    let person = vault.let_in("person-p", Some(level())).person.0;
    let link = LinkArgs { here: person, vault: id("vault-b"), there: id("that person there") };
    let _: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    let _: LinkAnswer = vault.owner(verbs::LINK_CONFIRM, &link, level());
    assert_eq!(read(&mut vault).links.len(), 1, "the link stands and the Owner reads it");
    let (links, person_shown): (usize, bool) = vault.owner(EAR_COUNT, &person, level());
    assert!(person_shown, "the hearing pack's reader may read the person");
    assert_eq!(links, 0, "and is handed no link of that person");
}

/// `fed.read` is the Owner's OWN call: called from another pack's body, inside an act of the Owner's and with the
/// power `fed.read` in that pack's own Grant, it is refused by the body, `fed.owner_only`. No link, offer or
/// invite reaches a pack by a nested call either.
#[test]
fn another_packs_body_that_calls_the_packs_read_inside_an_owners_act_is_refused_as_not_the_owners_own_call() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(ear_declaration(), Ear(ear_declaration())));
    vault.install(&declaration());
    vault.install(&ear_declaration());
    let person = vault.let_in("person-p", Some(level())).person.0;
    let link = LinkArgs { here: person, vault: id("vault-b"), there: id("that person there") };
    let _: LinkAnswer = vault.owner(verbs::LINK_PUT, &link, level());
    assert_eq!(read(&mut vault).links.len(), 1, "the Owner's own read shows the link");
    let end: String = vault.owner(EAR_ASK, &person, level());
    assert_eq!(end, "refused fed.owner_only", "the inner call reaches the body of `fed`, which refuses a call another body made");
}

/// Terms in which this vault shows one of its own projects.
fn terms_showing(place: core_pack_api::rows::scope::Place, opening: &str) -> PactTerms {
    let shown: BTreeSet<PactShare> = [PactShare { place, powers: [GuestPower::Read].into() }].into();
    PactTerms::new(id(opening), 1, (party("vault-a"), shown), (party("vault-b"), BTreeSet::new()))
}

/// The stored rows of the pack's tables or kinds that hold `value`, as "table (kind)".
fn fed_rows_holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let holding = vault.tables_holding(value).into_iter().filter(|row| row.contains("fed.")).collect();
    vault.reopen();
    holding
}

/// An open offer goes with the local places its shares name: with the pack's body SWITCHED OFF, the Owner's erase
/// of a project the offer shows takes the offer's row. Before the erase the project's id, the opening and a
/// party's key record sit in the offer's stored row; after it no stored row of the pack holds the project's id,
/// no stored row of ANY table holds the offer's opening or its key record, and no row of the pack stands.
#[test]
fn an_erase_of_a_project_an_open_offer_shows_takes_the_offer_with_the_packs_body_switched_off() {
    let mut vault = vault();
    let garden = vault.start_project("the garden", level().world);
    let Axis::One(project) = garden.project else { panic!("a started project is one project") };
    let made = offer(&mut vault, &terms_showing(garden, "opening-of-the-garden"));
    assert_eq!((made.state, made.changed), (OfferState::Open, true));
    let (place_id, opening, key_record) = (project.to_stored(), id("opening-of-the-garden").to_stored(), b"stand-in-key-record-of-vault-b");
    assert_eq!(fed_rows_holding(&mut vault, &place_id), vec!["fed.offer (fed.offer)".to_string()], "the project's id sits in the open offer");
    assert!(!fed_rows_holding(&mut vault, &opening).is_empty() && !fed_rows_holding(&mut vault, key_record).is_empty());
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, level()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, project), garden);
    assert_eq!(fed_rows_holding(&mut vault, &place_id), Vec::<String>::new(), "no stored row of the pack names the erased project");
    for (what, bytes) in [("opening", &opening[..]), ("key record", &key_record[..])] {
        let left = vault.tables_holding(bytes);
        vault.reopen();
        assert_eq!(left, Vec::<String>::new(), "no stored row of any table holds the offer's {what} after the erase");
    }
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no row of the pack stands after the erase of the project");
}

/// The same for an offer the Owner made AT the shown project's own place, not at the vault's level: the act judged
/// there is shown the project's row, the offer is written from it, and the erase of the project takes the offer.
#[test]
fn an_offer_made_at_the_shown_projects_own_place_goes_with_that_projects_erase_too() {
    let mut vault = vault();
    let garden = vault.start_project("the garden", level().world);
    let Axis::One(project) = garden.project else { panic!("a started project is one project") };
    let made: OfferAnswer = vault.owner(verbs::OFFER_MAKE, &OfferArgs { terms: terms_showing(garden, "opening-made-inside-the-garden") }, garden);
    assert!(made.changed);
    assert_eq!(fed_rows_holding(&mut vault, &project.to_stored()), vec!["fed.offer (fed.offer)".to_string()], "the offer made inside the project names it");
    vault.erase(&RowKey::by_id(TABLE_ENTITY, project), garden);
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "the erase of the project takes the offer made at its own place");
}

/// A withdrawn offer names the project it showed in its own row no more, and STILL goes with that project: the
/// withdrawn row is written from the same local places, so the Owner's erase of the project takes it as well.
#[test]
fn a_withdrawn_offer_names_its_project_in_its_own_row_no_more_and_still_goes_with_the_projects_erase() {
    let mut vault = vault();
    let garden = vault.start_project("the garden", level().world);
    let Axis::One(project) = garden.project else { panic!("a started project is one project") };
    let made = offer(&mut vault, &terms_showing(garden, "opening-of-the-garden"));
    assert_eq!(fed_rows_holding(&mut vault, &project.to_stored()), vec!["fed.offer (fed.offer)".to_string()], "the open offer names the project");
    withdraw(&mut vault, made.offer);
    assert_eq!(fed_rows_holding(&mut vault, &project.to_stored()), Vec::<String>::new(), "the withdrawn row names the project no more");
    assert_eq!(offers(&mut vault), vec![(made.offer, OfferOrigin::MadeHere, OfferState::Withdrawn)]);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, project), garden);
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "the erase of the project takes the withdrawn row");
    let left = vault.tables_holding(&id("opening-of-the-garden").to_stored());
    vault.reopen();
    assert_eq!(left, Vec::<String>::new(), "no stored row of any table holds the withdrawn offer's opening after the erase");
}

/// A place keeps 64 open offers at most: the next is refused with the word that names the ceiling and the way
/// out, and after one withdrawal it is taken.
#[test]
fn a_place_keeps_sixty_four_open_offers_and_the_next_is_refused_until_one_is_withdrawn() {
    let mut vault = vault();
    let first = offer(&mut vault, &terms("opening-0"));
    for n in 1..64 {
        offer(&mut vault, &terms(&format!("opening-{n}")));
    }
    let over = refused(vault.owner_answer(verbs::OFFER_MAKE, &OfferArgs { terms: terms("opening-64") }, level()));
    assert_eq!(over.word.as_str(), "fed.too_many_open_offers");
    assert!(!offer(&mut vault, &terms("opening-7")).changed, "terms that stand open are answered, not counted again");
    withdraw(&mut vault, first.offer);
    assert!(offer(&mut vault, &terms("opening-64")).changed, "one withdrawn, the next is kept");
}

/// The Owner's row of the mode of a class, for everyone, at the vault.
fn mode_of_class(vault: &mut Vault, class: Name, mode: Mode) {
    let (about, whom, author) = (Subject::Class(class), Whom::Everyone, Author::PolicyHolder(vault.owner_person()));
    let row = ModeRow { id: mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode, author };
    let written = vault.owner_answer(checkin::WRITE_MODE_ROW, &ModeChange::Put(row), level());
    vault.done_or_confirmed(written, &checkin::WRITE_MODE_ROW);
}

/// A withdrawal is governed by the policy on DELETING ITEMS, not by the one on reversible work. A member whom the
/// Owner gave `fed.offer.withdraw` by name: where deleting always asks and reversible work never does, his
/// withdrawal is HELD (the class answers first), and after the Owner's yes it ends refused by the body,
/// `fed.owner_only` (the body answers second). Where the two rows are the other way round, nothing holds it for
/// its class: the body refuses at once. The offer stands open through both.
#[test]
fn a_withdrawal_is_held_by_the_policy_on_deleting_items_and_not_by_the_one_on_reversible_work() {
    for (deleting, reversible, held) in [(Mode::AlwaysAsk, Mode::NeverAsk, true), (Mode::NeverAsk, Mode::AlwaysAsk, false)] {
        let mut vault = vault();
        let made = offer(&mut vault, &terms("opening-1"));
        let named = vault.let_in("member-n", Some(level()));
        vault.give(Holder::person(named.person), None, &[verbs::OFFER_WITHDRAW], Reach::Vault);
        // The row that always asks is written LAST: once reversible work always asks, the Owner's own acts of
        // set-up (and his yes to an ask) would be held as well.
        let (first, last) = if held { ((classes::REVERSIBLE_WORK, reversible), (classes::DELETE_ITEMS, deleting)) } else { ((classes::DELETE_ITEMS, deleting), (classes::REVERSIBLE_WORK, reversible)) };
        mode_of_class(&mut vault, first.0, first.1);
        mode_of_class(&mut vault, last.0, last.1);
        let answer = vault.call_signed(&named.key, verbs::OFFER_WITHDRAW, &OfferRef { offer: made.offer }, level());
        assert_eq!(matches!(answer, CallAnswer::Held { .. }), held, "deleting {deleting:?}, reversible work {reversible:?}: {answer:?}");
        assert_eq!(end_word(&mut vault, answer, &verbs::OFFER_WITHDRAW), "fed.owner_only");
        assert_eq!(offers(&mut vault), vec![(made.offer, OfferOrigin::MadeHere, OfferState::Open)]);
    }
}

/// A redeem leaves terms that stand open as they stand, in both orders. Made first: the redeem answers the
/// Owner's own offer, its origin `MadeHere`, and says that nothing changed, so the redeem's undo (a withdrawal)
/// has nothing of this call to take back. Redeemed first: a make, and a redeem under another link, answer the
/// draft with its first link and say that nothing changed. One row for each terms throughout.
#[test]
fn a_redeem_of_terms_that_stand_open_leaves_the_row_and_says_that_nothing_changed_in_both_orders() {
    let mut vault = vault();
    let (link, other) = (id("the hash of the other vault's link's token"), id("the hash of another link's token"));
    let made = offer(&mut vault, &terms("opening-1"));
    let redeemed: OfferAnswer = vault.owner(verbs::INVITE_REDEEM, &RedeemArgs { link, terms: terms("opening-1") }, level());
    assert_eq!(redeemed, OfferAnswer { changed: false, ..made.clone() }, "the Owner's offer is answered as it stands");
    assert_eq!(redeemed.origin, OfferOrigin::MadeHere);

    let drafted: OfferAnswer = vault.owner(verbs::INVITE_REDEEM, &RedeemArgs { link, terms: terms("opening-2") }, level());
    assert_eq!((drafted.origin, drafted.changed), (OfferOrigin::UnverifiedLink(link), true));
    let made_after = offer(&mut vault, &terms("opening-2"));
    let redeemed_again: OfferAnswer = vault.owner(verbs::INVITE_REDEEM, &RedeemArgs { link: other, terms: terms("opening-2") }, level());
    for answer in [made_after, redeemed_again] {
        assert_eq!(answer, OfferAnswer { changed: false, ..drafted.clone() }, "the draft is answered as it stands, under its first link");
    }
    let stand: BTreeSet<_> = offers(&mut vault).into_iter().collect::<Vec<_>>().into_iter().map(|(offer, origin, state)| (offer, format!("{origin:?}"), state == OfferState::Open)).collect();
    assert_eq!(stand, [(made.offer, format!("{:?}", OfferOrigin::MadeHere), true), (drafted.offer, format!("{:?}", OfferOrigin::UnverifiedLink(link)), true)].into());
}

/// A link whose far end nothing proves stays PROVISIONAL: put and then confirmed by the Owner of this vault, it
/// reads `ConfirmedHere` (this side's yes alone), and neither the verbs' answers nor `fed.read` give it, in
/// any state it passes through, as a linked pair.
#[test]
fn a_link_confirmed_by_this_side_alone_is_provisional_and_no_read_gives_it_as_a_linked_pair() {
    let mut vault = vault();
    let person = vault.let_in("person-p", Some(level())).person.0;
    let link = LinkArgs { here: person, vault: id("vault-b"), there: id("a person nothing proves") };
    let mut seen = Vec::new();
    for verb in [verbs::LINK_PUT, verbs::LINK_CONFIRM, verbs::LINK_REMOVE] {
        let answer: LinkAnswer = vault.owner(verb, &link, level());
        let shown: Vec<LinkStateSeen> = read(&mut vault).links.iter().map(|link| link.state).collect();
        assert_eq!(shown, vec![answer.state], "the read shows the state the verb answered");
        assert!(!answer.state.is_linked_pair(), "{:?} is no linked pair", answer.state);
        seen.push(answer.state);
    }
    assert_eq!(seen, vec![LinkStateSeen::Proposed, LinkStateSeen::ConfirmedHere, LinkStateSeen::Removed]);
}

/// The three answers to a withdrawal, in their order: a member with no power of the pack's is refused at the
/// Grant before any class is asked (`grant.missing_power`); the Owner's own withdrawal goes through under the class
/// of deleting items (done at once, or held for his own confirm and then applied once).
#[test]
fn a_member_with_no_power_is_refused_a_withdrawal_at_the_grant_and_the_owners_own_goes_through() {
    let mut vault = vault();
    let made = offer(&mut vault, &terms("opening-1"));
    let member = vault.let_in("member-m", Some(level()));
    assert_eq!(refusal_word(&mut vault, &member, verbs::OFFER_WITHDRAW, &OfferRef { offer: made.offer }), "grant.missing_power");
    withdraw(&mut vault, made.offer);
    assert_eq!(offers(&mut vault), vec![(made.offer, OfferOrigin::MadeHere, OfferState::Withdrawn)]);
}
