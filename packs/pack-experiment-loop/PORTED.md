# pack-experiment-loop: the pure rules ported ahead of the first build

Old paths are relative to the old repository at commit fc850abbb26; lines are the parts each module stands for. Every
module takes plain values and gives plain values: no row, no clock, no random draw, no thread, no file, no socket, no
state kept by the process. A digest, a moment or a seed the old code took itself is an argument here. Ceilings named
"of this port" are new: the old code took any count there.

## Modules

- `goal_vector` | `crates/oneiron/src/skill_optimize/gate/goal_axis.rs` 46-73, 424-461; `gate/verdict.rs` 1-180;
  `gate/decision/commit.rs` 90-162 (the order of the ruling); `gate/ledger.rs` 15-68 (the vector checks);
  `gate/basis.rs` 485-497; `skill/learning_judge.rs` 24 |
  `validate_goal_axes(&[AxisSpec]) -> Result<(), GoalVectorRefusal>`, `validate_score(f32) -> Result<f32, _>`,
  `validate_goal_vector(&GoalVector) -> Result<(), _>`, `dominates(&GoalVector) -> bool`,
  `floor_regressed(&GoalVector) -> bool`, `is_tradeoff(&GoalVector) -> bool`,
  `gains_and_losses(&GoalVector) -> (BTreeSet<String>, BTreeSet<String>)`, `headline(&GoalVector) -> Option<AxisScore>`,
  `rule_on_vector(&GoalVector, VectorContext) -> Disposition`, `Disposition::{as_str, parse, admits,
  leaves_proposal_open, closes_proposal, is_refusal}`, `check_verdict_row(Disposition, &GoalVector, bool) -> Result<(),
  VerdictRowRefusal>` | not kept: `DeferredCycleCap` and the cycle cap (the dial of two accepted edits, brief section 9,
  CHOICE[exp-6]); the tier, the judge's cadence and the give-up are inputs (`VectorContext`), read by the spine; the
  `HeldOutVerdict` row is the spine's declared row; `GOAL_AXES_MAX` 64 is new.
- `tradeoff_steps` | `gate/tradeoff.rs` 60-112, 156-190; `gate/tradeoff/ladder.rs` 20-140, 470-490;
  `gate/tradeoff_capacity.rs` 1-66; `gate/deferred_approval.rs` 45-79; `gate/project_goal.rs` 172-209 |
  `validate_preferences(&[TradeoffRule], &[TradeoffRule], Option<DecisionBand>) -> Result<(), TradeoffRefusal>`,
  `matching_rule(authored, project, learned, gains, losses) -> Option<(TradeoffChoice, String)>`,
  `project_rules(&[ProjectPreference], &BTreeSet<String>) -> Vec<(TradeoffRule, String)>`,
  `plan_tradeoff(&GoalVector, TradeoffInputs) -> Result<TradeoffPlan, TradeoffRefusal>`,
  `learn_pick(&mut Vec<TradeoffRule>, &GoalVector, TradeoffChoice)`,
  `carries_deferred_approval(&GoalVector, &GoalVector, TradeoffStep) -> bool`,
  `capacity_crossings(usize, usize, u64, Option<u64>) -> Vec<CapacityCrossing>` | not kept: the question's digest
  and the Jev verdict's 64-hex digest and model pin checks (hashing is the core's; the judgment comes through
  `checkin.decide`); the ask, its role chain and who may answer (`tasks.ask`, the spine); the rule count stays an
  advisory, never a refusal (FIX 8771, 8847), so no ceiling on rules.
- `campaign_verdict` | `crates/oneiron/src/autoreason_campaign/verdict.rs` 17-150, 295-386, 414-418 |
  `held_out_decision(&ArmHeldOut, &ArmHeldOut, f64) -> Result<HeldOutDecision, CampaignVerdictRefusal>`,
  `check_held_out_decision(..) -> Result<(), _>`, `campaign_verdict(&ArmHeldOut, &ArmHeldOut, &HeldOutDecision, f64)
  -> Result<CampaignVerdict, _>` | not kept: the binding of a report to its configuration (split datasets, metric pins,
  the external anchor), which reads the old report types (`report.rs`, `config.rs`): left for the spine.
