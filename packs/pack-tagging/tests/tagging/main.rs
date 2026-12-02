//! The tag pack in a real, rooted vault through the base host and the Gate: install, call and tick only. ONE test
//! binary. `standins` holds the two small packs the tests need beside it (the pack `talk` that posts turns, the
//! pack `model` whose `model.tag` answers what a Setting holds); `gate` has one test for each sentence of the
//! pack's gate, named as the sentence; `rules` the rules beside them (the old code's refusals and fixes, and
//! what a second reading asked for); `slot` compares this pack's copy of the tag slot's forms, byte for byte, with
//! the forms of the pack that serves the slot.

mod gate;
mod rules;
mod slot;
mod standins;
