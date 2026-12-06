//! A filler that asks a person first: the attempt WAITS on its held fill and the walk waits on the attempt, so the
//! Owner's yes has an act to hand the answer to, and no ask stands for a fill nobody waits for.
//!
//! THE POLICY OF EVERY DOOR HERE: the DEFAULT asking policy, for a MEMBER who calls. The caller's own verb is
//! reversible work and is not held for itself; only the filler's entry, a one-way send, asks (the Owner's own call
//! is not asked about at all: his fill runs at once). A caller that is itself held first (a pack's job under the
//! default policy) may now wait on a held act below it (the Gate's held acts in depth). What one yes covers below
//! such a caller is the Gate builder's door, `held_first_caller.rs`: an attempt makes no nested call of its own.

use super::fillers::*;
use core_checkin::{ProofKind, Reply};
use core_gate::core_body::part_b::checkin::{self, AnswerArgs};
use core_gate::types::{CallAnswer, ReceiptEnd};
use pack_model_routing::forms::{AttemptAnswered, AttemptAsked, CallAnswered, CallAsked, CallKind, Cooldown, FailureClass, Model, ModelAbility, Offer, OfferRow, PaidBy, Part, PassedOver, Prices, RowsChanged, RungAsked, SlotAnswer, Unable};
use pack_model_routing::{kinds, verbs, words};
use core_pack_api::rows::scope::Moment;
use proofs_host::{done, refused};
use std::collections::BTreeMap;

const DAY_MS: u64 = 86_400_000;

fn asks_first(pack: &'static str) -> Offered {
    Offered { asks_first: true, ..offered(pack, serves) }
}

// Under the default asking policy, for a member who calls. The first offer is rate limited and the second one's
// filler asks first: the walk waits. After the yes the walk runs again, finds the first attempt's kept answer (no
// second request there) and is handed the second one's: the call that waited ends served, in the pack's word.
#[test]
fn a_generate_whose_filler_asks_first_waits_on_the_held_fill_and_after_the_owners_yes_the_caller_is_handed_the_answer_with_one_request_at_each_filler_and_no_ask_stands() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), asks_first("filler-b")]);
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the call waits on its filler's held entry: {held:?}") };
    assert_eq!(vault.open_asks().len(), 1, "one ask: the filler's");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 0), "nothing reached the asking filler before the yes");
    let receipts = vault.confirm_the_one_open_ask();
    let served = receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied && receipt.word == Some(words::SERVED)).count();
    assert_eq!(served, 1, "the call that waited ends served, once: {receipts:?}");
    // What the caller reads under its OWN call's id: the answer of the walk that waited, served by the second offer.
    let answer: CallAnswered = kept_answer_of(&mut vault, waiting.call).expect("the answer of the call that waited is kept under the caller's own call");
    assert_eq!((answer.served.offer.clone(), answer.parts), (offer_of("filler-b"), vec![Part::Text { text: ANSWER_WORDS.to_string(), signature: None }]));
    assert_eq!(answer.served.passed_over, vec![PassedOver { offer: offer_of("filler-a"), why: Unable::Failed(FailureClass::RateLimited) }]);
    assert!(vault.open_asks().is_empty(), "no ask stands");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 1), "ONE request at each filler: the run again sent nothing twice");
}

// Under the default asking policy, for a member who calls. The Owner's no: the filler's entry never runs, the call
// ends refused with the Gate's own word, no ask stands and no rest is counted against the offer.
#[test]
fn after_the_owners_no_to_the_held_fill_the_generate_that_waited_ends_refused_with_the_gates_word_and_nothing_was_sent_and_no_ask_stands_and_no_rest_is_counted() {
    let mut vault = vault_with(&[asks_first("filler-b")]);
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the call waits on its filler's held entry: {held:?}");
    let asks = vault.open_asks();
    let [ask] = asks.as_slice() else { panic!("one open ask, the held fill's: {asks:?}") };
    let no = AnswerArgs { ask: ask.ask, reply: Reply::Deny, proof: ProofKind::ConfirmByHand, effect: ask.effect };
    done(vault.owner_answer(checkin::ANSWER, &no, core_vault::log::log_place()), &checkin::ANSWER);
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(!refusals.is_empty() && refusals.iter().all(|refusal| refusal.word.as_str() == "gate.ask_denied"), "the acts that waited end refused with the Gate's word for a no: {refusals:?} {receipts:?}");
    assert!(vault.open_asks().is_empty(), "no ask stands");
    assert!(vault.tick_after(DAY_MS).refused.is_empty());
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "nothing was sent");
    assert_eq!(rows_in_form::<Cooldown>(&mut vault, &kinds::COOLDOWN).len(), 0, "a person's no is no failure of the offer: no rest");
}

