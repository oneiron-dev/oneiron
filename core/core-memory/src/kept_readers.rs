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
//! ABSENCE NEVER OPENS. A kept row names where it belongs through its conversation
//! (`core_rows::conversation::ConversationBody::within`): the room or private thread whose roster reads it, or none (a
//! person's own conversation at their home). Rosters are folded here from counted acts and never taken from a peer,
//! so a turn may land before its roster is folded. A kept row whose conversation is not here or does not read, or
//! names a roster that is not folded here, or whose place no roster here holds while its conversation names one, is
//! given to the Owner alone until that roster stands ([`given_to_the_owner_alone`]); only a row of a conversation
//! that names no roster is judged by place and band where no roster holds its place.
//!
//! A source of the four tables is judged at every place it is known by: where it stands here (as a kept row is,
//! above), and where the derived row's lineage MARK says it was read. A source that does not stand here (deleted,
//! erased, or not arrived on this machine yet) is judged by its mark alone, and only where a roster here holds the
//! mark's place. A mark that cannot say its place (an unknown reading), or a place no roster here holds while the
//! source is not here or names a roster, admits the Owner alone. It can NOT reach: a row of another table that names
//! no kept source; the band, place and holders rules beside it (it only narrows).

use crate::lineage::{Held, SourceMark};
use core_base::fingerprint::Id;
use core_rows::conversation::{ConversationBody, KEPT_TABLES, Within, conversation_of};
use core_rows::scope::{Moment, Place, Sight};
use core_rows::store::{Row, RowKey, View};
use core_scope::room::RoomRoster;
use core_scope::thread::PrivateThread;
use core_scope::{ScopeValue, TABLE_HOUSE_AGENTS, TABLE_ROOM, TABLE_THREAD};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;

/// One folded room or private-thread roster for a single reader.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct FoldedRoster {
    thread: bool,
    id: Option<Id>,
    place: Place,
    sights: Vec<Sight>,
}

/// The rosters of every room and private thread a view holds, folded for ONE reader once for a whole read (a page,
/// a search, a count) and only when a kept row or a row written from one is met: each roster's place, and the
/// windows it gives that reader (none for a roster row that does not read: it admits no one).
pub struct Rosters<'v> {
    view: &'v dyn View,
    reader: Id,
    folded: OnceCell<Arc<Vec<FoldedRoster>>>,
}

/// The bytes of roster bodies [`kept_sights`] keeps on one thread before it lets them go.
pub const SIGHTS_KEPT_BYTES: usize = 16 << 20;

/// The windows a roster body gives a reader, by the kind of roster (0 a room, 1 a private thread,
/// 2 a room where the reader is projected as an implicit house-room agent), the reader and the
/// body's exact bytes.
#[derive(Default)]
struct KeptSights {
    by_kind: [std::collections::HashMap<Id, std::collections::HashMap<Vec<u8>, Vec<Sight>>>; 3],
    bytes: usize,
}

thread_local! {
    static KEPT_SIGHTS: std::cell::RefCell<KeptSights> = std::cell::RefCell::new(KeptSights::default());
}

/// `fold`'s windows for `reader` over the roster body `body` of kind `kind`, kept on this thread ([`Rosters::folded`]).
fn kept_sights(kind: usize, reader: &Id, body: &[u8], fold: impl FnOnce() -> Vec<Sight>) -> Vec<Sight> {
    if let Some(sights) = KEPT_SIGHTS.with(|kept| kept.borrow().by_kind[kind].get(reader).and_then(|bodies| bodies.get(body)).cloned()) {
        return sights;
    }
    let sights = fold();
    KEPT_SIGHTS.with(|kept| {
        let mut kept = kept.borrow_mut();
        if kept.bytes.saturating_add(body.len()) > SIGHTS_KEPT_BYTES {
            *kept = KeptSights::default();
        }
        kept.bytes += body.len();
        kept.by_kind[kind].entry(*reader).or_default().insert(body.to_vec(), sights.clone());
    });
    sights
}

