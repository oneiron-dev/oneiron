//! `documents.edit` and `documents.write_whole`.

use super::{Act, not_shown};
use crate::forms::{EditArgs, WriteWholeArgs};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;

pub(crate) fn smallest_change(_base: &str, _text: &str) -> (usize, usize, String) {
    (0, 0, String::new())
}

pub(super) fn edit(_act: &Act, _args: EditArgs) -> Result<Answer, Refusal> {
    Err(not_shown())
}

pub(super) fn write_whole(_act: &Act, _args: WriteWholeArgs) -> Result<Answer, Refusal> {
    Err(not_shown())
}
