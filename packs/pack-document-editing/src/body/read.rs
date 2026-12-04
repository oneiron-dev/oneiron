//! `documents.read` and `documents.anchor`.

use super::{Act, not_shown};
use crate::forms::{AnchorArgs, ReadArgs};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;

pub(super) fn read(_act: &Act, _args: ReadArgs) -> Result<Answer, Refusal> {
    Err(not_shown())
}
pub(super) fn anchor(_act: &Act, _args: AnchorArgs) -> Result<Answer, Refusal> {
    Err(not_shown())
}
