// PORTED FROM crates/oneiron/src/blob_artifact/esign/ceremony.rs @ fc850abbb26
//! The ceremony of one signer who holds a link: load, save a field, review, complete or decline, judged in one
//! order: the turn, the link, "viewed", an ended request, then the act. The plan names the events to write and the
//! answer; the caller writes them in one commit. Before a signature: the signer's turn, the window open, the yes,
//! a review that still stands over what is signed, and for an agent the dial.
use crate::request_fold::EsignState;
use crate::request_forms::*;
use crate::rule_pack::REVIEW_BEFORE_COMPLETE_ROW;

/// What the signer asks.
#[derive(Debug, Clone, PartialEq)]
pub enum SigningAction {
    Load,
    SaveField {
        field: String,
        value: FieldValue,
    },
    /// The signer reviews the frozen items and their own values as they stand.
    Review,
    Complete {
        stated_yes: bool,
        next: Option<String>,
    },
    Reject {
        reason: String,
    },
}

/// Who a signing call shows itself to be: the link alone proves access to a turn, not who holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SigningCaller {
    /// The link alone, as a browser signer brings it.
    Bearer,
    /// A person of the vault.
    Person,
    /// A caller not shown to be a person; its sign act is automated whatever the recipient's flag says.
    Agent,
}

impl SigningCaller {
    pub fn authentication_method(self) -> EsignAuthenticationMethod {
        match self {
            Self::Bearer => EsignAuthenticationMethod::Bearer,
            Self::Person => EsignAuthenticationMethod::Person,
            Self::Agent => EsignAuthenticationMethod::Agent,
        }
    }
}

/// The link a call came with, as its row stands: revoked or not, and when it stops signing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkStanding {
    pub revoked: bool,
    pub hard_expires_at: u64,
}

/// The answer of a ceremony step.
#[derive(Debug, Clone, PartialEq)]
pub enum SigningStep {
    /// The signing page: the recipient's own fields and values.
    Page,
    /// A later recipient of an ordered request: nothing is written, not even "viewed".
    NotYourTurn,
    /// The request ended: no edit and no sign act.
    Ended {
        status: DocumentStatus,
    },
    /// The recipient answered, or the request was declined: the seal is owed.
    AwaitingSeal,
    StatedYesRequired,
    /// No review stands over what would be signed; the row of law it cites.
    ReviewRequired {
        row: &'static str,
    },
    /// An automated sign act while the dial is closed: it goes to a human, and the event it would write is checked.
    NeedsAHuman {
        signed: EsignEvent,
    },
}

/// The events to write, in order, and the answer.
#[derive(Debug, Clone, PartialEq)]
pub struct SigningPlan {
    pub events: Vec<EsignEvent>,
    pub step: SigningStep,
    /// The request is ready for its seal after these events: the seal is owed after the commit.
    pub seal_owed: bool,
    /// The recipients whose turn came with this act: each is sent a notice with a fresh link.
    pub promoted: Vec<String>,
}

/// The ceremony's facts the caller reads before the plan: the moment, its day as `YYYY-MM-DD` (what a date field
/// holds), and whether the dial lets an automated act sign for this recipient's principal.
#[derive(Debug, Clone, Copy)]
pub struct SigningMoment<'a> {
    pub now: u64,
    pub today: &'a str,
    pub agent_may_sign: bool,
}

fn plan(events: Vec<EsignEvent>, step: SigningStep) -> Checked<SigningPlan> {
    Ok(SigningPlan {
        events,
        step,
        seal_owed: false,
        promoted: vec![],
    })
}

/// Applies `event` to `state` at `now` and keeps it in `events`, or refuses it.
fn write(
    event: EsignEvent,
    state: &mut EsignState,
    events: &mut Vec<EsignEvent>,
    now: u64,
) -> Checked<()> {
    state.apply(&event, now)?;
    events.push(event);
    Ok(())
}

/// The plan after an act that may close the recipient's part: the seal owed and the turns that came.
fn closing_plan(
    before: &EsignState,
    after: &EsignState,
    events: Vec<EsignEvent>,
) -> Checked<SigningPlan> {
    let promoted = after
        .recipients
        .iter()
        .filter(|(id, progress)| {
            progress.signing == SigningStatus::Ready
                && before
                    .recipients
                    .get(*id)
                    .is_some_and(|was| was.signing != SigningStatus::Ready)
        })
        .map(|(id, _)| id.clone())
        .collect();
    Ok(SigningPlan {
        events,
        step: SigningStep::AwaitingSeal,
        seal_owed: after.ready_to_seal(),
        promoted,
    })
}

