//! Verbs for inspecting and settling concurrent versions of `WrittenApart::BothStand` rows:
//! - `replica.versions_beside`: a read under `memory.read`, listing every row with a version
//!   beside at the call's place and inside it (or for one named row), filtered to the versions
//!   this caller may read. A version of an entity with a text document comes with its words.
//! - `replica.settle_versions`: writes the kept version anew at the key with its FIRST writer kept
//!   in `stamp.who` (as `memory.open_held` does), drops the named `let_go` versions, and leaves
//!   any unnamed version (e.g. one that arrived meanwhile) standing beside. Also settles unseen
//!   edits standing beside a delete (either bringing one back or letting them go).
//!
//! Both verbs run through Gate-level steps in `core-gate` because they read `Judged.readers`
//! (and `settle_versions` writes pre-stamped ops preserving `stamp.who` and migrates blobs);
//! their `CoreVerbFn` stubs refuse with `gate.body_needs_handle`, matching `memory.open_held`.

use super::{effects, needs_handle, read, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::classes;
use core_decls::grant::powers;
use core_gate_read::view::{Reader, version_readable_by, version_text};
use core_pack::Tables;
use core_pack_api::{ActContext, Undo};
use core_replica::merge::later;
use core_replica::versions_beside::{
    TABLE_VERSION_BESIDE, VersionId, delete_mark_row_here, parse_version_beside_key, read_beside,
};
use core_rows::memory::EntityId;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub use core_replica::versions_beside::SettleVersionsArgs;

pub const VERSIONS_BESIDE: Name = Name::new("replica.versions_beside");
pub const SETTLE_VERSIONS: Name = Name::new("replica.settle_versions");

const F_VERSIONS_BESIDE_ARGS: &str = "replica.versions_beside_args";
const F_VERSIONS_BESIDE_SEEN: &str = "replica.versions_beside_seen";
const F_SETTLE_VERSIONS_ARGS: &str = "replica.settle_versions_args";
const F_SETTLE_VERSIONS_DONE: &str = "replica.settle_versions_done";

/// Input of `replica.versions_beside`: either one row, or every row with a version beside at the
/// call's place and inside it when `row` is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionsBesideArgs {
    #[serde(default)]
    pub row: Option<RowKey>,
}

/// One standing version of a row returned by `replica.versions_beside`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionEntry {
    pub id: VersionId,
    /// True when this version currently stands at the row's key; false when it stands beside
    /// (either beside a winning live version or beside a delete).
    pub at_key: bool,
    pub who: Id,
    pub machine: Id,
    pub moment: Moment,
    pub place: Place,
    pub body: Vec<u8>,
    /// The words of this version, where its kind is an entity with a text document: the text the row was put
    /// with, read at the version the row names. `None` for any other kind, for a row that names no text, where
    /// that text is not all on this machine, and for a caller who is not given the document.
    #[serde(default)]
    pub text: Option<String>,
}

/// All standing versions visible to the caller for one row that has a version beside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowVersions {
    pub key: RowKey,
    pub kind: Name,
    /// True when a delete currently outranks at `key` (every listed version stands beside it).
    #[serde(default)]
    pub deleted: bool,
    pub versions: Vec<VersionEntry>,
}

/// Output of `replica.versions_beside`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionsBesideSeen {
    pub rows: Vec<RowVersions>,
}

/// Output of `replica.settle_versions`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettleVersionsDone {
    pub row: RowKey,
    /// The new version id written at `row`, or `None` when the settle kept the row deleted.
    pub kept: Option<VersionId>,
    /// Number of versions still standing beside after this settle (e.g. one that arrived meanwhile).
    pub remaining_beside: usize,
}

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let copies = [effects::COPIES];
    vec![
        CoreVerb {
            decl: read(
                VERSIONS_BESIDE,
                F_VERSIONS_BESIDE_ARGS,
                F_VERSIONS_BESIDE_SEEN,
                powers::READ,
            ),
            run: versions_beside_stub,
        },
        CoreVerb {
            decl: write(
                SETTLE_VERSIONS,
                F_SETTLE_VERSIONS_ARGS,
                F_SETTLE_VERSIONS_DONE,
                classes::REVERSIBLE_WORK,
                Undo::ByVerb {
                    verb: SETTLE_VERSIONS,
                },
                &copies,
                &[],
                powers::WORK,
            ),
            run: settle_versions_stub,
        },
    ]
}

fn versions_beside_stub(
    _cx: &ActContext,
    _view: &dyn View,
    _input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    Err(needs_handle(
        &VERSIONS_BESIDE,
        "a whole view and readers",
        "core_gate::call::versions_beside_step",
    ))
}

