//! The forms of a change of membership, as `savedquery` keeps it and answers it: what entered or left a query, and
//! why; and the names of its kinds ([`kinds`]). Every other crate that sends or reads one names this crate:
//! `pack-saved-query` is the publisher, and no other crate spells a type of it. Postcard, the fields and the cases in
//! the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the kinds `savedquery` declares. A pack that hears or reads one names it here and spells it nowhere;
/// a name is no more than a name, so the pack that declares it need not be installed.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A standing question: an Entity of Memory's, its definition in the entity's fields.
    pub const QUERY: Name = Name::new("savedquery.query");
    /// A kept verdict for one entity under one query: a row of a table of the publisher's own, read by the readers of
    /// its sources (the query, the entity and its evidence rows), erased with any, kept on the machine that worked it
    /// out.
    pub const VERDICT: Name = Name::new("savedquery.verdict");
    /// A change of membership: "entered" or "left", once for each epoch. It travels; `crm` hears it.
    pub const CHANGE: Name = Name::new("savedquery.change");
    /// A watch: who watches which row.
    pub const WATCH: Name = Name::new("savedquery.watch");
}

/// The direction of a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Transition {
    Entered,
    Left,
}

/// Why it changed (old `MembershipCause`, a closed set).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cause {
    /// The entity's own evidence moved.
    Data,
    /// The reader's reach moved.
    Scope,
    /// The query's definition moved (a new version).
    Definition,
}

/// A change of membership: the stored row of `savedquery.change`, the kind `crm` hears.
/// Key: table `savedquery.change`, bytes `<query id, stored><entity id, stored>/<epoch, stored><id, stored>`.
/// `id` is the change's own: of an "entered" it is its epoch; of a "left" it is made from the epoch and the id of
/// the act that wrote it. A repeat of one act is one row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub id: Id,
    pub query: Id,
    pub entity: Id,
    /// One entry of the pair, an opaque id: an "entered" opens it and the "left" that ends it carries the same one.
    /// A re-entry is a new epoch, never one the pair held before. It is no count and holds no order: two epochs say
    /// "another entry than that one" and nothing else. A pair is a member while an epoch holds no "left".
    pub epoch: Id,
    pub transition: Transition,
    pub cause: Cause,
    /// The query's version it was worked out at.
    pub version: u64,
    /// When it was detected (the act's moment, milliseconds).
    pub detected_at: u64,
    /// For an "entered": every row it was decided by since it was written (the entity and its claim and edge rows;
    /// ids, levels and places, no word). The "left" that ends it names each of them as a source, so it is read by
    /// no one the "entered" was hidden from. Empty for a "left". (A plain field, no option: this form is
    /// also a postcard answer, which skips nothing, and a stored row is read back only as the one way it is written.)
    pub decided_by: Vec<(RowKey, u8, Place)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangesArgs {
    pub query: Id,
    /// Only the changes of one entity; `None`: every one.
    pub entity: Option<Id>,
    /// The entity, the epoch and the id of the last change read.
    pub after: Option<(Id, Id, Id)>,
    /// 0 asks for the publisher's `PAGE_ROWS_CEILING`; more is refused.
    pub limit: u32,
}
