use crate::body::{endpoints, leaves_to, may_attempt, request, situation};
use crate::forms::*;
use crate::{outside::*, verbs, words, PACK, ROLE};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
use core_pack_api::{
    ActInput, Answer, AnswerNotAtHand, BoundEnvelope, CompiledBody, CoreCalls, HeldAct,
    InnerCall, PortAnswer, PortCall,
};
use proofs_host::{decode, frame, models::{Rows, call_of_a_person, encode, id}};
use std::cell::RefCell;
use std::collections::VecDeque;

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.4.0 86b35fd9b2a76de04c3c23088d15c7bd2b3ddd54df023bffc32668f0b3848fb5");
}

fn offers() -> OffersShown {
    let able = |slug: &str, locality| OfferAble {
        offer: slug.into(), model: "m".into(), provider: "p".into(), locality, paid: PaidBy::Free,
    };
    let passed = |slug: &str, why| PassedOver { offer: slug.into(), why };
    OffersShown {
        role: ROLE.into(),
        able: vec![
            able("here", Locality::OnDevice),
            able("ours", Locality::OwnServer),
            able("offer-a", Locality::ThirdParty),
        ],
        unable: vec![
            passed("marked", Unable::OutsideAgent),
            passed("paid", Unable::PaidNotCarried),
            passed("resting", Unable::Retired),
        ],
    }
}

#[test]
fn only_bound_offers_can_be_attempted() {
    let shown = offers();
    assert_eq!(encode(&Unable::OutsideAgent), [10]);
    for slug in ["offer-a", "marked", "resting"] {
        assert_eq!(may_attempt(&shown, slug), Ok(()));
    }
    assert_eq!(may_attempt(&shown, "paid"), Err(Name::new("model.paid_not_carried")));
    for slug in ["offer-b", "offer", "offer-a ", "OFFER-A", ""] {
        assert_eq!(may_attempt(&shown, slug), Err(words::SLUG_NOT_BOUND), "{slug:?}");
    }
    let seen = endpoints(shown);
    let summary: Vec<_> = seen.endpoints.iter().map(|e| (e.slug.as_str(), e.ready, e.why_not.clone())).collect();
    assert_eq!(summary, [
        ("here", true, None), ("ours", true, None), ("offer-a", true, None),
        ("marked", true, Some(Unable::OutsideAgent)), ("paid", false, Some(Unable::PaidNotCarried)),
        ("resting", false, Some(Unable::Retired)),
    ]);
}

#[test]
fn the_ports_answers_are_agent_dispatchs_forms_byte_for_byte() {
    assert_eq!(encode(&SeatDescribed { outside: true }), [1]);
    assert_eq!(encode(&SeatNoted { taken: false }), [0]);
    let failed = SeatEnded { end: SeatEnd::Failed { word: Name::new("a.b") }, undone: vec![], streams: vec![] };
    assert_eq!(encode(&failed), [3, 3, b'a', b'.', b'b', 0, 0]);
    let stream = StreamLeft { label: Name::new("a.b"), bytes: vec![9], used_a_secret: true };
    let ended = SeatEnded { end: SeatEnd::Ended, undone: vec![], streams: vec![stream] };
    assert_eq!(encode(&ended), [0, 0, 1, 3, b'a', b'.', b'b', 1, 9, 1]);
}

fn definition(instructions: &str, slug: &str) -> Definition {
    Definition {
        name: "helper".into(), instructions: instructions.into(), models: vec![slug.into()],
        seat: Some(PACK), ..Default::default()
    }
}

fn run() -> SeatRun {
    SeatRun {
        run: RunRef::OfAgent { agent: id("agent"), n: 1 },
        id: id("try"), agent: id("agent"), landed: 1, wakes: vec![], line: None,
        recipe: None, wrap_at: None, child: None, left: None,
        facet_id: None, model_slot: None,
    }
}

fn child() -> SeatRun {
    let start = ChildStart {
        definition: id("helper"), version: 1, need: Name::new("review.code"),
        prompt: RowKey::new(Name::new("chat.message"), vec![1]), narrowing: None, parent: None,
    };
    SeatRun {
        run: RunRef::Child { asker: id("asker"), child: id("child") },
        id: id("child"), landed: 0, child: Some(start), ..run()
    }
}

