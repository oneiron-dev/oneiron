use crate::fixtures::{
    attach, document, home, installed, only_document, read, request, run, turns, upload,
};
use core_pack_api::base::fingerprint::Id;
use pack_source_import::forms::{Adapter, Format, Read, ReadAnswer};
use pack_source_import::normalized::{
    IngestSource, MEETING_TRANSCRIPT_SCHEMA_V1, ProviderSource, ProviderWire,
};
use pack_source_import::{purposes, verbs, words};
use proofs_host::refused;
use serde_json::json;

#[test]
fn all_transcript_formats_land_one_readable_conversation() {
    let meeting = json!({
        "schema": MEETING_TRANSCRIPT_SCHEMA_V1,
        "recording": {"recording_id":"sha256:rec", "source_name":"m.mp4", "source_sha256":"aa",
            "canonical_pcm_sha256":"bb", "capture_started_at":1000, "duration_ms":60000,
            "language_hint":null},
        "producer":{"asr_model":"m","aligner_model":"a","vad_model":"v","glossary_sha256":"cc"},
        "packs":[], "words":[{"word_id":"word-000001","pack_id":"pack-0001","start_ms":0,
            "end_ms":500,"text":"hi","confidence":null,"speaker_cluster":null,"speaker_ref":null}],
        "turns":[{"turn_id":"turn-0001","start_ms":2000,"end_ms":5000,"text":"Hello there.",
            "source_word_ids":["word-000001"],"speaker_cluster":"spk-1","speaker_ref":null}],
        "cleanup":{"status":"skipped"}, "diarization":null, "identity":null,
        "note_fallback":{"title":"Meeting transcript","body":"Hello there."}
    })
    .to_string();
    let codex = r#"{"type":"session_meta","timestamp":"2026-09-20T10:00:00.000Z","payload":{"id":"s-1","timestamp":"2026-09-20T10:00:00.000Z"}}
{"type":"response_item","timestamp":"2026-09-20T10:00:01.000Z","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Hello there, check the parser"}]}}
{"type":"response_item","timestamp":"2026-09-20T10:00:05.000Z","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"The parser is fine."}]}}"#;
    let claude = r#"[{"uuid":"c-1","name":"A chat","created_at":"2026-09-20T10:00:00Z",
        "chat_messages":[
          {"uuid":"m-1","sender":"human","text":"Hello there","created_at":"2026-09-20T10:00:01Z"},
          {"uuid":"m-2","sender":"assistant","text":"Hi","created_at":"2026-09-20T10:00:02Z"}]}]"#;
    let hook = r#"{"role":"user","message":{"content":[{"type":"text","text":"<user_query>Hello there</user_query>"}]}}
{"role":"assistant","message":{"content":[{"type":"text","text":"Here is a plan."}]}}"#;
    let openai = r#"{"messages":[{"role":"user","content":"Hello there"},
        {"role":"assistant","content":"Hi"}]}"#;
    let gemini = r#"{"contents":[{"role":"user","parts":[{"text":"Hello there"}]},
        {"role":"model","parts":[{"text":"Hi"}]}]}"#;
    let lines = r#"{"id":"t-1","speaker":"Chair","text":"Hello there","ts":1000}
{"id":"t-2","speaker":"Keeper","text":"Hi"}"#;
    let step = r#"{"step_index":0,"source":"user","type":"USER_INPUT","status":"DONE","created_at":"2026-09-20T10:00:00Z","content":"hello from antigravity"}"#;
    let mut v = installed();
    for (format, export) in [
        (Format::ClaudeExport, claude),
        (Format::CodexRollout, codex),
        (Format::HookTranscript, hook),
        (Format::OpenaiConversation, openai),
        (Format::GeminiConversation, gemini),
        (Format::JsonlTranscript, lines),
        (Format::MeetingTranscript, &meeting),
        (Format::AntigravityLog, step),
    ] {
        let (stem, phrase) = if format == Format::AntigravityLog {
            ("brain-1", "hello from antigravity")
        } else {
            ("s-1", "Hello there")
        };
        let source = attach(&mut v, Adapter::Shipped(format), false);
        let ran = run(&mut v, source, export.as_bytes(), Some(stem));
        assert_eq!(
            (ran.counts.landed, ran.counts.left_out),
            (1, 0),
            "{format:?}"
        );
        let id = only_document(&mut v, ran.batch);
        let seen = document(&mut v, id);
        assert!(seen.of_turns && seen.text.contains(phrase), "{format:?}");
        let got = turns(&mut v, id).turns;
        assert!(got.iter().any(|t| t.text.contains(phrase)), "{format:?}");
    }
}

#[test]
fn meeting_turns_keep_subsecond_offsets_after_reopening() {
    let meeting = json!({
        "schema": MEETING_TRANSCRIPT_SCHEMA_V1,
        "recording": {"recording_id":"morning", "capture_started_at":1_700_000_000, "duration_ms":3000},
        "words":[],
        "turns":[
            {"turn_id":"a","start_ms":125,"end_ms":900,"text":"Ready?","source_word_ids":[]},
            {"turn_id":"b","start_ms":1750,"end_ms":2200,"text":"Yes","source_word_ids":[]}
        ]
    });
    let mut v = installed();
    let src = attach(&mut v, Adapter::Shipped(Format::MeetingTranscript), false);
    let ran = run(&mut v, src, meeting.to_string().as_bytes(), None);
    v.reopen();
    let id = only_document(&mut v, ran.batch);
    let got = turns(&mut v, id).turns;
    assert_eq!(
        got.iter().map(|t| t.at_ms).collect::<Vec<_>>(),
        [Some(1_700_000_000_125), Some(1_700_000_001_750)]
    );
}

