//! Dreamer consolidation algorithm + reflection gap scan (ONE-1289,
//! DREAM-002; DESIGN-PIN-20260710 Part A).
//!
//! Phases: 0 — global `learned_at` watermark scan selects dirty TURN
//! entities (claims never enter the working set, GATE-11); 1 — work
//! partitions in turn vocabulary `(conversation, world, facet)`; 2 —
//! post-extraction semantic candidate buckets keyed on
//! `(subject, predicate_root, world, facet)`; 3 — mechanical BLAKE3
//! evidence collapse, then the deterministic conflict trigger on the FULL
//! predicate, with only conflicting sets entering scoped LLM merge steps;
//! 4 — the reflection gap scan with dedupe/decay and escalate-once.
//!
//! This module NEVER writes belief claims: surviving candidates go to the
//! promotion writer (`dreamer_promotion`, ONE-1290) through a
//! [`ConsolidationSink`]. The watermark is the selection authority; the
//! landed offset pager and every `ledger_revision` hint are efficiency
//! devices only, never authority (1184-D1).
//!
//! A newly landed or changed TURN behind any scope's compound cursor is
//! admitted on the shared re-dirty carrier in its put transaction. Late
//! writes therefore cannot disappear behind a session-close watermark.
//! Selection is bounded by the store clock: future-dated rows wait without
//! moving the cursor past ordinary turns. Finalized MESSAGE continuations
//! also re-dirty their TURN without changing its row. Each scope consumes
//! exactly the carrier identity its queued round selected.

pub mod answer_schema;
mod assembly;
mod attempt_reads;
mod branch;
pub(crate) mod branch_scope;
mod call_labels;
pub mod confession;
mod conflict;
pub(crate) mod evidence;
pub mod excluded_conversations;
mod executor;
mod extracted_people;
pub(crate) mod extraction_pack;
pub(crate) mod extraction_step;
mod failure_rules;
mod follower_attempt;
#[cfg(test)]
pub(crate) use failure_rules::PREDICATE as DREAMER_FAILURE_RULES_PREDICATE;
pub(crate) use failure_rules::{
    DREAMER_FAILURE_RULES, admitted_authored_claim, prepare_authored_claim, resident_record,
    step_consolidation_eligible_in_txn, step_effector_eligible_in_txn,
};
mod gap;
mod judge_context;
mod kept_ask;
mod neighbourhood;
mod nightly_links;
pub(crate) mod nightly_merge;
mod note_classification;
mod note_parts;
mod note_review;
mod note_text;
mod note_topics;
mod open_conflict;
mod parallel;
mod partition;
mod persistence;
mod person_about;
mod provenance;
pub(crate) mod psych_profile_step;
mod recipe_failure;
pub(crate) mod redirty;
mod relation_extraction;
pub(crate) mod replicated_sources;
mod request_sources;
mod residency;
mod resident_dream;
mod resident_for_human;
mod resident_health;
pub(crate) mod resources;
mod retained_conflict;
#[cfg(oneiron_test_support)]
pub(crate) use retained_conflict::retained_field_for_test;
mod retained_keep;
mod revert;
pub(crate) mod reviewed;
mod roles;
pub(crate) mod root_evidence;
pub mod routing;
mod running_buckets;
mod scope_summary_attempt;
pub mod selection;
pub(crate) mod setting_keys;
pub(crate) mod settle;
mod sieve_attempt;
mod sieve_decisions;
mod sieve_ports;
pub(crate) mod stage_log;
pub(crate) mod step_charge;
pub mod strength;
mod support;
mod task_realize;
mod thing_agent;
mod turn_text;
mod wake_plan;
pub(crate) mod watermark;
mod weave_lens;

#[cfg(test)]
mod tests;

