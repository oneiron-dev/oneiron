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

/// Who reads a row of a plain table (`Shape::Table`), from a short closed list (need G95). The
/// rule is judged by Scope (`core_scope::reader::plain_row_readable`) from values the Gate hands
/// in, once for every reader an answer reaches. No rule reaches a sealed row: a row whose lineage
/// is sealed is read by the Owner alone, whatever its kind declares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ReaderRule {
    /// The kind declares no rule: its rows are given as they were before the rule existed (to
    /// the body of the pack that declared the table, and to no read of another pack).
    #[default]
    Undeclared,
    /// Anyone whose scope admits the row's place at the moment it was written.
    AnyoneInThePlace,
    /// The subject the row names (the first stored id of its key, [`subject_of_key`]) and the Owner.
    SubjectAndOwner,
    /// Whoever may read the row's place and every row it names as a source. A row that names no
    /// source is read by the Owner alone.
    ReadersOfSources,
    /// The row's named HOLDERS read it, and the vault's Owner (the row only named holders read: NOTE-N9 and its
    /// family; the owner's ruling PERSONBAND-OWNER-READ: the Owner opens, reads and may edit every row, and his
    /// access to a row he does not hold is the access record's, `core_scope::reader::owner_access`): Memory's move
    /// writes the list (`core_rows::memory::Holders`) beside the row, the writer its first holder; the place,
    /// moment, band and sources still admit each holder (the rule narrows, never widens). Fits a Memory entity or
    /// record only (`KindDecl::reader_rule_fits`). It can NOT open a row to another member the row's list does not
    /// name, nor to anyone the row's place, band or sources keep out, nor to a holder named by a body at the write.
    Holders,
}

impl ReaderRule {
    /// True for a kind that declares no rule: the field is then left out of the stored form.
    pub fn is_undeclared(&self) -> bool {
        *self == ReaderRule::Undeclared
    }
    /// The term a row of this kind is BORN with beside the act's served floor (the served floor, decision D5): for
    /// `Holders`, [`BirthTerm::TheProvedWriter`]; for every other rule none. The seam of a later birth term (a seat's
    /// row): a new value of [`BirthTerm`], answered here by a new rule.
    pub fn birth_term(&self) -> Option<BirthTerm> {
        matches!(self, ReaderRule::Holders).then_some(BirthTerm::TheProvedWriter)
    }
}

/// How two changes made apart to one row of a kind resolve when two machines meet.
/// Left out of the stored form when set to [`WrittenApart::LaterStands`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WrittenApart {
    /// Today's rule: the later stamp stands.
    #[default]
    LaterStands,
    /// Every version nobody has seen and replaced stands beside the later one until settled.
    BothStand,
}

impl WrittenApart {
    /// True when no apart-writing rule is declared: the field is then left out of the stored form.
    pub fn is_default(&self) -> bool {
        *self == WrittenApart::LaterStands
    }
}

/// The term a row is born with beside the act's served floor (decision D5). One value today.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BirthTerm {
    /// `Readers::named([the act's proved writer])`; an act whose writer is no person: `named([])`, the Owner alone.
    TheProvedWriter,
}

/// The subject a row of a plain table names: the first stored id (33 bytes) of its key, the same
/// layout by which a claim names its subject. `None` for a key that starts with no stored id.
pub fn subject_of_key(key: &[u8]) -> Option<core_base::fingerprint::Id> {
    key.get(..crate::STORED_ID_BYTES).and_then(core_base::fingerprint::Id::from_stored)
}

/// The byte that begins a free part of a key: after the stored ids a key starts with, each further part of it
/// begins with this byte (`<id>/print`, `<id>/print/2`). It begins no stored id.
pub const KEY_PART: u8 = b'/';

/// True when a key is in parts: one that starts with a stored id is whole stored ids, then nothing or free
/// parts that each begin with [`KEY_PART`]. A key that starts with no stored id hangs on no row and is free.
/// Memory takes rows with an erased row by these parts (`KindDecl::erased_with`), so `<id>/10` never goes with `<id>/1`.
pub fn key_in_parts(key: &[u8]) -> bool {
    let mut ids = 0;
    while subject_of_key(&key[ids..]).is_some() {
        ids += crate::STORED_ID_BYTES;
    }
    ids == 0 || key.get(ids).is_none_or(|next| *next == KEY_PART)
}

