//! The sentences of the gate. A try is handed to the seat by the stand-in of agent-dispatch's try (`dispatch.try`).

use crate::stand_ins::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use pack_model_routing::forms::{AttemptAnswered, Finish, PaidBy, Part, SlotAnswer, Terminal};
use pack_seat_endpoint::forms::{ChildStart, RunRef, SeatEnd, SeatEnded, SeatRun};
use pack_seat_endpoint::{STREAM_ANSWER, verbs, words};
use proofs_host::Vault;

pub const ANSWER_WORDS: &str = "the-endpoint-answer-5e31";

fn served(parts: Vec<Part>) -> SlotAnswer {
    SlotAnswer::Served { parts, terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } }
}

fn answers() -> SlotAnswer {
    served(vec![Part::Text { text: ANSWER_WORDS.to_string(), signature: None }])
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

#[test]
fn seat_endpoint_routes_paid_offer_via_attempt_paid_unkept() {
    use pack_model_routing::verbs::{ATTEMPT_FREE_UNKEPT, ATTEMPT_PAID_UNKEPT, ATTEMPTS};
    use proofs_host::{Unit, UnitClass};

    for (paid, expected) in [
        (PaidBy::Use, ATTEMPT_PAID_UNKEPT),
        (PaidBy::Free, ATTEMPT_FREE_UNKEPT),
        (PaidBy::Plan, ATTEMPT_FREE_UNKEPT),
    ] {
        let mut vault = vault(Setup {
            paid,
            show_as_able: paid == PaidBy::Use,
            ..setup(answers)
        });
        if paid == PaidBy::Use {
            let payer = vault.owner_person();
            let unit = Unit::new(UnitClass::Credit, pack_model_routing::UNIT_MICRO_USD);
            vault.open_line(payer, unit, home());
        }
        let ended = try_once(&mut vault);
        // The hold and the refusal of a paid attempt have separate receipts for one call.
        let mut attempts = receipts(&mut vault)
            .into_iter()
            .filter(|receipt| ATTEMPTS.contains(&receipt.verb));
        let first = attempts.next().expect("the seat made an attempt");
        assert_eq!(first.verb, expected, "{paid:?}: {:?}", ended.end);
        assert!(attempts.all(|r| r.call == first.call && r.verb == expected), "one attempt");
        if paid == PaidBy::Use {
            let word = pack_model_routing::words::PAID_NOT_CARRIED;
            assert_eq!(ended.end, SeatEnd::Failed { word });
            assert_eq!(requests(&mut vault), 0);
        } else {
            assert_eq!(ended.end, SeatEnd::Ended);
            assert_eq!(requests(&mut vault), 1);
        }
    }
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

fn with_a_persona_hole(locality: pack_model_routing::forms::Locality) -> Setup {
    let mut named = setup(answers);
    named.definition.persona_hole = Some("persona".to_string());
    named.locality = locality;
    named
}

#[test]
fn seat_endpoint_degrades_gracefully_when_persona_pack_not_installed() {
    let mut vault = vault(Setup {
        install_persona: false,
        ..with_a_persona_hole(pack_model_routing::forms::Locality::OnDevice)
    });
    assert_eq!(try_once(&mut vault).end, SeatEnd::Ended);
    assert_eq!(word_of_the_entry(&mut vault), Some(words::ANSWERED_WITHOUT_PERSON));
    let sent = handed(&mut vault);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].texts, ["answer the wake", "[]"]);
}

#[test]
fn a_definition_with_a_persona_hole_is_sent_its_agents_kit_as_a_second_system_part_of_the_one_request() {
    let mut vault = vault(with_a_persona_hole(pack_model_routing::forms::Locality::OnDevice));
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Ended);
    let texts = vec!["answer the wake".to_string(), KIT_TEXT.to_string(), "[]".to_string()];
    assert_eq!(handed(&mut vault), vec![Handed { host: None, texts }]);
    assert_eq!(word_of_the_entry(&mut vault), Some(words::ANSWERED), "the try ran as its person");
}

#[test]
fn a_hosted_endpoint_is_handed_the_owners_words_about_the_agent() {
    let mut vault = vault(with_a_persona_hole(pack_model_routing::forms::Locality::ThirdParty));
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Ended);
    let sent = handed(&mut vault);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].host.as_deref(), Some("endpoint.example.com"));
    assert!(sent[0].texts.iter().any(|text| text == KIT_TEXT), "{sent:?}");
    assert_eq!(word_of_the_entry(&mut vault), Some(words::ANSWERED));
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

#[test]
fn non_child_resident_resolves_definition_via_agentdef_seat_of_with_distinct_ids() {
    let distinct_def = Id::of(
        core_pack_api::base::fingerprint::Purpose::new("seatendpoint.tests"),
        &[b"distinct-definition-id"],
    );
    assert_ne!(distinct_def, agent());
    let mut vault = vault(Setup {
        definition_id: distinct_def,
        definition_version: 3,
        ..setup(answers)
    });
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Ended);
    let reply = answered(&ended);
    assert_eq!(reply.answer, answers());
    assert_eq!(word_of_the_entry(&mut vault), Some(words::ANSWERED));
    assert_eq!(
        handed(&mut vault),
        vec![Handed {
            host: Some("endpoint.example.com".to_string()),
            texts: vec!["answer the wake".to_string(), "[]".to_string()],
        }]
    );
    assert!(
        receipts(&mut vault)
            .iter()
            .any(|receipt| receipt.verb == pack_seat_endpoint::outside::AGENTDEF_SEAT_OF),
        "resident try must resolve its definition via agentdef.seat_of"
    );
}
