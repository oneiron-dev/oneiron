//! How far content is believed (DESIGN.md 3.5; ARCH-0040, the three axes): a small pure judgement on
//! three things together, who wrote it (G1), where it came from (G2) and how much hangs on it (G3).
//! It answers two questions: is a new claim approved at birth or held for approval; and may a new
//! claim replace an old one. "A model's own output never overrides what a person stated."
//!
//! Since the third pass two writer classes write for no person: the core's own upkeep, which
//! writes no content at all, and a machine of the vault, which never states a belief.
//!
//! What the docs leave open is listed in `NOTES.md` ("How far content is believed").

use crate::life::ApprovalMove;
use crate::shapes::{Source, Stake, WriterClass};
use crate::words;
use core_base::register::{Name, Refusal};

/// Vault-level Bool Setting (`TrueIsStricter`, default `false`): on, claims written by
/// [`WriterClass::Outside`] are held as Proposed unless admitted by `<pack>.import.settles`.
/// Off (the default): ordinary claims written by an outside writer are approved at birth while
/// critical claims stay held.
pub const KEY_HOLD_OUTSIDE_CLAIMS: Name = Name::new("memory.hold_outside_claims");

/// Refuses a source label that does not fit the writer. The label follows the writer
/// (ARCH-0040 `#source-follows-writer`): only a human states, only an agent generates or speaks as
/// a peer, a writer outside the vault and a machine bring only a tool's output or an import, and
/// the core's own upkeep brings no content under any label.
pub fn source_fits_writer(writer: WriterClass, source: Source) -> Result<(), Refusal> {
    use Source::*;
    use WriterClass::*;
    writes_content(writer)?;
    let fits = match source {
        UserStated => writer == Human,
        Generated | PeerStated => writer == Agent,
        Observed | Inferred => matches!(writer, Human | Agent),
        ToolOutput | Imported => true,
    };
    if fits {
        Ok(())
    } else {
        Err(Refusal::new(
            words::SOURCE_NOT_THE_WRITERS,
            format!("a writer of class {writer:?} cannot write content labelled {source:?}"),
        ))
    }
}

/// Refuses a writer class that writes no content: the core's own upkeep purges, sweeps, folds
/// confirmations and indexes what others wrote, and writes no words, label, field or edge of its
/// own (third pass, gate-g7-tick-5).
pub fn writes_content(writer: WriterClass) -> Result<(), Refusal> {
    if writer == WriterClass::Core {
        return Err(Refusal::new(
            words::WRITES_NO_CONTENT,
            "the core's own upkeep writes no content",
        ));
    }
    Ok(())
}

/// Refuses a writer class that states no belief: a machine of the vault never states one, and
/// the core's own upkeep writes no content (third pass, gate-g7r-5). A claim is a belief, so these
/// two write none.
pub fn states_beliefs(writer: WriterClass) -> Result<(), Refusal> {
    writes_content(writer)?;
    if writer == WriterClass::Machine {
        return Err(Refusal::new(
            words::STATES_NO_BELIEF,
            "a machine never states a belief",
        ));
    }
    Ok(())
}

/// Whether a claim is approved at birth or held for approval (table 1.5, "(a claim is written)").
///
/// The source label stays on the claim, but does not decide its default approval.
///
/// - A writer outside the vault with an ordinary stake is approved at birth by default
///   (`memory.hold_outside_claims` off); critical claims stay held. When `memory.hold_outside_claims`
///   is on ([`approval_at_birth_with`]), outside claims are held unless an import is admitted.
/// - A human's own word is approved: the person is the one who would answer the ask.
/// - An agent's claim is approved when nothing critical hangs on it, and held when something does
///   ("a reversible, non-critical claim lands at once ...; a claim in a criticality class lands
///   Proposed", his words of 2026-09-22 on ARCH-0040).
/// - A machine and the core state no claim ([`states_beliefs`]); were one handed in, it is held.
pub fn approval_at_birth(writer: WriterClass, source: Source, stake: Stake) -> ApprovalMove {
    approval_at_birth_with(writer, source, stake, false, false)
}

