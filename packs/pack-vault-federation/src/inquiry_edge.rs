// PORTED FROM crates/oneiron/src/federation/grant/inquiry_terms.rs @ fc850abbb26
// with crates/oneiron/src/federation/shared_act/membership/invitation/inquiry_edge.rs @ fc850abbb26.
//! The inquiry edge and a statement told over it. The terms of an inquiry edge sit on the guest
//! Grant to one company, now as terms of the pact: they go exactly with the class `inquire`, and a
//! pact that carries them carries `inquire` alone over the one opened place they name; the company
//! never reads that place, it asks. An exact retry of a join answers again and applies nothing. An
//! answer kept for the asking task only is in no run record, hook record or saved retry: there it
//! reads `statements: []` with `statements_withheld: true` (#9225, #9318). The terms' own form (the
//! tier ceiling, the check-in modes, the keep) is the inquiry's and is not ported here.

use std::collections::BTreeSet;

/// The class of a verb that asks over an inquiry edge.
pub const INQUIRE_CLASS: &str = "inquire";

/// What the inquiry rule reads of a pact's guest terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestTermsShape<P> {
    /// The classes of the verbs the terms let the guest use.
    pub verb_classes: BTreeSet<String>,
    /// The places the terms name.
    pub places: Vec<P>,
    /// The terms are a guest's of one other vault under a pact (not a member's, not an ask's).
    pub guest_under_pact: bool,
    /// The terms carry a one-off ask's payload.
    pub carries_ask: bool,
}

/// Whether inquiry terms that open `opened` (`None`: the pact carries none) go with `shape`: no
/// `inquire` class without terms; with terms, a guest under a pact, no ask's payload, `inquire`
/// alone, and the opened place as the one place named.
///
/// # Errors
/// The rule that refuses.
pub fn check_inquiry_terms<P: PartialEq>(shape: &GuestTermsShape<P>, opened: Option<&P>) -> Result<(), &'static str> {
    let inquire = shape.verb_classes.contains(INQUIRE_CLASS);
    let Some(opened) = opened else {
        return if inquire { Err("the class inquire goes with inquiry terms") } else { Ok(()) };
    };
    if !shape.guest_under_pact || shape.carries_ask {
        return Err("inquiry terms sit on a guest's terms under a pact");
    }
    if !(inquire && shape.verb_classes.len() == 1) {
        return Err("inquiry terms carry the class inquire alone");
    }
    if shape.places.len() != 1 || shape.places[0] != *opened {
        return Err("inquiry terms name the opened place alone");
    }
    Ok(())
}

/// What a join that carries an inquiry edge does when it is called again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinStep {
    /// The invitation is still pending: the join applies.
    Apply,
    /// The join applied and its pact is logged: the exact retry answers the first answer again and
    /// applies nothing.
    AnswerAgain,
}

/// The step of a join with an inquiry edge, from whether its invitation was already accepted and
/// whether the edge's pact is logged here.
///
/// # Errors
/// An accepted invitation whose edge names a pact not logged here: only the logged pact is a retry.
pub const fn join_step(invitation_accepted: bool, pact_logged: bool) -> Result<JoinStep, &'static str> {
    match (invitation_accepted, pact_logged) {
        (false, _) => Ok(JoinStep::Apply),
        (true, true) => Ok(JoinStep::AnswerAgain),
        (true, false) => Err("only the logged pact is a retry of an accepted join"),
    }
}

/// Verified proof identifying a join retry by invitee seat, first acceptance receipt, and exact
/// pact terms digest.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JoinRetryProof {
    pub invitee_seat: [u8; 32],
    pub first_receipt_id: [u8; 32],
    pub terms_digest: [u8; 32],
}

/// Recorded state of an invitation carrying an inquiry edge.
///
/// The type makes it unrepresentable to hold an acceptance proof for a still-pending invitation.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum JoinRecord {
    /// The invitation has not yet been accepted: a join call applies.
    Pending,
    /// The invitation was accepted without a logged pact proof: retries fail closed.
    AcceptedWithoutLog,
    /// The invitation was accepted and logged under this exact proof.
    Accepted(JoinRetryProof),
}

