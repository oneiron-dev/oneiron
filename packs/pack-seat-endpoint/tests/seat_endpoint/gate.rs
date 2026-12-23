//! The sentences of the gate. A try is handed to the seat by the stand-in of agent-dispatch's try (`dispatch.try`).

use crate::stand_ins::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use pack_model_routing::forms::{AttemptAnswered, Failure, FailureClass, Finish, Part, PaidBy, SlotAnswer, Terminal};
use pack_seat_endpoint::forms::{ChildStart, RunRef, SeatEnd, SeatEnded, SeatRun};
use pack_seat_endpoint::{STREAM_ANSWER, verbs, words};
use proofs_host::Vault;

pub const ANSWER_WORDS: &str = "the-endpoint-answer-5e31";
/// The provider's own error text in a failed answer: no byte of it may reach the port's answer.
pub const PROVIDER_DETAIL: &str = "provider-detail-marker-7c1";

fn served(parts: Vec<Part>) -> SlotAnswer {
    SlotAnswer::Served { parts, terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } }
}

fn answers() -> SlotAnswer {
    served(vec![Part::Text { text: ANSWER_WORDS.to_string(), signature: None }])
}

fn failing(class: FailureClass) -> SlotAnswer {
    SlotAnswer::Failed(Failure { detail: PROVIDER_DETAIL.to_string(), ..Failure::of(class) })
}

fn server_error() -> SlotAnswer {
    failing(FailureClass::ServerError)
}

fn cut_after_send() -> SlotAnswer {
    failing(FailureClass::CutAfterSend)
}

fn route_refused() -> SlotAnswer {
    failing(FailureClass::RouteRefused)
}

fn unsupported() -> SlotAnswer {
    failing(FailureClass::Unsupported)
}

fn invalid_request() -> SlotAnswer {
    failing(FailureClass::InvalidRequest)
}

fn the_try() -> SeatRun {
    let tests = core_pack_api::base::fingerprint::Purpose::new("seatendpoint.tests");
    SeatRun {
        run: RunRef::OfAgent {
            agent: agent(),
            n: 1,
        },
        id: Id::of(tests, &[b"try"]),
        agent: agent(),
        landed: 1,
        wakes: Vec::new(),
        line: None,
        recipe: None,
        wrap_at: None,
        child: None,
        left: None,
    }
}

fn try_once(vault: &mut Vault) -> SeatEnded {
    vault.owner(TRY, &the_try(), home())
}

fn answered(ended: &SeatEnded) -> AttemptAnswered {
    assert_eq!(ended.streams.len(), 1, "one stream: the endpoint's answer");
    assert_eq!(ended.streams[0].label, STREAM_ANSWER);
    postcard::from_bytes(&ended.streams[0].bytes).expect("model-routing's AttemptAnswered, byte for byte")
}

/// The word the seat's entry ended in, from its receipt.
fn word_of_the_entry(vault: &mut Vault) -> Option<Name> {
    let entries: Vec<_> = receipts(vault).into_iter().filter(|receipt| receipt.verb == verbs::SEAT_RUN).collect();
    assert_eq!(entries.len(), 1, "one act of the entry");
    entries[0].word.clone()
}

#[test]
fn a_child_try_reads_its_named_definition_and_sends_its_prompt_by_reference_to_that_host() {
    let mut vault = vault(setup(answers));
    let prompt = RowKey::new(Name::new("chat.message"), vec![0xab, 0x01]);
    let child = ChildStart { definition: agent(), version: 1, need: Name::new("review.code"), prompt, narrowing: None, parent: None };
    let run = SeatRun { run: RunRef::Child { asker: agent(), child: agent() }, child: Some(child), ..the_try() };
    let ended: SeatEnded = vault.owner(TRY, &run, home());
    assert_eq!(ended.end, SeatEnd::Ended);
    let texts = vec!["answer the wake".to_string(), "[{\"prompt\":\"chat.message/ab01\",\"need\":\"review.code\"}]".to_string()];
    assert_eq!(handed(&mut vault), vec![Handed { host: Some("endpoint.example.com".to_string()), texts }]);
}

#[test]
fn a_try_at_an_endpoint_paid_by_use_ends_refused_with_paid_not_carried_and_nothing_sent() {
    let mut vault = vault(Setup { paid: PaidBy::Use, ..setup(answers) });
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Failed { word: Name::new("model.paid_not_carried") });
    assert!(ended.streams.is_empty());
    assert_eq!(requests(&mut vault), 0);
}

// A definition bound to another seat must not spend this endpoint.
#[test]
fn a_definition_that_names_another_seat_sends_nothing() {
    let mut vault = vault(Setup { definition: definition(Some("loop"), &[SLUG]), ..setup(answers) });
    assert_eq!(try_once(&mut vault).end, SeatEnd::Failed { word: words::NOT_THIS_SEAT });
    assert_eq!(requests(&mut vault), 0);
}

// Sentence 6, the secret's host part, against the real hub: an endpoint whose host carries a login (user info, a
// query token) is REFUSED with the hub's word when the Owner puts it, the refusal names nothing of the value, and no
// stored row holds the token. The seat adds no rule of its own (the brief's ruling (a)).
#[test]
fn an_endpoint_whose_host_carries_a_token_is_refused_by_the_hub_and_no_stored_row_holds_the_token() {
    const TOKEN: &str = "stand-in-token-0001";
    let mut vault = vault(setup(answers));
    for host in [format!("user:{TOKEN}@endpoint.example.com"), format!("endpoint.example.com?key={TOKEN}")] {
        let answer = vault.owner_answer(pack_model_routing::verbs::PROVIDER_PUT, &provider(&host), home());
        let core_gate::host::CallAnswer::Refused { refusal, .. } = answer else { panic!("the hub refuses the host {host:?}: {answer:?}") };
        assert_eq!(refusal.word, Name::new("model.row_invalid"), "{host:?}");
        assert!(!refusal.why.contains(TOKEN), "the refusal names nothing of the value: {refusal:?}");
    }
    assert_eq!(vault.tables_holding(TOKEN.as_bytes()), Vec::<String>::new(), "no stored row holds the token");
}