pub(crate) use attempt_reads::{declare_attempt_reads, record_attempt_reads};
pub use branch::{BranchTurn, ConsolidationBranchPlan, ConversationPart};
pub use conflict::*;
pub(crate) use conflict::{candidate_probe_body, topic_key_canonical_bytes};
#[cfg(oneiron_test_support)]
pub(crate) use executor::extraction::entity_id_from_hex;
#[cfg(oneiron_test_support)]
pub(crate) use executor::extraction::{
    check_extraction_reply_for_test, extraction_answer_schema_for_test,
    extraction_request_params_for_test,
};
pub use executor::*;
#[cfg(oneiron_test_support)]
pub(crate) use extracted_people::mint_named_person_for_test;
pub(crate) use extracted_people::{
    delete_lineage_origin_in_txn, has_name_span, normalize_name_span, origin_in_txn,
    pin_lineage_origin_in_txn, speaker_admissible_in_txn,
};
pub use gap::*;
pub(crate) use neighbourhood::unpin_neighbourhood_in_txn;
pub(crate) use note_review::forget_note_review_in_txn;
#[cfg(oneiron_test_support)]
pub(crate) use note_review::note_review_seen_in_txn;
pub(crate) use partition::PartitionAudience;
pub use partition::*;
pub use persistence::close_persistent_conflict;
pub(crate) use persistence::conflict_close_candidate;
pub(crate) use persistence::on_axes_of;
pub(crate) use person_about::ShownAboutLine;
pub use person_about::{PERSON_ABOUT_INSTRUCTION, PersonAboutExecutor};
pub(crate) use person_about::{
    about_facts_in, about_revision_in, enqueue_person_about_on_wake, erase_person_about_in_txn,
    mark_person_about_dropped_in_txn, mark_person_about_moved_in_txn, person_of_about_input,
    public_about_line_in_txn, publish_person_about_in_txn,
};
pub use provenance::*;
pub(crate) use provenance::{
    VerifiedLocator, decode_verified_citations, decode_verified_locators,
    encode_consolidation_evidence_with_locators, kept_decisions_value,
};
pub use request_sources::SourcedBackend;
pub(crate) use residency::waits_on_residency;
pub use resident_dream::{
    RESIDENT_DREAM_WINDOW_DEFAULT_TOKENS, ResidentDreamModel, ResidentDreamPartial,
    ResidentDreamProgress, resident_of_dream_input, run_resident_dream,
};
pub(crate) use resident_dream::{resident_dream_input, resident_dream_progress_in_txn};
pub use resident_for_human::run_free_time_for_human;
#[cfg(oneiron_test_support)]
pub(crate) use resources::extraction_routing_door;
#[cfg(oneiron_test_support)]
pub(crate) use resources::open_conflict_door;
pub use resources::{
    NightlyLinkGrantRequest, ScopedConsolidationWrite, mint_nightly_link_grant,
    nightly_link_grant_effect_digest,
};
pub use retained_conflict::RetainedAlternative;
pub(crate) use retained_keep::SettlementApplied;
pub use retained_keep::{ConflictSettleOutcome, StagedKeep};
pub use revert::{
    DreamerChange, DreamerChangeKind, DreamerChanges, DreamerRevertReceipt, RevertedDreamerChange,
};
pub(crate) use revert::{
    dreamer_changes_in_txn, restore_replaced_claim_in_txn, revert_authored_change_in_txn,
    revert_dreamer_change_in_txn,
};
pub use roles::{
    DREAMER_EXTRACTION_ROLE, DREAMER_NARRATIVE_ROLE, DREAMER_ROLES, DREAMER_VERDICT_ROLE,
    RoleBackend, RoleBackends, RoleCall,
};
pub(crate) use running_buckets::{delete_running_buckets_in_txn, running_bucket_set_in_txn};
pub use scope_summary_attempt::ScopeSummaryExecutor;
pub(crate) use scope_summary_attempt::{
    ScopeSummaryEvidence, arc_evidence_in_txn, editor_source_pins_in_txn, note_source_pins_in_txn,
    scope_summary_evidence_in_txn,
};
pub(crate) use settle::keep_approval::{KeepApproval, KeepAs};
pub use settle::{
    CONFLICT_SETTLE_DIAL, ConflictRevertReceipt, ConflictReviewScope, ConflictSettleDecisions,
    ConflictSettleReceipt, ConflictSettlement, OpenConflict, RevertedSettlement, SettledAnswer,
    SettledConflict,
};
pub(crate) use settle::{
    MemberRestore, apply_settlement_in_txn, marker_ids, open_conflict_in_txn,
    open_conflicts_in_txn, revert_settlement_in_txn, settled_answers_in_txn,
    settlement_revert_lifts_restriction_in,
};
pub use sieve_ports::{
    ExtractionPorts, NeighbourhoodExtraction, NeighbourhoodExtractionPort, PortFuture,
    RoleNeighbourhoodExtractionPort, RoleSieveNoveltyPort, SieveNoveltyPort, SieveRungCall,
    SieveRungOutcome, SieveRungRead, SliceStep,
};
#[cfg(oneiron_test_support)]
pub use step_charge::SpentObservation;
pub use step_charge::StepChargeTally;
pub use support::*;
pub use task_realize::{TASK_REALIZE_UNLENT_PARK_REASON, TaskRealizeModel, run_task_realize};
pub(crate) use task_realize::{seal_task_realize_confession_in_txn, task_realize_confession};
pub use thing_agent::{
    THING_CHILD_CHECKPOINT, THING_CHILD_CODE_MODE_OFF, THING_CHILD_HOST_ABSENT,
    THING_CHILD_LAUNCH_FAILED, THING_CHILD_LOAN_REFUSED, THING_CHILD_LOW_TRUST,
    THING_CHILD_PARENT_FAILED, THING_CHILD_PARENT_GONE, THING_CHILD_REFUSED,
    THING_CHILD_RUNTIME_UNBOUND, THING_CHILD_SPAWN_REFUSED, THING_CHILD_TRAPPED,
    THING_CHILD_UNCOVERED, THING_DECIDE_PORT, THING_EXTRACT_PORT, THING_PORT_INPUT_INVALID,
    THING_PORT_INPUT_UNKNOWN, THING_SLICE_REFUSED, ThingChildEvent, ThingChildHost,
    ThingChildLaunch, ThingChildSession, ThingChildSettled, ThingChildStart, ThingDecideInput,
    ThingDecideOutput, ThingExtractInput, ThingExtractOutput, ThingPortCall, ThingPortReply,
    ThingPortRequest, ThingProposalRef,
};
#[cfg(oneiron_test_support)]
pub(crate) use turn_text::MessageSpan;
pub(crate) use turn_text::compaction_span::{
    ConversationSpanRead, conversation_span_text, conversation_span_text_in,
    scoped_turn_body_text_in, scoped_turn_text_in,
};
pub(crate) use turn_text::{
    TurnText, cited_evidence_bytes, dreamer_may_read_messages_in, dreamer_may_read_turns_in,
    live_turn_text_in, projected_turn_text_in,
};
pub(crate) use value_projection::rmpv_to_json;
pub(crate) use wake_plan::{AttemptPreparation, RESIDENCY_RETRY_SECS};
pub use wake_plan::{PreparedConsolidationAttempt, PreparedWake};
pub use watermark::*;
pub use weave_lens::{
    WEAVE_LENS_UNLENT_PARK_REASON, WeaveLensModel, live_weave_lens_request, run_weave_lens,
};

