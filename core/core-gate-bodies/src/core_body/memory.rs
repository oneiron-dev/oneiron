//! Memory's verbs (DESIGN.md 3.5; "What a bare node can do", item 5): keep a record, an entity and
//! a claim with their sources; read them back by id, kind, place and time and by the one plain
//! search, seeing only what the reader may see; change a belief by a newer claim; archive and
//! delete; erase after the ask (the first of Memory's two commits); redact.
//!
//! The writer's class is People's answer for the proved actor, never the input's (memory-1). A
//! new row lands at the act's place, which its verb reads from the frame; a move on a row that is
//! there names a row inside that place.

pub use super::memory_edit::{DocumentEditForm, EditChange};
pub use super::memory_read::{DocumentReadForm, Slice};
use super::{answer, args, encode, inside_act_place, kind_decl, read_answer, write_context};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{classes, effects as guarded};
use core_decls::grant::powers;
use core_decls::setting::Loss;
use core_memory::{ClaimId, NewClaim, Stake, claim_key, entity_key};
use core_pack_api::{ActContext, PlaceFrom, Undo, VerbDecl};
use core_rows::memory::Query;
use core_rows::memory::{
    EdgeBody, EntityBody, EntityId, NewEdge, NewRecord, Source, TABLE_EDGE, edge_key, record_key,
};
use core_rows::scope::{Moment, Place, Window};
use core_rows::store::{Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The effect every write of Memory reaches: the vault's remembered content changes.
pub const EFFECT_CONTENT: Name = Name::new("memory.content");

pub const PUT_RECORD: Name = Name::new("memory.put_record");
pub const PUT_ENTITY: Name = Name::new("memory.put_entity");
pub const EDIT_DOCUMENT: Name = Name::new("memory.edit_document");
pub const STATE_CLAIM: Name = Name::new("memory.state_claim");
pub const SUPERSEDE_CLAIM: Name = Name::new("memory.supersede_claim");
pub const WITHDRAW_CLAIM: Name = Name::new("memory.withdraw_claim");
pub const DERIVE_BATCH: Name = Name::new("memory.derive_batch");
pub const REVERT_CLAIM: Name = Name::new("memory.revert_claim");
pub const ARCHIVE_CLAIM_CHECKED: Name = Name::new("memory.archive_claim_checked");

#[path = "memory_commit.rs"]
mod commit;
pub use commit::VAULT_COMMIT;

#[path = "memory_settlement.rs"]
mod settlement;

pub const PUT_EDGE: Name = Name::new("memory.put_edge");
pub const SET_EDGE_WEIGHT: Name = Name::new("memory.set_edge_weight");
pub const READ_ROW: Name = Name::new("memory.read_row");
pub const READ_BY_KIND: Name = Name::new("memory.read_by_kind");
pub const READ_BY_PLACE: Name = Name::new("memory.read_by_place");
pub const READ_BY_TIME: Name = Name::new("memory.read_by_time");
/// The Owner's access log (PERSONBAND-OWNER-READ): the records of the held rows the caller holds, or every record
/// for the vault's Owner ([`owner_access`]).
pub const OWNER_ACCESS: Name = Name::new("memory.owner_access");
const F_OWNER_ACCESS_ASK: Name = Name::new("memory.owner_access_ask");
const F_OWNER_ACCESS_RECORDS: Name = Name::new("memory.owner_access_records");
pub const READ_DOCUMENT: Name = Name::new("memory.read_document");
/// Need G37: a document at a version, saying what waits and what was skipped (`memory.read_document` gives the text
/// alone).
pub const READ_DOCUMENT_AT: Name = Name::new("memory.read_document_at");
pub const SEARCH: Name = Name::new("memory.search");
/// How many vectors the index still owes in the space of the embedder bound to it, and how many stand.
pub const VECTOR_STATUS: Name = Name::new("memory.vector_status");
/// The verbs named like the powers Grant's role table gives for them (a power is a verb's name).
pub const ARCHIVE: Name = powers::ARCHIVE;
pub const RESTORE: Name = Name::new("memory.restore");
pub const DELETE: Name = powers::DELETE;
pub const DELETE_OWN: Name = powers::DELETE_OWN;
pub const ERASE: Name = powers::ERASE;
pub const REDACT: Name = Name::new("memory.redact");
pub const READ_ERASE: Name = Name::new("memory.read_erase");
/// Need TASK-DEL: `memory.delete` and `memory.erase` with the person's pick for the children of an entity whose kind
/// a pack declares with a parent field ([`PickedRow`]); a row of any other kind goes as by those two verbs.
pub const DELETE_PICKED: Name = Name::new("memory.delete_picked");
pub const ERASE_PICKED: Name = Name::new("memory.erase_picked");
/// The Gate's move to open a held row (`ReaderRule::Holders` / `memory.holders`): clears its
/// `readers` field, deletes its `memory.holders` row, updates its kind where a pack has an open
/// pair, inserts its entries into the shared indexes, and preserves the original writer's stamp.
/// Callable by whoever reads the held row today (its holders and the Owner).
pub const OPEN_HELD: Name = Name::new("memory.open_held");
const F_OPEN_HELD_ASK: Name = Name::new("memory.open_held_ask");
const F_OPEN_HELD_DONE: Name = Name::new("memory.open_held_done");

// The names of the forms.
const F_NEW_RECORD: Name = Name::new("memory.new_record");
const F_NEW_ENTITY: Name = Name::new("memory.new_entity");
const F_DOCUMENT_EDIT: Name = Name::new("memory.document_edit");
const F_DOCUMENT_EDITED: Name = Name::new("memory.document_edited");
const F_NEW_CLAIM: Name = Name::new("memory.new_claim");
const F_NEWER_CLAIM: Name = Name::new("memory.newer_claim");
const F_CLAIM_REF: Name = Name::new("memory.claim_ref");
const F_NEW_EDGE: Name = Name::new("memory.new_edge");
const F_EDGE_WEIGHT: Name = Name::new("memory.edge_weight");
const F_ROW_KEY: Name = Name::new("memory.row_key");
const F_PICKED_ROW: Name = Name::new("memory.picked_row");
const F_SEEN_ROW: Name = Name::new("memory.seen_row");
const F_SEEN_ROWS: Name = Name::new("memory.seen_rows");
const F_KIND_SELECTION: Name = Name::new("memory.kind_selection");
const F_TABLE_SELECTION: Name = Name::new("memory.table_selection");
const F_TIME_SELECTION: Name = Name::new("memory.time_selection");
const F_ENTITY_ID: Name = Name::new("memory.entity_id");
const F_DOCUMENT_TEXT: Name = Name::new("memory.document_text");
const F_DOCUMENT_AT: Name = Name::new("memory.document_at");
const F_DOCUMENT_SEEN: Name = Name::new("memory.document_seen");
const F_SEARCH_QUERY: Name = Name::new("memory.search_query");
const F_SEARCH_HITS: Name = Name::new("memory.search_hits");
const F_NOTHING: Name = Name::new("memory.nothing");
const F_VECTOR_COUNTS: Name = Name::new("memory.vector_counts");
const F_REDACTION: Name = Name::new("memory.redaction");
const F_ERASE_STATEMENT: Name = Name::new("memory.erase_statement");
const F_ERASE_REPORT: Name = Name::new("memory.erase_report");

pub(crate) fn verbs() -> Vec<CoreVerb> {
    vec![
        CoreVerb {
            decl: put_record_decl(),
            run: put_record,
        },
        CoreVerb {
            decl: put_entity_decl(),
            run: put_entity,
        },
        CoreVerb {
            decl: edit_document_decl(),
            run: edit_document,
        },
        CoreVerb {
            decl: state_claim_decl(),
            run: state_claim,
        },
        CoreVerb {
            decl: supersede_claim_decl(),
            run: supersede_claim,
        },
        CoreVerb {
            decl: withdraw_claim_decl(),
            run: withdraw_claim,
        },
        settlement::derive_verb(),
        settlement::revert_verb(),
        settlement::archive_verb(),
        CoreVerb {
            decl: put_edge_decl(),
            run: put_edge,
        },
        CoreVerb {
            decl: set_edge_weight_decl(),
            run: set_edge_weight,
        },
        CoreVerb {
            decl: read_row_decl(),
            run: read_row,
        },
        CoreVerb {
            decl: read_by_kind_decl(),
            run: read_by_kind,
        },
        CoreVerb {
            decl: read_by_place_decl(),
            run: read_by_place,
        },
        CoreVerb {
            decl: read_by_time_decl(),
            run: read_by_time,
        },
        CoreVerb {
            decl: read_document_decl(),
            run: read_document,
        },
        CoreVerb {
            decl: read_document_at_decl(),
            run: read_document_at,
        },
        CoreVerb {
            decl: search_decl(),
            run: search,
        },
        CoreVerb {
            decl: vector_status_decl(),
            run: |_, view, _, _| Ok(vector_status(view, None)),
        },
        CoreVerb {
            decl: archive_decl(),
            run: archive,
        },
        CoreVerb {
            decl: restore_decl(),
            run: restore,
        },
        CoreVerb {
            decl: delete_decl(),
            run: delete,
        },
        CoreVerb {
            decl: delete_own_decl(),
            run: delete_own,
        },
        CoreVerb {
            decl: erase_decl(),
            run: erase,
        },
        CoreVerb {
            decl: delete_picked_decl(),
            run: delete_picked,
        },
        CoreVerb {
            decl: erase_picked_decl(),
            run: erase_picked,
        },
        CoreVerb {
            decl: redact_decl(),
            run: redact,
        },
        CoreVerb {
            decl: read_erase_decl(),
            run: read_erase,
        },
        CoreVerb {
            decl: owner_access_decl(),
            run: owner_access,
        },
        CoreVerb {
            decl: open_held_decl(),
            run: open_held,
        },
        commit::verb(),
    ]
}

fn owner_access_decl() -> VerbDecl {
    read(OWNER_ACCESS, F_OWNER_ACCESS_ASK, F_OWNER_ACCESS_RECORDS)
}

/// Optional entity-field filter for `memory.open_held`: open only when `EntityBody.fields[field]`
/// equals one of `values`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldMatch {
    pub field: String,
    pub values: Vec<String>,
}

/// Input for `memory.open_held`: the Gate's own move that opens a held row into a shared row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenHeldArgs {
    pub key: RowKey,
    /// When the row's current kind declares `ReaderRule::Holders`, the open kind in the same
    /// table, shape, and pack that it becomes (e.g. `notes.private_note` -> `notes.note`).
    #[serde(default)]
    pub open_kind: Option<Name>,
    /// Optional `EntityBody.fields` key to drop when its value is `"writer_only"`, so a note
    /// locked at birth follows its kind's level.
    #[serde(default)]
    pub clear_writer_only_field: Option<String>,
    /// Optional guard: open only when the row's lineage carries this `Source` (e.g. `Imported`);
    /// otherwise leave untouched (`opened: false`).
    #[serde(default)]
    pub only_if_source: Option<Source>,
    /// Optional guard: for an entity row, open only when `EntityBody.fields[field]` is in
    /// `values`; otherwise leave untouched (`opened: false`).
    #[serde(default)]
    pub only_if_field_in: Option<FieldMatch>,
}

/// Output of `memory.open_held`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenHeldDone {
    pub key: RowKey,
    /// True when this call opened the row; false when it was already open or skipped by a guard.
    pub opened: bool,
}

pub fn open_held_decl() -> VerbDecl {
    write(
        OPEN_HELD,
        F_OPEN_HELD_ASK,
        F_OPEN_HELD_DONE,
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        powers::SHARE_OWN,
    )
}

fn open_held(
    _cx: &ActContext,
    _view: &dyn View,
    _input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    Err(crate::core_body::part_b::needs_handle(
        &OPEN_HELD,
        "a whole view and the Gate's own commit move for opening a held row",
        "core_gate::commit::open_held",
    ))
}

/// `memory.owner_access` (PERSONBAND-OWNER-READ: "they can see the access log if they want to"): the records of the
/// Owner's access (`core_rows::memory::OwnerAccess`: row, act, time, call) of one row (`Some(row)`) or of every row
/// (`None`), in key order. A record is given where the act's actor or the one it acts for is a named person holder of
/// its row (the holder, a body in the holder's act, an agent acting for the holder), and every record where the
/// Gate's call-bound Owner-access decision (`CoreFacts::owner_access`) is open (the vault's Owner directly, a
/// direct Owner Grant naming `setting.key.memory.owner_open.owner_access`, or `memory.owner_open.owner_access` set
/// `true`). Any other caller is given an empty list: the same bytes as where no held row and no record exist, so the
/// log tells no one else that a held row exists. It pushes no notice and can NOT give a row's words: a record holds
/// none.
fn owner_access(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let row: Option<RowKey> = args(&owner_access_decl(), cx, input)?;
    let holds = |row: &RowKey| {
        core_memory::holders_of(view, row).is_some_and(|holders| {
            [cx.actor.id, cx.for_whom.id]
                .into_iter()
                .any(|person| holders.names_person(person))
        })
    };
    let records: Vec<core_rows::memory::OwnerAccess> =
        core_memory::owner_access_of(view, row.as_ref())
            .into_iter()
            .filter(|record| holds(&record.row) || facts.grant_basis().is_granted())
            .collect();
    Ok(read_answer(&records))
}

// ---------------------------------------------------------------------------------------------
// The declarations
// ---------------------------------------------------------------------------------------------

/// A write of remembered content at the place its frame names, under a power of Grant's table.
fn write(name: Name, input: Name, output: Name, class: Name, undo: Undo, power: Name) -> VerbDecl {
    VerbDecl {
        place: PlaceFrom::Input,
        power,
        ..VerbDecl::write(name, input, output, class, undo, &[EFFECT_CONTENT])
    }
}

/// A read under the power to read, at the call's place.
fn read(name: Name, input: Name, output: Name) -> VerbDecl {
    VerbDecl {
        power: powers::READ,
        ..VerbDecl::read(name, input, output)
    }
}

fn put_record_decl() -> VerbDecl {
    write(
        PUT_RECORD,
        F_NEW_RECORD,
        F_ROW_KEY,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: DELETE_OWN },
        powers::WORK,
    )
}
fn put_entity_decl() -> VerbDecl {
    // TRIAL[verbs-a-5]: an entity's fields are rewritten in place with no history (Memory's notes), so the put of an entity cannot say how it is undone.
    write(
        PUT_ENTITY,
        F_NEW_ENTITY,
        F_ROW_KEY,
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        powers::WORK,
    )
}
fn edit_document_decl() -> VerbDecl {
    write(
        EDIT_DOCUMENT,
        F_DOCUMENT_EDIT,
        F_DOCUMENT_EDITED,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: EDIT_DOCUMENT,
        },
        powers::WORK,
    )
}
fn state_claim_decl() -> VerbDecl {
    write(
        STATE_CLAIM,
        F_NEW_CLAIM,
        F_ROW_KEY,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: WITHDRAW_CLAIM,
        },
        powers::WORK,
    )
}
fn supersede_claim_decl() -> VerbDecl {
    write(
        SUPERSEDE_CLAIM,
        F_NEWER_CLAIM,
        F_ROW_KEY,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: SUPERSEDE_CLAIM,
        },
        powers::WORK,
    )
}
fn withdraw_claim_decl() -> VerbDecl {
    write(
        WITHDRAW_CLAIM,
        F_CLAIM_REF,
        F_ROW_KEY,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: STATE_CLAIM },
        powers::WORK,
    )
}
fn put_edge_decl() -> VerbDecl {
    write(
        PUT_EDGE,
        F_NEW_EDGE,
        F_ROW_KEY,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: DELETE_OWN },
        powers::WORK,
    )
}
fn set_edge_weight_decl() -> VerbDecl {
    write(
        SET_EDGE_WEIGHT,
        F_EDGE_WEIGHT,
        F_ROW_KEY,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: SET_EDGE_WEIGHT,
        },
        powers::WORK,
    )
}
fn read_row_decl() -> VerbDecl {
    read(READ_ROW, F_ROW_KEY, F_SEEN_ROW)
}
fn read_by_kind_decl() -> VerbDecl {
    read(READ_BY_KIND, F_KIND_SELECTION, F_SEEN_ROWS)
}
fn read_by_place_decl() -> VerbDecl {
    VerbDecl {
        place: PlaceFrom::Input,
        ..read(READ_BY_PLACE, F_TABLE_SELECTION, F_SEEN_ROWS)
    }
}
fn read_by_time_decl() -> VerbDecl {
    read(READ_BY_TIME, F_TIME_SELECTION, F_SEEN_ROWS)
}
fn read_document_decl() -> VerbDecl {
    read(READ_DOCUMENT, F_ENTITY_ID, F_DOCUMENT_TEXT)
}

fn read_document_at_decl() -> VerbDecl {
    read(READ_DOCUMENT_AT, F_DOCUMENT_AT, F_DOCUMENT_SEEN)
}
// CHOICE[C71]: the one plain search narrows before any cut, count or score (Memory's `plain_search`); a pack ranks only what it is handed.
// OPEN[S1-Q2]: under answer B the indexes and this search leave the core, and this verb becomes a pack's.
fn search_decl() -> VerbDecl {
    read(SEARCH, F_SEARCH_QUERY, F_SEARCH_HITS)
}
fn vector_status_decl() -> VerbDecl {
    read(VECTOR_STATUS, F_NOTHING, F_VECTOR_COUNTS)
}
fn archive_decl() -> VerbDecl {
    write(
        ARCHIVE,
        F_ROW_KEY,
        F_ROW_KEY,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: RESTORE },
        powers::ARCHIVE,
    )
}
fn restore_decl() -> VerbDecl {
    write(
        RESTORE,
        F_ROW_KEY,
        F_ROW_KEY,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: ARCHIVE },
        powers::ARCHIVE,
    )
}
/// A delete, an erase and a redaction reach the loss of data with no copy.
fn losing(decl: VerbDecl) -> VerbDecl {
    VerbDecl {
        losses: vec![Loss::DataWithNoCopy],
        ..decl
    }
}
fn delete_decl() -> VerbDecl {
    // TRIAL[verbs-a-6]: a delete is "backup-only, 90 days" (ARCH-0082); the way back is a restore of a backup, which is no verb, so `ByVerbWithin` cannot name it and the delete says it is one-way.
    losing(write(
        DELETE,
        F_ROW_KEY,
        F_ROW_KEY,
        classes::DELETE_ITEMS,
        Undo::OneWay,
        powers::DELETE,
    ))
}
fn delete_own_decl() -> VerbDecl {
    losing(write(
        DELETE_OWN,
        F_ROW_KEY,
        F_ROW_KEY,
        classes::DELETE_ITEMS,
        Undo::OneWay,
        powers::DELETE_OWN,
    ))
}
fn erase_decl() -> VerbDecl {
    let d = losing(write(
        ERASE,
        F_ROW_KEY,
        F_ERASE_STATEMENT,
        classes::ERASE,
        Undo::OneWay,
        powers::ERASE,
    ));
    VerbDecl {
        effects: vec![EFFECT_CONTENT, guarded::ERASE],
        ..d
    }
}
fn delete_picked_decl() -> VerbDecl {
    VerbDecl {
        name: DELETE_PICKED,
        input: F_PICKED_ROW,
        ..delete_decl()
    }
}
fn erase_picked_decl() -> VerbDecl {
    VerbDecl {
        name: ERASE_PICKED,
        input: F_PICKED_ROW,
        ..erase_decl()
    }
}
fn redact_decl() -> VerbDecl {
    // TRIAL[verbs-a-7]: Check-in's act table has no class for a redaction and Grant's role table no power; built as a deletion of items (the old words go for good).
    losing(write(
        REDACT,
        F_REDACTION,
        F_ROW_KEY,
        classes::DELETE_ITEMS,
        Undo::OneWay,
        powers::DELETE,
    ))
}

/// How far an erase has come: read by whoever may erase, since the case names every row it reached.
fn read_erase_decl() -> VerbDecl {
    VerbDecl {
        power: powers::ERASE,
        ..VerbDecl::read(READ_ERASE, F_ROW_KEY, F_ERASE_REPORT)
    }
}

// ---------------------------------------------------------------------------------------------
// The forms
// ---------------------------------------------------------------------------------------------

/// A record to keep. Its place is the act's; its id comes from its kind and its origin (the act's
/// id when the origin is empty), never from its content. When the vault learned it is no field: the
/// stamp of the write says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutRecordInput {
    pub kind: Name,
    pub text: String,
    pub fields: BTreeMap<String, String>,
    pub source: Source,
    pub level: u8,
    pub written_from: Vec<RowKey>,
    pub origin: Vec<u8>,
    /// When what it tells of happened, where the caller knows. Last, and no byte where it is left
    /// out: the arguments of a caller from before the field are this form's own.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "core_gate_read::opening::read_trailing_option"
    )]
    pub occurred: Option<Moment>,
}

/// An entity to put, or whose own small facts to rewrite. Its id is made from its kind and origin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutEntityInput {
    pub kind: Name,
    pub origin: Vec<u8>,
    pub label: String,
    pub fields: BTreeMap<String, String>,
    pub level: u8,
    pub written_from: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditDocumentInput {
    pub entity: EntityId,
    pub offset: usize,
    pub remove: usize,
    pub insert: String,
    pub source: Source,
    pub written_from: Vec<RowKey>,
}

/// A claim to state at the act's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateClaimInput {
    pub kind: Name,
    pub subject: EntityId,
    pub predicate: Name,
    pub value: String,
    pub holds: Window,
    pub source: Source,
    // TRIAL[verbs-a-8]: "which claims are critical is the kind's or the Setting's to say"; neither holds it, so the stake is the input's, which the writer fills itself.
    pub stake: Stake,
    pub level: u8,
    pub written_from: Vec<RowKey>,
    pub origin: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupersedeClaimInput {
    pub old: ClaimId,
    pub claim: StateClaimInput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimRef {
    pub subject: EntityId,
    pub id: ClaimId,
}

/// An edge to put between two entities at the act's place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PutEdgeInput {
    pub from: EntityId,
    pub to: EntityId,
    pub relation: Name,
    /// Edge weight; defaults to `1.0` when omitted.
    #[serde(default)]
    pub weight: Option<f32>,
    pub level: u8,
    pub written_from: Vec<RowKey>,
}

/// A new weight for an existing edge row in place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetEdgeWeightInput {
    pub key: RowKey,
    pub weight: f32,
}

/// A row the reader may see. Its `row` names no readers ([`served_to_the_caller`]): the answer is built from what the
/// read returned, after the view recorded what it served, so the view's record keeps the field and the answer does not.
/// From `memory.read_row` an entity's `text_version` names the head of its document as it reads for the reader now
/// ([`served_with_current_text`], task tk1); the lists by kind, place and time serve the row as it was put.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenRow {
    pub key: RowKey,
    #[serde(with = "core_rows::store::row_positional")]
    pub row: Row,
    /// Exact `Row::version()` pin of the stored row, before its readers are removed
    /// (matching `SourceAt.version` / `Served.version`).
    #[serde(default)]
    pub version: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindSelection {
    pub kind: Name,
    /// 0: no cut.
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableSelection {
    pub table: Name,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeSelection {
    pub table: Name,
    pub written: Window,
    pub limit: u32,
}

/// Need G37: the input of `memory.read_document_at`: which document (the head of an entity, or a fork of it) and at
/// which version (`None`: as its line stands).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentAt {
    pub document: core_rows::document::DocumentId,
    pub at: Option<core_rows::document::Version>,
}

/// Need G37: what `memory.read_document_at` answers: the text, the version read (a pin to read it at again), and the
/// operations the text leaves out: those that wait for a cause not here or not given (`waiting`) and those it could
/// not place (`skipped`). Never a place, a writer or a source of an operation.
/// `pin`: the version read as ONE id to cite and to read at again, where it has one head (`None`: several heads, or
/// none; `version` holds them). `chars` and `bytes`: the length of the whole text at that version, in characters and
/// in bytes of UTF-8 (row hole-doc-replace: a seat checks an edit without reading the text back).
/// `offset`: the character `text` starts at (0 for the whole text); `next_offset`: the character after it, while text
/// is left after it, `None` at the end (row hole-doc-read-inline: a read takes a slice, [`DocumentReadForm`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentSeen {
    pub text: String,
    pub version: core_rows::document::Version,
    pub waiting: Vec<core_rows::document::OpId>,
    pub skipped: Vec<core_rows::document::OpId>,
    pub pin: Option<core_rows::document::OpId>,
    pub chars: u64,
    pub bytes: u64,
    pub offset: u64,
    pub next_offset: Option<u64>,
}

/// What `memory.edit_document` answers: the entity's row, and the version its document stands at with the edit
/// written (`None`: its line does not read), as ONE pin where it has one head, with the length of the whole text at
/// that version in characters and in bytes of UTF-8 (`None` with the version). The row's key comes first, so the
/// answer still reads as a `RowKey`.
/// Row hole-edit-reply-around (ja-ocr read its whole plan back after every edit to see that it took): `around`, the
/// new head's text around the edit (`None` with the version); `base`, the pin the edit was made on (the caller's `at`,
/// else the text it last read, else the head as it stood); `stale`, true when that base was not the head when the edit
/// arrived (the edit was carried to the head by its characters, and what was written since its base stands).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentEdited {
    pub key: RowKey,
    pub pin: Option<core_rows::document::OpId>,
    pub version: Option<core_rows::document::Version>,
    pub chars: Option<u64>,
    pub bytes: Option<u64>,
    pub around: Option<Around>,
    pub base: Option<core_rows::document::OpId>,
    pub stale: bool,
}

/// The new head's text around an edit: the edited span `from..to` in characters of the new head, and up to 200
/// characters of the head before it (`before`) and after it (`after`); for a whole replace the span is the whole text,
/// `before` its first 200 characters and `after` its last 200.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Around {
    pub from: u64,
    pub to: u64,
    pub before: String,
    pub after: String,
}

/// The length of a text: its characters and its bytes of UTF-8.
fn lengths(text: &str) -> (u64, u64) {
    (text.chars().count() as u64, text.len() as u64)
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchQuery {
    pub words: Option<String>,
    /// The caller's own vector, of the unnamed space. With none, the words are asked by their meaning too where an
    /// embedder is bound ([`search_by_meaning`]).
    pub vector: Option<Vec<f32>>,
    pub tables: Vec<Name>,
    /// 0: no cut.
    pub limit: u32,
    /// Only rows inside one of these places; empty: wherever the caller reads. It narrows and never widens
    /// ([`Query::inside`]): a place the caller may not read answers as one that holds nothing. It is the last field and
    /// is written only where it names a place, so a question from before it is the same bytes and names none.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "core_pack_api::room_binding::read_tail"
    )]
    pub inside: Vec<Place>,
}

/// A row a search found; its `row` names no readers ([`served_to_the_caller`]), and an entity's `text_version` names
/// the head of its document as it reads for the reader now, as `memory.read_row` serves it
/// ([`served_with_current_text`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub key: RowKey,
    pub score: f32,
    #[serde(with = "core_rows::store::row_positional")]
    pub row: Row,
}

/// The answer of `memory.vector_status` while an embedder is bound, over the rows the caller reads (`None`: none is
/// bound, so that nothing counted can be taken for a filled index). A measurement waits for `owed` to be 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VectorCounts {
    /// The space of the bound embedder: every vector it makes is of it.
    pub space: Id,
    /// The indexed rows that have no vector of the space yet.
    pub owed: u64,
    /// The vectors of the space that stand.
    pub standing: u64,
}

/// An erase as it is reported: its stage, and complete only when every machine that held the
/// bytes has confirmed, or the case was closed naming those that never did (DESIGN.md "What a bare
/// node can do", item 5; ME-6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EraseReport {
    pub stage: core_memory::PresenceState,
    pub complete_in_vault: bool,
    pub case: core_memory::EraseCase,
}

