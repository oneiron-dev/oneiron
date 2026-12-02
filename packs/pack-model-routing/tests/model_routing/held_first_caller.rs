//! Ruling R1 of the Gate's chain for a caller who is HELD FIRST (the lead's finding on landing 44): a person let in
//! with no role and given the hub's three powers calls `model.generate`; the call is held for its one ask, and the
//! Owner's yes carries the hub's own walk below it (`model.bind`, `model.attempt.free`, the fill): no second ask.
//! The call names the place's fill turn, the row the attempt's fill is bound to (`ActInput::binds`, need
//! BOUND-KEYS): a row bound that the ask did not carry asks again.

use super::fillers::*;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use pack_model_routing::verbs;

#[test]
fn a_caller_held_first_is_asked_once_and_the_yes_carries_the_hubs_own_walk_below_it() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let guest = vault.let_in("guest-a", None);
    vault.give(Holder::person(guest.person), None, &[verbs::GENERATE, verbs::BIND, verbs::ATTEMPT_FREE], Reach::Vault);
    let turn = core_pack_api::rows::store::RowKey::new(pack_model_routing::kinds::FILL, postcard::to_allocvec(&home()).expect("plain data"));
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&chat()).expect("plain data"), binds: vec![turn], ..core_pack_api::ActInput::default() };
    let answer = vault.call(Some(guest.key), verbs::GENERATE, frame, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the call waits for its ask: {answer:?}");
    assert_eq!(vault.open_asks().len(), 1, "one ask: the call");
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty() && vault.open_asks().is_empty(), "no second ask, nothing refused: {refusals:?}");
    let receipts: Vec<Receipt> = rows_in_form(&mut vault, &Name::new("gate.receipt"));
    let applied = |verb: &Name| receipts.iter().filter(|stored| stored.verb == *verb && stored.end == ReceiptEnd::Applied).count();
    assert_eq!((applied(&verbs::GENERATE), applied(&verbs::ATTEMPT_FREE)), (1, 1), "the call and its one attempt went under the one yes: {receipts:?}");
}

/// The failover under a caller held first (c-gate-11's reading, MED 15 (a)): two offers, the first rate-limited. The
/// Owner's one yes carries the walk's second attempt, a second act of the same verb whose earlier act sent nothing
/// out itself, and its fill to the second filler: no second ask, one request at each filler, the call answered.
#[test]
fn a_failover_under_a_caller_held_first_is_asked_once_and_the_second_offer_serves_under_the_yes() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", serves)]);
    let guest = vault.let_in("guest-a", None);
    vault.give(Holder::person(guest.person), None, &[verbs::GENERATE, verbs::BIND, verbs::ATTEMPT_FREE], Reach::Vault);
    let turn = core_pack_api::rows::store::RowKey::new(pack_model_routing::kinds::FILL, postcard::to_allocvec(&home()).expect("plain data"));
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&chat()).expect("plain data"), binds: vec![turn], ..core_pack_api::ActInput::default() };
    let answer = vault.call(Some(guest.key), verbs::GENERATE, frame, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the call waits for its ask: {answer:?}");
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty() && vault.open_asks().is_empty(), "no second ask for the failover: {refusals:?}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 1), "one request at each filler");
    let receipts: Vec<Receipt> = rows_in_form(&mut vault, &Name::new("gate.receipt"));
    let applied = |verb: &Name| receipts.iter().filter(|stored| stored.verb == *verb && stored.end == ReceiptEnd::Applied).count();
    assert_eq!((applied(&verbs::GENERATE), applied(&verbs::ATTEMPT_FREE)), (1, 2), "the call and both attempts went under the one yes");
}

/// A caller that names the fill turn of a place where NONE STANDS YET (a place inside the catalogue's own, where no
/// walk ran): the ask holds the row as one not there, and a row not there covers no fill. The Owner's yes carries
/// the call, the bind and the attempt; the fill, bound to the turn the bind has put, asks a second time, and after
/// that yes the call is served with one request. The turn stands from then on: the next call there is asked once.
#[test]
fn a_caller_held_first_where_no_turn_stands_yet_is_asked_a_second_time_for_the_fill_and_the_next_call_there_is_asked_once() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let guest = vault.let_in("guest-a", None);
    vault.give(Holder::person(guest.person), None, &[verbs::GENERATE, verbs::BIND, verbs::ATTEMPT_FREE], Reach::Vault);
    // A facet of the world the catalogue stands at: a place inside it, with no catalogue row and no turn of its own.
    let facet = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("model-routing.tests"), &[b"a-facet"]);
    let inside = core_pack_api::rows::scope::Place { facet: core_pack_api::rows::scope::Axis::One(facet), ..home() };
    let turn = core_pack_api::rows::store::RowKey::new(pack_model_routing::kinds::FILL, postcard::to_allocvec(&inside).expect("plain data"));
    let frame = |text: &str| {
        let mut call = chat();
        call.params.insert("temperature".to_string(), text.to_string());
        core_pack_api::ActInput { args: postcard::to_allocvec(&call).expect("plain data"), binds: vec![turn.clone()], ..core_pack_api::ActInput::default() }
    };
    let answer = vault.call(Some(guest.key), verbs::GENERATE, frame("0"), inside);
    assert!(matches!(answer, CallAnswer::Held { .. }), "the call waits for its ask: {answer:?}");
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "nothing refused: {refusals:?}");
    assert_eq!((vault.open_asks().len(), requests_at(&mut vault, "filler-a")), (1, 0), "the fill asks a second time, and nothing was sent before its yes");
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty() && vault.open_asks().is_empty(), "served after the second yes: {refusals:?}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "one request in all");
    let answer = vault.call(Some(guest.key), verbs::GENERATE, frame("1"), inside);
    assert!(matches!(answer, CallAnswer::Held { .. }), "the next call waits for its ask: {answer:?}");
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty() && vault.open_asks().is_empty(), "the turn stands now: one ask, no second: {refusals:?}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 2, "the second call's one request");
}

