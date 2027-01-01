use crate::fixtures::{attach, home, installed, only_document, read, run, turns};
use crate::models::session_log;
use core_gate::core_body::part_a::memory::{DocumentEditForm, EDIT_DOCUMENT};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, Source};
use core_pack_api::rows::store::{Row, RowKey};
use pack_source_import::forms::{
    Adapter, BatchNamed, Format, FoundCall, Ran, Read, ReadAnswer, Undone,
};
use pack_source_import::{keys, kinds, verbs};
use proofs_host::{Vault, done};

const LIVE: [(&str, &str, Option<&str>); 6] = [
    ("user", "Write the harbour note", None),
    ("assistant", "Here is the harbour note with every berth named.", Some("stand-in-model-a")),
    ("user", "Now the tide table", None),
    ("assistant", "High water at six.", Some("stand-in-model-a")),
    ("user", "And the pilot's hours", None),
    ("assistant", "The pilot boards from seven.", Some("stand-in-model-b")),
];

fn import(vault: &mut Vault, source: Id, turns: usize) -> Ran {
    run(vault, source, session_log(&LIVE[..turns]).as_bytes(), Some("s-1"))
}

#[test]
fn a_reference_to_a_turn_of_version_1_reads_the_same_bytes_at_version_3() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let first = import(&mut vault, source, 2);
    let document = only_document(&mut vault, first.batch);
    let at_first = turns(&mut vault, document).turns;
    let referenced = at_first[1].clone();
    import(&mut vault, source, 4);
    import(&mut vault, source, 6);
    let at_third = turns(&mut vault, document).turns;
    let found = at_third.iter().find(|turn| turn.segment == referenced.segment).expect("the referenced turn reads at version 3");
    assert_eq!(postcard::to_allocvec(found).unwrap(), postcard::to_allocvec(&referenced).unwrap(), "the same bytes");
    assert_eq!(at_third[..2], at_first[..], "every turn of version 1 reads on");
}

const CALLING: [&str; 4] = [
    r#"{"type":"assistant","uuid":"t-0","timestamp":"2026-09-20T10:00:00Z","message":{"role":"assistant","content":[{"type":"text","text":"Reading the tide table."},{"type":"tool_use","id":"c-0","name":"tides.read","input":{}}]}}"#,
    r#"{"type":"user","uuid":"t-1","timestamp":"2026-09-20T10:01:00Z","message":{"role":"user","content":"Tell the pilot."}}"#,
    r#"{"type":"user","uuid":"t-2","timestamp":"2026-09-20T10:02:00Z","message":{"role":"user","content":"He boards at seven."}}"#,
    r#"{"type":"assistant","uuid":"t-3","timestamp":"2026-09-20T10:03:00Z","message":{"role":"assistant","content":[{"type":"text","text":"I am writing to him."},{"type":"tool_use","id":"c-3","name":"mail.message.send","input":{}}]}}"#,
];

fn import_calling(vault: &mut Vault, source: Id, turns: usize) -> Ran {
    run(
        vault,
        source,
        CALLING[..turns].join("\n").as_bytes(),
        Some("s-1"),
    )
}

fn calls(vault: &mut Vault, document: Id) -> (Vec<FoundCall>, Vec<(RowKey, Row)>) {
    let ReadAnswer::Found(found) = read(vault, Read::Found { document }) else {
        panic!("the found calls were asked for")
    };
    let mut rows = vault.rows_and_reopen();
    rows.retain(|(key, _)| key.table == kinds::FOUND_CALL);
    (found, rows)
}

fn grown_while_calling(vault: &mut Vault) -> (Id, Id, Id) {
    done(
        vault.set(None, keys::TOOLS_LAND, Value::Bool(true)),
        &keys::TOOLS_LAND,
    );
    let source = attach(vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let first = import_calling(vault, source, 2);
    let document = only_document(vault, first.batch);
    let grew = import_calling(vault, source, 4);
    assert_eq!(grew.grown, 1, "the one document grew");
    let (found, rows) = calls(vault, document);
    let call = |turn, tool: &str| FoundCall {
        turn,
        tool: tool.into(),
    };
    assert_eq!(found, [call(0, "tides.read"), call(3, "mail.message.send")]);
    assert_eq!(rows.len(), 2, "each call is one stored row");
    (source, document, grew.batch)
}

#[test]
fn prune_cut_found_calls_undo_of_grow_deletes_only_found_calls_past_the_cut() {
    let mut vault = installed();
    let (source, document, grew) = grown_while_calling(&mut vault);
    let at_four = turns(&mut vault, document).turns;
    let (found, rows) = calls(&mut vault, document);

    let undone: Undone = vault.owner(verbs::BATCH_UNDO, &BatchNamed { batch: grew }, home());
    assert!(undone.kept_edited.is_empty(), "nobody edited the document");
    let left = turns(&mut vault, document).turns;
    assert_eq!(left, at_four[..2], "the document is its two turns again");
    let (found_now, rows_now) = calls(&mut vault, document);
    assert_eq!(found_now, found[..1], "the call of turn 3 went with it");
    assert_eq!(rows_now, rows[..1], "turn 0's row is untouched");

    let again = import_calling(&mut vault, source, 4);
    assert_eq!(again.grown, 1, "the same document grows again");
    assert_eq!(turns(&mut vault, document).turns, at_four);
    assert_eq!(calls(&mut vault, document).0, found, "both calls are back");
}

#[test]
fn prune_cut_found_calls_edited_grown_document_keeps_its_found_calls_on_undo() {
    let mut vault = installed();
    let (_, document, grew) = grown_while_calling(&mut vault);
    let before = calls(&mut vault, document);
    let edit = DocumentEditForm::replace(
        EntityId(document),
        "The pilot boards at eight.".into(),
        None,
        Source::UserStated,
        Vec::new(),
    );
    done(
        vault.call_at(None, EDIT_DOCUMENT, &edit, home()),
        &EDIT_DOCUMENT,
    );

    let undone: Undone = vault.owner(verbs::BATCH_UNDO, &BatchNamed { batch: grew }, home());
    assert_eq!(undone.kept_edited, [document], "the answer names it");
    assert_eq!(calls(&mut vault, document), before, "both rows stand");
}