/// The view still verifies all three tables on every lookup. Only the decode of its
/// exact answer is shared, never a judgement about which roster is current.
#[derive(Default)]
struct DecodedRosters {
    by_reader: HashMap<(Id, Vec<u8>), Arc<Vec<FoldedRoster>>>,
    bytes: usize,
}

thread_local! {
    static DECODED: std::cell::RefCell<DecodedRosters> = Default::default();
}

fn decoded_rosters(reader: Id, bytes: Vec<u8>) -> Option<Arc<Vec<FoldedRoster>>> {
    DECODED.with(|cache| {
        let mut cache = cache.borrow_mut();
        let key = (reader, bytes);
        if let Some(hit) = cache.by_reader.get(&key) {
            return Some(Arc::clone(hit));
        }
        let folded = Arc::new(postcard::from_bytes::<Vec<FoldedRoster>>(&key.1).ok()?);
        let size = key.1.len() + std::mem::size_of::<Id>();
        if size <= SIGHTS_KEPT_BYTES {
            if cache.bytes + size > SIGHTS_KEPT_BYTES {
                *cache = DecodedRosters::default();
            }
            cache.bytes += size;
            cache.by_reader.insert(key, Arc::clone(&folded));
        }
        Some(folded)
    })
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

    /// Row m3-year-old-vault-answers-in-time: a read of a room folds the rosters again for each row it gives (each
    /// reader's rule makes its own `Rosters`), and the decode and fold of each roster body was a fifth of a post's
    /// cost. The windows a body gives a reader are a function of the body's bytes and the reader alone, so they are
    /// kept on this thread by the reader and the body's exact bytes; every roster row is still read from the view
    /// each time, so a roster that changed, came or went is folded as it stands. Let go whole past
    /// [`SIGHTS_KEPT_BYTES`].
    fn folded(&self) -> &[FoldedRoster] {
        self.folded.get_or_init(|| {
            // Row m3-hook-reads-flat-with-the-companies: every room and thread of the vault was read again for each
            // kept row a read gave (c01's page of 64 turns read about 143 rows more for each seat attached anywhere).
            // The fold is a function of those two tables and the reader alone, so it is kept beside the store by the
            // reader (`View::kept_from`) until either table changes; a view that keeps nothing folds as before.
            let what = [
                b"memory.kept_readers.folded.v3/".as_slice(),
                &self.reader.to_stored(),
            ]
            .concat();
            let tables = [TABLE_ROOM, TABLE_THREAD, TABLE_HOUSE_AGENTS];
            if let Some(kept) = self
                .view
                .kept_from(&what, &tables)
                .and_then(|bytes| decoded_rosters(self.reader, bytes))
            {
                return kept;
            }
            let rooms = self.view.scan(&TABLE_ROOM, b"").into_iter().map(|(k, r)| {
                let room_id = Id::from_stored(&k);
                let implicit = room_id.is_some_and(|id| {
                    core_scope::house_agents::contains(self.view, id, &self.reader)
                });
                let kind = if implicit { 2 } else { 0 };
                let sights = kept_sights(kind, &self.reader, &r.body, || {
                    RoomRoster::from_bytes(&r.body)
                        .map(|room| room.sights_of_with_implicit(&self.reader, implicit))
                        .unwrap_or_default()
                });
                FoldedRoster {
                    thread: false,
                    id: room_id,
                    place: r.place,
                    sights,
                }
            });
            let threads = self.view.scan(&TABLE_THREAD, b"").into_iter().map(|(k, r)| {
                let sights = kept_sights(1, &self.reader, &r.body, || {
                    PrivateThread::from_bytes(&r.body)
                        .map(|thread| thread.sights_of(&self.reader))
                        .unwrap_or_default()
                });
                FoldedRoster {
                    thread: true,
                    id: Id::from_stored(&k),
                    place: r.place,
                    sights,
                }
            });
            let folded: Vec<FoldedRoster> = rooms.chain(threads).collect();
            if let Ok(bytes) = postcard::to_allocvec(&folded) {
                self.view.keep_from(&what, &tables, &bytes);
            }
            Arc::new(folded)
        })
    }

    fn admits_moment(roster: &FoldedRoster, when: Moment) -> bool {
        roster.sights.iter().any(|s| s.window.contains(when))
    }

    fn judge(&self, place: &Place, when: Moment) -> Judged {
        let mut exact_or_thread = self
            .folded()
            .iter()
            .filter(|r| (r.thread && place.is_inside(&r.place)) || (!r.thread && r.place == *place))
            .peekable();
        if exact_or_thread.peek().is_none() {
            return Judged::NoRoster;
        }
        if exact_or_thread.all(|r| Self::admits_moment(r, when)) {
            Judged::Admits
        } else {
            Judged::Refuses
        }
    }

    fn judge_home(&self, person: Id, place: &Place) -> Judged {
        if self
            .folded()
            .iter()
            .any(|r| r.thread && place.is_inside(&r.place))
        {
            return Judged::Refuses;
        }
        if self
            .folded()
            .iter()
            .any(|r| !r.thread && r.place == *place)
        {
            return if self.reader == person {
                Judged::NoRoster
            } else {
                Judged::Refuses
            };
        }
        Judged::NoRoster
    }

    fn judge_within(&self, within: Within, place: &Place, when: Moment) -> Judged {
        let is_thread = matches!(within, Within::Thread(_));
        let target_id = match within {
            Within::Room(id) | Within::Thread(id) => id,
        };
        let Some(named) = self
            .folded()
            .iter()
            .find(|r| r.thread == is_thread && r.id == Some(target_id))
        else {
            return Judged::Refuses;
        };
        let place_covered = place.is_inside(&named.place)
            || self.folded().iter().any(|r| r.thread && place.is_inside(&r.place));
        if !place_covered {
            return Judged::NoRoster;
        }
        if !Self::admits_moment(named, when) {
            return Judged::Refuses;
        }
        let extra_ok = self
            .folded()
            .iter()
            .filter(|r| (r.thread && place.is_inside(&r.place)) || (!r.thread && r.place == *place))
            .all(|r| Self::admits_moment(r, when));
        if extra_ok {
            Judged::Admits
        } else {
            Judged::Refuses
        }
    }

    /// [`Self::judge`] for the kept row at `key`, written at `place` and `when`, by where its
    /// conversation says it belongs: `NoRoster` only for a person's own conversation at a place
    /// no roster holds (place and band judge it); a conversation that names a roster admits only
    /// where that roster (and any thread or exact-place room roster holding the place) admits the
    /// reader; one not here, not read, or naming a roster not folded here refuses (absence never
    /// opens).
    fn judge_kept_belongs(&self, kind: Belongs, place: &Place, when: Moment) -> Judged {
        match kind {
            Belongs::Home(person) => self.judge_home(person, place),
            Belongs::Roster(within) => match self.judge_within(within, place, when) {
                Judged::Admits => Judged::Admits,
                Judged::NoRoster | Judged::Refuses => Judged::Refuses,
            },
            Belongs::MissingRoster | Belongs::NoConversation => Judged::Refuses,
        }
    }

    fn judge_kept(&self, key: &RowKey, place: &Place, when: Moment) -> Judged {
        self.judge_kept_belongs(belongs(self.view, key), place, when)
    }
}

