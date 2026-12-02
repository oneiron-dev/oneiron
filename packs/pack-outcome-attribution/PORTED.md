# pack-outcome-attribution: the pure modules ported ahead of the spine

The spine has been built on these modules since (its declaration, forms and body): `NOTES.md` is the current account;
this page stays the record of the pre-port and of what it left.

The pack cannot make its first build yet (its brief, section 5: G1, G9, G15, G61, G76, G85, G99 and two NEW needs).
This run ported what takes values and gives values, from the old tree at commit fc850abbb26 (old paths are relative
to its root). No declaration, body, verb, job or test through the Gate: those are the spine's. Every module is pure:
no clock, random number, thread, file, socket or state kept by the process; a moment is an argument (`now`, `at`).
A Setting's value comes in as an argument, by the key's name in the brief, with today's number as its default.

## The modules

One line each: the old file and its lines; the module; its public functions; the rules NOT kept, and why.

- `labels` (src/labels.rs) | crates/oneiron-skill-attribution/src/types.rs 1-503 (less the two row shapes
  `AttributionJudgment`, `SkillEditProposal` and the borrowed `JudgeRequest`, `EditHunk`) | `OutcomeLabel::{ALL,
  word() -> &str, from_word(&str) -> Option<Self>, admitted_in(JudgedLane) -> bool, proposes_skill_edit() -> bool,
  slot() -> usize, charged() -> Charged, charges_edit_cost() -> bool}`, `JudgedLane::{word, from_word}`,
  `HunkAnswer::{certain, with_confidence, with_note}`, `UnclearReason::{word, from_word}`, `LabelSplit::{share_of,
  sole, held}`, the values `LabelShare`, `UnclearNote`, `TryEnded`, `FollowedState`, `DeviationCause`, `RoutingFacts`
  | not kept: the row shapes and their schema version (the stored rows are the spine's, REWRITE row); `charged` and
  `charges_edit_cost` were `class_subject` and `charges_edit_cost` of edit_distance/attribution/taxonomy.rs 539-566
  and `verdict_subject` of skill_attribution/judge.rs 497-508, now one place.
- `split` (src/split.rs) | crates/oneiron/src/skill_attribution/split.rs 129-347; `validate_share_vector` from
  crates/oneiron/src/edit_distance/attribution/taxonomy.rs 500-537 | `floor_from_per_mille(i64) -> f32`,
  `settled_split(JudgedLane, OutcomeLabel, &[f64], f32) -> Result<LabelSplit, SplitRefusal>`,
  `split_from_answers(JudgedLane, &[f64], Vec<HunkAnswer>, f32) -> Result<LabelSplit, SplitRefusal>`,
  `held_reason(JudgedLane, OutcomeLabel, f32, f32) -> Option<UnclearReason>`,
  `validate_share_vector(&[(OutcomeLabel, f32)]) -> Result<(), &str>` | not kept: split.rs 1-128 (the floor read
  from storage by the outcome's project and task type, FIX 2957 and FIX 7101: the spine reads
  `attribution.unclear.under` from `cx.settings` at the act's place), `classify_split_traced` (calls the model
  tier: `checkin.decide`, G9) and `measure_split_notes` (a measurement of the vault). Added: a ceiling of 4,096
  regions; the twice-named check of `validate_share_vector` is a set, not a scan of the vector per entry.
- `rule_tier` (src/rule_tier.rs) | crates/oneiron/src/skill_attribution/judge.rs 312-495 (the routing facts and
  `rule_verdict`, `AttributionRules::answer`) | `RULE_TIER_PIN`, `rule_label(&RoutingFacts) -> Option<OutcomeLabel>`,
  `rule_answers(&RoutingFacts, usize) -> Option<Vec<HunkAnswer>>`, `positive_finding(&RoutingFacts) ->
  Option<PositiveFinding>` (skill_attribution/positive.rs 24-41) | the executor check of skill_reliability/read.rs 150-165 (FIX 1435) is the same rule
  as `amendment::usable_executor` and is not written twice | not kept: the tier as a rung of the decision
  ladder (`DecisionProvider::decide` over the call's state) and the model tier, judge.rs 1-311: both go through
  `checkin.decide` (G9); the facts are typed values here, not strings read back from the call's state.
- `amendment` (src/amendment.rs) | crates/oneiron/src/edit_distance/attribution/taxonomy.rs 1-499 (the cause, the
  routing of `classify_amendment_traced`, the judgment's executor key and judge-model check; origin.rs 21 for the
  unknown executor; origin.rs 23-24 and 143-152 for the stamp's shape) | `usable_executor(&str) -> Option<&str>`, `lapse_agent(&[(LabelShare, Option<Id>)]) -> Option<Id>`,
  `lapse_lesson_text(&str) -> String` (edit_distance/attribution/projector.rs 327-340),
  `AmendmentCause::{word, from_word}`, `route_amendment(Option<AmendmentCause>) ->
  AmendmentRoute`, `unjudged_split(AmendmentRoute, &[f64], f32) -> Result<Option<LabelSplit>, SplitRefusal>`,
  `executor_key(Option<&str>) -> &str`, `drafted_on_judge_model(Option<&str>, Option<&str>) -> bool`,
  `preference_share(&LabelSplit) -> Option<f32>` | not kept: `AmendmentEvidence`, `AmendmentJudgment`,
  `HunkRange`, `HunkLabel`, `PreferenceProposal` (row shapes and stored positions: the spine's); the edit mass of a
  hunk (a Myers line diff) is `correction-record`'s measure and comes in as `masses`.
- `edit_cost_charges` (src/edit_cost_charges.rs) | crates/oneiron/src/edit_distance/attribution/cells.rs 186-249 and
  355-392 (`judgment_rows`, `charges_subject`, `charged_cells`, `outcome_of`) | `edit_cost_landings(&[(LabelShare,
  Option<Id>)], Option<Id>, Option<Id>, &str) -> Vec<CellLanding<Id>>`, `charges_subject(&[(LabelShare,
  Option<Id>)], Id, &str) -> bool`, `edit_outcome(bool) -> EditOutcome` | not kept: the learning cell's key, its
  evidence row and its write (Setting's measured value, the spine's), the scope's digest past its length (the
  core's fingerprint), the judge's pin and the judge-model flag on the evidence (the spine copies them from the
  judgment).
- `reliability_estimate` (src/reliability_estimate.rs) | crates/oneiron/src/skill_reliability/posterior.rs 1-212;
  floor.rs 60-76 and 154-240 (the decision and the head picked); ledger.rs 515-712 (the tally); provenance.rs
  81-160 (the origin); crates/oneiron-contracts/src/posterior.rs 9, 52-80 (mean, spread, lower bound) |
  `SkillOrigin::{prior_key, default_prior}`, `origin_of(OriginFacts) -> SkillOrigin`,
  `scan_cleared_the_bytes(Option<&str>, Option<&str>) -> bool`, `ReliabilityEstimate::{from_prior(SkillOrigin,
  Option<[i64; 2]>), checked(f32, f32) -> Result<Self, EstimateRefusal>, apply(bool),
  apply_attributed(AttributedOutcome), observations, mean, lower_bound, pick_score(u32, i64) -> f32}`,
  `combine_person_observation(Option<(bool, f64)>, Option<(bool, f64)>) -> Option<(bool, f64)>`
  (skill_reliability/projector.rs 101-117), `charging_share(f32) -> bool`, `latest_amended_verdicts(&[AmendedVerdict<S>]) -> Vec<&AmendedVerdict<S>>`
  (skill_reliability/amended.rs 118-121 and 332-345), `OutcomeTally::estimate(ReliabilityEstimate)`, `tally_outcomes(tries, BTreeMap<String, f32>, &BTreeSet<String>)
  -> OutcomeTally`, `floor_decision(&ReliabilityEstimate, f64, i64, i64) -> FloorDecision`,
  `pick_head(&[(Id, f64)]) -> Option<Id>`, `beta_mean(f64, f64) -> f64`, `beta_std_dev(f64, f64) -> f64` | not kept:
  the codec of the stored body (REWRITE row); the read of the scan verdicts and hub alias (`hubs.signals`, the
  spine's), of the learning cells (`priors.rs`, `learning` is Setting's) and the write of the quarantine proposal
  (now a question of `tasks`, CHOICE attr-7). Changed: the floor and the explore weight are per mille (Settings);
  a prior below one falls back to the origin's default; a loss weight or an amended share that is not a finite
  number at or above zero adds nothing (the old code relied on its callers for that).
- `substitutions` (src/substitutions.rs) | crates/oneiron/src/edit_distance/miner/mining.rs 415-635; config.rs 46-54
  and 108-198 (the token ceiling, the lexicon); hunks.rs 1-144 | `substitution_pair(&str, &str) ->
  Option<Substitution>`, `line_substitutions(&str, &str) -> Result<Vec<Substitution>, MinerRefusal>`,
  `paired_lines(&str, &str) -> Result<Vec<(Substitution, Option<i32>)>, MinerRefusal>`,
  `reconstructed_hunk_lines(&str, &str, &str, &str) -> Result<Vec<i32>, MinerRefusal>`,
  `classify_substitution(&str, &str) -> SubstitutionClass`, `MinableRegions::{of(bool, regions) -> Option<Self>,
  admits(Option<&R>) -> bool}`, `TONE_LEXICON`, `MAX_SUBSTITUTION_TOKENS` | not kept: `hunk_substitution_ranges` and
  the recorded-window arm of `substitutions` (they read the retained artifact's op spans: the spine's, through
  `correction-record`); a position is the endpoint line, not the old `HunkRange` (artifact, peer, counter, length),
  which is a stored form. Added: a 16 MiB text ceiling; a hunk's pairs are a set, not a scan per endpoint line.
- `patterns` (src/patterns.rs) | crates/oneiron/src/edit_distance/miner/model.rs 207-276 (the bucket); emission.rs
  73-216 (when a cluster may propose again); mining.rs 95-125 (the threshold) | `PatternBucket::{observe(Receipt,
  Option<Skill>, u64, bool), count, skill, receipts, makes_pattern(i64) -> bool}`, `fold_patterns(observations) ->
  (BTreeMap<Key, PatternBucket>, bool)`, `may_propose_again(LastProposal, u64, i64) -> bool` | not kept: the mint
  marks, the watermark and the stored evidence record (rows and the feed's cursor: the spine's); the cluster handle
  hash (the core's fingerprint); the preference's "in force" read (`LastProposal::Lapsed` is the spine's answer).
  Added: a set for the distinct receipts (the old scan of the receipts per fold was quadratic), ceilings on
  receipts per bucket and buckets per pass.
- `persistent_failure` (src/persistent_failure.rs) | crates/oneiron/src/edit_distance/attribution/worsening.rs 1-84,
  231-286, 344-400; triage.rs 44-107, 676-725 | `WorseningSignal::word`, `edit_cost_climbs(f64, f64, f64) -> bool`,
  `rejection_run(Vec<SubjectOutcome<P>>, &str, i64) -> Result<Option<(u32, String)>, CheckRefusal>`,
  `recent_change(pieces) -> Option<(String, String, String, u64)>` | not kept: the triage packet and its escalation
  (a question of `tasks`), the cut to `attribution.triage.max_receipts` (the packet's read), the heads' ids in the
  climbing signal (rows). The run length is `attribution.triage.rejections_in_a_row` (was a constant, 3).
- `floor_fit` (src/floor_fit.rs) | crates/oneiron/src/skill_attribution/calibration.rs 25-211;
  crates/oneiron-records/src/skill_attribution/calibration.rs 1-60 | `fit_unclear_floor(JudgedLane, &[AuditCase],
  f32) -> Result<FloorFit, FitRefusal>`, `per_mille_at_or_above(f32) -> i64`, `held_out_cases() -> [(RoutingFacts, Option<OutcomeLabel>); 5]`
  (skill_attribution/audit.rs 175-214, the five cases as constants) | not kept: the write of the fit as a
  Setting check (Setting's verb, the spine's job) and the decision receipts on a case (FIX 11515: the spine keeps
  them beside the batch); `AuditCase` holds `pinned: bool` where the old held the pin and the model. Changed: the
  old fit replayed every case under every candidate floor (quadratic in the batch); each case is now reduced to the
  floor up to which it attributes, and a property test compares the score with the old replay.
- `lessons` (src/lessons.rs) | crates/oneiron/src/actor_claims/craft_read.rs 20-24, 226-258 (`is_current_craft`'s
  window, `craft_order`, `craft_note_line`) | `LESSONS_HEADING`, `LessonKind::word`, `in_force(Option<u64>,
  Option<u64>, u64) -> bool`, `reading_order(Option<u64>, u64, Id) -> Reverse<(u64, Id)>`, `lesson_line(LessonKind,
  &str) -> String` | not kept: which notes are craft (predicate, surfaceable, approved or native: Memory's claim
  state and the view), the JSON message a call is shown and its manifest rows (the reader's form, the spine's; it
  would need `serde_json`), the live-support read (Memory).
- `lineage_credit` (src/lineage_credit.rs) | crates/oneiron/src/skill_attribution/late_credit.rs 145-252;
  credit_join.rs 379-388; contribution.rs 107-112; contribution_targets.rs 1-60; decay_fit.rs 1-50 |
  `ContributionTarget::removed`, `contributed(bool, bool) -> bool`, `decay_observation(bool, bool, bool) ->
  Option<f64>`, `decay_from_per_mille(i64) -> f64`, `late_shares(CreditRule, &[UsedEdge<Id>], &[Id], Option<Id>,
  &BTreeMap<Id, BTreeSet<Id>>, &BTreeSet<Id>) -> Result<Vec<LateShare<Id>>, WalkRefusal>`,
  `subject_masses(&[Id], &[LateShare<Id>]) -> BTreeMap<Id, f64>` | not kept: the reads of the edges, the
  ancestors and the skill rows (the caller hands them in), the sealed credit receipt and its redaction on an erase
  (Memory's `erased with`), the experiment's identity hash (the core's fingerprint). Changed: a chain is kept as
  links to its parent, not a path copied at each step; a ceiling of 256 steps and 65,536 edges.

## Left for the spine

Every PORT row of the brief's section 3 (no COPY row exists), and what of it this run did not take:
- The six labels and the one split path: judge.rs 1-311 (the model tier, `checkin.decide`, G9); causes.rs (171,
  stored cause rows and the judge's supersession); split.rs 1-128 (the floor read by place); row_ids.rs (24, row ids).
- The witness of a use: trace.rs, derivation_witness.rs, outcome_source.rs, judge_binding.rs,
  skill_reliability/callable.rs: all read the run's record and receipts (G15, G61). Not one pure rule was found
  without that read; FIX 3611, FIX 3103 and FIX 1877 are the spine's tests.
- Late credit: credit_join.rs except the masses (sealed receipts, adjustments, reconciliation: rows),
  credit_judge.rs (103, not read: it judges a credit through the judge), contribution.rs except the rule (writes the
  pair), contribution_admission.rs (367, not read: admission reads rows), queue_revision.rs (75, a queue: declared
  work). FIX 3241, FIX 10108 and FIX 3610 are about sealed and stored credit: the spine's.
- Projection, the sweep, a replaced judge: projector.rs, sweep.rs, judge_supersession.rs, decision_receipts.rs,
  pack_learning.rs, positive.rs (except the finding), health_review.rs: they read and write rows in order; the receipt pump is the feed's.
- The unclear ledger: unclear.rs (490, the ledger's rows and its ask, `tasks.ask`), audit.rs except its cases (runs
  the held-out audit through the judge and keeps its reports).
- Reliability: projector.rs (983, except the person rule), read.rs (416), amended.rs (410, except the share rule and the later verdict), anchored_amendment.rs (326), rule_outcome.rs
  (169), priors.rs (84), resident.rs, archive.rs, equivalent.rs, mod.rs, and the rest of floor.rs and ledger.rs: all
  read or write cells, claims or side tables.
- The split of an amended piece of work: rejection.rs (332, the judgment of a rejection, FIX 7823, writes rows),
  evidence_judge.rs (896, the model tier), cells.rs (435, except the plan of landings), causes.rs (348), projector.rs (597, except the lapse's agent and text), audit.rs (226),
  origin.rs (152, the executor stamp read from the attempt, FIX 9812; only the unknown key is here), mod.rs, and the
  packet and escalation of triage.rs. FIX 8264 and FIX 11638 (labels kept for one agent) are reads by agent: the
  spine's.
- The miner: policy.rs (287) and target.rs (86): the route of a substitution by a policy manifest's rows; the
  design replaces the manifest with the miner's rule file in the declaration, so its form is the spine's to decide;
  feedback.rs, store.rs, erase.rs, observed.rs, influence.rs, win.rs, stored_fields.rs (rows, marks, watermark);
  compile.rs (482, not read: writes the proposal of a rule, `skills.save`). FIX 9805 (a reviewed claim's teaching
  copies go with it) is Memory's `goes with`.
- An agent's own lessons: validate.rs (223) and evidence.rs (175) were read: both are the shape and sources of a
  stored `actor.*` claim, which become Memory's proposed claim, held at birth (G99, NEW); write.rs, craft_read.rs,
  archive.rs, archive_references.rs, imported_chat.rs, mod.rs (rows); craft_read.rs except the window, the order and
  the line. The note's normalizing under `attribution.lesson.note_bytes` (floor 128, ceiling 16,384) is in rows.rs, a
  REWRITE row: the spine writes it.
