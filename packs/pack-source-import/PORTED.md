# pack-source-import: the pure parts, ported ahead of the spine

Old paths are relative to the old repository at commit fc850abbb26. `I/` is `crates/oneiron/src/ingest/`. Every module
takes values and gives values: no row, no call of the core, no clock, no random number, no thread, no file, no socket,
no state kept by the process. Hashing goes through the core's one hash of a file's content
(`core_pack_api::base::fingerprint::file_hash`), with the same bytes as the old code, so the ids are the old ones.

Outside crates (each one the old code read with, at the version in the lock): `serde_json` 1 (the workspace's, with
`raw_value` to read an export one conversation at a time), `chrono` =0.4.45 (alloc only: RFC 3339 times, no clock),
`serde_yaml_ng` =0.10.0 (a note's front matter), `zip` =0.6.6 (deflate only: an archive's central directory).

## One line per module

- `ingest_error` | `I/types.rs:45-158` | `IngestError`, `IngestResult<T>` (the old messages) | not kept: the variants
  `UnknownSource`, `OcrUnavailable`, `InvalidIcsDocument` (no registry, OCR or ICS reader here); `thiserror` replaced by
  a hand `Display` (no outside crate for an error).
- `history` (mod.rs) | `I/history/mod.rs:1-414` | `decode_chatgpt_export(&str, usize) ->
  IngestResult<Vec<HistoryConversation>>`, `decode_claude_export(&str, usize) -> IngestResult<Vec<HistoryConversation>>`,
  `decode_claude_code_log(&str, &HistoryFile, usize) -> Vec<HistoryConversation>`,
  `decode_codex_rollout(&str, &HistoryFile, usize) -> Vec<HistoryConversation>`,
  `decode_hook_transcript(&str, &HistoryFile, usize) -> IngestResult<Vec<HistoryConversation>>` (the `usize` is
  `record_bytes`, the value of `import.parse.bounds.record_bytes`; not set by default, and then no record is too large),
  `earliest_first(&mut [HistoryConversation])`, `HistorySkips::add`, the forms `HistoryFile`, `HistoryRole`,
  `HistoryMessage`, `HistoryThreadKind`, `HistoryConversation`, `HistorySharing`, `HistorySharingCounts`,
  `HistoryMember`, `HistoryMemberAddress`, `HistorySkips`, `MAX_RECORD_BYTES`, `DELEGATING_AGENT`, `UNKNOWN_SPEAKER` |
  not kept: the list of six sources in code (`HistorySource`, `ALL`, `parse`, `decode`): the brief replaces it with
  the build's list of fillers, so each format is one named function; `HistoryMember::person` is the PERSON's 16 bytes,
  not the old `EntityId` (the core's id type is the spine's to name); the module list of the landing, ledger, review,
  members, speakers, sharing, hosted and hook-transcript job files (not pure).
- `history::text` | `I/history/text.rs:1-205` | crate-private readers: `json_record`, `export_conversations`,
  `str_field`, `time_ms`, `time_field`, `join_texts` | all kept; the record bound (128 MiB in the old file,
  `MAX_RECORD_BYTES`) is the argument `record_bytes`; the old number binds only while the Setting's row is unreadable.
- `history::tree` | `I/history/tree.rs:1-79` (COPY) | crate-private `threads(&[TreeNode]) -> Vec<Vec<usize>>` | all kept.
- `history::chatgpt` | `I/history/chatgpt.rs:1-213` | through `decode_chatgpt_export` | not kept: a tie of sibling
  order between nodes that have no place in their parent's `children` (and between several roots) falls to the key's
  order, not the export's: the old build read JSON objects in source order (`serde_json` `preserve_order`); turning
  that feature on here would change the order of every JSON object the core writes in a workspace build.
- `history::claude` | `I/history/claude.rs:1-174` | through `decode_claude_export` | all kept.
- `history::claude_code` | `I/history/claude_code.rs:1-537` (COPY; the record bound passed in) | through `decode_claude_code_log` | all kept.
- `history::codex` | `I/history/codex.rs:1-629` | through `decode_codex_rollout` | all kept; the chained id is the
  core's BLAKE3 of the same bytes (`user\0` or `asst\0`, then the previous id), its first 16 bytes in hex.
