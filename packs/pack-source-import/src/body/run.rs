// PORTED FROM crates/oneiron/src/ingest/history/ledger.rs @ fc850abbb26 (landing once for each id of the source; what stays after an erase)
// PORTED FROM crates/oneiron/src/ingest/history/plan.rs @ fc850abbb26 (the dry run)
// PORTED FROM crates/oneiron/src/note/folder_source/reconcile.rs @ fc850abbb26 (new lands, changed supersedes, missing retracts; a person's edit and a person's own archive stand)
//! One run of one source, and its undo. Landing once for each id of the source: the key of an item is the source
//! and the source's own id of it, and the hash of what was landed decides between known, changed and new.
//!
//! The whole run is ONE batch: a failure writes nothing, so nothing landed before is touched by it.

use super::adapters::{self, Bounds, Gathered, Given, stored_turns};
use super::chunk::{self, FIELD_PROJECT, FIELD_TAGS, FIELD_TYPE};
use super::{
    Act, BatchRow, ChunkRow, Earlier, ItemRow, Kept, LandedRow, SourceRow, UploadAccess, UploadRow,
    VersionRow, document_key, encode, item_id, landed_key, refuse, source_key, takes_deltas,
};
use crate::forms::{
    Adapter, BatchNamed, BatchState, Counts, Format, ItemContent, ItemRead, ItemState, LeftOut,
    LeftOutWhy, ListAsked, Listed, Planned, Ran, ReadAsked, Rescanned, RetractMode, Run,
    SourceState, SourceTurn, Turn, Undone,
};
use crate::{kinds, port, purposes, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::powers::ARCHIVE as MEMORY_ARCHIVE;
use core_pack_api::rows::conversation::{ConversationId, SessionId, session_key};
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, WriteContext, entity_id};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{ActInput, Answer, ContentHash, HeldAct, InnerCall, PortAnswer, PortCall};
use std::collections::{BTreeMap, BTreeSet};

/// The fields of a document's Entity: what it was landed from, and its original's large bytes.
pub(crate) const FIELD_FORM: &str = "import.form";
pub(crate) const FORM_TURNS: &str = "turns";
pub(crate) const FORM_DOCUMENT: &str = "document";
pub(crate) const FORM_LEAN_MODULE: &str = "lean_module";
pub(crate) const FIELD_ORIGINAL: &str = "import.original";
pub(crate) const FIELD_ORIGINAL_LEN: &str = "import.original_len";
/// The item the document is a version of (the source and the source's own id of it, as the item's fingerprint):
/// the stable part of its segments' ids across its versions.
pub(crate) const FIELD_ITEM: &str = "import.item";

/// The length prefixes and unframed original are part of the stored digest.
/// Hash a revision once for comparison, restoration and the final write.
#[derive(Clone, Copy)]
struct Revision<'a> {
    given: &'a Given,
    text: ContentHash,
    whole: ContentHash,
}

impl<'a> Revision<'a> {
    fn new(given: &'a Given) -> Self {
        let text = given.text.as_bytes();
        let title = given.title.as_bytes();
        // What a rule set named for the item (its kind, tags, project) is part of what the source gave: a change
        // of the rules lands it again. An item no rule set routed hashes as it always did.
        let routed = given.routed.then(|| {
            let named = (
                &given.note_type,
                &given.tags,
                &given.project,
                given.no_chunks,
            );
            let mut bytes = serde_json::to_vec(&named).expect("a routing encodes: plain data");
            bytes.extend((bytes.len() as u64).to_be_bytes());
            bytes.extend(b"import/routed");
            bytes
        });
        let bytes = [
            (title.len() as u64).to_be_bytes().as_slice(),
            title,
            &(text.len() as u64).to_be_bytes(),
            text,
            &given.original,
            routed.as_deref().unwrap_or(&[]),
        ]
        .concat();
        Self {
            given,
            text: ContentHash::of(text),
            whole: ContentHash::of(&bytes),
        }
    }

    fn matches(&self, landed: &LandedRow) -> bool {
        // Older ledgers recorded only the text digest.
        landed
            .whole
            .map_or(landed.hash == self.text, |whole| whole == self.whole)
    }
}

/// A ceiling in code on the pages of one filler's list (it keeps a run from never ending on a cursor that loops).
pub const LIST_PAGES_CEILING: usize = 4096;

/// Memory's words for a key an erase or a delete closed and for a row the act is not shown: the item is passed over.
pub(super) const PASSED_OVER: [&str; 3] = [
    "memory.row_erased",
    "memory.row_deleted",
    "memory.not_shown",
];

fn bounds(act: &Act) -> Bounds {
    Bounds {
        note_bytes: act.bound("note_bytes"),
        record_bytes: act.bound("record_bytes"),
        hook_log_bytes: act.bound("hook_log_bytes"),
        title_bytes: act.bound("title_bytes"),
        archive_entries: act.archive_entries(),
    }
}

/// One call of the filler's entry. A filler that is not installed, is switched off or does not fill the port is
/// `import.no_adapter`; its own refusal stands as it is.
pub(crate) fn ask<T: serde::de::DeserializeOwned>(
    act: &Act,
    pack: &core_pack_api::base::register::Name,
    operation: core_pack_api::base::register::Name,
    request: Vec<u8>,
) -> Result<Result<T, HeldAct>, Refusal> {
    // The pack's own job names the place of the source it rescans; a person's act is at its place already.
    let call = PortCall::new(port::SOURCE, operation).filled_by(pack.clone());
    let call = if act.place == act.cx.place {
        call
    } else {
        call.at(act.place)
    };
    match act.core.call_port(&call, &request, None) {
        PortAnswer::Held(held) => Ok(Err(held)),
        PortAnswer::Refused(refusal)
            if ["gate.not_a_filler", "pack.route_halted"].contains(&refusal.word.as_str()) =>
        {
            refuse(
                words::NO_ADAPTER,
                format!(
                    "the pack {pack} does not fill the port {} here",
                    port::SOURCE
                ),
            )
        }
        other => {
            let bytes = other.answered()?;
            postcard::from_bytes(&bytes).map(Ok).or_else(|_| {
                refuse(
                    words::EXPORT_UNREADABLE,
                    format!("an answer of the pack {pack} does not read as the port's form"),
                )
            })
        }
    }
}

/// The turns a filler handed, each with the model the list beside them states for it (a place past the turns is
/// passed over). The segment id is the import's to make, never the filler's.
fn port_turns(turns: Vec<SourceTurn>, models: Vec<(u32, String)>) -> Vec<Turn> {
    let mut models: BTreeMap<u32, String> = models.into_iter().collect();
    turns
        .into_iter()
        .enumerate()
        .map(|(n, turn)| Turn {
            speaker: turn.speaker,
            at_ms: turn.at_ms,
            text: turn.text,
            model: models.remove(&(n as u32)),
            segment: String::new(),
        })
        .collect()
}

