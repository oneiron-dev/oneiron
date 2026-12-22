//! Sentence 7, the half without Check-in's asks (G15), against the pack `lens` itself (a dev-dependency): a button
//! of a card resolves through `lens.action.resolve` to ONE call of a verb, which the host makes as the clicker.

use pack_lens::wire::atom::{LensText};

fn text(words: &str) -> LensText {
    LensText::new(words).expect("a text within the ceiling")
}
