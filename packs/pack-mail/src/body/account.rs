//! The account: connect (the account, its address, the handle of its kept login), list, disconnect.

use super::not_built;
use crate::forms::{AccountRef, ConnectArgs};
use crate::verbs;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer};

pub(super) fn connect(_cx: &ActContext, _view: &dyn View, _args: ConnectArgs) -> Result<Answer, Refusal> {
    Err(not_built(&verbs::ACCOUNT_CONNECT))
}

pub(super) fn disconnect(_cx: &ActContext, _view: &dyn View, _args: AccountRef) -> Result<Answer, Refusal> {
    Err(not_built(&verbs::ACCOUNT_DISCONNECT))
}

pub(super) fn list(_cx: &ActContext, _view: &dyn View) -> Result<Answer, Refusal> {
    Err(not_built(&verbs::ACCOUNT_LIST))
}
