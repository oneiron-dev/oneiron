# pack-recall-ranking: the pure modules, ported ahead of the pack's first build

This crate holds, for now, only the PORT rows of the pack's brief (section 3) whose rules take values and give
values. No declaration, no body, no verb, no job. Old paths are relative to the old repository at `fc850abbb26`.
Each module's first line names the old file and lines it stands for. Nothing here reads a clock, draws a random
number, starts a thread or keeps state. Which of them the body calls is the next section: a module not called there
is NOT called by the body, whatever its entry below says of "the spine".

Numbers on the builders' machine (load about 21 to 42): 2,923 lines of Rust code and 1,224 lines of tests, which
stand for about 4,250 old lines. `cargo check -p pack-recall-ranking` takes 0.48 to 0.72 s after a one-line edit
and 5.0 s cold. The tests take 0.57 to 0.74 s after a one-line edit (build and run) and 0.14 to 0.17 s warm. 68 tests.

## Which modules the body calls (the mend run of 3 Dec 2026)

Called by the body (`src/body.rs`, `src/body/`): `blend_signals` (`recency`), `budget_cut` (`select_critical_first`,
the cut to the reader's budget), `claim_decay` (`access_factor`, `AgingPolicies`), `effort_plan` (`Effort`, `NowAnchor`;
which reads an effort makes is its plan, `src/plans/*.json`, which a test holds against `plan_reads`),
`empty_reply`, `evidence_floors` (`reply_abstains`, the floors), `linear_blend`, `match_rank`, `reply_presentation`
(efforts, forms, the deadline's zero), `time_score` (the read by time, `fusion_fetch_limit`, `scoped_word_read_limit`),
`turn_fold` (`AskedKinds`, `fold_messages_into_turns`). `plan` is no port: it is the form of an ask's plan. The status gate of old `pipeline/filters.rs` lines 23 to 156
is ported in the body itself (`body/ask.rs` `status_cut`): it reads a claim row, so it is not a pure module.

Ported, not called (one line each, with what it waits for):
- `affect_scores`: ported, not called: waits for the affect signal, off by default in the old code (whether a claim
  is critical, RANK-N3, and the caller's mood as a rating, a field the frozen `AskArgs` does not carry: the lead's word).
- `capability_budget`: ported, not called: waits for skills and agent definitions as candidates of a reply (rows of
  those packs' kinds read beside memory's: NAMES[skills], NAMES[agent-definitions]).
- `document_ladder`: `parse_ladder_ref` is called for a row's own key (`Step::Expand` opens the whole of a row served as
  a passage); the rest waits for a read of a document's rungs (their references are answered NEW).
- `next_read_policy`: ported, not called: waits for the loop of reads over run rows (RANK-N1) and the learned fit
  (G141). The steps an effort may take are kept beside it (`POLICY_STEPS`).
- `ranking_numbers`: ported, not called: waits for the scoring numbers as one Setting written on each run row
  (RANK-N1); the body reads the two numbers it uses as constants of `evidence_floors`.
- `rerank_order`: ported, not called: waits for the rerank, a model stage (G41).
- `scope_filters`: ported, not called: waits for the caller's facet and relationship as inputs (a field the frozen
  `AskArgs` does not carry: the lead's word) and a read of a claim's facet edges and world.

## The modules

Each entry gives: the old lines, the module, its public functions, the rules that could not be kept and why.