// Under the default asking policy, for a member who calls. An outer act that ends REFUSED while its fill is held
// takes the fill and its ask with it. (1) An attempt whose caller said it does not wait. (2) A walk that waits, and
// a row it read (its model's row, which the fill is NOT bound to) is erased: the acts that waited end refused.
#[test]
fn an_attempt_that_does_not_wait_and_a_walk_whose_models_row_is_erased_end_refused_while_the_fill_is_held_and_the_fill_is_gone_and_no_ask_stands_and_no_request_is_sent() {
    let mut vault = vault_with(&[asks_first("filler-b")]);
    let member = vault.let_in("member-a", Some(home()));
    let asked = AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat(), ends_when_held: true };
    let refusal = refused(vault.call_as(&member.key, verbs::ATTEMPT_FREE, &asked, home()));
    assert_eq!(refusal.word, FailureClass::RouteRefused.word(), "{refusal}");
    assert!(vault.open_asks().is_empty(), "the Owner is not asked for a fill nobody waits for");
    assert!(vault.tick_after(DAY_MS).refused.is_empty());
    assert_eq!(requests_at(&mut vault, "filler-b"), 0);

    let mut vault = vault_with(&[asks_first("filler-b")]);
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the call waits on its filler's held entry: {held:?}");
    let (model_row, _) = vault.stored_rows().into_iter().find(|(key, _)| key.table == kinds::MODEL).expect("the model's row");
    vault.reopen();
    vault.erase_confirmed(&model_row, home());
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(!refusals.is_empty(), "the acts that waited end refused: {receipts:?}");
    assert!(vault.open_asks().is_empty(), "the held fill's ask is withdrawn: nobody answered it");
    let _ = vault.confirm_every_open_ask();
    assert!(vault.tick_after(DAY_MS).refused.is_empty());
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "no request under the model's row as it was");
}

// Under the default asking policy, for a member who calls. OFF THE RECORD, a filler that asks first and keeps no
// answer. One deep (a direct attempt): after the yes the attempt is handed the fill's answer once and ends done.
// Two deep (`model.generate.unkept`): the answer that is not kept is handed ONCE to each act that waits, the attempt
// and then the walk, so the call that waited ends SERVED after its one request; its words are in no row, and
// nothing is sent again. (The Gate's held acts in depth; before them the walk ended `model.not_confirmed`.)
#[test]
fn off_the_record_an_attempt_that_waited_is_handed_its_held_fills_answer_once_and_a_generate_unkept_that_waited_two_deep_is_handed_it_too_and_ends_served_after_one_request_and_no_row_holds_the_words() {
    let unkept = || Offered { asks_and_keeps_no_answer: true, ..asks_first("filler-b") };
    let mut vault = vault_with(&[unkept()]);
    assert!(vault.tick_after(DAY_MS).refused.is_empty(), "the daily report has run: the filler has said that it keeps no answer");
    let asked = AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call_as(&member.key, verbs::ATTEMPT_FREE_UNKEPT, &asked, home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the attempt waits on its filler's held entry: {held:?}") };
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied).count(), 1, "the attempt that waited was handed the answer and is done: {receipts:?}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 1);

    let held = vault.call_as(&member.key, verbs::GENERATE_UNKEPT, &chat(), home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the call waits on its filler's held entry: {held:?}") };
    for ask in vault.open_asks() {
        let yes = AnswerArgs { ask: ask.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: ask.effect };
        done(vault.owner_answer(checkin::ANSWER, &yes, core_vault::log::log_place()), &checkin::ANSWER);
    }
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "no act that waited ends refused: {refusals:?}");
    assert_eq!(receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied && receipt.word == Some(words::SERVED)).count(), 1, "the walk that waited two deep was handed its attempt's answer and ends served, once: {receipts:?}");
    assert!(vault.open_asks().is_empty(), "no ask stands");
    assert_eq!(vault.tables_holding(ANSWER_WORDS.as_bytes()), Vec::<String>::new(), "no row holds the answer of a call off the record");
    vault.reopen();
    assert_eq!(requests_at(&mut vault, "filler-b"), 2, "ONE more request, and none sent again");
}

