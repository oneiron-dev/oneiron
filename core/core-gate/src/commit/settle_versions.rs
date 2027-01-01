//! The Gate's own move for `replica.settle_versions`: writes the kept version anew at the row's
//! key with a new moment and this act as its basis, keeping its FIRST writer in `stamp.who` (as
//! `memory.open_held` does), drops the named `let_go` versions, leaves any unnamed version
//! (e.g. one that arrived meanwhile) standing beside, migrates lineage/holders/large bytes, and
//! re-indexes the row. Also settles unseen edits standing beside a delete (either bringing one
//! back as a live row or letting them go while keeping the row deleted).

use super::check::KindedView;
use crate::core_body::part_b::replica_versions::{SettleVersionsArgs, SettleVersionsDone};
use crate::view::{Reader, version_readable_by};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_memory::{holders_key, lineage_key};
use core_pack::Tables;
use core_replica::TABLE_DELETE_MARK;
use core_replica::versions_beside::{
    VersionId, delete_mark_row_here, next_moment, read_beside, read_local_state, seen_draft,
    seen_key, settle_kind_allowed, settle_table_allowed, table_has_settleable_kind,
    version_beside_row,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, BlobHash, Draft, Expected, Op, Row, RowKey, Stamp, View};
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

fn wrong_kind() -> Refusal {
    Refusal::new(
        core_memory::words::WRONG_SHAPE,
        "replica.settle_versions applies only to declared BothStand non-Record kinds",
    )
}

fn companions(key: &RowKey) -> [RowKey; 2] {
    [lineage_key(key), holders_key(key)]
}

fn delete_beside(
    before: &Snapshot,
    mut bound: Batch,
    beside_map: &BTreeMap<VersionId, (RowKey, Row)>,
    removed_beside: &BTreeSet<VersionId>,
) -> (Batch, usize) {
    let mut remaining_beside = 0;
    for (vid, (vb_key, _)) in beside_map {
        if !removed_beside.contains(vid) {
            remaining_beside += 1;
            continue;
        }
        for key in std::iter::once(vb_key.clone()).chain(companions(vb_key)) {
            if let Some(old) = before.get(&key) {
                bound = bound
                    .expect(key.clone(), Expected::Version(old.version()))
                    .delete(key);
            }
        }
    }
    (bound, remaining_beside)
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
        return Err(wrong_kind());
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
        return Err(wrong_kind());
    }
    let delete_mark = delete_mark_row_here(before, &args.row);
    if let Some((ref mk, ref mrow)) = delete_mark
        && mk.table == core_memory::shapes::TABLE_MARK
        && let Some(k) = mrow
            .read::<core_memory::Mark>()
            .and_then(|m| m.kept_kind().cloned())
        && !settle_kind_allowed(&tables.kinds, &args.row.table, &k)
    {
        return Err(wrong_kind());
    }
    let local_state = read_local_state(before, &args.row);
    let is_deleted = !local_state.deletes.is_empty() || (live.is_none() && delete_mark.is_some());

    if args.keep.is_none() && !is_deleted {
        return Err(bad_input(
            "settling a live row must name a version to keep so the settle writes a new version",
        ));
    }

    let mut first = None;
    let mut keep = None;
    for id in args.keep.into_iter().chain(let_go_set.iter().copied()) {
        let (storage_key, vrow) = if let Some(row) = live.as_ref().filter(|_| live_id == Some(id)) {
            (&args.row, row)
        } else if let Some((key, row)) = beside_map.get(&id) {
            (key, row)
        } else {
            return Err(not_shown(
                "a version named by replica.settle_versions does not stand",
            ));
        };
        if !settle_kind_allowed(&tables.kinds, &args.row.table, &vrow.kind) {
            return Err(wrong_kind());
        }
        if !extra_admit(&args.row, vrow)
            || !version_readable_by(
                before,
                tables,
                readers,
                &args.row,
                storage_key,
                vrow,
                judged_place,
            )
        {
            return Err(not_shown(
                "a version named by replica.settle_versions is not shown to this caller",
            ));
        }
        first.get_or_insert(vrow);
        if args.keep == Some(id) {
            keep = Some((id, storage_key, vrow));
        }
    }

    let mut new_when = next_moment(before, &args.row, now);
    if let Some(first_row) = first {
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
    let mut new_seen = local_state.to_versions_seen();
    new_seen.record(machine, new_when);

    if let Some((keep_id, keep_src_key, keep_row)) = keep {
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
                .delete(mk);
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
            for (source, key) in companions(&args.row).into_iter().zip(companions(&vb_key)) {
                if let Some(row) = before.get(&source) {
                    bound = expect_as_now(bound, before, &key);
                    put_ops.push(Op::Put { key, row });
                }
            }
            for hash in before.blobs_of_row(&args.row) {
                use_blob_ops.push(Op::UseBlobFor {
                    key: vb_key.clone(),
                    hash,
                });
            }
        }

        let live_start = put_ops.len();
        bound = expect_as_now(bound, before, &args.row);
        put_ops.push(Op::Put {
            key: args.row.clone(),
            row: new_live_row.clone(),
        });

        // Migrate lineage, holders, and large bytes to `args.row` if the kept version came from beside.
        if keep_src_key != &args.row {
            for (source, key) in companions(keep_src_key)
                .into_iter()
                .zip(companions(&args.row))
            {
                if let Some(row) = before.get(&source) {
                    bound = expect_as_now(bound, before, &key);
                    put_ops.push(Op::Put { key, row });
                } else if let Some(old) = before.get(&key) {
                    bound = bound
                        .expect(key.clone(), Expected::Version(old.version()))
                        .delete(key);
                }
            }

            let keep_blobs: BTreeSet<BlobHash> =
                before.blobs_of_row(keep_src_key).into_iter().collect();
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

        let view = KindedView {
            inner: before,
            kinds: &tables.kinds,
        };
        let index = view.reindex(&args.row, &put_ops[live_start..], &bound);

        let mut removed_beside = let_go_set;
        removed_beside.insert(keep_id);
        let (mut bound, untouched) = delete_beside(before, bound, &beside_map, &removed_beside);
        let remaining_beside = untouched + usize::from(moved_old_live);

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

        bound = bound.and(index);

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

        let (mut bound, remaining_beside) = delete_beside(before, bound, &beside_map, &let_go_set);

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
