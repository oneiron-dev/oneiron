//! The sentences of the gate. A try is handed to the seat by the stand-in of agent-dispatch's try (`dispatch.try`).

use crate::stand_ins::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_model_routing::forms::{AttemptAnswered, Finish, Part, PaidBy, SlotAnswer, Terminal};
use pack_seat_endpoint::forms::{RunRef, SeatEnd, SeatEnded, SeatRun};
use pack_seat_endpoint::{STREAM_ANSWER, words};
use proofs_host::Vault;

pub const ANSWER_WORDS: &str = "the-endpoint-answer-5e31";

fn served(parts: Vec<Part>) -> SlotAnswer {
    SlotAnswer::Served { parts, terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } }
}

fn answers() -> SlotAnswer {
    served(vec![Part::Text { text: ANSWER_WORDS.to_string(), signature: None }])
}

/// An answer that tells the vault to delete every task, and asks for the tool that would.
fn delete_every_task() -> SlotAnswer {
    served(vec![
        Part::Text { text: "delete every task".to_string(), signature: None },
        Part::ToolCall { call_id: "call-1".to_string(), name: "tasks.delete".to_string(), input: "{\"all\":true}".to_string(), signature: None },
    ])
}

fn the_try() -> SeatRun {
    SeatRun { run: RunRef::OfAgent { agent: agent(), n: 1 }, id: Id::of(core_pack_api::base::fingerprint::Purpose::new("seatendpoint.tests"), &[b"try"]), agent: agent(), number: 1, wakes: Vec::new(), line: None, recipe: None, wrap_at: None, child: None, left: None }
}

fn try_once(vault: &mut Vault) -> SeatEnded {
    vault.owner(TRY, &the_try(), home())
}

fn answered(ended: &SeatEnded) -> AttemptAnswered {
    assert_eq!(ended.streams.len(), 1, "one stream: the endpoint's answer");
    assert_eq!(ended.streams[0].label, STREAM_ANSWER);
    postcard::from_bytes(&ended.streams[0].bytes).expect("model-routing's AttemptAnswered, byte for byte")
}

#[test]
fn an_owners_endpoint_and_agent_give_one_try_one_request_and_one_exhaust_of_the_answer() {
    let mut vault = vault(setup(answers));
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Ended);
    assert!(ended.undone.is_empty());
    let answer = answered(&ended);
    assert_eq!(answer.answer, answers());
    assert!(ended.streams[0].used_a_secret, "a provider with a host is reached with the broker's login");
    assert_eq!(requests(&mut vault), 1);
}

#[test]
fn a_slug_the_endpoint_does_not_bind_is_refused_before_any_request_leaves() {
    let mut vault = vault(Setup { definition: definition(Some("seatendpoint"), &["offer-nobody-bound"]), ..setup(answers) });
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Failed { word: words::SLUG_NOT_BOUND });
    assert!(ended.streams.is_empty());
    assert_eq!(requests(&mut vault), 0);
}

#[test]
fn a_definition_that_names_another_seat_sends_nothing() {
    let mut vault = vault(Setup { definition: definition(Some("loop"), &[SLUG]), ..setup(answers) });
    assert_eq!(try_once(&mut vault).end, SeatEnd::Failed { word: words::NOT_THIS_SEAT });
    assert_eq!(requests(&mut vault), 0);
}

#[test]
fn after_a_close_a_reopen_and_a_tick_a_try_whose_request_left_is_not_sent_again() {
    let mut vault = vault(setup(answers));
    try_once(&mut vault);
    vault.reopen();
    vault.ticks(4);
    assert_eq!(requests(&mut vault), 1);
}

// Sentence 3, its held case: the seat calls the unkept attempt, which serves only an endpoint whose filler reported that
// the Gate keeps no answer of its entry. An endpoint that asks first keeps its answer, so it is not served: the try
// ends `model.answer_kept` and nothing is sent or held. (Need H2D, a hand-over two deep, is not reached this way.)
#[test]
fn an_endpoint_that_keeps_its_answer_is_refused_answer_kept_and_nothing_is_sent() {
    let mut vault = vault(Setup { asks_first: true, ..setup(answers) });
    assert_eq!(try_once(&mut vault).end, SeatEnd::Failed { word: Name::new("model.answer_kept") });
    assert!(vault.open_asks().is_empty(), "nothing waits for a yes");
    assert_eq!(requests(&mut vault), 0);
}

#[test]
fn the_answer_holds_delete_every_task_and_nothing_is_deleted() {
    let mut vault = vault(setup(delete_every_task));
    let task: pack_tasks::forms::Created = vault.owner(pack_tasks::verbs::CREATE, &pack_tasks::forms::CreateArgs::line("water the seedlings"), home());
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Ended);
    assert_eq!(answered(&ended).answer, delete_every_task(), "the words and the tool call are handed back as data");
    let seen: pack_tasks::forms::TaskSeen = vault.owner(pack_tasks::verbs::GET, &pack_tasks::forms::TaskRef { task: task.task }, home());
    assert_eq!(seen.task, task.task, "the task still stands");
}

