//! Opening a held row preserves its writer and content and clears named locks atomically.
//! These writes bypass a body batch, which cannot widen readers or change the original writer.
//! A peer orders LaterStamp rows by (time, machine, version). Reusing the held timestamp would
//! let a content hash choose the winner, so opened rows must also outdate previous delete marks.

use super::check::KindedView;
use crate::core_body::part_a::memory::{FieldMatch, OpenHeldArgs, OpenHeldDone};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal, Register};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::stored::Body as _;
use core_rows::memory::{EntityBody, EntityId, TABLE_ENTITY};
use core_rows::scope::{Moment, Place};
use core_rows::store::{
    Batch, Draft, Expected, KindDecl, Op, ReaderRule, Row, RowKey, Stamp, View,
};
use std::collections::{BTreeMap, BTreeSet};

const MEMORY_PREFIX: Name = Name::new("memory");

/// The Gate-level commit ingredients produced by [`plan_open_held`].
pub(crate) struct OpenHeldPlan {
    pub key: RowKey,
    pub opened: bool,
    /// Pre-stamped `Op::Put` ops preserving each row's original `stamp.who` with `readers: None`
    /// and a strictly newer `stamp.when`. Applied through `CommitPlan.arrived`.
    pub gate_ops: Vec<Op>,
    /// Atomic `Expected::Version` checks, `Want::Delete` of `memory.holders`, and shared index
    /// upkeep from `core_memory::index_arrived`. Applied through `BodyOut.bound`.
    pub bound: Batch,
}

impl OpenHeldPlan {
    fn unchanged(key: RowKey) -> Self {
        Self {
            key,
            opened: false,
            gate_ops: Vec::new(),
            bound: Batch::new(),
        }
    }

    pub(crate) fn output(&self) -> Vec<u8> {
        postcard::to_allocvec(&OpenHeldDone {
            key: self.key.clone(),
            opened: self.opened,
        })
        .expect("OpenHeldDone encodes")
    }
}

fn not_shown() -> Refusal {
    Refusal::new(
        core_memory::words::NOT_SHOWN,
        "no such held row is shown to this caller",
    )
}

fn worlds_of_row(view: &dyn View, key: &RowKey, row: &Row) -> BTreeSet<Id> {
    let mut worlds = BTreeSet::from([row.place.world]);
    if let Some((entity, _)) = core_rows::memory::claim_of_key(key)
        && let Some(subject) = view.get(&core_memory::entity_key(entity))
    {
        worlds.insert(subject.place.world);
    }
    if let core_memory::Held::Lineage(lineage) = core_memory::lineage_held(view, key) {
        for mark in lineage.sources.values() {
            if let core_memory::SourceMark::Seen { place, .. } = mark {
                worlds.insert(place.world);
            }
        }
    }
    worlds
}

fn target_open_kind(
    kinds: &Register<KindDecl>,
    stands: &Row,
    old_decl: &KindDecl,
    requested: Option<&Name>,
) -> Result<Name, Refusal> {
    if old_decl.readers == ReaderRule::Holders {
        let Some(target) = requested else {
            return Err(Refusal::new(
                core_memory::words::WRONG_SHAPE,
                "opening a row of a ReaderRule::Holders kind requires an open target kind",
            ));
        };
        let Some(target_decl) = kinds.get(target) else {
            return Err(Refusal::new(
                super::words::KIND_NOT_DECLARED,
                format!("the target kind {target} is not declared"),
            ));
        };
        let same_owner = kinds.owner_of(target) == kinds.owner_of(&stands.kind);
        if target_decl.readers == ReaderRule::Holders
            || target_decl.table != old_decl.table
            || target_decl.shape != old_decl.shape
            || !same_owner
        {
            return Err(Refusal::new(
                core_memory::words::WRONG_SHAPE,
                format!(
                    "target kind {target} is not an open pair of {} in the same table, shape, and pack",
                    stands.kind
                ),
            ));
        }
        Ok(target.clone())
    } else {
        if let Some(target) = requested
            && *target != stands.kind
        {
            return Err(Refusal::new(
                core_memory::words::WRONG_SHAPE,
                "only a row whose kind declares ReaderRule::Holders may change kind when opened",
            ));
        }
        Ok(stands.kind.clone())
    }
}

