// PORTED FROM crates/oneiron/src/dreamer_consolidation/provenance.rs @ fc850abbb26
// (lines 591 to 606, `source_meet`; with `claim_source_rank`, `claim_source_widens_beyond` and
// `evidence_taint_blocks_consolidation` of crates/oneiron-store/src/claim_lineage.rs, `turn_trust_class` of
// crates/oneiron/src/dreamer_consolidation/conflict.rs, lines 317 to 343, and `effective_evidence_source` of
// crates/oneiron/src/dreamer_promotion.rs, lines 225 to 236)
//! The order of trust over Memory's source labels, the meet of a set of evidence, and the label a turn's
//! words carry as evidence.

use core_pack_api::rows::memory::Source;

/// The one numeric statement of the order: Inferred and Generated are one class.
// CHOICE[CONS-TRUST-PEER]: the old order had no `PeerStated`; a peer agent's statement ranks with a model's
// own derivation (Generated), below what a person stated or was observed. One line for the lead.
pub const fn source_rank(source: Source) -> u8 {
    match source {
        Source::Imported => 0,
        Source::ToolOutput => 1,
        Source::Inferred | Source::Generated | Source::PeerStated => 2,
        Source::Observed => 3,
        Source::UserStated => 4,
    }
}

/// The most restrictive of two labels; on a tie of rank, the left one stays.
pub const fn source_meet(left: Source, right: Source) -> Source {
    if source_rank(right) < source_rank(left) { right } else { left }
}

/// The meet of a set of evidence, from Generated: the consolidation's own floor; only a stored source can
/// lower it.
pub fn evidence_trust_meet(sources: impl IntoIterator<Item = Source>) -> Source {
    sources.into_iter().fold(Source::Generated, source_meet)
}

/// True when `source` claims MORE trust than the evidence it was drawn from: every upward move is a widening.
pub const fn source_widens_beyond(source: Source, evidence_meet: Source) -> bool {
    source_rank(source) > source_rank(evidence_meet)
}

/// A taint at or below a tool's output blocks consolidation until a person approves the claim again: only a
/// tool's output and an import are kept from laundering themselves into stronger claims; Generated blocks nothing.
pub const fn evidence_taint_blocks_consolidation(taint: Source) -> bool {
    matches!(taint, Source::ToolOutput | Source::Imported)
}

/// The evidence source of a replacement: the candidate's meet folded with the taint of the head it replaces;
/// with no replaced head the candidate's meet stands.
pub const fn replacement_evidence_source(candidate_meet: Source, replaced_head_taint: Option<Source>) -> Source {
    match replaced_head_taint {
        Some(old) => source_meet(candidate_meet, old),
        None => candidate_meet,
    }
}

/// The speaker of a turn, as the consolidation reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnRole {
    User,
    Assistant,
    /// Another party of a conversation (not the person, not the vault's agent).
    Counterparty,
    /// Any other role (system, tool, a note): never evidence.
    Other,
}

/// The label a turn's words carry as evidence: a person's own turn is UserStated; the agent's own turn is
/// Generated (never Observed: two of its turns must not support each other above the floor that forces a
/// proposal); an imported transcript's turn is Imported whatever its role; another party's turn is Imported;
/// every other role is no evidence (`None`).
pub const fn turn_trust_class(role: TurnRole, imported_transcript: bool) -> Option<Source> {
    match (role, imported_transcript) {
        (TurnRole::Other, _) => None,
        (_, true) | (TurnRole::Counterparty, false) => Some(Source::Imported),
        (TurnRole::User, false) => Some(Source::UserStated),
        (TurnRole::Assistant, false) => Some(Source::Generated),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meet_takes_the_least_trusted_and_a_tie_keeps_the_left() {
        assert_eq!(evidence_trust_meet([]), Source::Generated);
        assert_eq!(evidence_trust_meet([Source::UserStated]), Source::Generated);
        assert_eq!(evidence_trust_meet([Source::UserStated, Source::ToolOutput, Source::Observed]), Source::ToolOutput);
        assert_eq!(source_meet(Source::Generated, Source::Inferred), Source::Generated);
        assert!(source_widens_beyond(Source::Generated, Source::ToolOutput));
        assert!(!source_widens_beyond(Source::Inferred, Source::Generated));
    }

    /// A replacement is no more trusted than the head it replaces; a tool's output or an import blocks.
    #[test]
    fn a_replacement_keeps_the_replaced_head_s_taint_and_low_taint_blocks() {
        assert_eq!(replacement_evidence_source(Source::UserStated, Some(Source::ToolOutput)), Source::ToolOutput);
        assert_eq!(replacement_evidence_source(Source::Observed, None), Source::Observed);
        assert!(evidence_taint_blocks_consolidation(Source::Imported) && evidence_taint_blocks_consolidation(Source::ToolOutput));
        assert!(!evidence_taint_blocks_consolidation(Source::Generated));
    }

    #[test]
    fn a_turn_s_label_follows_its_role_and_an_import_is_imported() {
        assert_eq!(turn_trust_class(TurnRole::User, false), Some(Source::UserStated));
        assert_eq!(turn_trust_class(TurnRole::Assistant, false), Some(Source::Generated));
        assert_eq!(turn_trust_class(TurnRole::Counterparty, false), Some(Source::Imported));
        assert_eq!(turn_trust_class(TurnRole::User, true), Some(Source::Imported));
        assert_eq!(turn_trust_class(TurnRole::Other, true), None);
    }
}
