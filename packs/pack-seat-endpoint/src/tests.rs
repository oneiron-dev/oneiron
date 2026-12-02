//! The pure parts, and the forms spelt again from the names files compared byte for byte: with model-routing's own
//! types (a dev-dependency) and, for agent-dispatch's port, with the bytes its names file's form gives.

use crate::body::{may_attempt, request};
use crate::forms::*;
use crate::words;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use pack_model_routing::forms as mr;
use std::collections::BTreeMap;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("seatendpoint.tests"), &[text.as_bytes()])
}

fn same_bytes<A: serde::Serialize, B: serde::Serialize + serde::de::DeserializeOwned>(theirs: &A) -> B {
    let bytes = postcard::to_allocvec(theirs).expect("plain data");
    let mine: B = postcard::from_bytes(&bytes).expect("reads as the spelt form");
    assert_eq!(postcard::to_allocvec(&mine).expect("plain data"), bytes, "byte for byte");
    mine
}

#[test]
fn the_attempt_this_seat_asks_is_model_routings_attempt_asked_byte_for_byte() {
    let theirs = mr::AttemptAsked {
        offer: "offer-a".to_string(),
        kind: mr::CallKind::Generate,
        call: mr::CallAsked { bind: mr::Bind::Role("seat_endpoint".to_string()), messages: vec![mr::Message { role: mr::Role::User, parts: vec![mr::Part::Text { text: "t".to_string(), signature: None }] }], tools: Vec::new(), params: BTreeMap::new(), schema: None, deadline: Some(Moment(7)), nobody_waits: false, voice: None },
        ends_when_held: false,
    };
    let _: AttemptAsked = same_bytes(&theirs);
}

#[test]
fn every_answer_of_an_attempt_reads_as_model_routing_wrote_it() {
    let parts = vec![
        mr::Part::Text { text: "a".to_string(), signature: Some("s".to_string()) },
        mr::Part::Reasoning { text: "r".to_string(), signature: None, kind: mr::ReasoningKind::Encrypted, data: Some("d".to_string()) },
        mr::Part::ToolCall { call_id: "c".to_string(), name: "tasks.delete".to_string(), input: "{}".to_string(), signature: None },
        mr::Part::ToolResult { call_id: "c".to_string(), output: "{}".to_string(), is_error: true },
        mr::Part::Image { media_type: "image/png".to_string(), image: mr::ImageContent::Url { url: "https://example.com/i".to_string() } },
        mr::Part::Audio { media_type: "audio/wav".to_string(), data: "AA==".to_string() },
        mr::Part::Vector { values: vec![0.5] },
        mr::Part::Score { index: 1, score: 0.25 },
        mr::Part::ImageMask { media_type: "image/png".to_string(), image: mr::ImageContent::Base64 { data: "AA==".to_string() } },
    ];
    let usage = mr::Usage { input: mr::InputUsage { total: 3, cache_read: 1, cache_write: 0 }, output: mr::OutputUsage { total: 2, text: 1, reasoning: 1 } };
    let terminal = mr::Terminal { finish: mr::Finish::Other { name: "provider:x".to_string() }, usage: Some(usage), model_answered: Some("m".to_string()), partial: Some(mr::Failure::of(mr::FailureClass::Timeout)) };
    let served = mr::AttemptAnswered { answer: mr::SlotAnswer::Served { parts, terminal }, model: "m".to_string(), locality: mr::Locality::ThirdParty, cost: None, attempt: id("attempt") };
    let _: AttemptAnswered = same_bytes(&served);
    let failed = mr::AttemptAnswered { answer: mr::SlotAnswer::Failed(mr::Failure { retry_after_secs: Some(3), resets_at: vec![9], spent: Some(mr::SpentKind::Credit), detail: "d".to_string(), class: mr::FailureClass::QuotaSpent }), ..served };
    let _: AttemptAnswered = same_bytes(&failed);
}

#[test]
fn every_failure_class_gives_model_routings_own_word() {
    for class in mr::FailureClass::ALL {
        let mine: FailureClass = same_bytes(&class);
        assert_eq!(mine.word(), class.word());
    }
}

