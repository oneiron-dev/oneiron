//! The row the fill of an attempt is bound to: the place's fill turn wherever one stands (a walk's bind puts it), so
//! that ANY change of the catalogue on this machine, at the place or at one it is inside, ends a held fill with
//! nothing sent; the offer's own row only where no turn stands. The turn is one machine's: a change that arrives
//! from another machine does not end a fill bound to it (the need MR-10, pinned here as today's).

use super::fillers::*;
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::{Holder, Reach};
use pack_model_routing::forms::{AttemptAsked, CallAnswered, CallKind, FailureClass, Model, OfferRow, OffersAsked, PaidBy, PassedOver, Provider, RowsChanged, Unable};
use pack_model_routing::{kinds, verbs, words};

fn asks_first(pack: &'static str) -> Offered {
    Offered { asks_first: true, ..offered(pack, serves) }
}

fn offer_row(pack: &str, wire_model: &str, outside_agent: bool) -> OfferRow {
    OfferRow { name: offer_of(pack), model: format!("family/{pack}"), provider: pack.to_string(), wire_model: wire_model.to_string(), kinds: vec![CallKind::Generate], paid: PaidBy::Free, outside_agent }
}

/// A second machine of the vault and a person who keeps the catalogue: let in on the first machine as a steward
/// of the world, and carried over to the second by an exchange.
fn second_machine_and_keeper(vault: &mut proofs_host::Vault) -> (proofs_host::Vault, proofs_host::LetIn) {
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    let keeper = vault.let_in("keeper-a", None);
    vault.give(Holder::person(keeper.person), Some(core_pack_api::decls::grant::roles::STEWARD), &[], Reach::At(home()));
    vault.exchange_with(&mut second);
    (second, keeper)
}

/// The offer's row put ON THE SECOND MACHINE by the keeper; then the two machines exchange.
fn put_on_the_second(vault: &mut proofs_host::Vault, second: &mut proofs_host::Vault, keeper: &proofs_host::LetIn, row: &OfferRow) {
    let _ = proofs_host::done(second.call_as(&keeper.key, verbs::OFFER_PUT, row, home()), &verbs::OFFER_PUT);
    vault.exchange_with(second);
    vault.exchange_with(second);
}

// TODAY'S GAP of a fill bound to the place's turn (the need MR-10: rows that only end a held fill), for a call that
// names no row and for one that NAMED the turn. The turn is a row of the first machine alone; a mark put on the second
// machine puts no turn of the first. After the exchange the Owner's yes sends the request under the offer as it was,
// and it is answered. The rule of the mark stands: a walk takes no answer of an offer marked since. The outcome is
// known, so the rung ends with the word of the mark and never `model.not_confirmed`; the walk records the offer with
// the reason of the mark, which here means "a request left and its answer was not taken" (the variant's doc says
// so), and the next offer serves.
#[test]
fn today_a_rungs_fill_is_not_ended_by_a_mark_put_on_another_machine_and_the_yes_sends_its_request_whose_answer_the_walk_does_not_take() {
    for names_the_turn in [false, true] {
        let mut vault = vault_with(&[asks_first("filler-a"), offered("filler-b", serves)]);
        let (mut second, keeper) = second_machine_and_keeper(&mut vault);
        let member = vault.let_in("member-a", Some(home()));
        let held = if names_the_turn { vault.call(Some(member.key), verbs::GENERATE, naming_the_turn(&chat(), home()), home()) } else { vault.call_as(&member.key, verbs::GENERATE, &chat(), home()) };
        let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("{names_the_turn}: the call waits on its rung's held fill: {held:?}") };
        put_on_the_second(&mut vault, &mut second, &keeper, &offer_row("filler-a", &model_of("filler-a"), true));
        let (_, mut refusals) = vault.ticks_and_refusals(8);
        refusals.extend(vault.confirm_every_open_ask().1);
        refusals.extend(vault.ticks_and_refusals(8).1);
        assert!(!refusals.is_empty() && refusals.iter().all(|refusal| refusal.word == words::OFFER_OUTSIDE_AGENT), "{names_the_turn}: the rung ends with the word of the mark, never as not confirmed: {refusals:?}");
        let answer: CallAnswered = kept_answer_of(&mut vault, waiting.call).expect("the call that waited is served");
        assert_eq!((answer.served.offer.clone(), answer.served.passed_over), (offer_of("filler-b"), vec![PassedOver { offer: offer_of("filler-a"), why: Unable::OutsideAgent }]), "{names_the_turn}");
        assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 1), "{names_the_turn}: today the request leaves under the offer as it was; its answer is not taken, and the next offer's one");
    }
}