/// The output of `memory.erase`: Memory's statement of every row the erase reached on this machine (the asked row
/// first, then its parts, what was derived from it and the rows its kind declares as erased with it), and the large
/// bytes those rows used, as hashes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Erased {
    pub statement: core_memory::EraseStatement,
    pub large_bytes: Vec<core_rows::store::BlobHash>,
}

/// The input of `memory.delete_picked` and `memory.erase_picked` (need TASK-DEL): the row, and the person's pick for
/// its children. A leaf goes whatever the pick; a parent asked with no pick is refused `memory.children_need_a_pick`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickedRow {
    pub key: RowKey,
    pub pick: Option<core_memory::ChildPick>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Redaction {
    pub key: RowKey,
    pub text: String,
}

// ---------------------------------------------------------------------------------------------
// The bodies
// ---------------------------------------------------------------------------------------------

/// What makes a row one of its own: the origin the input gives, or the act's id.
fn origin_or_act(origin: Vec<u8>, cx: &ActContext) -> Vec<u8> {
    if origin.is_empty() {
        cx.act.to_stored().to_vec()
    } else {
        origin
    }
}

/// Refuses a delete or an erase ASKED for a row of a core notion other than Memory (a Grant, a Setting, a person's
/// key, a row of the catalogue): its table sits under one of the notions' names (`core_pack::CORE_PREFIXES`), which
/// no pack may take. Each notion takes its own rows out by its own verbs and its own judgement; Memory's move would
/// take one by its key alone, since the register in force holds every notion's kinds. Answered before the view is
/// read, with the word of a row that is not there. A row of Memory's and a row of a pack's table pass on to Memory.
fn not_another_notions(key: &RowKey) -> Result<(), Refusal> {
    let another_notions = !key.table.is_under(&core_rows::memory::MEMORY)
        && core_pack::CORE_PREFIXES
            .iter()
            .any(|notion| key.table.is_under(notion));
    if another_notions {
        Err(Refusal::new(core_memory::words::NO_SUCH_ROW, "no such row"))
    } else {
        Ok(())
    }
}

/// The packs' need COMP-CC3: a row of a PACK'S OWN TABLE is that pack's to remove and to archive, by its own verbs
/// and under their powers: a pack's rule, relation or decision is not taken out of force by whoever holds the
/// core's power to delete, to delete one's own or to archive (the Member role holds the last two). The core's
/// verbs (and the restore of an archived row) leave such a row alone, and the word's line names the pack. NOT refused: the pack's OWN act (its
/// job, its entry: `ActContext::is_own_act_of`) calling the core's verb for a row of its own table; a row in
/// Memory's own content tables, of whatever kind (a person's content is theirs to delete and to archive, as
/// before); and an erase, a redaction and its restore, which reach every row. That is meant: a person's words leave
/// a pack's row as they leave any row. The pack's rule row is the pack's to write; its words are not the pack's
/// to keep. A claim of a pack's Claim kind is the exception: it is taken out only by that pack ([`not_a_packs_claim_kind`]).
fn not_a_packs_own(
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    key: &RowKey,
    row: &Row,
    verb: &Name,
) -> Result<(), Refusal> {
    if key.table == core_rows::memory::TABLE_CLAIM {
        return not_a_packs_claim_kind(cx, facts, &row.kind, verb);
    }
    match facts.tables.kinds.owner_of(&row.kind) {
        Some(pack)
            if *pack != core_pack::CORE
                && !key.table.is_under(&core_rows::memory::MEMORY)
                && !cx.is_own_act_of(pack) =>
        {
            Err(Refusal::new(
                super::words::ROW_OF_A_PACKS_KIND,
                format!(
                    "the row is of the kind {}, in a table of the pack {pack}: its rows are removed and archived by that pack's own verbs, not by {verb}",
                    row.kind
                ),
            ))
        }
        _ => Ok(()),
    }
}

/// Need CLAIM-KIND-DOOR of the fan-out: a Claim of a kind a PACK declares is that pack's to state, supersede and
/// withdraw, by its own acts (`ActContext::is_own_act_of`), by its body through the Memory door, which takes only
/// the pack's own kinds, and by its body's call of these verbs (`CoreFacts::called_by`); archived and deleted the
/// same way (`memory.archive`, `memory.restore`, `memory.delete`, `memory.delete_own`). The core's generic claim
/// verbs leave such a kind alone to every other caller, whoever holds the power to write,
/// the Owner included: the pack's claim head may decide something (an ask stopped, a piece of evidence), and a claim
/// stated through the core's verb is no act of that pack's. A claim of the core's own kind passes on to Memory.
fn not_a_packs_claim_kind(
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    kind: &Name,
    verb: &Name,
) -> Result<(), Refusal> {
    match facts.tables.kinds.owner_of(kind) {
        Some(pack)
            if *pack != core_pack::CORE
                && !cx.is_own_act_of(pack)
                && facts.called_by != Some(pack) =>
        {
            Err(Refusal::new(
                super::words::ROW_OF_A_PACKS_KIND,
                format!(
                    "the claim kind {kind} is declared by the pack {pack}: its claims are stated, superseded and withdrawn by that pack's own verbs, not by {verb}"
                ),
            ))
        }
        _ => Ok(()),
    }
}

/// An edge of a kind a pack declares belongs to that pack: the core's `memory.set_edge_weight`
/// leaves a pack-owned edge kind alone to every other caller, matching [`not_a_packs_claim_kind`].
fn not_a_packs_edge_kind(
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    kind: &Name,
    verb: &Name,
) -> Result<(), Refusal> {
    match facts.tables.kinds.owner_of(kind) {
        Some(pack)
            if *pack != core_pack::CORE
                && !cx.is_own_act_of(pack)
                && facts.called_by != Some(pack) =>
        {
            Err(Refusal::new(
                super::words::ROW_OF_A_PACKS_KIND,
                format!(
                    "the edge kind {kind} is declared by the pack {pack}: its edges are changed by that pack's own verbs, not by {verb}"
                ),
            ))
        }
        _ => Ok(()),
    }
}

/// The row a write of Memory's names: read through the act's own reader by the judge of every read
/// (`core_memory::write_target`), and inside the act's place. A row the caller is not shown answers the word of a
/// row that is not there, and nothing is written.
fn row_inside(view: &dyn View, cx: &ActContext, key: &RowKey) -> Result<Row, Refusal> {
    target_inside(view, cx, key, false)
}

/// The value a write of Memory's judges its target by: THE ACT'S CALLER alone, as the act's view judges the row
/// for a read (`View::callers_value`, the judge of a pack's body's reads, reader by reader), or the act's scope
/// where the view judges no caller (a bench). So an inner act a pack's body called judges the person it acts for,
/// not that person met with the pack's own Grant (which reaches no row of its own kinds unless it holds the read
/// power), and the Owner is judged over the row's own world. It can NOT widen what the caller is shown: the
/// powers of every holder on the way are the Gate's, judged before the body.
fn callers_value(view: &dyn View, cx: &ActContext, key: &RowKey) -> core_rows::scope::ScopeValue {
    view.callers_value(key).unwrap_or_else(|| cx.scope.clone())
}

/// True when the act's caller ([`callers_value`]) is shown the row at `key` for a write (`core_memory::write_target`;
/// with `ignoring_archive`, an archived row its reader would be shown but for its archive passes too): THE one test
/// every write of Memory's asks of a row it hangs on, scans or takes beside its target.
fn shown_for_write(view: &dyn View, cx: &ActContext, key: &RowKey, ignoring_archive: bool) -> bool {
    core_memory::write_target(view, &callers_value(view, cx, key), key, ignoring_archive).is_ok()
}

/// A write that HANGS ON other rows (a claim on its subject, a row on its `written_from` sources) reads each of them
/// first through the act's caller by the judge of every read: a subject the caller is not shown answers the word of
/// a row that is not there (`memory.no_such_row`), and a source it is not shown, or one not there, the word the Memory
/// door gives a body for it (`memory.source_not_shown`), so neither answer tells a hidden row from an absent one. A
/// subject not there is left to Memory's own rule. It can NOT open a row: it judges, and writes nothing.
fn hangs_on_shown(
    view: &dyn View,
    cx: &ActContext,
    subject: Option<EntityId>,
    written_from: &[RowKey],
) -> Result<(), Refusal> {
    if let Some(key) = subject
        .map(entity_key)
        .filter(|key| view.get(key).is_some())
    {
        core_memory::write_target(view, &callers_value(view, cx, &key), &key, true)?;
    }
    let shown = |key: &RowKey| view.get(key).is_some() && shown_for_write(view, cx, key, true);
    match written_from
        .iter()
        .find(|key| core_memory::shapes::is_content_table(&key.table) && !shown(key))
    {
        Some(_) => Err(Refusal::new(
            core_memory::words::SOURCE_NOT_SHOWN,
            "a row named as a source is not a row this caller is shown",
        )),
        None => Ok(()),
    }
}

/// The act's view with every claim its caller is not shown left out of a scan of Memory's claim table: what a claim
/// verb of the core hands Memory's claim move, which reads the person's own word on the subject there
/// (`persons_word`), so B's claim is neither held nor approved by a claim of A's that B is not shown. Every other
/// read passes as it stands. It can NOT give a row the act's view does not.
struct ClaimsShownToCaller<'a> {
    view: &'a dyn View,
    cx: &'a ActContext,
}

impl View for ClaimsShownToCaller<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.view.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let shown = |key: &[u8]| {
            shown_for_write(
                self.view,
                self.cx,
                &RowKey::new(table.clone(), key.to_vec()),
                false,
            )
        };
        self.view
            .scan(table, prefix)
            .into_iter()
            .filter(|(key, _)| *table != core_rows::memory::TABLE_CLAIM || shown(key))
            .collect()
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    // Reindex only the rows waiting on this claim. Falling back to a scan hands
    // every unrelated lineage to the act, recording it as a use. Claim scans
    // still need the caller check above; lineage has no additional filter here.
    fn indexed(
        &self,
        index: &core_rows::store::RowIndex,
        under: &[u8],
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if index.table != core_memory::shapes::TABLE_LINEAGE {
            return None;
        }
        self.view.indexed(index, under)
    }
    fn ahead(&self, keys: &[RowKey]) {
        self.view.ahead(keys)
    }
    fn callers_value(&self, key: &RowKey) -> Option<core_rows::scope::ScopeValue> {
        self.view.callers_value(key)
    }
    fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
        self.view.kind_of(kind)
    }
    fn document_admitted(&self, entity: EntityId) -> bool {
        self.view.document_admitted(entity)
    }
    fn document_admitted_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        entity: EntityId,
    ) -> Option<bool> {
        self.view.document_admitted_over(staged, entity)
    }
    fn row_admitted_for_all_holders(&self, key: &RowKey) -> Option<bool> {
        self.view.row_admitted_for_all_holders(key)
    }
    fn row_admitted_for_all_holders_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        key: &RowKey,
    ) -> Option<bool> {
        self.view.row_admitted_for_all_holders_over(staged, key)
    }
    fn probe_search_index_get(&self, key: &RowKey) -> Option<Row> {
        core_rows::store::is_search_index_table(&key.table)
            .then(|| self.view.probe_search_index_get(key))
            .flatten()
    }
    fn probe_search_index_get_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        key: &RowKey,
    ) -> Option<Option<Row>> {
        if !core_rows::store::is_search_index_table(&key.table) {
            return Some(None);
        }
        self.view.probe_search_index_get_over(staged, key)
    }
    fn probe_search_index_scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if !core_rows::store::is_search_index_table(table) {
            return Vec::new();
        }
        self.view.probe_search_index_scan(table, prefix)
    }
    fn probe_search_index_scan_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        table: &Name,
        prefix: &[u8],
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if !core_rows::store::is_search_index_table(table) {
            return Some(Vec::new());
        }
        self.view
            .probe_search_index_scan_over(staged, table, prefix)
    }
    fn probe_search_index_scan_in_time(
        &self,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> bool {
        if !core_rows::store::is_search_index_table(table) {
            return true;
        }
        self.view
            .probe_search_index_scan_in_time(table, prefix, each)
    }
    fn probe_search_index_scan_in_time_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> Option<bool> {
        if !core_rows::store::is_search_index_table(table) {
            return Some(true);
        }
        self.view
            .probe_search_index_scan_in_time_over(staged, table, prefix, each)
    }
    fn probe_search_index_scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        if !core_rows::store::is_search_index_table(table) || limit == 0 {
            return Vec::new();
        }
        self.view
            .probe_search_index_scan_range(table, from, to, limit)
    }
    fn probe_search_index_scan_range_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if !core_rows::store::is_search_index_table(table) {
            return Some(Vec::new());
        }
        self.view
            .probe_search_index_scan_range_over(staged, table, from, to, limit)
    }
}

/// [`row_inside`]; with `ignoring_archive`, an archived row its reader would be shown but for its archive passes too
/// (a restore, a put over an archived entity).
fn target_inside(
    view: &dyn View,
    cx: &ActContext,
    key: &RowKey,
    ignoring_archive: bool,
) -> Result<Row, Refusal> {
    let row =
        core_memory::write_target(view, &callers_value(view, cx, key), key, ignoring_archive)?;
    inside_act_place(cx, &row.place)?;
    Ok(row)
}

fn new_claim(a: StateClaimInput, cx: &ActContext) -> NewClaim {
    NewClaim {
        subject: a.subject,
        predicate: a.predicate,
        value: a.value,
        holds: a.holds,
        place: cx.place,
        source: a.source,
        stake: a.stake,
        level: a.level,
        written_from: a.written_from,
        origin: origin_or_act(a.origin, cx),
    }
}

fn seen(rows: Vec<core_rows::memory::Seen>) -> Vec<SeenRow> {
    rows.into_iter()
        .map(|s| {
            let version = s.row.version();
            SeenRow {
                key: s.key,
                row: served_to_the_caller(s.row),
                version,
            }
        })
        .collect()
}

/// A row as an answer of Memory's serves it to its caller (the served floor, run 1): without its readers (the ids of
/// named persons, a roster's id), for every caller, the Owner included, until the commit's judge (run 2) says who may
/// see them. The view keeps the field inside: it recorded the row as served before this copy, and the floor reads
/// that record, never an answer. It reaches nothing but the row it is handed.
fn served_to_the_caller(row: Row) -> Row {
    row.with_readers(None)
}

/// Task tk1: an entity row as `memory.read_row` and `memory.search` serve it ([`served_to_the_caller`]), with
/// `EntityBody::text_version` the version the head of its document reads at for THIS reader now: what
/// `memory.read_document_at` with no `at` answers as `version`, read through the same view and scope. An edit writes
/// operations and leaves the entity row as it was put, so the stored field names the text the row was put with (the
/// text put whole that stands, `core_memory::text_ops`), not the head. Only the served copy changes: the stored row,
/// its version and what a replica sends keep the stored name, and a pin a caller cites still reads that text through
/// `memory.read_document_at` with `at`.
/// `None` where that read gives the reader no settled head: the document is not given whole (one edit the reader is
/// not shown withholds it), an operation of it waits for a cause or could not be placed, or it has no operation. Never
/// the stored name in its place. A row that is not an entity keyed by its id, and an entity body that does not read
/// as this build's one form of it, are served as stored.
fn served_with_current_text(cx: &ActContext, view: &dyn View, key: &RowKey, row: Row) -> Row {
    served_to_the_caller(with_current_text_cached(cx, view, key, row, None))
}

/// Panic-safe RAII guard for `view.weighs(true)` / `view.weighs(false)` so weighing is enabled BEFORE scanning
/// `TABLE_DOCUMENT` and always balanced on early return or panic (M-7). `View::weighs` nests by depth (returning the
/// prior active flag), so pairing `weighs(true)` on enter with `weighs(false)` on `Drop` restores the exact outer
/// weighing state even when nested.
struct WeighGuard<'a> {
    view: &'a dyn View,
    _prev: bool,
}

impl<'a> WeighGuard<'a> {
    fn enter(view: &'a dyn View) -> Self {
        let prev = view.weighs(true);
        Self { view, _prev: prev }
    }
}

impl Drop for WeighGuard<'_> {
    fn drop(&mut self) {
        let _ = self.view.weighs(false);
    }
}

/// [`served_with_current_text`] before the readers are dropped, with optional per-call entity version caching and
/// empty-document short-circuiting so `memory.search` avoids redundant CRDT document folds (H-6, M-7).
fn with_current_text_cached(
    cx: &ActContext,
    view: &dyn View,
    key: &RowKey,
    row: Row,
    cache: Option<&mut std::collections::BTreeMap<Vec<u8>, Option<core_rows::document::Version>>>,
) -> Row {
    if key.table != core_rows::memory::TABLE_ENTITY {
        return row;
    }
    let Some(entity) = Id::from_stored(&key.key).map(EntityId) else {
        return row;
    };
    let Some(mut body) = core_memory::stored::read_whole::<EntityBody>(&row.body) else {
        return row;
    };
    let current = if let Some(cached) = cache.as_ref().and_then(|c| c.get(&key.key)) {
        cached.clone()
    } else {
        // Enter weighing BEFORE scanning `TABLE_DOCUMENT` so neither the prefix scan nor the fold updates `last_use`,
        // while still registering the prefix in `ReadDeps` for subscription wakeup. Inside a nested mixed-scope act,
        // `NarrowedView::core_rows_seen_by_every_reader` (H-6) restricts `view` to rows every audience member sees.
        let _weigh = WeighGuard::enter(view);
        let once = core_memory::text_ops::scanned_once(view, entity);
        let computed = if once
            .scan(&core_memory::shapes::TABLE_DOCUMENT, &key.key)
            .is_empty()
        {
            None
        } else if all_holders_admit_document_edits(&once, cx, entity)
            && (once.callers_value(key).is_some()
                || secondary_read_scope(cx).is_none_or(|other| {
                    core_memory::read_document_at(
                        &once,
                        &other,
                        core_rows::document::DocumentId::head(entity),
                        None,
                    )
                    .is_some()
                }))
        {
            let head = core_rows::document::DocumentId::head(entity);
            core_memory::read_document_at(&once, &cx.scope, head, None)
                .filter(|read| read.waiting.is_empty() && read.skipped.is_empty())
                .map(|read| read.version)
                .filter(|version| !version.heads.is_empty())
        } else {
            None
        };
        drop(_weigh);
        if let Some(cache) = cache {
            cache.insert(key.key.clone(), computed.clone());
        }
        computed
    };
    if current == body.text_version {
        return row;
    }
    body.text_version = current;
    Row {
        body: core_memory::stored::bytes(&body),
        ..row
    }
}

fn put_record(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: PutRecordInput = args(&put_record_decl(), cx, input)?;
    hangs_on_shown(view, cx, None, &a.written_from)?;
    let kind = kind_decl(facts, &a.kind)?;
    let wcx = write_context(cx, facts)?;
    let new = NewRecord {
        place: cx.place,
        text: a.text,
        fields: a.fields,
        source: a.source,
        level: a.level,
        written_from: a.written_from,
        origin: origin_or_act(a.origin, cx),
        occurred: a.occurred,
    };
    let (id, batch) = core_memory::put_record(view, kind, &wcx, new)?;
    Ok(answer(&record_key(id), batch))
}

fn put_entity(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: PutEntityInput = args(&put_entity_decl(), cx, input)?;
    hangs_on_shown(view, cx, None, &a.written_from)?;
    let kind = kind_decl(facts, &a.kind)?;
    super::pack::text_update::no_shipped_text(facts, &a.kind)?;
    let wcx = write_context(cx, facts)?;
    let id = core_memory::entity_id(&a.kind, &origin_or_act(a.origin, cx));
    // Rewriting an entity that is there moves it to the act's place: it must sit inside it now, and be shown to
    // the caller (a row the caller is not shown is not the caller's to rewrite).
    if view.get(&entity_key(id)).is_some() {
        target_inside(view, cx, &entity_key(id), true)?;
    }
    let mut body = EntityBody::new(a.kind, a.label);
    body.fields = a.fields;
    body.level = a.level;
    let batch = core_memory::put_entity(view, kind, &wcx, id, cx.place, &body, &a.written_from)?;
    Ok(answer(&entity_key(id), batch))
}

/// The splice of the old form, or the whole text replaced at a pin (`super::memory_edit`): its bytes are the old
/// form's, so a pack's [`EditDocumentInput`] reads as the splice it always was.
fn edit_document(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: DocumentEditForm = args(&edit_document_decl(), cx, input)?;
    let id = a.entity;
    // The document's rows read once for the whole edit (row hole-long-document-edit-returns-in-time).
    let scanned = core_memory::text_ops::scanned_once(view, id);
    let view: &dyn View = &scanned;
    let key = entity_key(id);
    let row = row_inside(view, cx, &key)?;
    hangs_on_shown(view, cx, None, &a.written_from)?;
    let entity: EntityBody = row.read().ok_or_else(|| {
        Refusal::new(
            core_memory::words::WRONG_SHAPE,
            "the row named is not an entity",
        )
    })?;
    // The head as the edit found it: what `stale` and `around` are told against (row hole-edit-reply-around).
    let was = core_memory::read_document_at(
        view,
        &cx.scope,
        core_rows::document::DocumentId::head(id),
        None,
    );
    let whole = matches!(a.change, EditChange::Replace { .. });
    let (batch, base) = super::memory_edit::edit_written(cx, view, facts, &entity, a)?;
    let head = was.as_ref().map(|was| &was.version);
    let stale = base.as_ref().is_some_and(|base| Some(base) != head);
    let base = base.as_ref().or(head).and_then(|base| base.pin());
    let read = core_memory::text_ops::read_written(view, &batch, id);
    let (chars, bytes) = read.as_ref().map(|read| lengths(&read.text)).unzip();
    let around = read.as_ref().map(|read| {
        super::memory_edit::around(
            was.as_ref().map_or("", |was| was.text.as_str()),
            &read.text,
            whole,
        )
    });
    let version = read.map(|read| read.version);
    Ok(answer(
        &DocumentEdited {
            key,
            pin: version.as_ref().and_then(|version| version.pin()),
            version,
            chars,
            bytes,
            around,
            base,
            stale,
        },
        batch,
    ))
}

fn hold_outside_claims(view: &dyn View, facts: &CoreFacts<'_>) -> bool {
    let keys = &facts.tables.keys;
    if keys.get(&core_memory::KEY_HOLD_OUTSIDE_CLAIMS).is_none() {
        return false;
    }
    match core_setting::value_in_force(
        view,
        keys,
        &core_memory::KEY_HOLD_OUTSIDE_CLAIMS,
        &core_setting::ReadAt::vault(),
    ) {
        Ok(in_force) => in_force.value.as_bool().unwrap_or(true),
        Err(_) => true,
    }
}

fn state_claim(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: StateClaimInput = args(&state_claim_decl(), cx, input)?;
    // A claim is a write on its subject: the subject is read through the caller first.
    hangs_on_shown(view, cx, Some(a.subject), &a.written_from)?;
    not_a_packs_claim_kind(cx, facts, &a.kind, &STATE_CLAIM)?;
    let kind = kind_decl(facts, &a.kind)?;
    let wcx = write_context(cx, facts)?;
    let subject = a.subject;
    let (id, batch) = core_memory::state_claim_holding_outside(
        &ClaimsShownToCaller { view, cx },
        kind,
        &wcx,
        new_claim(a, cx),
        hold_outside_claims(view, facts),
    )?;
    Ok(answer(&claim_key(subject, id), batch))
}

fn supersede_claim(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: SupersedeClaimInput = args(&supersede_claim_decl(), cx, input)?;
    hangs_on_shown(view, cx, Some(a.claim.subject), &a.claim.written_from)?;
    let old = row_inside(view, cx, &claim_key(a.claim.subject, a.old))?;
    not_a_packs_claim_kind(cx, facts, &old.kind, &SUPERSEDE_CLAIM)?;
    not_a_packs_claim_kind(cx, facts, &a.claim.kind, &SUPERSEDE_CLAIM)?;
    let kind = kind_decl(facts, &a.claim.kind)?;
    let wcx = write_context(cx, facts)?;
    let subject = a.claim.subject;
    let (id, batch) = core_memory::supersede_claim_holding_outside(
        &ClaimsShownToCaller { view, cx },
        kind,
        &wcx,
        a.old,
        new_claim(a.claim, cx),
        hold_outside_claims(view, facts),
    )?;
    Ok(answer(&claim_key(subject, id), batch))
}

fn withdraw_claim(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: ClaimRef = args(&withdraw_claim_decl(), cx, input)?;
    hangs_on_shown(view, cx, Some(a.subject), &[])?;
    let key = claim_key(a.subject, a.id);
    not_a_packs_claim_kind(
        cx,
        facts,
        &row_inside(view, cx, &key)?.kind,
        &WITHDRAW_CLAIM,
    )?;
    let batch = core_memory::withdraw_claim(view, &write_context(cx, facts)?, a.subject, a.id)?;
    Ok(answer(&key, batch))
}

fn put_edge(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: PutEdgeInput = args(&put_edge_decl(), cx, input)?;
    let weight = a.weight.unwrap_or(1.0);
    let kind = kind_decl(facts, &core_memory::shapes::KIND_EDGE)?;
    let wcx = write_context(cx, facts)?;
    if !weight.is_finite() {
        return Err(Refusal::new(
            core_memory::words::WEIGHT_NOT_FINITE,
            "an edge's weight is a finite number",
        ));
    }
    // An edge hangs on both endpoints: judge each through the caller's own reader before reading
    // anything else so an unshown entity refuses identically to an absent one.
    for endpoint in [a.from, a.to] {
        let key = entity_key(endpoint);
        core_memory::write_target(view, &callers_value(view, cx, &key), &key, true)?;
    }
    hangs_on_shown(view, cx, None, &a.written_from)?;
    let key = edge_key(a.from, a.to, &a.relation);
    let new = NewEdge {
        from: a.from,
        to: a.to,
        relation: a.relation,
        weight,
        place: cx.place,
        level: a.level,
        written_from: a.written_from,
    };
    let batch = core_memory::put_edge(view, kind, &wcx, new)?;
    Ok(answer(&key, batch))
}

fn set_edge_weight(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: SetEdgeWeightInput = args(&set_edge_weight_decl(), cx, input)?;
    let wcx = write_context(cx, facts)?;
    if !a.weight.is_finite() {
        return Err(Refusal::new(
            core_memory::words::WEIGHT_NOT_FINITE,
            "an edge's weight is a finite number",
        ));
    }
    if a.key.table != TABLE_EDGE {
        return Err(Refusal::new(core_memory::words::NO_SUCH_ROW, "no such row"));
    }
    let row = row_inside(view, cx, &a.key)?;
    let body: EdgeBody = row
        .read()
        .ok_or_else(|| Refusal::new(core_memory::words::NO_SUCH_ROW, "no such row"))?;
    for endpoint in [body.from, body.to] {
        let key = entity_key(endpoint);
        core_memory::write_target(view, &callers_value(view, cx, &key), &key, true)?;
    }
    not_a_packs_edge_kind(cx, facts, &row.kind, &SET_EDGE_WEIGHT)?;
    let kind = kind_decl(facts, &row.kind)?;
    let batch = core_memory::set_edge_weight(view, kind, &wcx, &a.key, a.weight)?;
    Ok(answer(&a.key, batch))
}

fn secondary_read_scope(cx: &ActContext) -> Option<core_rows::scope::ScopeValue> {
    (cx.for_whom.id != cx.scope.reader).then(|| core_rows::scope::ScopeValue {
        reader: cx.for_whom.id,
        at: cx.scope.at,
        sights: cx.scope.sights.clone(),
    })
}

