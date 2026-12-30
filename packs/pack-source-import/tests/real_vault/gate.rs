//! The sentences of the gate (the brief of source-import, section 6), each as far as the core carries it today.

use crate::fixtures::{attach, document, documents_of, elsewhere, folder, home, installed, run, stored_documents, turns, upload, zip_of};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Axis, Place};
use pack_source_import::forms::{Adapter, Attach, Counts, Format, Ran, Read, ReadAnswer, Run, SourceStated, UploadPut, Uploaded};
use pack_source_import::{declaration, keys, receipts, verbs, words};
use proofs_host::{decode, done, refused};

const THREE_FILES: [(&str, &[u8]); 3] = [("notes/heron.md", b"---\ntitle: The heron\n---\nA heron stands in the reeds.\n"), ("notes/otter.txt", b"An otter crosses the weir.\n"), ("plover.markdown", b"# The plover\n\nA plover runs on the shingle.\n")];

/// Sentence 1, for a folder handed in as a zip archive (the walk of a folder on a disk is the base host's and is
/// not built: the brief's NEW need). "Private" is proved as far as a place goes: what is imported at the importer's
/// own desk is given to no member whose place is another desk of the same study. Among two members of ONE place
/// nothing makes a row the importer's alone yet (the pack's need SI-OWN-ROWS): that half is not proved.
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
    let (bytes, receipt) = done(vault.owner_answer(verbs::RUN, &Run { source, upload: Some(upload), file_stem: None, lose_unlanded: false }, home()), &verbs::RUN);
    let second: Ran = decode(&bytes);
    assert_eq!(second.counts, Counts { seen: 3, known: 3, ..Counts::default() }, "a second run lands nothing");
    assert_eq!(receipt.word, Some(receipts::KNOWN));
    assert_eq!(stored_documents(&mut vault).len(), 3, "no row twice");
    // A place the import was not made at holds nothing of it.
    let ReadAnswer::Sources(there) = vault.owner(verbs::READ, &Read::Sources, elsewhere()) else { panic!("sources") };
    assert!(there.is_empty(), "the import is at its own place alone");

    // The importer's own desk in the study, and a second member of the vault at another desk of the same study.
    let desk = |name: &[u8]| Place { facet: Axis::One(Id::of(crate::fixtures::TEST, &[name])), ..home() };
    let (mine, theirs) = (desk(b"the importer's desk"), desk(b"another member's desk"));
    let private: SourceStated = vault.owner(verbs::SOURCE_ATTACH, &Attach { adapter: Adapter::Shipped(Format::TextFolder), standing: true }, mine);
    let handed: Uploaded = vault.owner(verbs::UPLOAD_PUT, &UploadPut { bytes: zip_of(&[("diary.md", b"The bittern boomed at dusk.\n")], &[]) }, mine);
    let kept: Ran = vault.owner(verbs::RUN, &Run { source: private.source, upload: Some(handed.upload), file_stem: None, lose_unlanded: false }, mine);
    assert_eq!(kept.counts, Counts { seen: 1, landed: 1, ..Counts::default() });
    let ReadAnswer::Items(items) = vault.owner(verbs::READ, &Read::Items { batch: kept.batch }, mine) else { panic!("items") };
    let diary = items[0].document.expect("the diary's document");
    let neighbour = vault.let_in("a member of another place", Some(theirs)).key;
    assert_eq!(refused(vault.call_as(&neighbour, verbs::READ, &Read::Document { document: diary }, mine)).word, core_grant::words::MISSING_POWER, "the reach of that member is not the importer's desk");
    assert_eq!(refused(vault.call_as(&neighbour, verbs::READ, &Read::Document { document: diary }, theirs)).word, words::NO_SUCH_DOCUMENT, "from the other desk the document is not there");
    assert_eq!(decode::<ReadAnswer>(&done(vault.call_as(&neighbour, verbs::READ, &Read::Batches { source: None }, theirs), &verbs::READ).0), ReadAnswer::Batches(Vec::new()), "nor is its batch");
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(rows.iter().filter(|(_, row)| proofs_host::holds(&row.body, b"bittern")).all(|(_, row)| row.place == mine), "every row that holds a word of the diary stands at the importer's desk");
}

/// A dropped transcript is turns or a plain document. A PDF also attaches as shipped.
#[test]
fn a_dropped_transcript_lands_as_turns_or_as_a_plain_document_and_a_pdf_attaches() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::Transcript), false);
    let spoken = run(&mut vault, source, b"[1000] Chair: The weir gate sticks.\n[4000] Keeper: I will oil it on Monday.\n", Some("weir-meeting"));
    assert_eq!(spoken.counts.landed, 1);
    let meeting = documents_of(&mut vault, spoken.batch)[0];
    let seen = turns(&mut vault, meeting);
    assert_eq!(seen.turns.iter().map(|turn| (turn.speaker.as_str(), turn.at_ms, turn.text.as_str())).collect::<Vec<_>>(), [("Chair", Some(1000), "The weir gate sticks."), ("Keeper", Some(4000), "I will oil it on Monday.")]);
    // A text in which no line holds a turn (a label with nothing said) is one plain document.
    let plain = run(&mut vault, source, b"Minutes:\n", Some("weir-minutes"));
    let minutes = documents_of(&mut vault, plain.batch)[0];
    assert!(!document(&mut vault, minutes).of_turns);
    assert_eq!(refused(vault.owner_answer(verbs::READ, &Read::Turns { document: minutes }, home())).word, words::NO_SUCH_DOCUMENT);
    let pdf: SourceStated = vault.owner(
        verbs::SOURCE_ATTACH,
        &Attach {
            adapter: Adapter::Shipped(Format::Pdf),
            standing: false,
        },
        home(),
    );
    assert_eq!(pdf.state, pack_source_import::forms::SourceState::Attached);
}