/// A pack that calls the hub from a verb of its own, as a pack that asks a model does: `caller.ask` calls
/// `model.generate` with the call it was handed and hands back the hub's answer as it is.
mod caller {
    use super::verbs;
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use core_pack_api::rows::store::View;
    use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version};

    pub const ASK: Name = Name::new("caller.ask");
    const NOT_AT_HAND: Name = Name::new("caller.not_at_hand");

    pub struct Pack(Declaration);

    pub fn pack() -> (Declaration, Pack) {
        use pack_model_routing::forms::names as form;
        let mut d = Declaration::new(Name::new("caller"), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        let effect = Name::new("caller.asked");
        d.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
        d.verbs = vec![VerbDecl::write(ASK, form::CALL_ASKED, form::CALL_ANSWERED, REVERSIBLE_WORK, Undo::Unstated, &[effect])];
        d.grant_asked.powers = [ASK, verbs::GENERATE, verbs::BIND, verbs::ATTEMPT_FREE].into_iter().collect();
        d.words.error_words = vec![NOT_AT_HAND];
        (d.clone(), Pack(d))
    }

    impl CompiledBody for Pack {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
            let frame: ActInput = postcard::from_bytes(input).expect("the frame the Gate hands");
            let inner = ActInput { args: frame.args, binds: frame.binds, ..ActInput::default() };
            match core.call_verb(&verbs::GENERATE, &inner.encode()) {
                InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::DoneNotAtHand(why) => Err(Refusal::new(NOT_AT_HAND, format!("model.generate was done before and its answer is not at hand ({why:?})"))),
                InnerCall::Refused(refusal) => Err(refusal),
            }
        }

        fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }
}

/// MR13B-1, the hub's half, at the depth a pack calls the hub at: a guest's call of a caller pack's verb is held
/// first; its `model.generate` is held second; the attempt's fill, bound to the turn the bind puts at a place where
/// none stood, is held third. The third yes sends the one request; the fill's answer reaches the attempt, the walk
/// that runs again takes the attempt's kept answer, and the caller's verb is served: nothing refused, nothing sent
/// twice, each act applied once. (Tagging's chain loses that answer only where the Gate withholds the attempt's
/// kept answer: MR13C-1 in CORE-CHANGE-REQUESTS.md.)
#[test]
fn a_callers_verb_held_first_at_the_depth_a_pack_calls_is_served_after_the_last_yes_by_one_request() {
    let filler = offered("filler-a", serves);
    let (filler_declaration, filler_body) = filler_of(&filler);
    let (caller_declaration, caller_body) = caller::pack();
    let build = proofs_host::Build::default().with_pack(pack_model_routing::declaration(), pack_model_routing::body()).with_pack(filler_declaration.clone(), filler_body).with_pack(caller_declaration.clone(), caller_body);
    let mut vault = proofs_host::Vault::open(build);
    for declaration in [pack_model_routing::declaration(), filler_declaration, caller_declaration] {
        vault.install(&declaration);
    }
    catalogue_at(&mut vault, &[filler], home());
    let guest = vault.let_in("guest-a", None);
    vault.give(Holder::person(guest.person), None, &[caller::ASK, verbs::GENERATE, verbs::BIND, verbs::ATTEMPT_FREE], Reach::Vault);
    let facet = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("model-routing.tests"), &[b"a-facet"]);
    let inside = core_pack_api::rows::scope::Place { facet: core_pack_api::rows::scope::Axis::One(facet), ..home() };
    let turn = core_pack_api::rows::store::RowKey::new(pack_model_routing::kinds::FILL, postcard::to_allocvec(&inside).expect("plain data"));
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&chat()).expect("plain data"), binds: vec![turn], ..core_pack_api::ActInput::default() };
    let answer = vault.call(Some(guest.key), caller::ASK, frame, inside);
    assert!(matches!(answer, CallAnswer::Held { .. }), "the caller's verb waits for its ask: {answer:?}");
    for (yes, waits) in [(1, &caller::ASK), (2, &verbs::GENERATE)] {
        vault.answer_the_one_open_ask();
        let (ticked, refusals) = vault.ticks_and_refusals(8);
        assert!(refusals.is_empty() && ticked.iter().any(|receipt| receipt.verb == *waits && receipt.end == ReceiptEnd::Held), "yes {yes}: {waits} waits on the next ask, nothing refused: {refusals:?}");
        assert_eq!((vault.open_asks().len(), requests_at(&mut vault, "filler-a")), (1, 0), "yes {yes}: one ask stands and nothing was sent");
    }
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty() && vault.open_asks().is_empty(), "the answer of the one request reaches the caller's verb: {refusals:?}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "one request in all");
    let receipts: Vec<Receipt> = rows_in_form(&mut vault, &Name::new("gate.receipt"));
    let applied = |verb: &Name| receipts.iter().filter(|stored| stored.verb == *verb && stored.end == ReceiptEnd::Applied).count();
    assert_eq!((applied(&caller::ASK), applied(&verbs::GENERATE), applied(&verbs::ATTEMPT_FREE)), (1, 1, 1), "the caller's verb, the call and its one attempt applied once each");
}
