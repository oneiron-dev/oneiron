// PORTED FROM crates/oneiron/src/ingest/history/ledger.rs @ fc850abbb26 (landing once for each id of the source; what stays after an erase)
// PORTED FROM crates/oneiron/src/ingest/history/plan.rs @ fc850abbb26 (the dry run)
// PORTED FROM crates/oneiron/src/note/folder_source/reconcile.rs @ fc850abbb26 (new lands, changed supersedes, missing retracts; a person's edit and a person's own archive stand)
//! One run of one source, and its undo. Landing once for each id of the source: the key of an item is the source
//! and the source's own id of it, and the hash of what was landed decides between known, changed and new.
//!
//! The whole run is ONE batch: a failure writes nothing, so nothing landed before is touched by it.

use super::adapters::{self, Bounds, Gathered, Given, StoredTurn};
use super::{
    Act, BatchRow, Earlier, ItemRow, Kept, LandedRow, SourceRow, UploadAccess, UploadRow,
    VersionRow, document_key, encode, item_id, landed_key, refuse, source_key,
};
use crate::forms::{
    Adapter, BatchNamed, BatchState, Counts, Format, ItemContent, ItemRead, ItemState, LeftOut,
    LeftOutWhy, ListAsked, Listed, Planned, Ran, ReadAsked, Rescanned, Run, SourceState,
    SourceTurn, Turn, Undone,
};
use crate::{kinds, port, purposes, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::powers::ARCHIVE as MEMORY_ARCHIVE;
use core_pack_api::rows::conversation::{ConversationId, SessionId, session_key};
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, entity_id};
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

/// The digest of everything the source gave for an item: its title, its text and its original bytes.
fn whole_of(given: &Given) -> ContentHash {
    let part = |bytes: &[u8]| [(bytes.len() as u64).to_be_bytes().as_slice(), bytes].concat();
    ContentHash::of(
        &[
            part(given.title.as_bytes()),
            part(given.text.as_bytes()),
            given.original.clone(),
        ]
        .concat(),
    )
}

/// True when what stands landed is what the source gives now. A row landed before the whole digest was kept is
/// compared by its text alone.
fn same(landed: &LandedRow, text: ContentHash, whole: ContentHash) -> bool {
    landed
        .whole
        .map_or(landed.hash == text, |landed| landed == whole)
}

/// A ceiling in code on the pages of one filler's list (it keeps a run from never ending on a cursor that loops).
pub const LIST_PAGES_CEILING: usize = 4096;

/// Memory's words for a key an erase or a delete closed and for a row the act is not shown: the item is passed over.
const PASSED_OVER: [&str; 3] = [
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

/// What a filler gave: the items to land, and the items its list named whose hash the ledger knows already.
enum FromFiller {
    Gathered(Gathered, Vec<Id>),
    Held(HeldAct),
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
) -> Result<FromFiller, Refusal> {
    let mut gathered = Gathered {
        complete: true,
        ..Gathered::default()
    };
    let mut listed_ids = BTreeSet::new();
    let mut unchanged = Vec::new();
    let mut cursor = None;
    let mut ordinal = 0u32;
    for page in 0.. {
        if page == LIST_PAGES_CEILING {
            return refuse(
                words::OVER_CEILING,
                format!("a source's list has at most {LIST_PAGES_CEILING} pages in one run"),
            );
        }
        let listed: Listed =
            match ask(act, pack, port::LIST, encode(&ListAsked { cursor, source }))? {
                Ok(listed) => listed,
                Err(held) => return Ok(FromFiller::Held(held)),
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
            let stands = ledger
                .get(&id)
                .map(|row| (row.state, act.landed(row.document)));
            if stands.is_some_and(|(state, landed)| {
                landed
                    .is_none_or(|landed| state == ItemState::Landed && landed.listed == Some(hash))
            }) {
                unchanged.push(id);
                continue;
            }
            if !reads {
                gathered.unread.push((item.id, this));
                continue;
            }
            let read: ItemRead = match ask(
                act,
                pack,
                port::READ,
                encode(&ReadAsked {
                    id: item.id.clone(),
                    source,
                }),
            ) {
                Ok(Ok(read)) => read,
                Ok(Err(held)) => return Ok(FromFiller::Held(held)),
                // The filler's OWN refusal of this one item (a word under the filler's name: it cannot read the
                // item): the item is left out as unreadable, what it became before is left alone, and the other
                // items go on (old `note/folder_source/reconcile.rs`: a refused file is tried again next pass and
                // the others still land). Any other refusal is of the call itself and refuses the run.
                Err(refusal)
                    if refusal
                        .word
                        .as_str()
                        .strip_prefix(pack.as_str())
                        .is_some_and(|rest| rest.starts_with('.')) =>
                {
                    gathered
                        .left_out
                        .push((item.id, this, LeftOutWhy::Unreadable));
                    continue;
                }
                Err(refusal) => return Err(refusal),
            };
            // The read is accepted only for the item that was asked for: an answer under another id has not given
            // this item, and its words are not stored under this item's key.
            if read.id != item.id {
                gathered
                    .left_out
                    .push((item.id, this, LeftOutWhy::Unreadable));
                continue;
            }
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
                ItemContent::Document { text, original } => Given {
                    own_id: item.id,
                    ordinal: this,
                    title,
                    text,
                    original,
                    of_turns: false,
                    lean_module: false,
                    listed: None,
                    models: Vec::new(),
                    note_type: None,
                    wikilinks: Vec::new(),
                },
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
            break;
        }
    }
    Ok(FromFiller::Gathered(gathered, unchanged))
}

/// The document an item becomes: an Entity with its text, its original as the row's large bytes. Its id is made
/// from the item's key and the batch that lands it, never from its text. It is WRITTEN FROM its source's row (a
/// row of this pack's own table at the same place): it is read where that row is read, and the source's erase
/// takes it, with what goes with it.
/// `origin` is the batch that first landed the document (the batch that lands it, for a new one); `versions` are the
/// document's versions with the one this put makes last.
#[allow(clippy::too_many_arguments)]
fn put_document(
    act: &Act,
    source: Id,
    item: Id,
    origin: Id,
    given: &Given,
    found: &[(u32, String)],
    versions: Vec<VersionRow>,
) -> Result<(Id, Batch), Refusal> {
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
        new.fields.insert("type".to_owned(), kind.clone());
    }
    // Unresolved names stay on the referring note, even when the target has not landed or was
    // erased. No lookup outside this source, no placeholder entity, and no dangling Memory edge.
    if !given.wikilinks.is_empty() {
        let links = serde_json::to_string(&given.wikilinks).expect("note links encode: plain data");
        new.fields.insert("import.wikilinks".to_owned(), links);
    }
    let (EntityId(id), put) =
        act.core
            .memory()
            .put_entity(act.view, act.kind(&kinds::DOCUMENT), &act.writer(), new)?;
    let landed = LandedRow {
        hash: ContentHash::of(given.text.as_bytes()),
        listed: given.listed,
        whole: Some(whole_of(given)),
        models: side_list(item, given),
        versions,
    };
    let mut put = put.use_blob(document_key(id), original).put(act.row(
        landed_key(id),
        kinds::LANDED,
        &landed,
    )?);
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

/// The turns of an item given as turns (its original is their stored form).
fn stored_turns(original: &[u8]) -> Result<Vec<StoredTurn<'_>>, Refusal> {
    postcard::from_bytes(original)
        .or_else(|_| refuse(words::NO_SUCH_DOCUMENT, "the document's turns do not read"))
}