/// Sentence 9: with tasks installed beside the import, the task and send are history only.
/// No task is made, no job armed, and no task or mail verb called.
#[test]
fn with_tasks_installed_a_history_makes_no_task_arms_no_job_and_sends_nothing() {
    let log = [
        r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:00Z","message":{"role":"user","content":"Task for Friday: pay the plumber 500 and send him the receipt."}}"#,
        r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"I am sending the mail now."},{"type":"tool_use","id":"t-1","name":"mail.message.send","input":{"to":"plumber@example.com","body":"The money is on its way"}}]}}"#,
    ]
    .join("\n");
    let build = proofs_host::Build::default()
        .with_pack(declaration(), pack_source_import::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body());
    let mut vault = proofs_host::Vault::open(build);
    vault.install(&declaration());
    vault.install(&pack_tasks::declaration());
    // With `import.tools.land` on, the found send IS a row of the import.
    done(vault.set(None, keys::TOOLS_LAND, core_pack_api::decls::setting::Value::Bool(true)), &core_pack_api::base::register::Name::new("setting.set"));
    // Look for task and mail rows by table or kind, and for jobs armed by tasks.
    let of_a_pack = |name: &str| name.starts_with("mail.") || name.starts_with("tasks.");
    let theirs = |vault: &mut proofs_host::Vault| -> Vec<(String, Vec<u8>)> {
        let names_a_job = |row: &core_pack_api::rows::store::Row| proofs_host::holds(&row.body, pack_tasks::jobs::WATCH.as_str().as_bytes()) || proofs_host::holds(&row.body, pack_tasks::jobs::ASK_CUTOFF.as_str().as_bytes());
        let rows = vault.stored_rows().into_iter().filter(|(key, row)| of_a_pack(key.table.as_str()) || of_a_pack(row.kind.as_str()) || names_a_job(row)).map(|(key, _)| (key.table.as_str().to_owned(), key.key)).collect();
        vault.reopen();
        rows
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
    let rows = vault.stored_rows();
    vault.reopen();
    for words in [b"plumber".as_slice(), b"mail.message.send"] {
        let holding: Vec<String> = rows.iter().filter(|(_, row)| proofs_host::holds(&row.body, words)).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
        assert!(!holding.is_empty(), "the words are stored");
        assert!(holding.iter().all(|row| !row.contains("(mail.") && !row.contains("(tasks.") && !row.starts_with("mail.") && !row.starts_with("tasks.")), "a row of a pack that acts holds a word of the history: {holding:?}");
    }
}