- **`budget_cut`** stands for `crates/oneiron/src/pipeline/budget.rs` lines 1 to 370, `pipeline/budget/selection.rs` (516) and
  `context_pack/builder/selection.rs` lines 13 to 37 (about 911 old lines; 600 new).
  `non_base_claims_fit(base: usize, non_base: usize, fraction: f32) -> bool`;
  `non_base_claim_cap(base, non_base, fraction) -> usize`;
  `redistribute_budget(caps: BudgetCounts, available: BudgetCounts) -> BudgetCounts`;
  `available_by_kind(rows: &[CutRow], share: Option<f32>, counts: impl Fn(&CutRow) -> bool) -> BudgetCounts`;
  `cut_to_budget(rows: &[CutRow], budget: BudgetCounts, share: Option<f32>) -> Kept { keep: Vec<bool>, share_held_back: bool }`;
  `cut_under_share(rows: &[CutRow], limit: usize, fraction: f32) -> Vec<bool>`;
  `select_reply_rows(results: &[CutRow], neighbours: &[CutRow], budget, (result_limit, neighbour_limit), share: Option<f32>) -> ReplyKept`;
  `select_critical_first<T>(rows: &mut Vec<T>, is_critical, admit) -> Vec<T>`;
  `truncate_critical_first<T>(rows: &mut Vec<T>, limit, is_critical)`;
  `keep_critical_through<T: Clone, E>(rows, is_critical, cut) -> Result<(), E>`.
  `CutRow { kind: BudgetKind, non_base_world, critical, matched }`.
  - Kept: the per-kind caps and the order in which surplus room goes to hungry kinds; the world share with
    `floor(fraction × claims)`; the room of matched rows (RECALL-NOW-ANCHOR-UNGATED-FILLS-SLOTS); critical rows
    first with their base support (FIX 9759, 9760, 11124); the round-2 and round-3 findings of #4451.
  - Changed: the old selection rescanned its held rows and the critical bases still to come once for every
    critical row, which is quadratic. Here held rows wait in one queue per section, the support needed is found
    by halving, and the surplus goes out in closed form. A property test runs the old selection unchanged against
    the new one, 4,000 cases for each of the three cuts.
  - Not kept: the drop of a row whose metadata the store could not read (the spine passes only rows it read);
    `pack_critical_accounting` (the spine computes it from `keep`; the old one listed in the order of a hash set).
- **`evidence_floors`** stands for `pipeline/budget.rs` lines 371 to 627, `vault/vector_evidence.rs` lines 1 to 45 and
  `crates/oneiron-base/src/config.rs` lines 255 to 297 (about 345 old lines; 328 new).
  `EvidenceFloors::checked(floor, strong) -> Result<EvidenceFloors, FloorsOutOfRange>`;
  `NoMatchFloors::{resolve(space, kind) -> Option<EvidenceFloors>, keys_space(space), media_space_floors(space, declared, kind) -> Option<EvidenceFloors>}`;
  `reply_abstains<I>(candidates: &[I], raw_scores: &HashMap<I, Vec<RawScore>>, space_evidence: &SpaceEvidence<I>, question: AbstainQuestion, floors: &NoMatchFloors, kind_of) -> bool`;
  `vector_evidence_abstains(has_text_question, has_vector_question, has_word_hit, evidence: &mut [VectorEvidence], floors, min_gap_ratio) -> bool`;
  `text_is_anomalous(text, repeat_run) -> bool`.
  - Not kept: kinds are names (`&str`), not the old type bytes. Floors keep the refusal and are never clamped.
  - Changed since: the old rule judged every score by one pair where no other was set. Here a space nobody set a pair
    for has no floors, and a pair may be set for a whole space (row a-space-nobody-measured-gets-no-floor).
- **`time_score`** stands for `pipeline/channels.rs` lines 28 to 59, 190 to 215, 512 to 605 and 972 to 1001, and
  `pipeline/support.rs` lines 113 to 214 (about 270 old lines; 250 new).
  `proximity_weights(now, anchor_end, alpha_base, alpha_range, alpha_tau_secs) -> (f64, f64)`;
  `learned_window(clock, anchor, learned) -> Result<(u64, u64), LearnedWindowMissing>`;
  `next_round_sigma(sigma) -> u64` and `TIME_ROUNDS` (nothing widens a window by rounds yet);
  `score_by_time<I>(row: I, clocks: RowClocks, scoring: &TimeScoring) -> TimeScore<I>`;
  `compare_time_scores`, `sort_time_scores`, `retain_best_time_scores(scores, keep)`;
  `normalize_range`, `midpoint`, `effective_range_width`, `window_radius(range_width, sigma)`,
  `interval_distance`, `point_interval_distance`, `intervals_overlap`, `sigmoid`, `resolve_sigma_secs`,
  `combine_proximity(clock, occurred, learned, floor)`;
  `fusion_fetch_limit(requested, list_depth)`, `scoped_word_read_limit(requested, depth)`,
  `scoped_vector_read_limit(requested, narrowed, depth)`.
  - Changed: the old `Auto` clock is named `Either`. The last tie-break is the row key's own order (the old one
    compared id bytes). The fusion's list depth is an argument, so the Setting `recall.fusion.list_depth` reaches it.
