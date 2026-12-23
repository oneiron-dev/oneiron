//! `CoreCalls::text_in_force`: a pack's own text as this vault holds it. The one delegate of the duty; the rule of which
//! words are in force and of who is given them is the memory door's (`core_gate_read::memory_door`, `shipped.rs`), over
//! the act's own view, so what a request is made from is judged there like every other row the act is served.

use super::GateCalls;
use core_base::register::Refusal;
use core_pack_api::TextInForce;

macro_rules! slot_text_in_force {
    () => {
        fn text_in_force(
            &self,
            path: &str,
            _built_with: &'static str,
        ) -> Result<core_pack_api::TextInForce, Refusal> {
            text::in_force(self, path)
        }
    };
}
pub(super) use slot_text_in_force;

/// The text the calling pack ships at `path`. Which pack that is, the Gate says: no body names one.
pub(super) fn in_force(calls: &GateCalls<'_>, path: &str) -> Result<TextInForce, Refusal> {
    if let Some(refusal) = calls.stopped.borrow().clone() {
        return Err(refusal);
    }
    calls.header.memory.text_in_force(&calls.pack, path)
}