/// A filler's source: its list, page by page, then a read of each item whose listed hash the ledger does not hold.
fn from_filler(
    act: &Act,
    pack: &core_pack_api::base::register::Name,
    source: Id,
    names_its_readers: bool,
    ledger: &BTreeMap<Id, Kept>,
    bounds: &Bounds,
    reads: bool,
) -> Result<Result<Sourced, HeldAct>, Refusal> {
    let mut gathered = Gathered {
        complete: true,
        ..Gathered::default()
    };
    let mut listed_ids = BTreeSet::new();
    let mut unchanged = BTreeMap::new();
    let mut cursor = None;
    let mut ordinal = 0u32;
    for _ in 0..LIST_PAGES_CEILING {
        let listed: Listed =
            match ask(act, pack, port::LIST, encode(&ListAsked { cursor, source }))? {
                Ok(listed) => listed,
                Err(held) => return Ok(Err(held)),
            };
        gathered.complete &= listed.complete;
        if ordinal as usize + listed.items.len() > adapters::ITEMS_CEILING {
            return refuse(
                words::OVER_CEILING,
                format!(
                    "a source's list holds at most {} items in one run",
                    adapters::ITEMS_CEILING
                ),
            );
        }
        for item in listed.items {
            let this = ordinal;
            ordinal += 1;
            let id = item_id(source, &item.id);
            // Resolve duplicates in listing order, before separating known items from reads.
            if !listed_ids.insert(id) {
                gathered.left_out.push((item.id, this, LeftOutWhy::Twice));
                continue;
            }
            let hash = ContentHash(item.hash);
            // Not read again: an item whose listed hash is the one it landed with, and an item whose document
            // was erased here (nothing stands of its words: it does not land again from this source).
            if ledger.get(&id).is_some_and(|row| {
                act.landed(row.document).is_none_or(|landed| {
                    row.state == ItemState::Landed && landed.listed == Some(hash)
                })
            }) {
                unchanged.insert(id, this);
                continue;
            }
            if !reads {
                gathered.unread.push((item.id, this));
                continue;
            }
            let read = match ask::<ItemRead>(
                act,
                pack,
                port::READ,
                encode(&ReadAsked {
                    id: item.id.clone(),
                    source,
                }),
            ) {
                Ok(Ok(read)) => Some(read),
                Ok(Err(held)) => return Ok(Err(held)),
                // Only this filler's own refusal makes an item unreadable. Refusals
                // of the call itself still refuse the whole run.
                Err(refusal)
                    if refusal
                        .word
                        .as_str()
                        .strip_prefix(pack.as_str())
                        .is_some_and(|rest| rest.starts_with('.')) =>
                {
                    None
                }
                Err(refusal) => return Err(refusal),
            };
            // Never store another item's words under the requested key.
            let Some(read) = read.filter(|read| read.id == item.id) else {
                gathered
                    .left_out
                    .push((item.id, this, LeftOutWhy::Unreadable));
                continue;
            };
            // A filler that said at the attach that it names its readers is not trusted on its silence: an item
            // it hands with no reader is left out as one with readers is, never landed for the whole place.
            if names_its_readers || !read.readers.is_empty() {
                gathered.names_readers.insert(item.id.clone());
            }
            let title = adapters::cut(&read.title, bounds.title_bytes);
            let mut given = match read.content {
                ItemContent::Turns(turns) => {
                    adapters::given_turns(item.id, this, title, &port_turns(turns, Vec::new()))
                }
                ItemContent::TurnsAndModels { turns, models } => {
                    adapters::given_turns(item.id, this, title, &port_turns(turns, models))
                }
                ItemContent::Document { text, original } => {
                    Given::document(item.id, this, title, text, original)
                }
            };
            given.listed = Some(hash);
            // What another pack hands over meets the bounds a file handed in meets.
            if given.text.len()
                > if given.of_turns {
                    bounds.record_bytes
                } else {
                    bounds.note_bytes
                }
            {
                gathered
                    .left_out
                    .push((given.own_id, this, LeftOutWhy::PastBound));
            } else if given.text.trim().is_empty() || given.original.is_empty() {
                gathered
                    .left_out
                    .push((given.own_id, this, LeftOutWhy::Empty));
            } else {
                gathered.items.push(given);
            }
        }
        cursor = listed.next;
        if cursor.is_none() {
            return Ok(Ok(Sourced {
                gathered,
                unchanged,
                upload: None,
            }));
        }
    }
    refuse(
        words::OVER_CEILING,
        format!("a source's list has at most {LIST_PAGES_CEILING} pages in one run"),
    )
}

/// The document an item becomes: an Entity with its text, its original as the row's large bytes. Its id is made
/// from the item's key and the batch that lands it, never from its text. It is WRITTEN FROM its source's row (a
/// row of this pack's own table at the same place): it is read where that row is read, and the source's erase
/// takes it, with what goes with it.
/// `origin` is the batch that first landed the document (the batch that lands it, for a new one); `versions` are the
/// document's versions with the one this put makes last.
/// A plain document is cut into chunks ([`chunk`]), each a row of its own written from the document: `replaced` are
/// the chunks of the version this one takes the place of. The ones whose words stand unchanged are the same rows
/// and are not written again; the ones the text no longer holds are archived.
#[allow(clippy::too_many_arguments)]
fn put_document(
    act: &Act,
    source: Id,
    item: Id,
    origin: Id,
    revision: Revision<'_>,
    found: &[(u32, String)],
    versions: Vec<VersionRow>,
    replaced: &[ChunkRow],
) -> Result<(Id, Batch), Refusal> {
    let given = revision.given;
    let original = act.core.stage_blob(&given.original)?;
    let form = if given.lean_module {
        FORM_LEAN_MODULE
    } else if given.of_turns {
        FORM_TURNS
    } else {
        FORM_DOCUMENT
    };
    let mut new = NewEntity {
        origin: origin_of(item, origin),
        place: act.place,
        label: given.title.clone(),
        fields: [
            (FIELD_FORM.to_owned(), form.to_owned()),
            (FIELD_ORIGINAL.to_owned(), hex::encode(&original.0)),
            (
                FIELD_ORIGINAL_LEN.to_owned(),
                given.original.len().to_string(),
            ),
            (FIELD_ITEM.to_owned(), hex::encode(&item.to_stored())),
        ]
        .into(),
        level: level::PRIVATE,
        document: Some(given.text.clone()),
        source: Source::Imported,
        // Its lineage is the source it comes from (SI-ENTITY-FROM-OWN-ROW, answered). Never the file handed in: a
        // run takes that by a plain delete, and a kept file is written from its documents (the other way would ring).
        written_from: vec![source_key(source)],
    };
    if let Some(kind) = &given.note_type {
        new.fields.insert(FIELD_TYPE.to_owned(), kind.clone());
    }
    if !given.tags.is_empty() {
        let tags = serde_json::to_string(&given.tags).expect("tags encode: plain data");
        new.fields.insert(FIELD_TAGS.to_owned(), tags);
    }
    if let Some(project) = &given.project {
        new.fields.insert(FIELD_PROJECT.to_owned(), project.clone());
    }
    // Unresolved names stay on the referring note, even when the target has not landed or was
    // erased. No lookup outside this source, no placeholder entity, and no dangling Memory edge.
    if !given.wikilinks.is_empty() {
        let links = serde_json::to_string(&given.wikilinks).expect("note links encode: plain data");
        new.fields.insert("import.wikilinks".to_owned(), links);
    }
    let writer = act.writer();
    let (EntityId(id), put) =
        act.core
            .memory()
            .put_entity(act.view, act.kind(&kinds::DOCUMENT), &writer, new)?;
    let (chunks, chunked) = if given.chunked() {
        // A chunked document is never a grown one: `origin` is the batch that lands this version.
        chunk::put_chunks(
            act, &writer, source, item, id, origin, given, &put, replaced,
        )?
    } else {
        // A page of a kind that is not cut: the chunks an earlier version had leave with it.
        (Vec::new(), chunk::move_chunks(act, &writer, replaced, &[]))
    };
    let landed = LandedRow {
        hash: revision.text,
        listed: given.listed,
        whole: Some(revision.whole),
        models: side_list(item, given),
        versions,
        chunks,
        sha256: given.sha256,
    };
    let mut put = put
        .use_blob(document_key(id), original)
        .put(act.row(landed_key(id), kinds::LANDED, &landed)?)
        .and(chunked);
    // A tool call found in the history (a send, a run of a command) is a row and nothing else: which turn called
    // which tool. No argument of the call, and nothing that hears the row or arms a job for it.
    for (n, (turn, tool)) in found.iter().enumerate() {
        put = put.put(act.row(
            super::found_key(id, n as u32),
            kinds::FOUND_CALL,
            &super::FoundRow {
                turn: *turn,
                tool: tool.clone(),
            },
        )?);
    }
    Ok((id, put))
}

/// The origin of an item's document: the item and the batch that first landed it.
fn origin_of(item: Id, batch: Id) -> Vec<u8> {
    [b"import/".as_slice(), &item.to_stored(), &batch.to_stored()].concat()
}