fn limited_then_serves(n: u64, at: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    if n == 0 { rate_limited(n, at) } else { serves(n, at) }
}

// Under the default asking policy, for a member who calls. An attempt that waited asks the core for its fill before
// the rows decide (`CoreCalls::fill_outcome`): the offer began to rest DURING the hold (the Owner's own attempt,
// which nobody is asked about, was rate limited), and the member's attempt still reads the answer of the request
// the yes sent.
#[test]
fn an_offer_that_began_to_rest_while_an_attempts_fill_was_held_does_not_lose_the_answer_of_the_request_the_yes_sent() {
    let mut vault = vault_with(&[Offered { asks_first: true, ..offered("filler-b", limited_then_serves) }]);
    let member = vault.let_in("member-a", Some(home()));
    let asked = AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
    let held = vault.call_as(&member.key, verbs::ATTEMPT_FREE, &asked, home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the attempt waits on its filler's held entry: {held:?}") };
    let limited: AttemptAnswered = vault.owner(verbs::ATTEMPT_FREE, &asked, home());
    assert!(matches!(limited.answer, SlotAnswer::Failed(_)), "the Owner's attempt was rate limited: {limited:?}");
    let resting = refused(vault.owner_answer(verbs::ATTEMPT_FREE, &asked, home()));
    assert_eq!(resting.word, words::OFFER_COOLING, "the offer rests now: {resting}");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied).count(), 1, "the attempt that waited read its answer and is done: {receipts:?}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 2, "the Owner's request and the one the yes sent");
}