/// The versions of a document that a new put of `given` makes: one, for a document of turns.
fn first_version(batch: Id, given: &Given) -> Result<Vec<VersionRow>, Refusal> {
    if given.of_turns {
        Ok(vec![VersionRow {
            batch,
            turns: stored_turns(&given.original)?.len() as u32,
        }])
    } else {
        Ok(Vec::new())
    }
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
        .chain(row.chain().into_iter().map(|earlier| earlier.batch));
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

/// True when the document stands with the words it landed with: no person edited, archived or deleted it since.
fn as_landed(act: &Act, document: Id, landed: &LandedRow) -> bool {
    act.stands(document)
        && act
            .core
            .memory()
            .read_document(act.view, EntityId(document))
            .is_some_and(|text| ContentHash::of(text.as_bytes()) == landed.hash)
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
    let models: BTreeMap<String, String> = landed.models.into_iter().collect();
    let page = hex::encode(&item.to_stored());
    let turns: Vec<Turn> = decoded
        .into_iter()
        .take(needed)
        .enumerate()
        .map(|(n, turn)| {
            let segment = super::turn_segment(&page, n as u32);
            Turn {
                speaker: turn.speaker.into_owned(),
                at_ms: turn.at_ms,
                text: turn.text.into_owned(),
                model: models.get(&segment).cloned(),
                segment,
            }
        })
        .collect();
    let given = adapters::given_turns(String::new(), 0, body.label, &turns);
    let (_, put) = put_document(act, source, item, origin, &given, &[], versions)?;
    let under = [document.to_stored().as_slice(), super::FOUND_UNDER].concat();
    let past_the_cut = act
        .own_under::<super::FoundRow>(&kinds::FOUND_CALL, &under)
        .into_iter()
        .filter(|(_, call)| call.turn as usize >= needed)
        .map(|(n, _)| RowKey::new(kinds::FOUND_CALL, [under.as_slice(), n.as_slice()].concat()));
    Ok(Some(past_the_cut.fold(put, Batch::delete)))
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

/// What the source gives for one run or one dry run: the items, the items its list named whose hash the ledger
/// knows, and the upload it was read from.
type Sourced = (Gathered, Vec<Id>, Option<RowKey>);

fn sourced(
    act: &Act,
    source: &SourceRow,
    args: &Run,
    ledger: &BTreeMap<Id, Kept>,
    reads: bool,
) -> Result<Result<Sourced, HeldAct>, Refusal> {
    Ok(
        gathered_from(act, source, args, ledger, reads)?.map(
            |(mut gathered, unchanged, upload)| {
                keep_readers(&mut gathered);
                (gathered, unchanged, upload)
            },
        ),
    )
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
                return Ok((Gathered::default(), Vec::new(), None));
            }
        }
    };
    Ok((
        adapters::gather(format, &bytes, args.file_stem.as_deref(), bounds)?,
        Vec::new(),
        Some(key),
    ))
}

fn gathered_from(
    act: &Act,
    source: &SourceRow,
    args: &Run,
    ledger: &BTreeMap<Id, Kept>,
    reads: bool,
) -> Result<Result<Sourced, HeldAct>, Refusal> {
    let bounds = bounds(act);
    match &source.adapter {
        Adapter::Shipped(format) => Ok(Ok(shipped_sourced(act, *format, args, &bounds, reads)?)),
        Adapter::Filler(pack) => Ok(
            match from_filler(
                act,
                pack,
                args.source,
                source.names_its_readers,
                ledger,
                &bounds,
                reads,
            )? {
                FromFiller::Gathered(gathered, unchanged) => Ok((gathered, unchanged, None)),
                FromFiller::Held(held) => Err(held),
            },
        ),
    }
}