/// The names reserved for the core: the prefixes the core's own declaration declares under, and that
/// no pack may take. Every table of the core sits under one of them.
// TRIAL[fo-c-memory-3]: Pack re-exports this list so lower layers can check names without depending on Pack.
pub const CORE_PREFIXES: &[Name] = &[
    Name::new("fingerprint"),
    Name::new("register"),
    Name::new("scope"),
    Name::new("secret"),
    Name::new("store"),
    Name::new("vault"),
    Name::new("memory"),
    Name::new("people"),
    Name::new("setting"),
    Name::new("grant"),
    Name::new("machine"),
    Name::new("project"),
    Name::new("line"),
    Name::new("schedule"),
    Name::new("replica"),
    Name::new("run"),
    Name::new("checkin"),
    Name::new("mcp"),
    Name::new("pack"),
    Name::new("gate"),
];

/// The notion whose tables only the core's own moves write and take out, when `table` is one of them: every notion
/// but Memory, whose tables hold the packs' own rows. `None` for a table of Memory's and for a pack's table.
/// It reads the table's name alone and no row.
pub fn core_only_table(table: &Name) -> Option<&'static Name> {
    CORE_PREFIXES.iter().find(|notion| **notion != crate::memory::MEMORY && table.is_under(notion))
}

/// A settlement claim either groups conflicting claims or answers one open conflict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettlementBookkeeping {
    ConflictOpen,
    ConflictResolved { open_kind: Name },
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
    /// Who reads a row of this kind, for a plain table (need G95). Left out of the stored form
    /// when no rule is declared, so a declaration written before the field keeps its bytes.
    #[serde(default, skip_serializing_if = "ReaderRule::is_undeclared")]
    pub readers: ReaderRule,
    /// Set by a kind whose rows are PERSONAL to the person their place names (a member's mailbox in
    /// a shared vault): the key of the Setting, declared risky by the same pack, whose value in
    /// force lets an Owner's whole-vault export carry ANOTHER member's rows of this kind (the design's
    /// chapter 6, "The releases: a closed list", the Owner's whole export). The exporter's own rows
    /// are always carried. It is read by the export alone: it gives nobody a read, and it does not
    /// change who reads, carries or erases a row. Left out of the stored form when absent, so a
    /// declaration written before the field keeps its bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personal_export_setting: Option<Name>,
    /// Kinds with whose rows a row of THIS kind goes: `erased_with`, declared from the other side, for a kind
    /// whose declaration this pack cannot write (the core's `people.person`: a row about a person or an agent
    /// goes with the erase of that person). A row of this kind goes with the erase or the delete of a row of a
    /// named kind when its key hangs on that row's whole key (`<person id>/charter`) or its lineage names it. It
    /// takes no row of any other kind with it, and gives nobody a read. Left out of the stored form when empty,
    /// so a declaration written before the field keeps its bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub goes_with: Vec<Name>,
    /// Need DOCED-KIND (run J3, need G45): the acts of ANOTHER pack that write rows of this kind through Memory's
    /// doors: an entity's document, its text and its layout as one (`MemoryCalls::edit`, `edit_layout`, `edit_cut`,
    /// `fork_at`, `fork_at_and_edit`, `fork_at_cut`, `import`, `import_layout`, `take_back`, `freeze_cut`), and a record
    /// (`MemoryCalls::put_record`). Each entry is a power (`documents.edit`), or a pack's name for every power under
    /// it (`documents`); the act must have been judged on such a power of the calling pack. Empty (the default):
    /// only the declaring pack writes. It gives nobody a read, and no other move (an entity's facts, a claim, an
    /// edge, a delete, an archive) of another pack. Left out of the stored form when empty, so a declaration
    /// written before the field keeps its bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writer_admission: Vec<Name>,
    /// Need G48: the ONE layout of this kind's documents (marked text, map, movable list or tree). Only an entity
    /// with a document declares one ([`KindDecl::document_layout_fits`]). Left out of the stored form when absent,
    /// so a declaration written before the field keeps its bytes; a declaration that names a layout this build
    /// does not know does not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_layout: Option<crate::layout::DocumentLayout>,
    /// Row document-fork-keeps-the-tree: this kind asks for versions of its laid-out documents to be kept frozen
    /// (`MemoryCalls::freeze_cut`): an exact version marked as kept, never a lock on what is written after it, and no
    /// shield from an erase. Only a kind with a layout asks for it ([`KindDecl::document_layout_fits`]). Left out of
    /// the stored form when false, so a declaration written before the field keeps its bytes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub frozen_versions: bool,
    /// Need G50: the core-only admission of ONE pack as the writer of this kind of the core's: the one installed
    /// pack that fills the port, by its pin, doing the one operation (`crate::conversation`). Only the core's own
    /// declaration sets it (a pack's declaration that does is refused). It gives nobody a read, admits no other
    /// pack, no other kind of the core's, no delete and no erase; erase and receive stay the core's. Left out of
    /// the stored form when absent, so a declaration written before the field keeps its bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keeper_port: Option<KeeperPort>,
    /// How two changes made apart to one row of this kind resolve when two machines meet.
    /// Left out of the stored form when set to the default (`LaterStands`), so declarations
    /// written before the field keep their bytes.
    #[serde(default, skip_serializing_if = "WrittenApart::is_default")]
    pub written_apart: WrittenApart,
    /// The role of this claim kind in settlement. Ordinary kinds keep their original bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settlement_bookkeeping: Option<SettlementBookkeeping>,
}