// Under the default asking policy, for a member who calls. An attempt that waited asks the core FIRST for the fill it
// already started (`CoreCalls::fill_outcome`), before any row decides. While the fill is held the model's row loses
// the ability a raw parameter of the call needs: a new attempt now fails as unsupported with no request, and the
// attempt that waited is handed the answer of the request the yes sent. It does not end `model.not_confirmed`, and
// nothing is sent again.
#[test]
fn an_attempt_whose_models_row_lost_an_ability_while_its_fill_was_held_is_handed_the_answer_of_the_request_the_yes_sent() {
    let mut vault = vault_with(&[asks_first("filler-b")]);
    let member = vault.let_in("member-a", Some(home()));
    let model = |abilities: Vec<ModelAbility>| Model { id: "family/filler-b".to_string(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: MODEL_CONTEXT_TOKENS, max_output_tokens: MODEL_MAX_OUTPUT_TOKENS, prices: Prices::default(), descriptions: ["a model".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities };
    let _: RowsChanged = vault.owner(verbs::MODEL_PUT, &model(vec![ModelAbility::ToolCalling]), home());
    let with_a_raw_control = CallAsked { params: BTreeMap::from([("tool_choice".to_string(), "\"auto\"".to_string())]), ..chat() };
    let asked = AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: with_a_raw_control, ends_when_held: false };
    let held = vault.call_as(&member.key, verbs::ATTEMPT_FREE, &asked, home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the attempt waits on its filler's held entry: {held:?}") };
    let _: RowsChanged = vault.owner(verbs::MODEL_PUT, &model(Vec::new()), home());
    let unsupported: AttemptAnswered = vault.owner(verbs::ATTEMPT_FREE, &asked, home());
    assert!(matches!(&unsupported.answer, SlotAnswer::Failed(failure) if failure.class == FailureClass::Unsupported), "the model's row lost the ability: {unsupported:?}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "nothing was sent before the yes");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied).count(), 1, "the attempt that waited is done: {receipts:?}");
    let answer: AttemptAnswered = kept_answer_of(&mut vault, waiting.call).expect("the answer of the attempt that waited");
    assert!(matches!(&answer.answer, SlotAnswer::Served { parts, .. } if parts == &vec![Part::Text { text: ANSWER_WORDS.to_string(), signature: None }]), "it is handed the answer of the request the yes sent: {answer:?}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 1, "ONE request: the one the yes sent");
}

// Need MR-9 (the Gate's run c-gate-16: a kept fill is handed for its own request), under the default asking policy,
// for a member who calls. The same loss of an ability during the hold, at a filler whose entry READ A ROW (it was
// asked before, so it read its count): the core judges the fill's kept answer as `call_port` judges a run again, for
// the request the fill was started with. The attempt that waited is handed the answer of the request the yes sent:
// no refusal, no second ask, and nothing is sent again.
#[test]
fn an_attempt_whose_models_row_lost_an_ability_while_its_fill_was_held_at_a_filler_whose_entry_read_a_row_is_handed_the_answer_the_yes_sent_for() {
    let mut vault = vault_with(&[asks_first("filler-b")]);
    let member = vault.let_in("member-a", Some(home()));
    let model = |abilities: Vec<ModelAbility>| Model { id: "family/filler-b".to_string(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: MODEL_CONTEXT_TOKENS, max_output_tokens: MODEL_MAX_OUTPUT_TOKENS, prices: Prices::default(), descriptions: ["a model".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities };
    let _: RowsChanged = vault.owner(verbs::MODEL_PUT, &model(vec![ModelAbility::ToolCalling]), home());
    let with_a_raw_control = CallAsked { params: BTreeMap::from([("tool_choice".to_string(), "\"auto\"".to_string())]), ..chat() };
    let asked = AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: with_a_raw_control, ends_when_held: false };
    let first: AttemptAnswered = vault.owner(verbs::ATTEMPT_FREE, &asked, home());
    assert!(matches!(first.answer, SlotAnswer::Served { .. }), "the Owner's own attempt is served at once, and the filler's count row stands: {first:?}");
    let held = vault.call_as(&member.key, verbs::ATTEMPT_FREE, &asked, home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the attempt waits on its filler's held entry: {held:?}") };
    let _: RowsChanged = vault.owner(verbs::MODEL_PUT, &model(Vec::new()), home());
    vault.answer_the_one_open_ask();
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "nothing is refused: {refusals:?}");
    assert!(vault.open_asks().is_empty(), "no ask stands");
    assert_eq!(receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied).count(), 1, "the attempt that waited is done: {receipts:?}");
    let answer: AttemptAnswered = kept_answer_of(&mut vault, waiting.call).expect("the answer of the attempt that waited");
    assert!(matches!(&answer.answer, SlotAnswer::Served { parts, .. } if parts == &vec![Part::Text { text: ANSWER_WORDS.to_string(), signature: None }]), "it is handed the answer of the request the yes sent: {answer:?}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 2, "the Owner's request and the one the yes sent: nothing is sent again");
}

// Under the default asking policy, for a member whose call NAMES the place's fill turn. A mark put on ANOTHER offer
// while rung one waits on its held fill is a change of a row a request is made from: the put puts the place's fill
// turn again, which the rung's fill is bound to, so the yes sends NOTHING there and the rung ends
// `model.offer_changed`. The walk hands on: the second offer, bound before the mark, is refused by name at its rung
// (a walk never fills at a marked offer) and passed over; the third serves. A rung of a walk that is handed the
// marked offer by a binding from before the mark (a walk of another pack) is refused by name, with no request.
#[test]
fn an_offer_marked_as_an_outside_agent_while_an_earlier_rung_waited_on_its_held_fill_is_passed_over_with_the_rung_whose_fill_was_dropped_and_the_next_offer_serves() {
    let mut vault = vault_with(&[Offered { asks_first: true, ..offered("filler-a", rate_limited) }, offered("filler-b", serves), offered("filler-c", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call(Some(member.key), verbs::GENERATE, naming_the_turn(&chat(), home()), home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the call waits on rung one's held fill: {held:?}") };
    let marked = OfferRow { name: offer_of("filler-b"), model: "family/filler-b".to_string(), provider: "filler-b".to_string(), wire_model: model_of("filler-b"), kinds: vec![CallKind::Generate], paid: PaidBy::Free, outside_agent: true };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &marked, home());
    assert_eq!(put.put, 1, "the mark is put while rung one waits");
    let (_, mut refusals) = vault.ticks_and_refusals(8);
    refusals.extend(vault.confirm_every_open_ask().1);
    assert!(refusals.iter().all(|refusal| refusal.word == words::OFFER_CHANGED || refusal.word == words::OFFER_OUTSIDE_AGENT), "the two rungs end with words a walk hands on for, and none with the word of a request that may have left: {refusals:?}");
    let answer: CallAnswered = kept_answer_of(&mut vault, waiting.call).expect("the call that waited is served");
    let passed = vec![PassedOver { offer: offer_of("filler-a"), why: Unable::Failed(FailureClass::NotSent) }, PassedOver { offer: offer_of("filler-b"), why: Unable::OutsideAgent }];
    assert_eq!((answer.served.offer.clone(), answer.served.passed_over), (offer_of("filler-c"), passed));
    assert!(vault.open_asks().is_empty(), "no ask stands");
    let rung = RungAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat(), ends_when_held: false, rung_of_walk: true };
    let refusal = refused(vault.call_as(&member.key, verbs::ATTEMPT_FREE, &rung, home()));
    assert_eq!(refusal.word, words::OFFER_OUTSIDE_AGENT, "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b"), requests_at(&mut vault, "filler-c")), (0, 0, 1), "NO request at the rung whose fill was dropped or at the marked offer; one at the third");
}

// Under the default asking policy, for a member whose call NAMES the place's fill turn. THE WALK'S TWIN of the door
// of an offer changed while its fill is held: the fill of a rung whose call named the turn is bound to it, and
// EVERY verb that changes or removes a row a request is made from puts that turn again. A provider's row, a model's
// row, the offer's row put again, each while the rung's fill is held: the Owner's yes sends NO request there, the
// rung ends `model.offer_changed`, and the walk hands on: the next offer serves. TODAY (the need MR-12): a REMOVED
// row that the binding read takes the walk's kept binding with it, so the walk that runs again cannot tell what its
// rungs did and ends `model.not_confirmed`, though nothing was sent.
#[test]
fn a_providers_a_models_or_an_offers_row_put_while_a_walks_fill_is_held_sends_no_request_there_and_the_next_offer_serves_and_today_after_a_remove_the_walk_ends_not_confirmed() {
    use pack_model_routing::forms::{Named, Provider};
    for change in ["provider", "model", "offer", "another offer removed"] {
        let mut vault = vault_with(&[asks_first("filler-a"), offered("filler-b", serves)]);
        let member = vault.let_in("member-a", Some(home()));
        let held = vault.call(Some(member.key), verbs::GENERATE, naming_the_turn(&chat(), home()), home());
        let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("{change}: the call waits on rung one's held fill: {held:?}") };
        let changed: RowsChanged = match change {
            "provider" => {
                let row: Provider = rows_in_form::<Provider>(&mut vault, &kinds::PROVIDER).into_iter().find(|row| row.name == "filler-a").expect("the provider's row");
                vault.owner(verbs::PROVIDER_PUT, &Provider { base_path: "/v2".to_string(), ..row }, home())
            }
            "model" => {
                let row: Model = rows_in_form::<Model>(&mut vault, &kinds::MODEL).into_iter().find(|row| row.id == "family/filler-a").expect("the model's row");
                vault.owner(verbs::MODEL_PUT, &Model { max_output_tokens: row.max_output_tokens / 2, ..row }, home())
            }
            "offer" => vault.owner(verbs::OFFER_PUT, &Offer { name: offer_of("filler-a"), model: "family/filler-a".to_string(), provider: "filler-a".to_string(), wire_model: "another-wire-model".to_string(), kinds: vec![CallKind::Generate], paid: PaidBy::Free }, home()),
            _ => vault.owner(verbs::OFFER_REMOVE, &Named { name: offer_of("filler-b") }, home()),
        };
        assert_eq!(changed.put + changed.removed, 1, "{change}: the row is changed while the rung waits");
        let (_, mut refusals) = vault.ticks_and_refusals(8);
        refusals.extend(vault.confirm_every_open_ask().1);
        assert!(refusals.iter().any(|refusal| refusal.word == words::OFFER_CHANGED), "{change}: the rung that waited ends with the word of a fill that was not done: {refusals:?}");
        assert!(vault.open_asks().is_empty(), "{change}: no ask stands");
        assert!(vault.tick_after(60_000).refused.is_empty());
        let answer: Option<CallAnswered> = kept_answer_of(&mut vault, waiting.call);
        if changed.removed == 1 {
            assert!(answer.is_none() && refusals.iter().any(|refusal| refusal.word == words::NOT_CONFIRMED), "{change}: today the walk whose binding is not at hand ends not confirmed: {refusals:?}");
            assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 0), "{change}: nothing was sent");
        } else {
            assert!(refusals.iter().all(|refusal| refusal.word != words::NOT_CONFIRMED), "{change}: after a put no act ends with the word of a request that may have left: {refusals:?}");
            let answer = answer.unwrap_or_else(|| panic!("{change}: the call that waited is served by the next offer: {refusals:?}"));
            assert_eq!((answer.served.offer.clone(), answer.served.passed_over), (offer_of("filler-b"), vec![PassedOver { offer: offer_of("filler-a"), why: Unable::Failed(FailureClass::NotSent) }]), "{change}");
            assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 1), "{change}: NO request under the rows as they were, one at the next offer");
        }
    }
}