- `history::copilot` | `I/history/copilot.rs:1-254` (COPY; the record bound passed in) | through `decode_hook_transcript` | all kept.
- `history::cursor` | `I/history/cursor.rs:1-152` (COPY; the record bound passed in) | through `decode_hook_transcript` | all kept.
- `history::slack` | `I/history/slack.rs:1-750` | `decode(&SlackExport, usize) -> IngestResult<SlackWorkspace>` (each
  file of the export read up to `record_bytes`),
  `parse_member_map(&str) -> IngestResult<SlackMemberMap>`, `proposed_map(&[HistoryMember]) -> SlackMemberMap`,
  `said_by(&str) -> String`, `SlackWorkspace::{map_members, member_counts, member_addresses, member_map_document,
  mapped_members}` | the owner's member map is read whatever its size (it is the owner's
  document, not the source's) | not kept: a PERSON in the member map is 32 hex characters read to 16 bytes (either case, as the
  old `EntityId::from_hex`); the old id type's refusal of its reserved ids (all zero, all `ff`, a type byte then
  fifteen `ff`) is the spine's when it makes the bytes a row's id.
- `normalized` (mod.rs) | `I/types.rs:1-44`, `I/registry.rs:118-131` | the trait `IngestSource` (`normalize`,
  `parse_import`, `normalize_binary`), `NormalizedIngestBatch`, `NormalizedIngestRecord`, `NormalizedIngestClaim`,
  `NormalizedIngestNote`, `NormalizedIngestEntity`, `JSONL_TRANSCRIPT_SOURCE_ID`, `MEETING_TRANSCRIPT_SOURCE_ID`,
  `MEETING_TRANSCRIPT_SCHEMA_V1` | not kept: `NormalizedIngestEntity::recognizer_locality` (the picture reader of
  `I/image.rs` is the spine's, through `model-routing`); the registry itself (REWRITE row).
- `normalized::parsed` | `I/parsed.rs:1-66` (COPY) | `ParsedImport`, `ParsedMessage`, `ParsedImport::from_batch` | all kept.
- `normalized::provider` | `I/provider.rs:1-223` | `ProviderSource(ProviderWire)` as an `IngestSource` (OpenAI,
  Anthropic, Gemini conversations) | all kept; the two names are public (the old registry named them from beside).
- `normalized::transcripts` | `I/transcripts.rs:1-439` (COPY) | `JsonlTranscriptSource`, `MeetingTranscriptSource` as
  `IngestSource` | all kept.
- `normalized::exports` | `I/exports.rs:1-634` | `ExportSource { source_id, layout: ExportLayout }` as an
  `IngestSource` (a hook transcript inside an export layout is read whatever its size: the source's trait takes no
  Setting) | not kept: an id the old code made by hashing a revision or a message that has none
  (`serde_json::to_vec` of the value) is a hash of the value with its keys in sorted order, where the old build wrote
  them in source order (the `preserve_order` reason above): such an id differs from the old engine's.
- `normalized::ag_ui` | `I/ag_ui.rs:19-259` | `AgUiSource::decode(&str) -> IngestResult<Vec<AgUiDecodedEvent>>`,
  `AgUiSource` as an `IngestSource`, `AgUiDecodedEvent` and its readers, `AgUiEventLinks`, `AG_UI_SOURCE_ID` | not
  kept: the re-exports of the capture file, its observations and its asset's erase (`I/ag_ui/`, a PORT row with rows).
- `normalized::docs_export` | `I/docs.rs:1-101`, `crates/oneiron-store/src/document_segments.rs:1-85` |
  `docs_semantic_segments(&str) -> Vec<DocsSegment>`, `docs_extraction_id(&str, &str, &str) -> String`,
  `DocsExport::validate`, `DocsExportSource` as an `IngestSource`, `DOCS_SEGMENT_MAX_BYTES`, `ASSET_ENTITY_TYPE`,
  `ASSET_TEXT_ENTITY_TYPE` | not kept: `DocsExport::project_id` is the id's 32 hex characters, checked in `validate`
  (first, as the old read refused it before), not the old `EntityId`; the reserved ids are the spine's to refuse.
- `normalized::file_drop_transcript` | `crates/oneiron/src/calendar/transcript.rs:28-114`, the forms of
  `crates/oneiron-records/src/calendar/transcript.rs:9-23` | `parse_file_drop_transcript(&str) ->
  IngestResult<TranscriptParse>`, `FileDropTranscriptSource` as an `IngestSource`, `ParsedTranscript`,
  `ParsedTranscriptTurn`, `TranscriptParse`, `FILE_DROP_TRANSCRIPT_SOURCE_ID` | all kept; a turn's ordinal past
  `u32::MAX` saturates where the old cast wrapped.
- `note_markdown` | `crates/oneiron-server/src/files_intake/markdown.rs:1-573` | `split_frontmatter(&str) ->
  (Option<&str>, &str)`, `frontmatter(&str) -> Option<Front>`, `wikilinks(&str) -> Vec<Link>`,
  `wikilinks_with_read_ahead(&str) -> (Vec<Link>, usize)` | all kept; the test hook that counted the scan's read-ahead
  in a thread-local under `cfg(test)` is a count the scan returns, and the one-pass case asserts on it.
- `archive_precheck` | `I/archive_precheck.rs:1-545`, `declared_zip_entries` of
  `crates/oneiron-store/src/batch/secret_scan/container/archive.rs:16-24,67-140` | `check_archive<R: Read + Seek>(R,
  ArchiveBounds) -> Result<CheckedArchive<R>, ArchiveRefusal>`, `CheckedArchive::{entries, skipped, into_skipped,
  open_entry, read_entry}`, `refusal_of(io::Error) -> ArchiveRefusal`, `DEFAULT_ARCHIVE_MAX_ENTRIES` | not kept:
  `storage_room` and its walk of the vault's folder on disk (the room is a value the host hands in); the old
  `schemars` derive. The refusal `TooManyEntries` is where the import asks (`import.archive.entries_ask`) and then
  goes on: the ask is the spine's.
- `speech_steps` (mod.rs) | `I/meeting_audio/types.rs:17-47,105-128,206-225`, `I/meeting_audio/error.rs` | `PackBounds`
  (default 250, 90000, 120000: `import.speech.pack_ms`), `AudioError`, `AudioResult<T>`, `Pcm16::duration_ms`, the
  forms `SpeechSpan`, `SourceSpan`, `SpeakerTrack`, `SpeechPack`, `CleanupPolicy`, `LanguageCorrectionRules`,
  `AllowedWordCorrection`, `TranscriptWord`, `TranscriptTurn` | not kept: the host trait, the route, the provenance,
  the bulk import's approval and the evaluation forms, and their refusals (the steps that call a model are
  `model-routing`'s; the approval is Check-in's ask).
