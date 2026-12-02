//! The pack `documents`: how a change gets into an entity's document without wiping someone else's change.
//! This part holds the pure rules ported ahead of the first build (`PORTED.md`); the declaration and the body
//! are the spine's.

pub mod anchor_resolution;
pub mod anchored_edit;
pub mod change_attribution;
pub mod earliest_opening;
pub mod fork_settlement;