// Under the default asking policy, for a member whose call NAMES the place's fill turn. A FILLER'S REPORT is a row a walk decides from. While a
// rung's fill is held the daily report runs again. (1) It says what it said before: the turn stands, and the yes
// sends the one request and the call ends served. (2) It says something else (the filler's answer is kept now): the
// report puts the fill turns again, the yes sends NO request and the rung that waited ends `model.offer_changed`.
#[test]
fn a_fillers_report_that_says_something_else_while_a_walks_fill_is_held_ends_the_fill_with_no_request_and_one_that_says_the_same_leaves_the_yes_its_one_request() {
    for turns in [false, true] {
        let offer = Offered { asks_and_keeps_no_answer: true, describes_its_answer_as_kept_from: turns.then_some(DAY_MS + DAY_MS / 2), ..asks_first("filler-a") };
        let mut vault = vault_with(&[offer]);
        assert!(vault.tick_after(DAY_MS).refused.is_empty(), "the daily report has run");
        let member = vault.let_in("member-a", Some(home()));
        let held = vault.call(Some(member.key), verbs::GENERATE, naming_the_turn(&chat(), home()), home());
        let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the call waits on its rung's held fill: {held:?}") };
        let mut refusals = vault.tick_after(DAY_MS).refused;
        let (receipts, more_refusals) = vault.confirm_every_open_ask();
        refusals.extend(more_refusals);
        let served = receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied).count();
        assert!(vault.open_asks().is_empty(), "no ask stands");
        if turns {
            assert!(refusals.iter().any(|refusal| refusal.word == words::OFFER_CHANGED) && refusals.iter().all(|refusal| refusal.word != words::NOT_CONFIRMED), "the rung that waited ends with the word of a fill that was not done: {refusals:?}");
            assert_eq!((served, requests_at(&mut vault, "filler-a")), (0, 0), "NO request under the report as it was");
        } else {
            assert!(refusals.is_empty(), "a report that says the same ends nothing: {refusals:?}");
            assert_eq!((served, requests_at(&mut vault, "filler-a")), (1, 1), "the yes sent the one request and the call is served");
        }
    }
}

