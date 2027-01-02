//! The document of a definition: one tree for each (`agentdef.document`), whose cuts are its versions, and the row of
//! each save (`agentdef.version`), which says which cut a label stands for.
//!
//! A document says all of a definition, or only what it changes of a version it is made from ([`Base`]): a partial fork,
//! a promoted run, and a definition saved before it had a document, whose last old version is its base on every machine
//! that holds it. An entry of the instructions is a block under its author's id. The rest of a definition stands beside
//! them under ids the pack keeps for itself ([`OWN`]): its words as text, its lists as values of the pack's own.

use super::encoded_in_form;
use super::projection::Content;
use crate::definition_forms::Patch;
use crate::forms::{Definition, DialValue, EntryLabel, SkillRef, VersionRef};
use crate::rules::tree::{Change, Edit, Item, What, malformed};
use crate::{kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::definition::{
    self as shared, Block, BlockId, BlockKind, ContextPatch, Cut, Field, FieldValue, Fields,
    Frontiers, Kept, patches_as_blocks, patches_in,
};
use core_pack_api::document::{DocumentId, Version};
use core_pack_api::rows::form;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, entity_id};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The block kinds a definition of an agent is made of: all of them.
pub(crate) const BLOCKS: [BlockKind; 4] = [
    BlockKind::Program,
    BlockKind::Query,
    BlockKind::Reference,
    BlockKind::Text,
];

pub(super) fn document_origin(definition: &Id) -> Vec<u8> {
    definition.to_hex().into_bytes()
}

fn document_id(definition: &Id) -> EntityId {
    entity_id(&kinds::DOCUMENT, &document_origin(definition))
}

/// The key of a definition's document.
pub fn document_key(definition: &Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, document_id(definition).0)
}

/// The one line of a definition's document.
pub(super) fn line_of(definition: &Id) -> DocumentId {
    DocumentId::head(document_id(definition))
}

// ---------------------------------------------------------------------------------------------
// The rows
// ---------------------------------------------------------------------------------------------

/// A version by what it is and not by its number alone: two machines that did not know of each other can save two
/// under one label. `cut` is `None` for one saved before its definition had a document: that one stands in rows of its
/// own, which nothing changes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Exact {
    pub version: VersionRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Cut>,
}

/// The row of one save, written once: the cut it left the document at. Ids, numbers and states only. It stays when its
/// version is erased, so the label is not given again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionRow {
    pub made: VersionRef,
    pub cut: Cut,
    pub act: Id,
    pub saved_by: Id,
    pub saved_at: Moment,
    /// The definition waits for a `set_on` that knows of this save ([`super::StateRow::seen_stops`]), whatever the state
    /// another machine wrote says: the save made it off, or widened its models with nobody's leave to keep it on.
    pub stopped: bool,
}

/// The id of the save that made a version in an act: one save has one on every machine, and two that gave one label
/// have two.
pub(super) fn save_id(made: &VersionRef, act: &Id) -> Result<Id, Refusal> {
    let made = encoded_in_form(made)?;
    Ok(Id::of(purposes::VERSION, &[&made, &act.to_stored()]))
}

/// The origin of the entity that holds what a save says of its models beside their ids: the save, by its id.
pub(super) fn labels_origin(save: &Id) -> Vec<u8> {
    save.to_hex().into_bytes()
}

pub(super) fn labels_id(save: &Id) -> EntityId {
    entity_id(&kinds::MODEL_LABELS, &labels_origin(save))
}

impl VersionRow {
    pub(super) fn id(&self) -> Result<Id, Refusal> {
        save_id(&self.made, &self.act)
    }

    pub(super) fn key(&self) -> Result<RowKey, Refusal> {
        let mut key = self.made.definition.to_stored().to_vec();
        key.extend_from_slice(format!("/{}", self.id()?.to_hex()).as_bytes());
        Ok(RowKey::new(kinds::VERSION, key))
    }
}