- `campaign_dominance` | `autoreason_campaign/general.rs` 1-114, 151-243 | `validate_search_axes`,
  `validate_metric_axes`, `validate_splits`, `validate_lease`, `validate_overlap_floor`,
  `decide_held_out(&[MetricAxis], &BTreeMap<String, f64>, &BTreeMap<String, f64>, bool) -> Result<(CampaignDecision,
  bool), CampaignShapeRefusal>` | the dominance is `goal_vector`'s over the signs of the deltas (one place); the OF-366
  replay (`decide_of366_held_out`) needs the old report and config: left for the spine.
- `output_archive` | `autoreason_campaign/archive.rs` 40-400; `archive/axes.rs` 1-150; `coverage.rs` 80-180, 273-310 |
  `ArchiveDescriptor::{validate, validate_cell, nearest_cluster}`, `OutputArchive::rebuild(&str, &ArchiveDescriptor,
  &[Placement], &[Score]) -> Result<OutputArchive, ArchiveRefusal>`, `best_of_each_cell`, `output`, `cell_counts`,
  `needs_axes_reproposal`, `coverage`, `CoverageFloor::{project, preserves_coverage, lost_cells, axis_score}` | not
  kept: the pin's version and goal digests (the pin version is an argument); the judge seam and the receipts' minting
  (`archive/judge.rs`, `producers.rs`, `records.rs`); the goal's coverage-floor check reads the goal record (the
  spine); the repeated-centre scan was quadratic and is now a set; `AXIS_BINS_MAX`, `CLUSTERS_MAX`,
  `EMBEDDING_DIMENSIONS_MAX`, `ARCHIVE_RECEIPTS_MAX` are new.
