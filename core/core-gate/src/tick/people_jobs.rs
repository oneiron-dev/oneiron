//! People's two deadlines, run as jobs of the core (People sits below Schedule and declares no
//! `JobDecl`; the core's declaration holds both, `tables::jobs`): an invitation's end (step 3, 1.6
//! "run out"; `Invitation::ends_at`: "The Gate writes a due row of Schedule for it, so that `tick`
//! runs it out") and the landing of a way back in by sign-in (step 3, 1.4;
//! `start_way_back_by_sign_in` gives its `due`).
//!
//! Arming: the commit of the act that starts each deadline arms its due row
//! (`core_body::part_b::people::arm_deadline`: `people.invite`'s body and the Gate's step of a
//! rooted invite; the Gate's step of `people.start_way_back`, about the signed act's id).

use super::due::CoreMove;
use crate::types::Times;
use crate::Gate;
use core_people::invitation::{InvitationId, InvitationState, TABLE_INVITATION};
use core_base::register::{Name, Refusal};
use core_schedule::DueItem;
use core_rows::store::{Batch, View};
use core_vault::ActId;

/// An invitation's end.
pub(crate) const JOB_INVITATION_END: Name = Name::new("people.invitation_end");
/// The end of the wait of a way back in by sign-in.
pub(crate) const JOB_WAY_BACK_LANDING: Name = Name::new("people.way_back_landing");

/// An invitation's end: People's `run_out`, at the place of its row. An invitation no longer
/// waiting (accepted, declined, withdrawn, run out by an earlier try) needs nothing.
pub(super) fn invitation_end(gate: &mut Gate, item: &DueItem, times: Times) -> Result<CoreMove, Refusal> {
    let id = InvitationId(item.key.subject.ok_or_else(|| no_subject(&JOB_INVITATION_END))?);
    let view = gate.store.snapshot();
    let Some((inv, _)) = core_people::invitation::read_invitation(&view, &id) else { return Ok(CoreMove::default()) };
    if inv.state != InvitationState::Waiting {
        return Ok(CoreMove::default());
    }
    let place = view.get(&core_rows::store::RowKey::by_id(TABLE_INVITATION, id.0)).map_or(item.place, |r| r.place);
    // `Invitation::ends_at` is on the recording clock.
    core_people::invitation::run_out(&view, &id, times.recording, place).map(CoreMove::batch)
}

/// A way back's wait ended (card T24): People's `land_way_back`, the one end of the hold, signed by
/// the SETTLING machine's own key and folded in the firing's commit. Only the machine the hold
/// names settles it: on any other copy the firing writes nothing, whatever key that copy holds. A
/// wait no longer waiting (cancelled, landed by an earlier try) needs nothing.
pub(super) fn way_back_landing(gate: &mut Gate, item: &DueItem, times: Times) -> Result<CoreMove, Refusal> {
    let hold = ActId(item.key.subject.ok_or_else(|| no_subject(&JOB_WAY_BACK_LANDING))?);
    let Some(waiting) = gate.folded.people.hold(&hold) else { return Ok(CoreMove::default()) };
    if waiting.state != core_people::acts::WayBackState::Waiting || !settles_here(gate, waiting.settles) {
        return Ok(CoreMove::default());
    }
    let draft = core_people::keys::land_way_back(&gate.folded.people, hold, times.authority)?;
    let act = super::settle::machine_act(gate, draft.kind, draft.payload, times.authority)?;
    Ok(CoreMove { batch: Batch::new(), acts: vec![act], clear: Vec::new() })
}

/// True when this machine is the one a hold names as its settler. A hold that names none (opened
/// before the card's `open_hold`) is settled by the machine whose tick meets its end, as before.
pub(super) fn settles_here(gate: &Gate, settler: Option<core_base::fingerprint::Id>) -> bool {
    settler.is_none_or(|machine| machine == gate.machine)
}

fn no_subject(job: &Name) -> Refusal {
    Refusal::new(super::words::MARKER_UNREADABLE, format!("a due row of {job} names nothing it is about"))
}