/// An item whose turns only GREW keeps its one document (TURN-AFTER-SUPERSEDE: a reference to a turn of it reads on
/// after the next import of a live session). It grows when its document stands as it landed (no person edited it),
/// and the turns that stood are the first turns now, each the same, with more after them. The answer is the batch
/// that first landed the document and its versions so far; `None` lands a new document beside the old one.
fn grows(
    act: &Act,
    item: Id,
    row: &Kept,
    landed: &LandedRow,
    given: &Given,
) -> Option<(Id, Vec<VersionRow>)> {
    if !given.of_turns || row.state != ItemState::Landed || !as_landed(act, row.document, landed) {
        return None;
    }
    let (_, _, bytes) = super::read::stored_of(act, row.document).ok()?;
    let (old, new) = (
        stored_turns(&bytes).ok()?,
        stored_turns(&given.original).ok()?,
    );
    if old.is_empty() || new.len() <= old.len() || new[..old.len()] != old[..] {
        return None;
    }
    // The document's id is made from the batch that first landed it: the first version's, else one of the item's.
    let kind = &act.kind(&kinds::DOCUMENT).name;
    let firsts = landed
        .versions
        .first()
        .map(|first| first.batch)
        .into_iter()
        .chain([row.batch])
        .chain(row.history().map(|earlier| earlier.batch));
    let origin = firsts
        .into_iter()
        .find(|batch| entity_id(kind, &origin_of(item, *batch)) == EntityId(row.document))?;
    let versions = if landed.versions.is_empty() {
        vec![VersionRow {
            batch: origin,
            turns: old.len() as u32,
        }]
    } else {
        landed.versions.clone()
    };
    Some((origin, versions))
}

fn current_text_hash(act: &Act, document: Id) -> Option<ContentHash> {
    act.core
        .memory()
        .read_document(act.view, EntityId(document))
        .map(|text| ContentHash::of(text.as_bytes()))
}

fn as_landed(act: &Act, document: Id, landed: &LandedRow) -> bool {
    act.stands(document) && current_text_hash(act, document) == Some(landed.hash)
}

/// A manual edit or archive survives a source change. A missing text body
/// alone does not prove an edit, though it rules out growing the document.
fn archive_replaced(
    act: &Act,
    writer: &WriteContext,
    row: &Kept,
    landed: &LandedRow,
) -> Option<Batch> {
    // A version a retraction KEPT standing is replaced as one that is landed.
    let stood = row.state == ItemState::Landed || (row.state == ItemState::Retracted && row.kept);
    if !stood
        || !act.stands(row.document)
        || current_text_hash(act, row.document).is_some_and(|hash| hash != landed.hash)
    {
        return None;
    }
    act.core
        .memory()
        .archive(act.view, writer, &document_key(row.document))
        .ok()
}

/// The undo of a batch that grew a document: it goes back to the version before, its turns cut to that version's, and
/// the tool calls found in the turns cut go with them. A call of a turn that stays keeps its row.
/// `None` when a person changed the document after the grow: it is left as he left it, as `grows` leaves it.
fn shrink(act: &Act, source: Id, item: Id, document: Id) -> Result<Option<Batch>, Refusal> {
    let Some(landed) = act
        .landed(document)
        .filter(|landed| as_landed(act, document, landed))
    else {
        return Ok(None);
    };
    let mut versions = landed.versions;
    versions.pop();
    let (Some(&before), Some(origin)) =
        (versions.last(), versions.first().map(|first| first.batch))
    else {
        return refuse(
            words::NO_SUCH_DOCUMENT,
            "the document the batch grew holds no version before it",
        );
    };
    let (_, body, bytes) = super::read::stored_of(act, document)?;
    let decoded = stored_turns(&bytes)?;
    let needed = before.turns as usize;
    if decoded.len() < needed {
        return refuse(
            words::NO_SUCH_DOCUMENT,
            "the document holds fewer stored turns than the version before the batch",
        );
    }
    let page = hex::encode(&item.to_stored());
    let turns = adapters::restore_turns(decoded.into_iter().take(needed), &page, landed.models);
    let given = adapters::given_turns(String::new(), 0, body.label, &turns);
    let (_, put) = put_document(
        act,
        source,
        item,
        origin,
        Revision::new(&given),
        &[],
        versions,
        &[],
    )?;
    let under = [document.to_stored().as_slice(), super::FOUND_UNDER].concat();
    let past_the_cut = act
        .own_under::<super::FoundRow>(&kinds::FOUND_CALL, &under)
        .into_iter()
        .filter(|(_, call)| call.turn as usize >= needed)
        .map(|(n, _)| RowKey::new(kinds::FOUND_CALL, [under.as_slice(), n.as_slice()].concat()));
    Ok(Some(past_the_cut.fold(put, Batch::delete)))
}

/// Restore only the newest matching prior revision. An erased revision has
/// no landed row or digest and cannot become a candidate.
fn restore_previous(
    act: &Act,
    writer: &WriteContext,
    item: Id,
    row: &Kept,
    revision: Revision<'_>,
) -> Result<Option<(Id, Batch)>, Refusal> {
    let found = row
        .history()
        .rev()
        .filter(|prior| prior.document != row.document)
        .find_map(|prior| {
            let landed = act.landed(prior.document)?;
            revision
                .matches(&landed)
                .then_some((prior.document, landed))
        });
    let Some((document, landed)) = found else {
        return Ok(None);
    };
    let Ok(mut batch) = act
        .core
        .memory()
        .restore(act.view, writer, &document_key(document))
    else {
        return Ok(None);
    };
    if let Some(update) = restated(act, item, document, &landed, revision.given)? {
        batch = batch.put(update);
    }
    // The chunks that stand go from the newest version's to all the ones of the version that comes back: a retraction
    // put away the ones both hold too.
    let newest = act.landed(row.document).map(|landed| landed.chunks);
    let moved = chunk::move_chunks(act, writer, &newest.unwrap_or_default(), &landed.chunks);
    Ok(Some((document, batch.and(moved))))
}

/// The landed row of a document whose words stand as the source gives them, put again when the source now states
/// other models for its turns or (a filler) a new listed hash: the document's version and bytes stay. The side list
/// is outside the batch's undo: an undo leaves the models a run stated (PACK.md). `None` when nothing changed.
fn restated(
    act: &Act,
    item: Id,
    document: Id,
    landed: &LandedRow,
    given: &Given,
) -> Result<Option<core_pack_api::rows::store::Draft>, Refusal> {
    let models = if given.of_turns {
        side_list(item, given)
    } else {
        landed.models.clone()
    };
    let listed = given.listed.or(landed.listed);
    if listed == landed.listed && models == landed.models {
        return Ok(None);
    }
    Ok(Some(act.row(
        landed_key(document),
        kinds::LANDED,
        &LandedRow {
            listed,
            models,
            ..landed.clone()
        },
    )?))
}

/// The side list of an item's turns: (segment id, model) for each turn whose source states its model.
fn side_list(item: Id, given: &Given) -> Vec<(String, String)> {
    let page = hex::encode(&item.to_stored());
    given
        .models
        .iter()
        .map(|(turn, model)| (super::turn_segment(&page, *turn), model.clone()))
        .collect()
}