- **`ranking_numbers`** stands for `pipeline/params.rs` lines 1 to 335, the constants of `pipeline/types.rs` and
  `oneiron-store/.../phonetic_codes/npd.rs`, and `pipeline/temporal_bound.rs` lines 34 to 57 (about 380 old lines; 220 new).
  `RankingNumbers::{shipped(), checked(self) -> Result<Self, NumbersRefused>, temporal_widening_bound(requested), temporal_widened_request(requested, scope_widens, rows_counted_to_bound)}`;
  `RANKING_NUMBER_SPECS`; `RANKING_FORMULA_VERSION`.
  - Not kept: `digest` (sha256 over canonical JSON). A run row names a set by the core's fingerprint (a1).
- **`effort_plan`** stands for `pipeline/builder_effort.rs` lines 59 to 98, the effort table of
  `crates/oneiron-verb-wire/src/memory/recall/mod.rs` lines 20 to 83, and `pipeline/types.rs` lines 46 to 86
  (about 145 old lines; 171 new: the two tables are kept whole as defaults of Settings).
  `Effort::{name, from_name, reranks}`; `NowAnchor::of(both_clocks, at, rows)`; and, read by tests alone since an
  effort is a plan that is data: `EffortProfile::today(effort)`,
  `plan_reads(effort, profile, caller_named_window, now, rows) -> ReadPlan`;
  `half_life_days(table, kind) -> f32`; `HALF_LIFE_DAYS_BY_KIND`.
  - Open: the kind names in `HALF_LIFE_DAYS_BY_KIND` are the old engine's (`// NAMES[memory]`).
- **`reply_presentation`** stands for `memory/recall/presentation.rs` (64), `memory/recall/render_budget.rs` lines 1 to 13,
  `memory/recall/call_mode.rs` lines 1 to 38 and `oneiron-verb-wire/.../call_mode.rs` lines 10 to 45 (about 151 old lines; 161 new).
  `hedge_word_for_band(band)`; `hedge_word_for_confidence(confidence)`; `reply_form_from_name(name) -> Option<ReplyForm>`;
  `truncate_text(text, max_chars) -> String`; `render_token_budget(caller, reader) -> usize`;
  `AskedEffort::from_name`;
  `resolve_effort_and_deadline(asked, deadline_ms, default_effort, call_deadline_ms, light_deadline_ms) -> Result<(Effort, Option<u64>), ZeroDeadline>`.
  - Not kept: the upper bound of 60,000 ms on a caller's deadline (`// CHOICE[RANK-2]`, brief section 9). A
    deadline of zero is still refused.
- **`affect_scores`** stands for `rerank/affect.rs` (142), the range check of `oneiron-contracts/src/affect/vad.rs` lines
  20 to 95, `pipeline/affect.rs` lines 1 to 20 and 150 to 239, and `oneiron-store/src/config/retrieval_affect.rs`
  lines 1 to 90 (about 420 old lines; 210 new).
  `Rating::checked`; `ArousalFloor::checked(value)`; `strongest_rating_by_row(edges) -> Result<BTreeMap<I, Rating>, RatingRefused>`;
  `arousal_scores(candidates, ratings, floor) -> Vec<f32>`; `emotion_similarity_scores(query, candidates, ratings) -> Vec<f32>`;
  `emotion_similarity(stored, query) -> f32`; `AffectPolicy::{checked, shapes_availability, congruence_query}`;
  `affect_availability(policy, derived, aging: ClassAging, learned_at, now, arousal, critical) -> f32`;
  `congruence_multiplier(stored, query, weight) -> Option<f32>`.
  - Not kept: the identity hash each scorer built by hand, and the map it kept (a1, a17). `Rating` mirrors
    affect's published `Vad` (`// NAMES[affect]`). Reading a claim's stored rating, and whether its predicate is
    critical, is the spine's.
- **`blend_signals`** stands for `pipeline/blend.rs` lines 143 to 157 and 310 to 416, and `oneiron-store/src/long_interval.rs`
  line 5 (about 123 old lines; 75 new).
  `recency(now_secs, learned_at, half_life_days) -> f64`; `cosine_ghosts(vector_hits, word_hits, threshold) -> HashSet<I>`;
  `lift_contiguous(scores: &mut [f32], times: &[Option<(u64, u64)>], sigma_secs)`.
