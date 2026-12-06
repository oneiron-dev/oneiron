//! Need G50, the read of a conversation's rows: a conversation, a session, a turn and a later message written at the
//! place of a room or a private thread are given only to a reader that room's or thread's ROSTER admits, and to the
//! Owner; and so is every row WRITTEN FROM one of them (a stub, a summary, a claim, a record whose lineage names it),
//! whether that source stands here or is gone. Memory's one read test (`crate::read`, every read of Memory's ends
//! there: its verbs, a body's view, a write's target, a lineage or mark row given where its row is) asks
//! [`roster_admits`] beside the place and band rule, and the index asks it before it scores, counts or cuts
//! (`crate::index`), so a sight of the whole world (a holder of vault-wide read, a Grant at a wider place) or of the
//! room around a thread never stands in for the roster. A reader it refuses is given the word of an absent row.
//!
//! The roster's own judge is Scope's rule (SP-3, SC4; `core_scope::RoomRoster::sights_of`,
//! `PrivateThread::sights_of`): the row was written inside one of the windows the membership gives the reader, from
//! the join on (or the whole history when they were added with it) until they left. What was written while a member
//! was in stays readable to them after they leave; nothing written after.
//!
//! A source of the four tables is judged at every place it is known by: where it stands here, and where the
//! derived row's lineage MARK says it was read. A source that does not stand here (deleted, erased, or not arrived
//! on this machine yet) is judged by its mark alone, and only where a roster here holds the mark's place: absence
//! never opens. A mark that cannot say its place (an unknown reading), or a place no roster here holds while the
//! source is not here, admits the Owner alone. It can NOT reach: a row of another table that names no kept source;
//! the band, place and holders rules beside it (it only narrows).

use crate::lineage::{Held, SourceMark};
use core_base::fingerprint::Id;
use core_rows::conversation::KEPT_TABLES;
use core_rows::scope::{Moment, Place, Sight};
use core_rows::store::{Row, RowKey, View};
use core_scope::room::RoomRoster;
use core_scope::thread::PrivateThread;
use core_scope::{ScopeValue, TABLE_ROOM, TABLE_THREAD};
use std::cell::OnceCell;

/// The rosters of every room and private thread a view holds, folded for ONE reader once for a whole read (a page,
/// a search, a count) and only when a kept row or a row written from one is met: each roster's place, and the
/// windows it gives that reader (none for a roster row that does not read: it admits no one).
pub struct Rosters<'v> {
    view: &'v dyn View,
    reader: Id,
    folded: OnceCell<Vec<(Place, Vec<Sight>)>>,
}

/// What the rosters say of one reader over a row written at one place and moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Judged {
    /// No roster here holds the place.
    NoRoster,
    /// Every roster that holds the place gives the reader a window that holds the moment.
    Admits,
    Refuses,
}