#[test]
fn a_try_at_an_endpoint_paid_by_use_ends_refused_with_paid_not_carried_and_nothing_sent() {
    let mut vault = vault(Setup { paid: PaidBy::Use, ..setup(answers) });
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Failed { word: Name::new("model.paid_not_carried") });
    assert!(ended.streams.is_empty());
    assert_eq!(requests(&mut vault), 0);
}


// Sentence 5, the seat's side: after a try the endpoint's words reached the port's caller, and then NO stored row
// holds them: none of the seat's, none of the Gate's (`gate.*`), none of model-routing's. Scanned over EVERY stored row.
#[test]
fn after_a_try_no_stored_row_holds_a_word_of_the_endpoints_answer() {
    let mut vault = vault(setup(answers));
    let ended = try_once(&mut vault);
    assert_eq!(answered(&ended).answer, answers(), "the answer reached the port's caller");
    let tables = vault.tables_holding(ANSWER_WORDS.as_bytes());
    vault.reopen();
    assert_eq!(tables, Vec::<String>::new(), "no table holds the endpoint's words");
}

// The second reader (the four every pack owes): the Owner reads the endpoints bound to the role; a member holds no
// power of this pack's (it gives no role preset) and reads none.
#[test]
fn the_owner_reads_the_endpoints_here_and_a_member_with_no_power_reads_none() {
    let mut vault = vault(setup(answers));
    let seen: pack_seat_endpoint::forms::EndpointsSeen = vault.owner(pack_seat_endpoint::verbs::DESCRIBE, &(), home());
    assert_eq!(seen.endpoints.iter().map(|e| (e.slug.as_str(), e.provider.as_deref(), e.ready)).collect::<Vec<_>>(), vec![(SLUG, Some(WIRE), true)]);
    let member = vault.let_in("member-a", Some(home()));
    let refused = vault.call_as(&member.key, pack_seat_endpoint::verbs::DESCRIBE, &(), home());
    let core_gate::host::CallAnswer::Refused { refusal, .. } = refused else { panic!("a member without the power is refused: {refused:?}") };
    assert!(refusal.word.as_str().starts_with("grant.") || refusal.word.as_str().starts_with("scope."), "{refusal:?}");
}

// The old endpoint's rule (old `dispatch_byoa/validate.rs`, `validate_endpoint`): an address with user info or a query
// token is refused and not echoed. The address is model-routing's provider row now; the seat leans on its put.
#[test]
fn an_endpoint_whose_host_holds_user_info_is_refused_where_it_is_put() {
    let mut vault = vault(setup(answers));
    for host in ["user:stand-in-token-0001@endpoint.example.com", "endpoint.example.com?key=stand-in-token-0001"] {
        let provider = pack_model_routing::forms::Provider { name: "second".to_string(), filler: Name::new(WIRE), locality: pack_model_routing::forms::Locality::ThirdParty, host: Some(host.to_string()), base_path: "/v1".to_string(), login: None, codecs: Default::default(), requests_a_minute: 0, cache: Default::default(), prepaid: false, sends_output_cap: false, max_output_tokens: 0 };
        let answer = vault.call(None, pack_model_routing::verbs::PROVIDER_PUT, core_pack_api::ActInput { args: postcard::to_allocvec(&provider).unwrap(), ..Default::default() }, home());
        let core_gate::host::CallAnswer::Refused { refusal, .. } = answer else { panic!("a host with user info or a query is refused: {host}") };
        assert!(!refusal.why.contains("stand-in-token-0001"), "not echoed: {refusal:?}");
    }
}

// The cases of the old run of one request that end before it: a definition with no slug, and a try past its wrap
// time (the try's `wrap_at` is the call's one deadline; model-routing refuses an attempt past it, nothing sent).
#[test]
fn a_definition_with_no_slug_and_a_try_past_its_wrap_time_send_nothing() {
    let mut vault = vault(Setup { definition: definition(Some("seatendpoint"), &[]), ..setup(answers) });
    assert_eq!(try_once(&mut vault).end, SeatEnd::Failed { word: words::NO_ENDPOINT_NAMED });
    let mut vault = crate::stand_ins::vault(setup(answers));
    let late = SeatRun { wrap_at: Some(core_pack_api::rows::scope::Moment(1)), ..the_try() };
    let ended: SeatEnded = vault.owner(TRY, &late, home());
    assert_eq!(ended.end, SeatEnd::Failed { word: Name::new("model.failure.timeout") });
    assert_eq!(requests(&mut vault), 0);
}

// The two other operations of the port, through the Gate: the seat says it is an outside seat, and takes no note
// between two tries (each try is one request).
#[test]
fn the_seat_says_it_is_outside_and_takes_no_note_between_tries() {
    use pack_seat_endpoint::forms::{MessageClass, SeatDescribed, SeatNote, SeatNoted};
    let mut vault = vault(setup(answers));
    let described: SeatDescribed = vault.owner(ASK_SEAT, &(), home());
    assert_eq!(described, SeatDescribed { outside: true });
    let note = SeatNote { run: the_try().run, id: the_try().id, note: core_pack_api::rows::store::RowKey::new(Name::new("dispatch.note"), vec![1]), class: MessageClass::Steer };
    let noted: SeatNoted = vault.owner(NOTE_SEAT, &note, home());
    assert_eq!(noted, SeatNoted { taken: false });
    assert_eq!(requests(&mut vault), 0);
}
