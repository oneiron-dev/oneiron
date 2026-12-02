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

/// An answer that tells the vault to end every task, and calls the real verb of `tasks` that would.
fn cancel_every_task() -> SlotAnswer {
    served(vec![
        Part::Text { text: "cancel every task".to_string(), signature: None },
        Part::ToolCall { call_id: "call-1".to_string(), name: pack_tasks::verbs::CANCEL_FORCE.as_str().to_string(), input: "{\"all\":true}".to_string(), signature: None },
    ])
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

/// The word the seat's entry ended in, from its receipt.
fn word_of_the_entry(vault: &mut Vault) -> Option<Name> {
    let entries: Vec<_> = receipts(vault).into_iter().filter(|receipt| receipt.verb == verbs::SEAT_RUN).collect();
    assert_eq!(entries.len(), 1, "one act of the entry");
    entries[0].word.clone()
}

#[test]
fn an_owners_endpoint_and_agent_give_one_try_one_request_to_that_host_and_one_exhaust_of_the_answer() {
    let mut vault = vault(setup(answers));
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Ended);
    assert!(ended.undone.is_empty());
    assert_eq!(answered(&ended).answer, answers());
    assert!(ended.streams[0].used_a_secret, "a provider with a host is reached with the broker's login");
    assert_eq!(handed(&mut vault), vec![Handed { host: Some("endpoint.example.com".to_string()), texts: vec!["answer the wake".to_string(), "[]".to_string()] }]);
    assert_eq!(word_of_the_entry(&mut vault), Some(words::ANSWERED));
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
fn an_offer_that_stands_under_another_role_is_refused_before_any_request_and_nothing_is_charged() {
    let mut vault = vault(Setup { definition: definition(Some("seatendpoint"), &[SLUG_OF_ANOTHER_ROLE]), ..setup(answers) });
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Failed { word: words::SLUG_NOT_BOUND });
    assert!(ended.streams.is_empty());
    assert_eq!(requests(&mut vault), 0);
    // A charge is made by an attempt alone: no act of an attempt verb ran.
    assert!(receipts(&mut vault).iter().all(|receipt| !receipt.verb.as_str().starts_with("model.attempt")), "no attempt, nothing charged");
}

#[test]
fn a_definition_that_names_another_seat_sends_nothing() {
    let mut vault = vault(Setup { definition: definition(Some("loop"), &[SLUG]), ..setup(answers) });
    assert_eq!(try_once(&mut vault).end, SeatEnd::Failed { word: words::NOT_THIS_SEAT });
    assert_eq!(requests(&mut vault), 0);
}

// Sentence 3 is NOT PASSED on its half "a try whose request left is not sent again after a close, a reopen and
// ticks": nothing in this vault runs a try again (it waits for agent-dispatch on rebuild, the pack that does). This
// proves less: no pack of the vault, the seat included, sends a request of its own on ticks after a reopen.
#[test]
fn ticks_after_a_close_and_a_reopen_send_no_request_of_their_own() {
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
    let mut vault = vault(Setup { asks_first: true, keeps_its_answer: true, ..setup(answers) });
    assert_eq!(try_once(&mut vault).end, SeatEnd::Failed { word: Name::new("model.answer_kept") });
    assert!(vault.open_asks().is_empty(), "nothing waits for a yes");
    assert_eq!(requests(&mut vault), 0);
}

// The run entry never waits (NAMES[agent-dispatch]: a try of work cannot): a member's try reaches an endpoint whose
// entry keeps no answer and asks first; its fill is held, the attempt waits on it, the entry is told it is held.
// The entry ends REFUSED with its own word, so the held attempt and its ask are dropped, though the try that called
// the seat ends DONE (it reads the refusal as a failed try): no ask stands, a yes has nothing to send, no request.
#[test]
fn a_try_whose_attempt_is_held_for_an_ask_ends_refused_and_no_ask_stands_and_no_request_leaves_later() {
    let mut vault = vault(Setup { asks_first: true, ..setup(answers) });
    let member = vault.let_in("member-a", Some(home()));
    let answer = vault.call_as(&member.key, TRY, &the_try(), home());
    let core_gate::host::CallAnswer::Done { output, .. } = answer else { panic!("the try ends done: {answer:?}") };
    let ended: SeatEnded = postcard::from_bytes(&output).expect("the port's answer");
    assert_eq!(ended.end, SeatEnd::Failed { word: words::CALL_HELD_FOR_AN_ASK });
    assert!(vault.open_asks().is_empty(), "no ask stands after the entry's end");
    let held: Vec<_> = receipts(&mut vault).into_iter().filter(|receipt| receipt.verb == verbs::SEAT_RUN).collect();
    assert_eq!(held.len(), 1, "one act of the entry: {held:?}");
    assert_eq!(held[0].word, Some(words::CALL_HELD_FOR_AN_ASK), "the entry ended refused with its word: {held:?}");
    let (_, refused) = vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "nothing to approve, nothing refused at a tick: {refused:?}");
    vault.reopen();
    vault.ticks(8);
    assert_eq!(requests(&mut vault), 0, "the endpoint got no request, then or later");
}