#[test]
fn the_offers_shown_read_as_model_routing_wrote_them() {
    let unable = [
        mr::Unable::NotInCatalogue, mr::Unable::KindNotServed, mr::Unable::Cooling { until: Moment(5), why: mr::CooldownWhy::Recovered }, mr::Unable::NotReadyHere,
        mr::Unable::OutsideCallersModels, mr::Unable::Retired, mr::Unable::Unpaid, mr::Unable::Failed(mr::FailureClass::CutAfterSend), mr::Unable::PaidNotCarried, mr::Unable::AnswerKept,
    ];
    let shown = mr::OffersShown {
        role: "seat_endpoint".to_string(),
        able: vec![mr::OfferAble { offer: "a".to_string(), model: "m".to_string(), provider: "p".to_string(), locality: mr::Locality::OnDevice, paid: mr::PaidBy::Plan }],
        unable: unable.into_iter().map(|why| mr::PassedOver { offer: "b".to_string(), why }).collect(),
    };
    let _: OffersShown = same_bytes(&shown);
    let _: OffersAsked = same_bytes(&mr::OffersAsked { bind: mr::Bind::Purpose("p".to_string()), kind: mr::CallKind::Image });
}

// NAMES[agent-dispatch]: the port's forms as its names file writes them, byte for byte (postcard: a bool is one byte,
// a variant its number, a name its length and bytes, an empty list one zero byte).
#[test]
fn the_ports_answers_are_agent_dispatchs_forms_byte_for_byte() {
    assert_eq!(postcard::to_allocvec(&SeatDescribed { outside: true }).unwrap(), vec![1]);
    assert_eq!(postcard::to_allocvec(&SeatNoted { taken: false }).unwrap(), vec![0]);
    let ended = SeatEnded { end: SeatEnd::Failed { word: Name::new("a.b") }, undone: Vec::new(), streams: Vec::new() };
    assert_eq!(postcard::to_allocvec(&ended).unwrap(), vec![3, 3, b'a', b'.', b'b', 0, 0]);
    let ended = SeatEnded { end: SeatEnd::Ended, undone: Vec::new(), streams: vec![StreamLeft { label: Name::new("a.b"), bytes: vec![9], used_a_secret: true }] };
    assert_eq!(postcard::to_allocvec(&ended).unwrap(), vec![0, 0, 1, 3, b'a', b'.', b'b', 1, 9, 1]);
}

#[test]
fn a_run_request_reads_field_by_field_in_the_order_of_agent_dispatchs_names() {
    let run = SeatRun { run: RunRef::Child { asker: id("asker"), child: id("child") }, id: id("try"), agent: id("agent"), number: 2, wakes: Vec::new(), line: None, recipe: None, wrap_at: Some(Moment(1)), child: None, left: Some(vec![4]) };
    let bytes = postcard::to_allocvec(&run).unwrap();
    let mut expected = vec![1];
    for part in [id("asker"), id("child"), id("try"), id("agent")] {
        expected.extend(postcard::to_allocvec(&part).unwrap());
    }
    expected.extend([2, 0, 0, 0, 1, 1, 0, 1, 1, 4]);
    assert_eq!(bytes, expected);
}

#[test]
fn a_slug_goes_to_an_attempt_only_when_the_role_binds_it_and_model_routing_can_carry_it() {
    let able = |offer: &str| OfferAble { offer: offer.to_string(), model: "m".to_string(), provider: "p".to_string(), locality: Locality::ThirdParty, paid: PaidBy::Free };
    let passed = |offer: &str, why: Unable| PassedOver { offer: offer.to_string(), why };
    let shown = OffersShown { role: "seat_endpoint".to_string(), able: vec![able("offer-a")], unable: vec![passed("offer-paid", Unable::PaidNotCarried), passed("offer-resting", Unable::Retired)] };
    assert_eq!(may_attempt(&shown, "offer-a"), Ok(()));
    assert_eq!(may_attempt(&shown, "offer-resting"), Ok(()), "model-routing's attempt says why with its own word");
    assert_eq!(may_attempt(&shown, "offer-paid"), Err(Name::new("model.paid_not_carried")));
    // Not passed on: a slug the role does not bind, a prefix of one, and a near name.
    for slug in ["offer-b", "offer", "offer-a ", "OFFER-A", ""] {
        assert_eq!(may_attempt(&shown, slug), Err(words::SLUG_NOT_BOUND), "{slug:?}");
    }
}

#[test]
fn a_request_carries_the_instructions_and_the_wakes_by_reference_only() {
    let definition = Definition { name: String::new(), description: String::new(), instructions: "be brief".to_string(), skills: Vec::new(), connectors: Vec::new(), models: Vec::new(), voice: None, persona_hole: None, seat: None, bound: Bound { verbs: Vec::new(), places: Vec::new(), propose_only: false }, dials: Vec::new() };
    let wake = WakeCarried { wake: id("wake"), cause: Cause { kind: Name::new("chat.message"), row: RowKey::new(Name::new("chat.message"), vec![0xab, 0x01]) }, class: MessageClass::Steer, caused_by: id("person") };
    let run = SeatRun { run: RunRef::OfAgent { agent: id("agent"), n: 1 }, id: id("try"), agent: id("agent"), number: 1, wakes: vec![wake], line: None, recipe: None, wrap_at: None, child: None, left: None };
    let messages = request(&definition, &run);
    assert_eq!(messages[0], Message { role: Role::System, parts: vec![Part::Text { text: "be brief".to_string(), signature: None }] });
    let expected = format!("[{{\"wake\":\"{}\",\"kind\":\"chat.message\",\"row\":\"chat.message/ab01\",\"class\":\"steer\"}}]", id("wake").to_hex());
    assert_eq!(messages[1], Message { role: Role::User, parts: vec![Part::Text { text: expected, signature: None }] });
}

