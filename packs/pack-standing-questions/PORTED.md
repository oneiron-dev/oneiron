# What was ported ahead of the pack's first build

The pure rules of the pack brief's section 3 (`standing-questions`), ported before the core has what the pack's
declaration and verbs need (the brief's section 5). Values in, values out: no clock, no random number, no thread, no
file, no socket, no state kept by the process; a moment is an argument. Old paths are relative to the old repository at
`fc850abbb26`; `Q/` is `crates/oneiron/src/llm/decision/questions/`. Moments are milliseconds (`Moment`); a binding's
horizon, a cadence and the retry stay in seconds as the author writes them, and are turned into milliseconds where
they meet a moment.

## One line per module

- `criteria` | `Q/criteria.rs` lines 1-73, 90-129 and 137-199 | `QuestionCriteria<Line>` with `is_empty(&self) -> bool`,
  `map_lines(&self, impl Fn(&Line) -> Other) -> QuestionCriteria<Other>`, `lines(&self) -> impl Iterator<Item = &Line>`,
  `line_count(&self) -> usize`; for `String` lines `validate(&self) -> Result<(), CriteriaRefused>`,
  `yes_means(&self) -> String`, `no_means(&self) -> String`, `rubric(&self) -> String`,
  `rubric_for(&self, RubricWording) -> String`; constants `CRITERION_BYTES_AT_MOST` (512), `CRITERIA_LINES_AT_MOST`
  | NOT KEPT: the old refusal was one error for every case; it is one variant per case now. NEW: a ceiling of 16,384
  lines (keeps the process alive); below it fix 9915 holds. `RubricWording` stands for the old answer contract, which is
  `checkin.decide`'s (G9): the spine maps the question's answer type to it.
- `outcome_binding` | `crates/oneiron-store/src/model_decision/questions/records.rs` lines 8-66; `Q/windows.rs` line 24;
  `Q/arrival.rs` lines 190-197 | `OutcomeSource { Claim, Edge, Stage, Event }` with `name(&self) -> &str`,
  `fact_predicate(&self) -> &str`; `OutcomeBinding` with `validate(&self, is_known_relation: impl Fn(&str) -> bool)
  -> Result<(), BindingRefused>`, `silence_label(&self) -> Option<bool>`; constants `SILENCE_OUTCOME`,
  `STAGE_PREDICATE`, `EDGE_PROVENANCE_PREDICATE`, `SOURCE_NAME_BYTES_AT_MOST` (256), `MAPPING_KEY_BYTES_AT_MOST` (4096),
  `MAPPING_ENTRIES_AT_MOST` | NOT KEPT: the old code asked the edge registry for a relation; the spine hands that in as
  `is_known_relation`. NEW: a ceiling of 16,384 mapping entries; below it fix 9915 holds.
- `outcome_label` | `Q/arrival.rs` lines 516-716 (the pure part of `judge_fact`); `Q/windows.rs` lines 52-113 and 344-370;
  `Q/outcomes.rs` lines 319-383 | `label_for_fact(question: EntityId, binding: &OutcomeBinding, answered_at: Moment,
  fact: &FactSeen) -> Option<bool>`; `window_ends_at(answered_at: Moment, horizon_seconds: u64) -> Moment`;
  `window_due(ends_at: Moment, now: Moment) -> bool`; `window_outcome(fact_labelled: bool, binding: &OutcomeBinding,
  silence_stands: impl FnOnce() -> bool) -> WindowOutcome`; `silence_label_read(closed: WindowOutcome, silence_stands:
  bool, fact_labelled_since: bool) -> Option<bool>`; forms `FactSeen`, `FactSubject`, `FactValue`, `EdgeStatus`,
  `WindowOutcome` | NOT KEPT: a stage or provenance value that did not decode was an error in the old code; here the
  spine decodes and a fact of the wrong form labels nothing. The fact's value as text (`as_str`, else its display
  text) is the spine's rendering.