// ---- The persona hole (the continuity plan, N3: recall by case) ----

fn with_a_persona_hole(persona: bool, locality: pack_model_routing::forms::Locality) -> Setup {
    let mut named = definition(Some("seatendpoint"), &[SLUG]);
    named.persona_hole = Some("persona".to_string());
    Setup { definition: named, persona, locality, ..setup(answers) }
}

/// The Owner's words about the agent: a standing fact and a worked case, stated at the home world.
fn the_owners_words_about_the_agent(vault: &mut Vault) {
    use pack_persona::forms::{CaseArgs, CaseWritten, StandingClaimArgs, StandingWritten};
    let _: StandingWritten = persona(vault, pack_persona::verbs::STANDING_SET, &StandingClaimArgs { agent: agent(), text: "zq-kit-fact: this agent keeps the build machines.".to_string(), sources: Vec::new() });
    let case = CaseArgs { person: agent(), situation: "a long build was wanted in one message".to_string(), tempting: "wait for the build to end".to_string(), call: "started it detached and said where its log is".to_string(), quotes: Vec::new(), why: "the owner waits for the answer".to_string(), rule: "start long work so that it outlives the turn".to_string() };
    let _: CaseWritten = persona(vault, pack_persona::verbs::CASE_PROPOSE, &case);
}

/// A call of `persona`'s at the home world by the Owner: its output.
fn persona<T: serde::Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(args).expect("plain data"), ..Default::default() };
    proofs_host::decode(&proofs_host::done(vault.call(None, verb.clone(), frame, home()), &verb).0)
}

/// A definition that names a persona hole is sent the kit of its agent, as the real `persona` compiles it, as a second
/// system part between the instructions and the wakes: the facts and the worked case the Owner stated about the agent
/// reach the endpoint in the try's ONE request (the first model call of its session; nothing folds inside a try), and
/// the part is byte for byte what `persona.kit.compile` answers for that agent, that situation and that offer. The
/// endpoint runs on this machine: a reader with a host is served no row (the next test).
#[test]
fn a_definition_with_a_persona_hole_is_sent_its_agents_kit_as_a_second_system_part_of_the_one_request() {
    use pack_persona::forms::{Kit, KitCompileArgs, LeavesTo};
    let mut vault = vault(with_a_persona_hole(true, pack_model_routing::forms::Locality::OnDevice));
    the_owners_words_about_the_agent(&mut vault);
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Ended);
    let kit: Kit = persona(&mut vault, pack_persona::verbs::KIT_COMPILE, &KitCompileArgs { person: agent(), situation: String::new(), room_tokens: u32::MAX, reader: SLUG.to_string(), leaves_to: LeavesTo::Home });
    assert!(kit.text.contains("zq-kit-fact") && kit.text.contains("SITUATION: a long build was wanted") && kit.text.lines().last().is_some_and(|line| line.starts_with("RULE: ")), "{}", kit.text);
    assert_eq!(handed(&mut vault), vec![Handed { host: None, texts: vec!["answer the wake".to_string(), kit.text, "[]".to_string()] }]);
    assert_eq!(word_of_the_entry(&mut vault), Some(words::ANSWERED), "the try ran as its person");
}

/// The Owner is sovereign in his own vault: an endpoint at a provider with a host is handed his words about the
/// agent as an endpoint on his own machines is. The kit for that reader serves its rows and cuts none for leaving.
#[test]
fn a_hosted_endpoint_is_handed_the_owners_words_about_the_agent() {
    use pack_persona::forms::{Kit, KitCompileArgs, LeavesTo};
    let mut vault = vault(with_a_persona_hole(true, pack_model_routing::forms::Locality::ThirdParty));
    the_owners_words_about_the_agent(&mut vault);
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Ended);
    let sent = handed(&mut vault);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].texts.iter().any(|text| text.contains("zq-kit-fact")), "the Owner's words reach the reader he chose: {sent:?}");
    assert_ne!(word_of_the_entry(&mut vault), Some(words::ANSWERED_WITHOUT_PERSON));
    let kit: Kit = persona(&mut vault, pack_persona::verbs::KIT_COMPILE, &KitCompileArgs { person: agent(), situation: String::new(), room_tokens: u32::MAX, reader: SLUG.to_string(), leaves_to: LeavesTo::Hosted });
    assert!(!kit.text.is_empty() && !kit.parts.is_empty(), "{kit:?}");
    assert!(!kit.cut.iter().any(|cut| cut.why.as_str() == "persona.may_leave_not_built"), "no row is cut for leaving: {kit:?}");
}

// Guards against spending the owner's endpoint money on a definition turned off.
#[test]
fn a_try_for_an_agent_switched_off_or_retired_ends_agent_off_and_sends_nothing() {
    for (off, retired) in [(true, false), (false, true)] {
        let mut vault = vault(Setup { off, retired, ..setup(answers) });
        let ended = try_once(&mut vault);
        assert_eq!(ended.end, SeatEnd::Failed { word: words::AGENT_OFF }, "off: {off}, retired: {retired}");
        assert!(ended.streams.is_empty());
        assert_eq!(requests(&mut vault), 0, "off: {off}, retired: {retired}");
    }
}
