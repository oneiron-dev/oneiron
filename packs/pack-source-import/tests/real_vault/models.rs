//! The model under a history's turns and the owner's exchanges (continuity plan, run R2): the model each reply was
//! written by is kept beside the document, never in it; the pairs name the owner's turn, the reply and the owner's
//! next turn by segment ids.

use crate::fixtures::{attach, documents_of, home, installed, read, run, stored_documents, turns};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_source_import::forms::{Adapter, Counts, Format, Pair, Read, ReadAnswer};
use pack_source_import::{PACK, kinds};
use proofs_host::done;

/// A Claude Code session log of `(speaker, words, model)` lines, each line the child of the one before.
pub(crate) fn session_log(lines: &[(&str, &str, Option<&str>)]) -> String {
    let line = |(n, (speaker, words, model)): (usize, &(&str, &str, Option<&str>))| {
        let parent = n.checked_sub(1).map(|before| format!("t-{before}"));
        let at = format!("2026-09-20T10:{n:02}:00Z");
        let message = match model {
            Some(model) => serde_json::json!({"role": speaker, "model": model, "content": [{"type": "text", "text": words}]}),
            None => serde_json::json!({"role": speaker, "content": words}),
        };
        serde_json::json!({"type": speaker, "uuid": format!("t-{n}"), "parentUuid": parent, "sessionId": "s-1", "timestamp": at, "message": message}).to_string()
    };
    lines.iter().enumerate().map(line).collect::<Vec<_>>().join("\n")
}

const SWITCHED: [(&str, &str, Option<&str>); 4] = [
    ("user", "Write the harbour note", None),
    ("assistant", "Here is a long harbour note with every berth named.", Some("stand-in-model-a")),
    ("user", "Now the tide table", None),
    ("assistant", "High water at six.", Some("stand-in-model-b")),
];

/// The model reads back per turn: each reply with the model the source stated for it, across a switch of the model
/// mid-session; the owner's turns state none.
#[test]
fn the_model_reads_back_per_turn_across_a_switch_of_the_model_mid_session() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let ran = run(&mut vault, source, session_log(&SWITCHED).as_bytes(), Some("s-1"));
    let thread = documents_of(&mut vault, ran.batch)[0];
    let seen = turns(&mut vault, thread);
    let models: Vec<Option<&str>> = seen.turns.iter().map(|turn| turn.model.as_deref()).collect();
    assert_eq!(models, [None, Some("stand-in-model-a"), None, Some("stand-in-model-b")]);
    let segments: std::collections::BTreeSet<&str> = seen.turns.iter().map(|turn| turn.segment.as_str()).collect();
    assert_eq!(segments.len(), 4, "each turn has its own segment id");
}

/// A history landed before its models were stated (its source stated none, as every history landed before the side
/// list was) reads with none. A re-import of it that states them keeps the document: the same row at the same
/// version with the same bytes, no second version, and the models read back beside it.
#[test]
fn a_history_landed_without_its_models_reads_with_none_and_a_reimport_that_states_them_keeps_the_documents_version_and_bytes() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let unstated: Vec<(&str, &str, Option<&str>)> = SWITCHED.iter().map(|(speaker, words, _)| (*speaker, *words, None)).collect();
    let first = run(&mut vault, source, session_log(&unstated).as_bytes(), Some("s-1"));
    let thread = documents_of(&mut vault, first.batch)[0];
    assert!(turns(&mut vault, thread).turns.iter().all(|turn| turn.model.is_none()), "a history whose source stated no model reads with none");
    let document_row = |vault: &mut proofs_host::Vault| {
        let key = RowKey::by_id(TABLE_ENTITY, thread);
        let row = vault.stored_rows().into_iter().find(|(stored, _)| *stored == key).map(|(_, row)| (row.version(), row.body.clone()));
        vault.reopen();
        row.expect("the document stands")
    };
    let before = document_row(&mut vault);

    let again = run(&mut vault, source, session_log(&SWITCHED).as_bytes(), Some("s-1"));
    assert_eq!(again.counts, Counts { seen: 1, known: 1, ..Counts::default() }, "the same turns: known, nothing lands");
    assert_eq!(document_row(&mut vault), before, "the document keeps its version and its bytes");
    assert_eq!(stored_documents(&mut vault).len(), 1, "no second version of the document");
    let models: Vec<Option<String>> = turns(&mut vault, thread).turns.into_iter().map(|turn| turn.model).collect();
    assert_eq!(models, [None, Some("stand-in-model-a".into()), None, Some("stand-in-model-b".into())], "the models a re-import states read back beside it");
}

/// The pairs of a session with a correction: the owner's turn, the reply, and the owner's next turn, which is the
/// correction for the first reply. An owner's last turn with no reply makes no pair; a reply the owner never
/// answered has no next turn.
#[test]
fn the_pairs_of_a_session_with_a_correction_name_the_correction_as_the_next_turn() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let corrected = [
        ("user", "Write the harbour note", None),
        ("assistant", "Here is a long harbour note with every berth named.", Some("stand-in-model-a")),
        ("user", "No, shorter: two lines.", None),
        ("assistant", "Harbour open. Berths four and six free.", Some("stand-in-model-a")),
        ("user", "Good, keep that length.", None),
        ("assistant", "Noted.", Some("stand-in-model-a")),
    ];
    let ran = run(&mut vault, source, session_log(&corrected).as_bytes(), Some("s-1"));
    let thread = documents_of(&mut vault, ran.batch)[0];
    let seen = turns(&mut vault, thread).turns;
    let ReadAnswer::Pairs(pairs) = read(&mut vault, Read::Pairs { document: thread }) else { panic!("pairs") };
    let model = Some("stand-in-model-a".to_owned());
    let segment = |n: usize| seen[n].segment.clone();
    assert_eq!(
        pairs.pairs,
        [
            Pair { asked: segment(0), said: segment(1), next: Some(segment(2)), model: model.clone() },
            Pair { asked: segment(2), said: segment(3), next: Some(segment(4)), model: model.clone() },
            Pair { asked: segment(4), said: segment(5), next: None, model },
        ]
    );
    let next = &pairs.pairs[0].next;
    assert_eq!(seen.iter().find(|turn| Some(&turn.segment) == next.as_ref()).map(|turn| turn.text.as_str()), Some("No, shorter: two lines."), "the first reply's next turn is the owner's correction");
}

/// An erased turn takes its side-list entry: the erase of the document its turns are in leaves no row that names the
/// model a turn was written by, with the body switched off, after a read whose answer named it.
#[test]
fn an_erased_turn_takes_its_side_list_entry() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let ran = run(&mut vault, source, session_log(&SWITCHED).as_bytes(), Some("s-1"));
    let thread = documents_of(&mut vault, ran.batch)[0];
    // A read whose answer names the model: the Gate must keep no copy of it.
    assert_eq!(turns(&mut vault, thread).turns[3].model.as_deref(), Some("stand-in-model-b"));
    let holding = |vault: &mut proofs_host::Vault| {
        let tables = vault.tables_holding(b"stand-in-model-b");
        vault.reopen();
        tables
    };
    assert_eq!(holding(&mut vault), [format!("{0} ({0})", kinds::LANDED.as_str())], "the model is kept in the side list under the document and nowhere else");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, thread), home());
    assert_eq!(holding(&mut vault), Vec::<String>::new(), "the erase took the side list with the document, the body switched off");
}