- `unit_context` | `Q/graph_ask.rs` lines 31-33, 195-200, 469-495; `Q/graph_ask/fit.rs` lines 56-111;
  `crates/oneiron/src/claim/scoped_read/graph_reads.rs` lines 49-113 | `ContextBounds::from_settings(neighbours: u64,
  neighbour_scan: u64, source_bytes: u64) -> ContextBounds`, `ContextBounds::admits_source_of(&self, len: usize) ->
  bool`; `unit_admission(shown: bool, evidence_kind: bool, body_len: usize, may_inform: bool, bounds: &ContextBounds)
  -> UnitAdmission`; `pick_neighbours<C>(candidates, body_len: impl Fn(&C) -> Option<usize>, bounds: &ContextBounds) ->
  Vec<C>`; `fit_neighbours<N, Reason>(anchored: bool, neighbours: Vec<N>, id_of: impl Fn(&N) -> EntityId, judge: impl
  FnMut(&N) -> NeighbourFit<Reason>) -> Option<(Vec<N>, Vec<OmittedNeighbour<Reason>>)>`; `omission_notice(omitted:
  usize) -> String`; `sources_still_stand<F: PartialEq>(read: &[F], now: &[Option<F>]) -> bool`; constant
  `NEIGHBOURS_DEFAULT` (16), the default of `standq.ask.neighbours` | NOT KEPT: the old 4,096 of the scan and 1,048,576
  bytes of a source (their Settings are not set by default, and no ceiling stands above the three); the scope law that says whether two sources can share one answer (facet,
  project, world, relationship, scope terms, asker: `Q/standing.rs` lines 1136-1353) is the old federation's; the spine
  hands the new one in as `judge`.
- `refresh_plan` | `Q/refresh/execution.rs` lines 21-128 and 178-187; `Q/refresh.rs` line 73; `Q/refresh/pump.rs` lines
  85-100 and 215 | `units_to_ask(trigger: RefreshTrigger, head: &ScheduleHead, inputs: &RefreshInputs, now: Moment) ->
  Vec<UnitToAsk>`; `answered_units_at(version: u32, answers: impl IntoIterator<Item = AnswerStanding>) ->
  BTreeSet<EntityId>`; `scheduled_refresh_due(cadence: RefreshCadence, last_refresh: Option<Moment>,
  version_written_at: Moment, now: Moment) -> bool`; `retry_at_after_failure(now: Moment, retry_seconds: u64) ->
  Moment`; `held_at(head: &ScheduleHead, now: Moment) -> bool`; `head_unchanged(started: &ScheduleHead, now:
  &ScheduleHead) -> bool`; `answer_sources(unit: EntityId, context: Option<&[EntityId]>) -> Vec<EntityId>`; constant
  `REFRESH_RETRY_SECONDS_DEFAULT` (300) | NOT KEPT: nothing of the rule; the side tables it read (head, backfill,
  pending arrival) become arguments.