// Sentence 4: the answer calls `tasks.cancel.force` and the try's pack holds its power, so a seat that obeyed would
// reach it. The task stands as it was, and the try ran seven verbs: the try, the entry, the definition's read, the
// offers' read, the attempt, the hub's own bind inside the attempt, and the endpoint's serve.
#[test]
fn the_answer_calls_cancel_force_on_every_task_and_the_try_runs_only_its_seven_verbs() {
    let mut vault = vault(setup(cancel_every_task));
    let task: pack_tasks::forms::Created = vault.owner(pack_tasks::verbs::CREATE, &pack_tasks::forms::CreateArgs::line("water the seedlings"), home());
    let before: Vec<_> = receipts(&mut vault).into_iter().map(|receipt| receipt.id).collect();
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Ended);
    assert_eq!(answered(&ended).answer, cancel_every_task(), "the words and the tool call are handed back as data");
    let mut ran: Vec<String> = receipts(&mut vault).into_iter().filter(|receipt| !before.contains(&receipt.id)).map(|receipt| receipt.verb.as_str().to_string()).collect();
    ran.sort();
    assert_eq!(ran, ["agentdef.get", "dispatch.try", "model.attempt.free.unkept", "model.bind", "model.offers", "seatendpoint.seat.run", "wire.serve"]);
    assert!(vault.open_asks().is_empty(), "nothing waits for a yes");
    let seen: pack_tasks::forms::TaskSeen = vault.owner(pack_tasks::verbs::GET, &pack_tasks::forms::TaskRef { task: task.task }, home());
    assert_eq!(seen.state, pack_tasks::forms::TaskState::Open, "the task stands as it was");
}

#[test]
fn a_try_at_an_endpoint_paid_by_use_ends_refused_with_paid_not_carried_and_nothing_sent() {
    let mut vault = vault(Setup { paid: PaidBy::Use, ..setup(answers) });
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Failed { word: Name::new("model.paid_not_carried") });
    assert!(ended.streams.is_empty());
    assert_eq!(requests(&mut vault), 0);
}

// A failed answer hands on no text of the provider's (old `dispatcher/execution.rs:38, :64-73`): the streams are
// empty and the end carries the class's word. The three ends are told apart by the entry's receipt word: the
// endpoint refused; the request left and its end is not known (sent once, not again); nothing left (a class made
// before any send: the stand-in endpoint stores no request for it, as the real filler sends none).
#[test]
fn a_failed_answer_hands_on_no_provider_text_and_its_receipt_says_whether_the_endpoint_was_reached() {
    let cases: [(Script, FailureClass, Option<Name>, usize); 5] = [
        (server_error, FailureClass::ServerError, Some(words::REFUSED_BY_ENDPOINT), 1),
        (cut_after_send, FailureClass::CutAfterSend, Some(words::END_NOT_KNOWN), 1),
        (route_refused, FailureClass::RouteRefused, None, 0),
        (unsupported, FailureClass::Unsupported, None, 0),
        (invalid_request, FailureClass::InvalidRequest, None, 0),
    ];
    for (script, class, receipt_word, sent) in cases {
        let mut vault = vault(setup(script));
        let ended = try_once(&mut vault);
        assert_eq!(ended, SeatEnded { end: SeatEnd::Failed { word: class.word() }, undone: Vec::new(), streams: Vec::new() }, "{class:?}");
        let bytes = postcard::to_allocvec(&ended).expect("plain data");
        assert!(!bytes.windows(PROVIDER_DETAIL.len()).any(|window| window == PROVIDER_DETAIL.as_bytes()), "no byte of the provider's text: {class:?}");
        assert_eq!(word_of_the_entry(&mut vault), receipt_word, "{class:?}");
        assert_eq!(requests(&mut vault), sent, "handed once and not again, or never: {class:?}");
    }
}

