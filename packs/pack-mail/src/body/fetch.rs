//! The fetch job, a Run of the pack's own: one bounded step per connected account; and the landing of a message
//! as a record of Memory's.

use super::{MailBody, not_built};
use crate::JOB_FETCH;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls};

pub(super) fn run(_body: &MailBody, _cx: &ActContext, _view: &dyn View, _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    Err(not_built(&JOB_FETCH))
}