#[test]
fn import_wires_all_export_layouts_and_ag_ui_source() {
    use pack_source_import::forms::Format::Export;
    use pack_source_import::normalized::ExportLayout as Layout;

    let hook = serde_json::json!({"files": [{
        "path": "work.jsonl",
        "content": r#"{"role":"user","message":{"content":[{"type":"text","text":"<user_query>heron</user_query>"}]}}"#
    }]})
    .to_string();
    let samples = [
        (
            Export(Layout::ConversationTree),
            r#"[{"mapping":{"node":{"message":{"content":{"parts":["heron"]}}}}}]"#,
        ),
        (
            Export(Layout::ConversationMessages),
            r#"[{"chat_messages":[{"text":"heron"}]}]"#,
        ),
        (
            Export(Layout::ActivityTakeout),
            r#"{"activities":[{"title":"heron"}]}"#,
        ),
        (
            Export(Layout::CharacterLog),
            r#"{"is_user":true,"mes":"heron"}"#,
        ),
        (
            Export(Layout::MemoryDirectory),
            r#"{"files":[{"path":"bird.md","content":"heron"}]}"#,
        ),
        (Export(Layout::HookTranscript), hook.as_str()),
        (Export(Layout::Markdown), "# A heron"),
        (
            Export(Layout::Knowledge),
            r#"{"concepts":[{"id":"bird","label":"heron"}]}"#,
        ),
        (
            Export(Layout::AgentArchive),
            r#"{"agents":[{"messages":[{"text":"heron"}]}]}"#,
        ),
        (
            Export(Layout::SessionArchive),
            r#"{"sessions":[{"messages":[{"text":"heron"}]}]}"#,
        ),
        (
            Export(Layout::MemoryArchive),
            r#"{"memories":[{"memory":"heron"}]}"#,
        ),
        (
            Format::AgUiEvents,
            r#"{"type":"TEXT_MESSAGE_CONTENT","delta":"heron"}"#,
        ),
    ];
    let mut vault = installed();
    for (format, input) in samples {
        let source = attach(&mut vault, Adapter::Shipped(format), false);
        let ran = run(&mut vault, source, input.as_bytes(), Some("birds"));
        assert!(ran.complete && ran.left_out.is_empty(), "{format:?}");
        assert_eq!(ran.counts.landed, 1, "{format:?}");
        let id = documents_of(&mut vault, ran.batch)[0];
        let seen = document(&mut vault, id);
        assert!(seen.text.contains("heron"), "{format:?}");
        assert_eq!(seen.of_turns, format != Export(Layout::Knowledge));
    }
    for (layout, input) in [
        (
            Layout::SlackWorkspace,
            r#"{"messages":[{"text":"private"}]}"#,
        ),
        (
            Layout::ConversationTree,
            r#"[{"mapping":{"node":{"message":false}}}]"#,
        ),
    ] {
        let source = attach(&mut vault, Adapter::Shipped(Export(layout)), false);
        let args = Run {
            source,
            upload: Some(upload(&mut vault, input.as_bytes())),
            file_stem: None,
            lose_unlanded: false,
        };
        let refusal = refused(vault.owner_answer(verbs::RUN, &args, home()));
        assert_eq!(refusal.word, words::EXPORT_UNREADABLE);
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
        let doc = documents_of(&mut vault, ran.batch)[0];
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
        .stored_rows()
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::DOCUMENT)
        .map(|(_, row)| row.read::<EntityBody>().expect("an import document"))
        .collect();
    vault.reopen();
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

#[test]
fn import_bounded_pdf_extracts_text_and_refuses_zip_bomb_streams() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::Pdf), false);
    let pdf = |compressed: &[u8]| {
        let plain = br#"% (outside) Tj
BT /F1 12 Tf (first \(page\)) Tj (a\040b) ' 0 0 <6364> " ET"#;
        let mut file = b"%PDF-1.7\n%\x80\x81\x82\x83\n".to_vec();
        let mut xref = String::from("xref\n0 7\n0000000000 65535 f \n");
        let mut object = |n, body: &str, data: Option<&[u8]>| {
            xref.push_str(&format!("{:010} 00000 n \n", file.len()));
            file.extend(format!("{n} 0 obj\n{body}\n").as_bytes());
            if let Some(stream) = data {
                file.extend(b"stream\r\n");
                file.extend(stream);
                file.extend(b"\nendstream\n");
            }
            file.extend(b"endobj\n");
        };
        object(1, "<< /Type /Catalog /Pages 2 0 R >>", None);
        object(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", None);
        object(
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
            /Resources << /Font << /F1 4 0 R >> >> /Contents [5 0 R 6 0 R] >>",
            None,
        );
        object(
            4,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
            None,
        );
        object(5, &format!("<< /Length {} >>", plain.len()), Some(plain));
        object(
            6,
            &format!("<< /Filter /FlateDecode /Length {} >>", compressed.len()),
            Some(compressed),
        );
        let start = file.len();
        file.extend(
            format!("{xref}trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF")
                .as_bytes(),
        );
        file
    };
    // zlib of `BT (second) Tj [<6e6578> -20 (t)] TJ ET`.
    let mut flate = [
        120, 156, 115, 10, 81, 208, 40, 78, 77, 206, 207, 75, 209, 84, 8, 201, 82, 136, 182, 49,
        75, 53, 51, 53, 183, 176, 83, 208, 53, 50, 80, 208, 40, 209, 140, 85, 8, 241, 82, 112, 13,
        1, 0, 215, 217, 10, 52,
    ];
    let ran = run(&mut vault, source, &pdf(&flate), Some("guide"));
    assert_eq!(ran.counts.landed, 1);
    let id = documents_of(&mut vault, ran.batch)[0];
    let seen = document(&mut vault, id);
    assert!(!seen.of_turns);
    assert_eq!(seen.title, "guide");
    assert_eq!(seen.text, "first (page)\na b\ncd\nsecond\nnext");

    // A zlib stream of 4 MiB + 1 spaces. An earlier valid stream must not land alone.
    let mut bomb = vec![
        120, 156, 237, 193, 129, 0, 0, 0, 0, 195, 32, 149, 249, 83, 30, 228, 85, 1,
    ];
    bomb.extend(std::iter::repeat_n(0, 4063));
    bomb.extend([156, 27, 197, 16, 120, 33]);
    flate[46] ^= 1;
    for (data, word) in [
        (pdf(&bomb), words::OVER_CEILING),
        (pdf(&flate), words::INPUT_UNREADABLE),
    ] {
        let args = Run {
            source,
            upload: Some(upload(&mut vault, &data)),
            file_stem: Some("guide".to_owned()),
            lose_unlanded: false,
        };
        assert_eq!(
            refused(vault.owner_answer(verbs::RUN, &args, home())).word,
            word
        );
    }
    assert_eq!(stored_documents(&mut vault), ["guide"]);
}
