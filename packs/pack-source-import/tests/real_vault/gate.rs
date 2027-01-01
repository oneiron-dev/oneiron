use crate::fixtures::{
    attach, desk, document, documents_of, elsewhere, folder, home, installed, installed_with,
    mail_log, only_document, request, run, stored_documents, turns, upload, zip_of,
};
use pack_source_import::forms::{Adapter, Attach, Counts, Format, Ran, Read, ReadAnswer, SourceStated, UploadPut, Uploaded};
use pack_source_import::{keys, receipts, verbs, words};
use proofs_host::{decode, done, refused};

const THREE_FILES: [(&str, &[u8]); 3] = [("notes/heron.md", b"---\ntitle: The heron\n---\nA heron stands in the reeds.\n"), ("notes/otter.txt", b"An otter crosses the weir.\n"), ("plover.markdown", b"# The plover\n\nA plover runs on the shingle.\n")];

#[test]
fn a_folder_of_text_files_is_imported_into_a_private_place_each_file_is_one_row_and_a_second_run_lands_nothing() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let archive = zip_of(&THREE_FILES, &[]);
    let first = run(&mut vault, source, &archive, None);
    assert_eq!(first.counts, Counts { seen: 3, landed: 3, ..Counts::default() }, "each file is one item");
    assert!(first.complete && first.left_out.is_empty());
    assert_eq!(stored_documents(&mut vault), ["The heron", "The plover", "otter"], "each file is one row, titled by its front matter, its heading or its name");
    let landed = documents_of(&mut vault, first.batch);
    assert_eq!(landed.len(), 3);
    let heron = landed.iter().map(|id| document(&mut vault, *id)).find(|seen| seen.title == "The heron").expect("the heron's document");
    assert!(heron.text.contains("A heron stands in the reeds.") && !heron.of_turns && !heron.segments.is_empty());
    assert_eq!(heron.imported_by, vault.owner_person().0, "the stamp names the importer");

    // The same folder again: nothing lands, and the receipt says so.
    let upload = upload(&mut vault, &archive);
    let (bytes, receipt) = done(vault.owner_answer(verbs::RUN, &request(source, Some(upload), None), home()), &verbs::RUN);
    let second: Ran = decode(&bytes);
    assert_eq!(second.counts, Counts { seen: 3, known: 3, ..Counts::default() }, "a second run lands nothing");
    assert_eq!(receipt.word, Some(receipts::KNOWN));
    assert_eq!(stored_documents(&mut vault).len(), 3, "no row twice");
    // A place the import was not made at holds nothing of it.
    let ReadAnswer::Sources(there) = vault.owner(verbs::READ, &Read::Sources, elsewhere()) else { panic!("sources") };
    assert!(there.is_empty(), "the import is at its own place alone");

    // The importer's own desk in the study, and a second member of the vault at another desk of the same study.
    let (mine, theirs) = (desk(b"the importer's desk"), desk(b"another member's desk"));
    let private: SourceStated = vault.owner(verbs::SOURCE_ATTACH, &Attach { adapter: Adapter::Shipped(Format::TextFolder), standing: true }, mine);
    let handed: Uploaded = vault.owner(verbs::UPLOAD_PUT, &UploadPut { bytes: zip_of(&[("diary.md", b"The bittern boomed at dusk.\n")], &[]) }, mine);
    let kept: Ran = vault.owner(verbs::RUN, &request(private.source, Some(handed.upload), None), mine);
    assert_eq!(kept.counts, Counts { seen: 1, landed: 1, ..Counts::default() });
    let ReadAnswer::Items(items) = vault.owner(verbs::READ, &Read::Items { batch: kept.batch }, mine) else { panic!("items") };
    let diary = items[0].document.expect("the diary's document");
    let neighbour = vault.let_in("a member of another place", Some(theirs)).key;
    assert_eq!(refused(vault.call_as(&neighbour, verbs::READ, &Read::Document { document: diary }, mine)).word, core_grant::words::MISSING_POWER, "the reach of that member is not the importer's desk");
    assert_eq!(refused(vault.call_as(&neighbour, verbs::READ, &Read::Document { document: diary }, theirs)).word, words::NO_SUCH_DOCUMENT, "from the other desk the document is not there");
    assert_eq!(decode::<ReadAnswer>(&done(vault.call_as(&neighbour, verbs::READ, &Read::Batches { source: None }, theirs), &verbs::READ).0), ReadAnswer::Batches(Vec::new()), "nor is its batch");
    let rows = vault.rows_and_reopen();
    let diary: Vec<_> = rows.iter().filter(|(_, row)| proofs_host::holds(&row.body, b"bittern")).collect();
    assert!(!diary.is_empty());
    assert!(diary.iter().all(|(_, row)| row.place == mine));
}

