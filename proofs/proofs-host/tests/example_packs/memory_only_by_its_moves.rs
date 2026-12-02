//! What only a move of Memory's makes, through the Gate: the doors of the `library` example pack.
//!
//! The commit takes the expectations a move of Memory's made in the act (a body puts an Entity again and the move
//! expects the rows it read), and it takes a row of Memory's claim table only as a move drafted it in that act.

use super::home;
use super::library::{TopicArgs, verbs};
use super::memory_from_a_body::{page, vault};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use proofs_host::refused;

/// The door of the Gate's check of a pack's expectations: a body that puts an Entity with a document a second
/// time, from no source, answers with the batch Memory's move made, and that batch expects rows the body neither
/// writes nor was shown (the Entity's lineage). They are the move's own, so the act lands; and a third time, with a
/// source, it lands too.
#[test]
fn an_entity_with_a_document_put_again_from_no_source_and_then_from_a_source_lands_each_time() {
    let mut vault = vault();
    let first: Id = vault.owner(verbs::PUT_TOPIC_FROM_NOTHING, &("gardens", "the first text"), home());
    let again: Id = vault.owner(verbs::PUT_TOPIC_FROM_NOTHING, &("gardens", "the second text, whole"), home());
    let page = page(&mut vault, "a page about gardens");
    let third: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "gardens".into(), text: "the third text, from the page".into(), page, made_up_view: false }, home());
    assert_eq!((first, first), (again, third), "the same origin is the same entity, each time");
    let text: Option<String> = vault.owner(verbs::READ_TOPIC, &first, home());
    assert_eq!(text.as_deref(), Some("the third text, from the page"));
    let edits = vault.stored_rows().iter().filter(|(key, _)| key.table == Name::new("memory.document") && key.key.starts_with(&first.to_stored())).count();
    assert_eq!(edits, 3, "one edit of the document for each put");
}

/// The door of "a claim enters only through Memory's moves": a Claim of the pack's own kind that a body drafts by
/// hand is refused, whether the batch holds the draft alone or the move's whole batch with its claim changed by
/// hand; and so is the move's own draft kept ALONE, without the rows and the expectations the move answered
/// beside it. Nothing of any lands. The same fact stated through the move lands and is read back as the move made it.
#[test]
fn a_claim_a_body_drafts_by_hand_is_refused_and_one_a_move_of_memorys_made_lands() {
    let mut vault = vault();
    let topic: Id = vault.owner(verbs::PUT_TOPIC_FROM_NOTHING, &("gardens", "a text"), home());
    for by_hand in [verbs::DRAFT_FACT, verbs::STATE_FACT_CHANGED, verbs::STATE_FACT_ALONE] {
        let refusal = refused(vault.owner_answer(by_hand.clone(), &(topic, "gardens need no water"), home()));
        assert_eq!(refusal.word.as_str(), "gate.not_memorys_move", "{by_hand}: {}", refusal.why);
    }
    let page = page(&mut vault, "a page about gardens");
    // A fourth way (the second reading of the run that built the three above): the move's whole batch, and after it
    // a step of the body's own at each key the move wrote beside its claim, a delete or a row in its place.
    let (mut tried, mut landed) = (0, Vec::new());
    'rows: for which in 0..16usize {
        for replace in [false, true] {
            match vault.owner_answer(verbs::STATE_FACT_TOUCHED, &(topic, page, which, replace), home()) {
                CallAnswer::Refused { refusal, .. } if refusal.word.as_str() == "library.unreadable" => break 'rows,
                CallAnswer::Refused { .. } => tried += 1,
                _ => landed.push((which, replace)),
            }
        }
    }
    assert!(tried >= 2 && landed.is_empty(), "every step by hand at a key the move wrote is refused; tried {tried}, landed (row, replaced): {landed:?}");
    // A fifth way (the second reading of the run that built the fourth): `accept_claim` and `withdraw_claim` READ the
    // claim's lineage and write none, so no step of theirs stands at that key. Their batch taken whole, with a
    // lineage row by hand that names no source, is refused, and the lineage of the claim stands as the move made it.
    let waits: Id = vault.owner(verbs::IMPORT_FACT, &super::library::FactArgs { topic, value: "gardens need shade".into(), page }, home());
    let lineage_of = |vault: &mut proofs_host::Vault| -> Vec<(Vec<u8>, Vec<u8>)> {
        let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == Name::new("memory.lineage") && key.key.windows(waits.to_stored().len()).any(|part| part == waits.to_stored())).map(|(key, row)| (key.key, row.body)).collect();
        vault.reopen();
        rows
    };
    let stands = lineage_of(&mut vault);
    assert_eq!(stands.len(), 1, "the imported claim has its one lineage row");
    for withdraw in [false, true] {
        let answer = vault.owner_answer(verbs::SETTLE_FACT_WITH_LINEAGE, &(topic, waits, withdraw, stands[0].0.clone()), home());
        assert!(matches!(&answer, CallAnswer::Refused { refusal, .. } if refusal.word.as_str() == "gate.not_memorys_move"), "a lineage row by hand beside a move that reads the lineage (withdraw: {withdraw}): {answer:?}");
        assert_eq!(lineage_of(&mut vault), stands, "the claim's lineage stands as the move made it");
    }
    let () = vault.owner(verbs::WITHDRAW_FACT, &(topic, waits), home());
    let fact: Id = vault.owner(verbs::STATE_FACT, &super::library::FactArgs { topic, value: "gardens need water".into(), page }, home());
    let read: Option<(String, String, bool)> = vault.owner(verbs::READ_FACT, &(topic, fact), home());
    assert_eq!(read, Some(("library.says".into(), "gardens need water".into(), true)));
    let claims = vault.stored_rows().iter().filter(|(key, _)| key.table == Name::new("memory.claim")).count();
    assert_eq!(claims, 2, "the claim the import made (withdrawn since) and the one the statement made, and none a body made its own way");
    let draft = b"gardens need no water";
    assert!(!vault.stored_rows().iter().any(|(_, row)| row.body.windows(draft.len()).any(|part| part == draft)), "and no byte of the draft");
}