// Under the default asking policy, for a member who calls. The yes comes AFTER the call's deadline: the held fill
// runs (its request leaves), and the attempt and the walk that waited run again past the deadline. The attempt asks
// the core for its fill FIRST: one stands, so the deadline ends nothing, and it is handed the answer of the request
// the yes sent. The call ends SERVED, never as a timeout, and no other offer
// is asked.
#[test]
fn after_a_yes_that_comes_past_the_calls_deadline_the_generate_that_waited_is_served_the_answer_of_the_request_the_yes_sent_and_no_other_offer_is_asked() {
    let mut vault = vault_with(&[asks_first("filler-a"), offered("filler-b", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let soon = CallAsked { deadline: Some(Moment(vault.now() + 60_000)), ..chat() };
    let held = vault.call_as(&member.key, verbs::GENERATE, &soon, home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the call waits on its filler's held entry: {held:?}") };
    assert!(vault.tick_after(120_000).refused.is_empty(), "the deadline passes while the fill is held");
    vault.answer_the_one_open_ask();
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "no act that waited ends refused: {refusals:?}");
    assert_eq!(receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied && receipt.word == Some(words::SERVED)).count(), 1, "the call that waited ends served, once: {receipts:?}");
    let answer: CallAnswered = kept_answer_of(&mut vault, waiting.call).expect("the answer of the call that waited");
    assert_eq!((answer.served.offer.clone(), answer.parts), (offer_of("filler-a"), vec![Part::Text { text: ANSWER_WORDS.to_string(), signature: None }]));
    assert!(vault.open_asks().is_empty(), "no ask stands");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 0), "the fill the yes sent is the ONE request: no second fill at another offer");
}

