// SPDX-License-Identifier: Apache-2.0
//! Binding to room-turn's row-oriented generation contract. The model owns
//! the frontier projection and vocabulary readout; the session owns paged KV.
use super::{DecodeInput, DecodeSdpaSession};
use neon_decode_room_turn::{cow_pool::Hybrid, generate::Target};

pub trait DecodeProjection {
    /// Supply a causal W=1 or W=8 window and the requested row within it.
    /// The caller owns position/rollback policy for its private branch.
    fn window(
        &mut self,
        state: Hybrid,
        index: usize,
        width: usize,
    ) -> Result<(DecodeInput<'_>, usize), String>;
    /// Project one 4096-component attention row to unmasked vocabulary logits.
    fn readout(&mut self, state: Hybrid, index: usize, row: &[f32]) -> &[f32];
}

pub struct GenerateTarget<'a, P> {
    sdpa: &'a mut DecodeSdpaSession,
    model: P,
    error: Option<String>,
}
impl DecodeSdpaSession {
    pub fn target<P: DecodeProjection>(&mut self, model: P) -> GenerateTarget<'_, P> {
        GenerateTarget {
            sdpa: self,
            model,
            error: None,
        }
    }
}
impl<P: DecodeProjection> GenerateTarget<'_, P> {
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
impl<P: DecodeProjection> Target for GenerateTarget<'_, P> {
    fn logits(&mut self, state: Hybrid, index: usize, width: usize) -> &[f32] {
        // Target has no Result channel. An empty row makes verify_row fail
        // closed; keep the actual projection or bridge error for the caller.
        if self.error.is_some() {
            return &[];
        }
        let result = self.model.window(state, index, width).and_then(|(x, row)| {
            if row >= width || width != x.width as usize {
                return Err("wrong causal window".into());
            }
            self.sdpa.run(&x).map(|y| (y, row))
        });
        match result {
            Ok((y, r)) => self
                .model
                .readout(state, index, &y.values[r * 4096..(r + 1) * 4096]),
            Err(e) => {
                self.error = Some(e);
                &[]
            }
        }
    }
}
