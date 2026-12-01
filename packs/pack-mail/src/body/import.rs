//! The import of a mail archive: the host hands bounded bytes of an mbox; a resumed import does not duplicate.

use super::{MailBody, no_such_entry};
use crate::forms::ImportArgs;
use crate::verbs;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls};

pub(super) fn run(_body: &MailBody, _cx: &ActContext, _view: &dyn View, _core: &dyn CoreCalls, _args: ImportArgs) -> Result<Answer, Refusal> {
    Err(no_such_entry(&verbs::ARCHIVE_IMPORT))
}