- `question_definition` | `Q/records.rs` lines 97-128 (the cadence, criteria and binding checks); `Q/recipe.rs` lines
  102-119 | `validate_definition(cadence: RefreshCadence, criteria: &QuestionCriteria, binding: Option<&OutcomeBinding>,
  is_known_relation: impl Fn(&str) -> bool) -> Result<(), DefinitionRefused>`; `validate_joins(units: &[EntityId],
  joins: &[BackfillJoin]) -> Result<(), JoinRefused>`; constant `JOIN_SOURCES_AT_MOST` | NOT KEPT: the checks of the
  decision's question, its band and rungs (`dial`), of `adapter`, `recipe`, `profile`, `delivery` and of a question's
  own `deadline_ms`: the first are `checkin.decide`'s (G9), the others are not in the brief's kind `standq.question`.
  The old recipe check looked each unit up in a list (quadratic); a set now. No ceiling on the count of units or joins
  (the brief's ruling (a)); a ceiling of 65,536 sources per join.
- `read_frontier` | `Q/standing.rs` lines 459-541 (`StandingFrontier`); `Q/refresh.rs` lines 434-449 |
  `read_frontier(sources: &[SourceRead]) -> Id`; purpose `READ_FRONTIER` (`standq.read_frontier`) | NOT KEPT: the old
  frontier was a plain BLAKE3 hasher of this code's own; it is the core's fingerprint now (one place for hashing), so a
  frontier stored by the old code does not compare equal to a new one. The document position the old code read (an
  entity document's, else a note's) is the spine's to hand in.

## Left for the spine

The spine of the first build took these up: what it built and what still waits is in `NOTES.md` (the table of old
lines). The list below is as the pre-port left it.

Every PORT row of section 3, part by part, that is not in a module above:

- The record of a question: `Q/records.rs` `QuestionDefinition`, `QuestionRecord`, `with_identity` (fix 1586: the author's
  input names neither id nor version), `asker_class` (fix 1588) and `read_lane` (fix 1857): the stored form of
  `standq.question` is the spine's names, and the asker's class and reach are the Gate's (G12).
  `question_call_budget*`: reads a vault setting. `Q/criteria.rs` `from_state`, `for_call`, `rubric_in` (lines 74-89,
  130-136): they read a decision call's state, whose form is `checkin.decide`'s (G9). `Q/recipe.rs` `run_graph_question*`:
  asks and writes. Fix 2974 (the host rule row a proposal was read from) rides the decision's receipt (G9).
- Asking one unit and landing its answer: `Q/graph_ask.rs` `answer_unit` (reads, the decision, the write; fix 11231 is
  Check-in's ladder), `validate_decision`, `validate_prediction`, `predicted`, `decided`, `source_versions` (the
  decision's forms and receipt: G9), `state_under` with the old state fitting (the decision's state: G9), `unit_images`,
  `unit_audio` (fix 9903: media reads), `body_text`, `kind_name` (the served form is the core's), `asker_reader_in_txn`,
  `party_read_key_in_txn` (G12); `Q/graph_ask/fit.rs` `same_fitted_neighbors`, `eligible_sources`, `source_in_txn`
  (reads; their rule is `fit_neighbours` and `sources_still_stand`); `Q/answer_landing.rs` `stamp_answer` (fix 1825: the
  answer is private to its asker; that is the place and readers of Memory's claim, written by the spine).
- A standing question over a set of units: `Q/standing.rs` `Source::of_row`, `Source::fitted`, `answer_facets_in`,
  `ScopeFold` (the old federation's scope law; the new one is the core's places, handed in to `fit_neighbours`),
  `standing_frontier_holds_in_txn`, `prepare_graph_answer`, `backfill_*` (reads and writes); `Q/standing/left_facet.rs`
  (an answer whose place its room no longer reads is marked `standq.stale_unit`: a read of places by the Gate's view);
  `Q/standing/public_admit.rs` (admits an answer through the core); `Q/backfill.rs` `schedule_backfill` (writes the
  backfill's row: Schedule's).
- The refresh of one unit: `Q/refresh.rs` `refresh_question*`, `refresh_due_questions*` (runs under the asker: G12;
  fix 7376, a host's pause, becomes the job's), `principal_actor`, `principal_lane`, `source_actor_key` (G12; fixes 1229,
  1712, 7461), `source` (reads; its frontier is `read_frontier`), `land` (writes; fix 7022, an answer born without the
  unit's own weight, is the claim's form), `validate_proposal`, `validate_decided` (the decision's rungs: G9);
  `Q/refresh/asker.rs` and `Q/refresh/manual.rs` (fixes 1588 and 9176: a refresh writes under the class its asker had
  when the version was written, a refresh by hand as that asker: G12); `Q/refresh/calls.rs` (fix 8914: calls the
  decision, G9); `consume_arrivals` (the pending arrivals: heard changes, G2).
- Labels: `Q/outcomes.rs` `project_bound_*`, `outcome_labels*`, `stored_answers`, `standing_labels_in_txn` (a stored
  label read again under its asker's reach: STANDQ-I5, G12; fix 11827), `calibration_pairs*` (the fit is
  `typed-judgments`'), `person_changed_pairs*` (fix 566: a person's changed answer labels the model's prior; it reads
  Check-in's ask: G9); `Q/arrival.rs` the watches and the pending, deferred and root-source tables (heard kinds: G2,
  G112), the reach checks of `judge_fact` and `linked`, `answer_live`, `readable*` (the Gate's view: G12; fix 7461),
  `value_hash` (the label pins the fact's value by the core's fingerprint of the fact's row); `Q/windows.rs`
  `close_due_outcome_windows` (the job `standq.close`: G81), `closed_outcome_windows`, `fact_labelled`,
  `silence_stands`, `silence_hash` (reads). Fix 9918 (an erased answer takes its labels) is the erase's (G85).
