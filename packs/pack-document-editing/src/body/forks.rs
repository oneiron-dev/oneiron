//! The fork's life: `fork`, `rewrite`, `accept`, `undo_accept`, `reject`, `withdraw`, `reopen`.

use super::{Act, not_shown};
use crate::forms::{AcceptArgs, ForkArgs, ForkRef, RewriteArgs, UndoAcceptArgs};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;

pub(super) enum Archive {
    Reject,
    Withdraw,
}

pub(super) fn fork(_act: &Act, _args: ForkArgs) -> Result<Answer, Refusal> {
    Err(not_shown())
}
pub(super) fn rewrite(_act: &Act, _args: RewriteArgs) -> Result<Answer, Refusal> {
    Err(not_shown())
}
pub(super) fn accept(_act: &Act, _args: AcceptArgs) -> Result<Answer, Refusal> {
    Err(not_shown())
}
pub(super) fn undo_accept(_act: &Act, _args: UndoAcceptArgs) -> Result<Answer, Refusal> {
    Err(not_shown())
}
pub(super) fn archive(_act: &Act, _args: ForkRef, _how: Archive) -> Result<Answer, Refusal> {
    Err(not_shown())
}
pub(super) fn reopen(_act: &Act, _args: ForkRef) -> Result<Answer, Refusal> {
    Err(not_shown())
}
