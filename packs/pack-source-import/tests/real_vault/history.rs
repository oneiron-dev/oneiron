//! The history of one item of a source across runs, erases and undos: an undo brings back no word an erase took,
//! batches undone in order walk back one version at a time, and a source that returns to earlier words lands no
//! new document while the earlier one is still stored.

use crate::fixtures::{document, documents_of, home, installed, run, zip_of};
use core_pack_api::base::fingerprint::Id;
use pack_source_import::forms::{BatchNamed, Counts, Undone};
use pack_source_import::verbs;
use proofs_host::Vault;

fn ledger(words: &[u8]) -> Vec<u8> {
    zip_of(&[("ledgers/curlew.md", words)], &[])
}

const MARCH: &[u8] = b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty.\n";
const APRIL: &[u8] = b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty-two.\n";
const MAY: &[u8] = b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was fifty-one.\n";

// Guards against an erasure being undone by the next import run.
#[test]
fn an_erased_document_does_not_land_again_from_its_source_with_the_same_words_or_new_ones() {
    use crate::fixtures::stored_documents;
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::RowKey;
    let mut vault = installed();
    let source = crate::fixtures::folder(&mut vault, true);
    run(&mut vault, source, &ledger(MARCH), None);
    let april = run(&mut vault, source, &ledger(APRIL), None);
    assert_eq!(april.counts, Counts { seen: 1, superseded: 1, ..Counts::default() });
    let erased = documents_of(&mut vault, april.batch)[0];
    vault.erase(&RowKey::by_id(TABLE_ENTITY, erased), home());
    assert_eq!(undo(&mut vault, april.batch).archived, 0, "nothing of the erased version is left to undo");
    let again = run(&mut vault, source, &ledger(APRIL), None);
    assert_eq!(again.counts, Counts { seen: 1, known: 1, ..Counts::default() }, "the erased words do not land again");
    let changed = run(&mut vault, source, &ledger(MAY), None);
    assert_eq!(changed.counts, Counts { seen: 1, known: 1, ..Counts::default() }, "nor do new words for the erased item");
    let held = vault.tables_holding(b"forty-two");
    vault.reopen();
    assert!(held.is_empty(), "rows that hold a word of the erased version: {held:?}");
    assert_eq!(stored_documents(&mut vault), ["Godwit ledger"], "the first version is the one stored row");
}

fn undo(vault: &mut Vault, batch: Id) -> Undone {
    vault.owner(verbs::BATCH_UNDO, &BatchNamed { batch }, home())
}

/// The one document a batch's items name that a read is given, by its text.
fn standing(vault: &mut Vault, batch: Id) -> Vec<String> {
    documents_of(vault, batch).into_iter().map(|id| document(vault, id).text).collect()
}

#[test]
fn read_document_refuses_when_document_head_is_unavailable_while_allowing_empty_text() {
    use core_gate::core_body::part_a::memory::{DocumentEditForm, EDIT_DOCUMENT};
    use core_pack_api::rows::memory::{EntityId, Source};
    use core_pack_api::rows::readers::Readers;
    use pack_source_import::forms::{Read, ReadAnswer};
    use pack_source_import::words;
    use proofs_host::{done, refused};

    let mut vault = installed();
    let source = crate::fixtures::folder(&mut vault, true);
    let ran = run(&mut vault, source, &ledger(MARCH), None);
    let id = documents_of(&mut vault, ran.batch)[0];
    let clear = DocumentEditForm::replace(
        EntityId(id),
        String::new(),
        None,
        Source::UserStated,
        Vec::new(),
    );
    done(vault.call_at(None, EDIT_DOCUMENT, &clear, home()), &EDIT_DOCUMENT);
    let reader = vault.let_in("Ledger reader", Some(home())).key;
    let ask = Read::Document { document: id };
    let ReadAnswer::Document(empty) = vault.done_by(Some(reader), verbs::READ, &ask, home()) else {
        panic!("the cleared document still reads");
    };
    assert!(empty.text.is_empty());

    // Withhold one edit, not the entity: the same reader can still ask about the document.
    let edit = vault
        .stored_rows()
        .into_iter()
        .map(|(key, _)| key)
        .find(|key| key.table.as_str() == "memory.document" && key.key.starts_with(&id.to_stored()))
        .expect("an edit of this document");
    vault.hold_rows(&[edit], Readers::named([]));
    let found = Read::Found { document: id };
    done(vault.call_as(&reader, verbs::READ, &found, home()), &verbs::READ);
    let refusal = refused(vault.call_as(&reader, verbs::READ, &ask, home()));
    assert_eq!(refusal.word, words::NO_SUCH_DOCUMENT);
}