#[test]
fn a_dropped_transcript_lands_as_turns_or_as_a_plain_document() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::Transcript), false);
    let spoken = run(&mut vault, source, b"[1000] Chair: The weir gate sticks.\n[4000] Keeper: I will oil it on Monday.\n", Some("weir-meeting"));
    assert_eq!(spoken.counts.landed, 1);
    let meeting = only_document(&mut vault, spoken.batch);
    let seen = turns(&mut vault, meeting);
    assert_eq!(seen.turns.iter().map(|turn| (turn.speaker.as_str(), turn.at_ms, turn.text.as_str())).collect::<Vec<_>>(), [("Chair", Some(1000), "The weir gate sticks."), ("Keeper", Some(4000), "I will oil it on Monday.")]);
    // A text in which no line holds a turn (a label with nothing said) is one plain document.
    let plain = run(&mut vault, source, b"Minutes:\n", Some("weir-minutes"));
    let minutes = only_document(&mut vault, plain.batch);
    assert!(!document(&mut vault, minutes).of_turns);
    assert_eq!(refused(vault.owner_answer(verbs::READ, &Read::Turns { document: minutes }, home())).word, words::NO_SUCH_DOCUMENT);

}

#[test]
fn with_tasks_installed_a_history_makes_no_task_arms_no_job_and_sends_nothing() {
    let log = mail_log();
    let mut vault = installed_with(pack_tasks::declaration(),pack_tasks::body());
    // With `import.tools.land` on, the found send IS a row of the import.
    done(vault.set(None, keys::TOOLS_LAND, core_pack_api::decls::setting::Value::Bool(true)), &core_pack_api::base::register::Name::new("setting.set"));
    // Look for task and mail rows by table or kind, and for jobs armed by tasks.
    let of_a_pack = |name: &str| name.starts_with("mail.") || name.starts_with("tasks.");
    let theirs = |vault: &mut proofs_host::Vault| -> Vec<(String, Vec<u8>)> {
        let names_a_job = |row: &core_pack_api::rows::store::Row| proofs_host::holds(&row.body, pack_tasks::jobs::WATCH.as_str().as_bytes()) || proofs_host::holds(&row.body, pack_tasks::jobs::ASK_CUTOFF.as_str().as_bytes());
        vault.rows_and_reopen().into_iter().filter(|(key, row)| of_a_pack(key.table.as_str()) || of_a_pack(row.kind.as_str()) || names_a_job(row)).map(|(key, _)| (key.table.as_str().to_owned(), key.key)).collect()
    };
    let before = theirs(&mut vault);
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let ran = run(&mut vault, source, log.as_bytes(), Some("s-1"));
    assert_eq!((ran.counts.landed, ran.not_landed.tool_calls), (1, 1), "the history landed, its send counted");
    let mut receipts = vault.tick_after(pack_source_import::RESCAN_EVERY_MS + 1).receipts;
    receipts.extend(vault.ticks(3));
    let acted: Vec<&str> = receipts
        .iter()
        .map(|receipt| receipt.verb.as_str())
        .filter(|verb| of_a_pack(verb))
        .collect();
    assert!(acted.is_empty(), "no task or mail act follows the import: {acted:?}");
    assert!(!before.is_empty(), "the scan sees the rows that name the task pack's jobs (its installed declaration)");
    assert_eq!(theirs(&mut vault), before, "no task was made, no job of the task pack armed, no row of the mail pack written");
    // No row of a kind of theirs holds a word of the history; the words are stored, in the import's document.
    let rows = vault.rows_and_reopen();
    for words in [b"plumber".as_slice(), b"mail.message.send"] {
        let holding: Vec<String> = rows.iter().filter(|(_, row)| proofs_host::holds(&row.body, words)).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
        assert!(!holding.is_empty(), "the words are stored");
        assert!(holding.iter().all(|row| !row.contains("(mail.") && !row.contains("(tasks.") && !row.starts_with("mail.") && !row.starts_with("tasks.")), "a row of a pack that acts holds a word of the history: {holding:?}");
    }
}