- **`next_read_policy`** stands for `pipeline/retrieval_policy.rs` (135) and the state check of
  `oneiron-verb-wire/src/store/retrieval_telemetry/state.rs` lines 132 to 150 (about 154 old lines; 110 new).
  `reply_is_enough(state)`; `seeded_next_read(state, allowed) -> NextRead`; `learned_choices(state, allowed) -> Vec<NextRead>`;
  `choose_next_read(state, measures, allowed, learning_on, learned_pick) -> Result<(NextRead, ChosenBy), StateNotFinite>`.
  - Not kept here: the posterior and its random draw. The fit is the Setting `recall.policy.fit` (G141), and the
    spine passes `learned_pick` with the draw already taken. A pick outside the allowed moves is not taken.
- **`document_ladder`** stands for `ingest/summary_ladder.rs` lines 1 to 38, 104 to 150 and 274 to 375 (about 187 old lines; 163 new).
  `fuse_document_lanes(lanes, weights: LaneWeights) -> Vec<DocumentHit<I>>`; `parse_ladder_ref(reference) -> Result<LadderRef, InvalidLadderRef>`;
  `rung_for(row: LadderRow, reference) -> Result<Rung, InvalidLadderRef>`; `next_ladder_ref(rung, source, section) -> Option<String>`;
  `section_text(spans, section) -> Result<String, InvalidLadderRef>`.
  - `LaneWeights::default()` holds today's 1.4, 1.1, 1.0 and 60 (`// CHOICE[R1-KEYS]`).
- **`match_rank`** stands for `pipeline/execution/channels/entity_rank.rs` (154 old lines; 105 new).
  `matched_by_question(parts, time_is_question) -> bool`; `rank_unmatched_below_matches(rows: &mut Vec<MatchRow<I>>, every_kind)`.
  Kept: FIX 22182.
- **`turn_fold`** stands for `pipeline/execution/channels/turn_fold.rs` lines 1 to 179, `memory/recall/selection.rs`
  lines 1 to 70 and `memory/recall/mod.rs` lines 92 to 97 (about 255 old lines; 135 new).
  `fold_messages_into_turns(rows, evidence, fold_of) -> HashMap<I, Vec<I>>`; `carry_evidence(turn, message)`;
  `rows_holding_distinct_results(rows, bound, fold_of) -> Option<usize>`;
  `AskedKinds::{new, listed, fold_mode, admits}`; `CONTAINER_KINDS`.
  - Open: the kind names are the old engine's (`// NAMES[memory]`).
- **`empty_reply`** stands for `context_pack/empty_pack.rs` lines 74 to 188 and `context_pack/validation.rs` lines 25 to 30,
  133 to 160 and 254 to 277 (about 173 old lines; 90 new).
  `empty_reason(has_rows, stage_reason, rows_considered) -> Option<EmptyReason>`; `empty_hint(reason, dropped) -> &str`;
  `check_rows_distinct(rows) -> Result<(), ReplyRowRefused<I>>`; `check_time_order(row, occurred, valid) -> Result<(), ReplyRowRefused<I>>`.

- **`scope_filters`** stands for `pipeline/filters.rs` lines 296 to 483 and 1104 to 1114, `claim/retrieval_scope.rs`
  lines 1 to 38 and `oneiron-store/.../relationship_scope.rs` lines 99 to 113 (about 255 old lines; 90 new).
  `FacetMode::checked`; `facet_scope(facet_targets, active) -> FacetScope`; `filter_by_facet(rows, mode, scope_of)`;
  `relationship_scope_includes(set, active) -> bool`; `filter_by_relationship(rows, mode, in_scope)`;
  `base_or_named_world_holds(named, world) -> bool`.
  - Left for the spine: the refusal of an active facet or relationship that is not a row of that kind (it reads
    the row), and the reads of facet edges, relationship sets and worlds.

- **`capability_budget`** stands for `pipeline/capabilities.rs` lines 1 to 20, 78 to 243 and 265 to 314 (about 220 old
  lines; 60 new).
  `take_capabilities(eligible: &[(I, CapabilityLane)]) -> Vec<I>`; `is_semantic_read(part) -> bool`;
  `skill_semantic_relevance(skills, parts) -> Option<HashMap<I, f32>>`; `PER_KIND_CAPABILITY_LIMIT`, `SKILL_RANK_CANDIDATE_LIMIT`.
  - Left for the spine: which rows are skills or agents and whether they are active and approved (row reads), and
    a skill's reliability score (the posterior of the pack that keeps skills), with the order inside the reranked
    block.

