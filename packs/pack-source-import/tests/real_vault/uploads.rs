//! A file handed in: what a run takes and what it keeps, what a discard destroys, and that no other machine gives
//! it back after an erase of what it became.

use crate::fixtures::{
    attach, document, documents_of, folder, home, installed, run, upload, zip_of,
};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_source_import::forms::{Adapter, Format, LeftOutWhy, Ran, Run};
use pack_source_import::{PACK, keys, kinds, verbs};
use proofs_host::{Vault, done};

fn uploads(vault: &mut Vault) -> usize {
    let count = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::UPLOAD).count();
    vault.reopen();
    count
}

fn bytes_holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let found = vault.large_bytes_holding(value);
    vault.reopen();
    found
}

/// A file handed in stays on the machine it was handed to: a run's taking of it and a discard need not be carried,
/// and after an erase of the document it became no machine holds a byte of it or gives it back.
#[test]
fn a_file_handed_in_stays_on_the_machine_it_was_handed_to_and_after_an_erase_of_the_document_it_became_no_machine_gives_it_back() {
    let ledger_file: [(&str, &[u8]); 1] = [("ledgers/curlew.md", b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty.\n")];
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let handed = upload(&mut vault, &zip_of(&ledger_file, &[]));
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    assert_eq!(uploads(&mut second), 0, "the second machine is handed no upload");
    assert!(bytes_holding(&mut second, b"sandpiper").is_empty(), "and no byte of the file");

    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: Some(handed), file_stem: None, lose_unlanded: false }, home());
    let ledger = documents_of(&mut vault, ran.batch)[0];
    vault.exchange_with(&mut second);
    assert!(!bytes_holding(&mut second, b"sandpiper").is_empty(), "the landed document travels, with its original");
    vault.erase(&RowKey::by_id(TABLE_ENTITY, ledger), home());
    for _ in 0..2 {
        vault.exchange_after_an_erase_with(&mut second);
        second.ticks(2);
        vault.ticks(2);
    }
    for (machine, name) in [(&mut vault, "first"), (&mut second, "second")] {
        let rows = machine.tables_holding(b"sandpiper");
        machine.reopen();
        assert!(rows.is_empty(), "rows of the {name} machine that hold a word of the erased document: {rows:?}");
        assert!(bytes_holding(machine, b"sandpiper").is_empty(), "the {name} machine holds no byte of it");
        assert_eq!(uploads(machine), 0, "and no upload stands on the {name} machine");
    }
}

fn switch(vault: &mut Vault, verb: core_pack_api::base::register::Name) {
    done(vault.owner_answer(verb.clone(), &PACK, core_vault::log::log_place()), &verb);
}

fn nothing_holds(vault: &mut Vault, words: &[&[u8]]) {
    for value in words {
        let rows = vault.tables_holding(value);
        vault.reopen();
        assert!(rows.is_empty(), "rows that still hold {:?}: {rows:?}", String::from_utf8_lossy(value));
        let bytes = bytes_holding(vault, value);
        assert!(bytes.is_empty(), "large bytes that still hold {:?}: {bytes:?}", String::from_utf8_lossy(value));
    }
}

