# pack-local-inference: the pure modules ported ahead of the pack's first build

The first build (the core wave) added the declaration, the forms and the rule modules: see `NOTES.md`. The pack
still waits for the organ host (G32) before any verb runs in a vault. These modules take values and give values: no
clock, no random number, no thread, no file, no socket, no state kept by the process. Old paths are relative to the
old repository at fc850abbb26. Each module's tests are in the module (`cargo test -p pack-local-inference --lib`).
Hashing (SHA-256 of a file or a manifest, the session digests) is the core's fingerprint: every module takes the
digest as an argument and never computes one.

## Modules (old lines they stand for; code lines without tests)

- `hub_revision` (about 70) from `crates/oneiron-server/src/embedder/local/model_manager/revision.rs` (255) and
  `model_manager.rs` lines 386-405 (`check_cache_identity`). Public: `is_full_commit(&str) -> bool`,
  `check_plain_repo_and_revision(&str, &str) -> Result<(), RevisionRefusal>`, `pinned_commit(&str) -> Option<&str>`,
  `bind_transform_to_commit(&str, &str, bool) -> String`,
  `plan_revision(repo, revision, operator_folder: bool, pinned_transform: Option<&str>) -> Result<RevisionPlan, RevisionRefusal>`
  (`AsConfigured` or `FromPin`; never a request). Not kept (mend run 1, on the second readings): the hub lookup of a
  ref (`/api/models/{repo}/revision/{ref}`), its answer's reader and the later moved-ref warning of FIX 9489. The
  request table holds one GET, a pinned file at a commit; a pin names its commit, so a ref no pinned transform
  resolves is refused (`NotACommit`), and every name must be plain, an operator folder's too (the old code took a
  folder's names unchecked). Not kept either: the HTTP client, its timeouts and the log lines. Added: a ceiling of
  256 bytes on a repository part and a revision.
- THE MODEL CARD'S LICENCE (mend run 1): `weights_licence::card_licence(&[u8]) -> Option<String>` reads the
  top-level `license:` of the card's front matter; `weights_pin::card_path(&ModelPin) -> Option<String>` is the
  declared GET `/{repo}/resolve/{commit}/README.md`. The old build read no card at run time: its catalogue
  (`crates/oneiron-server/src/model_artifacts/catalog.rs` lines 11-13) pinned "the licence evidence: the
  repository's licence file, or its model card where the card is the only place the licence is declared", and a
  manifest named "the id its model card declares" (`model_artifacts/licence.rs` line 8), checked by the people who
  pinned it. Here a caller makes the pin, so the card at the pinned commit is read instead of the caller's id.
- `exl3_frame` (164) from `crates/oneiron-server/src/models/native_exl3/wire.rs` (175) and the frame reading of
  `transport.rs`. Public: `encode_frame(&OutgoingFrame) -> serde_json::Result<Vec<u8>>`,
  `decode_payload(&[u8]) -> Option<IncomingFrame>`, `read_frame(&[u8]) -> Result<Option<(IncomingFrame, usize)>, FrameRefusal>`,
  `split_chat_request(&JsonValue) -> (JsonValue, JsonValue)`,
  `generate_body(buffer_id, length, params, stream, schedule_fields: Option<Map>) -> JsonValue`,
  `chat_input_region(u64, u64) -> JsonValue`, `region(u64, u64, &str) -> JsonValue`, `refusal_code(&JsonValue) -> &str`,
  `refusal_is_request(&str) -> bool`, `error_status(&JsonValue) -> u16`. Not kept: "nothing caps a frame's length"
  (a ceiling of 64 MiB is added); the deadline's microseconds read from the clock (the caller hands the scheduling
  fields made from its moment); the socket and its descriptors.