/// [`approval_at_birth`] under a pack's import Setting (`core_decls::setting::import_settles_key`): `admitted` is true
/// when the claim names among its sources a row (a connected account) at which the Owner's standing admission is in
/// force. Then an ORDINARY claim labelled [`Source::Imported`] is approved at birth, whoever of a person, an agent or a
/// writer outside the vault brings it. It can NOT approve a critical claim, a tool's output, or a claim of a machine
/// or of the core; a claim that disagrees with a person's word still waits beside it (`crate::state_claim`).
pub fn approval_at_birth_admitted(
    writer: WriterClass,
    source: Source,
    stake: Stake,
    admitted: bool,
) -> ApprovalMove {
    approval_at_birth_with(writer, source, stake, admitted, false)
}

/// [`approval_at_birth_admitted`] with the vault Setting [`KEY_HOLD_OUTSIDE_CLAIMS`] (`hold_outside`).
/// When `hold_outside` is false (the default), an ordinary claim of [`WriterClass::Outside`] is
/// approved at birth while critical claims stay held. When `hold_outside` is true, outside claims
/// are held unless `admitted` settles an ordinary [`Source::Imported`] claim.
pub fn approval_at_birth_with(
    writer: WriterClass,
    source: Source,
    stake: Stake,
    admitted: bool,
    hold_outside: bool,
) -> ApprovalMove {
    match (writer, stake) {
        (WriterClass::Human, _) | (WriterClass::Agent, Stake::Ordinary) => {
            ApprovalMove::ApproveAtBirth
        }
        (WriterClass::Outside, Stake::Ordinary) if !hold_outside => ApprovalMove::ApproveAtBirth,
        (WriterClass::Outside, Stake::Ordinary) if admitted && source == Source::Imported => {
            ApprovalMove::ApproveAtBirth
        }
        (WriterClass::Agent, Stake::Critical)
        | (WriterClass::Outside | WriterClass::Machine | WriterClass::Core, _) => {
            ApprovalMove::HoldForApproval
        }
    }
}

/// Whether a claim by `new_writer` may replace a claim that `old_writer` wrote from `old_source`
/// (ME-2). What a person stated is replaced only by a person. A model that disagrees writes its
/// claim beside it, held for approval, and the person's word decides (ARCH-0040).
pub fn may_replace(
    old_writer: WriterClass,
    old_source: Source,
    new_writer: WriterClass,
) -> Result<(), Refusal> {
    if old_writer == WriterClass::Human
        && old_source == Source::UserStated
        && new_writer != WriterClass::Human
    {
        return Err(Refusal::new(
            words::MODEL_OVER_PERSON,
            "what a person stated is replaced only by a person",
        ));
    }
    Ok(())
}

/// True when a new claim must wait beside a person's word it disagrees with: a believed claim a
/// person stated, on the same subject and predicate, with another value, and a writer that is not
/// a person.
pub fn waits_beside_a_persons_word(
    person_said: Option<&str>,
    new_value: &str,
    new_writer: WriterClass,
) -> bool {
    new_writer != WriterClass::Human && person_said.is_some_and(|v| v != new_value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ApprovalMove::{ApproveAtBirth, HoldForApproval};
    use Source::*;
    use Stake::{Critical, Ordinary};
    use WriterClass::*;

    #[test]
    fn default_approval_depends_on_writer_and_stake_for_every_source() {
        for source in [
            UserStated, Observed, Inferred, Generated, PeerStated, Imported, ToolOutput,
        ] {
            assert_eq!(approval_at_birth(Agent, source, Ordinary), ApproveAtBirth);
            assert_eq!(approval_at_birth(Agent, source, Critical), HoldForApproval);
            assert_eq!(approval_at_birth(Outside, source, Ordinary), ApproveAtBirth);
            assert_eq!(
                approval_at_birth(Outside, source, Critical),
                HoldForApproval
            );
            assert_eq!(
                approval_at_birth_with(Outside, source, Ordinary, false, true),
                HoldForApproval
            );
            for stake in [Ordinary, Critical] {
                assert_eq!(approval_at_birth(Human, source, stake), ApproveAtBirth);
                for writer in [Machine, Core] {
                    assert_eq!(approval_at_birth(writer, source, stake), HoldForApproval);
                }
            }
        }
        assert_eq!(
            approval_at_birth_with(Outside, Imported, Ordinary, true, true),
            ApproveAtBirth
        );
        assert_eq!(
            approval_at_birth_with(Outside, Imported, Critical, true, true),
            HoldForApproval
        );
        assert_eq!(
            approval_at_birth_with(Outside, ToolOutput, Ordinary, true, true),
            HoldForApproval
        );
    }
}