/// The source of a run, attached and inside the act's place, with the place it stands at: the run's place.
fn attached(act: &Act, source: Id) -> Result<(Place, SourceRow), Refusal> {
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

/// The items a complete read of a standing source no longer gave, whose document still stands. A document its
/// owner archived or deleted himself stays as he left it: no run retracts it, and so none restores it.
fn missing<'a>(
    act: &'a Act,
    source: &SourceRow,
    complete: bool,
    ledger: &'a BTreeMap<Id, Kept>,
    seen: &'a BTreeSet<Id>,
) -> impl Iterator<Item = (&'a Id, &'a Kept)> {
    let retracts = complete && source.standing;
    ledger.iter().filter(move |(item, row)| {
        retracts
            && row.state == ItemState::Landed
            && !seen.contains(item)
            && act.stands(row.document)
    })
}

/// Where in the source's order each item's id is FIRST given, over what was gathered and what was left out: of two
/// entries under one id the first stands, whatever the second is (`LeftOutWhy::Twice`).
fn first_given(source: Id, gathered: &Gathered) -> BTreeMap<Id, u32> {
    let mut first = BTreeMap::new();
    let landed = gathered
        .items
        .iter()
        .map(|given| (&given.own_id, given.ordinal));
    let listed = gathered.unread.iter().map(|(id, at)| (id, *at));
    let left = gathered
        .left_out
        .iter()
        .map(|(own_id, ordinal, _)| (own_id, *ordinal));
    for (own_id, ordinal) in landed.chain(listed).chain(left) {
        let at = first.entry(item_id(source, own_id)).or_insert(ordinal);
        *at = (*at).min(ordinal);
    }
    first
}

