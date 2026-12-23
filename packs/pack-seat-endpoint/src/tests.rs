//! The pure parts, and the forms this seat reads and writes held byte for byte: against model-routing's and `persona`'s
//! own types (dev-dependencies; the kit is spelt again here) and, for agent-dispatch's port, against its bytes.

use crate::body::{endpoints, leaves_to, may_attempt, request, situation};
use crate::forms::*;
use crate::words;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use pack_model_routing::forms as mr;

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
fn every_failure_class_gives_model_routings_own_word() {
    for class in mr::FailureClass::ALL {
        let mine: FailureClass = same_bytes(&class);
        assert_eq!(mine.word(), class.word());
    }
}

// The hub's answer that names a marked offer passed over (`Unable::OutsideAgent`, byte 10) reads in the seat's copy, the
// able offer is still found, and the marked one, which an attempt that names it is served by, is ready for the seat.
#[test]
fn an_answer_that_names_a_marked_offer_passed_over_reads_and_the_able_offer_is_still_found() {
    let theirs = mr::OffersShown {
        role: "seat_endpoint".to_string(),
        able: vec![mr::OfferAble { offer: "offer-a".to_string(), model: "m".to_string(), provider: "p".to_string(), locality: mr::Locality::ThirdParty, paid: mr::PaidBy::Free }],
        unable: vec![mr::PassedOver { offer: "offer-marked".to_string(), why: mr::Unable::OutsideAgent }],
    };
    let shown: OffersShown = same_bytes(&theirs);
    assert_eq!(postcard::to_allocvec(&Unable::OutsideAgent).unwrap(), vec![10], "the eleventh variant");
    assert_eq!(may_attempt(&shown, "offer-a"), Ok(()));
    assert_eq!(may_attempt(&shown, "offer-marked"), Ok(()));
    let seen = endpoints(shown);
    assert_eq!(seen.endpoints.iter().map(|e| (e.slug.as_str(), e.ready, e.why_not.clone())).collect::<Vec<_>>(), vec![("offer-a", true, None), ("offer-marked", true, Some(Unable::OutsideAgent))]);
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

/// A core written by hand: the definition and the offers read, and the attempt answering as `attempt` gives. It counts
/// the calls of each verb.
struct RepeatedTry {
    calls: std::cell::RefCell<Vec<Name>>,
    attempt: fn() -> core_pack_api::InnerCall,
}

fn not_kept() -> core_pack_api::InnerCall {
    core_pack_api::InnerCall::DoneNotAtHand(core_pack_api::AnswerNotAtHand::NotKept)
}

fn refused(word: &'static str) -> core_pack_api::InnerCall {
    core_pack_api::InnerCall::Refused(core_pack_api::base::register::Refusal::new(Name::new(word), "the hub's text"))
}

fn not_confirmed() -> core_pack_api::InnerCall {
    refused("model.not_confirmed")
}

fn past_the_deadline_at_the_first_run() -> core_pack_api::InnerCall {
    refused("model.failure.timeout")
}

/// One try on the hand-written core, as the entry answers it: a done answer or a refusal, and the verbs called.
fn run_on(attempt: fn() -> core_pack_api::InnerCall) -> (Result<core_pack_api::Answer, core_pack_api::base::register::Refusal>, Vec<Name>) {
    let core = RepeatedTry { calls: Default::default(), attempt };
    let run = SeatRun {
        run: RunRef::OfAgent {
            agent: id("agent"),
            n: 1,
        },
        id: id("try"),
        agent: id("agent"),
        landed: 1,
        wakes: Vec::new(),
        line: None,
        recipe: None,
        wrap_at: None,
        child: None,
        left: None,
    };
    let answer = crate::body().run(&core, core_pack_api::rows::scope::Place::whole_world(id("world")), &postcard::to_allocvec(&run).unwrap());
    (answer, core.calls.into_inner())
}

/// One try on the hand-written core: the port's answer, the word its receipt ends in, and the verbs called.
fn try_on(attempt: fn() -> core_pack_api::InnerCall) -> (SeatEnded, Option<Name>, Vec<Name>) {
    let (answer, calls) = run_on(attempt);
    let answer = answer.expect("an answer");
    (postcard::from_bytes(&answer.output).unwrap(), answer.ends_in, calls)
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
            return (self.attempt)();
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
// repeat: when the attempt was done before and its answer is not kept, the entry ends with its declared word, its
// receipt says the end is not known (a request may have left), and it calls nothing again.
#[test]
fn on_a_hand_written_core_a_repeated_try_whose_attempt_is_not_at_hand_sends_nothing_again() {
    let (ended, receipt, calls) = try_on(not_kept);
    assert_eq!(ended, SeatEnded { end: SeatEnd::Failed { word: words::ANSWER_NOT_AT_HAND }, undone: Vec::new(), streams: Vec::new() });
    assert_eq!(receipt, Some(words::END_NOT_KNOWN), "never a word that says nothing was sent");
    assert_eq!(calls, vec![crate::outside::AGENTDEF_GET, crate::outside::MODEL_OFFERS, crate::outside::MODEL_ATTEMPT_FREE_UNKEPT]);
}

// A UNIT TEST on a hand-written core (the seat never waits on a held call, so the hub's `model.not_confirmed`, said on
// a run again, cannot reach it through the Gate): the seat hands the hub's word on as it is, never tries again on its
// own (one attempt), and its receipt says the end is not known; the deadline's word at a first run, said before any
// send, ends with no receipt word.
#[test]
fn on_a_hand_written_core_an_attempt_not_confirmed_is_not_tried_again_and_never_ends_as_nothing_sent() {
    let (ended, receipt, calls) = try_on(not_confirmed);
    assert_eq!(ended.end, SeatEnd::Failed { word: Name::new("model.not_confirmed") });
    assert_eq!(receipt, Some(words::END_NOT_KNOWN));
    assert_eq!(calls.iter().filter(|verb| *verb == &crate::outside::MODEL_ATTEMPT_FREE_UNKEPT).count(), 1, "one attempt: {calls:?}");
    let (ended, receipt, _) = try_on(past_the_deadline_at_the_first_run);
    assert_eq!(ended.end, SeatEnd::Failed { word: Name::new("model.failure.timeout") });
    assert_eq!(receipt, None);
}

fn failed_answer(class: FailureClass) -> core_pack_api::InnerCall {
    let answered = AttemptAnswered { answer: SlotAnswer::Failed(Failure { detail: "provider detail".into(), ..Failure::of(class) }), model: "m".into(), locality: Locality::ThirdParty, cost: None, attempt: id("attempt") };
    core_pack_api::InnerCall::Done(postcard::to_allocvec(&answered).unwrap())
}

fn cut_after_send() -> core_pack_api::InnerCall {
    failed_answer(FailureClass::CutAfterSend)
}

fn server_error() -> core_pack_api::InnerCall {
    failed_answer(FailureClass::ServerError)
}

fn held_attempt() -> core_pack_api::InnerCall {
    core_pack_api::InnerCall::Held(core_pack_api::HeldAct(id("held attempt")))
}

// Loss guarded: a cut after the send reads as nothing sent and is paid for twice.
#[test]
fn a_cut_after_send_failure_ends_with_the_end_not_known_receipt_word() {
    let (ended, receipt, calls) = try_on(cut_after_send);
    assert_eq!(ended, SeatEnded { end: SeatEnd::Failed { word: FailureClass::CutAfterSend.word() }, undone: Vec::new(), streams: Vec::new() }, "no provider text is handed on");
    assert_eq!(receipt, Some(words::END_NOT_KNOWN), "the end is not known, never nothing sent");
    assert_eq!(calls.iter().filter(|verb| *verb == &crate::outside::MODEL_ATTEMPT_FREE_UNKEPT).count(), 1, "one attempt: {calls:?}");
}

// Loss guarded: an endpoint refusal reads as nothing sent and is paid for again.
#[test]
fn a_server_error_failure_ends_with_the_refused_by_endpoint_receipt_word() {
    let (ended, receipt, calls) = try_on(server_error);
    assert_eq!(ended, SeatEnded { end: SeatEnd::Failed { word: FailureClass::ServerError.word() }, undone: Vec::new(), streams: Vec::new() }, "no provider text is handed on");
    assert_eq!(receipt, Some(words::REFUSED_BY_ENDPOINT), "the endpoint refused a reached request");
    assert_eq!(calls.iter().filter(|verb| *verb == &crate::outside::MODEL_ATTEMPT_FREE_UNKEPT).count(), 1, "one attempt: {calls:?}");
}

// Loss guarded: a held attempt survives its ended try and sends when a later yes answers it.
#[test]
fn a_try_whose_attempt_was_held_for_an_ask_ends_refused_and_sends_nothing_again() {
    let (answer, calls) = run_on(held_attempt);
    let refusal = answer.expect_err("the entry ends refused, not done with a failed word");
    assert_eq!(refusal.word, words::CALL_HELD_FOR_AN_ASK, "the core drops the held call with its ask");
    assert_eq!(calls.iter().filter(|verb| *verb == &crate::outside::MODEL_ATTEMPT_FREE_UNKEPT).count(), 1, "one attempt and no second send: {calls:?}");
}

// ---- The persona hole (the continuity plan, N3) ----

/// The kit this seat asks for and reads is `persona`'s own, byte for byte (NAMES[persona]).
#[test]
fn the_kit_this_seat_asks_and_reads_is_personas_kit_byte_for_byte() {
    use pack_persona::forms as theirs;
    let row = RowKey::new(Name::new("memory.claim"), vec![7, 8]);
    for (leaves, mine) in [(theirs::LeavesTo::Home, LeavesTo::Home), (theirs::LeavesTo::OwnMachines, LeavesTo::OwnMachines), (theirs::LeavesTo::Hosted, LeavesTo::Hosted)] {
        let asked: KitCompileArgs = same_bytes(&theirs::KitCompileArgs { person: id("agent"), situation: "review.code".to_string(), room_tokens: u32::MAX, reader: "offer-a".to_string(), leaves_to: leaves });
        assert_eq!(asked, KitCompileArgs { person: id("agent"), situation: "review.code".to_string(), room_tokens: u32::MAX, reader: "offer-a".to_string(), leaves_to: mine });
    }
    let sections = [theirs::KitSection::Persona, theirs::KitSection::Ruling, theirs::KitSection::Case, theirs::KitSection::Exchange];
    let kit = theirs::Kit { text: "PERSONA\na fact".to_string(), kit: id("kit"), parts: sections.map(|section| theirs::KitPart { section, row: row.clone(), version: id("v") }).to_vec(), cut: vec![theirs::KitCut { section: theirs::KitSection::Exchange, row: row.clone(), why: Name::new("persona.kit.cut.room") }] };
    let read: Kit = same_bytes(&kit);
    assert_eq!((read.text.as_str(), read.kit, read.parts.len(), read.cut[0].why.as_str()), ("PERSONA\na fact", id("kit"), 4, "persona.kit.cut.room"));
    assert_eq!(crate::outside::PERSONA_KIT_COMPILE, pack_persona::verbs::KIT_COMPILE);
}

/// What fills the hole is a second system part, after the instructions and before the wakes; an empty kit adds no
/// part. The situation the kit is asked for is made of names alone: the child's need and the kinds that woke the try.
/// A kit leaves to where the offer runs, and to a hosted reader when the seat is not shown where.
#[test]
fn a_kit_is_the_second_system_part_and_its_situation_is_the_names_of_the_try() {
    let definition = Definition { name: String::new(), description: String::new(), instructions: "be brief".to_string(), skills: Vec::new(), connectors: Vec::new(), models: Vec::new(), voice: None, persona_hole: Some("persona".to_string()), seat: None, bound: Bound { verbs: Vec::new(), places: Vec::new(), propose_only: false }, dials: Vec::new() };
    let wake = WakeCarried { wake: id("wake"), cause: Cause { kind: Name::new("chat.message"), row: RowKey::new(Name::new("chat.message"), vec![0xab, 0x01]) }, class: MessageClass::Steer, caused_by: id("person") };
    let child = ChildStart { definition: id("agent"), version: 1, need: Name::new("review.code"), prompt: RowKey::new(Name::new("chat.message"), vec![1]), narrowing: None, parent: None };
    let run = SeatRun {
        run: RunRef::OfAgent {
            agent: id("agent"),
            n: 1,
        },
        id: id("try"),
        agent: id("agent"),
        landed: 1,
        wakes: vec![wake],
        line: None,
        recipe: None,
        wrap_at: None,
        child: Some(child),
        left: None,
    };
    let system = |text: &str| Message { role: Role::System, parts: vec![Part::Text { text: text.to_string(), signature: None }] };
    let messages = request(&definition, &run, Some("PERSONA\na fact"));
    assert_eq!((messages.len(), &messages[0], &messages[1], messages[2].role), (3, &system("be brief"), &system("PERSONA\na fact"), Role::User));
    assert_eq!(request(&definition, &run, Some("")), request(&definition, &run, None), "an empty kit is no part");
    assert_eq!(situation(&run), "review.code chat.message");
    let able = |offer: &str, locality: Locality| OfferAble { offer: offer.to_string(), model: "m".to_string(), provider: "p".to_string(), locality, paid: PaidBy::Free };
    let shown = OffersShown { role: "seat_endpoint".to_string(), able: vec![able("here", Locality::OnDevice), able("ours", Locality::OwnServer), able("theirs", Locality::ThirdParty)], unable: Vec::new() };
    assert_eq!(["here", "ours", "theirs", "not shown"].map(|slug| leaves_to(&shown, slug)), [LeavesTo::Home, LeavesTo::OwnMachines, LeavesTo::Hosted, LeavesTo::Hosted]);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.2.0 e3eb42a8cffc430cbf47746958602a902a69a582cbd41aca75dc54c33bd960b0");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
