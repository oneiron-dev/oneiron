# pack-self-heal: the pure modules ported ahead of the spine

Old paths are relative to the old repository at commit fc850abbb26. `H/` is `crates/oneiron/src/self_heal/`, `L/` is
`crates/oneiron/src/failure_ladder/`. Every module takes plain values and gives plain values: no clock, no random number,
no file, no row, no call of the core. A moment is an argument; a bound the old code had is a parameter the spine reads
from the Setting the brief's section 2 names. Refusals are `diagnostic::Refused(&'static str)`, the old reason word for
word where it had one. Ids are the core's `Id`, made with the core's fingerprint (`Fingerprinter`, `Id::of`).

Lines below are lines of Rust without blank and comment lines, code then tests, on the builders' machine.

## The modules

- `diagnostic` (248 code, 193 tests) | old: `crates/oneiron-store/src/diagnostic_record/event.rs` 1-374; `H/detector_runner.rs`
  19-71 and 135-158; `crates/oneiron-store/src/diagnostic_record/address.rs` 1-31; the checks of
  `crates/oneiron/src/store/diagnostic_record/diagnostic_codec.rs` 27-94, 235-262, 394-426 and of `invariant_canonical.rs`
  30-130 | the typed finding with no words of the vault; its id from the detector and the canonical body; the pinned
  order checked, never imposed.
  - closed lists, each with `ALL`, `word(self) -> &'static str`, `from_word(&str) -> Option<Self>`: `DiagnosticClass` (16),
    `AgentHealthSignal` (8), `SourceKind` (4), `Criticality` (2), `ActorClass` (3).
  - `Invariant { Nil, Bool, Count(u64), Negative(i64), Float(f64), List }`, `Invariant::int(i64) -> Invariant`,
    `check_invariant(&Invariant) -> Result<(), Refused>` (depth 8, nodes 256, width 64, finite floats, one spelling).
  - `DiagnosticDraft { detector, class, signal, actor_class, actor, source, criticality, expected, actual, delta, replay:
    ReplayCoordinate { content_hash, run_ref, checkpoint_ref }, evidence: Vec<Id>, valid_from, valid_to }`.
  - `check_token(&str, reason) -> Result<(), Refused>`; `check_ref(&str) -> Result<(), Refused>` (fix 6: a coordinate is an
    id, never prose); `canonical_draft(DiagnosticDraft) -> Result<DiagnosticDraft, Refused>`;
    `diagnostic_id(&DiagnosticDraft) -> Result<Id, Refused>` (purpose `heal.diagnostic`).
  - `Observation { source: Id, kind: String, observed_at: u64, payload_digest: [u8; 32] }`, `order_key`;
    `pin_order(Vec<Observation>) -> Vec<Observation>`; `check_working_set(&[Observation]) -> Result<(), Refused>`;
    `trait Detector { detector_id; detect(&[Observation]) -> Vec<DiagnosticDraft> }`;
    `run_detectors(&[Observation], &[&dyn Detector]) -> Result<Vec<(Id, DiagnosticDraft)>, Refused>` (sorted by id, the
    same finding once, one id with two bodies refused).
  - Not kept: the MessagePack body with its pinned key order and the reading of bodies stored before the ruling of
    14 Oct 2026 (a row of `heal.diagnostic` is the kind's form, read by the contract's strict reader); the old 16-byte
    ids and their domain string (the same finding still gives the same id, but not the old bytes); an `f32` leaf (only
    `f64`); the check of a scope label (the place is the act's own); the ask past `limits.detector_events` (no ask is
    added). New: a ceiling of 65,536 evidence ids; the decode of `Invariant` (hand-written; its encode is derived)
    refuses a list deeper than 8 or wider than 64 while it reads, so a caller's bytes cannot nest the decoder.