- **`rerank_order`** stands for `memory/recall/paid.rs` lines 54 to 57 and 770 to 799, and
  `pipeline/execution/channels/rerank.rs` lines 515 to 578 (about 100 old lines; 70 new).
  `rank_unscored_below(scores: &mut Vec<f32>, sent_empty: &[bool])`; `reported_model(name) -> bool`;
  `set_aside_unscored<T: Copy>(block: &mut [T], unscored: &[bool]) -> usize`;
  `cap_unscored(reranked: &[f32], set_aside: &mut [f32], past: &mut [f32])`. Kept: FIX 11772.
  - Changed: the old `rank_unscored_below` read the texts sent; here the caller passes whether each was sent empty.

## Left for the spine

These PORT rows, or the parts of them not taken above, are left for the spine. Each reads or writes a row, calls
the core or a model, waits, or holds a handle.

- The plan of reads: `pipeline/builder/` (1,137), `pipeline/execution/pack.rs` (880), `execution/types.rs`, `execution/mod.rs`,
  `pipeline/mod.rs`, `pipeline/types.rs` (except the constants taken). They run the reads over the store, so they
  become the body on the one task-graph executor (the ruling of 30 Nov).
- The index reads: `execution/channels/` (`mod.rs`, `text.rs`, `ppr_expand.rs`, `ppr_visibility.rs`, `ppr_work.rs`,
  `admit.rs`, `categories.rs`, `residence_page.rs`, `post_blend.rs`; `rerank.rs` goes with the rerank and
  `trace_assembly.rs` with the run rows), the collectors of `pipeline/channels.rs`, `scoped_channels.rs`,
  `support.rs` lines 1 to 112, `media_channel.rs`, `media_query_memory.rs` and `phonetic_vector_channel.rs`. Every one
  scans the store and becomes a read of Memory through the view. The graph walk is one (`MemoryCalls::graph_walk`, read
  by `src/body/walk.rs`); Memory has no read by time yet (brief section 5, NEW).
- Widening the time window: the rest of `temporal_bound.rs`. The window grows until it holds enough rows the reader
  may read, and a refused row does not count (#10363). That needs reads through the view; the cases are in
  `pipeline/tests/temporal.rs`.
- The blend: `blended_retrieval_scores` and `populate_access_factors` (the fusion is Memory's kernel; the decay
  applied once reads claim bodies), the reads of `pipeline/affect.rs` lines 21 to 149 (a claim's stored rating, a
  turn's annotation) and `criticality.rs` (65: reads the policy manifest).
- Status and facet filters: the rest of `pipeline/filters.rs`. The status gate of a claim, the note gate, the
  made-by test, stale federated worlds and the codebase and world sets all read a claim body or the store. Lines
  743 to 951 are the DROP row (who may read).
- Floors and budgets: the row reads of `pipeline/capabilities.rs` (see `capability_budget`) and the store-reading wrappers of
  `budget.rs` (`apply_context_pack_retrieval_budget`, `truncate_under_world_share`, `withhold_undisclosed`). Their
  rules are in `budget_cut`.
- The rerank in two passes: the rest of `memory/recall/paid.rs`, `paid/lineage.rs` and `execution/channels/rerank.rs`
  (the ladder, the bound words). They call `model.rerank`, pin what was served and check row versions (G113).
- The learned choice: `execution/retrieval_policy.rs` (237: the loop over the store) and the posterior (G141).
- The agent's own loop: `retrieval_loop.rs` (585: steps on a handle over the vault and the gate).
- Hydration: `hydration.rs`, the reference checks of `validation.rs`, `edge_walk.rs`, `working_set.rs`,
  `composed_producers.rs`, `context_pack/turn_fold.rs`, `source_ranking.rs`, `named_rows.rs` and `l2_evidence.rs`.
  They read rows.
- The door: `memory/recall/mod.rs`, `items.rs`, `selection.rs`, `conversation.rs`, `admission.rs`, `scope_honesty.rs`,
  `speculative.rs`, `stale.rs` and `task_verb/recall_door.rs`. They hold the door's state and read through the
  lane. `stale.rs` dates a federated world's stale stamp (federation is replaced); `speculative.rs` opens a
  session on the reader's lane; `recall_door.rs` starts the clock when the call arrives and answers the cut
  reply, which is the body's deadline from `cx`. `scope_honesty.rs`, `items.rs` and `conversation.rs` were not
  read in this run.
- The document ladder: the search and expansion that read rows, the check of the source's hash (the core's
  fingerprint) and the deep read on a first expansion (another pack's verb).