fn all_holders_admit_row(view: &dyn View, cx: &ActContext, key: &RowKey) -> bool {
    if let Some(admitted) = view.row_admitted_for_all_holders(key) {
        return admitted;
    }
    match view.callers_value(key) {
        Some(checked) => {
            !checked.sights.is_empty()
                && (checked == cx.scope || core_memory::read_row(view, &checked, key).is_some())
        }
        None => secondary_read_scope(cx)
            .is_none_or(|other| core_memory::read_row(view, &other, key).is_some()),
    }
}

fn read_rows_all_holders(
    view: &dyn View,
    cx: &ActContext,
    table: &Name,
    filter: &core_memory::read::Filter,
    limit: usize,
) -> Vec<core_memory::read::Seen> {
    if limit == 0 {
        return core_memory::read::read_rows(view, &cx.scope, table, filter, 0)
            .into_iter()
            .filter(|s| all_holders_admit_row(view, cx, &s.key))
            .collect();
    }
    let mut out = Vec::new();
    let mut cursor: Option<core_memory::read::Cursor> = None;
    while out.len() < limit {
        let need = (limit - out.len()).min(core_rows::store::ROWS_A_LOOK);
        let (page, next) =
            core_memory::read::read_page(view, &cx.scope, table, filter, cursor.as_ref(), need);
        for row in page {
            if all_holders_admit_row(view, cx, &row.key) {
                out.push(row);
                if out.len() == limit {
                    break;
                }
            }
        }
        cursor = next;
        if cursor.is_none() || (out.len() < limit && view.past_deadline()) {
            break;
        }
    }
    out
}

fn read_row(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let key: RowKey = args(&read_row_decl(), cx, input)?;
    let row = core_memory::read_row(view, &cx.scope, &key)
        .filter(|_| all_holders_admit_row(view, cx, &key));
    Ok(read_answer(&row.map(|row| {
        let version = row.version();
        SeenRow {
            row: served_with_current_text(cx, view, &key, row),
            key,
            version,
        }
    })))
}

fn read_by_kind(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: KindSelection = args(&read_by_kind_decl(), cx, input)?;
    let kind = kind_decl(facts, &a.kind)?;
    let filter = core_memory::read::Filter {
        kinds: vec![kind.name.clone()],
        ..core_memory::read::Filter::default()
    };
    let rows = read_rows_all_holders(view, cx, &kind.table, &filter, a.limit as usize);
    Ok(read_answer(&seen(rows)))
}

fn read_by_place(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: TableSelection = args(&read_by_place_decl(), cx, input)?;
    let filter = core_memory::read::Filter {
        inside: Some(cx.place),
        ..core_memory::read::Filter::default()
    };
    let rows = read_rows_all_holders(view, cx, &a.table, &filter, a.limit as usize);
    Ok(read_answer(&seen(rows)))
}

fn read_by_time(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: TimeSelection = args(&read_by_time_decl(), cx, input)?;
    let filter = core_memory::read::Filter {
        written: a.written,
        ..core_memory::read::Filter::default()
    };
    let rows = read_rows_all_holders(view, cx, &a.table, &filter, a.limit as usize);
    Ok(read_answer(&seen(rows)))
}

fn all_holders_admit_document_edits(view: &dyn View, cx: &ActContext, entity: EntityId) -> bool {
    view.scan(&core_memory::shapes::TABLE_DOCUMENT, &entity.0.to_stored())
        .into_iter()
        .all(|(key_bytes, edit)| {
            if edit.readers.is_some() && !core_memory::readers_field_admits(view, &cx.scope, &edit)
            {
                return false;
            }
            let edit_key = RowKey::new(core_memory::shapes::TABLE_DOCUMENT, key_bytes);
            match view.callers_value(&edit_key) {
                Some(checked) => {
                    !checked.sights.is_empty()
                        && (checked == cx.scope
                            || edit.readers.is_none()
                            || core_memory::readers_field_admits(view, &checked, &edit))
                }
                None => secondary_read_scope(cx).is_none_or(|other| {
                    edit.readers.is_none() || core_memory::readers_field_admits(view, &other, &edit)
                }),
            }
        })
}

fn read_document(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let entity: EntityId = args(&read_document_decl(), cx, input)?;
    let ekey = entity_key(entity);
    let doc = if all_holders_admit_row(view, cx, &ekey)
        && all_holders_admit_document_edits(view, cx, entity)
        && (view.callers_value(&ekey).is_some()
            || secondary_read_scope(cx)
                .is_none_or(|other| core_memory::read_document(view, &other, entity).is_some()))
    {
        core_memory::read_document(view, &cx.scope, entity)
    } else {
        None
    };
    Ok(read_answer(&doc))
}

/// Need G37, the String door's limit: Memory's `read_document_at` through the reader's scope, with what the text
/// leaves out named (`None`: the one answer of `MemoryCalls::read_at`).
fn read_document_at(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    Ok(lookup_document(cx, view, input)?.finish(facts.machine))
}

/// A lookup on the caller's view, not yet recorded as an edit base.
pub struct DocumentLookup {
    actor: core_decls::grant::Holder,
    args: DocumentReadForm,
    read: Option<core_rows::document::DocumentRead>,
}

pub fn lookup_document(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
) -> Result<DocumentLookup, Refusal> {
    let args: DocumentReadForm = args(&read_document_at_decl(), cx, input)?;
    let ekey = entity_key(args.document.entity);
    let read = if all_holders_admit_row(view, cx, &ekey)
        && all_holders_admit_document_edits(view, cx, args.document.entity)
        && (view.callers_value(&ekey).is_some()
            || secondary_read_scope(cx).is_none_or(|other| {
                core_memory::read_document_at(view, &other, args.document, args.at.as_ref())
                    .is_some()
            })) {
        core_memory::read_document_at(view, &cx.scope, args.document, args.at.as_ref())
    } else {
        None
    };
    // A missing document and another reader's document give the same refusal.
    if read.is_none() && args.at.is_none() {
        return Err(Refusal::new(
            core_memory::words::NOT_SHOWN,
            "no document of this id is shown to this reader at this place",
        ));
    }
    Ok(DocumentLookup {
        actor: cx.actor,
        args,
        read,
    })
}

impl DocumentLookup {
    /// Finish in call order: a splice naming no pin uses the last version read.
    pub fn finish(self, machine: core_base::Id) -> CoreAnswer {
        let a = self.args;
        read_answer(&self.read.map(|read| {
            super::memory_edit::read_seen(self.actor, machine, a.document, &read.version);
            // The length is the whole text's; the text given is the slice asked for.
            let (chars, bytes) = lengths(&read.text);
            let (offset, end) = a.slice.range(chars);
            let text = if a.slice.whole() {
                read.text
            } else {
                super::memory_read::sliced(&read.text, offset, end).to_string()
            };
            let next_offset = (end < chars).then_some(end);
            DocumentSeen {
                text,
                pin: read.version.pin(),
                version: read.version,
                waiting: read.waiting,
                skipped: read.skipped,
                chars,
                bytes,
                offset,
                next_offset,
            }
        }))
    }
}

fn search(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    search_by_meaning(cx, view, input, |_| None)
}

struct EmptyStagedView;

impl core_rows::store::StagedView for EmptyStagedView {
    fn staged_get(&self, _key: &RowKey) -> Option<core_rows::store::StagedEntry> {
        None
    }
    fn staged_scan(
        &self,
        _table: &Name,
        _prefix: &[u8],
    ) -> Vec<(Vec<u8>, core_rows::store::StagedEntry)> {
        Vec::new()
    }
}

struct AllHoldersSearchView<'a> {
    inner: &'a dyn View,
    cx: &'a ActContext,
    has_narrowed_probe: bool,
    admitted: std::cell::RefCell<std::collections::HashMap<RowKey, bool>>,
}

impl<'a> AllHoldersSearchView<'a> {
    fn new(inner: &'a dyn View, cx: &'a ActContext) -> Self {
        let sentinel = RowKey::new(core_memory::index::TABLE_ROW, Vec::new());
        let has_narrowed_probe = inner
            .probe_search_index_get_over(&EmptyStagedView, &sentinel)
            .is_some();
        Self {
            inner,
            cx,
            has_narrowed_probe,
            admitted: std::cell::RefCell::new(std::collections::HashMap::new()),
        }
    }

    fn is_filtered_index_table(table: &Name) -> bool {
        core_memory::index::INDEX_TABLES.contains(table)
            && *table != core_memory::index::TABLE_COUNT
            && *table != core_memory::index::TABLE_VECTOR_NODE
    }

    fn is_keyed_by_row(table: &Name) -> bool {
        *table == core_memory::index::TABLE_ROW
            || *table == core_memory::index::TABLE_TEXT
            || *table == core_memory::index::TABLE_VECTOR
            || *table == core_memory::index::TABLE_ORDER_ROW
    }

    fn filters_table(table: &Name) -> bool {
        Self::is_filtered_index_table(table) || core_memory::shapes::is_content_table(table)
    }

    fn admits_probed_indexed_for(
        &self,
        scope: &core_rows::scope::ScopeValue,
        of: &core_memory::index::IndexedRow,
    ) -> bool {
        if self.has_narrowed_probe {
            return of.admitted(scope)
                && secondary_read_scope(self.cx).is_none_or(|other| of.admitted(&other));
        }
        self.admits_indexed(of)
    }

    fn admits_probed_indexed(&self, of: &core_memory::index::IndexedRow) -> bool {
        self.admits_probed_indexed_for(&self.cx.scope, of)
    }

    fn admits_probed_row_for(
        &self,
        scope: &core_rows::scope::ScopeValue,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        if key.table == core_memory::index::TABLE_VECTOR_NODE {
            return true;
        }
        if !Self::is_filtered_index_table(&key.table) {
            return false;
        }
        core_memory::index::entry_of(key, row)
            .is_some_and(|of| self.admits_probed_indexed_for(scope, &of))
    }

    fn admits_probed_row(&self, key: &RowKey, row: &Row) -> bool {
        self.admits_probed_row_for(&self.cx.scope, key, row)
    }

    fn admits_content(&self, key: &RowKey) -> bool {
        if let Some(&ok) = self.admitted.borrow().get(key) {
            return ok;
        }
        let ok = match self.inner.row_admitted_for_all_holders(key) {
            Some(admitted) => admitted,
            None => all_holders_admit_row(self.inner, self.cx, key),
        };
        self.admitted.borrow_mut().insert(key.clone(), ok);
        ok
    }

    fn admits_indexed(&self, of: &core_memory::index::IndexedRow) -> bool {
        if let Some(&ok) = self.admitted.borrow().get(&of.row) {
            return ok;
        }
        let ok = match self.inner.row_admitted_for_all_holders(&of.row) {
            Some(admitted) => {
                admitted && secondary_read_scope(self.cx).is_none_or(|other| of.admitted(&other))
            }
            None => match self.inner.callers_value(&of.row) {
                Some(checked) => {
                    !checked.sights.is_empty()
                        && (checked == self.cx.scope
                            || (of.admitted(&checked)
                                && core_memory::read_row(self.inner, &checked, &of.row).is_some()))
                }
                None => secondary_read_scope(self.cx).is_none_or(|other| {
                    of.admitted(&other)
                        && core_memory::read_row(self.inner, &other, &of.row).is_some()
                }),
            },
        };
        self.admitted.borrow_mut().insert(of.row.clone(), ok);
        ok
    }

    fn admits(&self, key: &RowKey, row: &Row) -> bool {
        if Self::is_filtered_index_table(&key.table) {
            core_memory::index::entry_of(key, row).is_some_and(|of| self.admits_indexed(&of))
        } else if core_memory::shapes::is_content_table(&key.table) {
            self.admits_content(key)
        } else {
            true
        }
    }
}

impl View for AllHoldersSearchView<'_> {
    fn find_words(
        &self,
        query: &Query,
        scope: Option<&core_rows::scope::ScopeValue>,
        each: &mut dyn FnMut(core_rows::memory::Hit) -> bool,
    ) -> Option<()> {
        if query.words.is_some() && query.vector.is_none() {
            let mut guarded = |hit: core_rows::memory::Hit| {
                if !self.admits_content(&hit.row) {
                    return true;
                }
                each(hit)
            };
            if self.inner.find_words(query, scope, &mut guarded).is_some() {
                return Some(());
            }
            if self.inner.fault().is_some() {
                return None;
            }
            if let Some(index) = self.inner.word_index()
                && let Some(scope_val) = scope
            {
                let secondary = secondary_read_scope(self.cx);
                let reach = core_memory::index::sights_reach(scope_val);
                let possible = |place: &core_rows::scope::Place| {
                    reach(place)
                        && secondary
                            .as_ref()
                            .is_none_or(|other| core_memory::index::sights_reach(other)(place))
                };
                let whole = |facet: &core_rows::words::Facet| {
                    core_memory::index::whole_sight(scope_val, facet)
                        && secondary.as_ref().is_none_or(|other| {
                            facet.ground.2 < core_rows::scope::level::SEALED
                                && core_memory::index::whole_sight(other, facet)
                        })
                        && index
                            .kinds_at(&facet.ground.0, facet.ground.1)
                            .into_iter()
                            .all(|kind| {
                                self.inner.kind_of(kind)
                                    != Some(core_rows::store::ReaderRule::Holders)
                            })
                };
                if core_memory::index::walk_words(
                    self.inner,
                    self,
                    query,
                    scope,
                    &possible,
                    &whole,
                    &mut guarded,
                )
                .is_some()
                {
                    return Some(());
                }
            }
        }
        if self.inner.fault().is_some() {
            return None;
        }
        if self.has_narrowed_probe
            && let Some(scope_val) = scope
        {
            for hit in search_hits_over_probe(self, scope_val, query) {
                if !each(hit) {
                    break;
                }
            }
            return Some(());
        }
        None
    }

    fn ahead(&self, keys: &[RowKey]) {
        self.inner.ahead(keys);
    }

    fn past_deadline(&self) -> bool {
        self.inner.past_deadline()
    }

    fn has_time_for(&self, looked: usize) -> bool {
        self.inner.has_time_for(looked)
    }

    fn weighs(&self, begins: bool) -> bool {
        self.inner.weighs(begins)
    }

    fn returns(&self, key: &RowKey) {
        self.inner.returns(key);
    }

    fn scan_in_time(&self, table: &Name, prefix: &[u8], each: &mut dyn FnMut(Row)) -> bool {
        if self.inner.fault().is_some() {
            return false;
        }
        if core_rows::store::is_search_index_table(table) {
            if *table == core_memory::index::TABLE_VECTOR_NODE {
                return self
                    .inner
                    .probe_search_index_scan_in_time(table, prefix, each);
            }
            if self.has_narrowed_probe {
                let probe = RowKey::new(table.clone(), Vec::new());
                return self
                    .inner
                    .probe_search_index_scan_in_time(table, prefix, &mut |row| {
                        if let Some(of) = core_memory::index::entry_of(&probe, &row)
                            && self.admits_probed_indexed(&of)
                        {
                            each(row);
                        }
                    });
            }
            let probe = RowKey::new(table.clone(), Vec::new());
            let mut whole = true;
            let mut cut = false;
            let row_of = |(_, of): &(Row, core_memory::index::IndexedRow)| {
                (!self.admitted.borrow().contains_key(&of.row)).then(|| of.row.clone())
            };
            core_memory::read::read_back(
                self.inner,
                core_memory::read::HowFar::Whole,
                0,
                |take| {
                    whole = self
                        .inner
                        .probe_search_index_scan_in_time(table, prefix, &mut |row| {
                            if let Some(of) = core_memory::index::entry_of(&probe, &row) {
                                take((row, of));
                            }
                        });
                },
                row_of,
                |(row, of)| {
                    if self.past_deadline() {
                        cut = true;
                        return core_memory::read::HitRead::Enough;
                    }
                    if self.admits_indexed(&of) {
                        each(row);
                        core_memory::read::HitRead::Kept
                    } else {
                        core_memory::read::HitRead::Dropped
                    }
                },
            );
            return whole && !cut;
        }
        if !Self::filters_table(table) {
            return self.inner.scan_in_time(table, prefix, each);
        }
        for (at, (_, row)) in self.scan(table, prefix).into_iter().enumerate() {
            if at.is_multiple_of(core_rows::store::ROWS_A_LOOK) && self.past_deadline() {
                return false;
            }
            each(row);
        }
        true
    }

    fn get(&self, key: &RowKey) -> Option<Row> {
        if core_memory::shapes::is_content_table(&key.table) {
            return self
                .admits_content(key)
                .then(|| self.inner.get(key))
                .flatten();
        }
        if core_rows::store::is_search_index_table(&key.table) {
            if key.table == core_memory::index::TABLE_VECTOR_NODE {
                return self.inner.probe_search_index_get(key);
            }
            if !self.has_narrowed_probe
                && Self::is_keyed_by_row(&key.table)
                && let Some(target) = core_memory::index::decode_row_key(&key.key)
                && !self.admits_content(&target)
            {
                return None;
            }
            return self
                .inner
                .probe_search_index_get(key)
                .filter(|row| self.admits_probed_row(key, row));
        }
        self.inner.get(key).filter(|row| self.admits(key, row))
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if self.inner.fault().is_some() {
            return Vec::new();
        }
        if core_rows::store::is_search_index_table(table) {
            let rows = self.inner.probe_search_index_scan(table, prefix);
            if *table == core_memory::index::TABLE_VECTOR_NODE {
                return rows;
            }
            if self.has_narrowed_probe {
                return rows
                    .into_iter()
                    .filter(|(k, row)| {
                        self.admits_probed_row(&RowKey::new(table.clone(), k.clone()), row)
                    })
                    .collect();
            }
            let mut out = Vec::new();
            let row_of = |(k, row): &(Vec<u8>, Row)| {
                let of = core_memory::index::entry_of(&RowKey::new(table.clone(), k.clone()), row)?;
                (!self.admitted.borrow().contains_key(&of.row)).then_some(of.row)
            };
            core_memory::read::read_back(
                self.inner,
                core_memory::read::HowFar::Whole,
                0,
                core_memory::read::in_order(rows),
                row_of,
                |(k, row)| {
                    let key = RowKey::new(table.clone(), k);
                    if self.admits(&key, &row) {
                        out.push((key.key, row));
                        core_memory::read::HitRead::Kept
                    } else {
                        core_memory::read::HitRead::Dropped
                    }
                },
            );
            return out;
        }
        let rows = self.inner.scan(table, prefix);
        if !Self::filters_table(table) {
            return rows;
        }
        rows.into_iter()
            .filter_map(|(k, row)| {
                let key = RowKey::new(table.clone(), k);
                self.admits(&key, &row).then_some((key.key, row))
            })
            .collect()
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }

    fn fault(&self) -> Option<Refusal> {
        self.inner.fault()
    }

    fn callers_value(&self, key: &RowKey) -> Option<core_rows::scope::ScopeValue> {
        self.inner.callers_value(key)
    }

    fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
        self.inner.kind_of(kind)
    }

    fn document_admitted(&self, entity: EntityId) -> bool {
        self.inner.document_admitted(entity)
    }

    fn document_admitted_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        entity: EntityId,
    ) -> Option<bool> {
        self.inner.document_admitted_over(staged, entity)
    }

    fn row_admitted_for_all_holders(&self, key: &RowKey) -> Option<bool> {
        self.inner.row_admitted_for_all_holders(key)
    }

    fn row_admitted_for_all_holders_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        key: &RowKey,
    ) -> Option<bool> {
        self.inner.row_admitted_for_all_holders_over(staged, key)
    }

    fn probe_search_index_get(&self, key: &RowKey) -> Option<Row> {
        if !core_rows::store::is_search_index_table(&key.table) {
            return None;
        }
        self.get(key)
    }

    fn probe_search_index_get_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        key: &RowKey,
    ) -> Option<Option<Row>> {
        if !core_rows::store::is_search_index_table(&key.table) {
            return Some(None);
        }
        self.inner
            .probe_search_index_get_over(staged, key)
            .map(|opt| opt.filter(|row| self.admits_probed_row(key, row)))
    }

    fn probe_search_index_scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if !core_rows::store::is_search_index_table(table) {
            return Vec::new();
        }
        self.scan(table, prefix)
    }

    fn probe_search_index_scan_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        table: &Name,
        prefix: &[u8],
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if !core_rows::store::is_search_index_table(table) {
            return Some(Vec::new());
        }
        self.inner
            .probe_search_index_scan_over(staged, table, prefix)
            .map(|rows| {
                rows.into_iter()
                    .filter(|(k, row)| {
                        self.admits_probed_row(&RowKey::new(table.clone(), k.clone()), row)
                    })
                    .collect()
            })
    }

    fn probe_search_index_scan_in_time(
        &self,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> bool {
        if !core_rows::store::is_search_index_table(table) {
            return true;
        }
        self.scan_in_time(table, prefix, each)
    }

    fn probe_search_index_scan_in_time_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> Option<bool> {
        if !core_rows::store::is_search_index_table(table) {
            return Some(true);
        }
        if *table == core_memory::index::TABLE_VECTOR_NODE {
            return self
                .inner
                .probe_search_index_scan_in_time_over(staged, table, prefix, each);
        }
        let probe = RowKey::new(table.clone(), Vec::new());
        self.inner
            .probe_search_index_scan_in_time_over(staged, table, prefix, &mut |row| {
                if let Some(of) = core_memory::index::entry_of(&probe, &row)
                    && self.admits_probed_indexed(&of)
                {
                    each(row);
                }
            })
    }

    fn probe_search_index_scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        if !core_rows::store::is_search_index_table(table) || limit == 0 {
            return Vec::new();
        }
        self.scan_range(table, from, to, limit)
    }

    fn probe_search_index_scan_range_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if !core_rows::store::is_search_index_table(table) {
            return Some(Vec::new());
        }
        if limit == 0 {
            return Some(Vec::new());
        }
        self.inner
            .probe_search_index_scan_range_over(staged, table, from, to, limit)
            .map(|rows| {
                rows.into_iter()
                    .filter(|(k, row)| {
                        self.admits_probed_row(&RowKey::new(table.clone(), k.clone()), row)
                    })
                    .collect()
            })
    }

    fn kept(&self, _what: &[u8]) -> Option<Vec<u8>> {
        None
    }

    fn keep(&self, _what: &[u8], _sum: &[u8]) {}

    fn indexed(
        &self,
        _index: &core_rows::store::RowIndex,
        _key: &[u8],
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        None
    }

    fn indexed_entries(
        &self,
        _index: &core_rows::store::RowIndex,
        _from: (&[u8], &[u8]),
        _to: Option<&[u8]>,
        _limit: usize,
    ) -> Option<Vec<(Vec<u8>, Vec<u8>, Row)>> {
        None
    }

    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        if limit == 0 || self.inner.fault().is_some() {
            return Vec::new();
        }
        if core_rows::store::is_search_index_table(table) {
            if *table == core_memory::index::TABLE_VECTOR_NODE {
                return self
                    .inner
                    .probe_search_index_scan_range(table, from, to, limit);
            }
            let mut out = Vec::new();
            let mut cursor = from.to_vec();
            let mut window = limit;
            while out.len() < limit {
                let take = window.min(core_rows::store::ROWS_A_LOOK);
                let rows = self
                    .inner
                    .probe_search_index_scan_range(table, &cursor, to, take);
                let Some((last, _)) = rows.last() else {
                    break;
                };
                if last < &cursor {
                    break;
                }
                cursor.clone_from(last);
                cursor.push(0);
                let ended = rows.len() < take;
                for (k, row) in rows {
                    let key = RowKey::new(table.clone(), k);
                    if self.admits_probed_row(&key, &row) {
                        out.push((key.key, row));
                        if out.len() == limit {
                            break;
                        }
                    }
                }
                if ended || (out.len() < limit && to.is_some_and(|hi| cursor.as_slice() >= hi)) {
                    break;
                }
                window = window.saturating_mul(2);
            }
            return out;
        }
        if !Self::filters_table(table) {
            return self.inner.scan_range(table, from, to, limit);
        }
        let mut out = Vec::new();
        let mut cursor = from.to_vec();
        let mut window = limit;
        while out.len() < limit {
            let take = window.min(core_rows::store::ROWS_A_LOOK);
            let rows = self.inner.scan_range(table, &cursor, to, take);
            let Some((last, _)) = rows.last() else {
                break;
            };
            if last < &cursor {
                break;
            }
            cursor.clone_from(last);
            cursor.push(0);
            let ended = rows.len() < take;
            for (k, row) in rows {
                let key = RowKey::new(table.clone(), k);
                if self.admits(&key, &row) {
                    out.push((key.key, row));
                    if out.len() == limit {
                        break;
                    }
                }
            }
            if ended || (out.len() < limit && to.is_some_and(|hi| cursor.as_slice() >= hi)) {
                break;
            }
            window = window.saturating_mul(2);
        }
        out
    }
}

/// Phase-1 search-index-only view used when a `NarrowedView` below implements the non-recording
/// search-index probe seam (`has_narrowed_probe`). Serves allowlisted search-index tables through
/// `probe_search_index_*` and returns empty/`None` for content/side tables so candidate scoring
/// (including fallback scans and HNSW graph walks) never records unreturned rows into `served()`.
struct SearchIndexProbeView<'a> {
    inner: &'a AllHoldersSearchView<'a>,
    scope: &'a core_rows::scope::ScopeValue,
}

impl View for SearchIndexProbeView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if core_rows::store::is_search_index_table(&key.table) {
            if key.table == core_memory::index::TABLE_VECTOR_NODE {
                return self.inner.inner.probe_search_index_get(key);
            }
            return self
                .inner
                .inner
                .probe_search_index_get(key)
                .filter(|row| self.inner.admits_probed_row_for(self.scope, key, row));
        }
        None
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if core_rows::store::is_search_index_table(table) {
            let rows = self.inner.inner.probe_search_index_scan(table, prefix);
            if *table == core_memory::index::TABLE_VECTOR_NODE {
                return rows;
            }
            return rows
                .into_iter()
                .filter(|(k, row)| {
                    self.inner.admits_probed_row_for(
                        self.scope,
                        &RowKey::new(table.clone(), k.clone()),
                        row,
                    )
                })
                .collect();
        }
        Vec::new()
    }

    fn scan_in_time(&self, table: &Name, prefix: &[u8], each: &mut dyn FnMut(Row)) -> bool {
        if core_rows::store::is_search_index_table(table) {
            if *table == core_memory::index::TABLE_VECTOR_NODE {
                return self
                    .inner
                    .inner
                    .probe_search_index_scan_in_time(table, prefix, each);
            }
            let probe = RowKey::new(table.clone(), Vec::new());
            return self
                .inner
                .inner
                .probe_search_index_scan_in_time(table, prefix, &mut |row| {
                    if let Some(of) = core_memory::index::entry_of(&probe, &row)
                        && self.inner.admits_probed_indexed_for(self.scope, &of)
                    {
                        each(row);
                    }
                });
        }
        true
    }

    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        if core_rows::store::is_search_index_table(table) {
            if limit == 0 || self.inner.inner.fault().is_some() {
                return Vec::new();
            }
            if *table == core_memory::index::TABLE_VECTOR_NODE {
                return self
                    .inner
                    .inner
                    .probe_search_index_scan_range(table, from, to, limit);
            }
            let mut out = Vec::new();
            let mut cursor = from.to_vec();
            let mut window = limit;
            while out.len() < limit {
                let take = window.min(core_rows::store::ROWS_A_LOOK);
                let rows = self
                    .inner
                    .inner
                    .probe_search_index_scan_range(table, &cursor, to, take);
                let Some((last, _)) = rows.last() else {
                    break;
                };
                if last < &cursor {
                    break;
                }
                cursor.clone_from(last);
                cursor.push(0);
                let ended = rows.len() < take;
                for (k, row) in rows {
                    let key = RowKey::new(table.clone(), k);
                    if self.inner.admits_probed_row_for(self.scope, &key, &row) {
                        out.push((key.key, row));
                        if out.len() == limit {
                            break;
                        }
                    }
                }
                if ended || (out.len() < limit && to.is_some_and(|hi| cursor.as_slice() >= hi)) {
                    break;
                }
                window = window.saturating_mul(2);
            }
            return out;
        }
        Vec::new()
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }

    fn fault(&self) -> Option<Refusal> {
        self.inner.fault()
    }

    fn ahead(&self, keys: &[RowKey]) {
        self.inner.ahead(keys);
    }

    fn past_deadline(&self) -> bool {
        self.inner.past_deadline()
    }

    fn has_time_for(&self, looked: usize) -> bool {
        self.inner.has_time_for(looked)
    }

    fn weighs(&self, begins: bool) -> bool {
        self.inner.weighs(begins)
    }

    fn returns(&self, key: &RowKey) {
        self.inner.returns(key);
    }

    fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
        self.inner.kind_of(kind)
    }
}

