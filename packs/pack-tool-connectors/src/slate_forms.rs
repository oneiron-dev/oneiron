//! The forms of the pack `slate` (grant-slate) that this pack sends and reads, from the crate that pack publishes them
//! in (`forms-grant-slate`), and the names of its verbs, spelled again here: a pack's crate names no other pack's
//! crate. A test compares the names with the real pack's.
// NAMES[grant-slate]: every name in this file is grant-slate's; change it only with its published names.

use core_pack_api::base::register::Name;
pub use forms_grant_slate::{
    ActorKind, Description, DiffAnswer, DiffArgs, DraftArgs, Mode, ReadAnswer, ReadArgs, RowAsk,
    SlateAnswer, SlateRow, SlateSeen, SlateState, Subject, Thing, WordsState,
};

pub const DRAFT: Name = Name::new("slate.draft");
pub const DIFF: Name = Name::new("slate.diff");
pub const READ: Name = Name::new("slate.read");