/// Several cuts of one document read together: all that any of them holds.
pub(super) fn together<'c>(cuts: impl IntoIterator<Item = &'c Cut>) -> Option<Cut> {
    let heads =
        |one: &Version, other: &Version| Version::of(one.heads.iter().chain(&other.heads).copied());
    let mut cuts = cuts.into_iter();
    let first = cuts.next()?.clone();
    Some(cuts.fold(first, |all, cut| Cut {
        line: all.line,
        at: Frontiers {
            layout: heads(&all.at.layout, &cut.at.layout),
            text: heads(&all.at.text, &cut.at.text),
        },
    }))
}

/// Whether `cut` is `whole`, or one of the cuts that [`together`] made `whole` of.
pub(super) fn is_in(cut: &Cut, whole: &Cut) -> bool {
    let all = |one: &Version, of: &Version| one.heads.iter().all(|head| of.heads.contains(head));
    cut.line == whole.line
        && all(&cut.at.layout, &whole.at.layout)
        && all(&cut.at.text, &whole.at.text)
}

// ---------------------------------------------------------------------------------------------
// What a document says
// ---------------------------------------------------------------------------------------------

/// The version a document says its changes of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Base {
    pub exact: Exact,
    /// False: each new launch takes the newest of that definition.
    pub pin: bool,
}

/// What a document says, read or to be saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Sheet {
    /// `None`: it says all of the definition.
    pub base: Option<Base>,
    /// The run it was promoted from.
    pub from_child: Option<Id>,
    pub said: Said,
    /// The description again, of another machine that said it for the first time too ([`shared::Twin`]).
    pub described_too: Vec<String>,
    pub changes: Vec<Change>,
    /// What a start from it changes of the view its child is given, each made on what those before it left. It is no
    /// content of the definition: no version takes it from another, and no digest of an agent's content is of it.
    pub context: Vec<ContextPatch>,
}

/// The models a document says: their ids, and what they are called.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Models {
    pub ids: Vec<String>,
    /// One for each of them, or none for a list of ids alone. They are words: no cell of the document holds them.
    #[serde(skip)]
    pub labels: Vec<EntryLabel>,
    /// The save that said the labels: they stand beside the document, under its id ([`kinds::MODEL_LABELS`]). `None`: there
    /// are none, or the save that is being made says them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labelled_by: Option<Id>,
}

impl Models {
    fn of(content: &Content) -> Models {
        Models {
            ids: content.fields.models.clone(),
            labels: content.labels.clone(),
            labelled_by: None,
        }
    }

    /// Whether both say the same, whichever save said it.
    fn says(&self, other: &Models) -> bool {
        (&self.ids, &self.labels) == (&other.ids, &other.labels)
    }
}

/// The fields a document says: each one it leaves out is its base's, or empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Said {
    pub name: Option<String>,
    pub description: Option<String>,
    pub voice: Option<Option<String>>,
    pub persona_hole: Option<Option<String>>,
    pub skills: Option<Vec<SkillRef>>,
    pub connectors: Option<Vec<String>>,
    pub models: Option<Models>,
    pub seat: Option<Option<Name>>,
    pub verbs: Option<Vec<Name>>,
    pub places: Option<Vec<Place>>,
    pub propose_only: Option<bool>,
    pub dials: Option<Vec<DialValue>>,
    /// How the whole of it is shown ([`Content::whole`]).
    pub whole: Option<Fields>,
}

impl Said {
    /// Lays what is said here over `on`; the instructions are no field of it.
    pub(super) fn lay(&self, on: &mut Content) {
        fn say<T: Clone>(said: &Option<T>, field: &mut T) {
            if let Some(said) = said {
                *field = said.clone();
            }
        }
        let fields = &mut on.fields;
        say(&self.name, &mut fields.name);
        say(&self.description, &mut fields.description);
        say(&self.voice, &mut fields.voice);
        say(&self.persona_hole, &mut fields.persona_hole);
        say(&self.skills, &mut fields.skills);
        say(&self.connectors, &mut fields.connectors);
        say(&self.seat, &mut fields.seat);
        say(&self.verbs, &mut fields.bound.verbs);
        say(&self.places, &mut fields.bound.places);
        say(&self.propose_only, &mut fields.bound.propose_only);
        say(&self.dials, &mut fields.dials);
        if let Some(models) = &self.models {
            fields.models = models.ids.clone();
            on.labels = models.labels.clone();
        }
        say(&self.whole, &mut on.whole);
    }