fn vector_space_prefix_end(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut end = prefix.to_vec();
    while let Some(last) = end.pop() {
        if last < u8::MAX {
            end.push(last + 1);
            return Some(end);
        }
    }
    None
}

fn search_hits_over_probe(
    filtered: &AllHoldersSearchView<'_>,
    scope: &core_rows::scope::ScopeValue,
    cut: &Query,
) -> Vec<core_rows::memory::Hit> {
    let effective_cut = if cut.limit == 0 {
        Query {
            limit: usize::MAX,
            ..cut.clone()
        }
    } else {
        cut.clone()
    };
    let probe_view = SearchIndexProbeView {
        inner: filtered,
        scope,
    };
    let may_use_hnsw = effective_cut.vector.is_some()
        && effective_cut.inside.is_empty()
        && effective_cut.limit <= 128
        && !effective_cut.tables.is_empty()
        && !effective_cut
            .tables
            .iter()
            .any(|t| core_rows::conversation::KEPT_TABLES.contains(t));
    if may_use_hnsw {
        let space = effective_cut
            .vector_space
            .unwrap_or_else(core_memory::index::unnamed_space);
        let prefix = space.to_stored();
        let end = vector_space_prefix_end(&prefix);
        if !probe_view
            .scan_range(
                &core_memory::index::TABLE_VECTOR_NODE,
                &prefix,
                end.as_deref(),
                1,
            )
            .is_empty()
        {
            return core_memory::index::search(&probe_view, scope, &effective_cut);
        }
    }
    core_memory::index::search_narrowed(&probe_view, &effective_cut)
}

/// `memory.search`, given what embeds a question in the space of the bound embedder: words that come with no vector of
/// the caller's are asked by their meaning too, and by themselves alone where it gives none.
pub fn search_by_meaning(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    embed: impl FnOnce(&str) -> Option<(Vec<f32>, Id)>,
) -> Result<CoreAnswer, Refusal> {
    let a: SearchQuery = args(&search_decl(), cx, input)?;
    let question = a.words.as_deref().filter(|words| !words.trim().is_empty());
    let (vector, vector_space) = match a.vector {
        Some(handed) => (Some(handed), None),
        None => question.and_then(embed).unzip(),
    };
    let query = Query {
        words: a.words,
        vector,
        vector_space,
        tables: a.tables,
        limit: a.limit as usize,
        inside: a.inside,
    };
    let filtered = AllHoldersSearchView::new(view, cx);
    let view: &dyn View = &filtered;
    let mut text_versions = std::collections::BTreeMap::new();
    let hits: Vec<SearchHit> = core_memory::plain_search(view, &cx.scope, &query)
        .into_iter()
        .map(|f| {
            let row = served_to_the_caller(with_current_text_cached(
                cx,
                filtered.inner,
                &f.hit.row,
                f.row,
                Some(&mut text_versions),
            ));
            SearchHit {
                row,
                key: f.hit.row,
                score: f.hit.score,
            }
        })
        .collect();
    if let Some(fault) = filtered.fault() {
        return Err(fault);
    }
    Ok(read_answer(&hits))
}

/// `memory.vector_status`, given the space of the bound embedder: two counts over the caller's view, kept by it until
/// the index changes. It asks no embedder and waits for none.
pub fn vector_status(view: &dyn View, bound: Option<Id>) -> CoreAnswer {
    let counts = bound.map(|space| {
        let sum = [
            VECTOR_STATUS.as_str().as_bytes(),
            space.to_stored().as_slice(),
        ]
        .concat();
        let kept = view.kept(&sum);
        kept.and_then(|counts| postcard::from_bytes::<VectorCounts>(&counts).ok())
            .unwrap_or_else(|| {
                let counts = VectorCounts {
                    space,
                    owed: core_memory::index::vectors_owed_in(view, space) as u64,
                    standing: core_memory::index::vectors_standing_in(view, space) as u64,
                };
                view.keep(&sum, &encode(&counts));
                counts
            })
    });
    read_answer(&counts)
}

fn archive(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let key: RowKey = args(&archive_decl(), cx, input)?;
    let row = row_inside(view, cx, &key)?;
    not_a_packs_own(cx, facts, &key, &row, &ARCHIVE)?;
    super::pack::text_update::owners_text_row(cx, view, facts, &key, Some(&row))?;
    let batch = core_memory::archive(view, &write_context(cx, facts)?, &key)?;
    Ok(answer(&key, batch))
}

fn restore(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let key: RowKey = args(&restore_decl(), cx, input)?;
    // A row a pack archived is that pack's to restore, as to archive.
    let row = target_inside(view, cx, &key, true)?;
    not_a_packs_own(cx, facts, &key, &row, &RESTORE)?;
    super::pack::text_update::owners_text_row(cx, view, facts, &key, Some(&row))?;
    let batch = core_memory::restore(view, &key)?;
    Ok(answer(&key, batch))
}

/// The delete of one row with what the kinds in force declare as going with it (`KindDecl::erased_with`; need
/// G85), every row it reaches judged before the batch is answered ([`judge_reach`]).
/// A claim of a pack's kind that goes with the row is that pack's to take out: the
/// whole delete is refused ([`not_a_packs_claim_kind`]); an erase is not judged so.
/// With `children` (need TASK-DEL: the kind's parent field and the person's pick), the delete takes the pick
/// (`core_memory::delete_with_children`) over the rows the act's view gives.
fn delete_row(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    key: RowKey,
    power: Name,
    verb: &Name,
    children: Children<'_>,
) -> Result<CoreAnswer, Refusal> {
    let shown = |row: &RowKey| shown_for_write(view, cx, row, true);
    judge_children(view, &shown, facts, &key, children)?;
    let wcx = write_context(cx, facts)?;
    let (statement, batch) = match children {
        None => core_memory::delete_with(
            view,
            &facts.tables.kinds,
            &wcx,
            &key,
            core_memory::DeleteCause::Asked,
        )?,
        Some((field, pick)) => core_memory::delete_with_children(
            view,
            &shown,
            &facts.tables.kinds,
            &wcx,
            &key,
            core_memory::DeleteCause::Asked,
            field,
            pick,
        )?,
    };
    judge_reach(cx, view, &shown, facts, power.clone(), &statement)?;
    judge_promoted(cx, view, facts, power, &key, children)?;
    for reached in &statement.reach {
        super::pack::text_update::owners_text_row(
            cx,
            view,
            facts,
            &reached.key,
            view.get(&reached.key).as_ref(),
        )?;
    }
    for claim in statement
        .reach
        .iter()
        .filter(|reached| {
            reached.key != statement.asked && reached.key.table == core_rows::memory::TABLE_CLAIM
        })
        .filter_map(|reached| view.get(&reached.key))
    {
        not_a_packs_claim_kind(cx, facts, &claim.kind, verb)?;
    }
    Ok(answer(&key, batch))
}

/// Every row a delete or an erase takes beside the asked one is judged by the test of the asked row, and ONE row
/// that fails refuses the whole act: its place is within the caller's reach for the verb's power, and for "one's
/// own" its writer is the actor, and `shown` takes it (the caller is shown it, or for an erase, it is the erase's:
/// `core_memory::erase_target`). Memory's own side rows of a reached row (its lineage, marks and index entries)
/// are no one's statement and are not asked for a writer. A row this machine no longer holds has neither.
fn judge_reach(
    cx: &ActContext,
    view: &dyn View,
    shown: &dyn Fn(&RowKey) -> bool,
    facts: &CoreFacts<'_>,
    power: Name,
    statement: &core_memory::EraseStatement,
) -> Result<(), Refusal> {
    let own = power == powers::DELETE_OWN;
    let reach = crate::core_body::within_reach(cx, view, facts, power);
    for reached in statement
        .reach
        .iter()
        .filter(|reached| reached.key != statement.asked)
    {
        if reached.place.is_some_and(|place| !reach.covers(&place)) {
            return Err(Refusal::new(
                super::words::OUTSIDE_THE_PLACE,
                "a row that goes with the row named sits beyond the caller's reach",
            ));
        }
        let a_statement = !reached.key.table.is_under(&core_rows::memory::MEMORY)
            || core_memory::keys::row_of_side_key(&reached.key).is_none()
                && !reached
                    .key
                    .table
                    .is_under(&core_memory::index::INDEX_PREFIX);
        if own && a_statement && reached.writer.is_some_and(|writer| writer != cx.actor.id) {
            return Err(Refusal::new(
                super::words::NOT_OWN_ROW,
                "a row that goes with the row named was written by someone else",
            ));
        }
        // A row the caller is not shown answers as a row that is not there (the one word of `write_target`): the
        // refusal tells no one that a hidden row hangs on the caller's own.
        if a_statement
            && reached.key.table.is_under(&core_rows::memory::MEMORY)
            && view.get(&reached.key).is_some()
            && !shown(&reached.key)
        {
            return Err(Refusal::new(
                core_memory::words::NO_SUCH_ROW,
                "no row this caller is shown stands at every key that goes with the row named",
            ));
        }
    }
    Ok(())
}

/// Need TASK-DEL: a kind's parent field and the person's pick for its children.
type Children<'f> = Option<(&'f str, Option<core_memory::ChildPick>)>;

/// The field in which entities of the row's kind name their parent, when a pack in force declares one.
fn parent_field<'f>(facts: &CoreFacts<'f>, row: &Row) -> Option<&'f str> {
    facts
        .parent_fields
        .iter()
        .find(|(kind, _)| *kind == row.kind)
        .map(|(_, field)| field.as_str())
}

/// Need TASK-DEL: the pick is judged over the WHOLE vault (`CoreFacts::children_in_vault`), as a pack's delete is: a
/// child the act's view does not give still makes the entity a parent, so with no pick it is refused with the word
/// that names the picks (which tells no more than that children exist; the old verbs hand no pick), and a pick that
/// would take or write again a row the view does not give is refused with Memory's one word `memory.not_shown`. No
/// hidden child is touched, and none is left naming a gone parent.
fn judge_children(
    view: &dyn View,
    shown: &dyn Fn(&RowKey) -> bool,
    facts: &CoreFacts<'_>,
    key: &RowKey,
    children: Children<'_>,
) -> Result<(), Refusal> {
    use core_memory::ChildPick;
    let Some((field, pick)) = children else {
        return Ok(());
    };
    let mut next = (facts.children_in_vault)(key, field);
    if next.is_empty() {
        return Ok(());
    }
    let why = "this entity has children: pick `cascade` (the whole subtree goes with it) or `promote` (its children are handed to its parent)";
    let pick = pick.ok_or_else(|| Refusal::new(core_memory::words::CHILDREN_NEED_A_PICK, why))?;
    // A promote writes the children again; a cascade takes the whole subtree.
    let mut touched = std::collections::BTreeSet::from([key.clone()]);
    while let Some(at) = next.pop() {
        if touched.insert(at.clone()) && pick == ChildPick::Cascade {
            next.extend((facts.children_in_vault)(&at, field));
        }
    }
    if touched
        .iter()
        .any(|row| view.get(row).is_none() || !shown(row))
    {
        return Err(Refusal::new(
            core_memory::words::NOT_SHOWN,
            "no row of this subtree that this reader is shown stands at every key the pick reaches",
        ));
    }
    Ok(())
}

/// Need TASK-DEL: a promote writes each child again with its new parent, so each child is judged as a row a delete
/// reaches is: its place within the caller's reach for the verb's power.
fn judge_promoted(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    power: Name,
    key: &RowKey,
    children: Children<'_>,
) -> Result<(), Refusal> {
    let Some((field, Some(core_memory::ChildPick::Promote))) = children else {
        return Ok(());
    };
    let reach = crate::core_body::within_reach(cx, view, facts, power);
    if core_memory::children_of(view, key, field)
        .iter()
        .filter_map(|child| view.get(child))
        .any(|child| !reach.covers(&child.place))
    {
        return Err(Refusal::new(
            super::words::OUTSIDE_THE_PLACE,
            "a child the promote writes again sits beyond the caller's reach",
        ));
    }
    Ok(())
}

fn delete(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let key: RowKey = args(&delete_decl(), cx, input)?;
    not_another_notions(&key)?;
    let row = target_inside(view, cx, &key, true)?;
    not_a_packs_own(cx, facts, &key, &row, &DELETE)?;
    super::pack::text_update::owners_text_row(cx, view, facts, &key, Some(&row))?;
    delete_row(
        cx,
        view,
        facts,
        key,
        powers::DELETE,
        &DELETE,
        parent_field(facts, &row).map(|field| (field, None)),
    )
}

/// Need TASK-DEL: `memory.delete` with the person's pick ([`PickedRow`]), under the same power and the same checks;
/// each row a cascade takes is judged as its own delete, each child a promote writes again as a row within reach.
/// It can NOT reach a child the act's view does not give: such a row is neither taken nor written again.
fn delete_picked(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let PickedRow { key, pick } = args(&delete_picked_decl(), cx, input)?;
    not_another_notions(&key)?;
    let row = target_inside(view, cx, &key, true)?;
    not_a_packs_own(cx, facts, &key, &row, &DELETE_PICKED)?;
    super::pack::text_update::owners_text_row(cx, view, facts, &key, Some(&row))?;
    delete_row(
        cx,
        view,
        facts,
        key,
        powers::DELETE,
        &DELETE_PICKED,
        parent_field(facts, &row).map(|field| (field, pick)),
    )
}

/// "Delete one's own items" (ARCH-0043 `#delete-own-items`): a row the actor wrote, by the stamp.
// TRIAL[verbs-a-10]: a `VerbDecl` names one power, so "delete" and "delete one's own" are two verbs; whether a row is one's own is read from the stamp by the body.
fn delete_own(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let key: RowKey = args(&delete_own_decl(), cx, input)?;
    not_another_notions(&key)?;
    let row = target_inside(view, cx, &key, true)?;
    not_a_packs_own(cx, facts, &key, &row, &DELETE_OWN)?;
    super::pack::text_update::owners_text_row(cx, view, facts, &key, Some(&row))?;
    if row.stamp.who != cx.actor.id {
        return Err(Refusal::new(
            super::words::NOT_OWN_ROW,
            "the row was written by someone else",
        ));
    }
    delete_row(
        cx,
        view,
        facts,
        key,
        powers::DELETE_OWN,
        &DELETE_OWN,
        parent_field(facts, &row).map(|field| (field, None)),
    )
}

/// Memory's erase, TAKEN in one commit (card T11): the mark, the purge, the owed sweep and the
/// carry are one batch of Memory's, for the row and for every row the kinds in force declare as erased with it. Its output is the erase statement: Memory's half of what the
/// erase reaches (Replica's half, who else holds the bytes, is not here). When the row erased is a
/// person's, the same commit holds Check-in's one batch for that person (CK23) and Scope's line in
/// every roster that names them (SC5).
fn erase(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let key: RowKey = args(&erase_decl(), cx, input)?;
    let field = view.get(&key).and_then(|row| parent_field(facts, &row));
    erase_row(
        cx,
        view,
        facts,
        key,
        &ERASE,
        field.map(|field| (field, None)),
    )
}

/// Need TASK-DEL: `memory.erase` with the person's pick ([`PickedRow`]): a cascade takes the rows below into the one
/// erase case, each judged as its own erase; a promote writes each child again, judged as a row within reach. It can
/// NOT reach a child the act's view does not give.
fn erase_picked(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let PickedRow { key, pick } = args(&erase_picked_decl(), cx, input)?;
    let field = view.get(&key).and_then(|row| parent_field(facts, &row));
    erase_row(
        cx,
        view,
        facts,
        key,
        &ERASE_PICKED,
        field.map(|field| (field, pick)),
    )
}

/// The erase of the verb `verb`, whose name its entry of the vault's activity carries.
fn erase_row(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    key: RowKey,
    verb: &Name,
    children: Children<'_>,
) -> Result<CoreAnswer, Refusal> {
    not_another_notions(&key)?;
    // TRIAL[verbs-a-11]: a deleted row is gone with its place, so an erase of it cannot be held to the act's place; only the guarded effect fences it.
    // A row the caller is not shown is not the caller's to erase, and is answered before its place says it exists;
    // the Owner's erase reaches every row.
    core_memory::erase_target(view, &callers_value(view, cx, &key), &key)?;
    let found = view.get(&key);
    if let Some(row) = &found {
        inside_act_place(cx, &row.place)?;
    }
    super::pack::text_update::owners_text_row(cx, view, facts, &key, found.as_ref())?;
    let shown =
        |row: &RowKey| core_memory::erase_target(view, &callers_value(view, cx, row), row).is_ok();
    // The kinds handed in are the register in force on this machine, WHOLE: with a register cut down to one pack's
    // kinds an erase of a row whose kind is not in it takes what every kind of its table declares.
    judge_children(view, &shown, facts, &key, children)?;
    let wcx = write_context(cx, facts)?;
    let (statement, batch) = match children {
        None => core_memory::erase_taken_with(view, &facts.tables.kinds, &wcx, &key)?,
        Some((field, pick)) => core_memory::erase_with_children(
            view,
            &shown,
            &facts.tables.kinds,
            &wcx,
            &key,
            field,
            pick,
        )?,
    };
    judge_reach(cx, view, &shown, facts, powers::ERASE, &statement)?;
    judge_promoted(cx, view, facts, powers::ERASE, &key, children)?;
    for reached in &statement.reach {
        super::pack::text_update::owners_text_row(
            cx,
            view,
            facts,
            &reached.key,
            view.get(&reached.key).as_ref(),
        )?;
    }
    // What the erase names beside the rows: the large bytes they use (Memory's closure, asked over the same view).
    let large_bytes = core_memory::erased_with(
        view,
        &facts.tables.kinds,
        facts.large_bytes_of,
        &key,
        core_memory::Walk::Erase(core_memory::DERIVED_ON_ERASE),
    )
    .large_bytes;
    let mut erased = answer(
        &Erased {
            statement,
            large_bytes,
        },
        batch,
    );
    let person = found
        .filter(|row| row.kind == core_people::person::KIND_PERSON)
        .and_then(|_| core_base::fingerprint::Id::from_stored(&key.key));
    if let Some(person) = person {
        let (rosters, acts) =
            super::scope::roster_erasures(view, facts, person, cx.actor.id, cx.at);
        erased.batch = erased
            .batch
            .and(core_checkin::erase_person(
                view,
                core_people::PersonId(person),
            ))
            .and(rosters);
        erased.acts = acts;
    }
    // The erased id leaves every holders list (the row only named holders read), for EVERY erase of an entity's id,
    // whether or not a person's row is held here: the one condition the arriving side keeps too.
    if key.table == core_rows::memory::TABLE_ENTITY
        && let Some(id) = core_base::fingerprint::Id::from_stored(&key.key)
    {
        erased.batch = erased.batch.and(core_memory::holders_without(view, id));
    }
    // The ruling ERASE-WAIT: the erase's entry of the vault's activity, in the erase's own commit.
    let what = if person.is_some() {
        core_checkin::Erased::Person
    } else {
        core_checkin::Erased::Row(key.clone())
    };
    erased.batch = erased.batch.and(crate::core_body::erase_entry(
        cx,
        verb.clone(),
        what,
        person.map(core_people::PersonId),
    ));
    Ok(erased)
}

fn redact(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: Redaction = args(&redact_decl(), cx, input)?;
    let row = row_inside(view, cx, &a.key)?;
    super::pack::text_update::owners_text_row(cx, view, facts, &a.key, Some(&row))?;
    let kind = kind_decl(facts, &row.kind)?;
    let batch = core_memory::redact(view, kind, &write_context(cx, facts)?, &a.key, a.text)?;
    Ok(answer(&a.key, batch))
}