struct Upload {
    id: Id,
    format: Format,
    key: RowKey,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct Sourced {
    gathered: Gathered,
    unchanged: BTreeMap<Id, u32>,
    upload: Option<Upload>,
}

/// What a host's folder delta hands a run in place of an upload or a filler's list: the files it read, each routed
/// already; the ones it only listed and the vault holds as listed; and the items it found gone.
pub(super) struct Fed {
    pub gathered: Gathered,
    pub unchanged: BTreeMap<Id, u32>,
    /// Of the unchanged ones, the rolling drafts that stand now in place of a higher one that is gone, whose words they
    /// have: where the delta names each, and its number.
    pub fallen: BTreeMap<Id, (u32, u32)>,
    /// A delta names what is gone: nothing it does not name is retracted.
    pub gone: BTreeSet<Id>,
}

/// An item as its source's rules route it: its kind, its tags, its project, and whether its page is cut into chunks.
/// A document of turns and a Lean module are found by their own parts and are not routed.
fn dress(set: &crate::route::RouteSet, given: &mut Given) {
    if given.of_turns || given.lean_module {
        return;
    }
    let route = set.route(&crate::route::Routed {
        own_id: &given.own_id,
        text: &given.text,
        stated_type: given.note_type.as_deref(),
        tags: &given.tags,
    });
    given.note_type = route.kind.or(given.note_type.take());
    given.tags = route.tags;
    if !set.front_project || given.project.is_none() {
        given.project = route.project;
    }
    given.no_chunks = route.no_chunks;
    given.routed = true;
}

/// The row an item had before the retraction `row` is: what its undo, and the item's return where the retraction
/// archived nothing, put back.
fn unretracted(row: &ItemRow) -> ItemRow {
    let before = row
        .before
        .as_ref()
        .filter(|prior| prior.document == row.document);
    let mut older = row.older.clone();
    ItemRow {
        document: row.document,
        state: ItemState::Landed,
        batch: before.map_or(row.batch, |prior| prior.batch),
        before: older.pop(),
        older,
        grew: before.is_some_and(|prior| prior.grew),
        retracted_at: None,
        gone_hash: None,
        kept: false,
        draft: row.draft,
    }
}

/// What the source says of an item's readers decides who reads it (old `ingest/history/sharing.rs`: the rows of a
/// shared conversation read to the people the source shared it with and to the importer). This build has no door
/// that keeps them (a place whose readers are made from a mapping the Owner confirmed: the brief's G120), so an
/// item whose source names its readers is left out with its reason. It is never landed for everyone at the place.
fn keep_readers(gathered: &mut Gathered) {
    let named = std::mem::take(&mut gathered.names_readers);
    let (kept, left): (Vec<Given>, Vec<Given>) = std::mem::take(&mut gathered.items)
        .into_iter()
        .partition(|given| !named.contains(&given.own_id));
    gathered.items = kept;
    gathered.left_out.extend(
        left.into_iter()
            .map(|given| (given.own_id, given.ordinal, LeftOutWhy::ReadersNotKept)),
    );
}

fn shipped_sourced(
    act: &Act,
    format: Format,
    args: &Run,
    bounds: &Bounds,
    reads: bool,
) -> Result<Sourced, Refusal> {
    let Some(upload) = args.upload else {
        return refuse(
            words::NO_ADAPTER,
            "a shipped adapter reads an upload: name one",
        );
    };
    let (key, bytes) = if reads {
        act.upload_bytes(upload)?
    } else {
        match act.upload_access(upload)? {
            UploadAccess::Bytes(key, bytes) => (key, bytes),
            UploadAccess::Missing | UploadAccess::NotTheirs => {
                return Ok(Sourced::default());
            }
        }
    };
    Ok(Sourced {
        gathered: adapters::gather(format, &bytes, args.file_stem.as_deref(), bounds)?,
        upload: Some(Upload {
            id: upload,
            format,
            key,
            bytes,
        }),
        unchanged: BTreeMap::new(),
    })
}

/// What a source gives a run, or the plan of one, each item as the source's rules route it: both hash an item from the
/// same words. (What a delta feeds is routed as it is read: a rolling draft is routed by its own name.)
fn sourced(
    act: &Act,
    source: &SourceRow,
    args: &Run,
    ledger: &BTreeMap<Id, Kept>,
    reads: bool,
) -> Result<Result<Sourced, HeldAct>, Refusal> {
    if takes_deltas(&source.adapter) {
        return refuse(
            words::NOT_A_FOLDER_SOURCE,
            "the source is a folder a host watches: its files come by `import.folder.delta`, never by a run",
        );
    }
    let bounds = bounds(act);
    let sourced = match &source.adapter {
        // (A source is never kept as `Routed`: the attach keeps the format and the rules apart.)
        Adapter::Shipped(format) | Adapter::Routed { format, .. } => {
            Ok(shipped_sourced(act, *format, args, &bounds, reads)?)
        }
        Adapter::Filler(pack) => from_filler(
            act,
            pack,
            args.source,
            source.names_its_readers,
            ledger,
            &bounds,
            reads,
        )?,
    };
    Ok(sourced.map(|mut sourced| {
        keep_readers(&mut sourced.gathered);
        if let Some(set) = act.route_of(source) {
            for given in &mut sourced.gathered.items {
                dress(&set, given);
            }
        }
        sourced
    }))
}

/// The source of a run, attached and inside the act's place, with the place it stands at: the run's place.
pub(super) fn attached(act: &Act, source: Id) -> Result<(Place, SourceRow), Refusal> {
    let Some((place, row)) = act.placed::<SourceRow>(&source_key(source)) else {
        return refuse(
            words::NO_SUCH_SOURCE,
            "no source with that id at this place",
        );
    };
    if row.state == SourceState::Detached {
        return refuse(
            words::SOURCE_DETACHED,
            "the source is detached: attach a source before a run",
        );
    }
    Ok((place, row))
}

/// The items a complete read of a standing source no longer gave (of a delta: the ones it names gone), whose
/// document was not erased. A document its owner archived himself stays as he left it: the item is marked gone, and
/// neither its retraction nor its return moves the document.
fn missing<'a>(
    act: &'a Act,
    source: &SourceRow,
    complete: bool,
    ledger: &'a BTreeMap<Id, Kept>,
    seen: &'a BTreeMap<Id, u32>,
    gone: Option<&'a BTreeSet<Id>>,
) -> impl Iterator<Item = (&'a Id, &'a Kept)> {
    let retracts = complete && source.standing;
    ledger.iter().filter(move |(item, row)| {
        retracts
            && row.state == ItemState::Landed
            && !seen.contains_key(item)
            && gone.is_none_or(|gone| gone.contains(item))
            // Standing, or in the archive: an erase left nothing to mark gone.
            && (act.stands(row.document)
                || act
                    .core
                    .memory()
                    .read_archived_row(act.view, &document_key(row.document))
                    .is_some())
    })
}

/// The first occurrence wins even if it could not be read. Left-out IDs
/// still count as seen, so a rescan cannot retract them.
struct Occurrences {
    first: BTreeMap<Id, u32>,
    left_out: Vec<LeftOut>,
}

impl Occurrences {
    fn index(source: Id, gathered: &Gathered, mut first: BTreeMap<Id, u32>) -> (Self, Counts) {
        let known = first.len() as u32;
        let items = gathered
            .items
            .iter()
            .map(|given| (&given.own_id, given.ordinal));
        let unread = gathered.unread.iter().map(|(id, at)| (id, *at));
        let skipped = gathered.left_out.iter().map(|(id, at, _)| (id, *at));
        for (own_id, ordinal) in items.chain(unread).chain(skipped) {
            let at = first.entry(item_id(source, own_id)).or_insert(ordinal);
            *at = (*at).min(ordinal);
        }
        let left_out = gathered
            .left_out
            .iter()
            .map(|(own_id, ordinal, why)| {
                let item = item_id(source, own_id);
                let why = if first.get(&item) == Some(ordinal) {
                    *why
                } else {
                    LeftOutWhy::Twice
                };
                LeftOut {
                    item,
                    ordinal: *ordinal,
                    why,
                }
            })
            .collect();
        let counts = Counts {
            known,
            seen: first.len() as u32,
            ..Counts::default()
        };
        (Self { first, left_out }, counts)
    }

    fn revisions<'a>(
        &'a mut self,
        source: Id,
        gathered: &'a Gathered,
    ) -> impl Iterator<Item = (Id, Revision<'a>)> {
        gathered.items.iter().filter_map(move |given| {
            let item = item_id(source, &given.own_id);
            if self.first.get(&item) == Some(&given.ordinal) {
                Some((item, Revision::new(given)))
            } else {
                self.left_out.push(LeftOut {
                    item,
                    ordinal: given.ordinal,
                    why: LeftOutWhy::Twice,
                });
                None
            }
        })
    }
}