// The flat dreamer_consolidation.rs module used to provide these names to the
// sibling test module through `use super::*`; after the directory split the
// seam re-imports them so `tests.rs` resolves exactly as it did before.
#[cfg(test)]
use crate::Vault;
#[cfg(test)]
use crate::batch::EntityMetadataHeader;
#[cfg(test)]
use crate::claim::{ClaimApprovalStatus, ClaimBody, ClaimSource, ClaimSubject};
#[cfg(test)]
use crate::dreamer_runner::{
    DreamerClaimAuthoringStrategy, DreamerConsolidationScope, DreamerRunnerStore, DreamerTurnRole,
    EnqueueDreamerAttemptOutcome,
};
#[cfg(test)]
use crate::dreamer_wake::{DreamerAttemptExecution, DreamerAttemptExecutor, WakeAttemptContext};
#[cfg(test)]
use crate::edge::EdgeKind;
#[cfg(test)]
use crate::entity_id::{EntityId, bytes_to_hex_lower};
#[cfg(test)]
use crate::error::{Error, Result};
#[cfg(test)]
use crate::llm::{LlmBackend, LlmRequest};
#[cfg(test)]
use crate::registry::ENTITY_TYPE_TURN;
#[cfg(test)]
use crate::temporal::TimeRange;
#[cfg(test)]
use crate::write_envelope::{ClaimCandidate, WriteActor, WriteEnvelope};
#[cfg(test)]
use rmpv::Value;
#[cfg(test)]
use std::collections::BTreeSet;

pub(crate) mod tables;
mod value_projection;

/// The side doors' TURN read (gap scan, owner intent, retrieval shadow), for
/// the integration regression doors (`test_doors::untangle_regressions`,
/// X01). Not API.
#[cfg(oneiron_test_support)]
pub(crate) fn side_door_turn_text_for_test(
    vault: &crate::Vault,
    turn: &crate::EntityId,
) -> crate::Result<TurnText> {
    turn_text::read_turn_text(vault, turn)
}

/// The stored and compared digests' seams for the K door
/// (`test_doors::fingerprint_keep_dreamer_consolidation_digests`). Not API.
#[cfg(oneiron_test_support)]
pub(crate) use self::{
    call_labels::labels_digest_for_test,
    follower_attempt::{cache_identity_digest_for_test, route_digest_for_test},
    note_text::note_text_fingerprint_for_test,
    scope_summary_attempt::{
        arc_composition_params_hash_for_test, arc_parts_params_hash_for_test,
        correction_overflow_for_test, session_pages_params_hash_for_test,
    },
    turn_text::attribution_hash_for_test,
};

/// The writer's re-check of a side door's TURN record, read as the Dreamer in
/// a fresh snapshot, for the integration regression doors (X01). Not API.
#[cfg(oneiron_test_support)]
pub(crate) fn side_door_recheck_for_test(
    record: &TurnText,
    vault: &crate::Vault,
    turn: &crate::EntityId,
) -> crate::Result<()> {
    let read = turn_text::dreamer_read(vault)?;
    let txn = turn_text::snapshot(vault)?;
    record.check_live_in(&read, &txn, turn)
}

/// The park cause a recipe step takes on `error` ([`recipe_failure`]), for
/// tests/message_rel_relationship_row.rs. Not API.
#[cfg(oneiron_test_support)]
pub(crate) fn recipe_park_cause_for_test(
    error: &crate::Error,
) -> crate::dreamer_runner::DreamerParkCause {
    recipe_failure::RecipeFailure::of_error(error).park_cause()
}

/// Encodes the candidates retained on a conflict marker.
#[cfg(oneiron_test_support)]
pub(crate) fn retained_alternatives_entry_for_test(
    members: &[&evidence::VerifiedCandidate],
    attempt: crate::attempt_queue::AttemptId,
) -> crate::Result<(rmpv::Value, rmpv::Value)> {
    retained_conflict::alternatives_entry(members, attempt)
}

#[cfg(oneiron_test_support)]
pub(crate) use self::{
    gap::branch_gap_key_pin_for_test, neighbourhood::listing_pin_key_pin_for_test,
};
