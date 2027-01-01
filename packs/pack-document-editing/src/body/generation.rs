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
use core_pack_api::rows::store::{Batch, BlobHash, Expected, RowKey};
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

struct Standing {
    key: RowKey,
    version: Id,
}

#[derive(Serialize, Deserialize)]
struct Lease {
    key: Id,
    old: Symbol,
    next: Symbol,
    // Only the staging batch needs this row. Undo must read the standing entry anew.
    #[serde(skip)]
    standing: Option<Standing>,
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
                let (standing, old) = match standing_symbol(act, id)? {
                    Some((row, symbol)) => (Some(row), symbol),
                    None => (None, Symbol::default()),
                };
                Ok(e.insert(Lease {
                    key: id,
                    standing,
                    next: old.clone(),
                    old,
                }))
            }
        }
    }
}

fn symbol_prefix(id: Id) -> Vec<u8> {
    [b"symbol/", &id.to_stored()[..], b"/"].concat()
}

fn standing_symbol(act: &Act, id: Id) -> Result<Option<(Standing, Symbol)>, Refusal> {
    let mut rows = act.view.scan(&kinds::HEAD_MOVE, &symbol_prefix(id));
    if rows.len() > 1 {
        return Err(stale());
    }
    let (key, row) = if let Some((bytes, row)) = rows.pop() {
        (RowKey::new(kinds::HEAD_MOVE, bytes), row)
    } else {
        let legacy = key(b"symbol/", id);
        let Some(row) = act.view.get(&legacy) else {
            return Ok(None);
        };
        (legacy, row)
    };
    let standing = Standing {
        key,
        version: row.version(),
    };
    Ok(Some((standing, stored(row)?)))
}

/// Erasure closes a row key forever. Only a live binding needs a row, keyed by
/// the act that installed it and derived solely from the bound document.
fn transition_symbol(
    act: &Act,
    id: Id,
    standing: Option<Standing>,
    next: &Symbol,
) -> Result<Batch, Refusal> {
    let mut batch = Batch::new();
    if let Some(Standing { key, version }) = standing {
        batch = batch
            .expect(key.clone(), Expected::Version(version))
            .delete(key);
    }
    if let Some(binding) = &next.current {
        let next_key = key(&symbol_prefix(id), act.cx.act);
        batch = batch.and(act.put(
            &kinds::HEAD_MOVE,
            next_key,
            &act.cx.place,
            binding.entity,
            next,
        )?);
    }
    Ok(batch)
}

impl Generation {
    pub fn restore_symbols(&self, act: &Act) -> Result<Batch, Refusal> {
        let mut batch = Batch::new();
        for lease in &self.leases {
            let now = standing_symbol(act, lease.key)?;
            let standing = match (&lease.next.current, now) {
                (_, Some((row, symbol))) if symbol == lease.next => Some(row),
                (None, None) => None,
                _ => return Err(stale()),
            };
            batch = batch.and(transition_symbol(act, lease.key, standing, &lease.old)?);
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
    mut leases: Leases,
) -> Result<Batch, Refusal> {
    let mut sources: BTreeSet<_> = args.entries.iter().map(|e| entity_key(e.entity)).collect();
    let mut batch = Batch::new();
    for lease in leases.0.values_mut() {
        if let Some(old) = &lease.old.current {
            sources.insert(entity_key(old.entity));
        }
        batch = batch.and(transition_symbol(
            act,
            lease.key,
            lease.standing.take(),
            &lease.next,
        )?);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::fixture::{entry, home as place, id, request, vault};
    use crate::verbs;
    use core_pack_api::rows::store::{Change, View};
    use proofs_host::models::{Rows, stamp};
    use proofs_host::{Vault, refused};

    fn release(rename_to: Option<&str>) -> (Vault, StageBundleV1, UndoAcceptArgs, Generation) {
        let mut v = vault();
        let original = request(vec![entry(&mut v, "a", "one")]);
        let _: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &original, place());
        let mut args = original.clone();
        args.request_id = id(b"release");
        let file = &mut args.entries[0];
        if let Some(path) = rename_to {
            file.previous_path_bytes = Some(file.path_bytes.clone());
            file.path_bytes = path.as_bytes().to_vec();
        } else {
            file.payload = BundlePayloadV1::Remove;
        }
        let answer: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &args, place());
        let undo = UndoAcceptArgs {
            entity: original.entries[0].entity,
            head_move: answer.pin.head_move,
        };
        let rows = Rows(v.stored_rows().into_iter().collect());
        let row = rows.get(&key(b"request/", args.request_id)).unwrap();
        (v, original, undo, stored(row).unwrap())
    }

    fn seed(v: &mut Vault, batch: Batch) {
        v.close();
        {
            let (_store, mut writer) = v.machine.closed_store_with_writer();
            writer
                .apply(Change::from_batch(batch, &stamp("legacy")))
                .unwrap();
        }
        v.reopen();
    }

    // The old writer kept the release itself, with the generation saved in the lease.
    fn legacy_rows(generation: &Generation) -> Batch {
        let mut batch = Batch::new();
        for lease in &generation.leases {
            if lease.next.current.is_none() {
                let fixed = key(b"symbol/", lease.key);
                let row = draft(&kinds::HEAD_MOVE, fixed, &place(), &lease.next).unwrap();
                batch = batch.put(row);
            }
        }
        batch
    }

    #[test]
    fn legacy_released_symbol_undo_restores_rename_and_remove() {
        for rename_to in [Some("b"), None] {
            let (mut v, mut original, undo, generation) = release(rename_to);
            seed(&mut v, legacy_rows(&generation));
            let _: Settled = v.owner(verbs::UNDO_ACCEPT, &undo, place());
            let rows = Rows(v.rows_and_reopen().into_iter().collect());
            for lease in &generation.leases {
                assert!(rows.get(&key(b"symbol/", lease.key)).is_none());
                let live = rows.scan(&kinds::HEAD_MOVE, &symbol_prefix(lease.key));
                if lease.old.current.is_some() {
                    assert_eq!(live.len(), 1);
                    assert!(live[0].1.read_in_form::<Symbol>().unwrap() == lease.old);
                } else {
                    assert!(live.is_empty());
                }
            }
            let restored = original.request_id;
            original.request_id = id(b"use restored binding");
            original.entries[0].expected_head = None;
            let used: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &original, place());
            assert!(used.receipt_covered);
            assert_eq!(used.pin.symbol_leases.len(), 2);
            for (_, previous) in used.pin.symbol_leases {
                assert_eq!(previous, Some(restored));
            }
        }
    }

