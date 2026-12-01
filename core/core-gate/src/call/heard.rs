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
}

/// True for the firing of the job that hears: the one origin that reaches its entry. Only `tick` makes it, with
/// an input the core made; a host's call, a body's call and a telling of an outcome are other origins.
pub(crate) fn is_hearing(tables: &Tables, origin: &Origin) -> bool {
    matches!(origin, Origin::Job { pack, job, .. } if tables.jobs.declared(job).is_some_and(|d| d.what.hears() && &d.owner == pack))
}

pub(crate) fn mark_key(pack: &Name, row: &RowKey) -> RowKey {
    let key = [pack.as_str().as_bytes(), &[0], row.table.as_str().as_bytes(), &[0], &row.key].concat();
    RowKey::new(TABLE_HEARD, key)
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
pub(crate) fn own_writes(view: &dyn View, tables: &Tables, pack: &Name, batch: &Batch, basis: Id) -> Batch {
    let Some(kinds) = tables.hears.get(pack) else { return Batch::new() };
    batch.wants.iter().fold(Batch::new(), |marks, want| match want {
        Want::Put(draft) if kinds.contains(&draft.kind) => marks.put(mark(pack, &draft.key, draft.place, Told { basis, archived: false })),
        Want::Delete(key) if told(view, pack, key).is_some() => marks.delete(mark_key(pack, key)),
        _ => marks,
    })
}