fn settle_versions_stub(
    _cx: &ActContext,
    _view: &dyn View,
    _input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    Err(needs_handle(
        &SETTLE_VERSIONS,
        "a whole view, readers and pre-stamped ops",
        "core_gate::commit::plan_settle_versions",
    ))
}

/// Lists standing versions visible to `readers` for one row or for every row at/inside `act_place`
/// that has at least one visible version beside.
///
/// `extra_admit` allows the Gate to apply an active run-sight filter when present.
pub fn read_versions_beside(
    snapshot: &dyn View,
    tables: &Tables,
    readers: &[Reader],
    act_place: Place,
    args: &VersionsBesideArgs,
    extra_admit: impl Fn(&RowKey, &Row) -> bool,
) -> VersionsBesideSeen {
    let targets: Vec<RowKey> = match &args.row {
        Some(row) => vec![row.clone()],
        None => {
            let mut set = BTreeSet::new();
            for (bytes, _) in snapshot.scan(&TABLE_VERSION_BESIDE, &[]) {
                let vb_key = RowKey::new(TABLE_VERSION_BESIDE, bytes);
                if let Some((target, _)) = parse_version_beside_key(&vb_key) {
                    set.insert(target);
                }
            }
            set.into_iter().collect()
        }
    };
    let require_inside_place = args.row.is_none();
    let mut rows = Vec::new();
    for target in targets {
        let beside_raw = read_beside(snapshot, &target);
        if beside_raw.is_empty() {
            continue;
        }
        let mut visible_beside: Vec<(RowKey, VersionId, Row)> = beside_raw
            .into_iter()
            .filter(|(vb_key, _, vrow)| {
                (!require_inside_place || vrow.place.is_inside(&act_place))
                    && extra_admit(&target, vrow)
                    && version_readable_by(snapshot, tables, readers, &target, vb_key, vrow, None)
            })
            .collect();
        if visible_beside.is_empty() {
            continue;
        }
        visible_beside.sort_by(|(_, _, a), (_, _, b)| later(b, a));

        let live = snapshot.get(&target).filter(|lrow| {
            (!require_inside_place || lrow.place.is_inside(&act_place))
                && extra_admit(&target, lrow)
                && version_readable_by(snapshot, tables, readers, &target, &target, lrow, None)
        });
        let deleted =
            snapshot.get(&target).is_none() && delete_mark_row_here(snapshot, &target).is_some();
        let kind = live
            .as_ref()
            .map(|r| r.kind.clone())
            .unwrap_or_else(|| visible_beside[0].2.kind.clone());

        let words = |storage: &RowKey, row: &Row| {
            version_text(snapshot, tables, readers, &target, storage, row)
                .filter(|_| document_admitted(snapshot, &target, &extra_admit))
        };
        let mut versions = Vec::with_capacity(visible_beside.len() + usize::from(live.is_some()));
        if let Some(lrow) = live {
            versions.push(VersionEntry {
                id: VersionId::of_row(&lrow),
                at_key: true,
                who: lrow.stamp.who,
                machine: lrow.stamp.machine,
                moment: lrow.stamp.when,
                place: lrow.place,
                text: words(&target, &lrow),
                body: lrow.body,
            });
        }
        for (vb_key, vid, vrow) in visible_beside {
            versions.push(VersionEntry {
                id: vid,
                at_key: false,
                who: vrow.stamp.who,
                machine: vrow.stamp.machine,
                moment: vrow.stamp.when,
                place: vrow.place,
                text: words(&vb_key, &vrow),
                body: vrow.body,
            });
        }
        rows.push(RowVersions {
            key: target,
            kind,
            deleted,
            versions,
        });
    }
    VersionsBesideSeen { rows }
}

/// True when the Gate's own filter admits every edit of the document of the entity at `key`: an edit
/// it cuts withholds the text whole, as at `memory.open_held`.
fn document_admitted(
    snapshot: &dyn View,
    key: &RowKey,
    extra_admit: &impl Fn(&RowKey, &Row) -> bool,
) -> bool {
    Id::from_stored(&key.key).is_some_and(|id| {
        core_memory::document_rows(snapshot, EntityId(id))
            .iter()
            .all(|(key, row)| extra_admit(key, row))
    })
}

pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<VersionsBesideArgs>(Name::new(F_VERSIONS_BESIDE_ARGS));
    w.form::<VersionsBesideSeen>(Name::new(F_VERSIONS_BESIDE_SEEN));
    w.form::<SettleVersionsArgs>(Name::new(F_SETTLE_VERSIONS_ARGS));
    w.form::<SettleVersionsDone>(Name::new(F_SETTLE_VERSIONS_DONE));
}
