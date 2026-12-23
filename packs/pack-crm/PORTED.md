# pack-crm: the pure rules ported ahead of the spine

The spine (the declaration, the forms and the body) is built on these modules; `NOTES.md` says which of them the
body calls and which wait, and what became of the list at the end of this page.

Old paths are relative to the old repository at commit fc850abbb26; `K/` is `crates/oneiron/src/campaign/`. Every
module takes values and gives values: no row, no core call, no clock, no random number, no thread, no file. A moment
the old code took is an argument (`now`, `occurred_at`); a bound the old code had is an argument that the spine fills
from its Setting; a ceiling added only to keep the process alive is a constant and its refusal names it.

Lines of Rust: 1,543 of code (doc comments included), 797 of tests (all in the modules' own `tests`).

## Modules

- `step_rules` | K/enrollment/program.rs lines 146-148, 220-234, 720-855, 918-922; types of
  crates/oneiron/src/memory/campaign_records/program_definition.rs lines 32-151; K/surface/campaign.rs lines 476-487,
  520-534 | `check_program_draft(&ProgramDraft, StepBounds) -> Result<(), StepRefusal>`,
  `check_name(&str) -> Result<(), StepRefusal>`, `check_step_draft(&StepDraft, StepBounds) -> Result<(), StepRefusal>`,
  `check_outbound_subject(&str, Option<&str>, StepBounds) -> Result<(), StepRefusal>`,
  `program_edits_open(Lifecycle) -> Result<(), StepRefusal>`,
  `intake_open(Lifecycle, Lifecycle, Option<SavedQueryIntake>) -> bool`, `audience_taken_by(Id, Id, Id, Id) -> bool`,
  `require_current_version(u64, u64) -> Result<(), StepRefusal>`, `next_version(u64) -> Result<u64, StepRefusal>`;
  `StepBounds::default()` = no bound (`crm.step.channel_max_bytes`, `crm.step.arm_max_bytes`,
  `crm.step.subject_max_bytes`, which start not set; the old numbers were 512, 64 and 600) | not kept: the duplicate-step scan was quadratic, now a set (same order of refusals);
  the name and version words now say "campaign or program" (one rule for both); FIX 2774 (a step's verb checked
  against its channel connector's manifest, `K/enrollment/step_connector.rs`) needs the sending pack's names: spine;
  the frozen `payload`, `call_seq` and `idempotency_supported` of a step's outbound are the dropped envelope.
- `member_fold` | K/enrollment/reconcile.rs lines 1-317 (all but the reads `effective_member_in_txn`,
  `effective_member_state`, `head_body_in_txn`, `keep_isolation_stamps`); value types of
  crates/oneiron-store/src/write_envelope/cohort_claims/types.rs lines 50-133; `normalize_token` of its codec.rs lines
  662-668 | `fold_member_heads<S: Eq>(Vec<MemberHead<S>>) -> Result<Option<EffectiveMember<S>>, &str>`,
  `reconcile_intake<S>(Option<&EffectiveMember<S>>, &MemberValue, IntakeSource, u64) -> Reconciliation`,
  `value_derived_by(&MemberValue, Id) -> bool`, `normalize_token(&str) -> String`, `MemberState::fold_rank` | not kept:
  heads are sorted by key inside the fold (the old code relied on its index's order); the channel merge was a
  quadratic scan, now a set; a head's isolation is a value the spine compares (the old claim body's world, scope,
  facet and project); the derivation takes saved-query's published form (`epoch: Id`, no evidence hash, no number):
  `NAMES[saved-query]`; which heads are admitted (approved or automatic) is the spine's read.
- `ladder` | crates/oneiron-store/src/write_envelope/cohort_claims/ladder.rs (300), re-exported by K/stage/ladder.rs
  (17); `StageEvidenceClass` of cohort_claims/types.rs lines 207-262 | `check_ladder(&Ladder) -> Result<(), &str>`,
  `stage_index`, `transition_rule`, `evidence_class_rule`, `proposal_boundary_index`,
  `reply_disposition(&Ladder, ReplyCode) -> Option<&ReplyDisposition>`; serde forms for the stored ladder | not kept:
  the four `contains` scans were quadratic, now sets; `proposal_boundary_index` looked each stage up per rule, now one
  map; a disposition is tagged outside (`{"promote":{"stage":..}}`), not by a `kind` field: postcard reads no inner
  tag; `ExternalStageEvidenceHook` (a request form of the doors) is the spine's.
- `stage_moves` | K/stage/reentry.rs lines 15-121, 183-216; K/stage/reply.rs lines 55-86, 140-148; K/stage/outcome.rs
  lines 46-85, 137-172; the wake and recovery types of crates/oneiron/src/memory/campaign_records/stage_results.rs |
  `reply_move(&Ladder, Option<&StageKey>, ReplyCode, u64, ReplySnooze) -> Result<ReplyMove, &str>`,
  `outcome_move(&Ladder, Option<&StageKey>, Option<EventOutcome>) -> Result<OutcomeMove, &str>`,
  `no_show_recovery_steps(&NoShowRecoveryRule) -> Vec<NoShowRecoveryStep>`,
  `reply_snooze_wake(u64, ReplySnooze) -> WakeCondition` (FIX 9667), `wake_due`, `paused_state`,
  `check_reentry_touch(u32)`, `outreach_lane<R>(&MembershipHistory<R>, LaneFreshness, u64) -> OutreachLane<R>` | not
  kept: the outcome's basis carried onto the stage (FIX 9666) and the outcome claim bound to the value read are
  reads of `calendar`/`meetings` rows: spine; `EventOutcome` is `NAMES[calendar]` until that pack publishes it.
- `opt_out_line` | K/sender.rs lines 100-225; K/compliance/opt_out_language.rs lines 1-73 (handed back by
  compliance's brief) | `email_opt_out(Option<&str>, Option<&str>, Option<&str>) -> Option<EmailOptOut>`,
  `email_body_with_opt_out(&str, &str, &EmailOptOut) -> String`, `OptOutLanguage::{as_tag, parse, for_jurisdiction,
  line_parts}`, `SendMode::parse` | not kept: the language from the newest active jurisdiction claim
  (`recipient_opt_out_language_in_txn`) is a read and `compliance`'s rank: spine (`NAMES[compliance]`); the
  List-Unsubscribe headers are the sending pack's (old crates/oneiron-base/src/unsubscribe_headers.rs).
- `unsubscribe_link` | K/one_click_unsubscribe.rs lines 1-24, 95-148 | `link_origin(&str, usize) -> Result<String,
  &str>`, `is_host_and_port(&str) -> bool`, `one_click_link(&str, &str, &str, &str) -> String` | not kept: the key,
  the keyed mac and its check are the vault's Secret and the outsider's door (G24): spine; the origin bound is
  `crm.unsubscribe.origin_max_bytes`, passed in.
- `consultancy_ladder` | K/presets/validate.rs lines 1-191; K/presets/content.rs lines 12-53 |
  `check_consultancy_ladder(&Ladder, &ConsultancyDials) -> Result<(), String>`,
  `consultancy_disposition(ReplyCode, &ConsultancyDials) -> ReplyDisposition`,
  `check_snooze_policy(&SnoozePolicy) -> Result<(), String>` (FIX 9665),
  `check_lane_policy(bool, LaneFreshness) -> Result<(), String>`; `CONSULTANCY_STAGE_EVIDENCE`, `REPLY_CODES` |
  not kept: the preset's id, version, templates (SOW, one-pager, Mom Test), desk month and campaign templates
  (validate.rs lines 193-453) check other packs' content, not this ladder: spine decides; the ladder's rows as a file
  are need G93.
- `copy_review_rule` | K/enrollment/copy_review.rs lines 128-247, 582-658 | `copy_review_rule<R>(bool,
  CopyReviewMode, Option<R>, Option<R>) -> CopyReviewRule<R>`, `verdict_covers<R>(&StoredVerdict<R>, &GuideNow<R>) ->
  bool`, `copy_review_hold<R>(&CopyReviewRule<R>, Option<bool>, bool) -> Option<CopyReviewHold>`,
  `CopyReviewHold::receipt_reason` | not kept: the judge's call, the stored verdicts, the judge's seat and the house
  guide's seeding are rows and `typed-judgments`' verb (G9): spine. `crm.copy_review` (on) replaces the old skip key.
- `arm_outcomes` | K/enrollment/copy_arms.rs | `arm_send_to_record(Option<&ArmSend>, Option<&str>, Id, Id) ->
  Option<ArmSend>`, `arm_outcomes<'a>(impl IntoIterator<Item = (&'a str, Option<&'a str>)>) -> Vec<ArmOutcome>` | not
  kept: the arm rows of a side table and the erased-row check are the spine's (a row about a person goes with the
  person).
- `judgment_rows` | K/judgments.rs lines 1-104 | `membership_takes_part(&MemberValue, Id) -> bool`,
  `judgment_sources(Id, Id, Id, Id, &[Id]) -> Result<Vec<Id>, &str>` | not kept: the dedup of signals was quadratic,
  now a set; the chunked read and the ask past a row count are the core's paging (`crm.judgment_rows.page_size`).
- `fit_fold` | K/claims/store.rs lines 18-35 | `resolve_fit(Id, &[FitValue]) -> Option<FitVerdict>`.
- `sticky_sender` | K/send_hygiene.rs lines 310-527, 560-572 | `bind_sticky_sender(&MemberValue, &str, Id, bool, bool,
  Id) -> Result<SenderBinding, &str>` | not kept: the replacement head, the owners' notice on a rotation and the read
  of the live head are writes and reads: spine; `crm.sender.rotate_on_dead` is passed in.

Ceilings added (constants, process guards, no policy): 65,536 steps and 65,536 name bytes in a program; 4,096 heads
in one fold; 4,096 stages, transitions or reply routes in a ladder; 4,096 signals in a judgment row.

## Left for the spine (PORT rows or parts not taken, with the reason)

- Membership: K/claims/store.rs (all but lines 18-35): reads and writes of live heads, the stage head's compare and
  swap, `do_not_contact_applies` (the stop is the sending pack's kind; its channel class is another module's);
  K/claims/codec.rs, mod.rs, types.rs: re-exports and the claim value encoding (a stored form is the spine's);
  K/claims/member_replacement.rs: a claim body replaced in place; reconcile.rs's reads and `keep_isolation_stamps`.
- Stages: K/stage/projector.rs (the stage write and head check), K/stage/external.rs (evidence re-read from rows and
  the owner's attestation boundary, which needs the rows), reply.rs's and outcome.rs's writes, reentry.rs's
  `snooze_with_wake` and `replace_member_state`.
- Enrolment: K/enrollment/detection.rs (the detection pass and baseline are saved-query's now; the review hold of a
  scope change, FIX 9661, compares scope digests the published `savedquery.change` does not carry); manual.rs and
  audience.rs (reads and writes; their state rule is `reconcile_intake`).
- Programs and the send: program.rs's stored doors and rows; step_connector.rs (FIX 2774, see `step_rules`);
  target.rs (resolving a member's address is a read of `channel-identity`); K/step_body.rs (the step's words as a
  document of the entity, filed and read again at the send, FIX 11513: rows and blobs); K/sender.rs lines 1-99 and
  226-708 (the send through mail's or channels' verb).
- Copy review: copy_review.rs's reads, verdict store and judge; K/house_voice_guide.rs (seeding and reading a note).
- Suppression: K/send_hygiene.rs lines 1-309 (suppression and a hard bounce are claim writes).
- The reads: K/surface/campaign.rs (create, read, update, launch, archive: rows), K/surface/membership.rs and
  membership/manual.rs (pages over claims; the old fold of membership events orders numbered epochs, which the
  published opaque epochs forbid).
