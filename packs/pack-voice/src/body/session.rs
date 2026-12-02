//! `voice.session`: one part of a call in, the parts that follow from it out (`// CHOICE[VOICE-G1]`).

use super::At;
use crate::forms::SessionPart;
use crate::words;
use core_pack_api::base::register::Refusal;
use core_pack_api::{Answer, Audience};

impl At<'_> {
    pub(super) fn session(&self, _asked: SessionPart, _audience: &[Audience]) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NOT_STARTED, "the body of a call is not built in this commit"))
    }
}
