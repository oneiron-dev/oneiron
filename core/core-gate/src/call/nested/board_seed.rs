//! What the context board is told of the dispatch child an act of its is made in: which child, whose,
//! and the layout bound to it when it was opened (`run_cut::layout`). One narrow observation, for the
//! board alone: it gives no row of the Gate's, no other run's layout and no table of another pack.

use super::GateCalls;
use crate::call::run_cut::{self, layout};
use core_base::register::Refusal;
use core_pack_api::body::ChildLayout;

impl GateCalls<'_> {
    /// Answered from the act's own verified run cut, never from an input: a run the caller names in
    /// its arguments selects nothing here.
    pub(super) fn board_seed(&self) -> Result<Option<ChildLayout>, Refusal> {
        if self.pack != layout::BOARD_PACK {
            return Ok(None);
        }
        let Some(cut_ref) = self.run_cut else {
            return Ok(None);
        };
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let read = gate.read_state(self.times);
        let cut = run_cut::verify_ref(&read, &cut_ref)?;
        Ok(layout::told(&read.snapshot, &cut, &self.place))
    }
}
