//! Durable generation and symbol history in a separate key space of head_move.
//! A lease is a compare-and-put in the same batch, never a reservation left on refusal.
use super::{Act, draft, encode, entity_key, not_shown, stored};
use crate::forms::*;
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::document::DocumentId;
use core_pack_api::layout::DocumentCut;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::{Batch, BlobHash, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Binding {
    request: Id,
    entity: EntityId,
    file: Id,
    path: Vec<u8>,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Symbol {
    generation: Option<Id>,
    current: Option<Binding>,
}

#[derive(Serialize, Deserialize)]
struct Lease {
    key: Id,
    old: Symbol,
    next: Symbol,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Generation {
    digest: Id,
    pub answer: BundleSettledV1,
    leases: Vec<Lease>,
}

/// Do not duplicate document words. Native text reads at the cut, opaque bytes through
/// the blob bound to this row. History survives subsequent renames and replacements.
#[derive(Serialize, Deserialize)]
struct Revision {
    request_id: Id,
    change_id: Id,
    file_id: Id,
    entity: EntityId,
    path_bytes: Vec<u8>,
    previous_path_bytes: Option<Vec<u8>>,
    mode: FileMode,
    cut: DocumentCut,
    content: Content,
}

#[derive(Serialize, Deserialize)]
enum Content {
    Text,
    Blob(BlobHash, u64),
    Link(Vec<u8>),
    Removed,
}

fn key(prefix: &[u8], id: Id) -> RowKey {
    RowKey::new(kinds::HEAD_MOVE, [prefix, &id.to_stored()].concat())
}

fn digest(act: &Act, args: &StageBundleV1) -> Id {
    let scope = encode(&(act.cx.actor, act.cx.for_whom, act.cx.place));
    Id::of(Purpose::new("documents.request"), &[&scope, &encode(args)])
}

pub(super) fn load(act: &Act, request: Id) -> Result<Option<Generation>, Refusal> {
    act.view
        .get(&key(b"request/", request))
        .map(stored)
        .transpose()
}

pub(super) fn replay(act: &Act, args: &StageBundleV1) -> Result<Option<BundleSettledV1>, Refusal> {
    let Some(generation) = load(act, args.request_id)? else {
        return Ok(None);
    };
    if generation.digest != digest(act, args) {
        return Err(Refusal::new(
            words::INPUT_UNREADABLE,
            "request id already used for a different bundle",
        ));
    }
    for &(entity, place, _) in &generation.answer.pin.source_placements {
        if act.entity(entity)?.0 != place || act.text(DocumentId::head(entity), None).is_err() {
            return Err(not_shown());
        }
    }
    Ok(Some(generation.answer))
}

pub(super) fn policy(act: &Act, args: &StageBundleV1) -> Result<BundlePolicyOverride, Refusal> {
    let policy = args.policy.unwrap_or_default();
    let enabled = act.body.setting(act.cx, &keys::ALLOW_REPLACE);
    if policy.allow_replace && enabled.as_bool() != Some(true) {
        return Err(replace_disabled());
    }
    Ok(policy)
}

fn replace_disabled() -> Refusal {
    Refusal::new(
        words::REPLACE_DISABLED,
        "replacement requires explicit opt-in and the vault's bundle replacement Setting",
    )
}

fn stale() -> Refusal {
    Refusal::new(
        words::BASE_MOVED,
        "a native file or path no longer has its pinned identity",
    )
}

/// Symbols for paths and stable file ids are distinct. Acquire once, release all old names
/// before installing new ones (a swap is a legal pair of renames).
pub(super) struct Leases(BTreeMap<Id, Lease>);

impl Leases {
    pub fn acquire(
        act: &Act,
        args: &StageBundleV1,
        pin: &mut BundlePinV1,
    ) -> Result<Self, Refusal> {
        let place = encode(&act.cx.place);
        let path = |name: &[u8]| Id::of(Purpose::new("documents.path"), &[&place, name]);
        let file = |id: Id| Id::of(Purpose::new("documents.file"), &[&place, &id.to_stored()]);
        let mut leases = Self(BTreeMap::new());
        for entry in &args.entries {
            let old = entry
                .previous_path_bytes
                .as_ref()
                .unwrap_or(&entry.path_bytes);
            let current = leases.get(act, file(entry.file_id))?.old.current.clone();
            if let Some(binding) = current {
                if binding.entity != entry.entity || binding.path != *old {
                    return Err(stale());
                }
                let source = leases.get(act, path(old))?;
                if source.old.current.as_ref() != Some(&binding) {
                    return Err(stale());
                }
                source.next.current = None;
            }
            leases.get(act, file(entry.file_id))?.next.current = None;
        }
        for entry in &args.entries {
            let target = path(&entry.path_bytes);
            let other = leases.get(act, target)?.next.current.clone();
            if let Some(other) = other {
                if !pin.policy.allow_replace {
                    return Err(replace_disabled());
                }
                if act.entity(other.entity)?.0 != act.cx.place {
                    return Err(not_shown());
                }
                leases.get(act, file(other.file))?.next.current = None;
                leases.get(act, target)?.next.current = None;
            }
            if !matches!(entry.payload, BundlePayloadV1::Remove) {
                let binding = Binding {
                    request: args.request_id,
                    entity: entry.entity,
                    file: entry.file_id,
                    path: entry.path_bytes.clone(),
                };
                for symbol in [target, file(entry.file_id)] {
                    leases.get(act, symbol)?.next.current = Some(binding.clone());
                }
            }
        }
        for lease in leases.0.values_mut() {
            pin.symbol_leases.push((lease.key, lease.old.generation));
            lease.next.generation = Some(args.request_id);
        }
        Ok(leases)
    }

    fn get(&mut self, act: &Act, id: Id) -> Result<&mut Lease, Refusal> {
        use std::collections::btree_map::Entry;
        match self.0.entry(id) {
            Entry::Occupied(e) => Ok(e.into_mut()),
            Entry::Vacant(e) => {
                let row = act.view.get(&key(b"symbol/", id));
                let old: Symbol = row.map(stored).transpose()?.unwrap_or_default();
                Ok(e.insert(Lease {
                    key: id,
                    next: old.clone(),
                    old,
                }))
            }
        }
    }
}

fn put_symbol(act: &Act, id: Id, symbol: &Symbol, fallback: EntityId) -> Result<Batch, Refusal> {
    let entity = symbol.current.as_ref().map_or(fallback, |b| b.entity);
    act.put(
        &kinds::HEAD_MOVE,
        key(b"symbol/", id),
        &act.cx.place,
        entity,
        symbol,
    )
}

impl Generation {
    pub fn restore_symbols(&self, act: &Act) -> Result<Batch, Refusal> {
        let mut batch = Batch::new();
        let fallback = self
            .answer
            .pin
            .source_placements
            .first()
            .ok_or_else(stale)?
            .0;
        for lease in &self.leases {
            let row = act
                .view
                .get(&key(b"symbol/", lease.key))
                .ok_or_else(stale)?;
            let now: Symbol = stored(row)?;
            if now != lease.next {
                return Err(stale());
            }
            batch = batch.and(put_symbol(act, lease.key, &lease.old, fallback)?);
        }
        Ok(batch)
    }
}

/// A group record is a derivative of every participant. The independent file rows
/// below are each a derivative of their own entity only.
pub(super) fn record(
    act: &Act,
    args: &StageBundleV1,
    answer: BundleSettledV1,
    leases: Leases,
) -> Result<Batch, Refusal> {
    let mut sources: BTreeSet<_> = args.entries.iter().map(|e| entity_key(e.entity)).collect();
    let mut batch = Batch::new();
    let fallback = args.entries[0].entity;
    for lease in leases.0.values() {
        if let Some(old) = &lease.old.current {
            sources.insert(entity_key(old.entity));
        }
        batch = batch.and(put_symbol(act, lease.key, &lease.next, fallback)?);
    }
    let sources: Vec<_> = sources.into_iter().collect();
    let generation = Generation {
        digest: digest(act, args),
        answer,
        leases: leases.0.into_values().collect(),
    };
    let put = |row| {
        act.memory.put_table_row(
            act.view,
            act.body.kind(&kinds::HEAD_MOVE),
            &act.writer(),
            row,
            &sources,
        )
    };
    if let Some(key) = generation.answer.receipt_key() {
        let row = draft(
            &kinds::HEAD_MOVE,
            key,
            &act.cx.place,
            &generation.answer.tree_id,
        )?;
        batch = batch.and(put(row)?);
    }
    let request = key(b"request/", args.request_id);
    let row = draft(&kinds::HEAD_MOVE, request, &act.cx.place, &generation)?;
    Ok(batch.and(put(row)?))
}

pub(super) fn revision(
    act: &Act,
    args: &StageBundleV1,
    entry: &BundleEntryV1,
    cut: DocumentCut,
) -> Result<Batch, Refusal> {
    let content = match &entry.payload {
        BundlePayloadV1::TextLayout { .. } => Content::Text,
        BundlePayloadV1::Symlink(target) => Content::Link(target.clone()),
        BundlePayloadV1::Remove => Content::Removed,
        BundlePayloadV1::OpaqueBlob { hash, bytes } => {
            if act.core.stage_blob(bytes)? != *hash {
                return Err(Refusal::new(
                    words::INPUT_UNREADABLE,
                    "opaque blob digest mismatch",
                ));
            }
            Content::Blob(*hash, bytes.len() as u64)
        }
    };
    let revision = Revision {
        request_id: args.request_id,
        change_id: args.change_id,
        file_id: entry.file_id,
        entity: entry.entity,
        path_bytes: entry.path_bytes.clone(),
        previous_path_bytes: entry.previous_path_bytes.clone(),
        mode: entry.mode,
        cut,
        content,
    };
    let id = Id::of(
        Purpose::new("documents.revision"),
        &[&args.request_id.to_stored(), &entry.file_id.to_stored()],
    );
    let key = key(b"revision/", id);
    let batch = act.put(
        &kinds::HEAD_MOVE,
        key.clone(),
        &act.cx.place,
        entry.entity,
        &revision,
    )?;
    Ok(match revision.content {
        Content::Blob(hash, _) => batch.use_blob(key, hash),
        _ => batch,
    })
}