/// The plan of `action` by `caller` for `recipient` of `state`, through a link that stands as `link`. Every event
/// in the plan was applied to a copy of the state, so each one lands when written in order at `moment.now`.
pub fn plan_signing_action(
    state: &EsignState,
    recipient: &str,
    link: LinkStanding,
    action: &SigningAction,
    caller: SigningCaller,
    moment: SigningMoment<'_>,
) -> Checked<SigningPlan> {
    let now = moment.now;
    let person = state
        .document
        .recipients
        .iter()
        .find(|r| r.id == recipient)
        .ok_or(Refused("recipient removed"))?;
    let progress = state
        .recipients
        .get(recipient)
        .ok_or(Refused("recipient missing"))?
        .clone();
    // Gate 1: a later recipient of an ordered request is not even marked viewed.
    if progress.signing == SigningStatus::Waiting && state.status == DocumentStatus::Pending {
        return plan(vec![], SigningStep::NotYourTurn);
    }
    // Gate 2: a link is no authority once revoked or past its end; no refusal echoes the link.
    if link.revoked || now >= link.hard_expires_at || now >= progress.expires_at {
        return Err(Refused("invalid capability"));
    }
    if state.status == DocumentStatus::Draft {
        return Err(Refused("document not sent"));
    }
    let mut next_state = state.clone();
    let mut events = Vec::new();
    // Gate 3: the first real act writes "viewed" once; an agent's never does (FIX 7855): its access is proven.
    let acts = !matches!(action, SigningAction::Load);
    if acts && caller != SigningCaller::Agent && progress.delivery != DeliveryStatus::Viewed {
        write(
            EsignEvent::Viewed {
                recipient: recipient.to_owned(),
            },
            &mut next_state,
            &mut events,
            now,
        )?;
    }
    if acts && caller == SigningCaller::Agent && progress.access != AccessStatus::Verified {
        write(
            EsignEvent::AccessVerified {
                recipient: recipient.to_owned(),
            },
            &mut next_state,
            &mut events,
            now,
        )?;
    }
    // Gate 4: an ended request admits no edit and no sign act.
    if matches!(
        next_state.status,
        DocumentStatus::Completed
            | DocumentStatus::Rejected
            | DocumentStatus::Voided
            | DocumentStatus::Expired
    ) {
        return plan(
            events,
            SigningStep::Ended {
                status: next_state.status,
            },
        );
    }
    if next_state.rejection.is_some()
        || next_state.recipients[recipient].signing == SigningStatus::Completed
    {
        return plan(events, SigningStep::AwaitingSeal);
    }
    let step = match action {
        SigningAction::Load => SigningStep::Page,
        SigningAction::SaveField { field, value } => {
            let definition = next_state
                .recipient_field(recipient, field)
                .ok_or(Refused("field not assigned to recipient"))?;
            // A date field holds the day of the act, whatever the signer typed.
            let value = if definition.meta == FieldMeta::Date {
                FieldValue::Text(moment.today.to_owned())
            } else {
                value.clone()
            };
            let signature = SignatureRow {
                field: field.clone(),
                recipient: recipient.to_owned(),
                value,
                at: now,
            };
            write(
                EsignEvent::FieldSaved { signature },
                &mut next_state,
                &mut events,
                now,
            )?;
            SigningStep::Page
        }
        SigningAction::Review => {
            let review = EsignEvent::Reviewed {
                recipient: recipient.to_owned(),
                items: next_state.document.items.clone(),
                values: next_state.recipient_values(recipient),
                authentication_method: caller.authentication_method(),
                shown: None,
            };
            write(review, &mut next_state, &mut events, now)?;
            SigningStep::Page
        }
        SigningAction::Complete { stated_yes, next } => {
            if !stated_yes {
                return plan(events, SigningStep::StatedYesRequired);
            }
            let automated = person.automated || caller == SigningCaller::Agent;
            if automated && person.natural_person.is_some() {
                return Err(Refused(
                    "a natural-person recipient signs in person, never through an agent",
                ));
            }
            // The signer reviewed the frozen items and these values and saved nothing since; a person's
            // completion needs a person's review.
            if !next_state.review_stands(recipient, caller.authentication_method()) {
                return plan(
                    events,
                    SigningStep::ReviewRequired {
                        row: REVIEW_BEFORE_COMPLETE_ROW,
                    },
                );
            }
            let evidence = EsignSigningEvidence {
                authentication_method: caller.authentication_method(),
                // Recorded from the review that stands, never invented: none when that review named no text.
                disclosure_version: next_state.review_disclosure(recipient),
                stated_yes: *stated_yes,
                intent: EsignSigningIntent::Direct,
            };
            let signed = EsignEvent::Signed {
                recipient: recipient.to_owned(),
                next: next.clone(),
                evidence,
                items: next_state.document.items.clone(),
            };
            if automated && !moment.agent_may_sign {
                // Only an act that would land now goes to a human.
                next_state.clone().apply(&signed, now)?;
                return plan(events, SigningStep::NeedsAHuman { signed });
            }
            write(signed, &mut next_state, &mut events, now)?;
            return closing_plan(state, &next_state, events);
        }
        SigningAction::Reject { reason } => {
            write(
                EsignEvent::Declined {
                    recipient: recipient.to_owned(),
                    reason: reason.clone(),
                },
                &mut next_state,
                &mut events,
                now,
            )?;
            return closing_plan(state, &next_state, events);
        }
    };
    plan(events, step)
}

#[cfg(test)]
#[path = "signing_ceremony_tests.rs"]
mod tests;
