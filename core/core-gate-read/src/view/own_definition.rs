//! What a bound resident reads of its OWN definition through the agent-definitions pack, from a place the definition
//! encloses. A resident bound at the vault that holds its powers at one project alone has no sight of Memory at the
//! vault, and there stand the version it was made from and the document of it. The `agentdef.made` row says which
//! versions those are; this module lets the body of `agentdef`, and no other, be given exactly those rows for the
//! resident that calls, and for no other reader of the act.
//!
//! It names rows; it opens none. Each row named is still read by Memory's own rule for one reader
//! ([`NarrowedView::memory_admits_in`]), by a value of ONE sight, at that row's own place and no higher than the band
//! the pack saves a definition at ([`level::PRIVATE`]): a seal, a redaction, a holders list, a roster, named readers, a
//! source above that band and a narrowed Grant's exception withhold it as they withhold any row. What a run may see and
//! what an input-only run was given are asked before this.
// OWN FORM: this crate cannot name the pack's crate, so the row of `agentdef.made` and the origins of the pack's
// entities are spelt here a second time, as `core-gate`'s `run_cut::forks` spells them for the spawn.

use super::{HeldFor, NarrowedView, Reader, RowRead, side_table};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_memory::index::{TABLE_ORDER, TABLE_ORDER_ROW};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::{Held, SourceMark};
use core_pack_api::ContentHash;
use core_pack_api::definition::Cut;
use core_rows::memory::{EntityId, TABLE_ENTITY};
use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window, level};
use core_rows::store::{Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// The one pack whose body this is for.
pub(crate) const AGENTDEF: Name = Name::new("agentdef");
const MADE: Name = Name::new("agentdef.made");
const DEFINITION: Name = Name::new("agentdef.definition");
const DOCUMENT: Name = Name::new("agentdef.document");
const MODEL_LABELS: Name = Name::new("agentdef.model_labels");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct VersionRef {
    definition: Id,
    version: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum MadeAs {
    Resident,
    Run,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Exact {
    version: VersionRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cut: Option<Cut>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MadeRow {
    from: VersionRef,
    made: Id,
    made_as: MadeAs,
    by: Id,
    at: Moment,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    chain: Vec<Exact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    digest: Option<ContentHash>,
}

/// A binding as the pack writes one, for the tests of the judge's view.
#[cfg(test)]
pub(crate) fn made_of(definition: Id, version: u32, made: Id, resident: bool) -> MadeRow {
    let from = VersionRef {
        definition,
        version,
    };
    MadeRow {
        from,
        made,
        made_as: if resident {
            MadeAs::Resident
        } else {
            MadeAs::Run
        },
        by: made,
        at: Moment(10),
        chain: vec![Exact {
            version: from,
            cut: None,
        }],
        digest: None,
    }
}

pub(crate) fn version_id(definition: &Id, version: u32) -> EntityId {
    let origin = format!("{}/v{version}", definition.to_hex());
    EntityId::of(&[DEFINITION.as_str().as_bytes(), origin.as_bytes()])
}

pub(crate) fn document_id(definition: &Id) -> EntityId {
    EntityId::of(&[DOCUMENT.as_str().as_bytes(), definition.to_hex().as_bytes()])
}

/// The rows of one resident's own definition, by what its `agentdef.made` rows name.
pub(crate) struct OwnDefinition {
    resident: Id,
    at: Moment,
    /// The place of the call: only a row that stands there or at a place around it is named.
    call: Place,
    versions: BTreeSet<EntityId>,
    documents: BTreeSet<EntityId>,
    /// Whether every edit of a document may be named, so that a document is given whole or not at all. Asked once of
    /// one snapshot.
    whole: RefCell<BTreeMap<EntityId, bool>>,
}

impl OwnDefinition {
    /// The rows of the definition `resident` is bound to, for a call at `call`: of each binding of it as a resident
    /// that stands at `call` or around it, and whose place `readable` lets it read at. `None`: it is bound to none.
    pub(crate) fn of(
        view: &dyn View,
        resident: Id,
        at: Moment,
        call: Place,
        readable: impl Fn(&Place) -> bool,
    ) -> Option<OwnDefinition> {
        let mut own = OwnDefinition {
            resident,
            at,
            call,
            versions: BTreeSet::new(),
            documents: BTreeSet::new(),
            whole: RefCell::default(),
        };
        for (_, row) in view.scan(&MADE, b"") {
            if row.kind != MADE || !call.is_inside(&row.place) {
                continue;
            }
            let Ok(made) = row.read_in_form::<MadeRow>() else {
                continue;
            };
            if made.made != resident || made.made_as != MadeAs::Resident || !readable(&row.place) {
                continue;
            }
            // A row from before versions had cuts names the one version it was made from.
            let mut versions: Vec<VersionRef> = made.chain.iter().map(|one| one.version).collect();
            if versions.is_empty() {
                versions.push(made.from);
            }
            for version in &versions {
                own.versions
                    .insert(version_id(&version.definition, version.version));
                own.documents.insert(document_id(&version.definition));
            }
        }
        (!own.versions.is_empty()).then_some(own)
    }

    /// Another snapshot is read from now on.
    pub(super) fn forget(&self) {
        self.whole.borrow_mut().clear();
    }

    /// The place of the entity `entity` where it is a row of this definition; `text`: what is read is of its document.
    fn place_of(&self, view: &dyn View, entity: EntityId, text: bool) -> Option<Place> {
        let key = core_memory::entity_key(entity);
        let row = view.get(&key)?;
        let named = if self.versions.contains(&entity) {
            row.kind == DEFINITION && !text
        } else if self.documents.contains(&entity) {
            row.kind == DOCUMENT && self.document_named(view, entity)
        } else {
            row.kind == MODEL_LABELS && !text && self.labels_named(view, &key)
        };
        (named && self.stands_around(view, &key, &row)).then_some(row.place)
    }

    /// The labels of the models stand beside the version they were saved with and are written from it alone.
    fn labels_named(&self, view: &dyn View, key: &RowKey) -> bool {
        let Held::Lineage(lineage) = core_memory::lineage_held(view, key) else {
            return false;
        };
        let own = |source: &RowKey| {
            entity_at(source).is_some_and(|version| self.versions.contains(&version))
        };
        !lineage.written_from.is_empty() && lineage.written_from.iter().all(own)
    }

    fn document_named(&self, view: &dyn View, entity: EntityId) -> bool {
        if let Some(whole) = self.whole.borrow().get(&entity) {
            return *whole;
        }
        let edits = view.scan(&TABLE_DOCUMENT, &entity.0.to_stored());
        let whole = edits
            .into_iter()
            .all(|(key, edit)| self.stands_around(view, &RowKey::new(TABLE_DOCUMENT, key), &edit));
        self.whole.borrow_mut().insert(entity, whole);
        whole
    }

    /// The row stands at the call's place or around it, and so does everything its words came from: what was taken
    /// from another project, or from a place beside the call's, is not opened by the binding.
    fn stands_around(&self, view: &dyn View, key: &RowKey, row: &Row) -> bool {
        self.call.is_inside(&row.place)
            && match core_memory::lineage_held(view, key) {
                Held::Ground => true,
                Held::Unreadable => false,
                Held::Lineage(lineage) => lineage.sources.values().all(|source| match source {
                    SourceMark::Seen { place, .. } => self.call.is_inside(place),
                    SourceMark::Unknown => false,
                }),
            }
    }

    /// The resident as a reader of the one place `place`, no higher than the pack saves a definition.
    fn reader_at(&self, place: Place) -> Reader {
        Reader::Value(ScopeValue {
            reader: self.resident,
            at: self.at,
            sights: vec![Sight {
                place,
                window: Window::ALWAYS,
                floor: level::PRIVATE,
            }],
        })
    }
}

fn entity_at(key: &RowKey) -> Option<EntityId> {
    (key.table == TABLE_ENTITY)
        .then(|| Id::from_stored(&key.key).map(EntityId))
        .flatten()
}

/// The entity a row of Memory is of, and whether the row is of its document: an entity, an edit of its document, a side
/// row of either or its place in Memory's order. Every other index names nothing here, so a search finds none of it.
fn entity_of(key: &RowKey, row: &Row) -> Option<(EntityId, bool)> {
    let about = if side_table(&key.table) {
        core_memory::keys::row_of_side_key(key)?
    } else if key.table == TABLE_ORDER || key.table == TABLE_ORDER_ROW {
        core_memory::index::entry_of(key, row)?.row
    } else {
        key.clone()
    };
    if about.table == TABLE_DOCUMENT {
        return core_memory::keys::entity_of_document_key(&about).map(|entity| (entity, true));
    }
    entity_at(&about).map(|entity| (entity, false))
}

impl NarrowedView {
    /// Lets the body of `agentdef` be given the rows `own` names, for the caller of the act.
    pub(crate) fn with_own_definition(mut self, own: Option<OwnDefinition>) -> NarrowedView {
        self.row_judgements.get_mut().clear();
        self.own_definition = own.map(Box::new);
        self
    }

    /// True where the row is of the caller's own definition and Memory's rule gives it to the caller as a reader of
    /// that row's place. Asked for the caller alone, of a row its own value does not give.
    pub(super) fn own_definition_admits(
        &self,
        read: RowRead<'_>,
        pack: &Name,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        let Some(own) = self.own_definition.as_deref().filter(|_| *pack == AGENTDEF) else {
            return false;
        };
        let view = read.rows();
        let Some((entity, text)) = entity_of(key, row) else {
            return false;
        };
        let Some(place) = own.place_of(view, entity, text) else {
            return false;
        };
        // A narrowed Grant's exception holds here too.
        if let Some(Reader::Narrowed(narrowed)) = self.readers.first() {
            let about = core_memory::entity_key(entity);
            let blocked = view
                .get(&about)
                .is_none_or(|row| narrowed.narrowing_blocks_content_row_in(view, &about, &row));
            if blocked || (text && narrowed.narrowing_blocks_document_in(view, entity)) {
                return false;
            }
        }
        self.memory_admits_in(read, &own.reader_at(place), HeldFor::Itself, key, row)
    }
}