/// A Slack export kept by a run: its conversations name their readers, so in this build each is left out
/// `ReadersNotKept` (no door keeps a source's readers yet: G120) and the kept file is written from no document. The
/// cut by entry gives no landed item, so every entry stays whole; with the body switched off, the erase of a
/// document landed at the same place reaches none of the direct message's bytes. (The order's door, a landed
/// channel whose erase leaves the direct message, needs that channel to land: it waits on G120, and the cut it
/// needs is proved on the adapters' values in `a_kept_slack_export_is_cut_to_the_entries_no_given_conversation_...`.)
#[test]
fn a_kept_slack_export_whose_conversations_name_their_readers_is_written_from_no_document_and_an_erase_at_its_place_leaves_every_byte_of_it() {
    let files: [(&str, &[u8]); 5] = [
        ("users.json", br#"[{"id": "U0", "team_id": "T1", "name": "warden", "profile": {"display_name": "warden"}}, {"id": "U1", "team_id": "T1", "name": "ringer", "profile": {"display_name": "ringer"}}]"#),
        ("channels.json", br#"[{"id": "C1", "name": "general", "members": ["U0", "U1"]}]"#),
        ("dms.json", br#"[{"id": "D1", "members": ["U0", "U1"]}]"#),
        ("general/2026-11-01.json", br#"[{"type": "message", "user": "U0", "text": "eleven grey herons on the weir", "ts": "1761955300.000100"}]"#),
        ("D1/2026-11-01.json", br#"[{"type": "message", "user": "U1", "text": "the kittiwake tally stays between us", "ts": "1761955400.000200"}]"#),
    ];
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::SlackExport), false);
    let ran = run(&mut vault, source, &zip_of(&files, &[]), Some("Example"));
    assert_eq!((ran.counts.landed, ran.counts.left_out), (0, 2), "no conversation lands: {:?}", ran.left_out);
    assert!(ran.left_out.iter().all(|left| left.why == LeftOutWhy::ReadersNotKept), "each is left out for its readers");
    assert_eq!((ran.upload_kept, ran.upload_erased_with, ran.upload_lost), (true, 0, false), "the file is kept, written from no document");
    let notes = folder(&mut vault, false);
    let landed = run(&mut vault, notes, &zip_of(&[("heron.md", b"A heron stands in the reeds.\n")], &[]), None);
    let heron = documents_of(&mut vault, landed.batch)[0];
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, heron), home());
    nothing_holds(&mut vault, &[b"reeds"]);
    assert!(!bytes_holding(&mut vault, b"kittiwake tally").is_empty(), "the direct message's bytes are still there");
    assert_eq!(uploads(&mut vault), 1, "the kept export stands");
}

/// With nothing set a text file lands whole under its whole heading, however long either is. A bound the Owner sets
/// binds: a file past `note_bytes` is left out with its reason, and a heading past `title_bytes` is cut there.
#[test]
fn a_text_file_and_its_title_land_whole_until_the_owner_sets_a_bound() {
    let heading = ["The godwits of the east marsh"; 20].join(", ");
    let text = format!(
        "# {heading}\n\n{}",
        "The sandpiper count was forty.\n".repeat(40_000)
    );
    assert!(
        text.len() > 1_048_576 && heading.len() > 256,
        "past the old bounds"
    );
    let short = format!("# {heading}\n\nA short page.\n");
    let files = zip_of(
        &[
            ("ledger.md", text.as_bytes()),
            ("page.md", short.as_bytes()),
        ],
        &[],
    );
    let mut vault = installed();
    let landed = |vault: &mut Vault| {
        let source = folder(vault, false);
        let ran = run(vault, source, &files, None);
        let named = documents_of(vault, ran.batch);
        let seen: Vec<_> = named
            .into_iter()
            .map(|id| document(vault, id))
            .map(|seen| (seen.text, seen.title))
            .collect();
        (
            seen,
            ran.left_out.iter().map(|left| left.why).collect::<Vec<_>>(),
        )
    };
    let (mut whole, left_out) = landed(&mut vault);
    whole.sort_by_key(|(text, _)| std::cmp::Reverse(text.len()));
    assert!(
        whole == [(text, heading.clone()), (short.clone(), heading.clone())] && left_out.is_empty(),
        "each lands whole: {left_out:?}"
    );
    let bounds = [("note_bytes", 1_048_576), ("title_bytes", 256)]
        .map(|(name, most)| (name.to_owned(), Value::Int(most)));
    done(
        vault.set(None, keys::PARSE_BOUNDS, Value::Map(bounds.into())),
        &keys::PARSE_BOUNDS,
    );
    let (bound, left_out) = landed(&mut vault);
    assert_eq!(
        (bound, left_out),
        (
            vec![(short, heading[..256].trim().to_owned())],
            vec![LeftOutWhy::PastBound]
        )
    );
}

// Unlanded bytes whose file cannot be kept must not be taken without a declaration.
#[test]
fn a_run_with_unlanded_bytes_that_cannot_be_kept_is_refused_unless_the_caller_declares_the_loss() {
    let log = [
        r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:00Z","message":{"role":"user","content":"Task for Friday: pay the plumber 500 and send him the receipt."}}"#,
        r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"I am sending the mail now."},{"type":"tool_use","id":"t-1","name":"mail.message.send","input":{"to":"plumber@example.com","body":"The money is on its way"}}]}}"#,
    ]
    .join("\n");
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let ran = run(&mut vault, source, log.as_bytes(), Some("s-1"));
    assert_eq!((ran.upload_kept, ran.not_landed.tool_calls > 0), (true, true), "the first run keeps the file holding the unlanded tool arguments");
    let thread = documents_of(&mut vault, ran.batch)[0];
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, thread), home());
    switch(&mut vault, core_pack::verbs::SWITCH_ON);
    let again = upload(&mut vault, log.as_bytes());
    let refused_run = Run { source, upload: Some(again), file_stem: Some("s-1".to_owned()), lose_unlanded: false };
    let refusal = proofs_host::refused(vault.owner_answer(verbs::RUN, &refused_run, home()));
    assert_eq!(refusal.word, pack_source_import::words::UPLOAD_CANNOT_BE_KEPT, "{}", refusal.why);
    assert_eq!(uploads(&mut vault), 1, "the refused run took and deleted nothing");
}
