//! The reads: find (the core's search through Memory's door), the list of threads and one thread.

use super::{MailBody, not_built};
use crate::forms::{FindQuery, ThreadQuery, ThreadRef};
use crate::verbs;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls};

pub(super) fn find(_body: &MailBody, _cx: &ActContext, _view: &dyn View, _core: &dyn CoreCalls, _args: FindQuery) -> Result<Answer, Refusal> {
    Err(not_built(&verbs::MESSAGE_FIND))
}

pub(super) fn thread_list(_body: &MailBody, _cx: &ActContext, _view: &dyn View, _core: &dyn CoreCalls, _args: ThreadQuery) -> Result<Answer, Refusal> {
    Err(not_built(&verbs::THREAD_LIST))
}

pub(super) fn thread_read(_cx: &ActContext, _view: &dyn View, _core: &dyn CoreCalls, _args: ThreadRef) -> Result<Answer, Refusal> {
    Err(not_built(&verbs::THREAD_READ))
}