/// Where a kept row belongs, as a view holds its conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Belongs {
    /// Its conversation stands here and names no room and no thread, for `person`.
    Home(Id),
    /// Its conversation names a room or thread whose roster row stands here.
    Roster(Within),
    /// Its conversation names a room or thread whose roster row is not folded here.
    MissingRoster,
    /// Its conversation is not here or does not read.
    NoConversation,
}

fn belongs(view: &dyn View, key: &RowKey) -> Belongs {
    let conv = conversation_of(key)
        .and_then(|c| view.get(&c))
        .and_then(|c| c.read_in_form::<ConversationBody>().ok());
    match conv {
        None => Belongs::NoConversation,
        Some(c) => match c.within {
            None => Belongs::Home(c.person),
            Some(roster) if view.get(&roster_key(roster)).is_some() => Belongs::Roster(roster),
            Some(_) => Belongs::MissingRoster,
        },
    }
}

/// The key of the roster row a conversation names.
pub fn roster_key(within: Within) -> RowKey {
    match within {
        Within::Room(room) => RowKey::by_id(TABLE_ROOM, room),
        Within::Thread(thread) => RowKey::by_id(TABLE_THREAD, thread),
    }
}

/// True when the row at `key`, as `view` holds it, is given to the Owner alone because a roster it needs is not
/// folded here: a kept row that does not belong here yet (module doc), or a row whose lineage names a kept source that
/// does not (standing), or a kept source gone from here whose mark no roster here holds or cannot say its place. The
/// commit's two kept floors refuse a kept put whose act was served such a row. A row that is not here answers false
/// (the view that served it judged it); it can NOT say who else reads a row.
pub fn given_to_the_owner_alone(view: &dyn View, key: &RowKey) -> bool {
    let Some(row) = view.get(key) else { return false };
    let places = Rosters::of(view, Id::of(PURPOSE_NO_READER, &[]));
    let unrostered = |key: &RowKey, place: &Place| match belongs(view, key) {
        Belongs::Home(_) => false,
        Belongs::Roster(within) => {
            places.judge_within(within, place, Moment(0)) == Judged::NoRoster
        }
        Belongs::MissingRoster | Belongs::NoConversation => true,
    };
    if KEPT_TABLES.contains(&key.table) && unrostered(key, &row.place) {
        return true;
    }
    let Held::Lineage(lineage) = crate::lineage::lineage_held(view, key) else {
        return false;
    };
    lineage
        .sources
        .iter()
        .filter(|(source, _)| KEPT_TABLES.contains(&source.table))
        .any(|(source, mark)| match (view.get(source), mark) {
            (Some(stands), _) => unrostered(source, &stands.place),
            (None, SourceMark::Seen { place, .. }) => match belongs(view, source) {
                Belongs::Roster(within) => {
                    places.judge_within(within, place, Moment(0)) == Judged::NoRoster
                }
                Belongs::MissingRoster => true,
                Belongs::Home(_) => false,
                Belongs::NoConversation => places.judge(place, Moment(0)) == Judged::NoRoster,
            },
            (None, SourceMark::Unknown) => true,
        })
}