fn a_facet_of_home() -> core_pack_api::rows::scope::Place {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    core_pack_api::rows::scope::Place { facet: core_pack_api::rows::scope::Axis::One(Id::of(Purpose::new("model-routing.tests"), &[b"a-facet"])), ..home() }
}

// Under the default asking policy, for a member who calls inside a facet of the world. While a rung waits on its
// held fill, a row the binding read is erased (the second offer's model) AND the rung's offer is marked as an
// outside agent by a row of the facet's own. The Gate drops the held fill: nothing leaves. (1) The rung itself,
// called as a walk of another pack calls it, reads its dropped fill by its word and ends `model.offer_changed`: the
// outcome is known, so it is not "not confirmed". (2) The hub's own walk: its kept binding is not at hand after the
// erase, so the walk that runs again cannot tell what its rungs did (the need MR-12) and ends `model.not_confirmed`.
// No request reaches either offer.
#[test]
fn after_an_erase_of_a_row_the_binding_read_and_a_mark_on_the_rungs_offer_while_its_fill_was_held_the_rung_ends_offer_changed_and_the_walk_not_confirmed_and_no_request_leaves() {
    let rung = RungAsked { offer: offer_of("filler-a"), kind: CallKind::Generate, call: chat(), ends_when_held: false, rung_of_walk: true };
    for walk in [false, true] {
        let mut vault = vault_with(&[asks_first("filler-a"), offered("filler-b", serves)]);
        let member = vault.let_in("member-a", Some(home()));
        let held = if walk { vault.call_as(&member.key, verbs::GENERATE, &chat(), a_facet_of_home()) } else { vault.call_as(&member.key, verbs::ATTEMPT_FREE, &rung, a_facet_of_home()) };
        assert!(matches!(held, CallAnswer::Held { .. }), "the call waits on the rung's held fill: {held:?}");
        let marked = OfferRow { name: offer_of("filler-a"), model: "family/filler-a".to_string(), provider: "filler-a".to_string(), wire_model: model_of("filler-a"), kinds: vec![CallKind::Generate], paid: PaidBy::Free, outside_agent: true };
        let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &marked, a_facet_of_home());
        assert_eq!(put.put, 1, "the mark is put in the facet while the rung waits");
        let (model_row, _) = vault.stored_rows().into_iter().find(|(key, row)| key.table == kinds::MODEL && row.read_in_form::<Model>().is_ok_and(|model| model.id == "family/filler-b")).expect("the second offer's model row");
        vault.reopen();
        vault.erase_confirmed(&model_row, home());
        let (mut receipts, mut refusals) = vault.ticks_and_refusals(8);
        let _ = vault.confirm_every_open_ask();
        let (more_receipts, more_refusals) = vault.ticks_and_refusals(8);
        receipts.extend(more_receipts);
        refusals.extend(more_refusals);
        let words_met: std::collections::BTreeSet<&str> = refusals.iter().map(|refusal| refusal.word.as_str()).collect();
        let expected: &[&str] = if walk { &["model.not_confirmed"] } else { &["model.offer_changed"] };
        assert_eq!(words_met.into_iter().collect::<Vec<_>>(), expected, "walk {walk}: a rung called by itself says that its fill was dropped; the walk, whose binding is not at hand, cannot: {refusals:?} {receipts:?}");
        assert!(vault.open_asks().is_empty(), "no ask stands");
        assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 0), "walk {walk}: NO request left, to the rung's offer or the next");
    }
}