/// `import.plan`: the dry run. It gathers as a run does and writes nothing; a filler's items are listed, not read.
pub(crate) fn plan(act: &Act, args: Run) -> Result<Answer, Refusal> {
    let (place, source) = attached(act, args.source)?;
    let act = &act.at(place);
    let ledger = act.ledger(args.source);
    let Sourced {
        gathered,
        unchanged,
        ..
    } = match sourced(act, &source, &args, &ledger, false)? {
        Ok(sourced) => sourced,
        Err(held) => return Ok(Answer::waiting_on(held)),
    };
    let (mut occurrences, mut counts) = Occurrences::index(args.source, &gathered, unchanged);
    let hashed = occurrences
        .revisions(args.source, &gathered)
        .map(|(item, revision)| (item, Some(revision)));
    // Filler listings were already deduplicated before separating known and unread items.
    let listed = gathered
        .unread
        .iter()
        .map(|(own_id, _)| (item_id(args.source, own_id), None));
    for (item, revision) in hashed.chain(listed) {
        match ledger.get(&item).map(|row| (row, act.landed(row.document))) {
            None => counts.landed += 1,
            // Its document was erased here: it does not land again.
            Some((_, None)) => counts.known += 1,
            Some((_, Some(landed)))
                if !revision.is_some_and(|revision| revision.matches(&landed)) =>
            {
                counts.superseded += 1
            }
            Some((row, _)) if row.state == ItemState::Landed => counts.known += 1,
            // Archived by a retraction or an undo: it would come back.
            Some((row, _)) => match act
                .core
                .memory()
                .read_archived_row(act.view, &document_key(row.document))
            {
                Some(_) => counts.landed += 1,
                None => counts.known += 1,
            },
        }
    }
    counts.retracted = missing(
        act,
        &source,
        gathered.complete,
        &ledger,
        &occurrences.first,
        None,
    )
    .count() as u32;
    counts.left_out = occurrences.left_out.len() as u32;
    super::done(
        &Planned {
            counts,
            left_out: occurrences.left_out,
            complete: gathered.complete,
        },
        Batch::new(),
    )
}

/// `import.run` from raw wire input (accepting the Gate-delivered span custody envelope).
pub(crate) fn run_from_input(act: &Act, input: &[u8]) -> Result<Answer, Refusal> {
    let (args, evidence) = super::session::decode_run_input(act, input)?;
    answered(run_at(act, args, evidence.as_ref(), None)?)
}

/// `import.folder.delta`, once its files are read: one run of the source over what the delta fed.
pub(super) fn run_fed(act: &Act, source: Id, fed: Fed) -> Result<Answer, Refusal> {
    let args = Run {
        source,
        upload: None,
        file_stem: None,
        lose_unlanded: false,
    };
    answered(run_at(act, args, None, Some(fed))?)
}

fn answered(ran: Result<(Ran, Batch), HeldAct>) -> Result<Answer, Refusal> {
    Ok(match ran {
        Ok((ran, batch)) => {
            let word = if ran.counts.landed + ran.counts.superseded + ran.counts.retracted > 0 {
                receipts::LANDED
            } else {
                receipts::KNOWN
            };
            Answer {
                output: encode(&ran),
                batch,
                ..Answer::default()
            }
            .ending_in(word)
        }
        Err(held) => Answer::waiting_on(held),
    })
}

