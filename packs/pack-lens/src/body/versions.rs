//! A version as a frozen tree: `lens.check`, `lens.propose`, `lens.withdraw`, `lens.list`, `lens.slots`, `lens.export`.
//! A version is an entity of Memory's whose document is the JSON text of its [`LensFile`]; it is never changed.

use super::{LensBody, done, no_such, source, writer};
use crate::file::{self, CheckedFile};
use crate::forms::{
    ExportArgs, Exported, LensFile, ListArgs, Listed, ListedSlot, ListedSlots, ListedVersion,
    Proposed, Slot, SlotsArgs, VersionArgs, Withdrawn,
};
use crate::wire::generated_ui::{LensLoadAction, LensVersionStamp, lens_load_action};
use crate::{PURPOSE_FINGERPRINT, keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, NewEntity, Source, TABLE_ENTITY};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, BlobHash, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The named facts of a version's entity: its slot and its fingerprint, so that a list reads no document.
const FIELD_PACK: &str = "slot.pack";
const FIELD_VIEW: &str = "slot.view";
const FIELD_FINGERPRINT: &str = "fingerprint";

pub(super) fn of_slot(entity: &EntityBody, slot: &Slot) -> bool {
    entity.fields.get(FIELD_PACK).map(String::as_str) == Some(slot.pack.as_str()) && entity.fields.get(FIELD_VIEW) == Some(&slot.view)
}

pub(super) fn slot_of(entity: &EntityBody) -> Option<Slot> {
    Some(Slot {
        pack: Name::parse(entity.fields.get(FIELD_PACK)?).ok()?,
        view: entity.fields.get(FIELD_VIEW)?.clone(),
    })
}

/// Groups standing `(slot, when, version)` rows by slot keeping each slot's newest standing
/// version (newest `when`, tie-broken by smallest stored id, matching `lens.list`), orders the
/// slots newest first by the same rule, and returns the page of at most `count` slots after `after`.
pub(crate) fn page_slots(
    standing: impl IntoIterator<Item = (Slot, u64, Id)>,
    after: Option<Id>,
    count: usize,
) -> ListedSlots {
    let mut by_slot: BTreeMap<Slot, (u64, Id)> = BTreeMap::new();
    for (slot, when, version) in standing {
        by_slot
            .entry(slot)
            .and_modify(|cur| {
                let newer = when > cur.0
                    || (when == cur.0 && version.to_stored() < cur.1.to_stored());
                if newer {
                    *cur = (when, version);
                }
            })
            .or_insert((when, version));
    }
    let mut slots: Vec<(u64, ListedSlot)> = by_slot
        .into_iter()
        .map(|(slot, (when, version))| {
            (when, ListedSlot { pack: slot.pack, view: slot.view, version })
        })
        .collect();
    // Newest standing version first; two of one moment by their version id.
    slots.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(a.1.version.to_stored().cmp(&b.1.version.to_stored()))
    });
    let from = match after {
        Some(after) => slots
            .iter()
            .position(|(_, slot)| slot.version == after)
            .map_or(slots.len(), |at| at + 1),
        None => 0,
    };
    let more = slots.len() > from.saturating_add(count);
    let page = slots.into_iter().skip(from).take(count).map(|(_, slot)| slot).collect();
    ListedSlots { slots: page, more }
}

/// The fingerprint a version's entity names, read back from the core's own hex text of an id (`Id::to_hex`).
fn fingerprint_of(entity: &EntityBody) -> Option<Id> {
    Id::from_stored(&core_pack_api::base::hex::decode_vec(entity.fields.get(FIELD_FINGERPRINT)?)?)
}

impl LensBody {
    /// The check every door of a file goes through, with the Settings in force.
    pub(super) fn checked(&self, cx: &ActContext, file: &LensFile) -> Result<CheckedFile, Refusal> {
        file::check(file, &self.bounds(cx), self.refuses_addresses(cx))
    }

