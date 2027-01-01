use super::fillers::*;
use core_pack_api::rows::act::MadeWith;
use pack_model_routing::{
    forms::{CallAnswered, SlotAnswer},
    verbs,
};
use proofs_host::{decode, done};

fn reported_name() -> String {
    // Assemble a synthetic key-shaped name without keeping one in the source.
    format!("stand-in/{}{}/m", "AKIA", "0123456789ABCDEF")
}

#[test]
fn an_unkept_call_whose_filler_says_a_key_shaped_name_answered_is_done_its_receipt_names_the_catalogues_model_alone_and_its_answer_carries_the_said_name()
 {
    let mut vault = vault_with(&[offered("filler-a", |n, at| {
        let mut answer = serves(n, at);
        let SlotAnswer::Served { terminal, .. } = &mut answer else { unreachable!() };
        terminal.model_answered = Some(reported_name());
        answer
    })]);
    vault.never_ask_for_reversible_work();
    assert!(vault.tick_after(86_400_000).refused.is_empty());
    let (bytes, receipt) = done(vault.owner_answer(verbs::GENERATE_UNKEPT, &chat(), home()), &verbs::GENERATE_UNKEPT);
    assert_eq!(receipt.made_with, Some(MadeWith { model: "family/filler-a".into(), answered: None, kit: None }));
    let answer: CallAnswered = decode(&bytes);
    let said = reported_name();
    assert_eq!(answer.served.model, "family/filler-a");
    assert_eq!(answer.served.model_answered.as_ref(), Some(&said));
    let rows = vault.rows_and_reopen();
    assert!(rows.iter().any(|(_, row)| row.kind.as_str() == "gate.receipt"));
    for (_, row) in rows.iter().filter(|(_, row)| row.kind.as_str() == "gate.receipt") {
        assert!(!row.body.windows(said.len()).any(|word| word == said.as_bytes()));
    }
}
