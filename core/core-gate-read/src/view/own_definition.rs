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
//!
//! Of the document of a definition the binding gives CUTS and not the line: two machines can each save a version under
//! one number, and later saves go on in the same document. So where the caller holds the document by its binding alone,
//! this view gives the rows its `agentdef.made` rows' cuts are made of (`core_memory::layout_ops::rows_of_cut`) and no
//! other row of the document, whoever asks the view for them; a binding that keeps no cut gives none. Memory's rule for
//! a document is asked of those rows alone: one of them withheld withholds them all, and what was written beside or
//! after them neither shows nor takes anything. Memory's door (`crate::memory_door`) answers the document at those cuts
//! and at no other: not as it stands now, not at a save made beside its own, not at a later one.
// OWN FORM: this crate cannot name the pack's crate, so the row of `agentdef.made` and the origins of the pack's
// entities are spelt here a second time, as `core-gate`'s `run_cut::forks` spells them for the spawn.

use super::{HeldFor, NarrowedView, Reader, RowRead, side_table};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_memory::index::{TABLE_ORDER, TABLE_ORDER_ROW};
use core_memory::layout_ops::rows_of_cut;
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::{Held, SourceMark};
use core_pack_api::ContentHash;
use core_pack_api::definition::{Cut, Frontiers};
use core_rows::document::{DocumentId, Version};
use core_rows::memory::{EntityId, TABLE_ENTITY};
use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window, level};
use core_rows::store::{Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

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
    /// The saves those versions were when the agent was made: for the pack's own reads. A row with a field that is not
    /// named here would not read at all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    saves: Vec<Id>,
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
        saves: Vec::new(),
    }
}

/// The same binding, kept at the cuts `at` of its definition's document.
#[cfg(test)]
pub(crate) fn made_at(mut made: MadeRow, at: &[&Frontiers]) -> MadeRow {
    let line = DocumentId::head(document_id(&made.from.definition));
    let exact = |at: &&Frontiers| Exact {
        version: made.from,
        cut: Some(Cut {
            line,
            at: (*at).clone(),
        }),
    };
    made.chain = at.iter().map(exact).collect();
    made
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
    /// Where the resident is bound in each of those documents: the cuts its rows keep, each of the document's one line.
    /// A document without one (the resident was bound before its definition had a document) is given at no cut.
    document_cuts: BTreeMap<EntityId, BTreeSet<Frontiers>>,
    /// Whether the caller holds a document by this binding alone. Asked once of one snapshot.
    bound_alone: RefCell<BTreeMap<EntityId, bool>>,
    /// The rows of each document that its cuts are made of ([`OwnDefinition::named_rows`]). Asked once of one snapshot.
    named: RefCell<BTreeMap<EntityId, DocumentRows>>,
    /// Those of them the caller is given: all or none. Asked once of one snapshot.
    given: RefCell<BTreeMap<EntityId, DocumentRows>>,
}

/// Rows of one document; `None`: it is withheld.
type DocumentRows = Option<Arc<BTreeSet<RowKey>>>;