fn open_body(
    key: &RowKey,
    stands: &Row,
    target_kind: &Name,
    clear_writer_only_field: Option<&str>,
) -> Result<Vec<u8>, Refusal> {
    if key.table != TABLE_ENTITY {
        return Ok(stands.body.clone());
    }
    let Some(mut body) = stands.body::<EntityBody>() else {
        return Ok(stands.body.clone());
    };
    let mut changed = false;
    if body.kind != *target_kind {
        body.kind = target_kind.clone();
        changed = true;
    }
    if let Some(field) = clear_writer_only_field
        && body.fields.get(field).map(String::as_str) == Some("writer_only")
    {
        body.fields.remove(field);
        changed = true;
    }
    if !changed {
        return Ok(stands.body.clone());
    }
    postcard::to_allocvec(&body).map_err(|_| {
        Refusal::new(
            core_memory::words::WRONG_SHAPE,
            "the entity body did not encode after opening",
        )
    })
}

fn insert_if_held(view: &dyn View, skip: &RowKey, out: &mut BTreeMap<RowKey, Row>, k: RowKey) {
    if k != *skip
        && let Some(row) = view.get(&k)
        && row.readers.is_some()
    {
        out.insert(k, row);
    }
}

fn collect_companions(
    view: &dyn View,
    kinds: &Register<KindDecl>,
    key: &RowKey,
    stands: &Row,
    old_decl: &KindDecl,
) -> (BTreeMap<RowKey, Row>, Vec<RowKey>) {
    let mut out = BTreeMap::new();
    let mut sources = vec![key.clone()];
    insert_if_held(view, key, &mut out, core_memory::lineage_key(key));
    insert_if_held(view, key, &mut out, core_memory::archive_key_of(key));
    if key.table == TABLE_ENTITY
        && let Some(id) = Id::from_stored(&key.key)
    {
        for (dkey, drow) in core_memory::document_rows(view, EntityId(id)) {
            if drow.readers.is_some() {
                out.insert(dkey.clone(), drow);
            }
            insert_if_held(view, key, &mut out, core_memory::lineage_key(&dkey));
            // A shared edit may still depend on a different held row.
            sources.push(dkey);
        }
    }
    if stands.readers.is_some() {
        for dep_kind in &old_decl.erased_with {
            let Some(dep_decl) = kinds.get(dep_kind) else {
                continue;
            };
            if dep_decl.table.is_under(&MEMORY_PREFIX) || dep_decl.readers == ReaderRule::Holders {
                continue;
            }
            for (raw_k, hrow) in view.scan(&dep_decl.table, &key.key) {
                if hrow.kind == *dep_kind && hrow.readers == stands.readers {
                    let hkey = RowKey::new(dep_decl.table.clone(), raw_k);
                    if hkey != *key && core_memory::holders_of(view, &hkey).is_none() {
                        let lkey = core_memory::lineage_key(&hkey);
                        if let Some(lrow) = view.get(&lkey)
                            && lrow.readers == stands.readers
                        {
                            out.insert(lkey, lrow);
                        }
                        sources.push(hkey.clone());
                        out.insert(hkey, hrow);
                    }
                }
            }
        }
    }
    (out, sources)
}

