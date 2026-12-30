//! The pack's input and output forms and its stored rows, encoded with postcard. The forms of `slate.draft`,
//! `slate.diff` and `slate.read`, which other packs build against (`NOTES.md`, "Names others lean on"), are in the
//! crate `forms-grant-slate`; a field added later is added with `#[serde(default)]` at the end.

use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
pub use forms_grant_slate::{
    ActorKind, CharterBlock, CharterRow, CharterSeen, Description, DiffAnswer, DiffArgs, DraftArgs,
    Mode, Period, ReadAnswer, ReadArgs, RowAsk, RulingSeen, SlateAnswer, SlateRow, SlateSeen,
    SlateState, Subject, Thing, Trait, Window, WordsState,
};
/// The class of data a thing touches, as `forms-tools` publishes it: `tool-connectors` marks its tools with it.
pub use forms_tools::DataClass;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const DRAFT_ARGS: Name = Name::new("slate.form.draft_args");
    pub const DIFF_ARGS: Name = Name::new("slate.form.diff_args");
    pub const EDIT_ARGS: Name = Name::new("slate.form.edit_args");
    pub const ACCEPT_ARGS: Name = Name::new("slate.form.accept_args");
    pub const SLATE_REF: Name = Name::new("slate.form.slate_ref");
    pub const CHARTER_ARGS: Name = Name::new("slate.form.charter_args");
    pub const READ_ARGS: Name = Name::new("slate.form.read_args");
    pub const SLATE_ANSWER: Name = Name::new("slate.form.slate_answer");
    pub const DIFF_ANSWER: Name = Name::new("slate.form.diff_answer");
    pub const CHARTER_ANSWER: Name = Name::new("slate.form.charter_answer");
    pub const READ_ANSWER: Name = Name::new("slate.form.read_answer");
}

/// The ceilings of the forms: a call past one is refused `slate.too_large`. In code, no Setting lifts them.
pub mod bounds {
    /// Things in one description. The old code refused no count (FIX 8684: the admission measures it); this ceiling
    /// is the five rules' bound on what a caller chooses, set far above any server seen.
    pub const THINGS: usize = 4_096;
    /// Bytes of a thing's name, of a header parameter's name and of a power's name.
    pub const NAME_BYTES: usize = 128;
    /// Header parameters of one thing.
    pub const HEADER_PARAMETERS: usize = 32;
    /// Powers a description asks for its Grant.
    pub const POWERS: usize = 256;
    /// Changes in one edit.
    pub const CHANGES: usize = 512;
    /// Bytes of a charter's text, and its lines.
    pub const CHARTER_BYTES: usize = 8_192;
    pub const CHARTER_LINES: usize = 128;
}

/// `slate.edit`: the Owner changes rows of a drafted slate; `rows_hash` is the hash he saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditArgs {
    pub slate: Id,
    pub rows_hash: Id,
    /// At most 512. `None`: the mode of its class (no mode row).
    pub changes: Vec<(Subject, Option<Mode>)>,
}

/// `slate.accept`: the one yes, naming both hashes the person saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptArgs {
    pub slate: Id,
    pub description_hash: Id,
    pub rows_hash: Id,
    /// On the slate of one of our own agents: the staged charter he reviewed. `None` stamps no charter. With a
    /// charter, `slate` may be the agent's slate in force: the charter is stamped and that slate stands unchanged.
    pub charter: Option<CharterYes>,
}

/// The staged charter a yes stamps: its id and both hashes as he read them (`slate.read`). Hashes that are not the
/// staged ones are refused `slate.hash_differs`; a charter of another agent than the slate's is not found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharterYes {
    pub charter: Id,
    pub text_hash: Id,
    pub rows_hash: Id,
}

/// `slate.discard`: a drafted slate, or the id of a charter, whose staged proposal is then declined (its block in
/// force stands). For a charter the answer names its id, `discarded`, the proposal's two hashes and its rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlateRef {
    pub slate: Id,
}

/// `slate.charter.compile`: the text of an agent's charter; at most 8,192 bytes and 128 lines. It stages a proposal
/// (text and rows) beside the rows in force and changes none of them, nor the charter's document. One charter for
/// each agent at each place; a new compile replaces the proposal that waits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharterArgs {
    pub agent: Id,
    pub text: String,
}

/// What `slate.charter.compile` answers: the charter's id, both hashes and how many rows; staged for the Owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharterAnswer {
    pub charter: Id,
    pub text_hash: Id,
    pub rows_hash: Id,
    pub rows: u32,
}

/// Each form named by a slate verb, once even when several verbs share the answer.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<DraftArgs>(names::DRAFT_ARGS);
    w.form::<DiffArgs>(names::DIFF_ARGS);
    w.form::<EditArgs>(names::EDIT_ARGS);
    w.form::<AcceptArgs>(names::ACCEPT_ARGS);
    w.form::<SlateRef>(names::SLATE_REF);
    w.form::<CharterArgs>(names::CHARTER_ARGS);
    w.form::<ReadArgs>(names::READ_ARGS);
    w.form::<SlateAnswer>(names::SLATE_ANSWER);
    w.form::<DiffAnswer>(names::DIFF_ANSWER);
    w.form::<CharterAnswer>(names::CHARTER_ANSWER);
    w.form::<ReadAnswer>(names::READ_ANSWER);
}
