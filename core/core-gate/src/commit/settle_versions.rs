//! The Gate's own move for `replica.settle_versions`: writes the kept version anew at the row's
//! key with a new moment and this act as its basis, keeping its FIRST writer in `stamp.who` (as
//! `memory.open_held` does), drops the named `let_go` versions, leaves any unnamed version
//! (e.g. one that arrived meanwhile) standing beside, migrates lineage/holders/large bytes, and
//! re-indexes the row. Also settles unseen edits standing beside a delete (either bringing one
//! back as a live row or letting them go while keeping the row deleted).

use crate::core_body::part_b::replica_versions::{SettleVersionsArgs, SettleVersionsDone};
use crate::view::{Reader, version_readable_by};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal, Register};
use core_memory::{holders_key, lineage_key};
use core_pack::Tables;
use core_replica::TABLE_DELETE_MARK;
use core_replica::versions_beside::{
    VersionId, delete_mark_row_here, next_moment, read_beside, read_local_state, seen_draft,
    seen_key, settle_kind_allowed, settle_table_allowed, table_has_settleable_kind,
    version_beside_row,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{
    Batch, BlobHash, Draft, Expected, KindDecl, Op, ReaderRule, Row, RowKey, Stamp, View,
};
use core_store::Snapshot;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct SettleVersionsPlan {
    pub done: SettleVersionsDone,
    pub gate_ops: Vec<Op>,
    pub bound: Batch,
}

impl SettleVersionsPlan {
    pub(crate) fn output(&self) -> Vec<u8> {
        postcard::to_allocvec(&self.done).expect("SettleVersionsDone encodes")
    }
}

fn expect_as_now(batch: Batch, view: &dyn View, key: &RowKey) -> Batch {
    let exp = view
        .get(key)
        .map_or(Expected::Absent, |old| Expected::Version(old.version()));
    batch.expect(key.clone(), exp)
}

fn not_shown(why: &str) -> Refusal {
    Refusal::new(core_memory::words::NOT_SHOWN, why)
}

fn bad_input(why: &str) -> Refusal {
    Refusal::new(crate::core_body::part_a::words::INPUT_UNREADABLE, why)
}

fn wrong_shape(why: &str) -> Refusal {
    Refusal::new(core_memory::words::WRONG_SHAPE, why)
}

struct KindedView<'a> {
    inner: &'a dyn View,
    kinds: &'a Register<KindDecl>,
}

impl View for KindedView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.inner.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.inner.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }

    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.kinds.get(kind).map(|decl| decl.readers)
    }
}

struct SettleOverlay<'a> {
    before: &'a dyn View,
    staged: BTreeMap<RowKey, Option<Row>>,
    kinds: &'a Register<KindDecl>,
}