/// Plans the Gate's open-held-row move for `args`, validating authorization, invariants, guards,
/// and companion rows against `before`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_open_held(
    before: &dyn View,
    kinds: &Register<KindDecl>,
    machine: Id,
    next_basis: Id,
    now: Moment,
    act_place: Place,
    readers: &[crate::view::Reader],
    caller_is_person: bool,
    args: &OpenHeldArgs,
) -> Result<OpenHeldPlan, Refusal> {
    if !caller_is_person || readers.is_empty() {
        return Err(Refusal::new(
            crate::core_body::part_a::words::ACTOR_NOT_A_PERSON,
            "only a person (a holder or the Owner) may open a held row",
        ));
    }
    if core_rows::store::core_only_table(&args.key.table).is_some()
        || args.key.table == TABLE_DOCUMENT
        || args.key.table == core_rows::memory::TABLE_HOLDERS
        || args.key.table == core_rows::memory::TABLE_OWNER_ACCESS
        || args.key.table.is_under(&core_memory::index::INDEX_PREFIX)
        || core_memory::keys::row_of_side_key(&args.key).is_some()
    {
        return Err(not_shown());
    }

    let view = KindedView {
        inner: before,
        kinds,
    };
    let Some(stands) = view.get(&args.key) else {
        return Err(not_shown());
    };
    if !stands.place.is_inside(&act_place) {
        return Err(not_shown());
    }
    let worlds = worlds_of_row(&view, &args.key, &stands);
    if !readers
        .iter()
        .all(|reader| core_memory::may_open_held(&view, &reader.value_over(&worlds), &args.key))
    {
        return Err(not_shown());
    }

    // Optional guards evaluated after authorization so unauthorized callers learn nothing.
    if let Some(want_source) = args.only_if_source {
        let matches = core_memory::birth_source_of(&view, &args.key) == Some(want_source);
        if !matches {
            return Ok(OpenHeldPlan::unchanged(args.key.clone()));
        }
    }
    if let Some(FieldMatch { field, values }) = &args.only_if_field_in {
        let matches = args.key.table == TABLE_ENTITY
            && stands
                .body::<EntityBody>()
                .is_some_and(|b| b.fields.get(field).is_some_and(|v| values.contains(v)));
        if !matches {
            return Ok(OpenHeldPlan::unchanged(args.key.clone()));
        }
    }

    let Some(old_decl) = kinds.get(&stands.kind) else {
        return Err(Refusal::new(
            super::words::KIND_NOT_DECLARED,
            format!("the row's kind {} is not declared", stands.kind),
        ));
    };
    let target_kind = target_open_kind(kinds, &stands, old_decl, args.open_kind.as_ref())?;
    let (companions, mut dependency_targets) =
        collect_companions(&view, kinds, &args.key, &stands, old_decl);
    let hkey = core_memory::holders_key(&args.key);
    let existing_holders = view.get(&hkey);

    // Opening an already-shared row never authorizes editing its writer-only field.
    let row_itself_held = existing_holders.is_some()
        || old_decl.readers == ReaderRule::Holders
        || stands.readers.is_some();
    if !row_itself_held && companions.is_empty() {
        return Ok(OpenHeldPlan::unchanged(args.key.clone()));
    }

    for (ckey, crow) in &companions {
        let cworlds = worlds_of_row(&view, ckey, crow);
        if !readers.iter().all(|reader| {
            core_memory::readers_field_admits(&view, &reader.value_over(&cworlds), crow)
        }) {
            return Err(not_shown());
        }
    }

    let mut opening_set = BTreeSet::new();
    dependency_targets.retain(|key| opening_set.insert(key.clone()));
    if dependency_targets
        .iter()
        .any(|k| core_memory::has_other_held_dependency_outside(&view, k, &opening_set))
    {
        return Err(Refusal::new(
            core_memory::words::SOURCE_NOT_SHOWN,
            "cannot open a row that depends on another held row",
        ));
    }
    if !core_memory::readers_only_named(&stands)
        || companions
            .values()
            .any(|row| !core_memory::readers_only_named(row))
    {
        return Err(Refusal::new(
            core_memory::words::WRONG_SHAPE,
            "opening a held row clears named-holder locks only and cannot strip a roster or band floor",
        ));
    }

    let clear_field = if row_itself_held {
        args.clear_writer_only_field.as_deref()
    } else {
        None
    };
    let new_body = open_body(&args.key, &stands, &target_kind, clear_field)?;
    let target_changes =
        target_kind != stands.kind || new_body != stands.body || stands.readers.is_some();

    let mut probe = Batch::new().put(Draft::new(
        args.key.clone(),
        target_kind.clone(),
        stands.place,
        Vec::new(),
    ));
    for (ckey, crow) in &companions {
        probe = probe.put(Draft::new(
            ckey.clone(),
            crow.kind.clone(),
            crow.place,
            Vec::new(),
        ));
    }
    let past = |m: Moment| Moment(m.0.saturating_add(1));
    let mut new_when =
        core_replica::stamp_from(&view, kinds, &probe, now).max(past(stands.stamp.when));
    for crow in companions.values() {
        new_when = new_when.max(past(crow.stamp.when));
    }

    let mut gate_ops = Vec::with_capacity(1 + companions.len());
    let mut bound = Batch::new();
    let stamp = |who| Stamp {
        who,
        when: new_when,
        basis: next_basis,
        machine,
    };
    if target_changes {
        bound = bound.expect(args.key.clone(), Expected::Version(stands.version()));
        gate_ops.push(Op::Put {
            key: args.key.clone(),
            row: Row::new(target_kind, stands.place, stamp(stands.stamp.who), new_body),
        });
    }
    for (key, row) in companions {
        bound = bound.expect(key.clone(), Expected::Version(row.version()));
        gate_ops.push(Op::Put {
            key,
            row: Row::new(row.kind, row.place, stamp(row.stamp.who), row.body),
        });
    }
    if let Some(hrow) = existing_holders {
        bound = bound
            .expect(hkey.clone(), Expected::Version(hrow.version()))
            .delete(hkey);
    }
    let index = view.reindex(&args.key, &gate_ops, &bound);
    Ok(OpenHeldPlan {
        key: args.key.clone(),
        opened: true,
        gate_ops,
        bound: bound.and(index),
    })
}