/// Decides a join step against the recorded join state and incoming [`JoinRetryProof`].
///
/// Requires `invitee_seat`, `first_receipt_id`, and `terms_digest` to match exactly before
/// returning [`JoinStep::AnswerAgain`]; any mismatch fails closed.
///
/// # Errors
/// An accepted join without a logged proof, or a retry whose seat, receipt, or terms digest
/// differs from the recorded acceptance.
pub fn join_step_verified(
    state: &JoinRecord,
    incoming: &JoinRetryProof,
) -> Result<JoinStep, &'static str> {
    match state {
        JoinRecord::Pending => Ok(JoinStep::Apply),
        JoinRecord::AcceptedWithoutLog => {
            Err("only the logged pact is a retry of an accepted join")
        }
        JoinRecord::Accepted(recorded) => {
            if recorded.invitee_seat != incoming.invitee_seat {
                return Err("retry invitee_seat does not match the accepted join");
            }
            if recorded.first_receipt_id != incoming.first_receipt_id {
                return Err("retry first_receipt_id does not match the accepted join");
            }
            if recorded.terms_digest != incoming.terms_digest {
                return Err("retry terms_digest does not match the accepted join");
            }
            Ok(JoinStep::AnswerAgain)
        }
    }
}

/// An inquiry answer as a run record, a hook or a saved retry may hold it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecordedAnswer<S> {
    pub statements: Vec<S>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub statements_withheld: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept_for_asking_task_only: bool,
}

impl<S: Clone> RecordedAnswer<S> {
    /// Returns a transport-safe copy that clears `statements` whenever
    /// `self.kept_for_asking_task_only` is `true` (or statements are already marked withheld),
    /// ensuring private task-only statements never serialize into retry/outbox transport buffers.
    #[must_use]
    pub fn scrub_for_transport(&self) -> Self {
        if self.kept_for_asking_task_only || self.statements_withheld {
            Self {
                statements: Vec::new(),
                statements_withheld: true,
                kept_for_asking_task_only: self.kept_for_asking_task_only,
            }
        } else {
            self.clone()
        }
    }
}

/// The answer as it may be recorded: whole, or, when kept for the asking task only, with no
/// statement and the mark that they were withheld (#9225, #9318). The guest reads the whole answer
/// through the call's own view, never through a record.
#[must_use]
pub fn answer_for_records<S>(statements: Vec<S>, kept_for_asking_task_only: bool) -> RecordedAnswer<S> {
    if kept_for_asking_task_only {
        RecordedAnswer {
            statements: Vec::new(),
            statements_withheld: true,
            kept_for_asking_task_only: true,
        }
    } else {
        RecordedAnswer {
            statements,
            statements_withheld: false,
            kept_for_asking_task_only: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(classes: &[&str], places: &[u8]) -> GuestTermsShape<u8> {
        GuestTermsShape { verb_classes: classes.iter().map(|c| (*c).to_owned()).collect(), places: places.to_vec(), guest_under_pact: true, carries_ask: false }
    }

    #[test]
    fn inquiry_terms_go_exactly_with_the_class_inquire_over_the_opened_place_alone() {
        assert!(check_inquiry_terms(&shape(&["inquire"], &[1]), None).is_err());
        assert!(check_inquiry_terms(&shape(&["read"], &[1]), None).is_ok());
        assert!(check_inquiry_terms(&shape(&["inquire"], &[1]), Some(&1)).is_ok());
        assert!(check_inquiry_terms(&shape(&["inquire", "read"], &[1]), Some(&1)).is_err());
        assert!(check_inquiry_terms(&shape(&["inquire"], &[1, 2]), Some(&1)).is_err());
        assert!(check_inquiry_terms(&shape(&["inquire"], &[2]), Some(&1)).is_err());
        assert!(check_inquiry_terms(&GuestTermsShape { carries_ask: true, ..shape(&["inquire"], &[1]) }, Some(&1)).is_err());
        assert!(check_inquiry_terms(&GuestTermsShape { guest_under_pact: false, ..shape(&["inquire"], &[1]) }, Some(&1)).is_err());
    }

    #[test]
    fn an_exact_retry_answers_again_and_applies_nothing() {
        assert_eq!(join_step(false, false), Ok(JoinStep::Apply));
        assert_eq!(join_step(true, true), Ok(JoinStep::AnswerAgain));
        assert!(join_step(true, false).is_err());
    }

    #[test]
    fn issue_9225_9318_an_answer_kept_for_the_task_leaves_no_statement_in_a_record() {
        let kept = answer_for_records(vec!["she left in May"], true);
        assert!(kept.statements.is_empty() && kept.statements_withheld);
        let plain = answer_for_records(vec!["she left in May"], false);
        assert_eq!(plain.statements.len(), 1);
        assert!(!plain.statements_withheld);
    }
}