/// The core as a try's repeat meets it: the definition and the offers read, and the attempt done before, its answer
/// not kept (`DoneNotAtHand(NotKept)`). It counts the calls of each verb.
struct RepeatedTry {
    calls: std::cell::RefCell<Vec<Name>>,
}

impl core_pack_api::CoreCalls for RepeatedTry {
    fn call_verb(&self, verb: &Name, _input: &[u8]) -> core_pack_api::InnerCall {
        self.calls.borrow_mut().push(verb.clone());
        let bytes = if verb == &crate::outside::AGENTDEF_GET {
            let mut fields = Definition { name: String::new(), description: String::new(), instructions: String::new(), skills: Vec::new(), connectors: Vec::new(), models: vec!["offer-a".to_string()], voice: None, persona_hole: None, seat: Some(crate::PACK), bound: Bound { verbs: Vec::new(), places: Vec::new(), propose_only: false }, dials: Vec::new() };
            fields.instructions.push_str("answer");
            let place = core_pack_api::rows::scope::Place::whole_world(id("world"));
            postcard::to_allocvec(&DefinitionSeen { made: VersionRef { definition: id("agent"), version: 1 }, version_id: id("v"), newest: 1, on: true, retired: false, forked_from: None, place, saved_at: Moment(0), saved_by: id("p"), fields }).unwrap()
        } else if verb == &crate::outside::MODEL_OFFERS {
            postcard::to_allocvec(&OffersShown { role: "seat_endpoint".to_string(), able: vec![OfferAble { offer: "offer-a".to_string(), model: "m".to_string(), provider: "p".to_string(), locality: Locality::ThirdParty, paid: PaidBy::Free }], unable: Vec::new() }).unwrap()
        } else {
            return core_pack_api::InnerCall::DoneNotAtHand(core_pack_api::AnswerNotAtHand::NotKept);
        };
        core_pack_api::InnerCall::Done(bytes)
    }
    fn stage_blob(&self, _: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, core_pack_api::base::register::Refusal> {
        panic!("a try stages no bytes")
    }
    fn read_blob(&self, _: &dyn core_pack_api::rows::store::View, _: &RowKey, _: &core_pack_api::rows::store::BlobHash, _: core_pack_api::rows::store::ByteRange) -> Result<Vec<u8>, core_pack_api::base::register::Refusal> {
        panic!("a try reads no bytes")
    }
    fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
        None
    }
    fn call_port(&self, _: &core_pack_api::PortCall, _: &[u8], _: Option<&core_pack_api::BoundEnvelope>) -> core_pack_api::PortAnswer {
        panic!("a try calls no port")
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        panic!("a try reads nothing of Memory")
    }
}

// A UNIT TEST on a hand-written core (no way through the Gate repeats one call): sentence 3, the seat's side of a
// repeat: when the attempt was done before and its answer is not kept, the entry
// ends with its declared word and calls nothing again (the attempt verb once, no second attempt, no other verb).
#[test]
fn on_a_hand_written_core_a_repeated_try_whose_attempt_is_not_at_hand_sends_nothing_again() {
    let core = RepeatedTry { calls: Default::default() };
    let run = SeatRun { run: RunRef::OfAgent { agent: id("agent"), n: 1 }, id: id("try"), agent: id("agent"), number: 1, wakes: Vec::new(), line: None, recipe: None, wrap_at: None, child: None, left: None };
    let answer = crate::body().run(&core, &postcard::to_allocvec(&run).unwrap()).expect("an answer");
    let ended: SeatEnded = postcard::from_bytes(&answer.output).unwrap();
    assert_eq!(ended, SeatEnded { end: SeatEnd::Failed { word: words::ANSWER_NOT_AT_HAND }, undone: Vec::new(), streams: Vec::new() });
    assert_eq!(*core.calls.borrow(), vec![crate::outside::AGENTDEF_GET, crate::outside::MODEL_OFFERS, crate::outside::MODEL_ATTEMPT_FREE_UNKEPT]);
}
