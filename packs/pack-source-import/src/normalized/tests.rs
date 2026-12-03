// PORTED FROM crates/oneiron/src/ingest/tests.rs @ fc850abbb26
//! The meeting transcript's refusals, as the old ingest tests held them (through the registry there, through the
//! source itself here).

use super::*;

/// A minimal valid artifact, so a test can mutate exactly the field it probes.
fn meeting_transcript_json(overrides: &[(&str, &str)]) -> String {
    let mut document = format!(
        r#"{{
          "schema": "{MEETING_TRANSCRIPT_SCHEMA_V1}",
          "recording": {{
            "recording_id": "sha256:rec",
            "source_name": "m.mp4",
            "source_sha256": "aa",
            "canonical_pcm_sha256": "bb",
            "capture_started_at": 1000,
            "duration_ms": 60000,
            "language_hint": null
          }},
          "producer": {{
            "asr_model": "m",
            "aligner_model": "a",
            "vad_model": "v",
            "glossary_sha256": "cc"
          }},
          "packs": [],
          "words": [{{"word_id": "word-000001", "pack_id": "pack-0001",
            "start_ms": 0, "end_ms": 500, "text": "hi", "confidence": null,
            "speaker_cluster": null, "speaker_ref": null}}],
          "turns": [{{"turn_id": "turn-0001", "start_ms": 2000, "end_ms": 5000,
            "text": "Hello there.", "source_word_ids": ["word-000001"],
            "speaker_cluster": "spk-1", "speaker_ref": null}}],
          "cleanup": {{"status": "skipped"}},
          "note_fallback": {{"title": "Meeting transcript", "body": "Hello there."}},
          "diarization": null,
          "identity": null
        }}"#
    );
    for (from, to) in overrides {
        assert!(document.contains(from), "override target not found: {from}");
        document = document.replace(from, to);
    }
    document
}

#[test]
fn meeting_transcript_rejects_an_unsupported_schema_version() {
    let err = MeetingTranscriptSource
        .normalize(
            &meeting_transcript_json(&[(
                "\"oneiron.meeting_transcript.v1\"",
                "\"oneiron.meeting_transcript.v2\"",
            )]),
        )
        .expect_err("unknown schema version must fail");

    assert_eq!(
        err,
        IngestError::UnsupportedSchema {
            source_id: MEETING_TRANSCRIPT_SOURCE_ID,
            expected: MEETING_TRANSCRIPT_SCHEMA_V1,
            found: "oneiron.meeting_transcript.v2".to_owned(),
        }
    );
}

#[test]
fn meeting_transcript_rejects_a_turn_citing_an_unknown_word() {
    let err = MeetingTranscriptSource
        .normalize(
            &meeting_transcript_json(&[(
                r#""source_word_ids": ["word-000001"]"#,
                r#""source_word_ids": ["word-999999"]"#,
            )]),
        )
        .expect_err("dangling word reference must fail");

    assert_eq!(
        err,
        IngestError::UnknownWordReference {
            source_id: MEETING_TRANSCRIPT_SOURCE_ID,
            turn_id: "turn-0001".to_owned(),
            word_id: "word-999999".to_owned(),
        }
    );
}

#[test]
fn meeting_transcript_rejects_duplicate_turn_ids() {
    let duplicated = meeting_transcript_json(&[(
        r#""turns": [{"turn_id": "turn-0001", "start_ms": 2000, "end_ms": 5000,"#,
        r#""turns": [{"turn_id": "turn-0001", "start_ms": 0, "end_ms": 1000,
            "text": "First.", "source_word_ids": [], "speaker_cluster": null,
            "speaker_ref": null},
          {"turn_id": "turn-0001", "start_ms": 2000, "end_ms": 5000,"#,
    )]);

    let err = MeetingTranscriptSource
        .normalize(&duplicated)
        .expect_err("duplicate turn ids must fail");

    assert_eq!(
        err,
        IngestError::DuplicateId {
            source_id: MEETING_TRANSCRIPT_SOURCE_ID,
            kind: "turn",
            id: "turn-0001".to_owned(),
        }
    );
}