/// Of two items one export gives under one id, the first stands (`LeftOutWhy::Twice` says so): a later one that
/// has no words does not push the earlier, readable one out.
#[test]
fn of_two_items_an_export_gives_under_one_id_the_first_stands_and_a_later_one_with_no_words_does_not_push_it_out() {
    use pack_source_import::forms::{Adapter, Format, LeftOutWhy};
    let export = r#"[{"conversation_id":"c-1","title":"A trip","create_time":1757840000.0,"mapping":{
        "root":{"id":"root","parent":null,"children":["u1"],"message":null},
        "u1":{"id":"u1","parent":"root","children":["a1"],"message":{"id":"u1","author":{"role":"user"},"create_time":1757840010.0,"content":{"content_type":"text","parts":["Is the coast a good day trip?"]},"recipient":"all"}},
        "a1":{"id":"a1","parent":"u1","children":[],"message":{"id":"a1","author":{"role":"assistant"},"create_time":1757840015.0,"content":{"content_type":"text","parts":["Yes, fifteen minutes by train."]},"recipient":"all"}}}},
      {"conversation_id":"c-1","title":"A trip","create_time":1757850000.0,"mapping":{"root":{"id":"root","parent":null,"children":[],"message":null}}}]"#;
    let mut vault = installed();
    let source = crate::fixtures::attach(&mut vault, Adapter::Shipped(Format::ChatgptExport), false);
    let ran = run(&mut vault, source, export.as_bytes(), None);
    assert_eq!(ran.counts, Counts { seen: 1, landed: 1, left_out: 1, ..Counts::default() }, "the first, readable one lands");
    assert_eq!(ran.left_out.iter().map(|left| left.why).collect::<Vec<_>>(), [LeftOutWhy::Twice]);
}

fn handbook(path: &str, text: &str) -> Vec<u8> {
    serde_json::json!({"corpus_id": "handbook", "project_id": "0123456789abcdef0123456789abcdef", "registry": {}, "pages": [{"page_id": "p-1", "path": path, "text": text}]}).to_string().into_bytes()
}

const TIDES: &str = "# Tides\n\nThe tide table hangs by the door.\n\n# Boats\n\nThe skiff is moored at the quay.\n";

#[test]
fn document_segment_ids_stay_stable_when_earlier_heading_is_inserted() {
    use pack_source_import::forms::{Adapter, Format};
    let mut vault = installed();
    let source = crate::fixtures::attach(&mut vault, Adapter::Shipped(Format::DocsExport), true);
    let mut page = |text: &str| {
        let ran = run(&mut vault, source, &handbook("tides.md", text), None);
        let id = documents_of(&mut vault, ran.batch)[0];
        document(&mut vault, id).segments
    };
    let before = page(TIDES);
    let after = page(&format!("# Introduction\n\n{TIDES}"));
    let old = before.last().unwrap();
    let new = after.last().unwrap();
    assert_eq!(old.text, new.text);
    assert_eq!((old.heading.as_str(), new.heading.as_str()), ("2", "3"));
    assert_eq!(old.id, new.id);
}

/// What the source gave is its title too: a page that moves with the same text is a new version under its new
/// title, not called known; the same page again is known.
#[test]
fn a_page_that_moves_with_the_same_text_is_a_new_version_under_its_new_title_and_the_same_page_again_is_known() {
    use pack_source_import::forms::{Adapter, Format};
    let mut vault = installed();
    let source = crate::fixtures::attach(&mut vault, Adapter::Shipped(Format::DocsExport), true);
    assert_eq!(run(&mut vault, source, &handbook("guides/tides.md", TIDES), None).counts.landed, 1);
    let moved = run(&mut vault, source, &handbook("handbook/tides.md", TIDES), None);
    assert_eq!(moved.counts, Counts { seen: 1, superseded: 1, ..Counts::default() }, "the moved page is not called known");
    let now = documents_of(&mut vault, moved.batch)[0];
    assert_eq!(document(&mut vault, now).title, "handbook/tides.md");
    assert_eq!(run(&mut vault, source, &handbook("handbook/tides.md", TIDES), None).counts, Counts { seen: 1, known: 1, ..Counts::default() });
}

/// A tool call found in a history is a row of its own with nothing set. Once the Owner turns `import.tools.land` off
/// it is counted in the run's answer, as it always is, and no row names it.
#[test]
fn a_found_tool_call_lands_as_a_row_until_the_owner_turns_that_off() {
    use core_pack_api::decls::setting::Value;
    use pack_source_import::forms::{Adapter, Format, FoundCall, Read, ReadAnswer};
    use pack_source_import::keys;
    let log = [
        r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:00Z","message":{"role":"user","content":"Tell the ringer."}}"#,
        r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"I am writing to him."},{"type":"tool_use","id":"t-1","name":"mail.message.send","input":{"to":"ringer@example.com"}}]}}"#,
    ]
    .join("\n");
    let mut vault = installed();
    let found = |vault: &mut Vault| {
        let source = crate::fixtures::attach(vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
        let ran = run(vault, source, log.as_bytes(), Some("s-1"));
        assert_eq!(
            ran.not_landed.tool_calls, 1,
            "the call is counted either way"
        );
        let document = documents_of(vault, ran.batch)[0];
        let ReadAnswer::Found(calls) = crate::fixtures::read(vault, Read::Found { document })
        else {
            panic!("the found calls were asked for")
        };
        calls
    };
    assert_eq!(
        found(&mut vault),
        [FoundCall {
            turn: 1,
            tool: "mail.message.send".into()
        }]
    );
    proofs_host::done(
        vault.set(None, keys::TOOLS_LAND, Value::Bool(false)),
        &keys::TOOLS_LAND,
    );
    assert_eq!(found(&mut vault), Vec::new());
}