    #[test]
    fn legacy_released_symbol_undo_refuses_rebinding_or_a_later_release() {
        for fixed in [true, false] {
            let (mut v, _, undo, generation) = release(Some("b"));
            let lease = generation
                .leases
                .iter()
                .find(|l| l.next.current.is_none())
                .unwrap();
            let row_key = if fixed {
                key(b"symbol/", lease.key)
            } else {
                key(&symbol_prefix(lease.key), id(b"later act"))
            };
            let mut rebound = lease.next.clone();
            rebound.current = lease.old.current.clone();
            let mut later = lease.next.clone();
            later.generation = Some(id(b"later request"));
            for symbol in [rebound, later] {
                let row = draft(&kinds::HEAD_MOVE, row_key.clone(), &place(), &symbol).unwrap();
                seed(&mut v, Batch::new().put(row));
                assert_eq!(
                    refused(v.owner_answer(verbs::UNDO_ACCEPT, &undo, place())).word,
                    words::BASE_MOVED
                );
            }
            // Without a standing row the released path really is free.
            seed(&mut v, Batch::new().delete(row_key));
            let _: Settled = v.owner(verbs::UNDO_ACCEPT, &undo, place());
        }
    }

    #[test]
    fn legacy_released_symbol_undo_still_requires_matching_live_rows() {
        let (mut v, _, undo, generation) = release(Some("b"));
        let live = generation
            .leases
            .iter()
            .find(|l| l.next.current.is_some())
            .unwrap();
        let row_key = key(&symbol_prefix(live.key), generation.answer.pin.act);
        let mut changed = live.next.clone();
        changed.generation = Some(id(b"later request"));
        let row = draft(&kinds::HEAD_MOVE, row_key.clone(), &place(), &changed).unwrap();
        for batch in [Batch::new().put(row), Batch::new().delete(row_key)] {
            seed(&mut v, batch);
            assert_eq!(
                refused(v.owner_answer(verbs::UNDO_ACCEPT, &undo, place())).word,
                words::BASE_MOVED
            );
        }
    }

    #[test]
    fn staging_over_a_legacy_released_symbol_replaces_the_fixed_key() {
        let (mut v, mut original, _, generation) = release(None);
        seed(&mut v, legacy_rows(&generation));
        original.request_id = id(b"reuse");
        let answer: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &original, place());
        let rows = Rows(v.stored_rows().into_iter().collect());
        assert_eq!(answer.pin.symbol_leases.len(), 2);
        for (symbol, previous) in answer.pin.symbol_leases {
            assert_eq!(previous, Some(generation.answer.request_id));
            assert!(rows.get(&key(b"symbol/", symbol)).is_none());
            let live = key(&symbol_prefix(symbol), answer.pin.act);
            let now: Symbol = stored(rows.get(&live).unwrap()).unwrap();
            assert_eq!(now.current.unwrap().request, original.request_id);
        }
    }
}
