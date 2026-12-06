# pack-memory-consolidation: the pure modules, ported ahead of the pack's first build

The pack's first build waits on the core (its brief's section 5: G49 for Memory's write of several derived items, G9 for
a verdict by a model). What does not depend on the core is ported here: values in, values out. No declaration, body,
verb, job or test through the Gate. Old paths are relative to the old repository at commit fc850abbb26; "lines" are the
old file's lines a module stands for. Every module names `core-pack-api` only (for `EntityId`, `ClaimId`, `Source`,
`Place` and the core's fingerprint `Id`).

Numbers on the builders' machine: lines of Rust 1,511 code and 634 tests; `cargo check -p pack-memory-consolidation`
after a one-line edit 0.33 s (median of 3), the workspace check after it 0.47 s, the tests 0.82 s (44 tests).

## The modules, in the order of their old lines

- `lanes` (292 lines) | `dreamer_consolidation/routing.rs` (246, whole but the key-making), `dreamer_consolidation/conflict.rs`
  lines 345 to 439 (`detect_conflicts`) and 570 to 589 (`corroboration_count`), `dreamer_consolidation/judge_context.rs` (55)
  | `normalize_text(&str) -> String`; `group_exact_restatements(&[(CandidateKeys, Option<ClaimId>)]) -> Vec<Vec<usize>>`;
  `Restatement<Hop>::absorb(&mut self, Restatement<Hop>)`; `detect_conflicts(&[(ConflictIdentity, Vec<u8>)], &[PriorHead])
  -> Result<Vec<ConflictSet>, LaneRefusal>`; `nominate_for_verdict(&[(CandidateKeys, Option<Vec<f32>>)], f64) ->
  Result<Vec<ConflictSet>, LaneRefusal>`; `cosine(&[f32], &[f32]) -> Result<f64, LaneRefusal>`;
  `replaces_single_valued_head(&[SetMember], Option<&HeadFacts>, bool) -> bool`; `replaces_bound_head(&ConflictSet,
  &[SetMember], Option<&HeadFacts>) -> bool`; `corroboration_count(usize, &[PriorSupport]) -> usize`
  | NOT KEPT: the making of a candidate's keys (`candidate_keys`: a predicate's rule normalizes text and names a topic field
  of a map value; canonical bytes sort a map's keys, #485-4) waits for the candidate's value form, which `claim-extraction`
  and this pack freeze together (the brief's section 8): the functions take canonical bytes the caller made. The
  identity's world, facet, relationship and project are the core's `Place`. Heads are indexed by identity instead of
  scanned for each group; nominations compare pairs inside one (subject, place) slice in the old order, and the
  joining keeps the old roots with a shortened path (the same sets in the same order). The predicate key rules as a
  Setting and their shipped file: the declaration's (spine).
- `strength` (259 lines) | `dreamer_consolidation/strength.rs` (446; the pure parts, lines 24 to 82 and 225 to 426),
  `oneiron-dreamer/src/strength_scoring.rs` (78), and the scoring half of the old record `selection.rs` (its `validate`,
  `unit`, `from_evidence`, `from_named`) | `is_unit(f64) -> bool`; `check_weights(&StrengthWeights) -> Result<(),
  StrengthRefusal>`; `check_scales(&StrengthScales) -> Result<..>`; `signals_from_evidence(&str, u64, u64, u64, u64,
  &StrengthScales) -> Result<StrengthSignals, StrengthRefusal>`; `signals_from_named(&BTreeMap<String, f64>) ->
  StrengthSignals`; `strength_score(StrengthSignals, &StrengthWeights) -> Result<f64, StrengthRefusal>`;
  `check_archive_policy(&ArchivePolicy) -> Result<..>`; `offered_to_archive(f64, &ArchivePolicy) -> bool`;
  `turn_diversity_key(&str, Option<&EntityId>) -> String` (FIX 395); `record_verified_sources(Option<StrengthObservations>,
  &str, Vec<ObservedSource>, u64) -> Result<StrengthObservations, StrengthRefusal>`; `restart_quiet_window(&mut
  StrengthObservations, u64)`; `archive_fence(&ArchiveCandidate, u64, &ArchivePolicy) -> Option<ArchiveFence>`
  | NOT KEPT: moments are milliseconds handed in (the old learned time was seconds times 1,000). Which claims are
  recorded (the consolidation's own generated claim, not a marker) and the reads of each source's revision, learned
  time and sitting are the spine's. The old shipped defaults (`selection_defaults.json`, `strength_defaults.json`) are
  not in the copy of the old tree read here: the weights default to the brief's Setting (0.7, 0.1, 0.1, 0.1); the
  scales (priors by predicate, default prior, frequency and variety scales, recency window) have no default here. The
  archive's snapshot row and the side tables are stored forms of the spine.
- `cohort` (191 lines) | `memory/claim_cluster.rs` (325) | `predicate_root(&str) -> &str`;
  `group_claims_into_cohorts(&[CohortClaim], f32) -> Result<Vec<Cohort>, CohortRefusal>`
  | NOT KEPT: the hash written by hand (lines 307 to 320) goes (a1): a cohort's id is the core's fingerprint under the
  purpose `consolidate.cohort`, so an id made by the old code does not equal a new one. The partition key holds the
  `Place` instead of (world, facet): it adds relationship and project, so no cohort joins claims of two of them (the
  brief's gate, sentence 6); this is stricter than the old key. A subject is an entity (the core's claim has no edge
  subject). The cosine sums in input order in single precision as the old scalar rule; the old vector paths summed in
  another order, so a likeness within a rounding step of the floor may fall the other side. Added ceilings: 2,048
  claims, 8,192 dimensions (complete-link compares a claim with every member of the cohorts it tries: the work grows
  with the square of one partition's size, inside that ceiling).
- `evidence` (105 lines) | `dreamer_consolidation/conflict.rs` lines 26 to 300 (the candidate buckets, a child's citation,
  the collapse of siblings' evidence) | `BucketKey::id(&self) -> Id`; `plan_buckets(&[(EntityId, String, Place)]) ->
  Vec<(BucketKey, Vec<usize>)>`; `citation_matches_source(&EvidenceRef, CitedKind) -> bool`;
  `collapse_verified_evidence(Vec<VerifiedEvidence>) -> CollapsedEvidence`
  | NOT KEPT: the bucket hash written by hand (domain `oneiron:dreamer-bucket:v2`) goes: the id is the core's
  fingerprint under `consolidate.bucket`, made from the same parts as a cohort's (`cohort::key_parts`). The parent's
  read of each cited source and the hash of the cited bytes (the cited stretch of a turn is `claim-extraction`'s
  `turn_text`) are the spine's; this module takes what the parent verified.
- `demotion` (84 lines) | `claim/demotion.rs` (328; the rungs, lines 43 to 248) and `decay_transition` of the old
  `write_envelope/claim_body/source_trust.rs` (FIX 22387) | `demotion_rung_after(DemotionState, DemotionLever) ->
  Result<DemotionRung, DemotionRefusal>`
  | NOT KEPT: a critical predicate parks the demotion for the Owner (Check-in's hold now); a weakening or stale mark of
  a claim that restricts someone's access is refused unless the Owner acts (a permission: the Gate's, and the risky
  Setting `consolidate.conflict.may_lift_restriction`); the weakening's successor and its signature (Memory's replace);
  the rung kept in a scope map (a stored form); the lookup of the claim's one edge to its subject (a read).
- `quote` (116 lines) | `dreamer_consolidation/executor/extraction/quote_binding.rs` (152; `claim-extraction`'s row: the
  brief's section 8 has this pack run the same rule again at settle, sharing no code) | `bind_quote(&str, &str) ->
  QuoteBinding`; `quote_is_at_span(&str, &str, (usize, usize)) -> bool`
  | NOT KEPT: the label of a source a call showed (`UnknownSourceLabel`): at settle the candidate names its pinned
  source. Added ceiling: a text of 4 MiB (the fold keeps a range per character).
- `preference` (112 lines) | `dreamer_consolidation/settle/preference_pair.rs` (95) and the bar and answer rule of
  `claim/observed_preference.rs` (lines 15 to 112 and 213 to 251; intent #7673) | `is_preference_predicate(&str) ->
  bool`; `is_observed_preference(Option<Source>, &str) -> bool`; `ObservedPreferenceBar::{CANON, met_by, for_subject}`;
  `observed_preference_supported(&[ObservationTurn], ObservedPreferenceBar) -> Option<bool>`;
  `preference_texts_agree(&str, &str) -> bool`; `preference_pair_moot(&str, Option<&PairClaim>, Option<&PairClaim>, u64)
  -> bool` (FIX 3079)
  | NOT KEPT: answers that are maps or lists (key order blind, every qualifier equal) wait for the value form; text only
  here. Which turn is the person's own (speaker against the agent's names) and which session is live: reads.
- `heads` (103 lines; REMOVED by the second mend run: its live rules, the one-head restatement and FIX 12043, stand
  in `plan::plan_round`, below) | `dreamer_consolidation/resources/prior.rs` (336; lines 151 to 260) and
  `dreamer_consolidation/resources/restated.rs` (197; lines 1 to 101, FIX 12043) | `head_standing(bool, bool, bool,
  &Place, &Place) -> Option<Standing>`; `HeadIndex::new(&[(ClaimId, CandidateKeys)])`, `HeadIndex::matching(&self,
  &CandidateKeys) -> Vec<(ClaimId, bool)>`; `route_heads(&[CandidateKeys], &HeadIndex, Vec<ConflictSet>) ->
  Vec<ConflictSet>`; `restates_unvetted_head(&CandidateKeys, ClaimId, Source, &[(ClaimId, CandidateKeys)]) -> bool`
  | NOT KEPT: the check that the caller may write each matched head (a permission: the Gate's view); the admission of
  heads and the read of the unlisted ones (reads); the old facet default and taint stamp of `restated.rs` are the
  place and the trust meet of the keys the caller makes.
- `retry_close` (84 lines) | `dreamer_promotion/resolved_outputs.rs` (314; the decision of lines 155 to 285, FIX 7325,
  FIX 7380, intent #9059) | `plan_retried_close(&RetriedAnswer, &BTreeMap<ClaimId, Vec<EntityId>>, &BTreeSet<ClaimId>,
  &BTreeMap<ClaimId, Vec<EntityId>>, Option<MarkerStanding>) -> MarkerClosePlan`
  | NOT KEPT: the close itself (Memory's move), its log and fence; the answers kept in an output's provenance (a stored
  form).
- `selection` (72 lines) | `dreamer_consolidation/selection.rs` (197) | `select_candidates(&[SelectionCandidate], u64,
  u64, u64, &StrengthWeights) -> Result<SelectionPlan, SelectionRefusal>`
  | NOT KEPT: the policy row, its Owner's timing door and its pin (Settings and the core's fingerprint); the windowed
  partitions and rungs of the dropped wake. Added ceiling: 65,536 candidates.
- `trust` (78 lines) | `source_meet` of `dreamer_consolidation/provenance.rs` (lines 591 to 606), `claim_source_rank`,
  `claim_source_widens_beyond` and `evidence_taint_blocks_consolidation` of the old store's `claim_lineage.rs`,
  `turn_trust_class` of `conflict.rs` (lines 317 to 343), `effective_evidence_source` of `dreamer_promotion.rs` (lines 225
  to 236) | `source_rank(Source) -> u8`; `source_meet(Source, Source) -> Source`; `evidence_trust_meet(impl
  IntoIterator<Item = Source>) -> Source`; `source_widens_beyond(Source, Source) -> bool`;
  `evidence_taint_blocks_consolidation(Source) -> bool`; `replacement_evidence_source(Source, Option<Source>) -> Source`;
  `turn_trust_class(TurnRole, bool) -> Option<Source>`
  | NOT KEPT: the core's `Source` has `PeerStated`, which the old order lacked: `// CHOICE[CONS-TRUST-PEER]` ranks it
  with Generated (one line for the lead).

## Left for the spine (PORT rows and files not taken, with the reason)

- The settlement row: `assembly.rs` (303; assembles a round from reads; its retry clock, lines 150 to 167, goes: a6);
  `persistence.rs` (272; writes); `evidence.rs` (727; verifies citations inside a read, the quote rule is `quote`);
  `support.rs` (136; constants of the dropped wake and MessagePack helpers: the codec is the core's); `value_projection.rs`
  (54; JSON to MessagePack: waits for the value form); `reviewed.rs` (117; reads the review state); `resources/signals.rs`
  (447; reads the signals' rows; its facet parsing of a scope map waits for the value form); the rest of `conflict.rs`
  (the marker's id and a claim's id from its identity: ids are
  Memory's and `cx.act`'s; canonical value bytes, #485-4: the value form).
- The verdict row, whole (`executor/conflicts.rs`, `executor/merge_resolution.rs`, `executor/decisions.rs` and its folder,
  `executor/root_bridge.rs`, `open_conflict.rs`, `retained_conflict.rs`, `retained_keep.rs`, `kept_ask.rs`,
  `executor/extraction/corrections.rs`, `executor/extraction/decided.rs`, `oneiron-dreamer/src/conflict_decisions.rs` and
  its folder): the question goes by the core's typed decision (G9); the old asks, ladder and retained alternatives'
  MessagePack forms are replaced. `conflict_decisions` is pure (it pages the questions, 63 ids a question, and reduces the
  answers: merge, supersede, accumulate, escalate), but its question and answer forms are the old bound job's and
  `claim-extraction`'s observations: port it against G9's form.
- Settling a parked conflict: `settle.rs` (1007), `settle/decision_pages.rs`, `settle/decision_projection.rs`,
  `settle/keep_approval.rs`: the settlement's ask for the old bound verdict (G9) and writes. `preference_pair.rs` is taken.
- Parallel children: `parallel.rs`, `root_evidence.rs` and its folder, `branch.rs`, `branch_scope.rs`, `provenance.rs`
  (but `source_meet`), `provenance/verified_citations.rs`, `resources/root.rs`, `resources/write.rs`, `resources/held.rs`,
  `nightly_merge.rs` and its folder: a child is a run of the agent, a branch's scope is the Gate's view, the writes are
  Memory's. Outlined only in this run (no pure function in the outlines): a next run reads `nightly_merge/` and
  `root_evidence/` whole for the rule that joins two children by the conflict rule and for #10633.
- The one-candidate writer: `dreamer_promotion.rs`, `writer.rs`, `scoped.rs`, `imported_keep.rs`, `settlement.rs`,
  `corrections.rs`, `admission.rs`: every write in the caller's transaction; the checks move to Memory's write (G49).
  Seen pure but small and tied to stored forms: `scope_with_taint` (a taint stamp in a scope map) and `same_axes` of
  `corrections.rs` (a marker against its replacement).

## Ported back by the second mend run (Sun 6 Dec 2026; the port lines 19 to 26 of the second reading)
- `plan::plan_round` | `dreamer_consolidation/resources/prior.rs` lines 178 to 201: a candidate is an exact restatement
  only when exactly one head matches its identity and that head's value equals it; else it is a member of the conflict
  with every head (`matches.len() == 1 && matches[0].1`). Test: `a_candidate_equal_to_one_of_two_competing_heads_adds_no_evidence_and_both_heads_stand_under_one_marker`.
- `plan::plan_round` | `dreamer_consolidation/routing.rs` lines 43 to 65: a value is folded only when its predicate's
  rule says `normalize_text`; else its exact bytes (`PlanRules::normalized_text`; empty until MC-2). Test:
  `only_a_predicate_whose_rule_folds_its_text_compares_folded_values`.
- `plan::plan_round` | `dreamer_consolidation/resources/restated.rs` lines 1 to 101, FIX 12043: a candidate equal to an
  unvetted generated head (believed, proposed, Generated or Inferred) of its identity is already said, whether or not
  the round listed it; an import keeps its review. Test: `a_candidate_that_restates_an_unvetted_head_is_already_said_and_writes_nothing`.
- `plan::plan_round` | `dreamer_promotion/admission.rs` lines 27 to 53 (`UnvettedTaint`): evidence from a tool's output
  or an import is held (`HeldWhy::TaintedEvidence`) at the new-claim, the support and the conflict lanes (never a
  member of an open marker); at the replace lane it was already a proposal. Tests also:
  `a_tainted_candidate_is_held_out_of_an_open_marker_and_the_clean_members_stay`. Test: `evidence_from_a_tool_or_an_import_is_held_and_never_makes_a_new_claim_or_supports_a_head`.
- `body::open_marker_members` | `dreamer_consolidation/settle/preference_pair.rs` lines 88 to 94, FIX 3079: a member
  stands while believed, not refused and holding now; a marker with fewer than two standing members is not open, on
  the page and in the count. Test: `a_marker_one_of_whose_two_members_is_replaced_is_no_longer_open_on_the_page_or_in_the_count`.
- `body::cohorts` | `memory/claim_cluster.rs` lines 166 to 200: the partition is (subject, predicate root, place), no
  value; the cohort id is bound to its members. Test: `claims_of_one_root_at_one_place_with_two_values_are_one_cohort_whose_id_is_bound_to_its_members`.