// Sentence 5, THE SEAT'S SIDE ONLY (not counted toward the sentence: the try and its exhaust are agent-dispatch's):
// after a try the endpoint's words reached the port's caller, and then NO stored row holds them: none of the seat's,
// none of the Gate's (`gate.*`), none of model-routing's. Scanned over EVERY stored row.
#[test]
fn the_seats_side_only_after_a_try_no_stored_row_holds_a_word_of_the_endpoints_answer() {
    let mut vault = vault(setup(answers));
    let ended = try_once(&mut vault);
    assert_eq!(answered(&ended).answer, answers(), "the answer reached the port's caller");
    let tables = vault.tables_holding(ANSWER_WORDS.as_bytes());
    vault.reopen();
    assert_eq!(tables, Vec::<String>::new(), "no table holds the endpoint's words");
}

// THE SEAT'S SIDE ONLY (not counted toward sentence 5): the Owner reads the endpoints bound to the role; a member
// holds no power of this pack's (it gives no role preset) and reads none.
#[test]
fn the_seats_side_only_the_owner_reads_the_endpoints_here_and_a_member_with_no_power_reads_none() {
    let mut vault = vault(setup(answers));
    let seen: pack_seat_endpoint::forms::EndpointsSeen = vault.owner(verbs::DESCRIBE, &(), home());
    assert_eq!(seen.endpoints.iter().map(|e| (e.slug.as_str(), e.provider.as_deref(), e.ready)).collect::<Vec<_>>(), vec![(SLUG, Some(WIRE), true)]);
    let member = vault.let_in("member-a", Some(home()));
    let refused = vault.call_as(&member.key, verbs::DESCRIBE, &(), home());
    let core_gate::host::CallAnswer::Refused { refusal, .. } = refused else { panic!("a member without the power is refused: {refused:?}") };
    assert!(refusal.word.as_str().starts_with("grant.") || refusal.word.as_str().starts_with("scope."), "{refusal:?}");
}

// The cases of the old run of one request that end before it: a definition with no slug, and a try past its wrap
// time (the try's `wrap_at` is the call's one deadline; model-routing refuses an attempt past it, nothing sent, and
// no receipt word says the endpoint was reached).
#[test]
fn a_definition_with_no_slug_and_a_try_past_its_wrap_time_send_nothing() {
    let mut vault = vault(Setup { definition: definition(Some("seatendpoint"), &[]), ..setup(answers) });
    assert_eq!(try_once(&mut vault).end, SeatEnd::Failed { word: words::NO_ENDPOINT_NAMED });
    let mut vault = crate::stand_ins::vault(setup(answers));
    let late = SeatRun { wrap_at: Some(core_pack_api::rows::scope::Moment(1)), ..the_try() };
    let ended: SeatEnded = vault.owner(TRY, &late, home());
    assert_eq!(ended.end, SeatEnd::Failed { word: Name::new("model.failure.timeout") });
    assert_eq!(word_of_the_entry(&mut vault), None);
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
    let note = SeatNote { run: the_try().run, id: the_try().id, note: RowKey::new(Name::new("dispatch.note"), vec![1]), class: MessageClass::Steer };
    let noted: SeatNoted = vault.owner(NOTE_SEAT, &note, home());
    assert_eq!(noted, SeatNoted { taken: false });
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

// The Owner marks the endpoint's offer as an outside agent: every walk passes it over, and the seat's try, whose
// attempt names it, is served (one request); the seat reads it as ready, with the hub's reason beside it.
#[test]
fn an_endpoint_marked_as_an_outside_agent_is_served_by_the_seats_try_and_reads_ready() {
    let mut vault = vault(Setup { marked: true, ..setup(answers) });
    let ended = try_once(&mut vault);
    assert_eq!(answered(&ended).answer, answers());
    let seen: pack_seat_endpoint::forms::EndpointsSeen = vault.owner(verbs::DESCRIBE, &(), home());
    assert_eq!(seen.endpoints.iter().map(|e| (e.slug.as_str(), e.ready, e.why_not.clone())).collect::<Vec<_>>(), vec![(SLUG, true, Some(pack_seat_endpoint::forms::Unable::OutsideAgent))]);
    assert_eq!(requests(&mut vault), 1);
}