/// One run of one source at the act's place: what it answers and the batch that lands it, or the held act of a
/// filler it waits on.
fn run_at(
    act: &Act,
    args: Run,
    evidence: Option<&super::session::RunUploadEvidence>,
    fed: Option<Fed>,
) -> Result<Result<(Ran, Batch), HeldAct>, Refusal> {
    let cx = act.cx;
    let (place, source) = attached(act, args.source)?;
    if fed.is_some() && !takes_deltas(&source.adapter) {
        return refuse(
            words::NOT_A_FOLDER_SOURCE,
            "a folder delta feeds a source attached as a folder a host watches (`FolderDelta`)",
        );
    }
    // A source is run by the person who attached it or by an Owner, whoever else holds the verb: a run of a
    // standing source retracts what its read no longer gives. The pack's own job runs every standing source.
    if !act.own_job() {
        act.theirs(source.by, "the source")?;
    }
    let act = &act.at(place);
    // One batch for each act and source: the job's one act runs many sources.
    let batch_id = Id::of(
        purposes::BATCH,
        &[&cx.act.to_stored(), &args.source.to_stored()],
    );
    let ledger = act.ledger(args.source);
    let mut batch = Batch::new();
    let fed_run = fed.is_some();
    let (mut gone, mut fallen) = (None, BTreeMap::new());
    let Sourced {
        mut gathered,
        unchanged,
        upload,
    } = match fed {
        Some(fed) => {
            (gone, fallen) = (Some(fed.gone), fed.fallen);
            Sourced {
                gathered: fed.gathered,
                unchanged: fed.unchanged,
                upload: None,
            }
        }
        None => match sourced(act, &source, &args, &ledger, true)? {
            Ok(sourced) => sourced,
            Err(held) => return Ok(Err(held)),
        },
    };
    // Route shipped agent histories through the same rich adapters and Talk's keeper when installed;
    // keep legacy document-only behavior when running as an isolated pack without Talk.
    let mut keeper_landed_added: Option<u64> = None;
    // One shipped upload can land at most one session. A known session is not this batch's to undo.
    let mut keeper_session = None;
    if let Some(upload) = &upload
        && matches!(
            upload.format,
            Format::ClaudeCodeLog
                | Format::CodexRollout
                | Format::HookTranscript
                | Format::AntigravityLog
        )
    {
        let span_evidence = evidence.filter(|ev| ev.upload == upload.id);
        match super::session::ingest_from_run(
            act,
            upload.format,
            &upload.bytes,
            args.file_stem.as_deref(),
            span_evidence,
        )? {
            super::session::KeeperOutcome::Landed(ingested, session_batch) => {
                batch = batch.and(session_batch);
                keeper_landed_added = Some(ingested.added);
                if ingested.added > 0 {
                    keeper_session = Some((ingested.conversation, ingested.session));
                }
                // Rich parts (tool calls, tool results, reasoning, images, raw) are now retained
                // in Talk's keeper, so they are not unlanded bytes, and one file is never a
                // complete standing rescan that retracts unrelated sessions.
                gathered.not_landed = crate::forms::NotLanded::default();
                gathered.complete = false;
                if gathered.items.is_empty() {
                    gathered
                        .left_out
                        .retain(|(_, _, why)| *why != LeftOutWhy::Empty);
                }
            }
            super::session::KeeperOutcome::KeeperAbsent => {}
            super::session::KeeperOutcome::Held(held) => return Ok(Err(held)),
        }
    }
    // Incomplete or lossy imports leave the upload as the last copy of some bytes.
    let not_landed = gathered.not_landed;
    let holds_unlanded = keeper_landed_added.is_none()
        && (!gathered.left_out.is_empty()
            || !gathered.complete
            || not_landed.tool_calls + not_landed.tool_results + not_landed.other > 0);
    // Drop the original as soon as the keeper is done unless it must be cut
    // into a new archive. Never ask the blob store to reread a large upload.
    let mut cut = None;
    let upload = upload.map(|upload| {
        if holds_unlanded && adapters::cut_by_entry(upload.format) {
            cut = adapters::entries_read(&gathered).map(|entries| (upload.bytes, entries));
        }
        upload.key
    });
    let (mut held, mut holds_erased) = (BTreeSet::new(), false);
    let tools_land = act.tools_land();

    let writer = act.writer();
    let mut grown = 0u32;
    let (mut occurrences, mut counts) = Occurrences::index(args.source, &gathered, unchanged);
    for (item, (ordinal, number)) in fallen {
        // A local erase closed the item, and of two that name it the first is read.
        if let Some(read) = ledger
            .get(&item)
            .filter(|row| act.landed(row.document).is_some())
            && occurrences.first.get(&item) == Some(&ordinal)
        {
            let next = ItemRow {
                draft: Some(number),
                ..read.row.clone()
            };
            batch = act.put_item(batch, args.source, item, Some(read), &next)?;
        }
    }
    for (item, revision) in occurrences.revisions(args.source, &gathered) {
        let given = revision.given;
        let read = ledger.get(&item);
        let earlier = read.map(|row| (row, act.landed(row.document)));
        let (document, before, grew) = match earlier {
            // A local erase permanently closes this source item, even to new words.
            Some((_, None)) => {
                counts.known += 1;
                holds_erased = true;
                continue;
            }
            // A rolling draft below the one that stands does not land. Below one that is gone, it does: the
            // page is back under the highest draft the folder still holds.
            Some((row, Some(_)))
                if given.draft.is_some()
                    && given.draft < row.draft
                    && !given.draft_falls
                    && row.state == ItemState::Landed =>
            {
                held.insert(row.document);
                counts.known += 1;
                continue;
            }
            Some((row, Some(landed))) if revision.matches(&landed) => {
                let known = row.state == ItemState::Landed;
                if !known && !row.kept {
                    let Ok(restored) =
                        act.core
                            .memory()
                            .restore(act.view, &writer, &document_key(row.document))
                    else {
                        counts.known += 1;
                        holds_erased = true;
                        continue;
                    };
                    batch = batch.and(restored).and(chunk::move_chunks(
                        act,
                        &writer,
                        &[],
                        &landed.chunks,
                    ));
                }
                if let Some(update) = restated(act, item, row.document, &landed, given)? {
                    batch = batch.put(update);
                }
                if known || row.kept {
                    // The same words under a higher draft number, or under a lower one in place of a draft that is
                    // gone: the number alone is kept. And an item whose retraction archived nothing is back as it
                    // was: its row, and no document moves.
                    let next = if !known {
                        Some(unretracted(row))
                    } else if given.draft > row.draft || given.draft_falls {
                        Some(row.row.clone())
                    } else {
                        None
                    };
                    if let Some(mut next) = next {
                        next.draft = given.draft.or(row.draft);
                        batch = act.put_item(batch, args.source, item, read, &next)?;
                    }
                    held.insert(row.document);
                    counts.known += 1;
                    continue;
                }
                counts.landed += 1;
                (row.document, None, false)
            }
            _ => {
                let back = match read {
                    Some(row) => restore_previous(act, &writer, item, row, revision)?,
                    None => None,
                };
                let grow = earlier
                    .as_ref()
                    .filter(|_| back.is_none())
                    .and_then(|(row, landed)| grows(act, item, row, landed.as_ref()?, given));
                let grew = grow.is_some();
                let (origin, mut versions) = grow.unwrap_or_else(|| (batch_id, Vec::new()));
                if given.of_turns {
                    versions.push(VersionRow {
                        batch: batch_id,
                        turns: stored_turns(&given.original)?.len() as u32,
                    });
                }
                // The chunks of the version this one takes the place of: the ones its words keep stay.
                let replaced = earlier
                    .as_ref()
                    .and_then(|(_, landed)| landed.as_ref())
                    .map_or(&[][..], |landed| landed.chunks.as_slice());
                let (document, put) = match back {
                    Some(back) => back,
                    // A found tool call lands as a row only under `import.tools.land`; off, it is counted alone.
                    None => match put_document(
                        act,
                        args.source,
                        item,
                        origin,
                        revision,
                        gathered
                            .found_calls
                            .get(&given.own_id)
                            .filter(|_| tools_land)
                            .map_or(&[][..], Vec::as_slice),
                        versions,
                        replaced,
                    ) {
                        Ok(put) => put,
                        Err(refusal) if PASSED_OVER.contains(&refusal.word.as_str()) => {
                            counts.known += 1;
                            holds_erased = true;
                            continue;
                        }
                        Err(refusal) => return Err(refusal),
                    },
                };
                batch = batch.and(put);
                let mut before = None;
                if let Some((row, Some(landed))) = earlier {
                    counts.superseded += 1;
                    if grew {
                        grown += 1;
                        before = Some(row.earlier());
                    } else if let Some(archived) = archive_replaced(act, &writer, row, &landed) {
                        batch = batch.and(archived);
                        before = Some(row.earlier());
                    }
                } else {
                    counts.landed += 1;
                }
                (document, before, grew)
            }
        };
        held.insert(document);
        let row = ItemRow {
            document,
            state: ItemState::Landed,
            batch: batch_id,
            before,
            older: read.map(|row| row.chain()).unwrap_or_default(),
            grew,
            retracted_at: None,
            gone_hash: None,
            kept: false,
            draft: given.draft.or(read.and_then(|row| row.draft)),
        };
        batch = act.put_item(batch, args.source, item, read, &row)?;
    }
    // Missing retracts, and only after a complete read of a source that stays attached: archived, never erased.
    // The item's row is its tombstone either way: when it was found gone, and the hash its text had. A source that
    // KEEPS its missing pages archives nothing, and a document put away before stays where it is.
    let keeps = source.retract_mode == RetractMode::Keep;
    for (item, row) in missing(
        act,
        &source,
        gathered.complete,
        &ledger,
        &occurrences.first,
        gone.as_ref(),
    ) {
        let landed = act.landed(row.document);
        let archives = !keeps && act.stands(row.document);
        if archives {
            // A document that stands and cannot be archived is not marked gone.
            let Ok(archived) =
                act.core
                    .memory()
                    .archive(act.view, &writer, &document_key(row.document))
            else {
                continue;
            };
            let chunks = landed.as_ref().map_or(&[][..], |landed| &landed.chunks);
            batch = batch
                .and(archived)
                .and(chunk::move_chunks(act, &writer, chunks, &[]));
        }
        counts.retracted += 1;
        // The retraction remembers the batch that had landed the row: its undo gives the row back to that batch.
        let retracted = ItemRow {
            document: row.document,
            state: ItemState::Retracted,
            batch: batch_id,
            before: Some(row.earlier()),
            older: row.chain(),
            grew: false,
            retracted_at: Some(cx.at),
            gone_hash: landed.map(|landed| landed.hash),
            kept: !archives,
            draft: row.draft,
        };
        batch = act.put_item(batch, args.source, *item, Some(row), &retracted)?;
    }
    if let Some(added) = keeper_landed_added
        && gathered.items.is_empty()
    {
        if added > 0 {
            counts.landed = counts.landed.saturating_add(added as u32);
        } else {
            counts.known = counts.known.saturating_add(1);
        }
    }
    counts.left_out = occurrences.left_out.len() as u32;
    let (mut upload_kept, mut upload_erased_with, mut upload_lost) = (false, 0u32, false);
    // Independent entries can be removed from the archive. Woven content
    // must instead retain lineage to every document whose words remain.
    if let (Some((bytes, given)), Some(key)) = (cut.as_ref(), upload.as_ref()) {
        let left = adapters::left_out_archive(bytes, given)?;
        let Some(mut row) = act.own::<UploadRow>(key) else {
            return refuse(
                words::NO_SUCH_UPLOAD,
                "no upload with that id at this place",
            );
        };
        (row.len, row.hash, row.written_from) =
            (left.len() as u64, act.core.stage_blob(&left)?, Vec::new());
        // A put again keeps the large bytes the row used: the row is deleted first, which drops them, and put again
        // with the cut archive alone, at the same key, WRITTEN FROM the source: the source's erase takes it.
        batch = batch.delete(key.clone());
        let put = act.core.memory().put_table_row_in_batch(
            act.view,
            act.kind(&kinds::UPLOAD),
            &writer,
            act.row(key.clone(), kinds::UPLOAD, &row)?,
            &[source_key(args.source)],
            &batch,
        )?;
        batch = batch.and(put).use_blob(key.clone(), row.hash);
        upload_kept = true;
    }
    if let Some(key) = upload.filter(|_| cut.is_none()) {
        let kept = act
            .own::<UploadRow>(&key)
            .filter(|_| holds_unlanded && !holds_erased);
        if let Some(mut row) = kept {
            held.extend(row.written_from.iter().copied());
            let from: Vec<Id> = held.iter().copied().collect();
            upload_kept = true;
            if from != row.written_from {
                let sources: Vec<RowKey> = from
                    .iter()
                    .map(|document| document_key(*document))
                    .chain([source_key(args.source)])
                    .collect();
                row.written_from = from;
                // The row is put again with the same large bytes: they stay bound to it (the act stages none).
                match act.core.memory().put_table_row_in_batch(
                    act.view,
                    act.kind(&kinds::UPLOAD),
                    &writer,
                    act.row(key.clone(), kinds::UPLOAD, &row)?,
                    &sources,
                    &batch,
                ) {
                    Ok(put) => batch = batch.and(put),
                    Err(refusal) if refusal.word.as_str() == "memory.source_not_shown" => {
                        upload_kept = false
                    }
                    Err(refusal) => return Err(refusal),
                }
            }
            upload_erased_with = if upload_kept {
                row.written_from.len() as u32
            } else {
                0
            };
        }
        if !upload_kept {
            if holds_unlanded && !args.lose_unlanded {
                return refuse(
                    words::UPLOAD_CANNOT_BE_KEPT,
                    "the file holds bytes this run does not land and cannot be kept: it also holds an item erased here, or a document that cannot be named as its source. Run again with `lose_unlanded` to take the file with those bytes, or discard it",
                );
            }
            upload_lost = holds_unlanded;
            batch = batch.delete(key);
        }
    }
    let stated = BatchRow {
        source: args.source,
        by: cx.actor.id,
        at: cx.at,
        counts,
        complete: gathered.complete,
        state: BatchState::Landed,
        keeper_sessions: keeper_session.into_iter().collect(),
    };
    // A delta that changes nothing writes nothing: a host that sends the same files again leaves no row behind.
    if !fed_run || !batch.wants.is_empty() {
        batch = batch.put(act.row(RowKey::by_id(kinds::BATCH, batch_id), kinds::BATCH, &stated)?);
    }
    Ok(Ok((
        Ran {
            batch: batch_id,
            source: args.source,
            counts,
            left_out: occurrences.left_out,
            complete: gathered.complete,
            upload_kept,
            not_landed,
            upload_erased_with,
            upload_lost,
            grown,
        },
        batch,
    )))
}

