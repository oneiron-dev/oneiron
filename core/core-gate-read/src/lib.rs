//! Workspace-internal edges, not a second host or pack interface: the Gate's read side, for `core-gate-bodies` and `core-gate` above it.
//!
//! Notion 19, **Gate**, cut in three crates (`core-gate-read`, `core-gate-bodies`, `core-gate`). This one makes a judgement or a
//! fold proposal from ONE read state (a snapshot and the folded state that belongs to it): it proves and judges one call
//! ([`judge`]), folds one signed act ([`fold`], [`folded`]), narrows what a body is shown ([`view`]) and builds the table of verbs
//! for the bodies this machine has ([`verbs`]). It takes a read-only snapshot and never a writer: the one write handle of the
//! Store, the four entries, the ports and the signing are `core-gate`'s. It names neither of the two crates above it.

pub mod carry; // need G34: the carry session's row and the one judgement of a forward
pub mod jobs;
pub mod opening;
pub mod overlay; // the rows of one commit laid over the view its later parts are made on
pub mod quote;
pub mod types;
pub mod words;

pub mod verbs; // G2: the table of verbs for the bodies this machine has

pub mod judge; // G3: fetching values and judging one call
pub mod memory_door; // the door to Memory a pack's body is handed for one act
pub mod shipped_text; // the branches a vault keeps of the texts its packs ship
pub mod view; // G3: the narrowed view and the list of rows served

pub mod crypto_policy; // the encryption switch: the one read of the policy, and the inventory's rows
pub mod model_routes; // scope.model_routes: Gate-proved model route read, target codec and preview

pub mod fold; // G4: the fold step
pub mod folded; // G4: the folded state as one value
pub mod setting_authority; // shared Setting-authority and Limit-suppression evaluator

#[cfg(test)]
mod word_tests;