- `parent_selection` | `autoreason_campaign/research/estimator.rs` 1-95, 142-296; `selection.rs` 1-40, 59-99,
  143-321; `crates/oneiron-verb-wire/src/autoreason_campaign/research.rs` 80-85 | `reward(f64, f64, f64) -> f64`,
  `validate_ladder(&[PriorSeed]) -> Result<(), SelectionRefusal>`, `benchmark_won(u64, u64, f64, f64) -> bool`,
  `branch_beliefs(&BTreeMap<[u8; 16], TreeNode>, [u8; 16], [u8; 16], &[PriorSeed]) -> Result<Option<BTreeMap<..,
  BranchBelief>>, _>`, `information_gain(f64, f64) -> f64`, `decide_experiment(SelectionPolicy, SelectionRound) ->
  Result<SelectionDecision, SelectionRefusal>` | not kept: the benchmark's record and the policy's read (rows); the
  run tree comes in as a count of direct children per node, so its duplicate-node refusal is the map's; the lineage
  keeps 1,024 (`LINEAGE_MAX`, the chief's ruling), `TREE_NODES_MAX` 16,384 is new.
- `judge_statistics` | `skill_optimize/judge_swap.rs` 70-90, 442-480, 537-561; `judge_swap/anchors.rs` 100-165;
  `crates/oneiron/src/learning/judge.rs` 212-266; `skill_optimize/labels.rs` 110-140, 167-172;
  `skill/learning_judge.rs` 1-22 | `wilson_upper(u32, u32) -> f64`, `takeover_verdict(&[DivergenceCase], Option<f64>,
  u32) -> TakeoverVerdict`, `answers_agree(&JudgeAnswer, &JudgeAnswer, f64) -> bool`, `share_as_answer`,
  `sides_with(&[JudgeShadowAnswer], &JudgeAnswer, f64) -> Option<String>`, `tie_breaker_sides_with(.., f64)`,
  `count_sided(.., &str, bool) -> usize`, `LabelRecheck::{in_anchor, recheck_due}`, `label_text_valid(&str, usize)`
  | `WILSON_Z` stays 1.645. Not kept: the two `wilson_upper` of the old code differed at n = 0 (one gave the bound of 0
  of 1, the other 1); one function gives 1, which no verdict reads (a family needs 8 cases). The pair tag (a hash),
  the kept cases, retests, asks and receipts are rows: the spine's.
- `speech_scoring` | `crates/oneiron/src/ingest/meeting_audio/metrics.rs` 1-359 | `wer_counts(&[&str], &[&str]) ->
  Result<WerCounts, ScorerRefusal>`, `WerAlignment::{new, advance(.., Option<usize>)}`, `aggregate_wer`,
  `E3Assignment::{new, advance(Option<usize>)}`, `e3_score(&BTreeMap<String, String>, &BTreeMap<String, String>) ->
  Result<E3Score, _>` | changed: the deadline that read `Instant::now()` is a step budget the caller hands in; labels
  are ordered maps (the old hash map drew a random state). Kept: any input size, the only refusal is memory
  (`try_reserve`); the brief's added line says the speech evaluation refuses no count, so no ceiling on tokens or
  clusters: the step budget bounds each call.
- `live_give_up` | `skill_optimize/gate/live.rs` 26-64, 296-316, 416-470, 476-490 | `next_stall_streak(Option<
  PreviousPass>, &BTreeSet<String>, &AxisWidths) -> u32`, `inconclusive_give_up(u32, u32, u32, u32) ->
  Option<InconclusiveGiveUp>`, `cost_scores(f64, f64) -> (f32, f32)` | the report and its binding are rows.
- `online_axis` | `skill_optimize/goal_axes.rs` 1-200, 271-300, 330-345 | `validate_plan(&[String], &[String], u32)
  -> Result<(), OnlineAxisRefusal>`, `Interval::checked`, `OnlineAxisState::{new, separated, next_arm, record,
  counts, outcome}`, `mean_human_minutes(&[OnlineAxisState]) -> Option<(f64, f64)>` | the pull loop is a state machine
  the spine drives (each pull is a paid call under the caller's Grant); the incumbent's body binding and the held-out
  read are rows; `PULLS_PER_AXIS_MAX` 4,096 and `PLAN_AXES_MAX` 64 are new.
- `paired_estimate` | `skill_optimize/eval_set/measurement/statistics.rs` 1-240;
  `crates/oneiron-records/src/skill_optimize/eval_set/measurement/statistics.rs` 1-80 | `estimate(&[PairedScores],
  &BTreeSet<String>, u32, u64) -> PairedEstimate`, `MeasurementMethodPin::current()` | the seed is an argument (the
  old code hashed `SEED_DOMAIN` with the request digest); `ESTIMATE_FAMILIES_MAX` 4,096 is new.
- `sufficiency_card` | `skill_optimize/eval_set/sufficiency.rs` 1-192, 203-231 | `sufficiency_card(SufficiencyInput) ->
  Result<SufficiencyCard, SufficiencyRefusal>`, `SufficiencyCard::approves`, `UnknownReason::labels_help`,
  `label_ask_wanted(&SufficiencyCard, &str, &str, &str) -> Result<bool, _>` | the ask's row, its id and its minutes
  are the spine's (`tasks.ask`); `FLOOR_SLICES_MAX` 256 is new.
- `honesty_audit` | `skill_optimize/gate/measurement.rs` 12-30, 100-145 | `honesty_floor(&[String], &[HonestyFinding],
  &[HonestyFinding]) -> Result<AxisScore, HonestyAuditRefusal>`, `validate_blind_pairs(&[String]) -> Result<(), _>` |
  the findings are gathered by the spine.
- `blind_pairs` | `skill_optimize/decisions/replay_pairs.rs` 1-35, 110-200; `decisions.rs` 41 |
  `closest_pairs(&[ReplayResponse], &[Option<f32>], usize) -> Result<Vec<[usize; 2]>, BlindPairRefusal>` | the
  response scores come in as values (the `response_score` question and the pair's preference state are the spine's,
  through `checkin.decide`); `MAX_BLIND_PAIRS` 32 is now refused above, where the old code only ever passed it.
- `writer_brief` | `skill_optimize/brief.rs` 28-51, 555-602; `skill_optimize/dials.rs` 35-40 |
  `bounded_brief_files(Vec<(String, String)>) -> Vec<BriefFile>`, `rests_only_on_development(impl IntoIterator<Item =
  &str>, impl Fn(&str) -> bool) -> bool`, `writer_text_valid(&str, usize) -> bool` | the held-out split is the core's
  hash of (target, receipt), handed in as a function; the brief's reads (the reliability citations, the development
  receipts) are rows; the draft's own checks live in `job.rs`, a REWRITE row, and stay with the spine.
- `lineage_walks` | `skill_optimize/exploration_trial/routing.rs` 80-135; `exploration_trial.rs` 71-74;
  `autoreason_campaign/authoring.rs` 341-344 | `lineage_route(K, FnMut(K) -> Result<Option<R>, E>, FnMut(K) ->
  Result<Option<K>, E>) -> Result<Option<(K, R)>, E>`, `within_project(K, K, FnMut(K) -> Vec<K>) -> bool` | the
  reads are the caller's functions; the ceilings 1,024, 256 and 4,096 (`TOURNAMENT_HOPS_PER_CALL`) stay in code (the
  chief's ruling). The tournament's resumable walk is a REWRITE row: the spine's.

Constants that the brief's section 2 makes Setting keys are today's defaults here; the rules that read them take them
as arguments (`min_cases` of `benchmark_won`, the passes of `inconclusive_give_up`, `agreement`, the family minimum
of `takeover_verdict` and `estimate`, the label's byte limit). Still constants: `CI_LEVEL` (pinned into
`MeasurementMethodPin`; the key `experiment.confirm.interval` would change the pin), `KEPT_CASES`, `RETESTS`,
`SHADOW_CASES` (read by the spine's shadow pass).

## Left for the spine

Every PORT row of the brief's section 3 not taken, or taken in part:
- The goal's axes: `skill_optimize/goal_binding.rs` (140; reads the claim's entries in a transaction);
  `gate/basis.rs` (the held-out split hashes a receipt: the core's hash; the rest reads rows); `gate/preflight.rs`,
  `gate/project_goal.rs` (the role chain), `gate/judge_binding.rs`, `gate/decision.rs` (the scoring run, and the
  judge's cadence of 5 fresh labels, which counts rows), `gate/live.rs` (the report rows), `gate/measurement.rs`
  (`measure`, `anchor_score` and `world_labels_digest` digest their input).
- The trade-off: `skill_optimize/tradeoff_route.rs` (305) and `response_pair.rs` (97) read and write rows (the
  route to a project's board, the kept pick); `decisions.rs` (580) asks the typed judgments (its judgment kinds and
  state fitting were not read in this run's minutes); `decisions/replay_pairs.rs` but the pairing (the questions).
- Case sets: `skill_optimize/eval_set.rs` (737) and `eval_set/` but `measurement/statistics.rs` and `sufficiency.rs`
  (cut, seal, exposure, retire, authoring, doors, erase): their functions are methods over rows (`eval_set.rs`,
  `cohort.rs` read whole for their signatures); the near-copy audit of `cut_audit.rs` is pure in its scoring but
  normalises with NFKC (the old code's unicode-normalization crate), hashes each shingle (the core's hash) and compares
  every member with every other case (it needs a ceiling): a choice for the spine.
- Live measurement: `skill_optimize/exploration_trial.rs` (457; the stall question is rows and an ask).
- The tree of candidates: `autoreason_campaign/research.rs` (591) and `research/{binding, children, continuation,
  continuation/pass, recording, source_erase}.rs` (rows; the pass size, 16 steps over 32 roots there, is the Setting
  `experiment.pass.max_steps` and `max_roots`, not set here: no cap); `config.rs` (489; the OF-366 configuration, pure, but built on the
  claim tournament's and the extraction evaluation's types, `dreamer_runner`, `dreamer_tournament`, `extraction_eval`,
  whose owners are other packs: the spine decides whether the OF-366 shape survives).
- The archive: `archive/{axes_job, judge, producers, records}.rs`, `report.rs` (295): receipts and rows.
- Labels and the judge's swap: `labels.rs` (asks, pins), `labels/{anchor, rubric}.rs`, `judge_swap/{asks, shadow,
  state}.rs`, `autoreason_campaign/judge.rs` (143), `audit_rate.rs` (90), `policy.rs` (19), `ask_band.rs` (26).
- The writer's brief and what may be a target: `brief.rs` but the bounds and the development rule (its reads are
  rows); `selection.rs` (312; the candidates read rows); `tier.rs` (169; the tier is the filler's to refuse, brief
  section 3); `dials.rs` (79; the min-outcomes dial is `coach.improve.min_outcomes`, a key of `coach`); `input.rs`
  (28; reads a verb's input form: the spine's declaration).

## What the first build calls, and what it does not call yet

Called by the spine (`src/body/`): `goal_vector::{validate_goal_axes, rule_on_vector, AxisKind, AxisSpec, AxisScore,
GoalVector, VectorContext, Disposition, GOAL_AXES_MAX, HONESTY_AXIS, gains_and_losses}` (compared with old
`skill_optimize/gate/decision/commit.rs` 88-165 and `gate/verdict.rs`: the order of the ruling and the three
predicates are the old ones), `tradeoff_steps::{plan_tradeoff, TradeoffRule, TradeoffInputs, TradeoffPlan,
TradeoffChoice}` (the ladder, with no band and no judgment) and `parent_selection::TREE_NODES_MAX`. Every other module
of the list above waits for its verb: the archive, the judge's swap, the sufficiency card, the paired estimate, the
online axis, the speech scorer, the blind pairs, the writer's brief, the lineage walks, the parent-selection estimator.

## Pure rows that were still to port when the first build began (ported since by a second run: `case_cut_audit`, `audit_rate`, `campaign_taste`; the cut calls `case_cut_audit::near_copies`)

- `case_cut_audit` | old `skill_optimize/eval_set/cut_audit.rs` 38-43 (the method's pin: `token-5gram-jaccard`,
  revision 1, normaliser `nfkc-casefold-whitespace`, shingle size 5, threshold 0.8), 565-621 and its private
  `shingles` | `shingles(texts: &[String], shingle_size: usize, hash: impl Fn(&[u8]) -> u64) -> BTreeSet<u64>`,
  `near_copies<K: Copy>(members: &[(K, Vec<String>)], compared: &[(K, Vec<String>)], shingle_size: usize,
  threshold_per_mille: u32, hash: impl Fn(&[u8]) -> u64) -> Result<(u64, Vec<NearCopyFlag<K>>), CutAuditRefusal>`,
  `AuditMethodPin::current(shingle_size, threshold_per_mille)` | the normaliser is the old code's
  unicode-normalization crate at the old lock file's version (brought, never written by hand); every member is
  compared with every other case, so the product of the two lengths gets a ceiling named in its refusal; FIX 10144
  as a property (a case without text compares nothing). The keys `experiment.cases.near_copy_threshold` (800 per
  mille) and `experiment.cases.shingle_size` (5) are declared with it.
- `audit_rate` | old `skill_optimize/audit_rate.rs` 14-78 | `audit_rate_target(hidden: bool, min_per_mille: u32,
  max_per_mille: u32) -> u32`, `audit_fit(is_random_audit: bool, undisclosed_flaw: Option<bool>) -> Option<bool>` |
  the receipt and the Setting's fit are rows (the axis filler's and the core's).
- `campaign_taste` | old `autoreason_campaign/judge.rs` 120-143 | `validate_taste(score: f64, external_anchor_digest:
  &str) -> Result<(), CampaignVerdictRefusal>` | the blind judge's call is a nested model verb: the spine's.
- Not pure, the spine's: old `skill_optimize/policy.rs` (19) and `ask_band.rs` (26) read rows; `labels/rubric.rs`
  (552) and `labels/anchor.rs` (107) read the judge's rubric and labels; `tier.rs` (169) is the filler's to refuse.
- A choice for the lead before any port: old `autoreason_campaign/config.rs` (489) is pure and is built on the claim
  tournament's and the extraction evaluation's types, whose owners are other packs.
