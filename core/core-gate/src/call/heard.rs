//! Need G2, the call door's part: what the core joins to the commit of an entry that hears, and the told marks.
//!
//! The core's cursor for a pack has two parts. The reader's place in THIS machine's feed (the Store's cursor,
//! `gate.hears.<pack>`) bounds what is read at a tick; it moves, by `Op::Acknowledge`, in the commit of the entry's
//! own batch. A TOLD MARK per row (`gate.heard`, keyed by the pack and the row's key) names the act that wrote the
//! version of the row the pack was told of (the row's `Stamp::basis`). The marks travel with the vault's rows,
//! so another machine knows what was told, and they say three things the feed cannot: whether a row is told for
//! the first time, whether a row that has gone was ever told (only then is its going told), and which rows the
//! entry wrote itself (their mark is written in the entry's own commit, so they are not told back to it).

use crate::kinds::{KIND_HEARD, TABLE_HEARD};
use crate::types::Origin;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_pack::Tables;
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, Op, RowKey, View, Want};

/// What the core joins to the commit that applies an entry that hears: so a stretch is done once, or not at all.
#[derive(Clone, Debug, Default)]
pub(crate) struct Heard {
    /// The told marks of the stretch: a put for each row told as standing, a delete for each told as gone.
    pub marks: Batch,
    /// The move of the pack's cursor past the stretch.
    pub acknowledge: Vec<Op>,
    /// Need ROOM-N3 (Design 12:33 + 14:01): kept rows of this stretch, each carrying its writer
    /// strictly from `row.stamp.who` and the room or private-thread roster it belongs to.
    pub rows: Vec<core_gate_read::types::HeardRow>,
}

/// True for the firing of the job that hears: the one origin that reaches its entry. Only `tick` makes it, with
/// an input the core made; a host's call, a body's call and a telling of an outcome are other origins.
pub(crate) fn is_hearing(tables: &Tables, origin: &Origin) -> bool {
    matches!(origin, Origin::Job { pack, job, .. } if tables.jobs.declared(job).is_some_and(|d| d.what.hears() && &d.owner == pack))
}

/// The fingerprint of a heard row's table and key, as it stands at the head of the keys of its told marks.
fn of_row(row: &RowKey) -> [u8; 33] {
    Id::of(
        crate::tick::PURPOSE_TICK,
        &[b"told mark", row.table.as_str().as_bytes(), &row.key],
    )
    .to_stored()
}

/// The key of the told mark of `row` for `pack`: a fingerprint of the row's table and key, then the pack's name.
/// It holds no byte of the row's own key (a pack's key may be the row's words), and the marks of one row stand
/// together, whoever the pack.
pub(crate) fn mark_key(pack: &Name, row: &RowKey) -> RowKey {
    RowKey::new(
        TABLE_HEARD,
        [&of_row(row)[..], pack.as_str().as_bytes()].concat(),
    )
}

/// The pack a told mark is kept for, from the mark's key.
fn pack_of(mark: &[u8]) -> Option<Name> {
    Name::parse(std::str::from_utf8(mark.get(33..)?).ok()?).ok()
}

/// The recording moment written on a reader's place in the feed when its pack was removed: the place is read as
/// none, and it no longer holds the feed back.
// TRIAL[cw2-g3-drop-cursor]: the Store's steps move a reader's place and have none that takes it away (`core_rows::store::Op`); built: the place stays, marked with this moment, until the step exists.
pub(crate) const DROPPED: core_rows::scope::Moment = core_rows::scope::Moment(0);

/// Every pack the catalogue names or a told mark is kept for.
pub(crate) fn packs_with_a_row_or_a_mark(view: &dyn View) -> std::collections::BTreeSet<Name> {
    let named = view
        .scan(&core_pack::TABLE_CATALOGUE, b"")
        .into_iter()
        .filter_map(|(key, _)| Name::parse(std::str::from_utf8(&key).ok()?).ok());
    named
        .chain(
            view.scan(&TABLE_HEARD, b"")
                .into_iter()
                .filter_map(|(key, _)| pack_of(&key)),
        )
        .collect()
}