- `speech_steps::packing` | `I/meeting_audio/packing.rs:1-154` | `pack_speech(&[SpeechSpan], u64, PackBounds) ->
  AudioResult<Vec<SpeechPack>>`, `packed_audio(&Pcm16, &SpeechPack) -> AudioResult<Pcm16>`, `source_times(&SpeechPack,
  u64, u64) -> AudioResult<(u64, u64)>` | all kept; the three constants are the argument's default.
- `speech_steps::alignment` | `I/meeting_audio/alignment.rs:1-99` (COPY) | `align_words_to_speakers(&mut
  [TranscriptWord], &[SpeakerTrack], u64) -> AudioResult<()>`, `make_turns(&[TranscriptWord]) -> Vec<TranscriptTurn>`
  | all kept.
- `speech_steps::cleanup` | `I/meeting_audio/cleanup.rs:1-178` (COPY) | `validate_cleanup(&str, &str) ->
  AudioResult<()>`, `apply_cleanup(&mut [TranscriptTurn], Vec<String>, &[TranscriptWord], &HashMap<String,
  AcousticCandidate>, Option<&str>, Option<&CleanupPolicy>) -> AudioResult<Vec<AcceptedCorrection>>` | all kept.

## The cases (unit tests, 38)
- `history::tests`: a ChatGPT regeneration with no time does not take the first answer's place (Astra 1310 #4,
  Greptile 1310); an export with no conversations is refused; a Codex item without an event keeps its own words; a
  session log's unreadable line is counted, not fatal; a hook transcript of neither reader is refused with its count;
  earliest first; a record past the Setting's bound is not parsed.