#[test]
fn system_and_messages_share_the_provider_id_or_the_filename() {
    let mut v = installed();
    let source = attach(
        &mut v,
        Adapter::Shipped(Format::AnthropicConversation),
        false,
    );
    for (root, stem, system, question, reply) in [
        (
            None,
            "tides-chat",
            "Answer briefly.",
            "When is high water?",
            Some("At noon."),
        ),
        (
            Some("conv-root-42"),
            "different-file-stem",
            "Answer concisely.",
            "What is the tide?",
            Some("High water at six."),
        ),
        (None, "chat", "Be brief.", "Hello", None),
    ] {
        let mut chat = json!({"system":system,"messages":[{"role":"user","content":question}]});
        if let Some(id) = root {
            chat["id"] = json!(id);
        }
        let mut expected = vec![("system", system), ("user", question)];
        if let Some(text) = reply {
            chat["messages"]
                .as_array_mut()
                .unwrap()
                .push(json!({"role":"assistant","content":text}));
            expected.push(("assistant", text));
        }
        let text = chat.to_string();
        let data = ProviderSource(ProviderWire::Anthropic)
            .normalize(&text)
            .unwrap();
        assert_eq!(data.records.len(), expected.len());
        assert_eq!(data.records[0].source_record_id, "system");
        assert!(data.records.iter().all(|r| r.thread_id.as_deref() == root));

        let ran = run(&mut v, source, text.as_bytes(), Some(stem));
        let ReadAnswer::Items(items) = read(&mut v, Read::Items { batch: ran.batch }) else {
            panic!("expected items")
        };
        let [item]: [_; 1] = items.try_into().unwrap();
        let key = Id::of(
            purposes::ITEM_KEY,
            &[&source.to_stored(), root.unwrap_or(stem).as_bytes()],
        );
        assert_eq!(item.item, key);
        let got = turns(&mut v, item.document.unwrap()).turns;
        let pairs: Vec<_> = got
            .iter()
            .map(|t| (t.speaker.as_str(), t.text.as_str()))
            .collect();
        assert_eq!(pairs, expected);
    }
}

#[test]
fn import_wires_all_export_layouts_and_ag_ui_source() {
    use pack_source_import::forms::Format::Export;
    use pack_source_import::normalized::ExportLayout::*;

    let hook = serde_json::json!({"files": [{
        "path": "work.jsonl",
        "content": r#"{"role":"user","message":{"content":[{"type":"text","text":"<user_query>heron</user_query>"}]}}"#
    }]})
    .to_string();
    let samples = [
        (
            Export(ConversationTree),
            r#"[{"mapping":{"node":{"message":{"content":{"parts":["heron"]}}}}}]"#,
        ),
        (
            Export(ConversationMessages),
            r#"[{"chat_messages":[{"text":"heron"}]}]"#,
        ),
        (
            Export(ActivityTakeout),
            r#"{"activities":[{"title":"heron"}]}"#,
        ),
        (Export(CharacterLog), r#"{"is_user":true,"mes":"heron"}"#),
        (
            Export(MemoryDirectory),
            r#"{"files":[{"path":"bird.md","content":"heron"}]}"#,
        ),
        (Export(HookTranscript), hook.as_str()),
        (Export(Markdown), "# A heron"),
        (
            Export(Knowledge),
            r#"{"concepts":[{"id":"bird","label":"heron"}]}"#,
        ),
        (
            Export(AgentArchive),
            r#"{"agents":[{"messages":[{"text":"heron"}]}]}"#,
        ),
        (
            Export(SessionArchive),
            r#"{"sessions":[{"messages":[{"text":"heron"}]}]}"#,
        ),
        (
            Export(MemoryArchive),
            r#"{"memories":[{"memory":"heron"}]}"#,
        ),
        (
            Format::AgUiEvents,
            r#"{"type":"TEXT_MESSAGE_CONTENT","delta":"heron"}"#,
        ),
    ];
    let mut v = installed();
    for (format, input) in samples {
        let source = attach(&mut v, Adapter::Shipped(format), false);
        let ran = run(&mut v, source, input.as_bytes(), Some("birds"));
        assert!(ran.complete && ran.left_out.is_empty(), "{format:?}");
        assert_eq!(ran.counts.landed, 1, "{format:?}");
        let id = only_document(&mut v, ran.batch);
        let seen = document(&mut v, id);
        assert!(seen.text.contains("heron"), "{format:?}");
        assert_eq!(seen.of_turns, format != Export(Knowledge));
    }
    for (format, input) in [
        (Format::OpenaiConversation, r#"{"messages":7}"#),
        (
            Export(SlackWorkspace),
            r#"{"messages":[{"text":"private"}]}"#,
        ),
        (
            Export(ConversationTree),
            r#"[{"mapping":{"node":{"message":false}}}]"#,
        ),
    ] {
        let source = attach(&mut v, Adapter::Shipped(format), false);
        let args = request(source, Some(upload(&mut v, input.as_bytes())), None);
        let refusal = refused(v.owner_answer(verbs::RUN, &args, home()));
        assert_eq!(refusal.word, words::EXPORT_UNREADABLE);
    }
}