- `dispatch_turns` (287) from `crates/oneiron-server/src/oneironer/dispatcher/fair.rs` (140), `policy.rs` (98) and
  the room rule of `capacity.rs` (lines 150-172, 218-235). Public: `DispatchCaps` (the five `local.dispatch.*`
  Settings, `Default` today's), `FairClaims<C>::{enqueue, is_next, take_room, withdraw}`,
  `next_class(streak, bulk_held, live_streak_cap) -> WorkClass`, `route_live(&[LiveCandidate], cursor) -> Option<LiveRoute>`,
  `execution_reason(pinned, preferred_away, single, ExecutionPick) -> ExecutionPick`. Not kept: the condvar and the
  async signals (the spine waits); `LIVE_HOLD` (zero, asserted; no holding worker). The queue is kept in ordered maps
  so no step scans it (the old `find` over every ticket per turn). Added: a ceiling of 2^20 waiting claims per class.
- `dispatch_eligibility` (209) from `crates/oneiron-server/src/oneironer/dispatcher/eligibility.rs` (207). Public:
  `WorkerState`, `QueuedCall<J>`, `WorkerSlot<J>::{new, fits}`, `EligibleQueues<J>::{new, served, route, next_live,
  take_bulk, reason, reroute, stranded}`. Not kept: the `Instant` a call was queued (a sequence number orders them),
  the lock, the pending counts (the caller gives back the room of each stranded call). `take_bulk` is one pass over the
  queue (the old `remove` at each place it took).
- `score_read` (218) from `crates/oneiron-server/src/models/decision_read.rs` (about 300 of 866: lines 54-79,
  118-150, 355-441, 470-480, 633-745). Public: `score_request_body(prompt, end_token, n_probs) -> JsonValue`,
  `tokenize_request_body(&str, bool) -> JsonValue`, `read_one_token(&JsonValue) -> Result<u64, ScoreReadFailure>`,
  `check_labels_apart(&[u64], u64) -> Result<(), ScoreReadFailure>`,
  `answers_in_prompt_order(JsonValue, usize) -> Result<Vec<JsonValue>, ScoreReadFailure>`,
  `label_logprobs(&JsonValue, &[u64], &[String]) -> Result<Vec<f64>, ScoreReadFailure>`,
  `whole_vocabulary_retry(&Result<..>, Option<u64>) -> Option<u64>`, `normalized(&[f64]) -> Vec<f64>`,
  `yes_first(Vec<f64>, bool, bool) -> Vec<f64>`, `reserve_tokens(&[usize], bool) -> u64`. Not kept: the HTTP calls,
  the answering identity and the usage on the receipt (the spine's, with `native_call_capture.rs`); the recipe's
  rendering of a prompt (config of the old host). A label lookup by id is an ordered map, not a search per entry.
  Added: ceilings of 1,024 prompts and 1,024 labels.
- `tagger_bundle_manifest` (511) from `crates/oneiron-server/src/oneironer/bundle/mod.rs` (203), `manifest.rs` (174),
  `platform.rs` (431). Public: `parse_bundle_manifest(&[u8]) -> Result<BundleManifest, ManifestRefusal>`,
  `BundleManifest::platform(&str)`, `Artifact::{length_matches, digest_matches}`, `is_relative_plain_path(&str)`,
  `is_sha256(&str)`, `character_vocab(BTreeMap<String, u32>) -> Result<(BTreeMap<char, u32>, usize), ManifestRefusal>`,
  `CoreMlPlatform::{turn_functions, window_tokens}`, `TensorSpec::dims`, `PlatformRow::{name, artifact, runs_on}`.
  Not kept: the stack id (SHA-256 prefix of the manifest's bytes: the spine hashes), the file reads and the Candle
  loader, the Mac's arch by a system call (the spine hands the host's os and arch to `runs_on`). Refusal messages keep
  the old words without the interpolated values. Added: a ceiling of 4 MiB on a manifest. `turn_functions` looks the
  per-turn names up in a set (the old `contains` per function).
- `engine_preference` (120) from `crates/oneiron-server/src/oneironer/engines/calibration.rs` (lines 30-41,
  213-263) and `admission.rs` (lines 398-492). Public: `PreferenceMargins` (the two `local.engine.*` permille
  Settings), `timing_of(Vec<f64>, usize) -> Option<Timing>`, `prefers(Timing, Timing, PreferenceMargins) -> bool`,
  `admitted_rank(Timing, Option<Timing>, EngineRanks, PreferenceMargins) -> (usize, EngineRanks)`. Not kept: the
  admission thread, its back-off, the 250 ms idle before each timed case. Added: a ceiling of 65,536 timed cases.
- `session_policy` (259) from `crates/oneiron-server/src/models/worker_host/session/policy.rs` (229). Public:
  `serves_sessions(&BTreeSet<SessionOp>) -> bool`, `conditioning_bytes(&JsonValue, Option<&JsonValue>) -> Vec<u8>`,
  `wire_message_parts(&JsonValue) -> WireMessageParts`, `conversation_parts(&JsonValue) -> Option<Vec<WireMessageParts>>`,
  `canonical_cut(usize, usize, &[Segment]) -> Option<usize>`, `newest_user(&[Segment]) -> Option<usize>`,
  `replaced(&SessionAnchor, &SessionAnchor) -> SessionInvalidation`,
  `stale_after_fork(Option<&PublishedCheckpoint<H>>, Option<&H>, bool, u64) -> Option<SessionInvalidation>`,
  `invalidation_of_refusal(&str) -> SessionInvalidation`, `suffix_plan(Option<u64>, u64, u64) -> SuffixPlan`. Not
  kept: the BLAKE3 of the conditioning under its domain and the message digest (the spine fingerprints the bytes
  and parts these give); `next_op_id` (an act's ids). The old types of `oneiron::llm` become plain values here.
  Added: a ceiling of 65,536 messages.
- `session_planner` (136) from `crates/oneiron-server/src/models/worker_host/session/prepare.rs` (lines 118-178) and
  `park.rs` (lines 55-118, 166-232, 276). Public: `PlannerSettings`, `TailPlanner<B>::{prepares, learn, evidence_of}`,
  `ParkSettings`, `mib(u64) -> u64`, `device_pressed(Option<u64>) -> bool`, `device_has_room(Option<u64>, u64) -> bool`,
  `park_due(u64, bool, ParkSettings) -> bool`, `worth_a_snapshot(u64, ParkSettings) -> bool`. Not kept: the
  process-wide static of evidence (a value the spine holds), the sweep and its 30 s interval (a job), the clock
  (idle seconds are an argument), the memory read of the host. The eviction of the fewest-forks binding uses an
  ordered index instead of a scan of 4,096 entries per report.
- `checkpoint_files` (72) from `crates/oneiron-server/src/embedder/local/checkpoint.rs` (lines 37-58, 113-128).
  Public: `check_checkpoint_file_name(&str, CheckpointFileKind)`, `check_checkpoint_file_names(iter)`,
  `check_checkpoint_content(held_len, &held_hash, pinned_len, &pinned_hash)`. Not kept: the BLAKE3 of the bytes (the
  spine's), the temporary folder. Added: a ceiling of 4,096 files.
- `launch_identity` (86) from `crates/oneiron-server/src/models/worker_host/launch_manifest.rs` (243; about 130 of
  it are the pure part). Public: `LaunchManifest`, `launch_manifest_bytes(&LaunchManifest) -> Vec<u8>`,
  `launch_nonce_hex([u8; 16]) -> String`, `BuildSection`, `build_section_bytes(&BuildSection) -> Vec<u8>`,
  `hello_agrees(&JsonValue, Option<&str>, &str, &str) -> bool`. Not kept: the OS random number (an argument), the
  SHA-256 of the bytes, the file written for the worker with its modes and the removal of older ones, the socket and
  peer records (the organ host's). `kind` is the worker kind's wire name (`exl3`, `llama_cpp`).

## Left for the spine (PORT or COPY rows not taken, with the reason)

- Weights: `E/model_manager.rs` (the download client, resume, redirects, waits, lock on a partial file, the hash of
  each file, the repositories and pins typed in code: all replaced by the brief), `O/release.rs` and `O/release/`
  (the catalogue becomes rows of `model.model`), `O/bundle/archive.rs` (ustar extraction writes files: the organ's;
  its header reading and the walk's order are `bundle_ustar` since the first build), `W/install.rs`, `W/bundle.rs`, `W/stock.rs` (not read in
  this run).
- Engines: the parity bar (`calibration.rs` `clears`) compares the tagger's output form, which is the pack
  `tagging`'s; `parity.json` and the rows file are read from disk; `rows.rs` row key (not read in this run);
  `candidate.rs` discovery reads the disk; `baseline.rs` is a thread.
- The tagger's engines (`O/local.rs`, `O/local/`, `O/coreml/`, `O/mlx/`): the forward pass and the decode need Candle,
  the Core ML bindings and the MLX frames, a leaf of the organ's build (brief section 7); the windows are `tagging`'s
  where its brief names `O/local/window/`.
- Dispatcher: `mod.rs`, `worker.rs`, `lifecycle.rs` (threads, waits, the restart back-off; not read in this run)
  and the rest of `capacity.rs` (the claims' waits and their wake-ups).
- EXL3: `transport.rs` (the socket: replaced), `session_ops.rs` (async calls over the channel), `buffer.rs` (a
  sealed shared-memory region and its descriptor: the organ's), `updates.rs` (a process-wide registry and async
  sends), `evaluator_ops.rs` (async calls); `mod.rs` (not read in this run).
- Sessions: `commit.rs` (the compare and swap of the one successor), `registry.rs`, `lifecycle.rs`, `restore.rs`,
  `turn.rs`, `append.rs`, `tail.rs`, `control.rs` (not read in this run); the park's seal and open are Secret's.
- Launch: `M/worker_host.rs`, `W/launcher.rs` (spawn: replaced), `W/probe.rs` (its pure part is `runtime_probe`
  since the first build; the exchanges and the manifest fetched from the runtime stay the organ host's), `W/routes.rs`, `W/reporting.rs`, `M/exl3_evidence.rs` (its tie is `evidence_tie` since the first build); `M/llama_identity.rs` is
  `llama_launch_identity` since the first build, its resolver's map and GET left to the organ host; `W/llama_metrics.rs` binds a bearer key to the metrics route: a key, the organ host's.
- The score read: `decision_read/` tests (used as cases here in part), `decision_read/host.rs`,
  `M/native_call_capture.rs` (the receipt's evidence: the spine's).
- Drafter and media: `M/drafter_serving.rs` (its identities, fit and load set's check are `drafter_load_set` since
  the first build, with `W/drafter_binding.rs`'s choice of the seat; the serving seam and the restart stay the organ
  host's), the rest of `W/drafter_binding.rs`, `W/evaluator_incarnation.rs`,
  `W/media_worker.rs` (its probe's tone and judgement are in `runtime_probe` since the first build; the activity
  read and the launch stay the organ host's).
- A loaded model as the port's form: `crates/oneiron-llm/src/local/` (the backend trait is `model-wire`'s row).
- COPY, the embedder's model code (`E/qwen3_embedding.rs` and nine more): Candle and its tensors, a leaf of the
  organ's build; its first build must be measured on its own.