/// `import.plan`: the dry run. It gathers as a run does and writes nothing; a filler's items are listed, not read.
pub(crate) fn plan(act: &Act, args: Run) -> Result<Answer, Refusal> {
    let (place, source) = attached(act, args.source)?;
    let act = &act.at(place);
    let ledger = act.ledger(args.source);
    let (gathered, unchanged, _) = match sourced(act, &source, &args, &ledger, false)? {
        Ok(sourced) => sourced,
        Err(held) => return Ok(Answer::waiting_on(held)),
    };
    let mut counts = Counts {
        known: unchanged.len() as u32,
        ..Counts::default()
    };
    let mut seen: BTreeSet<Id> = unchanged.into_iter().collect();
    let first = first_given(args.source, &gathered);
    let left = |(own_id, ordinal, why): &(String, u32, LeftOutWhy)| {
        let item = item_id(args.source, own_id);
        LeftOut {
            item,
            ordinal: *ordinal,
            why: if first.get(&item) == Some(ordinal) {
                *why
            } else {
                LeftOutWhy::Twice
            },
        }
    };
    let mut left_out: Vec<LeftOut> = gathered.left_out.iter().map(left).collect();
    seen.extend(left_out.iter().map(|left| left.item));
    let hashed = gathered.items.iter().map(|given| {
        (
            item_id(args.source, &given.own_id),
            given.ordinal,
            Some((ContentHash::of(given.text.as_bytes()), whole_of(given))),
        )
    });
    let listed = gathered
        .unread
        .iter()
        .map(|(own_id, ordinal)| (item_id(args.source, own_id), *ordinal, None));
    for (item, ordinal, hash) in hashed.chain(listed) {
        if first.get(&item) != Some(&ordinal) {
            left_out.push(LeftOut {
                item,
                ordinal,
                why: LeftOutWhy::Twice,
            });
            continue;
        }
        seen.insert(item);
        match ledger.get(&item).map(|row| (row, act.landed(row.document))) {
            None => counts.landed += 1,
            // Its document was erased here: it does not land again.
            Some((_, None)) => counts.known += 1,
            Some((_, Some(landed)))
                if !hash.is_some_and(|(text, whole)| same(&landed, text, whole)) =>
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
    counts.retracted = missing(act, &source, gathered.complete, &ledger, &seen).count() as u32;
    counts.left_out = left_out.len() as u32;
    counts.seen = seen.len() as u32;
    super::done(
        &Planned {
            counts,
            left_out,
            complete: gathered.complete,
        },
        Batch::new(),
    )
}

/// `import.run` from raw wire input (accepting the Gate-delivered span custody envelope).
pub(crate) fn run_from_input(act: &Act, input: &[u8]) -> Result<Answer, Refusal> {
    let (args, evidence) = super::session::decode_run_input(act, input)?;
    run_with_evidence(act, args, evidence.as_ref())
}

/// `import.run`.
#[cfg(test)]
pub(crate) fn run(act: &Act, args: Run) -> Result<Answer, Refusal> {
    run_with_evidence(act, args, None)
}

fn run_with_evidence(
    act: &Act,
    args: Run,
    evidence: Option<&super::session::RunUploadEvidence>,
) -> Result<Answer, Refusal> {
    Ok(match run_at(act, args, evidence)? {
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
) -> Result<Result<(Ran, Batch), HeldAct>, Refusal> {
    let cx = act.cx;
    let (place, source) = attached(act, args.source)?;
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
    let (mut gathered, unchanged, upload) = match sourced(act, &source, &args, &ledger, true)? {
        Ok(sourced) => sourced,
        Err(held) => return Ok(Err(held)),
    };
    // Route shipped agent histories through the same rich adapters and Talk's keeper when installed;
    // keep legacy document-only behavior when running as an isolated pack without Talk.
    let mut keeper_landed_added: Option<u64> = None;
    // One shipped upload can land at most one session. A known session is not this batch's to undo.
    let mut keeper_session = None;
    if let (Adapter::Shipped(format), Some(handed)) = (&source.adapter, args.upload)
        && matches!(
            format,
            Format::ClaudeCodeLog
                | Format::CodexRollout
                | Format::HookTranscript
                | Format::AntigravityLog
        )
    {
        let (_, raw_bytes) = act.upload_bytes(handed)?;
        let span_evidence = evidence.filter(|ev| ev.upload == handed);
        match super::session::ingest_from_run(
            act,
            *format,
            &raw_bytes,
            args.file_stem.as_deref(),
            span_evidence,
        )? {
            super::session::RunKeeperOutcome::Landed(ingested, session_batch) => {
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
            super::session::RunKeeperOutcome::KeeperAbsent => {}
            super::session::RunKeeperOutcome::Held(held) => return Ok(Err(held)),
        }
    }
    // The run takes the upload only when everything in it landed: its bytes then stay as the originals of the
    // documents. When an item was left out, the read was not complete or the decoder counted bytes it did not
    // land (a tool call's arguments, a result, an attachment), the file handed in is the last copy of those
    // bytes: it is kept, the answer says so, and its importer's discard (which declares the loss) destroys it.
    let not_landed = gathered.not_landed;
    let holds_unlanded = keeper_landed_added.is_none()
        && (!gathered.left_out.is_empty()
            || !gathered.complete
            || not_landed.tool_calls + not_landed.tool_results + not_landed.other > 0);
    // The documents whose words the upload holds, and whether it holds an item whose document an erase took.
    let (mut held, mut holds_erased) = (BTreeSet::new(), false);
    let tools_land = act.tools_land();

    let writer = act.writer();
    let mut counts = Counts {
        known: unchanged.len() as u32,
        ..Counts::default()
    };
    let mut grown = 0u32;
    let mut seen: BTreeSet<Id> = unchanged.into_iter().collect();
    let mut left_out: Vec<LeftOut> = Vec::new();
    // Of two entries under one id the first given stands, whatever the second is.
    let first = first_given(args.source, &gathered);
    // An item left out was still given by the source: it is seen, so a rescan leaves what it became alone.
    for (own_id, ordinal, why) in &gathered.left_out {
        let item = item_id(args.source, own_id);
        seen.insert(item);
        left_out.push(LeftOut {
            item,
            ordinal: *ordinal,
            why: if first.get(&item) == Some(ordinal) {
                *why
            } else {
                LeftOutWhy::Twice
            },
        });
    }
    for given in &gathered.items {
        let item = item_id(args.source, &given.own_id);
        if first.get(&item) != Some(&given.ordinal) {
            left_out.push(LeftOut {
                item,
                ordinal: given.ordinal,
                why: LeftOutWhy::Twice,
            });
            continue;
        }
        seen.insert(item);
        let (hash, whole) = (ContentHash::of(given.text.as_bytes()), whole_of(given));
        let read = ledger.get(&item);
        let earlier = read.map(|row| (row, act.landed(row.document)));
        let row =
            match earlier {
                // Its document was erased (or deleted) here: nothing stands of its words, and the item does not land
                // again from this source, with the same words or with new ones.
                Some((_, None)) => {
                    counts.known += 1;
                    holds_erased = true;
                    continue;
                }
                // Known: the same words stand. A filler's new listed hash for them is kept, so the next list knows it.
                Some((row, Some(landed)))
                    if same(&landed, hash, whole) && row.state == ItemState::Landed =>
                {
                    counts.known += 1;
                    held.insert(row.document);
                    // The models a source states now (a history landed before the side list was) are kept beside the
                    // document: its version and its bytes stay.
                    if let Some(restated) = restated(act, item, row.document, &landed, given)? {
                        batch = batch.put(restated);
                    }
                    continue;
                }
                // The same words, archived by a retraction or an undo: back from the archive, never a second row.
                Some((row, Some(landed))) if same(&landed, hash, whole) => match act
                    .core
                    .memory()
                    .restore(act.view, &writer, &document_key(row.document))
                {
                    Ok(restored) => {
                        batch = batch.and(restored);
                        if let Some(restated) = restated(act, item, row.document, &landed, given)? {
                            batch = batch.put(restated);
                        }
                        counts.landed += 1;
                        held.insert(row.document);
                        ItemRow {
                            document: row.document,
                            state: ItemState::Landed,
                            batch: batch_id,
                            before: None,
                            older: row.chain(),
                            grew: false,
                        }
                    }
                    Err(_) => {
                        counts.known += 1;
                        holds_erased = true;
                        continue;
                    }
                },
                // New, or changed: a new document. A key an erase closed is passed over.
                _ => {
                    // The source went back to words an earlier version of this item has, and that version is still
                    // stored (old `ingest/history/ledger.rs`: every still-stored revision's hash is checked, not the
                    // current one alone): it comes back from the archive, and no further document lands. A version an
                    // erase took left no hash, so it is never found here.
                    let same_words = |earlier: &Earlier| {
                        act.landed(earlier.document)
                            .is_some_and(|landed| same(&landed, hash, whole))
                    };
                    let again = read.and_then(|row| {
                        row.chain()
                            .into_iter()
                            .rev()
                            .find(|earlier| earlier.document != row.document && same_words(earlier))
                    });
                    let back = again.and_then(|earlier| {
                        Some((
                            earlier.document,
                            act.core
                                .memory()
                                .restore(act.view, &writer, &document_key(earlier.document))
                                .ok()?,
                        ))
                    });
                    // A version brought back states the models the source states now, as one that stood does.
                    let back = match back {
                        Some((document, put)) => match act
                            .landed(document)
                            .map(|landed| restated(act, item, document, &landed, given))
                            .transpose()?
                            .flatten()
                        {
                            Some(restated) => Some((document, put.put(restated))),
                            None => Some((document, put)),
                        },
                        None => None,
                    };
                    // Turns that only grew: the one document is put again with them, one version more.
                    let grow = if back.is_none() {
                        earlier.as_ref().and_then(|(row, landed)| {
                            grows(act, item, row, landed.as_ref()?, given)
                        })
                    } else {
                        None
                    };
                    let grew = grow.is_some();
                    let (origin, mut versions) = grow.unwrap_or_else(|| (batch_id, Vec::new()));
                    versions.extend(first_version(batch_id, given)?);
                    let (document, put) = match back {
                        Some(back) => back,
                        // A found tool call lands as a row only under `import.tools.land`; off, it is counted alone.
                        None => match put_document(
                            act,
                            args.source,
                            item,
                            origin,
                            given,
                            gathered
                                .found_calls
                                .get(&given.own_id)
                                .filter(|_| tools_land)
                                .map_or(&[][..], Vec::as_slice),
                            versions,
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
                    held.insert(document);
                    let older = read.map(|row| row.chain()).unwrap_or_default();
                    let mut before = None;
                    match earlier {
                        None => counts.landed += 1,
                        // Grown: the undo of this batch cuts the one document back to the version before.
                        Some((row, _)) if grew => {
                            counts.superseded += 1;
                            grown += 1;
                            before = Some(row.earlier());
                        }
                        Some((row, landed)) => {
                            counts.superseded += 1;
                            // Changed content supersedes: the old version is archived, unless a person edited it since it
                            // landed (its words are no longer the words landed): then the edit stands and the source's
                            // change is a version beside it.
                            // A version its owner archived himself is left as he left it.
                            if row.state == ItemState::Landed && act.stands(row.document) {
                                let edited = act
                                    .core
                                    .memory()
                                    .read_document(act.view, EntityId(row.document))
                                    .is_some_and(|text| {
                                        Some(ContentHash::of(text.as_bytes()))
                                            != landed.map(|landed| landed.hash)
                                    });
                                if !edited
                                    && let Ok(archived) = act.core.memory().archive(
                                        act.view,
                                        &writer,
                                        &document_key(row.document),
                                    )
                                {
                                    batch = batch.and(archived);
                                    before = Some(row.earlier());
                                }
                            }
                        }
                    }
                    ItemRow {
                        document,
                        state: ItemState::Landed,
                        batch: batch_id,
                        before,
                        older,
                        grew,
                    }
                }
            };
        batch = act.put_item(batch, args.source, item, read, &row)?;
    }
    // Missing retracts, and only after a complete read of a source that stays attached: archived, never erased.
    {
        for (item, row) in missing(act, &source, gathered.complete, &ledger, &seen) {
            if let Ok(archived) =
                act.core
                    .memory()
                    .archive(act.view, &writer, &document_key(row.document))
            {
                batch = batch.and(archived);
                counts.retracted += 1;
                // The retraction remembers the batch that had landed the row: its undo gives the row back to that batch.
                let retracted = ItemRow {
                    document: row.document,
                    state: ItemState::Retracted,
                    batch: batch_id,
                    before: Some(row.earlier()),
                    older: row.chain(),
                    grew: false,
                };
                batch = act.put_item(batch, args.source, *item, Some(row), &retracted)?;
            }
        }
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
    counts.left_out = left_out.len() as u32;
    counts.seen = seen.len() as u32;
    // The upload, last: taken, or kept under the first rule (an erase leaves nothing). Way (2), for a format whose
    // landed and left-out parts are woven together: a kept file holds the words of the documents landed from it,
    // so its row is WRITTEN FROM each of them (and from those an earlier run
    // landed from it): the erase of any takes the file in that commit. Where it holds an item erased here, or the
    // core does not take one of the documents as its source, no kept row may hold those words: the run is refused
    // and writes nothing, unless its caller said that the file may be taken with the bytes that did not land
    // (`Run::lose_unlanded`); the answer then says that loss.
    let (mut upload_kept, mut upload_erased_with, mut upload_lost) = (false, 0u32, false);
    // Way (1), for a format whose entries stand apart: the kept file is REPLACED by an archive of the entries no
    // item came from. The bytes of what landed are not kept a second time, so it is written from no document (from
    // its source alone) and no erase of one reaches it; an item erased here is not in it either.
    // A Slack export's items are read from several entries each (`Gathered::read_from`): the entries only given
    // items were read from leave the file; `users.json` and a list a left-out conversation needs stay.
    let cut = match (&source.adapter, args.upload) {
        (Adapter::Shipped(format), Some(handed))
            if holds_unlanded && adapters::cut_by_entry(*format) =>
        {
            adapters::entries_read(&gathered).map(|read| (handed, read))
        }
        _ => None,
    };
    if let (Some((handed, given)), Some(key)) = (cut.as_ref(), upload.as_ref()) {
        let (_, bytes) = act.upload_bytes(*handed)?;
        let left = adapters::left_out_archive(&bytes, given)?;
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
    batch = batch.put(act.row(RowKey::by_id(kinds::BATCH, batch_id), kinds::BATCH, &stated)?);
    Ok(Ok((
        Ran {
            batch: batch_id,
            source: args.source,
            counts,
            left_out,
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
        let mut older = row.older.clone();
        let next = match row.state {
            // The batch grew the one document (the row says so): it goes back to the version before, as the row of the
            // batch before. A document a person changed since is left as he left it, and the answer names it.
            ItemState::Landed if row.grew && row.before.is_some() => {
                let Some(put) = shrink(act, stated.source, item, row.document)? else {
                    kept_edited.push(row.document);
                    continue;
                };
                batch = batch.and(put);
                let before = row.before.clone().expect("checked above");
                ItemRow {
                    document: row.document,
                    state: ItemState::Landed,
                    batch: before.batch,
                    before: older.pop(),
                    older,
                    grew: before.grew,
                }
            }
            ItemState::Landed => {
                if let Ok(moved) = act.core.memory().archive(act.view, &writer, &document) {
                    batch = batch.and(moved);
                    archived += 1;
                }
                // The version it superseded comes back, unless an erase took that one or the batch that landed it
                // was undone too. The row is then that batch's again, with what stood before it.
                let landed_by = |before: &&Earlier| {
                    act.own::<BatchRow>(&RowKey::by_id(kinds::BATCH, before.batch))
                        .is_some_and(|earlier| earlier.state == BatchState::Landed)
                };
                let earlier = row
                    .before
                    .as_ref()
                    .filter(|before| act.landed(before.document).is_some())
                    .filter(landed_by);
                match earlier.map(|before| {
                    (
                        before,
                        act.core.memory().restore(
                            act.view,
                            &writer,
                            &document_key(before.document),
                        ),
                    )
                }) {
                    Some((before, Ok(restored))) => {
                        batch = batch.and(restored);
                        ItemRow {
                            document: before.document,
                            state: ItemState::Landed,
                            batch: before.batch,
                            before: older.pop(),
                            older,
                            grew: before.grew,
                        }
                    }
                    _ => ItemRow {
                        state: ItemState::Retracted,
                        before: None,
                        grew: false,
                        ..row.row.clone()
                    },
                }
            }
            // The batch retracted it: it comes back, as the row of the batch that had landed it, so that the undo
            // of that batch finds it.
            ItemState::Retracted => match act.core.memory().restore(act.view, &writer, &document) {
                Ok(restored) => {
                    batch = batch.and(restored);
                    let landed_by = row
                        .before
                        .clone()
                        .filter(|before| before.document == row.document);
                    ItemRow {
                        document: row.document,
                        state: ItemState::Landed,
                        batch: landed_by.as_ref().map_or(row.batch, |before| before.batch),
                        before: older.pop(),
                        older,
                        grew: landed_by.is_some_and(|before| before.grew),
                    }
                }
                Err(_) => continue,
            },
            // Never the state of a stored row: a read says it of an item under an earlier batch of its.
            ItemState::Superseded => continue,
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
    use crate::body::item_key;
    use crate::declaration::declaration;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::memory::{
        EntityBody, Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
    };
    use core_pack_api::rows::store::{BlobHash, ByteRange, Draft, KindDecl, Row, View, Want};
    use core_pack_api::{BoundEnvelope, CoreCalls, InnerCall, SettingsInForce};
    use proofs_host::models::{Rows, call_of_a_person, id, stamp};
    use std::borrow::Cow;
    use std::cell::RefCell;

    struct RunHarness {
        blob: Vec<u8>,
        document_text: Option<String>,
        archive_fails: bool,
        rewritten: RefCell<Vec<Option<String>>>,
    }

    impl MemoryCalls for RunHarness {
        fn put_record(
            &self,
            _view: &dyn View,
            _kind: &KindDecl,
            _cx: &WriteContext,
            _new: NewRecord,
        ) -> Result<(RecordId, Batch), Refusal> {
            unreachable!("not used by run/undo regression tests")
        }

        fn archive(
            &self,
            _view: &dyn View,
            _cx: &WriteContext,
            key: &RowKey,
        ) -> Result<Batch, Refusal> {
            if self.archive_fails {
                Err(Refusal::new(
                    Name::new("memory.not_shown"),
                    "archive refused",
                ))
            } else {
                Ok(Batch::new().owe(Name::new("test.archived"), key.key.clone()))
            }
        }

        fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
            view.get(key)
        }

        fn read_rows(
            &self,
            _view: &dyn View,
            _table: &Name,
            _filter: &Filter,
            _limit: usize,
        ) -> Vec<Seen> {
            Vec::new()
        }

        fn plain_search(&self, _view: &dyn View, _query: &Query) -> Vec<Found> {
            Vec::new()
        }

        fn read_document(&self, _view: &dyn View, _entity: EntityId) -> Option<String> {
            self.document_text.clone()
        }

        fn put_entity(
            &self,
            _view: &dyn View,
            kind: &KindDecl,
            _cx: &WriteContext,
            new: NewEntity,
        ) -> Result<(EntityId, Batch), Refusal> {
            self.rewritten.borrow_mut().push(new.document);
            Ok((entity_id(&kind.name, &new.origin), Batch::new()))
        }
    }

    impl CoreCalls for RunHarness {
        fn call_verb(&self, _verb: &Name, _input: &[u8]) -> InnerCall {
            unreachable!("not used by run/undo regression tests")
        }

        fn call_port(
            &self,
            call: &PortCall,
            _request: &[u8],
            _bound: Option<&BoundEnvelope>,
        ) -> PortAnswer {
            assert_eq!(call.operation, port::LIST);
            PortAnswer::Answered(encode(&Listed {
                items: Vec::new(),
                next: None,
                complete: true,
            }))
        }

        fn fill_outcome(&self, _call: &PortCall) -> Option<PortAnswer> {
            None
        }

        fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
            Ok(BlobHash::of(bytes))
        }

        fn read_blob(
            &self,
            _view: &dyn View,
            _row: &RowKey,
            _hash: &BlobHash,
            _range: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            Ok(self.blob.clone())
        }

        fn memory(&self) -> &dyn MemoryCalls {
            self
        }
    }

    fn put_form<T: serde::Serialize>(
        rows: &mut Rows,
        key: RowKey,
        kind: Name,
        place: Place,
        value: &T,
    ) {
        let draft = Draft::in_form(key.clone(), kind, place, value).expect("form encodes");
        rows.0.insert(
            key,
            Row::new(draft.kind, draft.place, stamp("row"), draft.body),
        );
    }

    fn sample_turns(count: usize) -> Vec<StoredTurn<'static>> {
        (0..count)
            .map(|n| StoredTurn {
                speaker: Cow::Borrowed(if n % 2 == 0 { "user" } else { "assistant" }),
                at_ms: Some(1_000 + n as i64),
                text: Cow::Owned(format!("turn {n}")),
            })
            .collect()
    }

    #[test]
    fn dry_run_duplicate_listed_item_reports_actual_source_ordinal() {
        use crate::forms::ItemListed;
        use proofs_host::models::BodyAlone;

        let place = Place::whole_world(id("world"));
        let cx = call_of_a_person(place, 10, SettingsInForce::new());
        let source = id("source");
        let filler = SourceRow {
            adapter: Adapter::Filler(Name::new("stand-in-filler")),
            standing: true,
            state: SourceState::Attached,
            by: cx.actor.id,
            names_its_readers: false,
        };
        let mut rows = Rows::default();
        put_form(&mut rows, source_key(source), kinds::SOURCE, place, &filler);
        let list = PortAnswer::Answered(encode(&Listed {
            items: ["chart", "tide", "tide"]
                .map(|id| ItemListed {
                    id: id.into(),
                    hash: [0; 32],
                })
                .into(),
            next: None,
            complete: true,
        }));
        let body = crate::body();
        let core = BodyAlone::new(&body, cx, rows, [list.clone(), list]);
        let act = Act {
            decl: &declaration(),
            cx: &core.cx,
            view: &core.rows,
            core: &core,
            place,
        };
        let args = Run {
            source,
            upload: None,
            file_stem: None,
            lose_unlanded: false,
        };
        // The dry run must distinguish the unread first listing from the later one it leaves out.
        let (gathered, _, _) = sourced(&act, &filler, &args, &BTreeMap::new(), false)
            .expect("listed")
            .expect("not held");
        let item = item_id(source, "tide");
        assert_eq!(first_given(source, &gathered)[&item], 1);
        let answer = plan(&act, args).expect("planned");
        let planned: Planned = postcard::from_bytes(&answer.output).expect("plan decodes");
        assert_eq!(
            planned.left_out,
            [LeftOut {
                item,
                ordinal: 2,
                why: LeftOutWhy::Twice,
            }]
        );
    }

    #[test]
    fn undo_refuses_corrupt_or_short_stored_original_turns() {
        let decl = declaration();
        let place = Place::whole_world(id("world"));
        let cx = call_of_a_person(place, 10, SettingsInForce::new());
        let source = id("source");
        let batch_one = id("batch-1");
        let batch_two = id("batch-2");
        let item = item_id(source, "session-1");
        let document = entity_id(&kinds::DOCUMENT, &origin_of(item, batch_one)).0;
        let doc_text = "grown document text".to_owned();

        let make_rows = |blob: &[u8]| -> Rows {
            let mut rows = Rows::default();
            put_form(
                &mut rows,
                RowKey::by_id(kinds::BATCH, batch_two),
                kinds::BATCH,
                place,
                &BatchRow {
                    source,
                    by: cx.actor.id,
                    at: cx.at,
                    counts: Counts::default(),
                    complete: true,
                    state: BatchState::Landed,
                    keeper_sessions: Vec::new(),
                },
            );
            put_form(
                &mut rows,
                item_key(source, item),
                kinds::ITEM,
                place,
                &ItemRow {
                    document,
                    state: ItemState::Landed,
                    batch: batch_two,
                    before: Some(Earlier {
                        document,
                        batch: batch_one,
                        grew: false,
                    }),
                    older: Vec::new(),
                    grew: true,
                },
            );
            put_form(
                &mut rows,
                landed_key(document),
                kinds::LANDED,
                place,
                &LandedRow {
                    hash: ContentHash::of(doc_text.as_bytes()),
                    listed: None,
                    whole: None,
                    models: Vec::new(),
                    versions: vec![
                        VersionRow {
                            batch: batch_one,
                            turns: 2,
                        },
                        VersionRow {
                            batch: batch_two,
                            turns: 3,
                        },
                    ],
                },
            );
            let mut entity = EntityBody::new(kinds::DOCUMENT, "Live session");
            entity
                .fields
                .insert(FIELD_FORM.to_owned(), FORM_TURNS.to_owned());
            entity.fields.insert(
                FIELD_ORIGINAL.to_owned(),
                hex::encode(&BlobHash::of(blob).0),
            );
            entity
                .fields
                .insert(FIELD_ORIGINAL_LEN.to_owned(), blob.len().to_string());
            entity
                .fields
                .insert(FIELD_ITEM.to_owned(), hex::encode(&item.to_stored()));
            rows.0.insert(
                document_key(document),
                Row::new(
                    kinds::DOCUMENT,
                    place,
                    stamp("doc"),
                    postcard::to_allocvec(&entity).expect("entity encodes"),
                ),
            );
            rows
        };

        // 1. Corrupt postcard bytes must refuse undo instead of rewriting with empty turns.
        let corrupt_blob = vec![0xff, 0xff, 0xff];
        let rows = make_rows(&corrupt_blob);
        let core = RunHarness {
            blob: corrupt_blob,
            document_text: Some(doc_text.clone()),
            archive_fails: false,
            rewritten: RefCell::new(Vec::new()),
        };
        let act = Act {
            decl: &decl,
            cx: &cx,
            view: &rows,
            core: &core,
            place,
        };
        let err = undo(&act, BatchNamed { batch: batch_two })
            .expect_err("corrupt stored turns must refuse undo");
        assert_eq!(err.word, words::NO_SUCH_DOCUMENT);
        assert!(core.rewritten.borrow().is_empty());

        // 2. Valid postcard with fewer turns than `before.turns` (1 < 2) must refuse undo.
        let short_blob = postcard::to_allocvec(&sample_turns(1)).expect("short turns encode");
        let rows = make_rows(&short_blob);
        let core = RunHarness {
            blob: short_blob,
            document_text: Some(doc_text.clone()),
            archive_fails: false,
            rewritten: RefCell::new(Vec::new()),
        };
        let act = Act {
            decl: &decl,
            cx: &cx,
            view: &rows,
            core: &core,
            place,
        };
        let err = undo(&act, BatchNamed { batch: batch_two })
            .expect_err("short stored turns must refuse undo");
        assert_eq!(err.word, words::NO_SUCH_DOCUMENT);
        assert!(core.rewritten.borrow().is_empty());

        // 3. Valid stored turns with enough turns (>= 2) succeeds and cuts back to the first 2 turns.
        let full_blob = postcard::to_allocvec(&sample_turns(3)).expect("full turns encode");
        let rows = make_rows(&full_blob);
        let core = RunHarness {
            blob: full_blob,
            document_text: Some(doc_text),
            archive_fails: false,
            rewritten: RefCell::new(Vec::new()),
        };
        let act = Act {
            decl: &decl,
            cx: &cx,
            view: &rows,
            core: &core,
            place,
        };
        undo(&act, BatchNamed { batch: batch_two })
            .expect("valid stored turns with at least before.turns succeeds");
        let rewritten = core.rewritten.borrow();
        let text = rewritten
            .first()
            .and_then(Option::as_deref)
            .expect("rewritten document text");
        assert!(text.contains("turn 0"));
        assert!(text.contains("turn 1"));
        assert!(!text.contains("turn 2"));
    }

    #[test]
    fn retract_does_not_mark_item_retracted_when_memory_archive_fails() {
        let decl = declaration();
        let place = Place::whole_world(id("world"));
        let cx = call_of_a_person(place, 20, SettingsInForce::new());
        let source = id("standing-source");
        let batch_one = id("batch-1");
        let item = item_id(source, "note-1");
        let document = entity_id(&kinds::DOCUMENT, &origin_of(item, batch_one)).0;
        let item_row_key = item_key(source, item);

        let mut rows = Rows::default();
        put_form(
            &mut rows,
            source_key(source),
            kinds::SOURCE,
            place,
            &SourceRow {
                adapter: Adapter::Filler(Name::new("stand-in-filler")),
                standing: true,
                state: SourceState::Attached,
                by: cx.actor.id,
                names_its_readers: false,
            },
        );
        put_form(
            &mut rows,
            item_row_key.clone(),
            kinds::ITEM,
            place,
            &ItemRow {
                document,
                state: ItemState::Landed,
                batch: batch_one,
                before: None,
                older: Vec::new(),
                grew: false,
            },
        );
        let entity = EntityBody::new(kinds::DOCUMENT, "Standing note");
        rows.0.insert(
            document_key(document),
            Row::new(
                kinds::DOCUMENT,
                place,
                stamp("doc"),
                postcard::to_allocvec(&entity).expect("entity encodes"),
            ),
        );

        let args = Run {
            source,
            upload: None,
            file_stem: None,
            lose_unlanded: false,
        };

        // 1. When memory.archive returns Err, do not increment retracted or mark the item Retracted.
        let failing_core = RunHarness {
            blob: Vec::new(),
            document_text: None,
            archive_fails: true,
            rewritten: RefCell::new(Vec::new()),
        };
        let failing_act = Act {
            decl: &decl,
            cx: &cx,
            view: &rows,
            core: &failing_core,
            place,
        };
        let failed_answer = run(&failing_act, args.clone()).expect("run completes cleanly");
        let failed_ran: Ran =
            postcard::from_bytes(&failed_answer.output).expect("ran answer decodes");
        assert_eq!(failed_ran.counts.retracted, 0);
        assert_eq!(failed_answer.ends_in, Some(receipts::KNOWN));
        assert!(
            !failed_answer.batch.wants.iter().any(|want| matches!(
                want,
                Want::Put(draft) if draft.key == item_row_key
            )),
            "ledger item must remain untouched in ItemState::Landed when archive fails"
        );
        assert!(
            !failed_answer.batch.wants.iter().any(|want| matches!(
                want,
                Want::Owe { work, .. } if work.as_str() == "test.archived"
            )),
            "no archive step should be merged when archive fails"
        );

        // 2. Because the ledger stayed Landed, a retry once archive succeeds retracts the item.
        let ok_core = RunHarness {
            blob: Vec::new(),
            document_text: None,
            archive_fails: false,
            rewritten: RefCell::new(Vec::new()),
        };
        let ok_act = Act {
            decl: &decl,
            cx: &cx,
            view: &rows,
            core: &ok_core,
            place,
        };
        let ok_answer = run(&ok_act, args).expect("retry run succeeds");
        let ok_ran: Ran = postcard::from_bytes(&ok_answer.output).expect("ran answer decodes");
        assert_eq!(ok_ran.counts.retracted, 1);
        assert_eq!(ok_answer.ends_in, Some(receipts::LANDED));
        assert!(
            ok_answer.batch.wants.iter().any(|want| matches!(
                want,
                Want::Owe { work, .. } if work.as_str() == "test.archived"
            )),
            "archive step must be merged on retry"
        );
        let retracted_draft = ok_answer
            .batch
            .wants
            .iter()
            .find_map(|want| match want {
                Want::Put(draft) if draft.key == item_row_key => Some(draft),
                _ => None,
            })
            .expect("item ledger row updated to Retracted on retry");
        let retracted_row: ItemRow = Row::new(
            retracted_draft.kind.clone(),
            retracted_draft.place,
            stamp("applied"),
            retracted_draft.body.clone(),
        )
        .read_in_form()
        .expect("retracted item row decodes");
        assert_eq!(retracted_row.state, ItemState::Retracted);
    }
}