/// The answer kept in `kept` for `entity`, else what `ask` says. A read over rows that are not written yet neither takes
/// an answer of the snapshot nor leaves one.
fn once_a_snapshot(
    kept: &RefCell<BTreeMap<EntityId, DocumentRows>>,
    read: RowRead<'_>,
    entity: EntityId,
    ask: impl FnOnce() -> DocumentRows,
) -> DocumentRows {
    let live = matches!(read, RowRead::Live { .. });
    if live && let Some(rows) = kept.borrow().get(&entity) {
        return rows.clone();
    }
    let rows = ask();
    if live {
        kept.borrow_mut().insert(entity, rows.clone());
    }
    rows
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
            document_cuts: BTreeMap::new(),
            bound_alone: RefCell::default(),
            named: RefCell::default(),
            given: RefCell::default(),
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
            for Exact { version, cut } in made.chain {
                let document = document_id(&version.definition);
                if let Some(cut) = cut.filter(|cut| cut.line == DocumentId::head(document)) {
                    own.document_cuts
                        .entry(document)
                        .or_default()
                        .insert(cut.at);
                }
            }
        }
        (!own.versions.is_empty()).then_some(own)
    }

    /// Another snapshot is read from now on.
    pub(super) fn forget(&self) {
        self.named.borrow_mut().clear();
        self.given.borrow_mut().clear();
        self.bound_alone.borrow_mut().clear();
    }

    fn bound_at(&self, document: DocumentId, is: impl Fn(&Frontiers) -> bool) -> bool {
        document == DocumentId::head(document.entity)
            && self
                .document_cuts
                .get(&document.entity)
                .is_some_and(|cuts| cuts.iter().any(is))
    }

    /// The place of the entity `entity` where it is a row of this definition; `text`: what is read is of its document.
    fn place_of(&self, read: RowRead<'_>, entity: EntityId, text: bool) -> Option<Place> {
        let view = read.rows();
        let key = core_memory::entity_key(entity);
        let row = view.get(&key)?;
        let named = if self.versions.contains(&entity) {
            row.kind == DEFINITION && !text
        } else if self.documents.contains(&entity) {
            row.kind == DOCUMENT && self.named_rows(read, entity).is_some()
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

    /// The rows of the document of `entity` that the cuts the resident is bound at are made of: none where its rows keep
    /// no cut of it. `None` where a cut does not stand here whole, or a row of one may not be named.
    fn named_rows(&self, read: RowRead<'_>, entity: EntityId) -> DocumentRows {
        once_a_snapshot(&self.named, read, entity, || {
            let view = &core_memory::text_ops::scanned_once(read.rows(), entity);
            let line = DocumentId::head(entity);
            let mut named = BTreeSet::new();
            for cut in self.document_cuts.get(&entity).into_iter().flatten() {
                named.extend(rows_of_cut(view, line, &cut.text, &cut.layout)?);
            }
            let stands = |key: &RowKey| {
                view.get(key)
                    .is_some_and(|edit| self.stands_around(view, key, &edit))
            };
            named.iter().all(stands).then(|| Arc::new(named))
        })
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

/// The entity a row of Memory is of, and the row of its document it is about, if it is of that: an entity, an edit of its
/// document, a side row of either or its place in Memory's order. Every other index names nothing here, so a search finds
/// none of it.
fn entity_of(key: &RowKey, row: &Row) -> Option<(EntityId, Option<RowKey>)> {
    let about = if side_table(&key.table) {
        core_memory::keys::row_of_side_key(key)?
    } else if key.table == TABLE_ORDER || key.table == TABLE_ORDER_ROW {
        core_memory::index::entry_of(key, row)?.row
    } else {
        key.clone()
    };
    if about.table == TABLE_DOCUMENT {
        return core_memory::keys::entity_of_document_key(&about)
            .map(|entity| (entity, Some(about)));
    }
    entity_at(&about).map(|entity| (entity, None))
}

impl NarrowedView {
    /// Lets the body of `agentdef` be given the rows `own` names, for the caller of the act.
    pub(crate) fn with_own_definition(mut self, own: Option<OwnDefinition>) -> NarrowedView {
        self.row_judgements.get_mut().clear();
        self.own_definition = own.map(Box::new);
        self
    }

    /// True where the caller is given the document of `entity` by its binding alone: Memory's ordinary rule withholds
    /// the entity or an edit of it from the caller. Such a document is read at a bound cut or not at all. Who may read
    /// it in Memory is bound to nothing here.
    pub(crate) fn own_definition_restricts_document(&self, entity: EntityId) -> bool {
        let Some(own) = self.own_definition.as_deref() else {
            return false;
        };
        if !own.documents.contains(&entity) {
            return false;
        }
        if let Some(alone) = own.bound_alone.borrow().get(&entity) {
            return *alone;
        }
        let base = self.base.borrow();
        let read = RowRead::Live {
            base: &base,
            heard: None,
        };
        let ordinary = |key: &RowKey, row: &Row| {
            self.readers.first().is_some_and(|caller| {
                let held = self.held_for_in(read.rows(), 0, &AGENTDEF, key, row);
                self.memory_admits_in(read, caller, held, key, row)
            })
        };
        let about = core_memory::entity_key(entity);
        let edits = read.rows().scan(&TABLE_DOCUMENT, &entity.0.to_stored());
        let held = read
            .rows()
            .get(&about)
            .is_some_and(|row| ordinary(&about, &row))
            && edits
                .into_iter()
                .all(|(key, edit)| ordinary(&RowKey::new(TABLE_DOCUMENT, key), &edit));
        own.bound_alone.borrow_mut().insert(entity, !held);
        !held
    }

    /// Whether the act may read the text of `document` at `at` (`None`: as it stands now).
    pub(crate) fn own_definition_admits_text_cut(
        &self,
        document: DocumentId,
        at: Option<&Version>,
    ) -> bool {
        self.own_definition_admits_cut(document, |bound| at == Some(&bound.text))
    }

    /// Whether the act may read the layout of `document` at `at` (`None`: as it stands now), with its text at `text_at`
    /// where that is named: both of ONE cut, never the layout of one and the text of another.
    pub(crate) fn own_definition_admits_layout_cut(
        &self,
        document: DocumentId,
        at: Option<&Version>,
        text_at: Option<&Version>,
    ) -> bool {
        self.own_definition_admits_cut(document, |bound| {
            at == Some(&bound.layout) && text_at.is_none_or(|text| *text == bound.text)
        })
    }

    fn own_definition_admits_cut(
        &self,
        document: DocumentId,
        is: impl Fn(&Frontiers) -> bool,
    ) -> bool {
        !self.own_definition_restricts_document(document.entity)
            || self
                .own_definition
                .as_deref()
                .is_some_and(|own| own.bound_at(document, is))
    }

    /// Whether `rows`, what this view gave of the document of `entity`, are all the rows the caller's binding gives of it
    /// and no other. Asked of a document it holds by that binding alone.
    pub(crate) fn own_definition_gives_all(
        &self,
        entity: EntityId,
        rows: &[(Vec<u8>, Row)],
    ) -> bool {
        let base = self.base.borrow();
        let read = RowRead::Live {
            base: &base,
            heard: None,
        };
        let own = self.own_definition.as_deref();
        let bound = own.and_then(|own| self.own_document_rows(read, own, entity));
        bound.is_some_and(|bound| {
            let is_bound =
                |key: &Vec<u8>| bound.contains(&RowKey::new(TABLE_DOCUMENT, key.clone()));
            rows.len() == bound.len() && rows.iter().all(|(key, _)| is_bound(key))
        })
    }

    /// The rows of the document of `entity` that the caller is given by its binding: those its cuts are made of, where
    /// Memory's rule for a whole document gives the document they are by themselves to the caller, as a reader of that
    /// place. `None`: a row of them is withheld, and all of them with it.
    fn own_document_rows(
        &self,
        read: RowRead<'_>,
        own: &OwnDefinition,
        entity: EntityId,
    ) -> DocumentRows {
        once_a_snapshot(&own.given, read, entity, || {
            let place = own.place_of(read, entity, true)?;
            let named = own.named_rows(read, entity)?;
            let mut rows = read.rows().scan(&TABLE_DOCUMENT, &entity.0.to_stored());
            rows.retain(|(key, row)| {
                let key = RowKey::new(TABLE_DOCUMENT, key.clone());
                named.contains(&key) && self.field_admits_in(read, &AGENTDEF, &key, row)
            });
            if rows.len() != named.len() {
                return None;
            }
            let bound = core_memory::text_ops::scanned_as(read.rows(), entity, rows);
            let given = !self.narrowed_out(&bound, entity, true)
                && self.document_admits_in_view(
                    &bound,
                    &own.reader_at(place),
                    HeldFor::Itself,
                    entity,
                );
            given.then_some(named)
        })
    }

    /// A narrowed Grant's exception holds for the caller's own definition too.
    fn narrowed_out(&self, view: &dyn View, entity: EntityId, text: bool) -> bool {
        let Some(Reader::Narrowed(narrowed)) = self.readers.first() else {
            return false;
        };
        let about = core_memory::entity_key(entity);
        view.get(&about)
            .is_none_or(|row| narrowed.narrowing_blocks_content_row_in(view, &about, &row))
            || (text && narrowed.narrowing_blocks_document_in(view, entity))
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
        let Some((entity, edit)) = entity_of(key, row) else {
            return false;
        };
        // A row beside an edit (its mark, its lineage, its place in the order) goes with the edit.
        if let Some(edit) = edit {
            return self
                .own_document_rows(read, own, entity)
                .is_some_and(|rows| rows.contains(&edit));
        }
        let Some(place) = own.place_of(read, entity, false) else {
            return false;
        };
        !self.narrowed_out(read.rows(), entity, false)
            && self.memory_admits_in(read, &own.reader_at(place), HeldFor::Itself, key, row)
    }
}