// Replay and holds cannot be forced by calling the seat through the dispatcher.
struct Script {
    replies: RefCell<VecDeque<(Name, InnerCall)>>,
    sent: RefCell<Option<AttemptAsked>>,
}

impl CoreCalls for Script {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let (expected, reply) = self.replies.borrow_mut().pop_front().expect("unexpected extra call");
        assert_eq!(verb, &expected);
        let frame: ActInput = decode(input);
        assert!(frame.amount.is_none());
        if verb == &AGENTDEF_RESOLVE {
            assert_eq!(frame.args, encode(&ResolveInput::Run { child: id("child") }));
        }
        if verb == &MODEL_ATTEMPT_FREE_UNKEPT {
            assert!(self.sent.replace(Some(decode(&frame.args))).is_none());
        }
        reply
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> { panic!("staged a blob") }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        panic!("read a blob")
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> { None }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer { panic!("called a port") }
    fn memory(&self) -> &dyn MemoryCalls { panic!("read memory") }
}

fn refused(word: Name) -> InnerCall {
    InnerCall::Refused(Refusal::new(word, "not for the caller"))
}

fn invoke(
    resolve: Option<InnerCall>,
    attempt: Option<InnerCall>,
) -> (Result<Answer, Refusal>, Option<AttemptAsked>) {
    let place = Place::whole_world(id("world"));
    let mut replies = VecDeque::new();
    let run = if resolve.is_some() {
        child()
    } else {
        let seat = SeatOf { definition: id("helper"), version: 1, on: true, retired: false, seat: PACK };
        replies.push_back((AGENTDEF_SEAT_OF, InnerCall::Done(encode(&seat))));
        run()
    };
    let seen = DefinitionSeen {
        made: VersionRef { definition: id("helper"), version: 1 },
        version_id: id("version"), newest: 1, on: true, retired: false, forked_from: None,
        place, saved_at: Moment(0), saved_by: id("person"), fields: definition("saved", "offer-a"),
    };
    replies.push_back((AGENTDEF_GET, InnerCall::Done(encode(&seen))));
    replies.push_back((MODEL_OFFERS, InnerCall::Done(encode(&offers()))));
    if let Some(resolve) = resolve {
        replies.push_back((AGENTDEF_RESOLVE, resolve));
    }
    if let Some(attempt) = attempt {
        replies.push_back((MODEL_ATTEMPT_FREE_UNKEPT, attempt));
    }
    let core = Script { replies: replies.into(), sent: RefCell::default() };
    let cx = call_of_a_person(place, 1, Default::default());
    let answer = crate::body().call(&verbs::SEAT_RUN, &cx, &Rows::default(), &frame(encode(&run)), &core);
    assert!(core.replies.into_inner().is_empty());
    (answer, core.sent.into_inner())
}

#[track_caller]
fn failed(attempt: InnerCall, word: Name, receipt: Option<Name>) {
    let answer = invoke(None, Some(attempt)).0.unwrap();
    assert_eq!(answer.ends_in, receipt);
    let ended: SeatEnded = decode(&answer.output);
    assert_eq!(ended, SeatEnded { end: SeatEnd::Failed { word }, undone: vec![], streams: vec![] });
}

#[test]
fn on_a_hand_written_core_a_repeated_try_whose_attempt_is_not_at_hand_sends_nothing_again() {
    for why in [AnswerNotAtHand::NotKept, AnswerNotAtHand::Withheld] {
        failed(InnerCall::DoneNotAtHand(why), words::ANSWER_NOT_AT_HAND, Some(words::END_NOT_KNOWN));
    }
}

#[test]
fn on_a_hand_written_core_an_attempt_not_confirmed_is_not_tried_again_and_never_ends_as_nothing_sent() {
    let timeout = Name::new("model.failure.timeout");
    failed(refused(MODEL_NOT_CONFIRMED), MODEL_NOT_CONFIRMED, Some(words::END_NOT_KNOWN));
    failed(refused(timeout.clone()), timeout, None);
}

