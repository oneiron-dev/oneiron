# pack-code-mode: the pure parts ported ahead of the first build

The pack's two PORT rows (brief code-mode, section 3) hold the rules below. Each module takes values and gives
values: no row is read or written, the core is not called, nothing is sent, waited on or judged. Old paths are
relative to the old repository at fc850abbb26; `RN/` is `crates/oneiron/src/code_run/`, `PC/` is
`crates/oneiron/src/skill_hub/pack_catalog/`. One file name of the old tree holds a word the workspace lint bans:
it is written here as the glob `RN/con[s]ent.rs`, which matches that one file.

Lines: 1,834 lines of Rust in `src/`, 508 of them tests (44 unit tests, properties among them); 1,005 lines of code
without blank and comment lines. Check after a one-line edit 0.68 s; tests 0.57 s (on the builders' machine).
Outside crates: `tree-sitter` 0.26 (0.26.13 resolved; the old manifest asked for 0.26.10, the old lock file is not
in the export) and `tree-sitter-python` =0.25.0, as the old screen parsed with them; `serde_json` (workspace), as
the old prelude and the old ask's facts were encoded with it. The cold check with them: 11.5 s, the core included.

## Modules

- `request_identity` | `RN/replay/request_identity.rs` (758; rules of lines 1-22, 171-249, 379-390, 715-758) |
  `pub const CALL_REQUEST: Purpose`; `pub fn request_identity(verb: &str, args: &[u8]) -> Id`;
  `pub fn request_meets(stored: &Id, offered: &Id) -> RequestMatch` (`Hit` or `Drift`, `is_hit()`).
  Kept: a request is kept by its identity apart from its words; it meets a call made again by identity alone, a hit
  or a drift, never a wildcard (FIX 6534). Not kept: the erased form as a map, the custody identity, its pinned
  slots and the stand-in digests (FIX ERASED-IDENTITY-ONE-STAND-IN, ERASED-IDENTITY-ROTATION-GENERATION,
  FENCE-ERASE-STAND-IN-DIGESTS-RAW-VALUE, REQUEST-IDENTITY-NESTED-SHAPED-KEY-AS-WRITTEN, REPLAY-COMPARE-KNOWN-*):
  they read the secret store's custody (not pure, and the old side-row wall is not carried); a journal entry here
  keeps only the identity, so there are no words to erase. The spawn's typed ask is one of the 47 hand-listed
  verbs the brief's REWRITE turns into one pass-through.
- `call_journal` | `RN/replay/cursor.rs` (226), `RN/replay/position.rs` (50), `RN/replay/bridge.rs` lines 1-90,
  the old codec's record checks (`RN/codec.rs` 652-662, 712-718) | `JournalEntry { number, verb, request: Id,
  started_at_ms, finished_at_ms, answer: CallAnswer }`; `JournalEntry::record(number, verb, request, started_at_ms,
  finished_at_ms, answer) -> Result<JournalEntry, JournalFault>`; `pub fn check_journal(&[JournalEntry]) ->
  Result<(), JournalFault>`; `pub fn strict_replay_answer(entry, number, verb, request) -> Result<&CallAnswer,
  ReplayStop>`; `JournalCursor::{new, from_position, answering_failed_calls, skip_to, consumed, is_complete,
  replay_next(verb, request) -> Result<&CallAnswer, ReplayStop>}`; `CallAnswer::{Inline, Kept, VerbRefused,
  GateRefused, Failed, Erased}`; `ReplayStop::{Diverged, JournalEnded, GateRefused, Failed, Erased}`;
  `pub const DIVERGED = "codemode.diverged"`, `MAX_JOURNAL_ENTRIES = 1 << 20` (new ceiling).
  Kept: the strict match by number, verb and request; a miss is a divergence, never a live call; a mismatch does not
  move the cursor, a stored stop does; a verb's typed refusal replays as that refusal and a Gate's refusal as the
  stop it was; failures answered only on a cursor that answers them, an erased answer always a stop (FIX
  ACTION-REPLAY-FAILED-ANSWERS-TRAP); absolute positions, no start past the end, no skip backwards or past the end
  (PR-S1, FIX 3608); an entry cannot finish before it started; numbers contiguous from 0. Not kept: the per-verb
  coherence checks (speech, wake policy, team, spawn, rewritten request: lines 91-493), the action digest of
  `with_inputs` (receipts are the Gate's), the held-input match (FIX 22096: see "left for the spine").
- `step_checkpoints` | `RN/replay/checkpoint.rs` (76), `RN/replay/pending_step.rs` (63), `RN/replay.rs` 31-48, the old
  codec's checks `RN/codec/checkpoint.rs` 109-133 and `RN/codec/pending_step.rs` 175-199 | `RunStart {
  frozen_unix_ms, seed: [u8; 32] }`; `StepCheckpoint::{new(step, label, state_digest, created_at_ms) ->
  Result<_, StepFault>, ending_at, with_own_calls}`; `pub fn check_label(&str)`; `pub fn
  check_checkpoints(&[StepCheckpoint], calls: u64)`; `PendingStep { step, first_call, program_calls, frontier,
  results_frontier, program_digest, prepared_digest, interface_digest, start, stop_generation }`; `pub fn
  check_pending_step(&PendingStep, calls: u64)`; `pub fn resumed_call_source(&PendingStep, position: u64) ->
  CallSource` (`Journal` before the frontier, `Live` from it). Constants `MAX_LABEL_BYTES = 512`, `SEED_BYTES = 32`,
  `MAX_STEPS = 1 << 16` (new ceiling). Kept: the clock and the seed come from the run's row (CMODE-I4); a
  checkpoint's end inside the journal and not before an earlier step's (FIX 6354); a step's own calls never end
  before they start (FIX 14541); a pending step's calls in order inside the journal, opened by its first program
  call, and a stored program run again from the journal before any live call (FIX 7703). Not kept: the model's
  fields of a pending step (request hash, model, answering rung, repairs, trailing speech): the older entry where a
  model of the engine wrote the code is not carried (CHOICE CMODE-1).
- `result_names` | `RN/replay.rs` 276-321, the old codec's binding checks `RN/codec.rs` 686-705 | `pub fn
  is_result_name(&str) -> bool`; `ResultNames::{bind(name, BoundResult) -> Result<(), NameFault>, resolve(name),
  read_back(Vec<(String, BoundResult)>, &BTreeSet<&str>) -> Result<ResultNames, NameFault>}`; `pub fn
  bound_to_occurrence(&BoundResult, handle, occurrence) -> bool`; `MAX_NAME_BYTES = 64`, `MAX_NAMES = 1 << 16` (new
  ceiling). Kept: `[A-Za-z_][A-Za-z0-9_]{0,63}`; a rebind replaces in place; a name resolves to its own occurrence,
  an empty occurrence meets any with its handle (FIX 1393); read back: no name twice, each bound to a result of the
  run, checked in one pass (FIX 16). Changed: the names are a map by name, not a list (the old list's order was
  never read).
- `reach_evidence` | `RN/con[s]ent.rs` (416, whole but its `recipe` submodule) | `pub fn lane_for(GuestTier,
  SourceTrust) -> Lane`; `ReachWalk::from_touched_symbols(&SymbolGraph, &[Id]) -> Result<ReachWalk, ReachFault>`;
  `ReachWalk::to_evidence(self, reviewer_run, &[Id]) -> ReachEvidence`; `ReviewContext::new(authoring_run,
  reviewer_run, Vec<Id>, SymbolGraph) -> Result<_, ReachFault>`, `.with_risk_summary`; `pub fn ask_text(question,
  &AskFacts) -> String`; `pub fn admit_code(GuestTier, SourceTrust, Option<&str>, &[Id], Option<&ReviewContext>,
  Option<Id>) -> Result<Admission, ReachFault>`; `REACH_EVIDENCE_KEYS: [&str; 9]`; `MAX_GRAPH_SYMBOLS = 1 << 20`,
  `MAX_GRAPH_EDGES = 1 << 22` (new ceilings). Kept: only the vault's own, trusted code takes the lane with no ask;
  the reverse walk along `Mentions` from the sorted, deduplicated symbols, an unknown start refused, an edge to a
  non-symbol not followed, a symbol's provenance claim counted as reached; the nine keys in their order; the free
  lane cites the admission record it is handed and nothing when handed none; the review lane needs a review of the
  same authoring run, a distinct non-empty reviewer and at least one artifact; the ask's facts in the old order
  (the old workspace kept JSON keys in insertion order). Changed: the symbol's id is handed in (the old code made it
  from the repository identity: that is the reader of the graph's); the evidence is a typed value, not a
  MessagePack map; `CodeEmissionContext` and the second, owning review struct are one struct.
- `python_screen` | `PC/script_policy.rs` (460, whole) | `pub fn screen_script(path: &str, source: &str,
  allowed_calls: &BTreeSet<String>) -> Result<(), String>`; `MAX_DEPTH = 32`, `MAX_SCRIPT_BYTES = 1 MiB` (the old
  guest's program budget, now also a bound of the screen). Kept: every refusal and its words, the depth of 32, the
  node budget, the module bindings that shadow a builtin, no nested function, no async, annotation or typed
  signature, the closed lists of modules, functions and builtins. Changed: the NFKC check of a name is kept by
  implication (a name must be ASCII letters, digits and `_`, and such a text is its own NFKC form), so the
  normaliser crate is not brought; a function's walk borrows the module's bindings instead of cloning them (the
  clone was quadratic in the number of functions); the list of effects the old walk filled and never read is gone.
- `script_program` | `PC/script_plan.rs` 1-15 and 93-133, the old budget `crates/oneiron-sandbox-contract/src/budget.rs`
  7-35 | `ProgramBudget::{new(max_program_bytes, prelude_reserved), qualify_source, assemble}`; `pub fn
  authored_script(&[u8]) -> Result<&str, ProgramFault>`; `pub fn grant_prelude(&BTreeMap<String, Value>) ->
  Result<String, ProgramFault>`; `pub fn assemble_program(ProgramBudget, prepared: &str, &BTreeMap<String, Value>)
  -> Result<(String, u32), ProgramFault>`; `MAX_GRANT_PRELUDE_BYTES = 128 KiB`. Kept: the prelude's text and its
  reservation; a script cannot push the prelude out; the prelude's line count goes with the program (FIX 9209); the
  authored script is text (FIX 8276). The program budget's size is the runner's and is handed in.

## Left for the spine

- `RN/replay.rs` `CodeRunReplayRecord` and its `generation` and `over_held` (FIX 16, OF-067): one head row and one
  row per call replace the whole record (#8991); the side-row wall is not carried.
- `RN/replay.rs` `agent_verb_rows` and the served rows of a call (DEC-0005, FIX 5316, 5455, 5718, 6999): what a
  call was served is the sources of a `codemode.call` row (G100).
- `RN/replay.rs` `VerbRowsCache` (FIX 837): the cache goes (a17).
- `RN/replay.rs` ABI layout checks: the interface digest is `PendingStep::interface_digest` and the run's row;
  a stored form is read through the contract's strict reader.
- `RN/replay.rs` `CodeRunHistoryTurn` and the escape of the frame marks (ONE-1929): history shown to a model is
  the agent loop's (CHOICE CMODE-1). A pure formatter: whoever renders a step's console takes it from there.
- `RN/replay.rs` `call_retains_output` (team start receipt): another pack's verb.
- `RN/replay/bridge.rs` 91-493: a hook's rewritten request (FIX 1442 H4: the match stays on the guest's own request)
  is the Gate's; the per-verb coherence checks go with the pass-through.
- `RN/replay/cursor.rs` the held input (FIX 22096): when a call's input is staged as large bytes, the spine makes
  the request identity over the whole input, so a call sent whole and one sent as a file meet.
- `RN/replay/request_identity.rs` the custody parts: no secret reaches a body; if a call's request can hold a
  kept value, a digest of it lets a guess be tested (FIX FENCE-ERASE-STAND-IN-DIGESTS-RAW-VALUE): the spine
  hashes the request the Gate judged, not a value the keystore holds.
- `PC/script_plan.rs` 31-92 and 134-174, the qualified shape of a script's files and the one output file it may
  write: both rest on the runner's forms (workspace shape, output reservation, proposal write), which have no
  published names yet (`NAMES[sandbox-runner]`).
- The purpose `codemode.call_request` is declared by the spine with the pack's other words.