    /// What must be said for `wanted` to be read over `under`; a field that was said and did not change stays said.
    pub(super) fn of(&self, wanted: &Content, under: &Content) -> Said {
        fn say<T: Clone + PartialEq>(before: &Option<T>, wanted: &T, under: &T) -> Option<T> {
            let stays = before.as_ref() == Some(wanted);
            (stays || wanted != under).then(|| wanted.clone())
        }
        let (now, was): (&Definition, &Definition) = (&wanted.fields, &under.fields);
        let models = Models::of(wanted);
        let stay = self.models.clone().filter(|said| said.says(&models));
        let models = stay.or_else(|| (models != Models::of(under)).then_some(models));
        Said {
            name: say(&self.name, &now.name, &was.name),
            description: say(&self.description, &now.description, &was.description),
            voice: say(&self.voice, &now.voice, &was.voice),
            persona_hole: say(&self.persona_hole, &now.persona_hole, &was.persona_hole),
            skills: say(&self.skills, &now.skills, &was.skills),
            connectors: say(&self.connectors, &now.connectors, &was.connectors),
            models,
            seat: say(&self.seat, &now.seat, &was.seat),
            verbs: say(&self.verbs, &now.bound.verbs, &was.bound.verbs),
            places: say(&self.places, &now.bound.places, &was.bound.places),
            propose_only: say(
                &self.propose_only,
                &now.bound.propose_only,
                &was.bound.propose_only,
            ),
            dials: say(&self.dials, &now.dials, &was.dials),
            whole: say(&self.whole, &wanted.whole, &under.whole),
        }
    }
}

impl Sheet {
    /// What the first document of a definition says over its last version from before it had one: nothing yet. That
    /// version is the base on every machine that holds it, so two machines that each lay out the document for the
    /// first time both write on the same one.
    pub(super) fn over_old(exact: Exact) -> Sheet {
        Sheet {
            base: Some(Base { exact, pin: true }),
            ..Sheet::default()
        }
    }

    pub(super) fn partial(name: String, base: Base, patch: Patch) -> Sheet {
        let said = Said {
            name: Some(name),
            ..Said::of_patch(&patch)
        };
        Sheet {
            base: Some(base),
            said,
            changes: patch.edits.into_iter().map(Change::from).collect(),
            ..Sheet::default()
        }
    }

    /// The change of one launch, which has no name of its own.
    pub(super) fn one_shot(patch: &Patch) -> Sheet {
        Sheet {
            said: Said::of_patch(patch),
            changes: patch.edits.iter().cloned().map(Change::from).collect(),
            ..Sheet::default()
        }
    }

    /// What it changes of another definition; `None`: it is no fork. The fields a [`Patch`] has no place for and the
    /// live blocks are read in what it resolves to.
    pub(super) fn patch(&self, of: &Id) -> Option<Patch> {
        let base = self.base.as_ref()?;
        let edit = |change: &Change| match change {
            Change::Replace(id, words) => Some(Edit::Replace(id.clone(), words.clone())),
            Change::Drop(id) => Some(Edit::Drop(id.clone())),
            Change::Add(item) => item.entry().map(Edit::Add),
        };
        (base.exact.version.definition != *of).then(|| Patch {
            base: Some(base.exact.version),
            pin: base.pin,
            edits: self.changes.iter().filter_map(edit).collect(),
            models: self.said.models.as_ref().map(|models| models.ids.clone()),
            connectors: self.said.connectors.clone(),
            verbs: self.said.verbs.clone(),
            places: self.said.places.clone(),
        })
    }
}

