//! The sentences of the gate. A try is handed to the seat by the stand-in of agent-dispatch's try (`dispatch.try`).

use crate::stand_ins::*;
use proofs_host::models::id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use pack_model_routing::forms::{AttemptAnswered, Locality, PaidBy};
use pack_seat_endpoint::forms::{ChildStart, RunRef, SeatEnd, SeatEnded, SeatRun, VersionRef};
use pack_seat_endpoint::{STREAM_ANSWER, verbs, words};
use proofs_host::Vault;

fn the_try() -> SeatRun {
    SeatRun {
        run: RunRef::OfAgent {
            agent: agent(),
            n: 1,
        },
        id: id("try"),
        agent: agent(),
        landed: 1,
        wakes: Vec::new(),
        line: None,
        recipe: None,
        wrap_at: None,
        child: None,
        left: None,
        facet_id: None,
        model_slot: None,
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
    let (mut vault, slot) = vault(Setup::default());
    let prompt = RowKey::new(Name::new("chat.message"), vec![0xab, 0x01]);
    let child = ChildStart { definition: agent(), version: 1, need: Name::new("review.code"), prompt, narrowing: None, parent: None };
    let run = SeatRun { run: RunRef::Child { asker: agent(), child: agent() }, child: Some(child), ..the_try() };
    let ended: SeatEnded = vault.owner(TRY, &run, home());
    assert_eq!(ended.end, SeatEnd::Ended);
    let prompt = r#"[{"prompt":"chat.message/ab01","need":"review.code"}]"#;
    sent(&slot, Some("endpoint.example.com"), &["answer the wake", prompt]);
}

#[test]
fn a_try_at_an_endpoint_paid_by_use_without_a_line_sends_nothing() {
    let (mut vault, slot) = vault(Setup { paid: PaidBy::Use, ..Setup::default() });
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Failed { word: Name::new("gate.no_line_of_place") });
    assert!(ended.streams.is_empty());
    assert!(slot.heard().is_none());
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
        let (mut vault, slot) = vault(Setup { paid, ..Setup::default() });
        if paid == PaidBy::Use {
            let payer = vault.owner_person();
            let unit = Unit::new(UnitClass::Credit, pack_model_routing::UNIT_MICRO_USD);
            vault.open_line(payer, unit, home());
        }
        let ended = try_once(&mut vault);
        // The hold and the settlement of a paid attempt have separate receipts for one call.
        let mut attempts = receipts(&mut vault)
            .into_iter()
            .filter(|receipt| ATTEMPTS.contains(&receipt.verb));
        let first = attempts.next().expect("the seat made an attempt");
        assert_eq!(first.verb, expected, "{paid:?}: {:?}", ended.end);
        assert!(attempts.all(|r| r.call == first.call && r.verb == expected), "one attempt");
        assert_eq!(ended.end, SeatEnd::Ended);
        sent(&slot, Some("endpoint.example.com"), &["answer the wake", "[]"]);
        if paid == PaidBy::Use {
            // This seat quotes one micro-USD and its filler omits usage.
            assert_eq!(answered(&ended).cost, Some(1));
        }
    }
}

// A definition bound to another seat must not spend this endpoint.
#[test]
fn a_definition_that_names_another_seat_sends_nothing() {
    let (mut vault, slot) = vault(Setup { seat: Name::new("loop"), ..Setup::default() });
    assert_eq!(try_once(&mut vault).end, SeatEnd::Failed { word: words::NOT_THIS_SEAT });
    assert!(slot.heard().is_none());
}

// Sentence 6, the secret's host part, against the real hub: an endpoint whose host carries a login (user info, a
// query token) is REFUSED with the hub's word when the Owner puts it, the refusal names nothing of the value, and no
// stored row holds the token. The seat adds no rule of its own (the brief's ruling (a)).
#[test]
fn an_endpoint_whose_host_carries_a_token_is_refused_by_the_hub_and_no_stored_row_holds_the_token() {
    const TOKEN: &str = "stand-in-token-0001";
    let (mut vault, slot) = vault(Setup::default());
    for host in [format!("user:{TOKEN}@endpoint.example.com"), format!("endpoint.example.com?key={TOKEN}")] {
        let answer = vault.owner_answer(pack_model_routing::verbs::PROVIDER_PUT, &provider(&host), home());
        let core_gate::host::CallAnswer::Refused { refusal, .. } = answer else { panic!("the hub refuses the host {host:?}: {answer:?}") };
        assert_eq!(refusal.word, Name::new("model.row_invalid"), "{host:?}");
        assert!(!refusal.why.contains(TOKEN), "the refusal names nothing of the value: {refusal:?}");
    }
    assert!(slot.heard().is_none());
    assert_eq!(vault.tables_holding(TOKEN.as_bytes()), Vec::<String>::new(), "no stored row holds the token");
}

// ---- The persona hole (the continuity plan, N3: recall by case) ----

#[test]
fn a_definition_with_a_persona_hole_is_sent_its_agents_kit_as_a_second_system_part_of_the_one_request() {
    for (locality, install_persona, host) in [
        (Locality::OnDevice, false, None),
        (Locality::OnDevice, true, None),
        (Locality::ThirdParty, true, Some("endpoint.example.com")),
    ] {
        let (mut vault, slot) = vault(Setup { persona: Some(locality), install_persona, ..Setup::default() });
        let ended = try_once(&mut vault);
        assert_eq!(ended.end, SeatEnd::Ended);
        let mut texts = vec!["answer the wake"];
        let word = if install_persona {
            texts.push(KIT_TEXT);
            words::ANSWERED
        } else {
            words::ANSWERED_WITHOUT_PERSON
        };
        texts.push("[]");
        sent(&slot, host, &texts);
        assert_eq!(word_of_the_entry(&mut vault), Some(word));
    }
}

#[test]
fn a_try_for_an_agent_switched_off_or_retired_ends_agent_off_and_sends_nothing() {
    for (off, retired) in [(true, false), (false, true)] {
        let (mut vault, slot) = vault(Setup { off, retired, ..Setup::default() });
        let ended = try_once(&mut vault);
        assert_eq!(ended.end, SeatEnd::Failed { word: words::AGENT_OFF }, "off: {off}, retired: {retired}");
        assert!(ended.streams.is_empty());
        assert!(slot.heard().is_none(), "off: {off}, retired: {retired}");
    }
}

#[test]
fn non_child_resident_resolves_definition_via_agentdef_seat_of_with_distinct_ids() {
    let made = VersionRef { definition: id("distinct-definition-id"), version: 3 };
    let (mut vault, slot) = vault(Setup { made, ..Setup::default() });
    let ended = try_once(&mut vault);
    assert_eq!(ended.end, SeatEnd::Ended);
    let reply = answered(&ended);
    assert_eq!(reply.answer, answers());
    assert_eq!(word_of_the_entry(&mut vault), Some(words::ANSWERED));
    sent(&slot, Some("endpoint.example.com"), &["answer the wake", "[]"]);
    assert!(
        receipts(&mut vault)
            .iter()
            .any(|receipt| receipt.verb == pack_seat_endpoint::outside::AGENTDEF_SEAT_OF),
        "resident try must resolve its definition via agentdef.seat_of"
    );
}