impl View for SettleOverlay<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        match self.staged.get(key) {
            Some(row) => row.clone(),
            None => self.before.get(key),
        }
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut out: BTreeMap<Vec<u8>, Row> = self.before.scan(table, prefix).into_iter().collect();
        for (key, row) in &self.staged {
            if key.table == *table && key.key.starts_with(prefix) {
                match row {
                    Some(r) => {
                        out.insert(key.key.clone(), r.clone());
                    }
                    None => {
                        out.remove(&key.key);
                    }
                }
            }
        }
        out.into_iter().collect()
    }

    fn seq(&self) -> u64 {
        self.before.seq()
    }

    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.kinds.get(kind).map(|decl| decl.readers)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_settle_versions(
    before: &Snapshot,
    tables: &Tables,
    machine: Id,
    next_basis: Id,
    now: Moment,
    readers: &[Reader],
    judged_place: Option<Place>,
    args: &SettleVersionsArgs,
    extra_admit: impl Fn(&RowKey, &Row) -> bool,
) -> Result<SettleVersionsPlan, Refusal> {
    if !settle_table_allowed(&args.row.table) {
        return Err(not_shown(
            "replica.settle_versions does not apply to core or system tables",
        ));
    }
    if !table_has_settleable_kind(&tables.kinds, &args.row.table) {
        return Err(wrong_shape(
            "replica.settle_versions applies only to declared BothStand non-Record kinds",
        ));
    }
    if args.keep.is_none() && args.let_go.is_empty() {
        return Err(bad_input(
            "replica.settle_versions must name at least one version to keep or let go",
        ));
    }
    if let Some(keep_id) = args.keep
        && args.let_go.contains(&keep_id)
    {
        return Err(bad_input(
            "replica.settle_versions cannot both keep and let go the same version",
        ));
    }
    let let_go_set: BTreeSet<VersionId> = args.let_go.iter().copied().collect();

    let live = before.get(&args.row);
    let live_id = live.as_ref().map(VersionId::of_row);
    let beside_list = read_beside(before, &args.row);
    let beside_map: BTreeMap<VersionId, (RowKey, Row)> = beside_list
        .into_iter()
        .map(|(k, vid, r)| (vid, (k, r)))
        .collect();
    if let Some(ref lrow) = live
        && !settle_kind_allowed(&tables.kinds, &args.row.table, &lrow.kind)
    {
        return Err(wrong_shape(
            "replica.settle_versions applies only to declared BothStand non-Record kinds",
        ));
    }
    let delete_mark = delete_mark_row_here(before, &args.row);
    if let Some((ref mk, ref mrow)) = delete_mark
        && mk.table == core_memory::shapes::TABLE_MARK
        && let Some(k) = mrow
            .read::<core_memory::Mark>()
            .and_then(|m| m.kept_kind().cloned())
        && !settle_kind_allowed(&tables.kinds, &args.row.table, &k)
    {
        return Err(wrong_shape(
            "replica.settle_versions applies only to declared BothStand non-Record kinds",
        ));
    }
    let local_state = read_local_state(before, &args.row);
    let is_deleted = !local_state.deletes.is_empty() || (live.is_none() && delete_mark.is_some());

    if args.keep.is_none() && !is_deleted {
        return Err(bad_input(
            "settling a live row must name a version to keep so the settle writes a new version",
        ));
    }

    let lookup = |id: VersionId| -> Option<(RowKey, Row)> {
        if let Some(ref lrow) = live
            && live_id == Some(id)
        {
            return Some((args.row.clone(), lrow.clone()));
        }
        beside_map.get(&id).cloned()
    };

    // Every named version must stand on this machine and be readable by the caller.
    let mut named: Vec<(VersionId, RowKey, Row)> = Vec::new();
    for id in args.keep.into_iter().chain(let_go_set.iter().copied()) {
        let Some((storage_key, vrow)) = lookup(id) else {
            return Err(not_shown(
                "a version named by replica.settle_versions does not stand",
            ));
        };
        if !settle_kind_allowed(&tables.kinds, &args.row.table, &vrow.kind) {
            return Err(wrong_shape(
                "replica.settle_versions applies only to declared BothStand non-Record kinds",
            ));
        }
        if !extra_admit(&args.row, &vrow)
            || !version_readable_by(
                before,
                tables,
                readers,
                &args.row,
                &storage_key,
                &vrow,
                judged_place,
            )
        {
            return Err(not_shown(
                "a version named by replica.settle_versions is not shown to this caller",
            ));
        }
        named.push((id, storage_key, vrow));
    }

    let mut new_when = next_moment(before, &args.row, now);
    if let Some((_, _, first_row)) = named.first() {
        let probe = Batch::new().put(Draft::new(
            args.row.clone(),
            first_row.kind.clone(),
            first_row.place,
            Vec::new(),
        ));
        new_when = new_when.max(core_replica::stamp_from(before, &tables.kinds, &probe, now));
    }

    let mut put_ops: Vec<Op> = Vec::new();
    let mut use_blob_ops: Vec<Op> = Vec::new();
    let mut drop_blob_ops: Vec<Op> = Vec::new();
    let mut bound = Batch::new();
    let mut staged: BTreeMap<RowKey, Option<Row>> = BTreeMap::new();
    let mut new_seen = local_state.to_versions_seen();
    new_seen.record(machine, new_when);

    if let Some(keep_id) = args.keep {
        let (keep_src_key, keep_row) = lookup(keep_id).expect("keep_id verified above");
        let new_live_row = Row::new(
            keep_row.kind.clone(),
            keep_row.place,
            Stamp {
                who: keep_row.stamp.who,
                when: new_when,
                basis: next_basis,
                machine,
            },
            keep_row.body.clone(),
        )
        .with_readers(keep_row.readers.clone());
        let new_live_id = VersionId::of_row(&new_live_row);

        // Lift any standing delete mark so the row stands cleanly on every machine.
        if let Some((mk, mrow)) = delete_mark {
            bound = bound
                .expect(mk.clone(), Expected::Version(mrow.version()))
                .delete(mk.clone());
            staged.insert(mk, None);
        }
        new_seen.deletes.clear();

        // If a different live row stood here and was NOT named in `let_go` (e.g. arrived meanwhile),
        // move it to `replica.version_beside` with its lineage, holders, and large bytes.
        let mut moved_old_live = false;
        if let Some(ref ol) = live
            && let Some(ol_id) = live_id
            && ol_id != keep_id
            && !let_go_set.contains(&ol_id)
        {
            moved_old_live = true;
            let (vb_key, vb_outer) = version_beside_row(&args.row, ol);
            bound = expect_as_now(bound, before, &vb_key);
            put_ops.push(Op::Put {
                key: vb_key.clone(),
                row: vb_outer,
            });
            if let Some(lin) = before.get(&lineage_key(&args.row)) {
                let dst_lin = lineage_key(&vb_key);
                bound = expect_as_now(bound, before, &dst_lin);
                put_ops.push(Op::Put {
                    key: dst_lin,
                    row: lin,
                });
            }
            if let Some(hol) = before.get(&holders_key(&args.row)) {
                let dst_hol = holders_key(&vb_key);
                bound = expect_as_now(bound, before, &dst_hol);
                put_ops.push(Op::Put {
                    key: dst_hol,
                    row: hol,
                });
            }
            for hash in before.blobs_of_row(&args.row) {
                use_blob_ops.push(Op::UseBlobFor {
                    key: vb_key.clone(),
                    hash,
                });
            }
        }

        // Put the settled live row at `args.row`.
        bound = expect_as_now(bound, before, &args.row);
        put_ops.push(Op::Put {
            key: args.row.clone(),
            row: new_live_row.clone(),
        });
        staged.insert(args.row.clone(), Some(new_live_row.clone()));

        // Migrate lineage, holders, and large bytes to `args.row` if the kept version came from beside.
        if keep_src_key != args.row {
            let dst_lin = lineage_key(&args.row);
            if let Some(lin) = before.get(&lineage_key(&keep_src_key)) {
                bound = expect_as_now(bound, before, &dst_lin);
                put_ops.push(Op::Put {
                    key: dst_lin.clone(),
                    row: lin.clone(),
                });
                staged.insert(dst_lin, Some(lin));
            } else if let Some(old_lin) = before.get(&dst_lin) {
                bound = bound
                    .expect(dst_lin.clone(), Expected::Version(old_lin.version()))
                    .delete(dst_lin.clone());
                staged.insert(dst_lin, None);
            }

            let dst_hol = holders_key(&args.row);
            if let Some(hol) = before.get(&holders_key(&keep_src_key)) {
                bound = expect_as_now(bound, before, &dst_hol);
                put_ops.push(Op::Put {
                    key: dst_hol.clone(),
                    row: hol.clone(),
                });
                staged.insert(dst_hol, Some(hol));
            } else if let Some(old_hol) = before.get(&dst_hol) {
                bound = bound
                    .expect(dst_hol.clone(), Expected::Version(old_hol.version()))
                    .delete(dst_hol.clone());
                staged.insert(dst_hol, None);
            }

            let keep_blobs: BTreeSet<BlobHash> =
                before.blobs_of_row(&keep_src_key).into_iter().collect();
            let old_live_blobs: BTreeSet<BlobHash> =
                before.blobs_of_row(&args.row).into_iter().collect();
            for hash in keep_blobs.difference(&old_live_blobs) {
                use_blob_ops.push(Op::UseBlobFor {
                    key: args.row.clone(),
                    hash: *hash,
                });
            }
            for hash in old_live_blobs.difference(&keep_blobs) {
                drop_blob_ops.push(Op::DropBlobFor {
                    key: args.row.clone(),
                    hash: *hash,
                });
            }
        }

        // Delete every named version_beside (kept-from-beside and every let_go that was beside).
        let mut removed_beside: BTreeSet<VersionId> = let_go_set.clone();
        removed_beside.insert(keep_id);
        let mut remaining_beside = usize::from(moved_old_live);
        for (vid, (vb_key, _)) in &beside_map {
            if removed_beside.contains(vid) {
                if let Some(outer) = before.get(vb_key) {
                    bound = bound
                        .expect(vb_key.clone(), Expected::Version(outer.version()))
                        .delete(vb_key.clone());
                }
                let lk = lineage_key(vb_key);
                if let Some(lr) = before.get(&lk) {
                    bound = bound
                        .expect(lk.clone(), Expected::Version(lr.version()))
                        .delete(lk);
                }
                let hk = holders_key(vb_key);
                if let Some(hr) = before.get(&hk) {
                    bound = bound
                        .expect(hk.clone(), Expected::Version(hr.version()))
                        .delete(hk);
                }
            } else {
                remaining_beside += 1;
            }
        }

        // Write or omit `replica.versions_seen`.
        let sk = seen_key(&args.row);
        if new_seen.is_implicit_for(Some(&new_live_row), remaining_beside > 0) {
            if let Some(old_seen) = before.get(&sk) {
                bound = bound
                    .expect(sk.clone(), Expected::Version(old_seen.version()))
                    .delete(sk);
            }
        } else {
            bound = expect_as_now(bound, before, &sk).put(seen_draft(
                &args.row,
                new_live_row.place,
                &new_seen,
            ));
        }

        // Re-index `args.row` over the settled state.
        let kinded = KindedView {
            inner: before,
            kinds: &tables.kinds,
        };
        let overlay = SettleOverlay {
            before: &kinded,
            staged,
            kinds: &tables.kinds,
        };
        bound = bound.and(core_memory::index_arrived(
            &overlay,
            &args.row,
            &tables.kinds,
        ));

        let mut gate_ops = put_ops;
        gate_ops.extend(use_blob_ops);
        gate_ops.extend(drop_blob_ops);

        Ok(SettleVersionsPlan {
            done: SettleVersionsDone {
                row: args.row.clone(),
                kept: Some(new_live_id),
                remaining_beside,
            },
            gate_ops,
            bound,
        })
    } else {
        // Keeping the row deleted while letting go named unseen edits beside the delete.
        let (mk, mrow) = delete_mark.ok_or_else(|| {
            bad_input("cannot settle with keep = None when no delete mark stands on the row")
        })?;
        let new_mark_body = if mk.table == TABLE_DELETE_MARK {
            postcard::to_allocvec(&core_replica::DeleteMark {
                at: new_when,
                by_stamp: true,
            })
            .expect("DeleteMark encodes")
        } else {
            mrow.body.clone()
        };
        let refreshed_mark = Row::new(
            mrow.kind.clone(),
            mrow.place,
            Stamp {
                who: mrow.stamp.who,
                when: new_when,
                basis: next_basis,
                machine,
            },
            new_mark_body,
        )
        .with_readers(mrow.readers.clone());
        bound = bound.expect(mk.clone(), Expected::Version(mrow.version()));
        put_ops.push(Op::Put {
            key: mk,
            row: refreshed_mark,
        });

        let mut remaining_beside = 0usize;
        for (vid, (vb_key, _)) in &beside_map {
            if let_go_set.contains(vid) {
                if let Some(outer) = before.get(vb_key) {
                    bound = bound
                        .expect(vb_key.clone(), Expected::Version(outer.version()))
                        .delete(vb_key.clone());
                }
                let lk = lineage_key(vb_key);
                if let Some(lr) = before.get(&lk) {
                    bound = bound
                        .expect(lk.clone(), Expected::Version(lr.version()))
                        .delete(lk);
                }
                let hk = holders_key(vb_key);
                if let Some(hr) = before.get(&hk) {
                    bound = bound
                        .expect(hk.clone(), Expected::Version(hr.version()))
                        .delete(hk);
                }
            } else {
                remaining_beside += 1;
            }
        }

        new_seen.deletes.clear();
        new_seen.deletes.insert(VersionId {
            machine,
            moment: new_when,
        });
        let sk = seen_key(&args.row);
        bound = expect_as_now(bound, before, &sk).put(seen_draft(&args.row, mrow.place, &new_seen));

        Ok(SettleVersionsPlan {
            done: SettleVersionsDone {
                row: args.row.clone(),
                kept: None,
                remaining_beside,
            },
            gate_ops: put_ops,
            bound,
        })
    }
}