#[test]
fn meeting_transcript_rejects_a_capture_time_that_overflows_occurred_at() {
    let err = MeetingTranscriptSource
        .normalize(
            &meeting_transcript_json(&[(
                "\"capture_started_at\": 1000",
                &format!("\"capture_started_at\": {}", u64::MAX),
            )]),
        )
        .expect_err("u64::MAX-adjacent capture time must reject, not wrap");

    assert!(
        matches!(
            err,
            IngestError::TimestampOverflow {
                source_id: MEETING_TRANSCRIPT_SOURCE_ID,
                ..
            }
        ),
        "got {err:?}"
    );
}

/// A dropped transcript becomes one session with turns, with its stated speakers and times; one with no turn in it
/// is a note; one with nothing in it is refused.
#[test]
fn a_dropped_transcript_is_turns_or_a_note() {
    let parsed = parse_file_drop_transcript("[1000] Chair: Shall we start?\n\n[4000] Keeper: Yes.\nno colon here\n").unwrap();
    let TranscriptParse::Turns(transcript) = parsed else { panic!("turns") };
    assert_eq!((transcript.claimed_started_ms, transcript.claimed_ended_ms), (Some(1000), Some(4000)));
    let speakers: Vec<_> = transcript.turns.iter().map(|turn| turn.speaker_label.as_deref()).collect();
    assert_eq!(speakers, [Some("Chair"), Some("Keeper"), None]);
    assert_eq!(
        parse_file_drop_transcript("Notes:\n").unwrap(),
        TranscriptParse::NoteFallback { text: "Notes:".into() }
    );
    assert!(matches!(parse_file_drop_transcript(" \n "), Err(IngestError::EmptyText { line: 1, .. })));
}

/// A set of documents lands with stable ids of its segments: the same unit names the same block on every import,
/// a repeated unit is told apart by its occurrence, and a unit past the bound is pieces that join back to it.
#[test]
fn a_documents_segments_have_stable_ids() {
    let text = "# One\n\nSame words.\n\nSame words.";
    let first = docs_semantic_segments(text);
    assert_eq!(first, docs_semantic_segments(&format!("\u{feff}{}", text.replace('\n', "\r\n"))));
    assert_eq!(first.len(), 3);
    assert_eq!(first[1].block.split(':').nth(1), Some("0"));
    assert_eq!(first[2].block.split(':').nth(1), Some("1"));
    assert_eq!(first[1].block.split(':').next(), first[2].block.split(':').next());
    let long = "word ".repeat(DOCS_SEGMENT_MAX_BYTES / 4);
    let pieces = docs_semantic_segments(&long);
    assert!(pieces.len() > 1 && pieces.iter().all(|piece| piece.text.len() <= DOCS_SEGMENT_MAX_BYTES));
    assert_eq!(pieces.iter().map(|piece| piece.text.as_str()).collect::<String>(), long);
}

/// A page id held twice and a project id that is not an id are refused before anything lands.
#[test]
fn a_documents_export_with_a_page_twice_is_refused() {
    let export = |project: &str| {
        format!(
            r#"{{"corpus_id": "c", "project_id": "{project}", "registry": {{}},
              "pages": [{{"page_id": "p", "path": "a.md", "text": "A"}}, {{"page_id": "p", "path": "b.md", "text": "B"}}]}}"#
        )
    };
    assert_eq!(
        DocsExportSource.normalize(&export(&"ab".repeat(16))),
        Err(IngestError::DuplicateId { source_id: DOCS_EXPORT_SOURCE_ID, kind: "page", id: "p".into() })
    );
    assert!(matches!(
        DocsExportSource.normalize(&export("not-an-id")),
        Err(IngestError::InvalidDocumentField { ref path, .. }) if path == "project_id"
    ));
}