impl<'v> Rosters<'v> {
    /// The rosters `view` holds, for the reader `reader`. Hand it the store's snapshot (the base the Gate's view
    /// narrows), never a view that hides the roster tables: a roster the view does not give is not asked.
    pub fn of(view: &'v dyn View, reader: Id) -> Rosters<'v> {
        Rosters { view, reader, folded: OnceCell::new() }
    }

    fn folded(&self) -> &[(Place, Vec<Sight>)] {
        self.folded.get_or_init(|| {
            let rooms = self.view.scan(&TABLE_ROOM, b"").into_iter().map(|(_, r)| (r.place, RoomRoster::from_bytes(&r.body).map(|room| room.sights_of(&self.reader)).unwrap_or_default()));
            let threads = self.view.scan(&TABLE_THREAD, b"").into_iter().map(|(_, r)| (r.place, PrivateThread::from_bytes(&r.body).map(|thread| thread.sights_of(&self.reader)).unwrap_or_default()));
            rooms.chain(threads).collect()
        })
    }

    fn judge(&self, place: &Place, when: Moment) -> Judged {
        let mut holding = self.folded().iter().filter(|(at, _)| place.is_inside(at)).peekable();
        if holding.peek().is_none() {
            return Judged::NoRoster;
        }
        if holding.all(|(_, sights)| sights.iter().any(|s| s.window.contains(when))) { Judged::Admits } else { Judged::Refuses }
    }
}

/// True when the reader of `own` may be given the row at `key`, as far as the rosters go: the row itself where it is
/// one of the four kept tables, and each source its lineage (`lineage`) names of the four tables (module doc). The
/// Owner (`core_scope::reader::owner_access`) passes at each place; a row that is not kept and names no kept source
/// passes. It never widens what the band, place and holders rules give.
pub fn roster_admits(rosters: &Rosters<'_>, own: &ScopeValue, key: &RowKey, row: &Row, lineage: &Held) -> bool {
    if rosters.reader != own.reader {
        return roster_admits(&Rosters::of(rosters.view, own.reader), own, key, row, lineage);
    }
    let own_row = !KEPT_TABLES.contains(&key.table) || core_scope::reader::owner_access(own, &row.place, row.stamp.when) || rosters.judge(&row.place, row.stamp.when) != Judged::Refuses;
    own_row && sources_admit(rosters, own, row, lineage)
}

/// The half of [`roster_admits`] that judges the sources of `row`'s words alone (`lineage`): each source of the four
/// kept tables, where it stands and where its mark keeps it. For a row that is never kept itself (an edit of a
/// document, judged at its entity) and every caller of [`roster_admits`].
pub fn sources_admit(rosters: &Rosters<'_>, own: &ScopeValue, row: &Row, lineage: &Held) -> bool {
    if rosters.reader != own.reader {
        return sources_admit(&Rosters::of(rosters.view, own.reader), own, row, lineage);
    }
    let owner = |place: &Place, when: Moment| core_scope::reader::owner_access(own, place, when);
    let Held::Lineage(lineage) = lineage else { return true };
    lineage.sources.iter().filter(|(source, _)| KEPT_TABLES.contains(&source.table)).all(|(source, mark)| {
            let standing = rosters.view.get(source).map(|r| (r.place, r.stamp.when));
            let marked = match mark {
                SourceMark::Seen { place, written, .. } => Some((*place, *written)),
                SourceMark::Unknown => None,
            };
            if standing.is_none() && marked.is_none() {
                return owner(&row.place, row.stamp.when);
            }
            standing.into_iter().chain(marked).all(|(place, when)| {
                owner(&place, when)
                    || match rosters.judge(&place, when) {
                        Judged::Admits => true,
                        Judged::Refuses => false,
                        // A source that stands at no roster's place is judged by place and band, as the row itself;
                        // one that is not here is judged by no roster at all: absence never opens.
                        Judged::NoRoster => standing.is_some(),
                    }
            })
        })
}

/// [`roster_admits`] for the row at `key` as `view` holds it, with its lineage as it stands: what an index entry of
/// that row asks before it is scored, counted or given (`crate::index`, the Gate's view). A kept row, or a row
/// written from one, that is not here admits no one; any other row passes (the entry's own marks judge it).
pub fn roster_admits_row(view: &dyn View, own: &ScopeValue, key: &RowKey) -> bool {
    let lineage = crate::lineage::lineage_held(view, key);
    !names_kept(key, &lineage) || view.get(key).is_some_and(|row| roster_admits(&Rosters::of(view, own.reader), own, key, &row, &lineage))
}

/// True when the row at `key` is one of the four kept tables or its lineage names a source of them: the rows
/// [`roster_admits`] judges at all. A caller that pays a read for the judgement asks this first.
pub fn names_kept(key: &RowKey, lineage: &Held) -> bool {
    KEPT_TABLES.contains(&key.table) || matches!(lineage, Held::Lineage(lineage) if lineage.sources.keys().any(|source| KEPT_TABLES.contains(&source.table)))
}