impl Said {
    fn of_patch(patch: &Patch) -> Said {
        Said {
            models: patch.models.clone().map(|ids| Models {
                ids,
                ..Models::default()
            }),
            connectors: patch.connectors.clone(),
            verbs: patch.verbs.clone(),
            places: patch.places.clone(),
            ..Said::default()
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The blocks
// ---------------------------------------------------------------------------------------------

/// What the ids of the pack's own blocks begin with; no entry of the instructions has such an id.
const OWN: &str = "agentdef.";
const NAME: &str = "agentdef.name";
const DESCRIPTION: &str = "agentdef.description";
const VOICE: &str = "agentdef.voice";
const PERSONA_HOLE: &str = "agentdef.persona_hole";
const SKILLS: &str = "agentdef.skills";
const CONNECTORS: &str = "agentdef.connectors";
const MODELS: &str = "agentdef.models";
const SEAT: &str = "agentdef.seat";
const VERBS: &str = "agentdef.verbs";
const PLACES: &str = "agentdef.places";
const PROPOSE_ONLY: &str = "agentdef.propose_only";
const DIALS: &str = "agentdef.dials";
const BASE: &str = "agentdef.base";
const FROM_CHILD: &str = "agentdef.from_child";
/// Before the id of an entry of the base that is dropped.
const DROPPED: &str = "agentdef.dropped/";

/// What the pack keeps of a block, by the names of its cells.
mod cells {
    /// The value of one of the pack's own blocks: the hex of its stored form.
    pub const VALUE: &str = "agentdef.value";
    /// The entry's place among its siblings, where it is another than its id.
    pub const KEY: &str = "agentdef.key";
    pub const LABELS: &str = "agentdef.labels";
    /// The zone of the base the entry stands in.
    pub const ZONE: &str = "agentdef.zone";
    /// The block says new words of an entry of the base, and nothing else of it.
    pub const REPLACES: &str = "agentdef.replaces";
}

/// The blocks of a document while they are listed.
#[derive(Default)]
struct Listing {
    blocks: Vec<Block>,
    kept: Kept,
}

impl Listing {
    fn keep(&mut self, block: &str, cell: &str, word: String) {
        let kept = self.kept.entry(BlockId::from(block)).or_default();
        kept.insert(cell.to_owned(), word);
    }

    fn words(&mut self, id: &str, words: &str) {
        let words = FieldValue::Text(words.to_owned());
        let block = Block::new(id, BlockKind::Text).with(words);
        self.blocks.push(block);
    }

    /// Words that can be said to be none. They are the same block either way, so two saves of them meet in it.
    fn words_or_none(&mut self, id: &str, said: &Option<Option<String>>) -> Result<(), Refusal> {
        let Some(said) = said else { return Ok(()) };
        self.words(id, said.as_deref().unwrap_or_default());
        if said.is_none() {
            self.keep(id, cells::VALUE, in_cell(&false)?);
        }
        Ok(())
    }

    fn value<T: Serialize>(&mut self, id: &str, value: &Option<T>) -> Result<(), Refusal> {
        let Some(value) = value else { return Ok(()) };
        self.blocks.push(Block::new(id, BlockKind::Text));
        self.keep(id, cells::VALUE, in_cell(value)?);
        Ok(())
    }

    /// An entry that is added; it stands in the zone it names where the same document adds that zone too.
    fn item(&mut self, item: &Item, own_zones: &BTreeSet<&str>) -> Result<(), Refusal> {
        own_id_refused(&item.id)?;
        let zone = item.parent.as_deref();
        let own_zone = zone.filter(|zone| own_zones.contains(zone));
        let block = Block {
            zone: own_zone.map_or(BlockId::WHOLE, BlockId::from),
            ..item.block()
        };
        self.blocks.push(block);
        if let (Some(zone), None) = (zone, own_zone) {
            self.keep(&item.id, cells::ZONE, zone.to_owned());
        }
        if item.key != item.id {
            self.keep(&item.id, cells::KEY, item.key.clone());
        }
        if !item.labels.is_empty() {
            self.keep(&item.id, cells::LABELS, in_cell(&item.labels)?);
        }
        Ok(())
    }
}

fn in_cell<T: Serialize + ?Sized>(value: &T) -> Result<String, Refusal> {
    encoded_in_form(value).map(|form| hex::encode(&form))
}

fn from_cell<T: Serialize + DeserializeOwned>(cell: &str) -> Result<T, Refusal> {
    let read = hex::decode_vec(cell).and_then(|form| form::decode(&form).ok());
    read.ok_or_else(|| does_not_read("a cell holds no value of the pack"))
}

fn own_id_refused(id: &str) -> Result<(), Refusal> {
    if id.is_empty() || id.starts_with(OWN) {
        let why = "an entry has no id, or an id of the pack's own blocks, which begin with ";
        return Err(malformed(format!("{why}{OWN}")));
    }
    Ok(())
}

/// `sheet` as the blocks of its document, which stands as `on`, and what the pack keeps of them.
pub(super) fn blocks_of(
    sheet: &Sheet,
    on: Option<&shared::Definition>,
) -> Result<(Vec<Block>, Kept), Refusal> {
    let mut listing = Listing::default();
    let said = &sheet.said;
    if let Some(fields) = &said.whole {
        listing.blocks.push(Block {
            fields: fields.clone(),
            ..Block::whole()
        });
    }
    if let Some(name) = &said.name {
        listing.words(NAME, name);
    }
    if let Some(description) = &said.description {
        listing.words(DESCRIPTION, description);
    }
    listing.words_or_none(VOICE, &said.voice)?;
    listing.words_or_none(PERSONA_HOLE, &said.persona_hole)?;
    listing.value(SKILLS, &said.skills)?;
    listing.value(CONNECTORS, &said.connectors)?;
    listing.value(MODELS, &said.models)?;
    listing.value(SEAT, &said.seat)?;
    listing.value(VERBS, &said.verbs)?;
    listing.value(PLACES, &said.places)?;
    listing.value(PROPOSE_ONLY, &said.propose_only)?;
    listing.value(DIALS, &said.dials)?;
    listing.value(BASE, &sheet.base)?;
    listing.value(FROM_CHILD, &sheet.from_child)?;
    let added = sheet.changes.iter().filter_map(|change| match change {
        Change::Add(item) if item.what == What::Zone => Some(item.id.as_str()),
        _ => None,
    });
    let own_zones: BTreeSet<&str> = added.collect();
    for change in &sheet.changes {
        match change {
            Change::Replace(id, words) => {
                own_id_refused(id)?;
                listing.words(id, words);
                listing.keep(id, cells::REPLACES, String::new());
            }
            Change::Drop(id) => {
                let dropped = format!("{DROPPED}{id}");
                listing.blocks.push(Block::new(&dropped, BlockKind::Text));
            }
            Change::Add(item) => listing.item(item, &own_zones)?,
        }
    }
    let context = patches_as_blocks(&kinds::DOCUMENT, &sheet.context);
    let (context, cells) = context.map_err(does_not_read)?;
    listing.blocks.extend(context);
    listing.kept.extend(cells);
    Ok((arranged(listing.blocks, on), listing.kept))
}

/// `blocks` with a zone before what it holds and, in each zone, the new ones before those that stand there, which keep
/// their order: the order of a document says nothing, so a save moves no block.
fn arranged(blocks: Vec<Block>, on: Option<&shared::Definition>) -> Vec<Block> {
    let standing = on.into_iter().flat_map(|on| on.blocks.iter().enumerate());
    let standing = standing.map(|(place, block)| ((&block.zone, &block.id), place));
    let standing: BTreeMap<(&BlockId, &BlockId), usize> = standing.collect();
    let mut inside: BTreeMap<BlockId, Vec<Block>> = BTreeMap::new();
    for block in blocks {
        inside.entry(block.zone.clone()).or_default().push(block);
    }
    for siblings in inside.values_mut() {
        siblings.sort_by_key(|block| standing.get(&(&block.zone, &block.id)).copied());
    }
    let mut listed = Vec::new();
    let mut open = inside.remove(&BlockId::WHOLE).unwrap_or_default();
    open.reverse();
    while let Some(block) = open.pop() {
        let held = inside.remove(&block.id).unwrap_or_default();
        open.extend(held.into_iter().rev());
        listed.push(block);
    }
    listed
}

/// What the document `read` says. What the models are called is not in it ([`Models::labels`]).
pub(super) fn sheet_of(read: &shared::Definition) -> Result<Sheet, Refusal> {
    let mut sheet = Sheet {
        context: patches_in(read).map_err(does_not_read)?,
        ..Sheet::default()
    };
    let nothing = BTreeMap::new();
    for block in &read.blocks {
        let kept = read.kept.get(&block.id).unwrap_or(&nothing);
        let value = || {
            let missing = || does_not_read("a block of the pack has no value");
            kept.get(cells::VALUE).ok_or_else(missing)
        };
        let or_none = || (!kept.contains_key(cells::VALUE)).then(|| words_of(block));
        let said = &mut sheet.said;
        match block.id.0.as_str() {
            "" => said.whole = Some(block.fields.clone()),
            NAME => said.name = Some(words_of(block)),
            DESCRIPTION => said.description = Some(words_of(block)),
            VOICE => said.voice = Some(or_none()),
            PERSONA_HOLE => said.persona_hole = Some(or_none()),
            SKILLS => said.skills = Some(from_cell(value()?)?),
            CONNECTORS => said.connectors = Some(from_cell(value()?)?),
            MODELS => said.models = Some(from_cell(value()?)?),
            SEAT => said.seat = Some(from_cell(value()?)?),
            VERBS => said.verbs = Some(from_cell(value()?)?),
            PLACES => said.places = Some(from_cell(value()?)?),
            PROPOSE_ONLY => said.propose_only = Some(from_cell(value()?)?),
            DIALS => said.dials = Some(from_cell(value()?)?),
            BASE => sheet.base = Some(from_cell(value()?)?),
            FROM_CHILD => sheet.from_child = Some(from_cell(value()?)?),
            _ => sheet.changes.extend(change_of(block, kept)?),
        }
    }
    // Two machines that did not know of each other each said a thing for the first time. Every wording and every
    // addition of an entry, and every description, is kept here for whoever has the base to put them together
    // (`Content::with`); a duplicate drop is left out; what one of them alone put into a zone that both added is
    // there; and of a value the first is, on every machine alike.
    for twin in &read.twins {
        if twin.block.id.0 == DESCRIPTION {
            sheet.described_too.push(words_of(&twin.block));
        }
        let Some(change) = change_of(&twin.block, &twin.kept)? else {
            continue;
        };
        let duplicate_drop = matches!(
            &change,
            Change::Drop(id)
                if sheet
                    .changes
                    .iter()
                    .any(|said| matches!(said, Change::Drop(dropped) if dropped == id))
        );
        if !duplicate_drop {
            sheet.changes.push(change);
        }
    }
    Ok(sheet)
}

fn words_of(block: &Block) -> String {
    match block.fields.get(Field::Text) {
        Some(FieldValue::Text(words)) => words.clone(),
        _ => String::new(),
    }
}

/// What a block that is an entry's says; `None`: it is one of the pack's own, of a later build where none reads it here.
fn change_of(block: &Block, kept: &BTreeMap<String, String>) -> Result<Option<Change>, Refusal> {
    let id = block.id.0.as_str();
    if let Some(dropped) = id.strip_prefix(DROPPED) {
        return Ok(Some(Change::Drop(dropped.to_owned())));
    }
    if id.is_empty() || id.starts_with(OWN) {
        return Ok(None);
    }
    if kept.contains_key(cells::REPLACES) {
        return Ok(Some(Change::Replace(id.to_owned(), words_of(block))));
    }
    let labels = kept.get(cells::LABELS).map(|cell| from_cell(cell));
    let mut item = Item::from(block.clone());
    item.parent = item.parent.or_else(|| kept.get(cells::ZONE).cloned());
    item.key = kept.get(cells::KEY).cloned().unwrap_or(item.key);
    item.labels = labels.transpose()?.unwrap_or_default();
    Ok(Some(Change::Add(item)))
}

/// The refusal for a document that does not read as one of this pack's.
pub(super) fn does_not_read(why: impl fmt::Display) -> Refusal {
    let why = format!("the document of a definition does not read: {why}");
    Refusal::new(words::STORED_UNREADABLE, why)
}