fn endpoint_failure(class: FailureClass, receipt: Option<Name>) {
    let answer = SlotAnswer::Failed(Failure { detail: "provider detail".into(), ..Failure::of(class) });
    let reply = AttemptAnswered {
        answer, model: "m".into(), locality: Locality::ThirdParty, cost: None, attempt: id("attempt"),
    };
    failed(InnerCall::Done(encode(&reply)), class.word(), receipt);
}

#[test]
fn a_cut_after_send_failure_ends_with_the_end_not_known_receipt_word() {
    for class in [FailureClass::CutAfterSend, FailureClass::Timeout] {
        endpoint_failure(class, Some(words::END_NOT_KNOWN));
    }
}

#[test]
fn a_server_error_failure_ends_with_the_refused_by_endpoint_receipt_word() {
    use FailureClass::*;
    for class in [ServerError, RateLimited, QuotaSpent, Auth, SeatSignedOut, Empty, ContextExceeded, ContentFiltered] {
        endpoint_failure(class, Some(words::REFUSED_BY_ENDPOINT));
    }
}

#[test]
fn pre_send_errors_return_no_provider_receipt() {
    use FailureClass::*;
    for class in [NotSent, RouteRefused, Unsupported, InvalidRequest] {
        endpoint_failure(class, None);
    }
}

#[test]
fn a_try_whose_attempt_was_held_for_an_ask_ends_refused_and_sends_nothing_again() {
    let held = InnerCall::Held(HeldAct(id("held attempt")));
    let refusal = invoke(None, Some(held)).0.unwrap_err();
    assert_eq!(refusal.word, words::CALL_HELD_FOR_AN_ASK);
}

#[test]
fn forked_instructions_do_not_change_the_authorized_endpoint() {
    let resolved = Resolved {
        kind: "function".into(), chain: vec![VersionRef { definition: id("base"), version: 3 }],
        fields: definition("rendered", "another-offer"), entries: vec![], delta: None, from_child: None,
    };
    let with_view = encode(&(IN_CONTEXT, &resolved, (Name::new("board.turn"), 0_u8, 0_u8)));
    for (resolve, text) in [
        (None, "saved"),
        (Some(InnerCall::Done(vec![0])), "saved"),
        (Some(refused(NO_SUCH_VERB)), "saved"),
        (Some(InnerCall::Done(encode(&Some(resolved)))), "rendered"),
        (Some(InnerCall::Done(with_view)), "rendered"),
    ] {
        let (answer, sent) = invoke(resolve, Some(refused(Name::new("model.offer_cooling"))));
        answer.unwrap();
        let sent = sent.unwrap();
        assert_eq!(sent.offer, "offer-a");
        let mut parts = sent.call.messages.iter().flat_map(|m| &m.parts);
        assert_eq!(parts.next(), Some(&Part::Text { text: text.into(), signature: None }));
        assert!(parts.all(|p| matches!(p, Part::Text { .. })));
    }
    let word = Name::new("agentdef.no_such_definition");
    let (answer, sent) = invoke(Some(refused(word.clone())), None);
    assert!(sent.is_none());
    assert_eq!(decode::<SeatEnded>(&answer.unwrap().output).end, SeatEnd::Failed { word });
}

#[test]
fn a_kit_is_the_second_system_part_and_its_situation_is_the_names_of_the_try() {
    let mut run = child();
    run.wakes.push(WakeCarried {
        wake: id("wake"), class: MessageClass::Steer, caused_by: id("person"),
        cause: Cause { kind: Name::new("chat.message"), row: RowKey::new(Name::new("chat.message"), vec![0xab, 0x01]) },
    });
    let definition = definition("be brief", "offer-a");
    let system = |text: &str| Message {
        role: Role::System, parts: vec![Part::Text { text: text.into(), signature: None }],
    };
    let messages = request(&definition, &run, Some("PERSONA\na fact"));
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[..2], [system("be brief"), system("PERSONA\na fact")]);
    assert_eq!(messages[2].role, Role::User);
    assert_eq!(request(&definition, &run, Some("")), request(&definition, &run, None));
    assert_eq!(situation(&run), "review.code chat.message");
    let shown = offers();
    let destinations = ["here", "ours", "offer-a", "not shown"].map(|slug| leaves_to(&shown, slug));
    assert_eq!(destinations, [LeavesTo::Home, LeavesTo::OwnMachines, LeavesTo::Hosted, LeavesTo::Hosted]);
}