/// The job `import.rescan`: one run of every standing source another pack fills, at the source's place, all in the
/// job's one act. A source whose run is refused or waits on a held act of its filler is counted and writes nothing;
/// the others land. A source a shipped adapter reads is passed over: its material is handed in.
/// Called by hand (a person, a machine, another pack) it is no act of the pack's own: it reaches the sources that
/// stand at the call's place alone.
pub(crate) fn rescan(act: &Act) -> Result<Answer, Refusal> {
    let own = act.own_job();
    let mut out = Rescanned::default();
    let mut batch = Batch::new();
    for (key, row) in act.view.scan(&kinds::SOURCE, b"") {
        let (Some(source), Ok(read)) = (Id::from_stored(&key), row.read_in_form::<SourceRow>())
        else {
            continue;
        };
        if !read.standing
            || read.state != SourceState::Attached
            || !matches!(read.adapter, Adapter::Filler(_))
            || (!own && row.place != act.cx.place)
        {
            continue;
        }
        out.sources += 1;
        let at = act.at(row.place);
        match run_at(
            &at,
            Run {
                source,
                upload: None,
                file_stem: None,
                lose_unlanded: false,
            },
            None,
            None,
        ) {
            Ok(Ok((_, landed))) => {
                batch = batch.and(landed);
                out.ran += 1;
            }
            Ok(Err(_)) => out.waiting += 1,
            Err(_) => out.refused += 1,
        }
    }
    super::done(&out, batch)
}