#[test]
fn export_imports_count_skipped_bytes_keep_upload_and_store_ms_timestamps() {
    use pack_source_import::forms::NotLanded;
    use pack_source_import::normalized::ExportLayout as Layout;

    let directory = |content: &str| {
        serde_json::json!({"files": [{"path": "birds.jsonl", "content": content}]}).to_string()
    };
    let hook = directory(concat!(
        r#"{"type":"assistant.message","id":"a","timestamp":"2023-11-14T22:13:20.123Z","#,
        r#""data":{"content":"heron","toolRequests":[{"name":"find","arguments":"marsh"}]}}"#,
        "\n",
        r#"{"type":"tool.execution_complete","data":{"result":"a nest"}}"#,
        "\n",
        r#"{"type":"assistant.reasoning","data":{"text":"near water"}}"#,
    ));
    let memory = directory(
        r#"{"message":{"text":"heron","timestamp":1700000000}}
{"payload":{"location":"marsh"}}"#,
    );
    let log = r#"{"user_name":"reader","chat_metadata":{"location":"marsh"}}
{"is_user":true,"mes":"heron","send_date":"2023-11-14T22:13:20.456Z"}"#;
    let card = r#"{"spec":"chara_card_v2","data":{
        "name":"guide","description":"heron","personality":"quiet","scenario":"marsh"}}"#;
    let mut vault = installed();
    for (layout, input, counts, at_ms) in [
        (
            Layout::HookTranscript,
            hook.as_str(),
            (1, 1, 1),
            Some(1_700_000_000_123),
        ),
        (
            Layout::MemoryDirectory,
            memory.as_str(),
            (0, 0, 1),
            Some(1_700_000_000_000),
        ),
        (
            Layout::CharacterLog,
            log,
            (0, 0, 1),
            Some(1_700_000_000_456),
        ),
        (Layout::CharacterLog, card, (0, 0, 2), None),
    ] {
        let source = attach(&mut vault, Adapter::Shipped(Format::Export(layout)), false);
        let ran = run(&mut vault, source, input.as_bytes(), None);
        let NotLanded {
            tool_calls,
            tool_results,
            other,
        } = ran.not_landed;
        assert_eq!((tool_calls, tool_results, other), counts, "{layout:?}");
        assert!(
            !ran.complete && ran.upload_kept && !ran.upload_lost,
            "{layout:?}"
        );
        assert!(
            !vault.large_bytes_holding(input.as_bytes()).is_empty(),
            "{layout:?}"
        );
        vault.reopen();
        assert_eq!(ran.counts.landed, 1);
        let doc = only_document(&mut vault, ran.batch);
        let seen = turns(&mut vault, doc);
        assert_eq!(seen.turns.len(), 1);
        assert_eq!(seen.turns[0].text, "heron");
        assert_eq!(seen.turns[0].at_ms, at_ms, "{layout:?}");
    }
}

#[test]
fn import_obsidian_markdown_records_frontmatter_type_and_wikilinks() {
    use core_pack_api::rows::memory::EntityBody;
    use pack_source_import::kinds;

    let mut vault = installed();
    let source = folder(&mut vault, false);
    let first = b"---\ntitle: Birds\ntype: index\nextra: '[[yaml]]'\n---\n\
                  [[Heron#words|alias]] ![[Future]] `[[code]]` [[../outside]] [[#local]]";
    let second = format!(
        "---\nmetadata:\n  type: species\n---\n{}",
        "[[Birds]] ".repeat(80)
    );
    let archive = zip_of(
        &[("Birds.md", first), ("Heron.markdown", second.as_bytes())],
        &[],
    );
    let ran = run(&mut vault, source, &archive, None);
    assert_eq!(ran.counts.landed, 2);
    let notes: Vec<_> = vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::DOCUMENT)
        .map(|(_, row)| row.read::<EntityBody>().expect("an import document"))
        .collect();
    assert_eq!(notes.len(), 2, "a missing target is not a new entity");
    let fields = |title: &str| &notes.iter().find(|n| n.label == title).unwrap().fields;
    let birds = fields("Birds");
    assert_eq!(birds["import.form"], "document");
    assert_eq!(birds["import.original_len"], first.len().to_string());
    assert_eq!(birds["type"], "index");
    let links = |title| {
        serde_json::from_str::<Vec<serde_json::Value>>(&fields(title)["import.wikilinks"]).unwrap()
    };
    let named = links("Birds");
    assert_eq!(named.len(), 2);
    assert_eq!(named[0]["target"], "Heron");
    assert_eq!(named[1]["target"], "Future");
    assert_eq!(named[1]["embed"], true);
    assert_eq!(fields("Heron")["type"], "species");
    assert_eq!(links("Heron").len(), 64);
}