// One machine, a member whose call names no row. A row the fill's request is made from is changed while the fill is
// held: the offer's own row, its PROVIDER's, or its MODEL's. Each puts the place's turn again: the yes sends nothing.
#[test]
fn a_call_that_named_no_row_is_ended_by_a_change_of_its_offers_its_providers_or_its_models_row_while_its_fill_is_held_and_the_yes_sends_no_request() {
    for change in ["offer", "provider", "model"] {
        let mut vault = vault_with(&[asks_first("filler-a")]);
        let member = vault.let_in("member-a", Some(home()));
        let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
        assert!(matches!(held, CallAnswer::Held { .. }), "{change}: the call waits on its rung's held fill: {held:?}");
        let changed: RowsChanged = if change == "offer" {
            vault.owner(verbs::OFFER_PUT, &offer_row("filler-a", "another-wire-model", false), home())
        } else if change == "provider" {
            let row: Provider = rows_in_form::<Provider>(&mut vault, &kinds::PROVIDER).into_iter().find(|row| row.name == "filler-a").expect("the provider's row");
            vault.owner(verbs::PROVIDER_PUT, &Provider { base_path: "/v2".to_string(), ..row }, home())
        } else {
            let row: Model = rows_in_form::<Model>(&mut vault, &kinds::MODEL).into_iter().find(|row| row.id == "family/filler-a").expect("the model's row");
            vault.owner(verbs::MODEL_PUT, &Model { takes_images: !row.takes_images, ..row }, home())
        };
        assert_eq!(changed.put, 1, "{change}: the row is changed while the fill is held");
        let (_, mut refusals) = vault.ticks_and_refusals(8);
        refusals.extend(vault.confirm_every_open_ask().1);
        assert_eq!(requests_at(&mut vault, "filler-a"), 0, "{change}: NO request under the rows as they were: {refusals:?}");
        assert!(refusals.iter().any(|refusal| refusal.word == words::OFFER_CHANGED), "{change}: {refusals:?}");
        assert!(vault.open_asks().is_empty(), "{change}: no ask stands");
    }
}

