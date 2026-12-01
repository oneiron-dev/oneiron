//! Line composition of disjoint changes of one file, from one verified base.
//! Rules over values: no row, no view, no clock and no Setting inside.
// PURE MODULE A: signatures only; the port stands for the old `merge_queue/composition.rs`.
#![allow(unused_variables, dead_code)]

/// What one more proposal composes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposedFile {
    /// The composed bytes.
    pub bytes: Vec<u8>,
    /// Whether the one span that turns the staged bytes into the composed bytes meets an earlier proposal's
    /// changed text.
    pub covers_earlier: bool,
}

/// One path's proposals, composed from one base in batch order.
#[derive(Clone, Debug)]
pub struct LineComposition {
    base: Vec<u8>,
}

impl LineComposition {
    /// The composition of one proposal's `postimage` over `base`. `None` when either is not UTF-8 text.
    pub fn new(base: &[u8], postimage: &[u8]) -> Option<LineComposition> {
        todo!()
    }

    /// The verified base every composed proposal names.
    pub fn base(&self) -> &[u8] {
        todo!()
    }

    /// The bytes composed so far.
    pub fn output(&self) -> Vec<u8> {
        todo!()
    }

    /// Adds one more proposal's changed lines to the `staged` bytes. `None` when a change overlaps an earlier
    /// one, or `staged` is not what the composition holds.
    pub fn compose(&mut self, staged: &[u8], postimage: &[u8]) -> Option<ComposedFile> {
        todo!()
    }
}
