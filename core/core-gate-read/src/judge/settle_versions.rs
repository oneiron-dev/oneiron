//! Power judgement for `replica.settle_versions`: whoever may write the row.
//!
//! The caller must be given every version named (`keep` and `let_go`), and must hold at the
//! row's place the power of the verb that wrote the version kept or one let go (from its receipt
//! named by `stamp.basis`); where that receipt is not on this machine, `memory.write`.

use super::{Power, ProvedActor};
use crate::types::{ReadState, Receipt};
use crate::view::{Reader, version_readable_by};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, powers};
use core_grant::Reach;
use core_pack_api::{InputRead, VerbDecl};
use core_replica::versions_beside::{
    SettleVersionsArgs, VersionBeside, VersionId, delete_mark_row_here, settle_kind_allowed,
    settle_table_allowed, table_has_settleable_kind, version_beside_key,
};
use core_rows::store::{Row, RowKey, View};

pub(crate) const SETTLE_VERSIONS: Name = Name::new("replica.settle_versions");
const TABLE_RECEIPT: Name = Name::new("gate.receipt");

fn find_version(read: &ReadState, row: &RowKey, id: VersionId) -> Option<(RowKey, Row)> {
    if let Some(live) = read.snapshot.get(row)
        && VersionId::of_row(&live) == id
    {
        return Some((row.clone(), live));
    }
    let vb_key = version_beside_key(row, id);
    let outer = read.snapshot.get(&vb_key)?;
    let body = outer.read_in_form::<VersionBeside>().ok()?;
    if body.key == *row && VersionId::of_row(&body.row) == id {
        Some((vb_key, body.row))
    } else {
        None
    }
}

fn power_that_wrote(read: &ReadState, version: &Row) -> Name {
    let receipt_key = RowKey::by_id(TABLE_RECEIPT, version.stamp.basis);
    if let Some(receipt_row) = read.snapshot.get(&receipt_key)
        && let Ok(receipt) = receipt_row.read_in_form::<Receipt>()
        && let Some(entry) = read.tables.verbs.get(&receipt.verb)
    {
        return entry.decl.power.clone();
    }
    powers::WORK
}

fn wrong_shape() -> Refusal {
    Refusal::new(
        core_memory::words::WRONG_SHAPE,
        "replica.settle_versions applies only to declared BothStand non-Record kinds",
    )
}

pub(super) fn judge_call(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    input: &InputRead,
) -> Result<Power, Refusal> {
    if verb.name != SETTLE_VERSIONS || !super::registered_core_verb(read, verb, &powers::WORK) {
        return super::judge_power(read, verb, actor, for_whom, &input.place);
    }
    let args: SettleVersionsArgs = postcard::from_bytes(&input.args).map_err(|_| {
        Refusal::new(
            super::words::INPUT_UNREADABLE,
            "the arguments of replica.settle_versions do not decode",
        )
    })?;
    if !settle_table_allowed(&args.row.table) {
        return Err(Refusal::new(
            core_memory::words::NOT_SHOWN,
            "replica.settle_versions does not apply to core or system tables",
        ));
    }
    if !table_has_settleable_kind(&read.tables.kinds, &args.row.table) {
        return Err(wrong_shape());
    }
    if let Some(live) = read.snapshot.get(&args.row)
        && !settle_kind_allowed(&read.tables.kinds, &args.row.table, &live.kind)
    {
        return Err(wrong_shape());
    }
    let standing_delete = delete_mark_row_here(&read.snapshot, &args.row);
    if let Some((ref mk, ref mrow)) = standing_delete
        && mk.table == core_memory::shapes::TABLE_MARK
        && let Some(k) = mrow
            .read::<core_memory::Mark>()
            .and_then(|m| m.kept_kind().cloned())
        && !settle_kind_allowed(&read.tables.kinds, &args.row.table, &k)
    {
        return Err(wrong_shape());
    }
    let mut found = Vec::with_capacity(args.let_go.len() + usize::from(args.keep.is_some()));
    for id in args.keep.into_iter().chain(args.let_go) {
        let Some((storage_key, version_row)) = find_version(read, &args.row, id) else {
            return super::judge_power(read, verb, actor, for_whom, &input.place);
        };
        if !settle_kind_allowed(&read.tables.kinds, &args.row.table, &version_row.kind) {
            return Err(wrong_shape());
        }
        found.push((storage_key, version_row));
    }

    // The row's place is the kept version's place (or the first let-go version's when keeping a delete).
    let Some((_, first)) = found.first() else {
        return super::judge_power(read, verb, actor, for_whom, &input.place);
    };
    let row_place = first.place;
    let holders = super::holders_of(actor, for_whom);
    let Some(readers) = holders
        .iter()
        .map(|h| super::reader_at(read, h, &row_place))
        .collect::<Option<Vec<Reader>>>()
    else {
        return super::judge_power(read, verb, actor, for_whom, &input.place);
    };

    // Preserve candidate order. The first success or, failing that, the final refusal wins.
    let mut candidate_powers = Vec::new();
    for (_, version) in found.iter().chain(standing_delete.iter()) {
        let name = power_that_wrote(read, version);
        if !candidate_powers.contains(&name) {
            candidate_powers.push(name);
        }
    }

    // Every named version must be readable by the caller (for an undeclared plain table, holding
    // a candidate write power at that version's place also admits reading its own place, provided
    // readers/holders/lineage admit the caller).
    let mut last_err: Option<Refusal> = None;
    for power_name in &candidate_powers {
        match super::judge_power_under(
            read,
            verb,
            power_name,
            Reach::At(row_place),
            actor,
            for_whom,
            &row_place,
        ) {
            Ok(power) => {
                let all_shown = found.iter().all(|(storage_key, vrow)| {
                    let judged_place_admits = vrow.place.is_inside(&row_place)
                        || super::judge_power_under(
                            read,
                            verb,
                            power_name,
                            Reach::At(vrow.place),
                            actor,
                            for_whom,
                            &vrow.place,
                        )
                        .is_ok();
                    version_readable_by(
                        &read.snapshot,
                        &read.tables,
                        &readers,
                        &args.row,
                        storage_key,
                        vrow,
                        judged_place_admits.then_some(vrow.place),
                    )
                });
                if all_shown {
                    return Ok(power);
                }
                last_err = Some(Refusal::new(
                    core_memory::words::NOT_SHOWN,
                    "a version named by replica.settle_versions is not shown to this caller",
                ));
            }
            Err(r) => {
                last_err = Some(r);
            }
        }
    }
    Err(last_err.expect("nonempty candidates all refused"))
}