// THE WALK'S WORD after a rung whose fill was dropped. Under the default asking policy, for a member who calls: the
// first offer's filler asks first, and the offer's row is changed while its fill is held. The yes sends nothing
// there: the rung ends `model.offer_changed`, and the walk HANDS ON as for an offer that rests: the next offer
// serves the call with one request, and the answer names the first offer as passed over with nothing sent.
#[test]
fn a_walk_whose_rung_ended_offer_changed_hands_on_and_the_next_offer_serves_with_no_request_at_the_changed_offer() {
    let mut vault = vault_with(&[asks_first("filler-a"), offered("filler-b", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the call waits on rung one's held fill: {held:?}") };
    let changed: RowsChanged = vault.owner(verbs::OFFER_PUT, &offer_row("filler-a", "another-wire-model", false), home());
    assert_eq!(changed.put, 1, "the first offer's row is changed while its fill is held");
    let (_, mut refusals) = vault.ticks_and_refusals(8);
    refusals.extend(vault.confirm_every_open_ask().1);
    assert!(refusals.iter().all(|refusal| refusal.word == words::OFFER_CHANGED), "only the rung that waited ends refused, with the word of a fill that was not done: {refusals:?}");
    let answer: CallAnswered = kept_answer_of(&mut vault, waiting.call).expect("the call that waited is served");
    assert_eq!((answer.served.offer.clone(), answer.served.passed_over), (offer_of("filler-b"), vec![PassedOver { offer: offer_of("filler-a"), why: Unable::Failed(FailureClass::NotSent) }]));
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 1), "nothing under the old offer, one request at the next");
}

// A MARK PUT AT AN INNER PLACE while a rung's fill is held, on one machine. Under the default asking policy, for a
// member who calls inside a facet of the world; the offer's row in force is the world's. While rung one waits on its
// held fill, its offer is marked as an outside agent by a row of the FACET's own: another key than the row the
// request was made from. The put puts the facet's turn again, the fill is bound to that turn: the yes sends NO
// request to the offer just marked. The walk hands on, and the next offer serves.
#[test]
fn a_mark_of_the_same_offer_put_at_an_inner_place_while_a_rungs_fill_is_held_ends_the_fill_at_the_yes_with_no_request_and_the_next_offer_serves() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    let facet = core_pack_api::rows::scope::Place { facet: core_pack_api::rows::scope::Axis::One(Id::of(Purpose::new("model-routing.tests"), &[b"a-facet"])), ..home() };
    let mut vault = vault_with(&[asks_first("filler-a"), offered("filler-b", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), facet);
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the call waits on rung one's held fill: {held:?}") };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &offer_row("filler-a", &model_of("filler-a"), true), facet);
    assert_eq!(put.put, 1, "the mark is put in the facet while the rung waits");
    let (_, mut refusals) = vault.ticks_and_refusals(8);
    refusals.extend(vault.confirm_every_open_ask().1);
    refusals.extend(vault.ticks_and_refusals(8).1);
    assert_eq!(requests_at(&mut vault, "filler-a"), 0, "NO request reaches the offer just marked: {refusals:?}");
    assert!(!refusals.is_empty() && refusals.iter().all(|refusal| refusal.word == words::OFFER_CHANGED), "the rung ends with the word of a fill that was not done: {refusals:?}");
    let answer: CallAnswered = kept_answer_of(&mut vault, waiting.call).expect("the call that waited is served");
    assert_eq!((answer.served.offer.clone(), answer.served.passed_over), (offer_of("filler-b"), vec![PassedOver { offer: offer_of("filler-a"), why: Unable::Failed(FailureClass::NotSent) }]));
    assert_eq!(requests_at(&mut vault, "filler-b"), 1, "one request, at the next offer");
}

// THE CORE'S ERASE of a row a request is made from, on one machine, where a fill turn is stored: the offer's row,
// its provider's or its model's, under a walk's rung and under an attempt of a caller's own made after a bind put
// the turn. What this door shows, WHATEVER ROW THE FILL IS BOUND TO (it does not read the fill's envelope): the
// attempt READ the row before it asked for its fill, and the Gate ends a held act whose chain read a row that is
// erased. At the FIRST tick after the Owner's confirm the row is gone and no ask stands any more; from that tick on
// no yes can be given, and no request made from the erased row leaves. A yes given BEFORE that tick is the door
// `today_a_yes_given_between_the_owners_confirm_of_an_erase_and_the_next_tick_...` below.
#[test]
fn the_cores_erase_of_an_offers_a_providers_or_a_models_row_ends_a_fill_held_on_the_places_turn_at_the_erases_own_tick_and_no_request_leaves() {
    for erased in [kinds::OFFER, kinds::PROVIDER, kinds::MODEL] {
        for under_a_walk in [true, false] {
            let mut vault = vault_with(&[asks_first("filler-a")]);
            let member = vault.let_in("member-a", Some(home()));
            let held = if under_a_walk {
                vault.call_as(&member.key, verbs::GENERATE, &chat(), home())
            } else {
                let _ = proofs_host::done(vault.call_as(&member.key, verbs::BIND, &OffersAsked { bind: chat().bind, kind: CallKind::Generate }, home()), &verbs::BIND);
                vault.call_as(&member.key, verbs::ATTEMPT_FREE, &AttemptAsked { offer: offer_of("filler-a"), kind: CallKind::Generate, call: chat(), ends_when_held: false }, home())
            };
            assert!(matches!(held, CallAnswer::Held { .. }), "{erased} {under_a_walk}: the call waits on its held fill: {held:?}");
            let stored = vault.stored_rows();
            vault.reopen();
            assert!(stored.iter().any(|(key, _)| key.table == kinds::FILL), "{erased} {under_a_walk}: a fill turn is stored at the place");
            let (row, _) = stored.into_iter().find(|(key, _)| key.table == erased).expect("the row a request is made from");
            vault.erase_confirmed(&row, home());
            let (_, mut refusals) = vault.ticks_and_refusals(1);
            let gone = vault.stored_rows().into_iter().all(|(key, _)| key != row);
            vault.reopen();
            assert!(gone && vault.open_asks().is_empty(), "{erased} {under_a_walk}: at the erase's own tick the row is gone and the fill's ask with it: {:?}", vault.open_asks());
            refusals.extend(vault.confirm_every_open_ask().1);
            refusals.extend(vault.ticks_and_refusals(8).1);
            assert_eq!(requests_at(&mut vault, "filler-a"), 0, "{erased} {under_a_walk}: NO request made from the erased row: {refusals:?}");
            assert!(!refusals.is_empty() && refusals.iter().all(|refusal| refusal.word == words::OFFER_CHANGED || refusal.word == words::NOT_CONFIRMED), "{erased} {under_a_walk}: the call that waited ends refused: {refusals:?}");
        }
    }
}

// TODAY'S WINDOW of the core's erase, pinned as it is today and not as a promise of this pack (the line MR17-2: the
// order inside one tick is the core's). The Owner confirms the erase of the offer's row while a rung's fill is held,
// and the yes to that fill is given BEFORE the next tick. The tick reads the yes before it takes the erase on: ONE
// request made from the row being erased leaves, and the call that waited ends refused. The answer of that request
// stays in a kept call of the Gate after the erase (the need MR18-1). A change of the core that ends the fill at
// the confirm turns this door red: turn it round then.
#[test]
fn today_a_yes_given_between_the_owners_confirm_of_an_erase_and_the_next_tick_sends_one_request_made_from_the_row_being_erased() {
    let mut vault = vault_with(&[asks_first("filler-a")]);
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the call waits on its rung's held fill: {held:?}");
    let stored = vault.stored_rows();
    vault.reopen();
    let (row, _) = stored.into_iter().find(|(key, _)| key.table == kinds::OFFER).expect("the offer's row");
    vault.erase_confirmed(&row, home());
    assert_eq!(vault.open_asks().len(), 1, "no tick yet: the fill's ask still stands after the Owner's confirm of the erase");
    // The yes to the fill, and only then the ticks.
    let (_, mut refusals) = vault.confirm_every_open_ask();
    refusals.extend(vault.ticks_and_refusals(8).1);
    let gone = vault.stored_rows().into_iter().all(|(key, _)| key != row);
    vault.reopen();
    assert!(gone && vault.open_asks().is_empty(), "the row is erased and no ask stands");
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "TODAY: one request made from the row being erased: {refusals:?}");
    let ends: Vec<&str> = refusals.iter().map(|refusal| refusal.word.as_str()).collect();
    assert_eq!(ends, ["gate.envelope_changed", words::NOT_CONFIRMED.as_str()], "TODAY: after its request left, the rung is ended by the Gate for the row it read, and the call that waited ends as not confirmed: {refusals:?}");
    // TODAY, the need MR18-1: the answer of the request that left in the window is kept by the Gate (this filler's
    // entry keeps its answer), and that kept call outlives the erase of the row the request was made from.
    assert_eq!((vault.tables_holding(ANSWER_WORDS.as_bytes()), vault.tables_holding(REQUEST_WORDS.as_bytes())), (vec!["gate.call (gate.call)".to_string()], Vec::<String>::new()), "TODAY: a kept call of the Gate holds the answer's words after the erase; no row holds the request's");
}
