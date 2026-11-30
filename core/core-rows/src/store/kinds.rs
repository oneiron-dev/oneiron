//! The declaration of a kind of row (DESIGN.md 4.2 item 1; step 2, 5.2 handle D1).
//!
//! The Store is handed the table of kinds when the vault opens (step 2, 4.3), so the type sits
//! here, below Memory. It is data: the Store exports, erases and carries a kind from it alone, on
//! a machine that has no body of the pack that declared it.
//!
//! FIXED SURFACE: every type in this file. Add a field only with a default in `KindDecl::new`.

use core_base::register::Name;
use serde::{Deserialize, Serialize};

/// The shape of a kind's rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    /// Immutable evidence.
    Record,
    /// Durable identity; with a document of a declared form when it has content that is edited.
    Entity { document: Option<DocumentForm> },
    /// A belief over evidence; a change of belief is a newer claim beside the old one.
    Claim,
    /// A plain table of the pack's own.
    Table,
}

/// The form of an entity's document (step 2, 5.2 D1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentForm {
    Text,
    Grid,
    Tree,
}

/// Whether rows of a kind travel to other machines (`sync: vault`) or stay on one
/// (`sync: install`), with the reason. Step 0's point B2-02 (everything travels unless a reason is
/// written) is his; the default here is "travels".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Travel {
    Travels,
    StaysOnOneMachine { reason: String },
}

/// What rows of a kind do when a saved image is restored over a live vault (ARCH-0086 1.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverLive {
    /// The image's rows are taken.
    Content,
    /// The live vault's rows stand.
    Live,
    /// Never in the image; made again.
    NotImaged,
    /// A row that differs refuses the restore.
    Refuse,
}

/// What rows of a kind do when the owner's own verified archive is brought back in
/// (his ruling ARCHIVE-RESTORE-LIVE = B, 15 Nov 2026).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FromOwnArchive {
    LiveAgain,
    RetainedNotLive,
}

/// What the core indexes of a kind (DESIGN.md 4.2 item 1). The fields are named by the kind's
/// own open form; Memory reads this.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Indexed {
    /// Its text goes into the word index.
    pub words: bool,
    /// Its text gets a vector (filled after the write, from a marker).
    pub vector: bool,
    /// It is a node or an edge of the graph walk.
    pub graph: bool,
}

/// The declaration of one kind of row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindDecl {
    pub name: Name,
    /// The table its rows live in. A pack's tables sit under the pack's own name.
    pub table: Name,
    pub shape: Shape,
    pub travel: Travel,
    pub over_live: OverLive,
    pub from_own_archive: FromOwnArchive,
    /// Kinds whose rows are erased with a row of this kind (by lineage or by key prefix).
    pub erased_with: Vec<Name>,
    /// The name of its open form for export (`json` in the trial).
    pub open_form: Name,
    pub indexed: Indexed,
    /// A row of this kind is a protected ref: its move or delete is a guarded effect the Gate sees in the batch
    /// (card T15). Left out of the bytes when false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub protected: bool,
    /// A row of this kind can be erased: its id is minted or derived from where the row came from, never from its
    /// content, and the erase's mark keeps it (card T11). Left out of the bytes when false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub can_be_erased: bool,
}

fn is_false(flag: &bool) -> bool {
    !*flag
}

impl KindDecl {
    /// A kind with the defaults: it travels, a restore takes the image's rows, the owner's own
    /// archive brings it back live, nothing is erased with it, nothing is indexed.
    pub fn new(name: Name, table: Name, shape: Shape) -> KindDecl {
        KindDecl {
            name,
            table,
            shape,
            travel: Travel::Travels,
            over_live: OverLive::Content,
            from_own_archive: FromOwnArchive::LiveAgain,
            erased_with: Vec::new(),
            open_form: Name::new("json"),
            indexed: Indexed::default(),
            protected: false,
            can_be_erased: false,
        }
    }
    pub fn stays_on_one_machine(mut self, reason: &str) -> KindDecl {
        self.travel = Travel::StaysOnOneMachine { reason: reason.to_string() };
        self
    }
    pub fn travels(&self) -> bool {
        matches!(self.travel, Travel::Travels)
    }
}