/// `import.batch.undo`: what the batch landed is archived, what it superseded or retracted comes back from the
/// archive. Nothing is erased. Only rows the batch wrote last are touched: a later batch's work stands.
pub(crate) fn undo(act: &Act, args: BatchNamed) -> Result<Answer, Refusal> {
    let key = RowKey::by_id(kinds::BATCH, args.batch);
    let Some((place, mut stated)) = act.placed::<BatchRow>(&key) else {
        return refuse(words::NO_SUCH_BATCH, "no batch with that id at this place");
    };
    act.theirs(stated.by, "the batch")?;
    let act = &act.at(place);
    if stated.state == BatchState::Undone {
        return refuse(words::BATCH_UNDONE_BEFORE, "the batch was undone before");
    }
    let writer = act.writer();
    let mut batch = Batch::new();
    let (mut archived, mut kept_edited) = (0u32, Vec::new());
    for (item, row) in act
        .ledger(stated.source)
        .into_iter()
        .filter(|(_, row)| row.batch == args.batch)
    {
        // The fence: a version an erase took left no `import.landed`. Its item's row stays as it is (by it the
        // erased item does not land again from this source) and nothing is brought back in its place.
        if act.landed(row.document).is_none() {
            continue;
        }
        let document = document_key(row.document);
        let previous = |document, before: Option<&Earlier>| {
            let mut older = row.older.clone();
            ItemRow {
                document,
                state: ItemState::Landed,
                batch: before.map_or(row.batch, |prior| prior.batch),
                before: older.pop(),
                older,
                grew: before.is_some_and(|prior| prior.grew),
                retracted_at: None,
                gone_hash: None,
                kept: false,
                draft: row.draft,
            }
        };
        // The chunks of the version the row names, and of one an undo brings back.
        let chunks_of = |document: Id| {
            act.landed(document)
                .map_or_else(Vec::new, |landed| landed.chunks)
        };
        let next = match (row.state, row.before.as_ref()) {
            (ItemState::Landed, Some(before)) if row.grew => {
                let Some(put) = shrink(act, stated.source, item, row.document)? else {
                    kept_edited.push(row.document);
                    continue;
                };
                batch = batch.and(put);
                previous(row.document, Some(before))
            }
            (ItemState::Landed, before) => {
                let landed_chunks = chunks_of(row.document);
                if let Ok(moved) = act.core.memory().archive(act.view, &writer, &document) {
                    batch = batch.and(moved);
                    archived += 1;
                }
                // Undo cannot revive an erased version or one whose own batch was undone.
                if let Some(before) = before
                    && act.landed(before.document).is_some()
                    && act
                        .own::<BatchRow>(&RowKey::by_id(kinds::BATCH, before.batch))
                        .is_some_and(|earlier| earlier.state == BatchState::Landed)
                    && let Ok(restored) =
                        act.core
                            .memory()
                            .restore(act.view, &writer, &document_key(before.document))
                {
                    let back = chunks_of(before.document);
                    batch = batch.and(restored).and(chunk::move_chunks(
                        act,
                        &writer,
                        &landed_chunks,
                        &back,
                    ));
                    previous(before.document, Some(before))
                } else {
                    batch = batch.and(chunk::move_chunks(act, &writer, &landed_chunks, &[]));
                    ItemRow {
                        state: ItemState::Retracted,
                        before: None,
                        grew: false,
                        ..row.row.clone()
                    }
                }
            }
            // A retraction that archived nothing is undone by its row alone.
            (ItemState::Retracted, _) if row.kept => unretracted(&row),
            (ItemState::Retracted, _) => {
                let Ok(restored) = act.core.memory().restore(act.view, &writer, &document) else {
                    continue;
                };
                batch = batch.and(restored).and(chunk::move_chunks(
                    act,
                    &writer,
                    &[],
                    &chunks_of(row.document),
                ));
                unretracted(&row)
            }
            // Superseded only appears when reading an earlier batch.
            (ItemState::Superseded, _) => continue,
        };
        batch = act.put_item(batch, stated.source, item, Some(&row), &next)?;
    }
    for &(conversation, session) in &stated.keeper_sessions {
        let sk = session_key(ConversationId(conversation), SessionId(session));
        let frame = ActInput {
            place: Some(act.place),
            args: encode(&sk),
            ..ActInput::default()
        }
        .encode();
        // On resumption a completed archive has already hidden the session from this view.
        let outcome = match act.core.inner_outcome(&MEMORY_ARCHIVE, &frame) {
            Some(outcome) => outcome,
            None if act.view.get(&sk).is_none() => continue,
            None => act.core.call_verb(&MEMORY_ARCHIVE, &frame),
        };
        match outcome {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => archived += 1,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::Refused(refusal) => return Err(refusal),
        }
    }
    stated.state = BatchState::Undone;
    batch = batch.put(act.row(key, kinds::BATCH, &stated)?);
    Ok(Answer {
        output: encode(&Undone {
            batch: args.batch,
            archived,
            kept_edited,
        }),
        batch,
        ..Answer::default()
    }
    .ending_in(receipts::UNDONE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{body::item_key, verbs};
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::memory::{
        EntityBody, Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, entity_draft,
    };
    use core_pack_api::rows::store::{BlobHash, ByteRange, Draft, KindDecl, Row, View, Want};
    use core_pack_api::{ActContext, BoundEnvelope, CompiledBody, CoreCalls};
    use proofs_host::{
        decode,
        models::{Rows, call_of_a_person, id, stamp},
        openings::plain,
    };
    use std::cell::RefCell;

    const TEXT: &str = "grown document text";
    const ARCHIVED: Name = Name::new("test.archived");

    // A real vault won't produce a short original on purpose. Inject storage
    // faults behind the compiled body and inspect its proposed writes.
    #[derive(Default)]
    struct Store {
        rows: Rows,
        blob: Vec<u8>,
        archive_fails: bool,
        rewritten: RefCell<Vec<String>>,
    }

    fn context() -> ActContext {
        call_of_a_person(Place::whole_world(id("world")), 10, Default::default())
    }

    impl Store {
        fn call(&self, name: Name, args: &impl serde::Serialize) -> Result<Answer, Refusal> {
            crate::body().call(&name, &context(), &self.rows, &plain(args).encode(), self)
        }

        fn put(&mut self, key: RowKey, body: &impl serde::Serialize) {
            let d = Draft::in_form(key.clone(), key.table, context().place, body).unwrap();
            self.rows.0.extend([d.stamped(&stamp("row"))]);
        }

        fn source(&mut self) -> Run {
            let source = id("source");
            self.put(
                source_key(source),
                &SourceRow {
                    adapter: Adapter::Filler(Name::new("stand-in-filler")),
                    standing: true,
                    state: SourceState::Attached,
                    by: context().actor.id,
                    names_its_readers: false,
                    preset: None,
                    route_rules: Vec::new(),
                    default_project: None,
                    retract_mode: RetractMode::Archive,
                },
            );
            Run {
                source,
                upload: None,
                file_stem: None,
                lose_unlanded: false,
            }
        }

        fn document(&mut self, source: Id, body: EntityBody, version: Option<Id>) -> (RowKey, Id) {
            let item = item_id(source, "session");
            let key = item_key(source, item);
            let first = id("first");
            let document = entity_id(&kinds::DOCUMENT, &origin_of(item, first));
            let draft = entity_draft(
                document,
                context().place,
                &body.with(FIELD_ITEM, hex::encode(&item.to_stored())),
            );
            self.rows.0.extend([draft.stamped(&stamp("doc"))]);
            self.put(
                key.clone(),
                &ItemRow {
                    document: document.0,
                    state: ItemState::Landed,
                    batch: version.unwrap_or(first),
                    before: version.map(|_| Earlier {
                        document: document.0,
                        batch: first,
                        grew: false,
                    }),
                    older: vec![],
                    grew: version.is_some(),
                    retracted_at: None,
                    gone_hash: None,
                    kept: false,
                    draft: None,
                },
            );
            (key, document.0)
        }
    }

    impl MemoryCalls for Store {
        fn put_record(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &WriteContext,
            _: NewRecord,
        ) -> Result<(RecordId, Batch), Refusal> {
            unreachable!()
        }
        fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
            unreachable!()
        }
        fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
            unreachable!()
        }
        fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
            view.get(key)
        }
        fn read_document(&self, _: &dyn View, _: EntityId) -> Option<String> {
            (!self.blob.is_empty()).then(|| TEXT.into())
        }
        fn put_entity(
            &self,
            _: &dyn View,
            kind: &KindDecl,
            _: &WriteContext,
            new: NewEntity,
        ) -> Result<(EntityId, Batch), Refusal> {
            self.rewritten.borrow_mut().push(new.document.unwrap());
            Ok((entity_id(&kind.name, &new.origin), Batch::new()))
        }
        fn archive(&self, _: &dyn View, _: &WriteContext, key: &RowKey) -> Result<Batch, Refusal> {
            if self.archive_fails {
                return refuse(Name::new("memory.not_shown"), "archive refused");
            }
            Ok(Batch::new().owe(ARCHIVED, key.key.clone()))
        }
    }
    impl CoreCalls for Store {
        fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
            unreachable!()
        }
        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            assert_eq!(call.operation, port::LIST);
            PortAnswer::Answered(encode(&Listed {
                items: vec![],
                next: None,
                complete: true,
            }))
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
            Ok(BlobHash::of(bytes))
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            Ok(self.blob.clone())
        }
        fn memory(&self) -> &dyn MemoryCalls {
            self
        }
    }

    #[test]
    fn undo_refuses_corrupt_or_short_stored_original_turns() {
        let source = id("source");
        let batch = id("second");
        let turns = |n| {
            encode(
                &(0..n)
                    .map(|i| {
                        let role = if i % 2 == 0 { "user" } else { "assistant" };
                        (role, Some(1000i64 + i), format!("turn {i}"))
                    })
                    .collect::<Vec<_>>(),
            )
        };
        for (blob, ok) in [
            (vec![0xff; 3], false),
            (turns(1), false),
            (turns(2), true),
            (turns(3), true),
        ] {
            let mut store = Store {
                blob,
                ..Store::default()
            };
            let body = EntityBody::new(kinds::DOCUMENT, "Live session")
                .with(FIELD_FORM, FORM_TURNS)
                .with(FIELD_ORIGINAL, hex::encode(&BlobHash::of(&store.blob).0))
                .with(FIELD_ORIGINAL_LEN, store.blob.len().to_string());
            let (_, doc) = store.document(source, body, Some(batch));
            let cx = context();
            store.put(
                RowKey::by_id(kinds::BATCH, batch),
                &BatchRow {
                    source,
                    by: cx.actor.id,
                    at: cx.at,
                    counts: Counts::default(),
                    complete: true,
                    state: BatchState::Landed,
                    keeper_sessions: vec![],
                },
            );
            store.put(
                landed_key(doc),
                &LandedRow {
                    hash: ContentHash::of(TEXT.as_bytes()),
                    listed: None,
                    whole: None,
                    models: vec![],
                    versions: vec![
                        VersionRow {
                            batch: id("first"),
                            turns: 2,
                        },
                        VersionRow { batch, turns: 3 },
                    ],
                    chunks: vec![],
                    sha256: None,
                },
            );
            let result = store.call(verbs::BATCH_UNDO, &BatchNamed { batch });
            let writes = store.rewritten.into_inner();
            if ok {
                result.unwrap();
                let [text]: [_; 1] = writes.try_into().unwrap();
                assert!(
                    text.contains("turn 0") && text.contains("turn 1") && !text.contains("turn 2")
                );
            } else {
                assert_eq!(result.unwrap_err().word, words::NO_SUCH_DOCUMENT);
                assert!(writes.is_empty());
            }
        }
    }

    #[test]
    fn retract_does_not_mark_item_retracted_when_memory_archive_fails() {
        let mut store = Store::default();
        let run = store.source();
        let note = EntityBody::new(kinds::DOCUMENT, "Standing note");
        let (key, _) = store.document(run.source, note, None);
        for (fail, receipt) in [(true, receipts::KNOWN), (false, receipts::LANDED)] {
            store.archive_fails = fail;
            let answer = store.call(verbs::RUN, &run).unwrap();
            let ran: Ran = decode(&answer.output);
            assert_eq!(ran.counts.retracted, u32::from(!fail));
            assert_eq!(answer.ends_in, Some(receipt));
            let wants = answer.batch.wants;
            let moved = wants
                .iter()
                .any(|w| matches!(w,Want::Owe{work,..} if work==&ARCHIVED));
            assert_eq!(moved, !fail);
            let items: Vec<_> = wants
                .into_iter()
                .filter_map(|w| match w {
                    Want::Put(d) if d.key == key => Some(
                        d.stamped(&stamp("applied"))
                            .1
                            .read_in_form::<ItemRow>()
                            .unwrap()
                            .state,
                    ),
                    _ => None,
                })
                .collect();
            assert_eq!(items, (!fail).then_some(ItemState::Retracted).as_slice());
        }
    }
}