// Under the default asking policy, for a member who calls. The fill is DONE under the yes (its request left), and
// its filler is switched off before the attempt that waited runs again (the tick that ran the fill ended at its
// budget, so the attempt's run again is a later tick's). The core checks the route through the filler before it
// looks at the fill, so the fill comes back refused with `pack.route_halted`, a word that does not say whether it
// ran. The rung ends `model.not_confirmed`, never "not sent": ONE request in all, no rest is counted against the
// offer, and the walk does not go to the next offer.
#[test]
fn a_filler_switched_off_after_its_fill_ran_under_the_yes_ends_the_walk_that_waited_not_confirmed_with_one_request_in_all_and_none_at_the_next_offer() {
    let mut vault = vault_with(&[asks_first("filler-a"), offered("filler-b", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the call waits on rung one's held fill: {held:?}") };
    vault.answer_the_one_open_ask();
    // Ticks of ONE step each, up to the one in which the filler's entry ran: neither the rung nor the walk ran again.
    let mut ran = Vec::new();
    while requests_at(&mut vault, "filler-a") == 0 && ran.len() < 8 {
        ran.extend(vault.host().tick(core_gate::tick::TickBudget { max_steps: 1 }).receipts);
    }
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "the yes sent the one request");
    assert!(ran.iter().all(|receipt| receipt.verb != verbs::ATTEMPT_FREE && receipt.call != waiting.call), "the rung that waited has not run again yet: {ran:?}");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &core_pack_api::base::register::Name::new("filler-a"), home()), &core_pack::verbs::SWITCH_OFF);
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.iter().any(|refusal| refusal.word == words::NOT_CONFIRMED), "the walk that waited ends not confirmed: {refusals:?} {receipts:?}");
    assert!(receipts.iter().all(|receipt| !(receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied)), "no answer of another offer is handed: {receipts:?}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 0), "ONE request in all: the walk did not go to the next offer");
    assert!(rows_in_form::<Cooldown>(&mut vault, &kinds::COOLDOWN).is_empty(), "no rest is counted against the offer");
}

// Under the default asking policy, for a member who calls off the record. The attempt is admitted under the
// filler's report of its first run (its entry keeps no answer) and waits on the held fill. DURING the hold the
// filler's next report says that its answer is kept. The fill was started under the first report: after the yes the
// attempt that waited is handed the answer of the request the yes sent, with ONE request, and no row holds its
// words. (A NEW call off the record is not handed to that filler any more.)
#[test]
fn off_the_record_an_attempt_whose_fillers_report_turned_to_kept_while_its_fill_was_held_is_handed_the_answer_of_the_request_the_yes_sent_with_one_request() {
    let turns = Offered { asks_and_keeps_no_answer: true, describes_its_answer_as_kept_from: Some(DAY_MS + DAY_MS / 2), ..asks_first("filler-b") };
    let mut vault = vault_with(&[turns]);
    assert!(vault.tick_after(DAY_MS).refused.is_empty(), "the daily report has run: the filler has said that it keeps no answer");
    let asked = AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call_as(&member.key, verbs::ATTEMPT_FREE_UNKEPT, &asked, home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the attempt waits on its filler's held entry: {held:?}") };
    // A day passes during the hold: the daily report runs again, and the filler's row says "kept" now.
    assert!(vault.tick_after(DAY_MS).refused.is_empty());
    let reports = rows_in_form::<pack_model_routing::forms::Here>(&mut vault, &kinds::HERE);
    assert!(!reports.is_empty() && reports.iter().all(|here| !here.serve_keeps_no_answer), "the report turned during the hold: {reports:?}");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied).count(), 1, "the attempt that waited was handed the answer and is done: {receipts:?}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 1, "ONE request: the one the yes sent");
    assert_eq!(vault.tables_holding(ANSWER_WORDS.as_bytes()), Vec::<String>::new(), "no row holds the answer of a call off the record");
    vault.reopen();
    // The report as it stands now binds a NEW call off the record: it is not handed to this filler.
    let refusal = refused(vault.call_as(&member.key, verbs::ATTEMPT_FREE_UNKEPT, &asked, home()));
    assert_eq!(refusal.word, words::ANSWER_KEPT, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 1);
}