/// Need G50: the port whose ONE filler writes a kind of the core's, and the one operation it may do there
/// ([`KindDecl::keeper_port`]). Core-only: no pack declares one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeeperPort {
    /// The port the core offers; the pack that fills it is the keeper.
    pub port: Name,
    /// What the keeper may do to a row of the kind (`crate::conversation::OPERATION_CREATE_ONCE`).
    pub operation: Name,
}

impl KindDecl {
    /// A kind with the defaults: it travels, a restore takes the image's rows, the owner's own
    /// archive brings it back live, nothing is erased with it, nothing is indexed, no reader
    /// rule is declared, its rows are personal to nobody and go with no other kind's rows.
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
            readers: ReaderRule::Undeclared,
            personal_export_setting: None,
            goes_with: Vec::new(),
            writer_admission: Vec::new(),
            document_layout: None,
            frozen_versions: false,
            keeper_port: None,
            written_apart: WrittenApart::LaterStands,
            settlement_bookkeeping: None,
        }
    }
    /// This kind with its documents declared of `layout` (need G48).
    pub fn laid_out_as(mut self, layout: crate::layout::DocumentLayout) -> KindDecl {
        self.document_layout = Some(layout);
        self
    }
    /// This kind with frozen versions of its laid-out documents kept (see the field `frozen_versions`).
    pub fn keeping_frozen_versions(mut self) -> KindDecl {
        self.frozen_versions = true;
        self
    }
    /// True when the kind's layout fits its shape: none (and then no frozen version of one asked for), or an entity
    /// whose document is text (a marked text's words are the entity's text document; a map, a list and a tree are its
    /// layout's rows, and the text of their blocks). A pack's declaration that fails this is refused where declarations
    /// are validated.
    pub fn document_layout_fits(&self) -> bool {
        match self.document_layout {
            None => !self.frozen_versions,
            Some(_) => {
                let text = Some(DocumentForm::Text);
                self.shape == Shape::Entity { document: text }
            }
        }
    }
    /// Need DOCED-KIND: true when an act judged on `power` of the pack `pack` writes this kind's rows by
    /// [`KindDecl::writer_admission`]: the power is the pack's own, and an entry names it or the pack.
    pub fn admits_writer(&self, pack: &Name, power: &Name) -> bool {
        power.is_under(pack) && self.writer_admission.iter().any(|admitted| power.is_under(admitted))
    }
    /// This kind with its rows declared as going with the rows of `kinds` (see the field `goes_with`).
    pub fn goes_with(mut self, kinds: &[Name]) -> KindDecl {
        self.goes_with = kinds.to_vec();
        self
    }
    /// This kind with its rows declared personal to the person their place names; `setting` is the
    /// key that lets an Owner's whole-vault export carry another member's rows of it.
    pub fn personal_rows_exported_under(mut self, setting: Name) -> KindDecl {
        self.personal_export_setting = Some(setting);
        self
    }
    /// True when the kind's reader rule fits its shape: only a plain table declares one (need G95). A pack's
    /// declaration that fails this is refused where declarations are validated.
    /// `ReaderRule::SubjectAndOwner` fits NO kind for now: the rule compares the reader with the first stored id
    /// of the row's key, an id the pack chose, and which id a pack puts there is not settled.
    // TRIAL[cw2-m1-memory-2]: `SubjectAndOwner` fits a plain table again once the subject's id is settled (the person's id as the Gate proves it, or a mapping in the Gate).
    /// `ReaderRule::Holders` fits a Memory entity or record (Memory's move writes the holders row beside such a
    /// row) and no plain table: the Gate's view judges a plain table's rows by its own rule (a later run).
    pub fn reader_rule_fits(&self) -> bool {
        match self.readers {
            ReaderRule::Undeclared => true,
            ReaderRule::Holders => matches!(self.shape, Shape::Entity { .. } | Shape::Record),
            ReaderRule::SubjectAndOwner => false,
            ReaderRule::AnyoneInThePlace | ReaderRule::ReadersOfSources => self.shape == Shape::Table,
        }
    }
    /// This kind with a reader rule declared (a plain table's; need G95).
    pub fn read_by(mut self, readers: ReaderRule) -> KindDecl {
        self.readers = readers;
        self
    }
    pub fn stays_on_one_machine(mut self, reason: &str) -> KindDecl {
        self.travel = Travel::StaysOnOneMachine { reason: reason.to_string() };
        self
    }
    pub fn travels(&self) -> bool {
        matches!(self.travel, Travel::Travels)
    }
    /// This kind declared so that two changes made apart both stand until settled.
    pub fn both_stand(mut self) -> KindDecl {
        self.written_apart = WrittenApart::BothStand;
        self
    }
    /// True when the kind's `written_apart` rule fits its shape and travel: `BothStand` fits a
    /// Table, an Entity or a Claim that travels; a Record is already never changed.
    pub fn written_apart_fits(&self) -> bool {
        match self.written_apart {
            WrittenApart::LaterStands => true,
            WrittenApart::BothStand => {
                self.travels()
                    && matches!(self.shape, Shape::Table | Shape::Entity { .. } | Shape::Claim)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::{decode, encode};
    use crate::layout::DocumentLayout;

    fn kind(shape: Shape) -> KindDecl {
        KindDecl::new(Name::new("test.item"), Name::new("test.table"), shape)
    }

    #[test]
    fn written_apart_fits_travelling_table_entity_and_claim_only() {
        for shape in [
            Shape::Table, Shape::Claim, Shape::Record,
            Shape::Entity { document: None },
            Shape::Entity { document: Some(DocumentForm::Text) },
        ] {
            let changes = shape != Shape::Record;
            let both = kind(shape).both_stand();
            assert_eq!(both.written_apart_fits(), changes);
            assert!(!both.stays_on_one_machine("local").written_apart_fits());
        }
        let table = kind(Shape::Table);
        let plain = encode(&table).unwrap();
        let both = encode(&table.both_stand()).unwrap();
        assert_ne!(plain, both);
        assert_eq!(decode::<KindDecl>(&plain).unwrap().written_apart, WrittenApart::LaterStands);
        assert_eq!(decode::<KindDecl>(&both).unwrap().written_apart, WrittenApart::BothStand);
    }

    #[test]
    fn subject_and_owner_reads_back_but_cannot_be_declared_by_a_table() {
        for rule in [ReaderRule::Undeclared, ReaderRule::AnyoneInThePlace, ReaderRule::ReadersOfSources] {
            assert!(kind(Shape::Table).read_by(rule).reader_rule_fits());
        }
        let subject = kind(Shape::Table).read_by(ReaderRule::SubjectAndOwner);
        assert!(!subject.reader_rule_fits());
        let bytes = encode(&subject).unwrap();
        assert_eq!(decode::<KindDecl>(&bytes).unwrap().readers, ReaderRule::SubjectAndOwner);
    }

    #[test]
    fn an_unknown_document_layout_is_refused() {
        let page = kind(Shape::Entity { document: Some(DocumentForm::Text) });
        let mut bytes = encode(&page.laid_out_as(DocumentLayout::Tree)).unwrap();
        let at = bytes.windows(4).position(|w| w == b"Tree").unwrap();
        bytes[at..at + 4].copy_from_slice(b"Tor3");
        assert!(decode::<KindDecl>(&bytes).is_err());
    }
}