/// The deletes of every told mark of `pack`: a pack that is removed keeps none.
pub(crate) fn marks_of(view: &dyn View, pack: &Name) -> Batch {
    let its = view
        .scan(&TABLE_HEARD, b"")
        .into_iter()
        .filter(|(key, _)| pack_of(key).as_ref() == Some(pack));
    its.fold(Batch::new(), |marks, (key, _)| {
        marks.delete(RowKey::new(TABLE_HEARD, key))
    })
}

/// For the batch of an ERASE (Memory's purge): the deletes of the told marks of the rows it takes away that no
/// stretch will make. The mark of an active pack that hears the row's kind stays until its next stretch tells it
/// that the row went, and leaves in that commit: the mark is what says, on every machine, that the pack was told
/// of the row. The mark of every other pack (switched off, removed, no longer hearing the kind) goes with the row,
/// in the purge's own commit: nothing of an erased row is left under the name of a pack that hears nothing. (A
/// row that is only deleted keeps the mark of a pack that is off: switched on again, it is told that the row went.)
pub(crate) fn marks_going_with(view: &dyn View, tables: &Tables, batch: &Batch) -> Batch {
    let mut marks = Batch::new();
    for want in &batch.wants {
        let Want::Delete(row) = want else { continue };
        let kind = view.get(row).map(|row| row.kind);
        for (key, _) in view.scan(&TABLE_HEARD, &of_row(row)) {
            let active = |pack: &Name| matches!(core_pack::read_row(view, pack), Ok(Some((_, row))) if row.state == core_pack::catalogue::PackState::Active);
            let will_be_told = pack_of(&key)
                .zip(kind.as_ref())
                .is_some_and(|(pack, kind)| {
                    active(&pack)
                        && tables
                            .hears
                            .get(&pack)
                            .is_some_and(|kinds| kinds.contains(kind))
                });
            if !will_be_told {
                marks = marks.delete(RowKey::new(TABLE_HEARD, key));
            }
        }
    }
    marks
}

/// What a told mark says of its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Told {
    /// The act that wrote the version of the row the pack was last told of (the row's `Stamp::basis`).
    pub basis: Id,
    /// The pack was told that this version of the row is archived: an archive is told once in the vault.
    pub archived: bool,
}

/// The told mark of `row` for `pack`, kept where the row is kept.
pub(crate) fn mark(pack: &Name, row: &RowKey, place: Place, told: Told) -> Draft {
    Draft::of(mark_key(pack, row), KIND_HEARD, place, &told)
}

/// What the pack was last told of `row`; `None`: it was never told of the row.
pub(crate) fn told(view: &dyn View, pack: &Name, row: &RowKey) -> Option<Told> {
    view.get(&mark_key(pack, row))?.read()
}

/// The marks for what the entry's own batch does to rows of kinds its pack hears, written in the same commit:
/// such a write is the entry's answer to what it heard, and is not told back to it. `basis` is the basis the
/// commit stamps its rows with.
// CHOICE[G2-own-writes]: the writes of the act that hears are not told to it; every other act's writes to a kind the pack hears are, the pack's own verbs included. The design's "every change in order from a cursor (a pack's feed)" (chapter 9, "Five ways a view is kept") is a view kept from changes; an entry woken by its own upkeep would never rest.
/// `stretch`: the marks of the stretch this act was handed. A row it was told of for the first time has its mark
/// among them and not yet in the Store; when the entry deletes that row in this same act, the mark goes too.
pub(crate) fn own_writes(
    view: &dyn View,
    tables: &Tables,
    pack: &Name,
    batch: &Batch,
    stretch: &Batch,
    basis: Id,
) -> Batch {
    let Some(kinds) = tables.hears.get(pack) else {
        return Batch::new();
    };
    let marked_now = |key: &RowKey| {
        stretch
            .wants
            .iter()
            .any(|want| matches!(want, Want::Put(draft) if draft.key == mark_key(pack, key)))
    };
    batch
        .wants
        .iter()
        .fold(Batch::new(), |marks, want| match want {
            Want::Put(draft) if kinds.contains(&draft.kind) => marks.put(mark(
                pack,
                &draft.key,
                draft.place,
                Told {
                    basis,
                    archived: false,
                },
            )),
            Want::Delete(key) if told(view, pack, key).is_some() || marked_now(key) => {
                marks.delete(mark_key(pack, key))
            }
            _ => marks,
        })
}