/// The report of an erase whose mark sits beyond the caller's reach is the answer for a row never erased (`WithinReach`).
fn read_erase(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    use core_memory::PresenceState as S;
    let key: RowKey = args(&read_erase_decl(), cx, input)?;
    let reach = crate::core_body::within_reach(cx, view, facts, powers::ERASE);
    let report = core_memory::erase_case(&reach, &key).map(|(stage, case)| EraseReport {
        stage,
        complete_in_vault: matches!(
            stage,
            S::ErasedCompleteInVault | S::ErasedClosedWithRemovedMachine
        ),
        case,
    });
    Ok(read_answer(&report))
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<PutRecordInput>(F_NEW_RECORD);
    w.form::<PutEntityInput>(F_NEW_ENTITY);
    // The splice of the old form or the whole text replaced: its bytes read the old form's as that splice.
    w.form::<DocumentEditForm>(F_DOCUMENT_EDIT);
    w.form::<DocumentEdited>(F_DOCUMENT_EDITED);
    w.form::<StateClaimInput>(F_NEW_CLAIM);
    w.form::<SupersedeClaimInput>(F_NEWER_CLAIM);
    w.form::<ClaimRef>(F_CLAIM_REF);
    settlement::forms(w);
    w.form::<PutEdgeInput>(F_NEW_EDGE);
    w.form::<SetEdgeWeightInput>(F_EDGE_WEIGHT);
    w.form::<RowKey>(F_ROW_KEY);
    w.form::<PickedRow>(F_PICKED_ROW);
    // A row the reader is not shown reads as none.
    w.form::<Option<SeenRow>>(F_SEEN_ROW);
    w.form::<Vec<SeenRow>>(F_SEEN_ROWS);
    w.form::<KindSelection>(F_KIND_SELECTION);
    w.form::<TableSelection>(F_TABLE_SELECTION);
    w.form::<TimeSelection>(F_TIME_SELECTION);
    w.form::<EntityId>(F_ENTITY_ID);
    w.form::<Option<String>>(F_DOCUMENT_TEXT);
    // The old form or a slice of the text: its bytes read the old form's as the whole text.
    w.form::<DocumentReadForm>(F_DOCUMENT_AT);
    w.form::<Option<DocumentSeen>>(F_DOCUMENT_SEEN);
    w.form::<SearchQuery>(F_SEARCH_QUERY);
    w.form::<Vec<SearchHit>>(F_SEARCH_HITS);
    w.form::<()>(F_NOTHING);
    w.form::<Option<VectorCounts>>(F_VECTOR_COUNTS);
    w.form::<Redaction>(F_REDACTION);
    w.form::<Erased>(F_ERASE_STATEMENT);
    w.form::<Option<EraseReport>>(F_ERASE_REPORT);
    // One row (`Some`) or every row (`None`).
    w.form::<Option<RowKey>>(F_OWNER_ACCESS_ASK);
    w.form::<Vec<core_rows::memory::OwnerAccess>>(F_OWNER_ACCESS_RECORDS);
    w.form::<OpenHeldArgs>(F_OPEN_HELD_ASK);
    w.form::<OpenHeldDone>(F_OPEN_HELD_DONE);
    commit::forms(w);
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Bench, KIND_NOTE, id, output, world};
    use super::*;
    use core_grant::HolderPerson;
    use core_memory::shapes::KIND_CLAIM;
    use core_memory::{BeliefState, ClaimBody, PresenceState, presence};
    use core_people::PersonKind;
    use core_rows::memory::RecordBody;
    use core_rows::scope::{Axis, Moment, Place};
    use core_rows::store::BlobHash;

    fn record_input(text: &str, source: Source) -> PutRecordInput {
        PutRecordInput {
            kind: core_memory::shapes::KIND_RECORD,
            text: text.into(),
            fields: BTreeMap::new(),
            source,
            level: 0,
            written_from: Vec::new(),
            // An origin of its own, never the content (Memory's rule of ids): the text's bytes, each moved by one.
            origin: text.bytes().map(|b| b.wrapping_add(1)).collect(),
            occurred: None,
        }
    }

    fn project(name: &str) -> Place {
        Place {
            project: Axis::One(id(name)),
            ..world()
        }
    }

    #[test]
    fn a_record_is_kept_and_read_back_by_id_kind_place_time_and_search() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        // Ana is the Owner: the Gate hands her a scope over this world. A person with no Grant and no seat is handed nothing.
        b.owner(ana);
        let put = b
            .call(
                &PUT_RECORD,
                ana,
                project("garden"),
                &record_input("tomatoes ripen in july", Source::UserStated),
            )
            .unwrap();
        let key: RowKey = output(&put);
        // The row as Memory's own tests expect it: the body, the writer from the actor, the place of the act.
        let row = b.view().get(&key).expect("the record is in the store");
        let body: RecordBody = row.read().unwrap();
        assert_eq!(body.writer.id, ana.id);
        assert_eq!(body.writer.class, core_rows::memory::WriterClass::Human);
        assert_eq!(row.place, project("garden"));
        assert_eq!(
            row.stamp.who, ana.id,
            "the writer is the stamp's who (memory-1)"
        );

        let by_id: Option<SeenRow> =
            output(&b.call(&READ_ROW, ana, project("garden"), &key).unwrap());
        assert_eq!(by_id.map(|s| s.key), Some(key.clone()));
        let kind = KindSelection {
            kind: core_memory::shapes::KIND_RECORD,
            limit: 0,
        };
        let by_kind: Vec<SeenRow> = output(
            &b.call(&READ_BY_KIND, ana, project("garden"), &kind)
                .unwrap(),
        );
        assert_eq!(by_kind.len(), 1);
        let table = TableSelection {
            table: core_rows::memory::TABLE_RECORD,
            limit: 0,
        };
        let by_place: Vec<SeenRow> = output(
            &b.call(&READ_BY_PLACE, ana, project("garden"), &table)
                .unwrap(),
        );
        assert_eq!(by_place.len(), 1);
        let elsewhere: Vec<SeenRow> = output(
            &b.call(&READ_BY_PLACE, ana, project("kitchen"), &table)
                .unwrap(),
        );
        assert!(
            elsewhere.is_empty(),
            "a read at another place sees nothing of this one"
        );
        let time = TimeSelection {
            table: core_rows::memory::TABLE_RECORD,
            written: Window {
                from: Some(Moment(100)),
                until: None,
            },
            limit: 0,
        };
        let later: Vec<SeenRow> = output(
            &b.call(&READ_BY_TIME, ana, project("garden"), &time)
                .unwrap(),
        );
        assert!(later.is_empty(), "nothing was written after moment 100");
        let query = SearchQuery {
            words: Some("tomatoes".into()),
            vector: None,
            tables: Vec::new(),
            limit: 5,
            inside: Vec::new(),
        };
        let hits: Vec<SearchHit> =
            output(&b.call(&SEARCH, ana, project("garden"), &query).unwrap());
        assert_eq!(
            hits.iter().map(|h| h.key.clone()).collect::<Vec<_>>(),
            vec![key]
        );
    }

    /// A caller says when what a record tells of occurred, and the stamp of the write says when the vault learned it. The
    /// arguments of a caller from before the moment, seven fields and no byte after them, are the form of a record that
    /// names none, and are read as it. A moment cut short is refused, not taken for none.
    #[test]
    fn a_record_is_put_with_when_it_occurred_and_a_caller_from_before_the_field_still_puts_one() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        b.owner(ana);
        let undated = record_input("the kettle is on", Source::UserStated);
        let dated = PutRecordInput {
            occurred: Some(Moment(1_546_300_800_000)),
            ..record_input("we met in the snow", Source::UserStated)
        };
        let a = undated.clone();
        let seven = (
            a.kind,
            a.text,
            a.fields,
            a.source,
            a.level,
            a.written_from,
            a.origin,
        );
        let before = postcard::to_allocvec(&seven).unwrap();
        assert_eq!(postcard::to_allocvec(&undated).unwrap(), before);
        let bytes = postcard::to_allocvec(&dated).unwrap();
        for (args, occurred) in [(before, None), (bytes.clone(), dated.occurred)] {
            let put = b.call_raw(&PUT_RECORD, ana, world(), args).unwrap();
            let row = b
                .view()
                .get(&output(&put))
                .expect("the record is in the store");
            assert_eq!(row.read::<RecordBody>().unwrap().occurred, occurred);
            assert_eq!(row.stamp.when, b.now(), "learned when it was written");
        }
        let cut = bytes[..bytes.len() - 1].to_vec();
        let refused = b.call_raw(&PUT_RECORD, ana, world(), cut).unwrap_err();
        assert_eq!(refused.word, super::super::words::INPUT_UNREADABLE);
    }

    /// A question of four fields, as every caller wrote it before the places were there, reads as one that names none;
    /// one that names none is still written as those bytes; and places that are named come through.
    #[test]
    fn a_search_that_names_no_place_is_the_bytes_it_was_before_there_were_places() {
        let four: (Option<String>, Option<Vec<f32>>, Vec<Name>, u32) = (
            Some("tomatoes".into()),
            None,
            vec![core_rows::memory::TABLE_RECORD],
            5,
        );
        let everywhere = SearchQuery {
            words: four.0.clone(),
            vector: None,
            tables: four.2.clone(),
            limit: four.3,
            inside: Vec::new(),
        };
        let read = |bytes: &[u8]| postcard::from_bytes::<SearchQuery>(bytes).unwrap();
        assert_eq!(read(&encode(&four)), everywhere);
        assert_eq!(encode(&everywhere), encode(&four));
        let narrowed = SearchQuery {
            inside: vec![project("garden"), project("kitchen")],
            ..everywhere
        };
        assert_eq!(read(&encode(&narrowed)), narrowed);
    }

    #[test]
    fn an_entity_and_its_document_are_kept_and_read_back() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        // The Owner, so the read of the document is under a scope the Gate hands.
        b.owner(ana);
        let new = PutEntityInput {
            kind: KIND_NOTE,
            origin: b"origin-1".to_vec(),
            label: "plan".into(),
            fields: BTreeMap::new(),
            level: 0,
            written_from: Vec::new(),
        };
        let key: RowKey = output(&b.call(&PUT_ENTITY, ana, world(), &new).unwrap());
        let entity = EntityId::of(&[KIND_NOTE.as_str().as_bytes(), b"origin-1"]);
        assert_eq!(key, entity_key(entity));
        let edit = EditDocumentInput {
            entity,
            offset: 0,
            remove: 0,
            insert: "sow beans".into(),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        b.call(&EDIT_DOCUMENT, ana, world(), &edit).unwrap();
        let text: Option<String> = output(&b.call(&READ_DOCUMENT, ana, world(), &entity).unwrap());
        assert_eq!(text.as_deref(), Some("sow beans"));
    }

    /// Task tk1: `memory.read_row` and `memory.search` serve an entity with the version its document's head reads at
    /// now, after each edit, as `memory.read_document_at` with no `at` gives it; the stored row keeps the version it
    /// was put with, a pin of an older edit still reads its own text, and a row that is no entity is served as stored.
    #[test]
    fn a_read_row_and_a_search_hit_name_the_head_of_the_document_as_it_stands() {
        use core_rows::document::{DocumentId, Version};
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        b.owner(ana);
        let new = PutEntityInput {
            kind: KIND_NOTE,
            origin: b"origin-head".to_vec(),
            label: "plan".into(),
            fields: BTreeMap::new(),
            level: 0,
            written_from: Vec::new(),
        };
        let key: RowKey = output(&b.call(&PUT_ENTITY, ana, world(), &new).unwrap());
        let entity = EntityId::of(&[KIND_NOTE.as_str().as_bytes(), b"origin-head"]);
        let stored = b.view().get(&key).expect("the entity is kept");
        let named = |row: &Row| {
            row.read::<EntityBody>()
                .expect("an entity body")
                .text_version
        };
        assert_eq!(named(&stored), None, "the entity was put with no text");
        let head = |b: &mut Bench, at: Option<Version>| -> DocumentSeen {
            let asked = DocumentAt {
                document: DocumentId::head(entity),
                at,
            };
            output::<Option<DocumentSeen>>(
                &b.call(&READ_DOCUMENT_AT, ana, world(), &asked).unwrap(),
            )
            .expect("the document reads")
        };
        let served = |b: &mut Bench| -> (Row, Row) {
            let row: Option<SeenRow> = output(&b.call(&READ_ROW, ana, world(), &key).unwrap());
            let query = SearchQuery {
                words: Some("beans".into()),
                vector: None,
                tables: vec![core_rows::memory::TABLE_ENTITY],
                limit: 0,
                inside: Vec::new(),
            };
            let hits: Vec<SearchHit> = output(&b.call(&SEARCH, ana, world(), &query).unwrap());
            let [hit] = &hits[..] else {
                panic!("one hit: {hits:?}")
            };
            assert_eq!(hit.key, key);
            (row.expect("the entity is shown").row, hit.row.clone())
        };
        let mut pins = Vec::new();
        for text in [
            "sow beans",
            "sow beans in rows",
            "sow beans in rows, then water",
        ] {
            let edit = DocumentEditForm::replace(
                entity,
                text.into(),
                None,
                Source::UserStated,
                Vec::new(),
            );
            let edited: DocumentEdited =
                output(&b.call(&EDIT_DOCUMENT, ana, world(), &edit).unwrap());
            let now = head(&mut b, None);
            assert_eq!(now.text, text);
            assert_eq!(edited.version.as_ref(), Some(&now.version));
            let (row, hit) = served(&mut b);
            assert_eq!(row, hit, "a read of the row and a hit serve one copy");
            assert_eq!(
                named(&row),
                Some(now.version.clone()),
                "the head as it stands, not the stored name"
            );
            assert!(row.readers.is_none());
            assert_eq!(
                b.view().get(&key),
                Some(stored.clone()),
                "an edit leaves the stored row as it was put"
            );
            pins.push((now.version, text));
        }
        for (pin, text) in pins {
            assert_eq!(
                head(&mut b, Some(pin)).text,
                text,
                "a cited pin reads its own text"
            );
        }
        // A record is served as stored, its bytes unchanged.
        let record: RowKey = output(
            &b.call(
                &PUT_RECORD,
                ana,
                world(),
                &record_input("beans are up", Source::UserStated),
            )
            .unwrap(),
        );
        let seen: Option<SeenRow> = output(&b.call(&READ_ROW, ana, world(), &record).unwrap());
        let kept = b.view().get(&record).expect("the record is kept");
        assert_eq!(
            seen.expect("the record is shown").row,
            kept.with_readers(None)
        );
    }

    /// Row hole-doc-replace: the whole text replaced in one call at the pin read, shorter and then longer, reads
    /// exactly the new text, and the edit's answer and the read say the length of the whole text; the bytes of the old
    /// form are the splice they were; a replace at an older pin keeps what was written after it.
    #[test]
    fn a_document_is_replaced_whole_at_its_pin_and_says_its_length() {
        use core_rows::document::DocumentId;
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        b.owner(ana);
        let new = PutEntityInput {
            kind: KIND_NOTE,
            origin: b"origin-replace".to_vec(),
            label: "plan".into(),
            fields: BTreeMap::new(),
            level: 0,
            written_from: Vec::new(),
        };
        b.call(&PUT_ENTITY, ana, world(), &new).unwrap();
        let entity = EntityId::of(&[KIND_NOTE.as_str().as_bytes(), b"origin-replace"]);
        let first =
            "the first plan: read each receipt, keep every line, ask when a page is unclear";
        let splice = EditDocumentInput {
            entity,
            offset: 0,
            remove: 0,
            insert: first.into(),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let one: DocumentEdited = output(&b.call(&EDIT_DOCUMENT, ana, world(), &splice).unwrap());
        assert_eq!(
            (one.chars, one.bytes),
            (Some(first.chars().count() as u64), Some(first.len() as u64)),
            "the old form's answer says the length"
        );
        let read = |b: &mut Bench, at: Option<core_rows::document::Version>| -> DocumentSeen {
            output::<Option<DocumentSeen>>(
                &b.call(
                    &READ_DOCUMENT_AT,
                    ana,
                    world(),
                    &DocumentAt {
                        document: DocumentId::head(entity),
                        at,
                    },
                )
                .unwrap(),
            )
            .expect("the document reads")
        };
        let mut pin = one.version.clone();
        for text in [
            "shorter",
            "\u{8a2d}\u{8a08}: the plan, longer than the first by a good many words, and with two kanji in it",
        ] {
            let replace = DocumentEditForm::replace(
                entity,
                text.into(),
                pin.clone(),
                Source::UserStated,
                Vec::new(),
            );
            let edited: DocumentEdited =
                output(&b.call(&EDIT_DOCUMENT, ana, world(), &replace).unwrap());
            assert!(
                edited.pin.is_some() && edited.version != pin,
                "a replace answers a pin of its own"
            );
            let seen = read(&mut b, edited.version.clone());
            assert_eq!(
                seen.text, text,
                "the read at the replace's pin is the new text"
            );
            assert_eq!(
                (seen.chars, seen.bytes),
                (text.chars().count() as u64, text.len() as u64)
            );
            assert_eq!(
                (edited.chars, edited.bytes),
                (Some(seen.chars), Some(seen.bytes))
            );
            pin = edited.version;
        }
        // An edit after the pin, then a replace at that pin: what was written after it stays, by the document's rule.
        let now = read(&mut b, None);
        let tail = EditDocumentInput {
            entity,
            offset: now.chars as usize,
            remove: 0,
            insert: " (kept)".into(),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        b.call(&EDIT_DOCUMENT, ana, world(), &tail).unwrap();
        let late = DocumentEditForm::replace(
            entity,
            "renewed".into(),
            pin,
            Source::UserStated,
            Vec::new(),
        );
        let merged: DocumentEdited = output(&b.call(&EDIT_DOCUMENT, ana, world(), &late).unwrap());
        assert_eq!(read(&mut b, merged.version).text, "renewed (kept)");
        // At no pin, the text as it stands is replaced.
        let whole = DocumentEditForm::replace(
            entity,
            "as it stands".into(),
            None,
            Source::UserStated,
            Vec::new(),
        );
        let last: DocumentEdited = output(&b.call(&EDIT_DOCUMENT, ana, world(), &whole).unwrap());
        assert_eq!(read(&mut b, None).text, "as it stands");
        assert_eq!(last.chars, Some(12));
    }

    #[test]
    fn a_newer_claim_stands_beside_the_old_one_which_is_closed() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        // A caller is shown the row it moves (a row a caller is not shown is not the caller's to write).
        b.owner(ana);
        let new = PutEntityInput {
            kind: KIND_NOTE,
            origin: b"origin-2".to_vec(),
            label: "bob".into(),
            fields: BTreeMap::new(),
            level: 0,
            written_from: Vec::new(),
        };
        b.call(&PUT_ENTITY, ana, world(), &new).unwrap();
        let bob = EntityId::of(&[KIND_NOTE.as_str().as_bytes(), b"origin-2"]);
        let claim = |value: &str, origin: &str| StateClaimInput {
            kind: KIND_CLAIM,
            subject: bob,
            predicate: Name::new("memory.trial_lives_in"),
            value: value.into(),
            holds: Window::ALWAYS,
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: 0,
            written_from: Vec::new(),
            origin: origin.as_bytes().to_vec(),
        };
        let old_key: RowKey = output(
            &b.call(&STATE_CLAIM, ana, world(), &claim("lisbon", "first"))
                .unwrap(),
        );
        let old_id = core_memory::claim_id(bob, &Name::new("memory.trial_lives_in"), b"first");
        let newer = SupersedeClaimInput {
            old: old_id,
            claim: claim("porto", "second"),
        };
        let new_key: RowKey = output(&b.call(&SUPERSEDE_CLAIM, ana, world(), &newer).unwrap());
        let old: ClaimBody = b.view().get(&old_key).unwrap().read().unwrap();
        let new: ClaimBody = b.view().get(&new_key).unwrap().read().unwrap();
        assert_eq!(
            old.belief,
            BeliefState::Replaced,
            "the old claim is closed in place (ME-1)"
        );
        assert_eq!(old.value, "lisbon", "and keeps its content");
        assert_eq!(new.supersedes, Some(old_id));
        let withdraw = ClaimRef {
            subject: bob,
            id: core_memory::claim_id(bob, &Name::new("memory.trial_lives_in"), b"second"),
        };
        b.call(&WITHDRAW_CLAIM, ana, world(), &withdraw).unwrap();
        let withdrawn: ClaimBody = b.view().get(&new_key).unwrap().read().unwrap();
        assert_eq!(withdrawn.belief, BeliefState::Withdrawn);
    }

    #[test]
    fn archive_restore_and_delete_move_a_row_as_memory_says() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        // A caller is shown the row it moves (a row a caller is not shown is not the caller's to write).
        b.owner(ana);
        let dreamer = b.person("dreamer", PersonKind::Agent);
        let key: RowKey = output(
            &b.call(
                &PUT_RECORD,
                ana,
                world(),
                &record_input("a note", Source::Observed),
            )
            .unwrap(),
        );
        b.call(&ARCHIVE, ana, world(), &key).unwrap();
        assert_eq!(presence(&b.view(), &key), Some(PresenceState::Archived));
        let hidden: Option<SeenRow> = output(&b.call(&READ_ROW, ana, world(), &key).unwrap());
        assert!(hidden.is_none(), "an archived row is not shown");
        b.call(&RESTORE, ana, world(), &key).unwrap();
        assert_eq!(presence(&b.view(), &key), Some(PresenceState::Shown));
        // The dreamer is shown nothing of ana's row: its delete is answered as for a row that is not there.
        assert_eq!(
            b.call(&DELETE_OWN, dreamer, world(), &key)
                .unwrap_err()
                .word,
            core_memory::words::NO_SUCH_ROW
        );
        b.call(&DELETE_OWN, ana, world(), &key).unwrap();
        assert_eq!(presence(&b.view(), &key), Some(PresenceState::Deleted));
        assert!(b.view().get(&key).is_none());
    }

    /// Join line B7: a person's delete of their own row takes what goes with it, and a row that goes with it
    /// which someone else wrote refuses the whole delete: nothing of it lands.
    #[test]
    fn an_own_delete_that_reaches_a_row_someone_else_wrote_is_refused_whole() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let ben = b.person("ben", PersonKind::Human);
        let entity = |origin: &[u8]| PutEntityInput {
            kind: KIND_NOTE,
            origin: origin.to_vec(),
            label: "plan".into(),
            fields: BTreeMap::new(),
            level: 0,
            written_from: Vec::new(),
        };
        let claim = |subject: EntityId| StateClaimInput {
            kind: KIND_CLAIM,
            subject,
            predicate: Name::new("memory.trial_lives_in"),
            value: "porto".into(),
            holds: Window::ALWAYS,
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: 0,
            written_from: Vec::new(),
            origin: b"a claim".to_vec(),
        };
        let shared: RowKey = output(
            &b.call(&PUT_ENTITY, ana, world(), &entity(b"shared"))
                .unwrap(),
        );
        // A claim is a write on its subject: ben is shown the entity he states a claim about (the bench's Owner, then).
        b.owner(ben);
        let bens: RowKey = output(
            &b.call(
                &STATE_CLAIM,
                ben,
                world(),
                &claim(EntityId::of(&[KIND_NOTE.as_str().as_bytes(), b"shared"])),
            )
            .unwrap(),
        );
        // A caller is shown the row it moves (a row a caller is not shown is not the caller's to write).
        b.owner(ana);
        assert_eq!(
            b.call(&DELETE_OWN, ana, world(), &shared).unwrap_err().word,
            super::super::words::NOT_OWN_ROW,
            "the claim about it is another person's"
        );
        assert!(
            b.view().get(&shared).is_some() && b.view().get(&bens).is_some(),
            "nothing of the refused delete landed"
        );

        let alone: RowKey = output(
            &b.call(&PUT_ENTITY, ana, world(), &entity(b"alone"))
                .unwrap(),
        );
        let own: RowKey = output(
            &b.call(
                &STATE_CLAIM,
                ana,
                world(),
                &claim(EntityId::of(&[KIND_NOTE.as_str().as_bytes(), b"alone"])),
            )
            .unwrap(),
        );
        b.call(&DELETE_OWN, ana, world(), &alone).unwrap();
        assert!(
            b.view().get(&alone).is_none() && b.view().get(&own).is_none(),
            "her own row goes with her own claim about it"
        );
    }

    #[test]
    fn erase_gives_the_first_commit_and_the_statement() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        // A caller is shown the row it moves (a row a caller is not shown is not the caller's to write).
        b.owner(ana);
        let source: RowKey = output(
            &b.call(
                &PUT_RECORD,
                ana,
                world(),
                &record_input("secret", Source::Observed),
            )
            .unwrap(),
        );
        let mut derived = record_input("summary of secret", Source::Inferred);
        derived.written_from = vec![source.clone()];
        let derived: RowKey = output(&b.call(&PUT_RECORD, ana, world(), &derived).unwrap());
        // Join line B8: the statement names the large bytes the reached rows use, each once, and no other row's.
        let (of_the_source, of_the_derived, of_another) = (
            BlobHash::of(b"a scan"),
            BlobHash::of(b"a summary's chart"),
            BlobHash::of(b"another row's"),
        );
        let other: RowKey = output(
            &b.call(
                &PUT_RECORD,
                ana,
                world(),
                &record_input("unrelated", Source::Observed),
            )
            .unwrap(),
        );
        b.uses_large_bytes(&source, of_the_source);
        b.uses_large_bytes(&derived, of_the_derived);
        b.uses_large_bytes(&other, of_another);
        let answer = b.call(&ERASE, ana, world(), &source).unwrap();
        let Erased {
            statement,
            mut large_bytes,
        } = output(&answer);
        large_bytes.sort();
        let mut named = vec![of_the_source, of_the_derived];
        named.sort();
        assert_eq!(
            large_bytes, named,
            "the large bytes of the rows the erase reaches, and no other row's"
        );
        assert_eq!(statement.asked, source);
        assert!(
            statement.keys().contains(&derived),
            "the row derived from it is in the reach"
        );
        // Card T11: the erase is taken in its one commit; nothing is left for a second one.
        assert_eq!(
            presence(&b.view(), &source),
            Some(PresenceState::ErasedSweepOwed)
        );
        assert!(
            b.view().get(&source).is_none() && b.view().get(&derived).is_none(),
            "no read gives a reached row after the commit"
        );
        assert!(
            b.store
                .markers(&core_memory::words::WORK_ERASE_PURGE)
                .is_empty(),
            "no purge is owed: it was in the erase's commit"
        );
        assert!(
            !b.store
                .markers(&core_memory::words::WORK_ERASE_SWEEP)
                .is_empty(),
            "the sweep is owed by the same commit"
        );
        let report: Option<EraseReport> =
            output(&b.call(&READ_ERASE, ana, world(), &source).unwrap());
        let report = report.expect("the erase has a case");
        assert_eq!(report.stage, PresenceState::ErasedSweepOwed);
        assert!(!report.complete_in_vault, "taken is not complete");
        assert_eq!(report.case.reach, statement.keys());
    }

    /// Cards T11, CK23 and SC5: the erase of a person's row is ONE commit that holds Memory's erase,
    /// Check-in's batch for that person and Scope's line in every roster that names them.
    #[test]
    fn the_erase_of_a_person_joins_check_ins_batch_and_scopes_roster_lines_in_its_one_commit() {
        use super::super::scope::{ADD_TO_ROOM, MAKE_ROOM, Nothing, RoomAdd};
        use core_checkin::{Author, Mode, ModeRow, RowChange, Subject, Whom};
        let mut b = Bench::new();
        let first = b.person("first", PersonKind::Human);
        let second = b.person("second", PersonKind::Human);
        let gone = core_people::PersonId(second.id);
        b.apply(
            first.id,
            core_people::person::first_person(gone, PersonKind::Human, "second", world()),
        )
        .unwrap();
        let room: core_base::fingerprint::Id =
            output(&b.call(&MAKE_ROOM, first, world(), &Nothing).unwrap());
        let add = RoomAdd {
            room,
            who: second.id,
            history: core_scope::log::History::Full,
            role: None,
        };
        b.call(&ADD_TO_ROOM, first, world(), &add).unwrap();
        let (about, at, whom, author) = (
            Subject::Class(core_checkin::classes::ERASE),
            core_grant::Reach::At(world()),
            Whom::Everyone,
            Author::OwnerLoosening(gone),
        );
        let row = ModeRow {
            id: core_checkin::mode_row_id(&about, &at, &whom, &author),
            about,
            at,
            whom,
            mode: Mode::AskWhenUnsure,
            author,
        };
        let written = core_checkin::write_row(&b.view(), &RowChange::Put(row), world()).unwrap();
        b.apply(first.id, written).unwrap();

        let key = RowKey::by_id(core_rows::memory::TABLE_ENTITY, second.id);
        b.call(&ERASE, first, world(), &key)
            .expect("the erase of the person's row");
        assert!(b.view().get(&key).is_none(), "Memory's erase is taken");
        assert!(
            core_checkin::read_mode_rows(&b.view())
                .rows
                .iter()
                .all(|r| r.author.person() != gone),
            "no row of Check-in speaks under the person's id"
        );
        assert_eq!(
            b.call(&ADD_TO_ROOM, first, world(), &add).unwrap_err().word,
            core_scope::words::PERSON_ERASED,
            "no add brings them back"
        );
    }

    /// A read door of the core (gate G1, the twin vaults): the report of an erase whose mark sits beyond the caller's
    /// reach is, byte for byte, the answer for a row that was never erased. Within reach the case is reported: at the
    /// row's place, and from anywhere to the Owner.
    #[test]
    fn an_erase_out_of_reach_is_reported_exactly_as_one_never_asked() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let reader = b.person("reader", PersonKind::Human);
        let erased: RowKey = output(
            &b.call(
                &PUT_RECORD,
                ana,
                world(),
                &record_input("secret", Source::Observed),
            )
            .unwrap(),
        );
        let kept: RowKey = output(
            &b.call(
                &PUT_RECORD,
                ana,
                world(),
                &record_input("kept", Source::Observed),
            )
            .unwrap(),
        );
        // The Owner erases it: ana is shown nothing at the bench, and a row a caller is not shown is not the caller's to erase.
        b.call(&ERASE, owner, world(), &erased).unwrap();
        let elsewhere = Place::whole_world(id("another world"));
        let mut report =
            |who, place, key: &RowKey| b.call(&READ_ERASE, who, place, key).map(|a| a.output);
        let out_of_reach = report(reader, elsewhere, &erased);
        assert_eq!(
            out_of_reach,
            report(reader, elsewhere, &kept),
            "out of reach equals never erased"
        );
        let within = report(ana, world(), &erased);
        assert!(
            within.is_ok() && within != out_of_reach,
            "within reach the case is reported"
        );
        assert_eq!(
            report(owner, elsewhere, &erased),
            within,
            "the Owner's Grant reaches it from anywhere"
        );
    }

    #[test]
    fn put_edge_indexes_in_graph_defaults_weight_and_set_edge_weight_updates_index() {
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let editor = b.person("editor", PersonKind::Human);
        let place = world();
        let give = core_grant::fold::Give {
            holder: editor,
            role: Some(core_decls::grant::roles::MEMBER),
            powers: Default::default(),
            reach: core_grant::Reach::At(place),
            kind: core_grant::GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        let (part, rows) = core_grant::rows::apply_on_one_machine(
            &b.view(),
            &b.folded.grant,
            owner.as_person(),
            &core_grant::fold::act_kinds::GIVE,
            &core_grant::fold::payload(&give),
            id("give-editor"),
            b.now(),
            &b.folded.people,
            &core_grant::default_role_table(),
            &core_scope::ParentChain::alone(place),
            &place,
        )
        .expect("grant member to editor");
        b.folded.grant = part.into();
        b.apply(owner.id, rows).unwrap();

        let put_ent = |b: &mut Bench, tag: &str| -> EntityId {
            let input = PutEntityInput {
                kind: core_memory::KIND_CONTACT,
                origin: format!("id-{tag}").into_bytes(),
                label: format!("entity {tag}"),
                fields: BTreeMap::new(),
                level: 0,
                written_from: Vec::new(),
            };
            let key: RowKey = output(&b.call(&PUT_ENTITY, owner, place, &input).unwrap());
            EntityId(core_base::fingerprint::Id::from_stored(&key.key).unwrap())
        };
        let a = put_ent(&mut b, "alpha");
        let beta = put_ent(&mut b, "beta");
        let gamma = put_ent(&mut b, "gamma");

        // Omitted weight defaults to 1.0 and writes memory.edge + memory.index.graph.edge.
        let ab_ans = b
            .call(
                &PUT_EDGE,
                owner,
                place,
                &PutEdgeInput {
                    from: a,
                    to: beta,
                    relation: Name::new("garden.links"),
                    weight: None,
                    level: 0,
                    written_from: Vec::new(),
                },
            )
            .unwrap();
        let ab: RowKey = output(&ab_ans);
        assert_eq!(ab, edge_key(a, beta, &Name::new("garden.links")));
        assert!(
            ab_ans
                .batch
                .wants
                .iter()
                .any(|w| matches!(w, core_rows::store::Want::Put(d) if d.key.table == core_memory::index::TABLE_EDGE)),
            "memory.put_edge writes memory.index.graph.edge entries"
        );
        let stored_ab: EdgeBody = b.view().get(&ab).unwrap().read().unwrap();
        assert_eq!(stored_ab.weight, 1.0);
        assert_eq!(stored_ab.writer.id, owner.id);
        assert_eq!(
            stored_ab.writer.class,
            core_rows::memory::WriterClass::Human
        );

        // Second edge with explicit weight 4.0 ranks gamma above beta in a 1-hop walk from alpha.
        let ag: RowKey = output(
            &b.call(
                &PUT_EDGE,
                owner,
                place,
                &PutEdgeInput {
                    from: a,
                    to: gamma,
                    relation: Name::new("garden.links"),
                    weight: Some(4.0),
                    level: 0,
                    written_from: Vec::new(),
                },
            )
            .unwrap(),
        );
        assert_eq!(ag, edge_key(a, gamma, &Name::new("garden.links")));

        let scope = b.scope_the_gate_hands(&owner, &place);
        let walk_score = |b: &Bench, target: EntityId| -> f32 {
            core_memory::index::graph_walk(&b.view(), &scope, &[a.0], 1)
                .into_iter()
                .find(|(node, _)| *node == target.0)
                .map_or(0.0, |(_, w)| w)
        };
        assert!(
            walk_score(&b, gamma) > walk_score(&b, beta),
            "before reweighting, weight 4.0 outweighs default 1.0"
        );

        // Non-finite weights are refused before touching the store.
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let err = b
                .call(
                    &PUT_EDGE,
                    owner,
                    place,
                    &PutEdgeInput {
                        from: beta,
                        to: gamma,
                        relation: Name::new("garden.bad"),
                        weight: Some(bad),
                        level: 0,
                        written_from: Vec::new(),
                    },
                )
                .unwrap_err();
            assert_eq!(err.word, core_memory::words::WEIGHT_NOT_FINITE);
            let err = b
                .call(
                    &SET_EDGE_WEIGHT,
                    owner,
                    place,
                    &SetEdgeWeightInput {
                        key: ab.clone(),
                        weight: bad,
                    },
                )
                .unwrap_err();
            assert_eq!(err.word, core_memory::words::WEIGHT_NOT_FINITE);
        }

        // Another authorized writer reweights alpha -> beta in place; original writer stays intact
        // and the graph index reflects the new weight immediately.
        let reweighted = b
            .call(
                &SET_EDGE_WEIGHT,
                editor,
                place,
                &SetEdgeWeightInput {
                    key: ab.clone(),
                    weight: 16.0,
                },
            )
            .unwrap();
        assert_eq!(output::<RowKey>(&reweighted), ab);
        let updated: EdgeBody = b.view().get(&ab).unwrap().read().unwrap();
        assert_eq!(updated.weight, 16.0);
        assert_eq!(updated.writer.id, owner.id);
        assert!(
            walk_score(&b, beta) > walk_score(&b, gamma),
            "after reweighting to 16.0, beta outweighs gamma"
        );

        // Confirm memory.delete already takes an edge's RowKey and removes its graph index entries.
        b.call(&DELETE, owner, place, &ab).unwrap();
        assert!(b.view().get(&ab).is_none());
        assert_eq!(walk_score(&b, beta), 0.0);
    }

    #[test]
    fn put_edge_and_set_edge_weight_hide_unshown_endpoints_and_pack_edge_kinds() {
        let core = super::super::testing::core_declaration();
        let pack_name = Name::new("graphpack");
        let pack_edge_kind = Name::new("graphpack.edge");
        let mut pack_decl = core_pack_api::Declaration::new(
            pack_name.clone(),
            core_pack_api::Version::new(0, 1, 0),
        );
        let mut kd = core_rows::store::KindDecl::new(
            pack_edge_kind.clone(),
            TABLE_EDGE,
            core_rows::store::Shape::Table,
        );
        kd.indexed.graph = true;
        pack_decl.kinds.push(kd);

        // Build bench with both core and pack_decl in tables.
        let mut b = Bench::of(&core);
        b.tables = crate::core_body::part_a::testing::put_together(&core, &[pack_decl]).unwrap();

        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let member = b.person("member", PersonKind::Human);
        let open_place = Place {
            facet: Axis::One(id("garden-facet")),
            ..world()
        };
        let secret_place = Place {
            facet: Axis::One(id("cellar-facet")),
            ..world()
        };

        // Give member access ONLY to garden, NOT cellar.
        let give = core_grant::fold::Give {
            holder: member,
            role: Some(core_decls::grant::roles::MEMBER),
            powers: Default::default(),
            reach: core_grant::Reach::At(open_place),
            kind: core_grant::GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        let (part, rows) = core_grant::rows::apply_on_one_machine(
            &b.view(),
            &b.folded.grant,
            owner.as_person(),
            &core_grant::fold::act_kinds::GIVE,
            &core_grant::fold::payload(&give),
            id("give-member-garden"),
            b.now(),
            &b.folded.people,
            &core_grant::default_role_table(),
            &core_scope::ParentChain::alone(open_place),
            &open_place,
        )
        .unwrap();
        b.folded.grant = part.into();
        b.apply(owner.id, rows).unwrap();

        let put_ent = |b: &mut Bench, place: Place, tag: &str| -> EntityId {
            let input = PutEntityInput {
                kind: core_memory::KIND_CONTACT,
                origin: format!("id-{tag}").into_bytes(),
                label: format!("entity {tag}"),
                fields: BTreeMap::new(),
                level: 0,
                written_from: Vec::new(),
            };
            let key: RowKey = output(&b.call(&PUT_ENTITY, owner, place, &input).unwrap());
            EntityId(core_base::fingerprint::Id::from_stored(&key.key).unwrap())
        };
        let visible_a = put_ent(&mut b, open_place, "visible-a");
        let visible_b = put_ent(&mut b, open_place, "visible-b");
        let hidden = put_ent(&mut b, secret_place, "hidden-cellar");
        let absent = core_memory::entity_id(&core_memory::KIND_CONTACT, b"never-existed");
        let hidden_rec: RowKey = output(
            &b.call(
                &PUT_RECORD,
                owner,
                secret_place,
                &record_input("cellar secret", Source::UserStated),
            )
            .unwrap(),
        );

        // Hidden `to` and absent `to` give the exact same refusal, even alongside a bad written_from.
        let hidden_to_err = b
            .call(
                &PUT_EDGE,
                member,
                open_place,
                &PutEdgeInput {
                    from: visible_a,
                    to: hidden,
                    relation: Name::new("test.links"),
                    weight: None,
                    level: 0,
                    written_from: vec![hidden_rec.clone()],
                },
            )
            .unwrap_err();
        let absent_to_err = b
            .call(
                &PUT_EDGE,
                member,
                open_place,
                &PutEdgeInput {
                    from: visible_a,
                    to: absent,
                    relation: Name::new("test.links"),
                    weight: None,
                    level: 0,
                    written_from: vec![hidden_rec.clone()],
                },
            )
            .unwrap_err();
        assert_eq!(hidden_to_err.word, core_memory::words::NO_SUCH_ROW);
        assert_eq!(hidden_to_err, absent_to_err);
        assert!(
            b.view()
                .get(&edge_key(visible_a, hidden, &Name::new("test.links")))
                .is_none()
        );

        // Hidden `from` gives the exact same refusal as absent `from`.
        let hidden_from_err = b
            .call(
                &PUT_EDGE,
                member,
                open_place,
                &PutEdgeInput {
                    from: hidden,
                    to: visible_a,
                    relation: Name::new("test.links"),
                    weight: None,
                    level: 0,
                    written_from: Vec::new(),
                },
            )
            .unwrap_err();
        assert_eq!(hidden_from_err, absent_to_err);

        // Hidden source in written_from when both endpoints ARE shown refuses SOURCE_NOT_SHOWN.
        let src_err = b
            .call(
                &PUT_EDGE,
                member,
                open_place,
                &PutEdgeInput {
                    from: visible_a,
                    to: visible_b,
                    relation: Name::new("test.links"),
                    weight: None,
                    level: 0,
                    written_from: vec![hidden_rec],
                },
            )
            .unwrap_err();
        assert_eq!(src_err.word, core_memory::words::SOURCE_NOT_SHOWN);

        // Owner puts a hidden edge in cellar and a cross-place edge in garden pointing to cellar.
        let cellar_edge: RowKey = output(
            &b.call(
                &PUT_EDGE,
                owner,
                secret_place,
                &PutEdgeInput {
                    from: visible_a,
                    to: hidden,
                    relation: Name::new("test.secret"),
                    weight: Some(2.0),
                    level: 0,
                    written_from: Vec::new(),
                },
            )
            .unwrap(),
        );
        let cross_edge: RowKey = output(
            &b.call(
                &PUT_EDGE,
                owner,
                open_place,
                &PutEdgeInput {
                    from: visible_a,
                    to: hidden,
                    relation: Name::new("test.cross"),
                    weight: Some(2.0),
                    level: 0,
                    written_from: Vec::new(),
                },
            )
            .unwrap(),
        );

        // Member cannot reweight the hidden cellar edge, the cross-place edge whose endpoint is
        // hidden, or a non-edge key; all give the exact same NO_SUCH_ROW refusal as an absent edge.
        let absent_edge = edge_key(visible_a, visible_b, &Name::new("test.missing"));
        let absent_edge_err = b
            .call(
                &SET_EDGE_WEIGHT,
                member,
                open_place,
                &SetEdgeWeightInput {
                    key: absent_edge,
                    weight: 9.0,
                },
            )
            .unwrap_err();
        assert_eq!(absent_edge_err.word, core_memory::words::NO_SUCH_ROW);
        for target in [cellar_edge.clone(), cross_edge, entity_key(visible_a)] {
            let err = b
                .call(
                    &SET_EDGE_WEIGHT,
                    member,
                    open_place,
                    &SetEdgeWeightInput {
                        key: target,
                        weight: 9.0,
                    },
                )
                .unwrap_err();
            assert_eq!(err, absent_edge_err);
        }

        // Owner calling set_edge_weight at the wrong place gets OUTSIDE_THE_PLACE.
        let wrong_place_err = b
            .call(
                &SET_EDGE_WEIGHT,
                owner,
                open_place,
                &SetEdgeWeightInput {
                    key: cellar_edge,
                    weight: 3.0,
                },
            )
            .unwrap_err();
        assert_eq!(wrong_place_err.word, super::super::words::OUTSIDE_THE_PLACE);

        // A pack-declared edge kind in TABLE_EDGE cannot be reweighted by memory.set_edge_weight.
        let pack_kind = b.tables.kinds.get(&pack_edge_kind).unwrap().clone();
        let pack_edge_batch = core_memory::put_edge(
            &b.view(),
            &pack_kind,
            &core_rows::memory::WriteContext {
                writer: core_rows::memory::Writer {
                    id: owner.id,
                    class: core_rows::memory::WriterClass::Human,
                },
                at: b.now(),
            },
            NewEdge {
                from: visible_a,
                to: visible_b,
                relation: Name::new("graphpack.rel"),
                weight: 1.0,
                place: open_place,
                level: 0,
                written_from: Vec::new(),
            },
        )
        .unwrap();
        b.apply(owner.id, pack_edge_batch).unwrap();
        let pack_edge_key = edge_key(visible_a, visible_b, &Name::new("graphpack.rel"));
        let pack_err = b
            .call(
                &SET_EDGE_WEIGHT,
                owner,
                open_place,
                &SetEdgeWeightInput {
                    key: pack_edge_key,
                    weight: 5.0,
                },
            )
            .unwrap_err();
        assert_eq!(pack_err.word, super::super::words::ROW_OF_A_PACKS_KIND);
    }

    // Guards against moving a row judged at one place from another place.
    #[test]
    fn a_move_on_a_row_outside_the_acts_place_is_refused() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        b.owner(ana);
        let key: RowKey = output(
            &b.call(
                &PUT_RECORD,
                ana,
                project("garden"),
                &record_input("a note", Source::Observed),
            )
            .unwrap(),
        );
        let refused = b.call(&DELETE, ana, project("kitchen"), &key).unwrap_err();
        assert_eq!(refused.word, super::super::words::OUTSIDE_THE_PLACE);
        b.call(&DELETE, ana, world(), &key).unwrap();
    }

    // Guards against erasing a shown row from a place the act was not judged at.
    #[test]
    fn an_erase_of_a_row_outside_the_acts_place_is_refused() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        b.owner(ana);
        let key: RowKey = output(
            &b.call(
                &PUT_RECORD,
                ana,
                project("garden"),
                &record_input("a note", Source::Observed),
            )
            .unwrap(),
        );
        let refused = b.call(&ERASE, ana, project("kitchen"), &key).unwrap_err();
        assert_eq!(refused.word, super::super::words::OUTSIDE_THE_PLACE);
        b.call(&ERASE, ana, world(), &key).unwrap();
    }

    // A write must not plant a lineage link to a row its caller is not shown.
    #[test]
    fn a_memory_write_may_not_hang_on_a_source_row_the_caller_is_not_shown() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        b.owner(ana);
        let source: RowKey = output(
            &b.call(
                &PUT_RECORD,
                ana,
                world(),
                &record_input("secret", Source::Observed),
            )
            .unwrap(),
        );
        let bob = b.person("bob", PersonKind::Human);
        let shown_to_bob: Option<SeenRow> =
            output(&b.call(&READ_ROW, bob, world(), &source).unwrap());
        assert_eq!(shown_to_bob, None, "bob is not shown ana's row");
        let mut derived = record_input("summary of secret", Source::Inferred);
        derived.written_from = vec![source];
        let refused = b.call(&PUT_RECORD, bob, world(), &derived);
        assert_eq!(
            refused.unwrap_err().word,
            core_memory::words::SOURCE_NOT_SHOWN
        );
    }

    #[test]
    fn third_judging_holder_withholds_restricted_document_edit_across_document_and_row_reads() {
        use core_rows::document::DocumentId;
        use core_rows::scope::ScopeValue;

        struct ThirdJudgeDocView<'a> {
            inner: &'a dyn View,
            scope: ScopeValue,
            denied_edit: RowKey,
            deny_edit: bool,
        }

        impl View for ThirdJudgeDocView<'_> {
            fn get(&self, key: &RowKey) -> Option<Row> {
                self.inner.get(key)
            }
            fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
                self.inner.scan(table, prefix)
            }
            fn scan_range(
                &self,
                table: &Name,
                from: &[u8],
                to: Option<&[u8]>,
                limit: usize,
            ) -> Vec<(Vec<u8>, Row)> {
                self.inner.scan_range(table, from, to, limit)
            }
            fn seq(&self) -> u64 {
                self.inner.seq()
            }
            fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
                if self.deny_edit && *key == self.denied_edit {
                    Some(ScopeValue::nothing(self.scope.reader, self.scope.at))
                } else {
                    Some(self.scope.clone())
                }
            }
            fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
                self.inner.kind_of(kind)
            }
            fn weighs(&self, begins: bool) -> bool {
                self.inner.weighs(begins)
            }
            fn returns(&self, key: &RowKey) {
                self.inner.returns(key);
            }
            fn ahead(&self, keys: &[RowKey]) {
                self.inner.ahead(keys);
            }
            fn past_deadline(&self) -> bool {
                self.inner.past_deadline()
            }
        }

        let mut b = Bench::new();
        let alice = b.person("alice", PersonKind::Human);
        b.owner(alice);
        let new = PutEntityInput {
            kind: KIND_NOTE,
            origin: b"origin-third-judge-doc".to_vec(),
            label: "clover open entity".into(),
            fields: BTreeMap::new(),
            level: 0,
            written_from: Vec::new(),
        };
        let ekey: RowKey = output(&b.call(&PUT_ENTITY, alice, world(), &new).unwrap());
        let entity = EntityId::of(&[KIND_NOTE.as_str().as_bytes(), b"origin-third-judge-doc"]);
        assert_eq!(ekey, entity_key(entity));
        let edit = DocumentEditForm::replace(
            entity,
            "clover secret edit text".into(),
            None,
            Source::UserStated,
            Vec::new(),
        );
        b.call(&EDIT_DOCUMENT, alice, world(), &edit).unwrap();

        let snap = b.view();
        let edits = snap.scan(&core_memory::shapes::TABLE_DOCUMENT, &entity.0.to_stored());
        assert_eq!(edits.len(), 1, "one document edit exists");
        let edit_key = RowKey::new(core_memory::shapes::TABLE_DOCUMENT, edits[0].0.clone());

        let find_verb = |name: &Name| {
            verbs()
                .into_iter()
                .find(|v| &v.decl.name == name)
                .expect("memory verb exists")
        };
        let (doc_frame, cx_doc) = b.framed(
            &find_verb(&READ_DOCUMENT),
            alice,
            world(),
            postcard::to_allocvec(&entity).unwrap(),
        );
        assert_eq!(cx_doc.for_whom, cx_doc.actor);
        let asked = DocumentAt {
            document: DocumentId::head(entity),
            at: None,
        };
        let (at_frame, cx_at) = b.framed(
            &find_verb(&READ_DOCUMENT_AT),
            alice,
            world(),
            postcard::to_allocvec(&asked).unwrap(),
        );
        let (row_frame, cx_row) = b.framed(
            &find_verb(&READ_ROW),
            alice,
            world(),
            postcard::to_allocvec(&ekey).unwrap(),
        );
        let query = SearchQuery {
            words: Some("clover".into()),
            vector: None,
            tables: vec![core_rows::memory::TABLE_ENTITY],
            limit: 10,
            inside: Vec::new(),
        };
        let (search_frame, cx_search) = b.framed(
            &find_verb(&SEARCH),
            alice,
            world(),
            postcard::to_allocvec(&query).unwrap(),
        );
        let facts = b.facts();

        // Baseline: when all 3 judges admit both the entity and the edit, reads succeed.
        let allowed_view = ThirdJudgeDocView {
            inner: &snap,
            scope: cx_doc.scope.clone(),
            denied_edit: edit_key.clone(),
            deny_edit: false,
        };
        let allowed_doc: Option<String> =
            output(&read_document(&cx_doc, &allowed_view, &doc_frame, &facts).unwrap());
        assert_eq!(allowed_doc.as_deref(), Some("clover secret edit text"));
        assert!(lookup_document(&cx_at, &allowed_view, &at_frame).is_ok());
        let allowed_row: Option<SeenRow> =
            output(&read_row(&cx_row, &allowed_view, &row_frame, &facts).unwrap());
        assert!(
            allowed_row
                .expect("entity shown")
                .row
                .read::<EntityBody>()
                .expect("entity body")
                .text_version
                .is_some()
        );
        let allowed_hits: Vec<SearchHit> =
            output(&search_by_meaning(&cx_search, &allowed_view, &search_frame, |_| None).unwrap());
        let allowed_hit = allowed_hits
            .into_iter()
            .find(|h| h.key == ekey)
            .expect("entity found in search");
        assert!(
            allowed_hit
                .row
                .read::<EntityBody>()
                .expect("entity body")
                .text_version
                .is_some()
        );

        // Restricted: 3rd judge admits open entity `ekey` but denies `edit_key` while `cx.for_whom == cx.actor`.
        let denied_view = ThirdJudgeDocView {
            inner: &snap,
            scope: cx_doc.scope.clone(),
            denied_edit: edit_key,
            deny_edit: true,
        };
        let doc_text: Option<String> =
            output(&read_document(&cx_doc, &denied_view, &doc_frame, &facts).unwrap());
        assert_eq!(
            doc_text, None,
            "3rd judging holder denied on edit_key must withhold read_document"
        );
        let err = lookup_document(&cx_at, &denied_view, &at_frame)
            .err()
            .expect("3rd judging holder denied on edit_key must refuse lookup_document");
        assert_eq!(err.word, core_memory::words::NOT_SHOWN);
        let seen_row: Option<SeenRow> =
            output(&read_row(&cx_row, &denied_view, &row_frame, &facts).unwrap());
        let row_body: EntityBody = seen_row
            .expect("open entity row itself remains readable")
            .row
            .read()
            .expect("entity body");
        assert_eq!(
            row_body.text_version, None,
            "3rd judging holder denied on edit_key must withhold EntityBody::text_version in read_row"
        );
        let search_hits: Vec<SearchHit> =
            output(&search_by_meaning(&cx_search, &denied_view, &search_frame, |_| None).unwrap());
        let hit = search_hits
            .into_iter()
            .find(|h| h.key == ekey)
            .expect("open entity remains searchable");
        let hit_body: EntityBody = hit.row.read().expect("entity body");
        assert_eq!(
            hit_body.text_version, None,
            "3rd judging holder denied on edit_key must withhold EntityBody::text_version in search_by_meaning"
        );
    }

    #[test]
    fn memory_read_hold_large_limit_does_not_oom() {
        use std::cell::Cell;

        struct PageCapView<'a> {
            inner: &'a dyn View,
            max_asked: Cell<usize>,
        }

        impl View for PageCapView<'_> {
            fn get(&self, key: &RowKey) -> Option<Row> {
                self.inner.get(key)
            }
            fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
                self.inner.scan(table, prefix)
            }
            fn scan_range(
                &self,
                table: &Name,
                from: &[u8],
                to: Option<&[u8]>,
                limit: usize,
            ) -> Vec<(Vec<u8>, Row)> {
                self.max_asked.set(self.max_asked.get().max(limit));
                self.inner.scan_range(table, from, to, limit)
            }
            fn indexed_entries(
                &self,
                index: &core_rows::store::RowIndex,
                from: (&[u8], &[u8]),
                to: Option<&[u8]>,
                limit: usize,
            ) -> Option<Vec<(Vec<u8>, Vec<u8>, Row)>> {
                self.max_asked.set(self.max_asked.get().max(limit));
                self.inner.indexed_entries(index, from, to, limit)
            }
            fn seq(&self) -> u64 {
                self.inner.seq()
            }
            fn callers_value(&self, key: &RowKey) -> Option<core_rows::scope::ScopeValue> {
                self.inner.callers_value(key)
            }
            fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
                self.inner.kind_of(kind)
            }
        }

        let mut b = Bench::new();
        let alice = b.person("alice", PersonKind::Human);
        b.owner(alice);

        let by_kind_req = KindSelection {
            kind: core_memory::shapes::KIND_RECORD,
            limit: u32::MAX,
        };
        let by_place_req = TableSelection {
            table: core_rows::memory::TABLE_RECORD,
            limit: u32::MAX,
        };
        let by_time_req = TimeSelection {
            table: core_rows::memory::TABLE_RECORD,
            written: Window::ALWAYS,
            limit: u32::MAX,
        };

        // Empty store must return cleanly without OOM.
        let empty_kind: Vec<SeenRow> =
            output(&b.call(&READ_BY_KIND, alice, world(), &by_kind_req).unwrap());
        let empty_place: Vec<SeenRow> = output(
            &b.call(&READ_BY_PLACE, alice, world(), &by_place_req)
                .unwrap(),
        );
        let empty_time: Vec<SeenRow> =
            output(&b.call(&READ_BY_TIME, alice, world(), &by_time_req).unwrap());
        assert!(empty_kind.is_empty());
        assert!(empty_place.is_empty());
        assert!(empty_time.is_empty());

        // Small store must return all rows and cap per-page requests to ROWS_A_LOOK.
        let k1: RowKey = output(
            &b.call(
                &PUT_RECORD,
                alice,
                world(),
                &record_input("granite first record", Source::Observed),
            )
            .unwrap(),
        );
        let k2: RowKey = output(
            &b.call(
                &PUT_RECORD,
                alice,
                world(),
                &record_input("granite second record", Source::Observed),
            )
            .unwrap(),
        );
        let expected: std::collections::BTreeSet<RowKey> = [k1, k2].into_iter().collect();

        let snap = b.view();
        let capped = PageCapView {
            inner: &snap,
            max_asked: Cell::new(0),
        };
        let facts = b.facts();
        let find_verb = |name: &Name| {
            verbs()
                .into_iter()
                .find(|v| &v.decl.name == name)
                .expect("memory verb exists")
        };

        let (kind_frame, cx_kind) = b.framed(
            &find_verb(&READ_BY_KIND),
            alice,
            world(),
            postcard::to_allocvec(&by_kind_req).unwrap(),
        );
        let kind_rows: Vec<SeenRow> =
            output(&read_by_kind(&cx_kind, &capped, &kind_frame, &facts).unwrap());
        assert_eq!(
            kind_rows
                .into_iter()
                .map(|r| r.key)
                .collect::<std::collections::BTreeSet<_>>(),
            expected
        );

        let (place_frame, cx_place) = b.framed(
            &find_verb(&READ_BY_PLACE),
            alice,
            world(),
            postcard::to_allocvec(&by_place_req).unwrap(),
        );
        let place_rows: Vec<SeenRow> =
            output(&read_by_place(&cx_place, &capped, &place_frame, &facts).unwrap());
        assert_eq!(
            place_rows
                .into_iter()
                .map(|r| r.key)
                .collect::<std::collections::BTreeSet<_>>(),
            expected
        );

        let (time_frame, cx_time) = b.framed(
            &find_verb(&READ_BY_TIME),
            alice,
            world(),
            postcard::to_allocvec(&by_time_req).unwrap(),
        );
        let time_rows: Vec<SeenRow> =
            output(&read_by_time(&cx_time, &capped, &time_frame, &facts).unwrap());
        assert_eq!(
            time_rows
                .into_iter()
                .map(|r| r.key)
                .collect::<std::collections::BTreeSet<_>>(),
            expected
        );
        assert!(
            capped.max_asked.get() <= core_rows::store::ROWS_A_LOOK,
            "page request {} exceeded ROWS_A_LOOK ({})",
            capped.max_asked.get(),
            core_rows::store::ROWS_A_LOOK
        );
    }

    #[test]
    fn memory_read_hold_search_same_actor_multi_holder_keeps_bm25_invariant() {
        use core_gate_read::types::{ReadState, Times};
        use core_gate_read::verbs::VerbTable;
        use core_gate_read::view::{BodyOf, NarrowedView, Reader};
        use core_rows::scope::{ScopeValue, Sight, level};
        use core_rows::store::{Change, Stamp};
        use std::collections::BTreeSet;
        use std::sync::Arc;

        struct DeniedJudgeView<'a> {
            inner: &'a dyn View,
            denied: BTreeSet<RowKey>,
        }

        impl View for DeniedJudgeView<'_> {
            fn get(&self, key: &RowKey) -> Option<Row> {
                self.inner.get(key)
            }
            fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
                self.inner.scan(table, prefix)
            }
            fn scan_range(
                &self,
                table: &Name,
                from: &[u8],
                to: Option<&[u8]>,
                limit: usize,
            ) -> Vec<(Vec<u8>, Row)> {
                self.inner.scan_range(table, from, to, limit)
            }
            fn seq(&self) -> u64 {
                self.inner.seq()
            }
            fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
                let checked = self.inner.callers_value(key)?;
                if self.denied.contains(key) {
                    Some(ScopeValue::nothing(checked.reader, checked.at))
                } else {
                    Some(checked)
                }
            }
            fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
                self.inner.kind_of(kind)
            }
            fn weighs(&self, begins: bool) -> bool {
                self.inner.weighs(begins)
            }
            fn returns(&self, key: &RowKey) {
                self.inner.returns(key);
            }
            fn ahead(&self, keys: &[RowKey]) {
                self.inner.ahead(keys);
            }
            fn past_deadline(&self) -> bool {
                self.inner.past_deadline()
            }
        }

        let mut b = Bench::new();
        let alice = b.person("alice", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        b.owner(alice);

        let (store, mut write) = core_store::Store::open_in_memory();
        write.set_kinds(&b.tables.kinds).expect("kinds set");
        let put_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == PUT_RECORD)
            .expect("memory.put_record exists");
        let search_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == SEARCH)
            .expect("memory.search exists");

        let seq = std::cell::Cell::new(1u64);
        let mut put = |text: &str, lvl: u8| -> RowKey {
            let n = seq.get() + 1;
            seq.set(n);
            let mut input = record_input(text, Source::Observed);
            input.level = lvl;
            let (frame, cx) = b.framed(
                &put_verb,
                alice,
                world(),
                postcard::to_allocvec(&input).unwrap(),
            );
            let snap = store.snapshot();
            let facts = b.facts();
            let ans = put_record(&cx, &snap, &frame, &facts).unwrap();
            let key: RowKey = output(&ans);
            let stamp = Stamp {
                who: alice.id,
                when: Moment(n),
                basis: id(&format!("bm25-{n}")),
                machine: b.machine,
            };
            write
                .apply(Change::from_batch(ans.batch, &stamp))
                .expect("put_record applies");
            key
        };
        let build_multi_view = |now: Moment| -> NarrowedView {
            let read = ReadState {
                snapshot: store.snapshot(),
                folded: Arc::new(b.folded.clone()),
                tables: Arc::new(b.tables.clone()),
                verbs: Arc::new(VerbTable::default()),
                copy: core_rows::replica::CopyState {
                    storage: b.copy,
                    joined: true,
                },
                machine: b.machine,
                times: Times {
                    recording: now,
                    authority: now,
                },
            };
            let bob_scope = ScopeValue {
                reader: bob.id,
                at: now,
                sights: vec![Sight {
                    place: world(),
                    window: Window::ALWAYS,
                    floor: level::PUBLIC,
                }],
            };
            NarrowedView::new(
                &read,
                BodyOf::Core,
                Reader::Everything {
                    reader: alice.id,
                    at: now,
                },
                vec![Reader::Value(bob_scope)],
            )
            .judging_writes_by(&[true, true])
        };

        let rk_shared_1 = put("basalt alpha", level::PUBLIC);
        let rk_shared_2 = put("basalt beta gamma delta", level::PUBLIC);

        let query = SearchQuery {
            words: Some("basalt".into()),
            vector: None,
            tables: vec![core_rows::memory::TABLE_RECORD],
            limit: 2,
            inside: Vec::new(),
        };
        let query_bytes = postcard::to_allocvec(&query).unwrap();

        let now = Moment(seq.get() + 1);
        let (frame_base, mut cx_base) = b.framed(&search_verb, alice, world(), query_bytes.clone());
        cx_base.at = now;
        cx_base.scope.at = now;
        assert_eq!(cx_base.for_whom, cx_base.actor);
        let base_view = build_multi_view(now);
        let base_hits: Vec<SearchHit> =
            output(&search_by_meaning(&cx_base, &base_view, &frame_base, |_| None).unwrap());
        let base_scores: Vec<(RowKey, u32)> = base_hits
            .iter()
            .map(|h| (h.key.clone(), h.score.to_bits()))
            .collect();
        assert_eq!(base_scores.len(), 2);
        assert_eq!(
            base_scores
                .iter()
                .map(|(k, _)| k.clone())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([rk_shared_1, rk_shared_2])
        );

        // Add rows admitted by cx.scope (alice Owner) but denied by 2nd judge bob (PUBLIC only)
        // that rank BELOW limit=2 or do not match the query term at all: they perturb N, df, avgdl
        // unless filtered before BM25 scoring.
        let _rk_withheld_below = put(
            "basalt private long filler document one two three four five six seven eight nine ten",
            level::PRIVATE,
        );
        let _rk_withheld_unmatched = put(
            "unrelated private document with many words to shift corpus size and mean length",
            level::PRIVATE,
        );

        let now_below = Moment(seq.get() + 1);
        let (frame_below, mut cx_below) =
            b.framed(&search_verb, alice, world(), query_bytes.clone());
        cx_below.at = now_below;
        cx_below.scope.at = now_below;
        assert_eq!(cx_below.for_whom, cx_below.actor);
        let below_view = build_multi_view(now_below);
        let below_hits: Vec<SearchHit> =
            output(&search_by_meaning(&cx_below, &below_view, &frame_below, |_| None).unwrap());
        let below_scores: Vec<(RowKey, u32)> = below_hits
            .iter()
            .map(|h| (h.key.clone(), h.score.to_bits()))
            .collect();
        assert_eq!(
            below_scores, base_scores,
            "withheld below-limit and non-matching rows must not perturb BM25 scores (CHOICE[C71])"
        );

        // Also add a high-TF withheld row (would rank above shared hits) and a PUBLIC row denied
        // via ScopeValue::nothing on callers_value; BM25 scores must remain bit-for-bit identical.
        let _rk_withheld_above = put(
            "basalt basalt basalt basalt basalt high frequency private",
            level::PRIVATE,
        );
        let rk_denied_nothing = put(
            "basalt denied via empty callers_value long filler words one two three four five",
            level::PUBLIC,
        );
        let now_all = Moment(seq.get() + 1);
        let (frame_all, mut cx_all) = b.framed(&search_verb, alice, world(), query_bytes);
        cx_all.at = now_all;
        cx_all.scope.at = now_all;
        assert_eq!(cx_all.for_whom, cx_all.actor);
        let inner_view = build_multi_view(now_all);
        let all_view = DeniedJudgeView {
            inner: &inner_view,
            denied: BTreeSet::from([rk_denied_nothing]),
        };
        let all_hits: Vec<SearchHit> =
            output(&search_by_meaning(&cx_all, &all_view, &frame_all, |_| None).unwrap());
        let all_scores: Vec<(RowKey, u32)> = all_hits
            .iter()
            .map(|h| (h.key.clone(), h.score.to_bits()))
            .collect();
        assert_eq!(
            all_scores, base_scores,
            "withheld rows above and below limit must leave BM25 scores identical (CHOICE[C71])"
        );
    }

    #[test]
    fn memory_read_hold_search_same_actor_multi_holder_never_serves_withheld_rows() {
        use core_gate_read::types::{ReadState, Times};
        use core_gate_read::verbs::VerbTable;
        use core_gate_read::view::{BodyOf, NarrowedView, Reader};
        use core_rows::scope::{ScopeValue, Sight, level};
        use core_rows::store::{Change, Stamp};
        use std::cell::RefCell;
        use std::collections::BTreeSet;
        use std::sync::Arc;

        struct TrackingMultiJudgeView<'a> {
            inner: &'a dyn View,
            denied: BTreeSet<RowKey>,
            got_content: RefCell<BTreeSet<RowKey>>,
            returned: RefCell<BTreeSet<RowKey>>,
        }

        impl View for TrackingMultiJudgeView<'_> {
            fn get(&self, key: &RowKey) -> Option<Row> {
                if core_memory::shapes::is_content_table(&key.table) {
                    self.got_content.borrow_mut().insert(key.clone());
                }
                self.inner.get(key)
            }
            fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
                self.inner.scan(table, prefix)
            }
            fn scan_range(
                &self,
                table: &Name,
                from: &[u8],
                to: Option<&[u8]>,
                limit: usize,
            ) -> Vec<(Vec<u8>, Row)> {
                self.inner.scan_range(table, from, to, limit)
            }
            fn seq(&self) -> u64 {
                self.inner.seq()
            }
            fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
                let checked = self.inner.callers_value(key)?;
                if self.denied.contains(key) {
                    Some(ScopeValue::nothing(checked.reader, checked.at))
                } else {
                    Some(checked)
                }
            }
            fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
                self.inner.kind_of(kind)
            }
            fn weighs(&self, begins: bool) -> bool {
                self.inner.weighs(begins)
            }
            fn returns(&self, key: &RowKey) {
                self.returned.borrow_mut().insert(key.clone());
                self.inner.returns(key);
            }
            fn ahead(&self, keys: &[RowKey]) {
                self.inner.ahead(keys);
            }
            fn past_deadline(&self) -> bool {
                self.inner.past_deadline()
            }
        }

        let mut b = Bench::new();
        let alice = b.person("alice", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        b.owner(alice);

        let (store, mut write) = core_store::Store::open_in_memory();
        write.set_kinds(&b.tables.kinds).expect("kinds set");
        let put_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == PUT_RECORD)
            .expect("memory.put_record exists");
        let search_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == SEARCH)
            .expect("memory.search exists");

        let seq = std::cell::Cell::new(1u64);
        let mut put = |text: &str, lvl: u8| -> RowKey {
            let n = seq.get() + 1;
            seq.set(n);
            let mut input = record_input(text, Source::Observed);
            input.level = lvl;
            let (frame, cx) = b.framed(
                &put_verb,
                alice,
                world(),
                postcard::to_allocvec(&input).unwrap(),
            );
            let snap = store.snapshot();
            let facts = b.facts();
            let ans = put_record(&cx, &snap, &frame, &facts).unwrap();
            let key: RowKey = output(&ans);
            let stamp = Stamp {
                who: alice.id,
                when: Moment(n),
                basis: id(&format!("served-{n}")),
                machine: b.machine,
            };
            write
                .apply(Change::from_batch(ans.batch, &stamp))
                .expect("put_record applies");
            key
        };
        let build_multi_view = |now: Moment| -> NarrowedView {
            let read = ReadState {
                snapshot: store.snapshot(),
                folded: Arc::new(b.folded.clone()),
                tables: Arc::new(b.tables.clone()),
                verbs: Arc::new(VerbTable::default()),
                copy: core_rows::replica::CopyState {
                    storage: b.copy,
                    joined: true,
                },
                machine: b.machine,
                times: Times {
                    recording: now,
                    authority: now,
                },
            };
            let bob_scope = ScopeValue {
                reader: bob.id,
                at: now,
                sights: vec![Sight {
                    place: world(),
                    window: Window::ALWAYS,
                    floor: level::PUBLIC,
                }],
            };
            NarrowedView::new(
                &read,
                BodyOf::Core,
                Reader::Everything {
                    reader: alice.id,
                    at: now,
                },
                vec![Reader::Value(bob_scope)],
            )
            .judging_writes_by(&[true, true])
        };

        let rk_shared = put("obsidian shared alpha", level::PUBLIC);
        // Would rank #1 inside limit=1 for alice alone, denied to 2nd judge bob (PRIVATE > PUBLIC).
        let rk_withheld_in_limit = put(
            "obsidian obsidian obsidian obsidian high private",
            level::PRIVATE,
        );
        // Would rank outside limit=1, denied to 2nd judge bob (PRIVATE > PUBLIC).
        let rk_withheld_out_of_limit = put(
            "obsidian low private filler words one two three four five six seven eight nine ten",
            level::PRIVATE,
        );

        let query_one = SearchQuery {
            words: Some("obsidian".into()),
            vector: None,
            tables: vec![core_rows::memory::TABLE_RECORD],
            limit: 1,
            inside: Vec::new(),
        };
        let now_one = Moment(seq.get() + 1);
        let (frame_one, mut cx_one) = b.framed(
            &search_verb,
            alice,
            world(),
            postcard::to_allocvec(&query_one).unwrap(),
        );
        cx_one.at = now_one;
        cx_one.scope.at = now_one;
        assert_eq!(cx_one.for_whom, cx_one.actor);

        // Part A: real multi-holder NarrowedView under cx.for_whom == cx.actor.
        let narrowed = build_multi_view(now_one);
        let hits_narrowed: Vec<SearchHit> =
            output(&search_by_meaning(&cx_one, &narrowed, &frame_one, |_| None).unwrap());
        assert_eq!(
            hits_narrowed.iter().map(|h| &h.key).collect::<Vec<_>>(),
            vec![&rk_shared],
            "only the admitted shared row may be returned"
        );
        let served_narrowed: BTreeSet<RowKey> =
            narrowed.served().into_iter().map(|s| s.key).collect();
        assert!(
            served_narrowed.contains(&rk_shared),
            "admitted returned hit must be recorded as served"
        );
        assert!(
            !served_narrowed.contains(&rk_withheld_in_limit),
            "withheld row ranking inside limit must never be recorded as served"
        );
        assert!(
            !served_narrowed.contains(&rk_withheld_out_of_limit),
            "withheld row ranking outside limit must never be recorded as served"
        );

        // Part B: also verify ScopeValue::nothing denials (inside & outside limit) with both
        // get()/returns() tracking and underlying NarrowedView::served().
        let rk_nothing_in_limit = put(
            "obsidian obsidian obsidian obsidian obsidian nothing high",
            level::PUBLIC,
        );
        let rk_nothing_out_of_limit = put(
            "obsidian nothing low filler words one two three four five six seven eight nine ten",
            level::PUBLIC,
        );
        let all_withheld = [
            &rk_withheld_in_limit,
            &rk_withheld_out_of_limit,
            &rk_nothing_in_limit,
            &rk_nothing_out_of_limit,
        ];
        for limit in [1u32, 10u32] {
            let q = SearchQuery {
                words: Some("obsidian".into()),
                vector: None,
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit,
                inside: Vec::new(),
            };
            let now = Moment(seq.get() + 1);
            let (frame, mut cx) = b.framed(
                &search_verb,
                alice,
                world(),
                postcard::to_allocvec(&q).unwrap(),
            );
            cx.at = now;
            cx.scope.at = now;
            assert_eq!(cx.for_whom, cx.actor);
            let inner = build_multi_view(now);
            let tracked = TrackingMultiJudgeView {
                inner: &inner,
                denied: BTreeSet::from([
                    rk_nothing_in_limit.clone(),
                    rk_nothing_out_of_limit.clone(),
                ]),
                got_content: RefCell::new(BTreeSet::new()),
                returned: RefCell::new(BTreeSet::new()),
            };
            let hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx, &tracked, &frame, |_| None).unwrap());
            assert_eq!(
                hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk_shared],
                "limit={limit}: only admitted shared row may be returned"
            );
            let served: BTreeSet<RowKey> = inner.served().into_iter().map(|s| s.key).collect();
            assert!(tracked.got_content.borrow().contains(&rk_shared));
            assert!(tracked.returned.borrow().contains(&rk_shared));
            assert!(served.contains(&rk_shared));
            for withheld in all_withheld {
                assert!(
                    !tracked.got_content.borrow().contains(withheld),
                    "limit={limit}: withheld row {withheld:?} must never be fetched via get()"
                );
                assert!(
                    !tracked.returned.borrow().contains(withheld),
                    "limit={limit}: withheld row {withheld:?} must never be marked via returns()"
                );
                assert!(
                    !served.contains(withheld),
                    "limit={limit}: withheld row {withheld:?} must never appear in NarrowedView::served()"
                );
            }
        }
    }

    #[test]
    fn memory_search_multi_holder_uses_word_index_without_leaking_counts_or_served() {
        use core_gate_read::types::{ReadState, Times};
        use core_gate_read::verbs::VerbTable;
        use core_gate_read::view::{BodyOf, NarrowedView, Reader};
        use core_memory::index::{TABLE_DOCUMENT, TABLE_POSTING, encode_row_key};
        use core_rows::readers::Readers;
        use core_rows::scope::{ScopeValue, Sight, Window, level};
        use core_rows::store::{Batch, Change, Draft, Stamp};
        use std::cell::Cell;
        use std::collections::BTreeSet;
        use std::sync::Arc;

        struct SpyWordIndexView<'a> {
            inner: &'a dyn View,
            forward_word_index: bool,
            find_words_hits: Cell<usize>,
            word_index_calls: Cell<usize>,
            index_scans: Cell<usize>,
        }

        impl SpyWordIndexView<'_> {
            fn note_table(&self, table: &Name) {
                if *table == TABLE_DOCUMENT || *table == TABLE_POSTING {
                    self.index_scans.set(self.index_scans.get() + 1);
                }
            }
        }

        impl View for SpyWordIndexView<'_> {
            fn word_index(&self) -> Option<&dyn core_rows::words::WordIndex> {
                if !self.forward_word_index {
                    return None;
                }
                self.word_index_calls.set(self.word_index_calls.get() + 1);
                self.inner.word_index()
            }

            fn find_words(
                &self,
                query: &Query,
                scope: Option<&ScopeValue>,
                each: &mut dyn FnMut(core_rows::memory::Hit) -> bool,
            ) -> Option<()> {
                let res = self.inner.find_words(query, scope, each);
                if res.is_some() {
                    self.find_words_hits.set(self.find_words_hits.get() + 1);
                }
                res
            }

            fn get(&self, key: &RowKey) -> Option<Row> {
                self.inner.get(key)
            }

            fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
                self.note_table(table);
                self.inner.scan(table, prefix)
            }

            fn scan_in_time(&self, table: &Name, prefix: &[u8], each: &mut dyn FnMut(Row)) -> bool {
                self.note_table(table);
                self.inner.scan_in_time(table, prefix, each)
            }

            fn scan_range(
                &self,
                table: &Name,
                from: &[u8],
                to: Option<&[u8]>,
                limit: usize,
            ) -> Vec<(Vec<u8>, Row)> {
                self.note_table(table);
                self.inner.scan_range(table, from, to, limit)
            }

            fn seq(&self) -> u64 {
                self.inner.seq()
            }

            fn fault(&self) -> Option<Refusal> {
                self.inner.fault()
            }

            fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
                self.inner.callers_value(key)
            }

            fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
                self.inner.kind_of(kind)
            }

            fn document_admitted(&self, entity: EntityId) -> bool {
                self.inner.document_admitted(entity)
            }

            fn document_admitted_over(
                &self,
                staged: &dyn core_rows::store::StagedView,
                entity: EntityId,
            ) -> Option<bool> {
                self.inner.document_admitted_over(staged, entity)
            }

            fn row_admitted_for_all_holders(&self, key: &RowKey) -> Option<bool> {
                self.inner.row_admitted_for_all_holders(key)
            }

            fn row_admitted_for_all_holders_over(
                &self,
                staged: &dyn core_rows::store::StagedView,
                key: &RowKey,
            ) -> Option<bool> {
                self.inner.row_admitted_for_all_holders_over(staged, key)
            }

            fn weighs(&self, begins: bool) -> bool {
                self.inner.weighs(begins)
            }

            fn returns(&self, key: &RowKey) {
                self.inner.returns(key);
            }

            fn ahead(&self, keys: &[RowKey]) {
                self.inner.ahead(keys);
            }

            fn past_deadline(&self) -> bool {
                self.inner.past_deadline()
            }

            fn has_time_for(&self, looked: usize) -> bool {
                self.inner.has_time_for(looked)
            }
        }

        let mut b = Bench::new();
        let alice = b.person("alice", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        b.owner(alice);

        let (store_with, mut write_with) = core_store::Store::open_in_memory();
        let (store_without, mut write_without) = core_store::Store::open_in_memory();
        write_with.set_kinds(&b.tables.kinds).expect("kinds set");
        write_without.set_kinds(&b.tables.kinds).expect("kinds set");

        let put_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == PUT_RECORD)
            .expect("memory.put_record exists");
        let search_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == SEARCH)
            .expect("memory.search exists");

        let put_into = |store: &core_store::Store,
                        write: &mut core_store::WriteHandle,
                        n: u64,
                        text: &str,
                        lvl: u8|
         -> RowKey {
            let mut input = record_input(text, Source::Observed);
            input.level = lvl;
            let (frame, cx) = b.framed(
                &put_verb,
                alice,
                world(),
                postcard::to_allocvec(&input).unwrap(),
            );
            let snap = store.snapshot();
            let facts = b.facts();
            let ans = put_record(&cx, &snap, &frame, &facts).unwrap();
            let key: RowKey = output(&ans);
            let stamp = Stamp {
                who: alice.id,
                when: Moment(n),
                basis: id(&format!("word-idx-{n}")),
                machine: b.machine,
            };
            write
                .apply(Change::from_batch(ans.batch, &stamp))
                .expect("put_record applies");
            key
        };

        // Shared PUBLIC rows present identically in both stores.
        let rk_shared_1 = put_into(
            &store_with,
            &mut write_with,
            2,
            "quartz quartz shared primary",
            level::PUBLIC,
        );
        let rk_shared_1_ref = put_into(
            &store_without,
            &mut write_without,
            2,
            "quartz quartz shared primary",
            level::PUBLIC,
        );
        assert_eq!(rk_shared_1, rk_shared_1_ref);

        let rk_shared_2 = put_into(
            &store_with,
            &mut write_with,
            3,
            "quartz shared secondary longer text here",
            level::PUBLIC,
        );
        let rk_shared_2_ref = put_into(
            &store_without,
            &mut write_without,
            3,
            "quartz shared secondary longer text here",
            level::PUBLIC,
        );
        assert_eq!(rk_shared_2, rk_shared_2_ref);

        // Rows visible only to holder A (alice): must never appear in holder B or A+B searches,
        // must never perturb BM25 scores, and must never pollute NarrowedView::served().
        let rk_private_high = put_into(
            &store_with,
            &mut write_with,
            4,
            "quartz quartz quartz quartz high private",
            level::PRIVATE,
        );
        let rk_private_filler = put_into(
            &store_with,
            &mut write_with,
            5,
            "unrelated private filler one two three four five six seven eight nine ten",
            level::PRIVATE,
        );
        let rk_readers_a = put_into(
            &store_with,
            &mut write_with,
            6,
            "quartz quartz quartz restricted readers",
            level::PUBLIC,
        );
        let readers_row = store_with
            .snapshot()
            .get(&rk_readers_a)
            .expect("readers row");
        write_with
            .apply(Change::from_batch(
                Batch::new().put(
                    Draft::new(
                        rk_readers_a.clone(),
                        readers_row.kind,
                        readers_row.place,
                        readers_row.body,
                    )
                    .with_readers(Some(Readers::named([alice.id]))),
                ),
                &Stamp {
                    who: alice.id,
                    when: Moment(7),
                    basis: id("word-idx-readers-7"),
                    machine: b.machine,
                },
            ))
            .expect("rewrite with row.readers applies");

        assert!(
            store_with.snapshot().word_index().is_some(),
            "packed word index must be active on store_with"
        );
        assert!(
            store_without.snapshot().word_index().is_some(),
            "packed word index must be active on store_without"
        );

        let now = Moment(10);
        let make_read = |store: &core_store::Store| ReadState {
            snapshot: store.snapshot(),
            folded: Arc::new(b.folded.clone()),
            tables: Arc::new(b.tables.clone()),
            verbs: Arc::new(VerbTable::default()),
            copy: core_rows::replica::CopyState {
                storage: b.copy,
                joined: true,
            },
            machine: b.machine,
            times: Times {
                recording: now,
                authority: now,
            },
        };
        let bob_scope = ScopeValue {
            reader: bob.id,
            at: now,
            sights: vec![Sight {
                place: world(),
                window: Window::ALWAYS,
                floor: level::PUBLIC,
            }],
        };

        let query = SearchQuery {
            words: Some("quartz".into()),
            vector: None,
            tables: vec![core_rows::memory::TABLE_RECORD],
            limit: 10,
            inside: Vec::new(),
        };
        let query_bytes = postcard::to_allocvec(&query).unwrap();
        let score_bits = |hits: &[SearchHit]| -> Vec<(RowKey, u32)> {
            hits.iter()
                .map(|h| (h.key.clone(), h.score.to_bits()))
                .collect()
        };
        let withheld_keys = [&rk_private_high, &rk_private_filler, &rk_readers_a];
        let withheld_encoded: Vec<Vec<u8>> =
            withheld_keys.iter().map(|k| encode_row_key(k)).collect();

        // 1a. Single-holder search as holder B (PUBLIC floor) over store_with vs store_without.
        let (frame_bob, mut cx_bob) = b.framed(&search_verb, bob, world(), query_bytes.clone());
        cx_bob.at = now;
        cx_bob.scope = bob_scope.clone();
        assert_eq!(cx_bob.actor, cx_bob.for_whom);

        let read_with = make_read(&store_with);
        let read_without = make_read(&store_without);
        let single_bob_with = NarrowedView::new(
            &read_with,
            BodyOf::Core,
            Reader::Value(bob_scope.clone()),
            Vec::new(),
        );
        let single_bob_without = NarrowedView::new(
            &read_without,
            BodyOf::Core,
            Reader::Value(bob_scope.clone()),
            Vec::new(),
        );
        let spy_bob = SpyWordIndexView {
            inner: &single_bob_with,
            forward_word_index: false,
            find_words_hits: Cell::new(0),
            word_index_calls: Cell::new(0),
            index_scans: Cell::new(0),
        };
        let bob_hits_with: Vec<SearchHit> =
            output(&search_by_meaning(&cx_bob, &spy_bob, &frame_bob, |_| None).unwrap());
        let bob_hits_without: Vec<SearchHit> =
            output(&search_by_meaning(&cx_bob, &single_bob_without, &frame_bob, |_| None).unwrap());
        assert_eq!(
            spy_bob.find_words_hits.get(),
            1,
            "single-holder search must use packed word index via find_words"
        );
        assert_eq!(
            spy_bob.index_scans.get(),
            0,
            "single-holder search must not fall back to linear index scan"
        );
        assert_eq!(
            score_bits(&bob_hits_with),
            score_bits(&bob_hits_without),
            "single-holder BM25 scores and order must be unaffected by withheld rows"
        );
        assert_eq!(
            bob_hits_with.iter().map(|h| &h.key).collect::<Vec<_>>(),
            vec![&rk_shared_1, &rk_shared_2]
        );
        let bob_served: BTreeSet<RowKey> = single_bob_with
            .served()
            .into_iter()
            .map(|s| s.key)
            .collect();
        assert_eq!(
            bob_served,
            BTreeSet::from([rk_shared_1.clone(), rk_shared_2.clone()]),
            "single-holder search must record only admitted returned hits in served()"
        );

        // 1b. Single-holder search as Owner holder A over store_with.
        let (frame_alice, mut cx_alice) =
            b.framed(&search_verb, alice, world(), query_bytes.clone());
        cx_alice.at = now;
        cx_alice.scope.at = now;
        assert_eq!(cx_alice.actor, cx_alice.for_whom);

        let single_alice = NarrowedView::new(
            &read_with,
            BodyOf::Core,
            Reader::Everything {
                reader: alice.id,
                at: now,
            },
            Vec::new(),
        );
        let spy_alice = SpyWordIndexView {
            inner: &single_alice,
            forward_word_index: false,
            find_words_hits: Cell::new(0),
            word_index_calls: Cell::new(0),
            index_scans: Cell::new(0),
        };
        let alice_hits: Vec<SearchHit> =
            output(&search_by_meaning(&cx_alice, &spy_alice, &frame_alice, |_| None).unwrap());
        assert_eq!(spy_alice.find_words_hits.get(), 1);
        assert_eq!(spy_alice.index_scans.get(), 0);
        let alice_hit_keys: BTreeSet<RowKey> = alice_hits.iter().map(|h| h.key.clone()).collect();
        assert_eq!(
            alice_hit_keys,
            BTreeSet::from([
                rk_shared_1.clone(),
                rk_shared_2.clone(),
                rk_private_high.clone(),
            ])
        );
        let alice_served: BTreeSet<RowKey> =
            single_alice.served().into_iter().map(|s| s.key).collect();
        assert_eq!(
            alice_served, alice_hit_keys,
            "single-holder Owner search must record only returned hits in served()"
        );

        // 2. Two-holder search (actor = alice != for_whom = bob) over store_with vs store_without.
        let (frame_two, mut cx_two) = b.framed(&search_verb, alice, world(), query_bytes.clone());
        cx_two.for_whom = bob;
        cx_two.at = now;
        cx_two.scope.at = now;
        assert_ne!(cx_two.actor, cx_two.for_whom);

        let two_with = NarrowedView::new(
            &read_with,
            BodyOf::Core,
            Reader::Everything {
                reader: alice.id,
                at: now,
            },
            vec![Reader::Value(bob_scope.clone())],
        )
        .judging_writes_by(&[true, true]);
        let two_without = NarrowedView::new(
            &read_without,
            BodyOf::Core,
            Reader::Everything {
                reader: alice.id,
                at: now,
            },
            vec![Reader::Value(bob_scope.clone())],
        )
        .judging_writes_by(&[true, true]);

        let spy_two = SpyWordIndexView {
            inner: &two_with,
            forward_word_index: false,
            find_words_hits: Cell::new(0),
            word_index_calls: Cell::new(0),
            index_scans: Cell::new(0),
        };
        let two_hits_with: Vec<SearchHit> =
            output(&search_by_meaning(&cx_two, &spy_two, &frame_two, |_| None).unwrap());
        let two_hits_without: Vec<SearchHit> =
            output(&search_by_meaning(&cx_two, &two_without, &frame_two, |_| None).unwrap());
        assert_eq!(
            spy_two.find_words_hits.get(),
            1,
            "two-holder search must use packed word index via find_words"
        );
        assert_eq!(
            spy_two.index_scans.get(),
            0,
            "two-holder search must not fall back to linear index scan"
        );
        assert_eq!(
            two_hits_with.iter().map(|h| &h.key).collect::<Vec<_>>(),
            vec![&rk_shared_1, &rk_shared_2],
            "two-holder search must return only rows admitted by both holders"
        );
        assert_eq!(
            score_bits(&two_hits_with),
            score_bits(&two_hits_without),
            "two-holder BM25 scores and order must match store without withheld rows bit-for-bit"
        );
        let two_served: BTreeSet<RowKey> = two_with.served().into_iter().map(|s| s.key).collect();
        assert_eq!(
            two_served,
            BTreeSet::from([rk_shared_1.clone(), rk_shared_2.clone()]),
            "two-holder search must record only admitted returned hits in served()"
        );
        for (withheld, encoded) in withheld_keys.iter().zip(&withheld_encoded) {
            assert!(!two_served.contains(*withheld));
            assert!(
                !two_served.iter().any(|k| k.key.ends_with(encoded)),
                "no index row for withheld row {withheld:?} may appear in served()"
            );
        }

        // 3. Raw Snapshot fallback with actor != for_whom uses word_index() without scan fallback
        // and omits rows withheld from the secondary holder.
        let (frame_raw, mut cx_raw) = b.framed(&search_verb, alice, world(), query_bytes);
        cx_raw.for_whom = bob;
        cx_raw.at = now;
        cx_raw.scope = ScopeValue {
            reader: alice.id,
            at: now,
            sights: bob_scope.sights,
        };
        let snap_with = store_with.snapshot();
        let snap_without = store_without.snapshot();
        let spy_raw = SpyWordIndexView {
            inner: &snap_with,
            forward_word_index: true,
            find_words_hits: Cell::new(0),
            word_index_calls: Cell::new(0),
            index_scans: Cell::new(0),
        };
        let raw_hits_with: Vec<SearchHit> =
            output(&search_by_meaning(&cx_raw, &spy_raw, &frame_raw, |_| None).unwrap());
        let raw_hits_without: Vec<SearchHit> =
            output(&search_by_meaning(&cx_raw, &snap_without, &frame_raw, |_| None).unwrap());
        assert!(
            spy_raw.word_index_calls.get() >= 1,
            "raw Snapshot fallback must use packed word_index()"
        );
        assert_eq!(
            spy_raw.index_scans.get(),
            0,
            "raw Snapshot fallback must not fall back to linear index scan"
        );
        assert_eq!(
            score_bits(&raw_hits_with),
            score_bits(&raw_hits_without),
            "raw Snapshot fallback BM25 scores and order must match store without withheld rows"
        );
    }

    struct ProbeSpyView<'a> {
        inner: &'a dyn View,
        vector_node_probes: std::cell::Cell<usize>,
    }

    impl<'a> ProbeSpyView<'a> {
        fn new(inner: &'a dyn View) -> Self {
            Self {
                inner,
                vector_node_probes: std::cell::Cell::new(0),
            }
        }

        fn note_probe(&self, table: &Name) {
            if *table == core_memory::index::TABLE_VECTOR_NODE {
                self.vector_node_probes
                    .set(self.vector_node_probes.get() + 1);
            }
        }
    }

    impl View for ProbeSpyView<'_> {
        fn word_index(&self) -> Option<&dyn core_rows::words::WordIndex> {
            self.inner.word_index()
        }

        fn find_words(
            &self,
            query: &Query,
            scope: Option<&core_rows::scope::ScopeValue>,
            each: &mut dyn FnMut(core_rows::memory::Hit) -> bool,
        ) -> Option<()> {
            self.inner.find_words(query, scope, each)
        }

        fn get(&self, key: &RowKey) -> Option<Row> {
            self.inner.get(key)
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.inner.scan(table, prefix)
        }

        fn scan_in_time(&self, table: &Name, prefix: &[u8], each: &mut dyn FnMut(Row)) -> bool {
            self.inner.scan_in_time(table, prefix, each)
        }

        fn scan_range(
            &self,
            table: &Name,
            from: &[u8],
            to: Option<&[u8]>,
            limit: usize,
        ) -> Vec<(Vec<u8>, Row)> {
            self.inner.scan_range(table, from, to, limit)
        }

        fn seq(&self) -> u64 {
            self.inner.seq()
        }

        fn fault(&self) -> Option<Refusal> {
            self.inner.fault()
        }

        fn callers_value(&self, key: &RowKey) -> Option<core_rows::scope::ScopeValue> {
            self.inner.callers_value(key)
        }

        fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
            self.inner.kind_of(kind)
        }

        fn document_admitted(&self, entity: EntityId) -> bool {
            self.inner.document_admitted(entity)
        }

        fn document_admitted_over(
            &self,
            staged: &dyn core_rows::store::StagedView,
            entity: EntityId,
        ) -> Option<bool> {
            self.inner.document_admitted_over(staged, entity)
        }

        fn row_admitted_for_all_holders(&self, key: &RowKey) -> Option<bool> {
            self.inner.row_admitted_for_all_holders(key)
        }

        fn row_admitted_for_all_holders_over(
            &self,
            staged: &dyn core_rows::store::StagedView,
            key: &RowKey,
        ) -> Option<bool> {
            self.inner.row_admitted_for_all_holders_over(staged, key)
        }

        fn probe_search_index_get(&self, key: &RowKey) -> Option<Row> {
            self.note_probe(&key.table);
            self.inner.probe_search_index_get(key)
        }

        fn probe_search_index_get_over(
            &self,
            staged: &dyn core_rows::store::StagedView,
            key: &RowKey,
        ) -> Option<Option<Row>> {
            self.note_probe(&key.table);
            self.inner.probe_search_index_get_over(staged, key)
        }

        fn probe_search_index_scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.note_probe(table);
            self.inner.probe_search_index_scan(table, prefix)
        }

        fn probe_search_index_scan_over(
            &self,
            staged: &dyn core_rows::store::StagedView,
            table: &Name,
            prefix: &[u8],
        ) -> Option<Vec<(Vec<u8>, Row)>> {
            self.note_probe(table);
            self.inner
                .probe_search_index_scan_over(staged, table, prefix)
        }

        fn probe_search_index_scan_in_time(
            &self,
            table: &Name,
            prefix: &[u8],
            each: &mut dyn FnMut(Row),
        ) -> bool {
            self.note_probe(table);
            self.inner
                .probe_search_index_scan_in_time(table, prefix, each)
        }

        fn probe_search_index_scan_in_time_over(
            &self,
            staged: &dyn core_rows::store::StagedView,
            table: &Name,
            prefix: &[u8],
            each: &mut dyn FnMut(Row),
        ) -> Option<bool> {
            self.note_probe(table);
            self.inner
                .probe_search_index_scan_in_time_over(staged, table, prefix, each)
        }

        fn probe_search_index_scan_range(
            &self,
            table: &Name,
            from: &[u8],
            to: Option<&[u8]>,
            limit: usize,
        ) -> Vec<(Vec<u8>, Row)> {
            self.note_probe(table);
            self.inner
                .probe_search_index_scan_range(table, from, to, limit)
        }

        fn probe_search_index_scan_range_over(
            &self,
            staged: &dyn core_rows::store::StagedView,
            table: &Name,
            from: &[u8],
            to: Option<&[u8]>,
            limit: usize,
        ) -> Option<Vec<(Vec<u8>, Row)>> {
            self.note_probe(table);
            self.inner
                .probe_search_index_scan_range_over(staged, table, from, to, limit)
        }

        fn weighs(&self, begins: bool) -> bool {
            self.inner.weighs(begins)
        }

        fn returns(&self, key: &RowKey) {
            self.inner.returns(key);
        }

        fn ahead(&self, keys: &[RowKey]) {
            self.inner.ahead(keys);
        }

        fn past_deadline(&self) -> bool {
            self.inner.past_deadline()
        }

        fn has_time_for(&self, looked: usize) -> bool {
            self.inner.has_time_for(looked)
        }
    }

    #[test]
    fn search_probe_limit_zero_returns_all_visible_hits() {
        use core_gate_read::overlay::Overlay;
        use core_gate_read::types::{ReadState, Times};
        use core_gate_read::verbs::VerbTable;
        use core_gate_read::view::{BodyOf, NarrowedView, Reader};
        use core_memory::index::{
            IndexedRow, NodeEntry, TABLE_VECTOR, TABLE_VECTOR_NODE, VectorEntry, encode_row_key,
            node_key, text_fingerprint, unnamed_space, vector_key,
        };
        use core_rows::scope::{ScopeValue, Sight, Window, level};
        use core_rows::store::{Batch, Change, Stamp};
        use std::collections::BTreeSet;
        use std::sync::Arc;

        let mut b = Bench::new();
        let alice = b.person("alice", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        b.owner(alice);

        let (store, mut write) = core_store::Store::open_in_memory();
        write.set_kinds(&b.tables.kinds).expect("kinds set");

        let put_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == PUT_RECORD)
            .expect("memory.put_record exists");
        let search_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == SEARCH)
            .expect("memory.search exists");

        let write_when = Moment(2);
        let space = unnamed_space();
        let empty_snap = store.snapshot();
        let facts = b.facts();
        let mut batch = Batch::new();

        let make_vec = |key: &RowKey, lvl: u8, text: &str| {
            let entry = VectorEntry {
                of: IndexedRow {
                    row: key.clone(),
                    place: world(),
                    written: write_when,
                    level: lvl,
                    sources: Vec::new(),
                },
                vector: vec![1.0, 0.0],
                text: text_fingerprint(text),
                space,
            };
            core_memory::stored::draft(
                vector_key(&encode_row_key(key)),
                TABLE_VECTOR,
                world(),
                &entry,
            )
        };

        let stage_record = |origin: &str, text: &str, lvl: u8| -> (RowKey, Batch) {
            let mut input = record_input(text, Source::Observed);
            input.level = lvl;
            input.origin = origin.as_bytes().to_vec();
            let (frame, mut cx) = b.framed(
                &put_verb,
                alice,
                world(),
                postcard::to_allocvec(&input).unwrap(),
            );
            cx.at = write_when;
            cx.scope.at = write_when;
            let ans = put_record(&cx, &empty_snap, &frame, &facts).unwrap();
            let key: RowKey = output(&ans);
            let rec_batch = ans.batch.put(make_vec(&key, lvl, text));
            (key, rec_batch)
        };

        // 130 > 128 (BEAM_SEARCH) proves limit == 0 is neither empty nor truncated to HNSW.
        let mut visible_keys = BTreeSet::new();
        let mut visible_list = Vec::with_capacity(130);
        for i in 0..130usize {
            let (key, rec_batch) = stage_record(
                &format!("limit-zero-vis-{i:03}"),
                &format!("amber probe item {i:03}"),
                level::PUBLIC,
            );
            batch = batch.and(rec_batch);
            visible_keys.insert(key.clone());
            visible_list.push(key);
        }
        let (rk_private, priv_batch) = stage_record(
            "limit-zero-private",
            "amber probe private secret",
            level::PRIVATE,
        );
        batch = batch.and(priv_batch);
        let (rk_sealed, sealed_batch) = stage_record(
            "limit-zero-sealed",
            "amber probe sealed secret",
            level::SEALED,
        );
        batch = batch.and(sealed_batch);

        let enc_0 = encode_row_key(&visible_list[0]);
        let enc_1 = encode_row_key(&visible_list[1]);
        batch = batch
            .put(core_memory::stored::draft(
                node_key(&space, &enc_0),
                TABLE_VECTOR_NODE,
                world(),
                &NodeEntry {
                    neighbours: vec![enc_1.clone()],
                },
            ))
            .put(core_memory::stored::draft(
                node_key(&space, &enc_1),
                TABLE_VECTOR_NODE,
                world(),
                &NodeEntry {
                    neighbours: vec![enc_0],
                },
            ));

        write
            .apply(Change::from_batch(
                batch,
                &Stamp {
                    who: alice.id,
                    when: write_when,
                    basis: id("limit-zero-seed"),
                    machine: b.machine,
                },
            ))
            .expect("seed batch applies");

        let now = Moment(10);
        let read = ReadState {
            snapshot: store.snapshot(),
            folded: Arc::new(b.folded.clone()),
            tables: Arc::new(b.tables.clone()),
            verbs: Arc::new(VerbTable::default()),
            copy: core_rows::replica::CopyState {
                storage: b.copy,
                joined: true,
            },
            machine: b.machine,
            times: Times {
                recording: now,
                authority: now,
            },
        };
        let bob_scope = ScopeValue {
            reader: bob.id,
            at: now,
            sights: vec![Sight {
                place: world(),
                window: Window::ALWAYS,
                floor: level::PUBLIC,
            }],
        };

        let make_narrowed = || {
            NarrowedView::new(
                &read,
                BodyOf::Core,
                Reader::Value(bob_scope.clone()),
                Vec::new(),
            )
        };

        // 1. Direct search_hits_over_probe and AllHoldersSearchView::find_words with Query.limit == 0
        // over Overlay<NarrowedView> (no packed word index) with TABLE_VECTOR_NODE present.
        let direct_narrowed = make_narrowed();
        let direct_overlay = Overlay::new(&direct_narrowed);
        let direct_spy = ProbeSpyView::new(&direct_overlay);
        let (_, mut cx_direct) = b.framed(&search_verb, bob, world(), Vec::new());
        cx_direct.at = now;
        cx_direct.scope = bob_scope.clone();
        let filtered = AllHoldersSearchView::new(&direct_spy, &cx_direct);
        assert!(
            filtered.has_narrowed_probe,
            "Overlay over NarrowedView must expose the narrowed search-index probe seam"
        );

        let direct_queries = [
            Query {
                words: Some("amber".into()),
                vector: None,
                vector_space: None,
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 0,
                inside: Vec::new(),
            },
            Query {
                words: None,
                vector: Some(vec![1.0, 0.0]),
                vector_space: None,
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 0,
                inside: Vec::new(),
            },
            Query {
                words: Some("amber".into()),
                vector: Some(vec![1.0, 0.0]),
                vector_space: None,
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 0,
                inside: Vec::new(),
            },
        ];

        for cut in &direct_queries {
            direct_spy.vector_node_probes.set(0);
            let hits = search_hits_over_probe(&filtered, &bob_scope, cut);
            let hit_keys: BTreeSet<RowKey> = hits.into_iter().map(|h| h.row).collect();
            assert_eq!(
                hit_keys, visible_keys,
                "direct search_hits_over_probe(limit=0) must return all 130 visible rows and withhold private/sealed rows"
            );
            assert!(!hit_keys.contains(&rk_private));
            assert!(!hit_keys.contains(&rk_sealed));
            assert_eq!(
                direct_spy.vector_node_probes.get(),
                0,
                "limit == 0 must never route into bounded HNSW"
            );

            let mut via_find_words = BTreeSet::new();
            let ran = filtered.find_words(cut, Some(&bob_scope), &mut |hit| {
                via_find_words.insert(hit.row);
                true
            });
            assert!(
                ran.is_some(),
                "AllHoldersSearchView::find_words must answer via probe seam"
            );
            assert_eq!(
                via_find_words, visible_keys,
                "AllHoldersSearchView::find_words(limit=0) must return all 130 visible rows"
            );
            assert_eq!(
                direct_spy.vector_node_probes.get(),
                0,
                "find_words with limit == 0 must never route into bounded HNSW"
            );
        }
        assert!(
            direct_narrowed.served().is_empty(),
            "phase-1 probe calls must not record rows into served()"
        );

        // 2. End-to-end memory.search (search_by_meaning) with SearchQuery.limit == 0 over
        // Overlay<NarrowedView> (no packed word index) for words-only, vector-only, and hybrid.
        let e2e_queries = [
            SearchQuery {
                words: Some("amber".into()),
                vector: None,
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 0,
                inside: Vec::new(),
            },
            SearchQuery {
                words: None,
                vector: Some(vec![1.0, 0.0]),
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 0,
                inside: Vec::new(),
            },
            SearchQuery {
                words: Some("amber".into()),
                vector: Some(vec![1.0, 0.0]),
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 0,
                inside: Vec::new(),
            },
            SearchQuery {
                words: Some("amber".into()),
                vector: Some(vec![1.0, 0.0]),
                tables: Vec::new(),
                limit: 0,
                inside: Vec::new(),
            },
        ];

        for query in &e2e_queries {
            let narrowed = make_narrowed();
            let overlay = Overlay::new(&narrowed);
            let spy = ProbeSpyView::new(&overlay);
            let (frame, mut cx) = b.framed(
                &search_verb,
                bob,
                world(),
                postcard::to_allocvec(query).unwrap(),
            );
            cx.at = now;
            cx.scope = bob_scope.clone();
            let hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx, &spy, &frame, |_| None).unwrap());
            let hit_keys: BTreeSet<RowKey> = hits.into_iter().map(|h| h.key).collect();
            assert_eq!(
                hit_keys, visible_keys,
                "memory.search(limit=0) must return all 130 visible rows and withhold private/sealed rows"
            );
            assert!(!hit_keys.contains(&rk_private));
            assert!(!hit_keys.contains(&rk_sealed));
            assert_eq!(
                spy.vector_node_probes.get(),
                0,
                "memory.search(limit=0) must never route into bounded HNSW"
            );
            let served: BTreeSet<RowKey> = narrowed.served().into_iter().map(|s| s.key).collect();
            assert_eq!(
                served, visible_keys,
                "memory.search(limit=0) must record only returned visible hits in served()"
            );
        }
    }

    #[test]
    fn search_probe_empty_tables_preserves_non_owner_kept_conversation_hits() {
        use core_decls::grant::Holder;
        use core_gate_read::types::{ReadState, Times};
        use core_gate_read::verbs::VerbTable;
        use core_gate_read::view::{BodyOf, NarrowedView, Reader};
        use core_memory::index::{
            IndexDoc, IndexedRow, NodeEntry, TABLE_VECTOR, TABLE_VECTOR_NODE, VectorEntry,
            encode_row_key, entries_for, node_key, text_fingerprint, unnamed_space, vector_key,
        };
        use core_rows::conversation::{
            ConversationBody, ConversationId, SessionId, TABLE_CONVERSATION, TABLE_TURN, TurnBody,
            TurnId, Within, conversation_key, turn_key,
        };
        use core_rows::scope::{ScopeValue, Sight, Window, level};
        use core_rows::store::{Batch, Change, Draft, Indexed, Stamp};
        use core_scope::log::History;
        use core_scope::roles::RoomRoles;
        use core_scope::room::RoomRoster;
        use core_scope::{Actor, ActorKind, KIND_ROOM_ROSTER, TABLE_ROOM};
        use std::collections::BTreeSet;
        use std::sync::Arc;

        let mut b = Bench::new();
        let alice = b.person("alice", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        let carol = b.person("carol", PersonKind::Human);
        b.owner(alice);

        let (store, mut write) = core_store::Store::open_in_memory();
        write.set_kinds(&b.tables.kinds).expect("kinds set");

        let put_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == PUT_RECORD)
            .expect("memory.put_record exists");
        let search_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == SEARCH)
            .expect("memory.search exists");

        let room_place = project("studio");
        let alice_actor = Actor {
            who: alice.id,
            kind: ActorKind::Human,
        };
        let room = RoomRoster::make_at(room_place, RoomRoles::shipped(), &alice_actor, Moment(1))
            .expect("room created")
            .roster;
        let room = room
            .add(&alice_actor, bob.id, History::Full, None, Moment(2))
            .expect("bob admitted to room")
            .roster;

        let write_when = Moment(3);
        let space = unnamed_space();
        let conv_id = ConversationId::of(&[b"kept-probe-conv"]);
        let session_id = SessionId::of(&[b"kept-probe-session"]);
        let turn_id = TurnId::of(&[b"kept-probe-turn"]);
        let conv_key = conversation_key(conv_id);
        let turn_row_key = turn_key(conv_id, turn_id);
        let conv_body = ConversationBody {
            person: alice.id,
            at: write_when,
            level: level::PUBLIC,
            within: Some(Within::Room(room.room())),
            kept: Vec::new(),
        };
        let turn_text = "cobalt lantern room conversation";
        let turn_body = TurnBody {
            conversation: conv_id,
            session: session_id,
            author: alice.id,
            at: write_when,
            follows: None,
            thread: None,
            text: turn_text.into(),
            level: level::PUBLIC,
            kept: Vec::new(),
        };

        let rec_text = "cobalt lantern ordinary record";
        let mut rec_input = record_input(rec_text, Source::Observed);
        rec_input.level = level::PUBLIC;
        rec_input.origin = b"kept-probe-ordinary-record".to_vec();
        let (put_frame, mut put_cx) = b.framed(
            &put_verb,
            alice,
            room_place,
            postcard::to_allocvec(&rec_input).unwrap(),
        );
        put_cx.at = write_when;
        put_cx.scope.at = write_when;
        let empty_snap = store.snapshot();
        let facts = b.facts();
        let rec_ans = put_record(&put_cx, &empty_snap, &put_frame, &facts).unwrap();
        let rk_record: RowKey = output(&rec_ans);

        let turn_doc = IndexDoc {
            text: Some(turn_text.into()),
            ..IndexDoc::new(turn_row_key.clone(), room_place, write_when, level::PUBLIC)
        };
        let turn_word_idx = entries_for(
            &empty_snap,
            &turn_doc,
            &Indexed {
                words: true,
                vector: false,
                graph: false,
            },
        );

        let make_vec = |key: &RowKey, text: &str| {
            let entry = VectorEntry {
                of: IndexedRow {
                    row: key.clone(),
                    place: room_place,
                    written: write_when,
                    level: level::PUBLIC,
                    sources: Vec::new(),
                },
                vector: vec![1.0, 0.0],
                text: text_fingerprint(text),
                space,
            };
            core_memory::stored::draft(
                vector_key(&encode_row_key(key)),
                TABLE_VECTOR,
                room_place,
                &entry,
            )
        };

        let enc_turn = encode_row_key(&turn_row_key);
        let enc_record = encode_row_key(&rk_record);

        let batch = Batch::new()
            .put(Draft::new(
                RowKey::by_id(TABLE_ROOM, room.room()),
                KIND_ROOM_ROSTER,
                room_place,
                room.to_bytes(),
            ))
            .put(
                Draft::in_form(conv_key.clone(), TABLE_CONVERSATION, room_place, &conv_body)
                    .expect("conversation draft"),
            )
            .put(
                Draft::in_form(turn_row_key.clone(), TABLE_TURN, room_place, &turn_body)
                    .expect("turn draft"),
            )
            .and(rec_ans.batch)
            .and(turn_word_idx)
            .put(make_vec(&turn_row_key, turn_text))
            .put(make_vec(&rk_record, rec_text))
            .put(core_memory::stored::draft(
                node_key(&space, &enc_turn),
                TABLE_VECTOR_NODE,
                room_place,
                &NodeEntry {
                    neighbours: vec![enc_record.clone()],
                },
            ))
            .put(core_memory::stored::draft(
                node_key(&space, &enc_record),
                TABLE_VECTOR_NODE,
                room_place,
                &NodeEntry {
                    neighbours: vec![enc_turn.clone()],
                },
            ));

        write
            .apply(Change::from_batch(
                batch,
                &Stamp {
                    who: alice.id,
                    when: write_when,
                    basis: id("kept-probe-seed"),
                    machine: b.machine,
                },
            ))
            .expect("kept probe seed applies");

        let now = Moment(10);
        let read = ReadState {
            snapshot: store.snapshot(),
            folded: Arc::new(b.folded.clone()),
            tables: Arc::new(b.tables.clone()),
            verbs: Arc::new(VerbTable::default()),
            copy: core_rows::replica::CopyState {
                storage: b.copy,
                joined: true,
            },
            machine: b.machine,
            times: Times {
                recording: now,
                authority: now,
            },
        };

        let bob_sights = room.sights_of(&bob.id);
        assert!(
            !bob_sights.is_empty(),
            "admitted room member must hold room sights"
        );
        let bob_scope = ScopeValue {
            reader: bob.id,
            at: now,
            sights: bob_sights,
        };
        let carol_scope = ScopeValue {
            reader: carol.id,
            at: now,
            sights: vec![Sight {
                place: room_place,
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }],
        };

        let run_search = |who: Holder,
                          scope: &ScopeValue,
                          query: &SearchQuery|
         -> (BTreeSet<RowKey>, usize, BTreeSet<RowKey>) {
            let narrowed = NarrowedView::new(
                &read,
                BodyOf::Core,
                Reader::Value(scope.clone()),
                Vec::new(),
            );
            let spy = ProbeSpyView::new(&narrowed);
            let (frame, mut cx) = b.framed(
                &search_verb,
                who,
                room_place,
                postcard::to_allocvec(query).unwrap(),
            );
            cx.at = now;
            cx.scope = scope.clone();
            let hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx, &spy, &frame, |_| None).unwrap());
            let hit_keys: BTreeSet<RowKey> = hits.into_iter().map(|h| h.key).collect();
            let served_keys: BTreeSet<RowKey> =
                narrowed.served().into_iter().map(|s| s.key).collect();
            (hit_keys, spy.vector_node_probes.get(), served_keys)
        };

        let both_expected = BTreeSet::from([turn_row_key.clone(), rk_record.clone()]);
        let record_only = BTreeSet::from([rk_record.clone()]);

        // 1. Vector-only and hybrid searches with empty tables (all tables, including KEPT_TABLES)
        // and 1 <= limit <= 128 must return the conversation hit for admitted non-owner bob.
        let empty_table_queries = [
            SearchQuery {
                words: None,
                vector: Some(vec![1.0, 0.0]),
                tables: Vec::new(),
                limit: 10,
                inside: Vec::new(),
            },
            SearchQuery {
                words: Some("cobalt".into()),
                vector: Some(vec![1.0, 0.0]),
                tables: Vec::new(),
                limit: 10,
                inside: Vec::new(),
            },
        ];

        for query in &empty_table_queries {
            let (bob_hits, bob_probes, _) = run_search(bob, &bob_scope, query);
            assert_eq!(
                bob_hits, both_expected,
                "admitted non-owner must see KEPT_TABLES conversation hit alongside TABLE_RECORD when tables is empty"
            );
            assert_eq!(
                bob_probes, 0,
                "empty tables includes KEPT_TABLES and must bypass HNSW in favor of search_narrowed"
            );

            // Unauthorized non-member carol (even with place sight) must never see the conversation row.
            let (carol_hits, carol_probes, carol_served) = run_search(carol, &carol_scope, query);
            assert_eq!(
                carol_hits, record_only,
                "unauthorized non-member must receive zero hits for KEPT_TABLES conversation row"
            );
            assert_eq!(carol_probes, 0);
            assert!(!carol_served.contains(&turn_row_key));
            assert!(!carol_served.contains(&conv_key));
            assert!(
                !carol_served.iter().any(|k| k.key.ends_with(&enc_turn)),
                "no index row for withheld conversation turn may appear in non-member served()"
            );
        }

        // 2. Explicit non-kept tables: vec![TABLE_RECORD] with 1 <= limit <= 128 still uses the
        // HNSW path cleanly and returns the visible TABLE_RECORD hit.
        let explicit_record_queries = [
            SearchQuery {
                words: None,
                vector: Some(vec![1.0, 0.0]),
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 10,
                inside: Vec::new(),
            },
            SearchQuery {
                words: Some("cobalt".into()),
                vector: Some(vec![1.0, 0.0]),
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 10,
                inside: Vec::new(),
            },
        ];

        for query in &explicit_record_queries {
            let (bob_hits, bob_probes, _) = run_search(bob, &bob_scope, query);
            assert_eq!(
                bob_hits, record_only,
                "explicit TABLE_RECORD search must return the visible TABLE_RECORD hit"
            );
            assert!(
                bob_probes >= 1,
                "explicit non-kept TABLE_RECORD search with 1 <= limit <= 128 must still use the HNSW path"
            );
        }
    }
}