    pub(super) fn check(&self, cx: &ActContext, file: LensFile) -> Result<Answer, Refusal> {
        done(&self.checked(cx, &file)?.answer()?, Batch::new())
    }

    /// The frozen file of a version and its content digest, as this act's view shows it: none for a version
    /// that is not there, is not a lens, is outside the place of the call, or whose document the reader is not shown.
    pub(super) fn file_of_cached(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        version: Id,
    ) -> Option<(Arc<LensFile>, BlobHash)> {
        // Through Memory's own read: a version that is archived, deleted or being erased is not there.
        let row = core
            .memory()
            .read_row(view, &RowKey::by_id(TABLE_ENTITY, version))
            .filter(|row| row.kind == kinds::LENS && row.place.is_inside(&cx.place))?;
        row.read::<EntityBody>()?;
        let doc = core.memory().read_document(view, EntityId(version))?;
        let hash = BlobHash::of(doc.as_bytes());
        if let Some(cached) = self.cached_file(&hash) {
            return Some((cached, hash));
        }
        let parsed: LensFile = serde_json::from_str(&doc).ok()?;
        Some((self.cache_file(hash, parsed), hash))
    }

    pub(super) fn propose(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, file: LensFile) -> Result<Answer, Refusal> {
        let source = source(&writer(cx, core).writer);
        let (proposed, batch) = self.freeze(cx, view, core, file, source)?;
        done(&proposed, batch).map(|answer| answer.ending_in(words::PROPOSED))
    }

    /// Checks a file as every door of a file does and freezes it as a new version, its words labelled `source`.
    /// The version is a proposal: no slot draws it until the filler of `lens.live` names it.
    pub(super) fn freeze(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        file: LensFile,
        source: Source,
    ) -> Result<(Proposed, Batch), Refusal> {
        let checked = self.checked(cx, &file)?;
        // A new version targets the atom kit and the apps contract of this build; an older stamp is drawn where it
        // is already stored, and is not proposed anew.
        if lens_load_action(checked.lens.version_stamp(), LensVersionStamp::current()) != LensLoadAction::MountCurrent {
            return Err(Refusal::new(words::TREE_REFUSED, "a proposed tree must target this build's atom kit and apps contract"));
        }
        let fingerprint = checked.fingerprint;
        let text = serde_json::to_string(&file).expect("a lens file is plain data");
        // A version is one of its own by the act that proposed it: a repeat of the call is the same version, and
        // nothing of its content makes its id.
        let origin = [b"lens.version/".as_slice(), cx.act.as_bytes()].concat();
        let fields = [(FIELD_PACK, file.slot.pack.as_str().to_string()), (FIELD_VIEW, file.slot.view.clone()), (FIELD_FINGERPRINT, fingerprint.to_hex())];
        let new = NewEntity {
            origin,
            place: cx.place,
            label: format!("{}/{}", file.slot.pack, file.slot.view),
            fields: fields.into_iter().map(|(name, value)| (name.to_string(), value)).collect(),
            level: level::PRIVATE,
            document: Some(text),
            source,
            written_from: Vec::new(),
        };
        let (EntityId(version), batch) = core.memory().put_entity(view, self.kind(&kinds::LENS), &writer(cx, core), new)?;
        Ok((Proposed { version, fingerprint }, batch))
    }

    pub(super) fn withdraw(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: VersionArgs) -> Result<Answer, Refusal> {
        let key = RowKey::by_id(TABLE_ENTITY, args.version);
        let row = core.memory().read_row(view, &key).filter(|row| row.kind == kinds::LENS && row.place.is_inside(&cx.place)).ok_or_else(|| no_such("version"))?;
        // A version that is live for its slot is not withdrawn: the slot is moved first, by the pack that fills
        // `lens.live`. The slot is read from the ROW's own fields: a caller shown the row and not its document
        // is held to the same guard.
        let slot = row.read::<EntityBody>().as_ref().and_then(slot_of);
        if let Some(slot) = slot {
            match self.live_version(cx, core, &slot) {
                Ok(Some(live)) if live == args.version => return Err(Refusal::new(words::VERSION_LIVE, "the version is live for its slot: move the slot to another version first")),
                Err(held) => return Ok(Answer::waiting_on(held)),
                _ => {}
            }
        }
        done(&Withdrawn { version: args.version }, core.memory().archive(view, &writer(cx, core), &key)?).map(|answer| answer.ending_in(words::WITHDRAWN))
    }

