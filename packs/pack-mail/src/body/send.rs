//! Draft, send and the outcome of a send: a draft is a record for each revision; a send names its recipients in
//! the frame, is bound to its envelope and leaves as an effect outside; its outcome is heard at the entry only the
//! core calls.

use super::{MailBody, not_built};
use crate::forms::{DraftArgs, OutgoingRef, SendArgs};
use crate::verbs;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls, OutcomeTold, Recipient};

pub(super) fn draft_put(_body: &MailBody, _cx: &ActContext, _view: &dyn View, _core: &dyn CoreCalls, _args: DraftArgs) -> Result<Answer, Refusal> {
    Err(not_built(&verbs::DRAFT_PUT))
}

pub(super) fn draft_read(_cx: &ActContext, _view: &dyn View, _core: &dyn CoreCalls, _args: OutgoingRef) -> Result<Answer, Refusal> {
    Err(not_built(&verbs::DRAFT_READ))
}

pub(super) fn draft_discard(_cx: &ActContext, _view: &dyn View, _core: &dyn CoreCalls, _args: OutgoingRef) -> Result<Answer, Refusal> {
    Err(not_built(&verbs::DRAFT_DISCARD))
}

pub(super) fn send(_cx: &ActContext, _view: &dyn View, _core: &dyn CoreCalls, _args: SendArgs, _recipients: &[Recipient]) -> Result<Answer, Refusal> {
    Err(not_built(&verbs::MESSAGE_SEND))
}

pub(super) fn outcome(_cx: &ActContext, _view: &dyn View, _told: OutcomeTold) -> Result<Answer, Refusal> {
    Err(not_built(&verbs::MESSAGE_OUTCOME))
}