- `rules` (434 code, 273 tests; PORTED, NOT CALLED: waits for G15; split in two: `rules.rs`, the rules, and `rules/sources.rs`, the facts they read) | old: `H/tripwires.rs` 24-472; in `H/`, the queue-depth file (`..._depth.rs`) 100-170 and
  the refusal-detector file (`..._detector.rs`) 20-58, both named for the old word for an ask; `H/centroid_evidence.rs`
  29-190 | tier 1: closed-form rules that call no model and refuse nothing.
  - `RuleBounds { window_secs, arrivals, drift, poor_searches }`, `RuleBounds::DEFAULTS` (600, 1000, 100, 32),
    `RuleBounds::from_settings(i64, i64, i64, i64) -> Option<RuleBounds>` (the four `heal.rule.*` keys), `valid(self)`.
  - `finding_from(&str, DiagnosticClass, SourceKind, &Observation) -> DiagnosticDraft`.
  - `KindRule { detector, kind, class, source }` (a `Detector`): `POINT_RULES` (6), `ASK_STORM`, `PREDICATE_DRIFT`,
    `RETRIEVAL_REGRESSION`, `QUEUE_DEPTH`; the `KIND_*` words of each observation.
  - `window_finding(KindRule, &[Observation], RuleBounds, end: u64, threshold: u64, actor: Option<Id>) ->
    Option<DiagnosticDraft>` (the window is `(end - window_secs, end]`); `WindowDetector { rule, threshold: Threshold,
    bounds, end, actor }` (a `Detector`); `queue_depth_finding(&[Observation], RuleBounds, snapshot_at: u64) ->
    Option<DiagnosticDraft>`.
  - `SearchFacts { .. }` with `miss()`, `degraded()`, `silent_turn()`; `RunFacts { .. }` with `observation()`.
  - `GateOutcome` (the old Gate receipt's 12 outcomes); `ReceiptFacts { receipt, at, from_gate, outcome, content_kind,
    trace, recorded_criticality, digest }` with `consolidation_refusal() -> Option<Observation>`,
    `drift_write(predicate_now_critical: bool) -> Option<Observation>`, `waiting_ask(tray_decision: Option<Id>,
    tray_created_at: u64, tray_digest: [u8; 32]) -> Option<Observation>`; `refused_tool_call(call: Id, at: u64,
    over_tool_transport: bool, refused: bool, digest: [u8; 32]) -> Option<Observation>`. These read the OLD receipt's
    words; the spine maps the new receipts (G15) onto these facts or re-expresses them.
  - `centroid_match(Id, &[f32], run_results: &[Id], &mut [(Id, Vec<f32>)], min_similarity: f32) -> Result<Option<f64>,
    Refused>`; `centroid_corpus_revision(&[(Id, Vec<f32>)], f32) -> Id`.
  - Not kept: the policy manifest's map of bounds and its receipt of where each bound came from (`H/tripwires/policy.rs`,
    FIX 10096, FIX 10817): the four Settings replace them; the device signature of a tier 1 run (the brief drops it);
    the words of the old kinds of an ask (renamed: the boundary lint refuses the old word). New: no finding for a
    threshold of 0; ceilings of 1,000,000 labels and 65,536 values per vector.

- `issue` (167 code, 133 tests) | old: `H/issue_work.rs` 155-212; `H/blocked_reports.rs` 88-140 and 200-215;
  `crates/oneiron/src/code_run/blocked.rs` 38-53; `crates/oneiron/src/feedback/report.rs` 43-84;
  `crates/oneiron/src/feedback/report/store.rs` 19-37 and 140-156; the reference and note checks it calls
  (`crates/oneiron-verb-wire/src/feedback/report.rs` 79-89, `crates/oneiron/src/feedback/error.rs` 175-187).
  - `IssueCategory` (tool, permission, context, environment, and the design's other) with `word`, `from_word`, `ALL`.
  - `check_report_ref(&str)`, `check_report_text(&str)`, `check_report(subject: &str, evidence: &[String], texts: &[&str],
    is_proposal: bool, Option<&ProposedFix>) -> Result<(), Refused>` (FIX 8746: every reference kept, a text of any
    length); `ProposedFix { problem, fix }`.
  - `report_issue_id(actor: Id, subject: &str, IssueCategory) -> Id`; `finding_issue_id(diagnostic: Id, recipe: &[u8; 32])
    -> Id`; `recurrence_key(family: &str, recipe: &[u8; 32], producer: Option<&[u8]>, &ReplayCoordinate) -> Id`.
  - `blocked_finding(IssueCategory, reporter: Id, run: Option<Id>, receipt: Id, reported_at: u64, content_hash: [u8; 32])
    -> DiagnosticDraft`; `speaks_for(bound: Option<Id>, attempt: Option<Id>) -> bool`;
    `check_duplicate_of(issue: Id, is_duplicate: bool, duplicate_of: Option<Id>) -> Result<(), Refused>`.
  - Not kept: the escape of a blocked report's detail as a leaf of a receipt (the detail is the issue's document now);
    the review's quality score (the design's issue holds none); the measures of text and reference counts. New: a
    ceiling of 1,000,000 references.

- `question` (203 code, 202 tests; PORTED, NOT CALLED: waits for G15 and G9) | old: `H/tiered.rs` 1-150 and 276-470 (the pure parts);
  `crates/oneiron-server/src/ai_host/self_heal_detectors.rs` 409-450; the band of `crates/oneiron/src/llm/decision/local.rs`
  137-138.
  - `ProposedTier` with `token()`; `DetectorPolicy { family, class, prompt, rubric, consecutive }` with `check()`,
    `question_text((u64, u64)) -> String`, `recipe_revision(ProposedTier, (&[Id], &[Id]), Option<&Id>) -> Id`.
  - `check_window_order(&[(u64, Id)], consecutive: u64)`; `window_evidence(&[(Id, &[u8])]) -> (Id, Vec<Id>)`;
    `model_finding(ProposedTier, &DetectorPolicy, window_start: u64, last_run: Id, replay_hash: [u8; 32], Vec<Id>) ->
    DiagnosticDraft`.
  - `band_verdict(per_mille: i64, low: i64, high: i64) -> Result<BandVerdict, Refused>` (`heal.question.unsure_low` and
    `unsure_high`); `classifier_streak(&[bool], consecutive: u64) -> Option<usize>`; `judge_raised(&[bool]) -> bool`.
  - `cut_windows(&[RunAt], WindowCut, span: u64, now: u64, consecutive: u64) -> Result<Vec<Vec<usize>>, Refused>`.
  - Not kept: the text room (16,384 and 256 bytes) and the short question keyed by a digest of long wording (the typed
    path's own bound, the brief); the dial of rungs (`checkin.decide`'s); the host's tick, round and budget of time
    (the job's cadence). New: a span of 0 refused (the old code divided by it); the band in per mille.

- `residue` (250 code, 145 tests) | old: `L/impact.rs` 1-364, 436-447, 605-712; `L/custom_review.rs` 142-169.
  - `ResidueSource { Case, Report, Issue, Unproved }(Id)` with `kind()`; `TaskState { Unfinished, Ended { success },
    Unknown }`; `ImpactScore { chain, dependents, parked_or_stuck }` with `key()`; `Unproved` (10 markers) with
    `marker()`, `explanation()`.
  - `trait TaskGraph { waiting_on(Id), waits_on(Id) -> Option<Vec<(Id, u64)>>; state(Id) -> TaskState }` (the body
    answers from its view); `walk_dependents(&impl TaskGraph, Id, TaskState) -> Result<Dependents, Refused>`;
    `proved_score(&Dependents, parked_or_stuck: bool) -> ImpactScore`.
  - `RankedSource { source, source_time, score }`; `rank_residue(&mut [RankedSource])`; `oldest_first`.
  - `group_failures_by_class<C: Ord>(impl IntoIterator<Item = (C, Id)>) -> Vec<FailureGroup<C>>`.
  - Not kept: the reads of the tray, the tries, the tasks and their edges (the body's, through its view). New: a
    ceiling of 1,000,000 edges per walk (the old walk had none).

- `proof` (171 code, 196 tests; PORTED, NOT CALLED: waits for G15) | old: `H/issue_evidence.rs` 1-215, 254-282, 327-420, 434-503.
  - `ObservedRun { run, replay, started_at }`; `observed_window(&[(Id, u64, &[u8])]) -> (Vec<ObservedRun>,
    ReplayCoordinate)`; `WindowJudgment { digest, positive, recipe, recurrence_key, revision, runs }`.
  - `clean_windows(ProvedFinding { own_runs, recipe, recurrence_key }, &[WindowJudgment], cited: &[Id], revision: &str,
    counts_from: u64, needed: i64) -> Result<Vec<usize>, Refused>` (`needed` is `heal.proof.clean_windows`).
  - `counts_from(stamp: Option<u64>, first_proved_at: Option<u64>, raised_at: u64, now: u64) -> u64`.
  - `Review`, `latest_reviews(&[Review]) -> BTreeMap<Id, Review>`, `ProposedResolution`, `resolved_from`, `is_open`,
    `resolution_waiting`; `EarlierFinding`, `recurrence_of(&[ObservedRun], &[EarlierFinding]) -> Option<Id>`.
  - Not kept: the old lookups per resolution and per cited digest (quadratic; one pass over a map here). New: a count
    of clean windows below 1 is refused (the old constant was 1).

## The fingerprint purposes the spine registers

`heal.diagnostic`, `heal.rule.window`, `heal.rule.queue_depth`, `heal.rule.centroid_corpus`, `heal.issue.report`,
`heal.issue.finding`, `heal.issue.recurrence`, `heal.question.recipe`, `heal.question.window`, `heal.proof.window`,
`heal.proof.run`. They are constants in their modules today; the spine moves them beside the pack's other names.

## Left for the spine (PORT rows, or parts of them, not taken, with the reason)

- The diagnostic and its issuer: `H/mod.rs` (re-exports and the contract in prose); `H/receipt_serde.rs` (the serde of
  an old id: the core's `Id` has its own); `H/admission.rs` and the store's `admission.rs` (the binding of an id to its
  body at a local or a copied put: the body keys the row by `diagnostic_id`, the core stores it); the write door
  (`emit_diagnostic_event`: the body answers with a batch).
- The fixed rules: every entry point that reads receipts, the tray of waiting asks, the manifest or the search records
  (G15, the core's read of receipts); whether a predicate is now critical for a drift write (the critical mark, G136);
  the grouping of drift writes by actor (a receipt with no actor or no predicate is none); the filter of an explicit
  refusal of an ask (a Gate receipt that ended rejected, of the old content kind of an ask's grant, with the old
  refusal reason in its trace): its old literals are the word the boundary lint refuses, so the spine writes it in the
  new receipts' words; `H/served_signals.rs` (a driver that reads rows again from the base, FIX 2449);
  the snapshot and erase of centroid evidence (FIX 10094, FIX 10822: an erase reaches every copy; rows, not values);
  the witness of the queue depth in its own snapshot (FIX 7436: a read).
- The typed question: the asking (`checkin.decide`); the state handed with a question, with its target run (FIX 2481);
  the grading of a window in parts and its marks (a job's stretch and rows); the size of a part (64 runs, a yield unit
  of the old host); the keys a graded window is marked under (`H/detector_pass.rs` is a REWRITE row).
- Issues and the blocked report: the facts appended to an issue and their tables, the pages of waiting work (FIX 1554),
  the index by recurrence key (FIX 7343: an index of the kind), the settle and drop of a blocked report, the check that
  a report's receipt is a live row (`L/blocked_reports.rs`) and the decode of a stored receipt (FIX 10812): all read or
  write rows; the report's store, inbox, restore, disclosure and grants (FIX 8747, FIX 9366, FIX 9368): rows and the
  sending, which stays with `maker-feedback`.
- DROPPED, a repeat report's note: the old `oneiron/src/self_heal/issue_work.rs` (`append_fact_in_txn`) appended each
  later finding to the open issue of its key. Here `heal.report` of the same fault while its issue is open writes
  nothing and answers `already_stood`: the repeat's note and refs are not kept (the issue's document is the first
  note; a later row under the issue is the way to keep them when a reader of them lands).
- Proof by clean windows: the proof that a repair is in force (it reads the producer's records) and the composition of
  one pass (`reconcile_in_txn`): its parts are here (`is_open`, `resolution_waiting`, `counts_from`, `clean_windows`),
  the reads and the writes are the body's.
- The residue and the review: the reads of the tray, the sources, the tries and the tasks (`L/impact.rs` 365-604); the
  drill into a trace and the rows an agent must read for it (`L/drill.rs`, FIX 7073, FIX 10093): who may read is the
  Gate's narrowing now (the DROP row's invariant); the owner's view (`crates/oneiron-server/src/owner/healer.rs`): the
  read verbs' forms are the spine's; the record of a custom agent's failure (a write).