/// The purpose of the reader id [`given_to_the_owner_alone`] folds the rosters for: it asks only where they stand.
const PURPOSE_NO_READER: core_base::fingerprint::Purpose = core_base::fingerprint::Purpose::new("memory.kept_readers.places_only");

/// True when the reader of `own` may be given the row at `key`, as far as the rosters go: the row itself where it is
/// one of the four kept tables, and each source its lineage (`lineage`) names of the four tables (module doc). The
/// Owner (`core_scope::reader::owner_access`) passes at each place; a row that is not kept and names no kept source
/// passes. It never widens what the band, place and holders rules give.
pub fn roster_admits(rosters: &Rosters<'_>, own: &ScopeValue, key: &RowKey, row: &Row, lineage: &Held) -> bool {
    if rosters.reader != own.reader {
        return roster_admits(&Rosters::of(rosters.view, own.reader), own, key, row, lineage);
    }
    let own_row = !KEPT_TABLES.contains(&key.table) || core_scope::reader::owner_access(own, &row.place, row.stamp.when) || rosters.judge_kept(key, &row.place, row.stamp.when) != Judged::Refuses;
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
            let source_belongs = belongs(rosters.view, source);
            // The source where it stands is judged as a kept row is: by where its conversation says it belongs.
            let stands = standing.map(|(place, when)| {
                if owner(&place, when) {
                    Judged::Admits
                } else {
                    rosters.judge_kept_belongs(source_belongs, &place, when)
                }
            });
            stands != Some(Judged::Refuses)
                && marked.into_iter().all(|(place, when)| {
                    owner(&place, when)
                        || match source_belongs {
                            Belongs::Roster(within) => {
                                rosters.judge_within(within, &place, when) == Judged::Admits
                            }
                            Belongs::Home(person) => {
                                rosters.judge_home(person, &place) == Judged::NoRoster
                            }
                            Belongs::MissingRoster => false,
                            Belongs::NoConversation => {
                                rosters.judge(&place, when) == Judged::Admits
                            }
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