- `history::slack_tests`: the old `crates/oneiron/tests/history_import_slack_decode.rs` (3) and
  `history_import_slack_refusals.rs` (9), whole.
- `normalized::tests`: the meeting transcript's four refusals of `I/tests.rs:264-355`; a dropped transcript is turns,
  a note, or refused; a document's segments have stable ids; a documents export with a page twice is refused.
- `note_markdown::tests`: the old module's own tests, with the one-pass case on the returned count.
- `archive_precheck::tests`: a link and an escaping path skipped and listed; the entry cap before the read; not a zip;
  a read under its bound and its reader's first bytes; the declared count of the end record; overlapping entries and
  an entry that runs into the central directory (CVE-2019-13232's shape), each made by changing one field of an
  honest archive.
- `speech_steps::tests`: the old `I/meeting_audio/tests/algorithms.rs` (2), and the packs cut by the setting's numbers.

## Left for the spine (PORT or COPY rows of the brief's section 3 not taken, with the reason)
- `I/pdf.rs` (174, COPY): the old build read PDFs with a patched copy of lopdf 0.44.0 (a bound on each decoded
  stream, FIX 7654) that crates.io does not have; the read of page pictures becomes a call of `model-routing`.
- `I/history/ledger.rs`, `land.rs`, `land/`, `plan.rs` (landing once for each id of the source): they read and write
  rows (the ledger, the vault); the plan of a dry run reads the ledger.
- `I/history/sharing.rs`, `members.rs`, `workspace_facet.rs`, `speakers.rs`, `I/audience.rs` (the source's readers):
  side tables, the roster and a model's question; the grouping by topic asks the owner.
- `I/bulk_review.rs`, `I/history/review.rs`, `I/docs_deep/`, `I/admission.rs` (the one review of a batch): claims,
  the owner's approval and the inbox.
- `N/folder_source/`, `S/source.rs`, `S/reader.rs`, `S/files.rs`, `S/confined.rs`, `S/present_links.rs`, `N/files/`,
  `N/import.rs`, `N/import/machine.rs` (the attached folder): each reconciles against rows or walks the disk; the walk
  is the base host's (brief section 5, NEW).
- `I/meeting_audio/producer.rs`, `artifact.rs`, `session_*.rs`, `note_import.rs`, `provenance.rs` (the order of the
  speech steps): calls of the host's models and the session's rows.
- `crates/oneiron/src/calendar/transcript.rs` past line 114, `calendar/transcript/`, `N/import/meeting.rs`: the landing
  and the wait on an open session (FIX 9654) are rows and an armed job.
- `I/docs_import.rs`, `I/image.rs` (documents and pictures): batches, the owner's approval, the registry and the
  picture reader. `parse_exif_evidence` of `I/image.rs` is pure, but it first decodes the whole picture with the
  `image` crate 0.25 and ten codecs (a heavy first build against the brief's 10 seconds); whether the host or
  `model-routing` validates a picture is the spine's choice, so it was not brought.
- `I/ag_ui/` (3 files): the capture's rows and its asset's erase.

The OKF file is NOT left behind (this list said so before the form was brought): `crates/oneiron-store/src/serialize/okf_bundle.rs`
(406 lines: the concept, its front matter and its text) and `crates/oneiron/src/serialize/okf_bundle.rs` (172 lines:
the bundle, an index for each kind, the root index) stand as `src/okf_form.rs` (pure) and `okf_write` in
`src/body/read.rs`, which reads the caller's own view in place of the store.