    pub(super) fn list(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ListArgs) -> Result<Answer, Refusal> {
        let page = self.number(cx, &keys::LIST_PAGE_MAX);
        let count = args.count.map_or(page, |asked| (asked as usize).min(page));
        // What Memory shows of the kind at this place: a withdrawn version is archived and is not among them.
        let filter = Filter { kinds: vec![kinds::LENS], inside: Some(cx.place), ..Filter::default() };
        let mut versions: Vec<(u64, ListedVersion)> = core
            .memory()
            .read_rows(view, &TABLE_ENTITY, &filter, 0)
            .into_iter()
            .filter_map(|seen| {
                let entity = seen.row.read::<EntityBody>().filter(|entity| of_slot(entity, &args.slot))?;
                Some((seen.row.stamp.when.0, ListedVersion { version: Id::from_stored(&seen.key.key)?, fingerprint: fingerprint_of(&entity)? }))
            })
            .collect();
        // Newest first; two of one moment by their id, so the same rows give the same page.
        versions.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.version.to_stored().cmp(&b.1.version.to_stored())));
        let from = match args.after {
            Some(after) => versions.iter().position(|(_, v)| v.version == after).map_or(versions.len(), |at| at + 1),
            None => 0,
        };
        let more = versions.len() > from.saturating_add(count);
        done(&Listed { versions: versions.into_iter().skip(from).take(count).map(|(_, version)| version).collect(), more }, Batch::new())
    }

    pub(super) fn slots(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: SlotsArgs,
    ) -> Result<Answer, Refusal> {
        let page = self.number(cx, &keys::SLOTS_PAGE_MAX);
        let count = args.count.map_or(page, |asked| (asked as usize).min(page));
        // What Memory shows of the kind at this place: a withdrawn version is archived.
        let filter = Filter {
            kinds: vec![kinds::LENS],
            inside: Some(cx.place),
            ..Filter::default()
        };
        let rows = core.memory().read_rows(view, &TABLE_ENTITY, &filter, 0);
        let standing = rows.into_iter().filter_map(|seen| {
            let entity = seen.row.read::<EntityBody>()?;
            Some((slot_of(&entity)?, seen.row.stamp.when.0, Id::from_stored(&seen.key.key)?))
        });
        done(&page_slots(standing, args.after, count), Batch::new())
    }

    pub(super) fn export(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ExportArgs) -> Result<Answer, Refusal> {
        let row = core
            .memory()
            .read_row(view, &RowKey::by_id(TABLE_ENTITY, args.version))
            .filter(|row| row.kind == kinds::LENS && row.place.is_inside(&cx.place))
            .ok_or_else(|| no_such("version"))?;
        let fingerprint = row.read::<EntityBody>().as_ref().and_then(fingerprint_of).ok_or_else(|| no_such("version"))?;
        // A reader whose view is narrowed below the document gets the version's ids and no tree.
        // The prompt travels only when the caller says so; the hash is of the file as it leaves.
        let file = core
            .memory()
            .read_document(view, EntityId(args.version))
            .and_then(|doc| serde_json::from_str::<LensFile>(&doc).ok())
            .map(|file| {
                if args.with_intent {
                    file
                } else {
                    LensFile {
                        intent: String::new(),
                        ..file
                    }
                }
            });
        let file_hash = file.as_ref().map(|file| Id::of(PURPOSE_FINGERPRINT, &[b"file", &postcard::to_allocvec(file).expect("a lens file is plain data")]));
        done(&Exported { version: args.version, fingerprint, file, file_hash, proposer: Some(row.stamp.who) }, Batch::new())
    }
}
