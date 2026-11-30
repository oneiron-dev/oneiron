//! The core's own verb bodies, for the crate of the Gate above this one (`core-gate`): workspace-internal edges, not a second
//! host or pack interface.
//!
//! Notion 19, **Gate**, cut in three crates (`core-gate-read`, `core-gate-bodies`, `core-gate`). This one holds the core's own
//! verbs, declared like a pack's ([`core_body`]): each is a declaration and a body that is handed a view and values and answers
//! with a batch and drafts of signed acts. A body never writes, never signs and never judges a power. The crate names
//! `core-gate-read` (the types of a body, the folded state, the table of verbs it lists) and never `core-gate`, not even in a
//! test: what needs the Gate itself (a keystore, a raw snapshot, a signed act before its rows) is declared here and run by
//! `core-gate`.

pub mod core_body;

// The read side's modules under the names the moved files use (`crate::types::...`, as when they stood inside the Gate).
// CHOICE[bgc-1]: paths kept by re-export, not rewritten in every file, so that the cut is the moved files and the lines it forced.
pub(crate) use core_gate_read::{judge, types, verbs, words};

// CHOICE[bgc-3]: the steps of the core's verbs that are handed a key (`secret::put_with_keystore`, `rotate_with_keystore`,
// `retire_after_commit`, `replica::export_outside_body`, `seal_image_outside_body`, `hand_over_outside_body`) stay in this crate
// and are `pub`. Astra's step 6 puts them in `core-gate`. Their tests stand on this crate's test bench (`part_b::testing`), which
// `core-gate` cannot reach without a public fixture. Each is handed its keystore or key by the caller and holds none: only the
// Gate has one to hand.
