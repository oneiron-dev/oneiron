//! A room's turns by time, written at post (row hole-room-read-flat), so a read of a room costs what it returns, not
//! the room's length. Under the conversation's kept key, `/index`: the marker (the index is complete: every turn of
//! the room has its rows), and four families of rows that hold ids and moments, no word of content:
//! `/a/` the turns oldest first (the moment, then the id), `/d/` the same turns newest first (both inverted, so a
//! forward range reads from the newest), `/s/` each turn under its session, `/m/` each message, naming its turn.
//! Each row stands at its own turn's (or message's) place, so it is shown where that row is; a read confirms every
//! turn it takes from the index by a point read of the turn itself, so a row of the index never widens a read.
//! A room written before the index has no marker: it is read whole, as before, and its index is completed by adding
//! rows only, once, in its next post ([`complete`]).
//!
//! BY PLACE (row thread-read-flat): the same turns again under `talk.room.by_place`, `/by_place`, in one family for
//! each place a turn was written at (the room's, a private thread's), each row at its turn's place, and `/q/` one row
//! naming each such place. A read walks only the families of the places that hold its act's place, merged by time,
//! so at a private thread's place it reads the thread's turns and never steps over the trunk's. A room indexed
//! before it (its marker absent) is read by the room's one family as before, and completed in the same way at its
//! next post ([`complete_by_place`]).

use super::{Held, Read, ReadAsk, Sight, StandingTurn, page_refused, seen_by};
use crate::body::carrier::requests_named;
use crate::body::{Call, done};
use crate::forms::{End, Message, RoomAfter, RoomFrom, RoomOrder, Turn, TurnMark};
use crate::kept_forms::{
    conversation_of, conversation_row_key, conversation_row_key_in, message_ended_of, message_of,
    message_row_key_in, turn_of_in, turn_row_key, turn_row_key_in,
};
use crate::kinds;
use crate::turn_plan::{PostPlan, WrittenOn};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::{ConversationId, TABLE_MESSAGE};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View, Want};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

const OLDEST: u8 = b'a';
const NEWEST: u8 = b'd';
const SESSION: u8 = b's';
const MESSAGE: u8 = b'm';
/// Each thread turn under its thread's anchor, and each turn under the turn it follows (row
/// m3-talk-other-verbs-flat-in-old-vault), both oldest first: a thread's, a turn's replies' and a thread's turn models'
/// reads cost what they return. Complete under the marker [`links_marker_key`].
const THREAD: u8 = b't';
const PARENT: u8 = b'f';
/// One complete reply per author under each thread, independent of the number of replies.
const PARTICIPANT: u8 = b'p';
/// Each answer posted with `once_for` under the turn it answers once (q117 of row m3-talk-other-verbs-flat-in-old-vault):
/// one row per answering turn, keyed by the asked turn and the answering turn, so two machines' answers never write over
/// each other and a post's first answer reads the answers to its turn alone. Complete under the same marker.
const ONCE: u8 = b'o';
/// With no head row, how many of the newest turns are walked for one that moves a head before the trunk is walked by
/// parent ([`Points::head_unset`]), and the most trunk turns walked so before the walk newest first takes over.
const HEAD_WALK: usize = 8;
const HEAD_TRUNK: usize = 256;

fn base(room: Id) -> Vec<u8> {
    [conversation_row_key(room).key.as_slice(), b"/index"].concat()
}

/// The marker of a complete index: written once, by a new room's first post or by the post that completes it.
pub(super) fn marker_key(room: Id) -> RowKey {
    RowKey::new(kinds::ROOM_INDEX, base(room))
}

/// The marker of complete families by thread and by parent: written once, by a new room's first post or by the post that
/// completes them ([`complete_links`]).
pub(super) fn links_marker_key(room: Id) -> RowKey {
    RowKey::new(
        kinds::ROOM_INDEX,
        [base(room).as_slice(), b"/links"].concat(),
    )
}

pub(super) fn participants_marker_key(room: Id) -> RowKey {
    RowKey::new(
        kinds::ROOM_INDEX,
        [base(room).as_slice(), b"/participants"].concat(),
    )
}

fn participant_prefix(room: Id, root: Id) -> Vec<u8> {
    [family(room, PARTICIPANT).as_slice(), &root.to_stored()].concat()
}

pub(super) fn participant_key(room: Id, root: Id, author: Id) -> RowKey {
    RowKey::new(
        kinds::ROOM_INDEX,
        [
            participant_prefix(room, root).as_slice(),
            &author.to_stored(),
        ]
        .concat(),
    )
}

pub(super) fn participant_row(
    room: Id,
    place: Place,
    root: Id,
    author: Id,
    turn_id: Id,
) -> Result<Draft, Refusal> {
    naming(participant_key(room, root, author).key, place, turn_id)
}

/// The first public thread post covers all threads in the room. Its own reply may
/// already supply one of the keys that a previous reply would otherwise add.
pub(super) fn complete_participants(
    call: &Call<'_>,
    read: &Read,
    room: Id,
    place: Place,
    mut batch: Batch,
) -> Result<Batch, Refusal> {
    let conv = conversation_of(room);
    let mut standing = BTreeSet::new();
    if !read.standing.turns.is_empty() {
        let prefix = family_in(conv, PARTICIPANT);
        let rows = call.view.scan(&kinds::ROOM_INDEX, &prefix);
        standing.extend(
            rows.into_iter()
                .filter(|(_, row)| row.place == place)
                .map(|(key, _)| key),
        );
        for want in &batch.wants {
            if let Want::Put(draft) = want
                && draft.place == place
                && draft.key.table == kinds::ROOM_INDEX
                && draft.key.key.starts_with(&prefix)
            {
                standing.insert(draft.key.key.clone());
            }
        }
    }
    for turn in &read.standing.turns {
        let Some(root) = turn.row.thread else {
            continue;
        };
        if turn.end != End::Complete || read.standing.unseen.contains(&turn.id) {
            continue;
        }
        if read.turn_place(call, conv, turn.id) == Some(place) {
            let draft = participant_row(room, place, root, turn.row.author, turn.id)?;
            batch = add_once(&mut standing, batch, draft);
        }
    }
    let marker = participants_marker_key(room);
    Ok(batch
        .expect(marker.clone(), Expected::Absent)
        .put(Draft::new(
            marker,
            kinds::ROOM_INDEX,
            place,
            Vec::from(*b"indexed by participant"),
        )))
}

fn link_prefix(room: Id, f: u8, of: Id) -> Vec<u8> {
    [family(room, f).as_slice(), &of.to_stored()].concat()
}

/// The rows of one turn in the families by thread and by parent, at the turn's place.
pub(super) fn link_rows(
    room: Id,
    place: Place,
    turn: &Turn,
    id: Id,
) -> Result<Vec<Draft>, Refusal> {
    [
        turn.thread.map(|anchor| (THREAD, anchor)),
        turn.follows.map(|parent| (PARENT, parent)),
        turn.once_for.map(|once| (ONCE, once.turn)),
    ]
    .into_iter()
    .flatten()
    .map(|(f, of)| {
        naming(
            [
                link_prefix(room, f, of).as_slice(),
                &time_suffix(OLDEST, turn.at, id),
            ]
            .concat(),
            place,
            id,
        )
    })
    .collect()
}

/// The families by thread and by parent of a room this act is shown no marker of, completed in the batch of a post by
/// ADDING rows only (each turn this act read, at its own row's place), and the marker at the post's place.
pub(super) fn complete_links(
    call: &Call<'_>,
    read: &Read,
    room: Id,
    place: Place,
    mut batch: Batch,
) -> Result<Batch, Refusal> {
    let conv = conversation_of(room);
    let standing: BTreeSet<Vec<u8>> = [THREAD, PARENT, ONCE]
        .into_iter()
        .flat_map(|f| call.view.scan(&kinds::ROOM_INDEX, &family_in(conv, f)))
        .map(|(key, _)| key)
        .collect();
    for turn in read
        .standing
        .turns
        .iter()
        .filter(|t| !read.standing.unseen.contains(&t.id))
    {
        let Some(at) = read.turn_place(call, conv, turn.id) else {
            continue;
        };
        for draft in link_rows(room, at, &turn.row, turn.id)? {
            if !standing.contains(&draft.key.key) {
                batch = batch.put(draft);
            }
        }
    }
    Ok(batch
        .expect(
            links_marker_key(room),
            core_pack_api::rows::store::Expected::Absent,
        )
        .put(Draft::new(
            links_marker_key(room),
            kinds::ROOM_INDEX,
            place,
            Vec::from(*b"indexed by link"),
        )))
}

fn family(room: Id, f: u8) -> Vec<u8> {
    family_in(conversation_of(room), f)
}

/// [`family`] of a room whose conversation is known: its id is hashed once for all a read asks.
fn family_in(conv: ConversationId, f: u8) -> Vec<u8> {
    let of = conversation_row_key_in(conv).key;
    [of.as_slice(), b"/index/", &[f], b"/"].concat()
}

/// A turn's place in a family's order: its moment and id (both inverted newest first).
fn time_suffix(f: u8, at: Moment, turn: Id) -> [u8; 41] {
    let (at, id) = match f {
        NEWEST => (!at.0, turn.to_stored().map(|b| !b)),
        _ => (at.0, turn.to_stored()),
    };
    let mut out = [0u8; 41];
    out[..8].copy_from_slice(&at.to_be_bytes());
    out[8..].copy_from_slice(&id);
    out
}

fn by_time(room: Id, f: u8, at: Moment, turn: Id) -> Vec<u8> {
    [family(room, f).as_slice(), &time_suffix(f, at, turn)].concat()
}

const PURPOSE_PLACE: core_pack_api::base::fingerprint::Purpose =
    core_pack_api::base::fingerprint::Purpose::new("talk.room.by_place");

fn by_place_base(room: Id) -> Vec<u8> {
    [conversation_row_key(room).key.as_slice(), b"/by_place"].concat()
}

/// The marker of a complete index by place: written once, by a new room's first post or by the post that completes it.
pub(super) fn place_marker_key(room: Id) -> RowKey {
    RowKey::new(kinds::ROOM_BY_PLACE, by_place_base(room))
}

/// A place's fingerprint, as its families are keyed.
fn place_print(place: &Place) -> Result<[u8; 33], Refusal> {
    let bytes = postcard::to_allocvec(place)
        .map_err(|e| super::form_refused("the room's index by place", e))?;
    Ok(Id::of(PURPOSE_PLACE, &[bytes.as_slice()]).to_stored())
}

fn places_prefix(room: Id) -> Vec<u8> {
    [by_place_base(room).as_slice(), b"/q/"].concat()
}

/// The row that names a place whose turns have a family: it stands at that place.
pub(super) fn place_key(room: Id, place: &Place) -> Result<RowKey, Refusal> {
    Ok(RowKey::new(
        kinds::ROOM_BY_PLACE,
        [places_prefix(room).as_slice(), &place_print(place)?].concat(),
    ))
}

pub(super) fn place_row(room: Id, place: Place) -> Result<Draft, Refusal> {
    let body = postcard::to_allocvec(&place)
        .map_err(|e| super::form_refused("the room's index by place", e))?;
    Ok(Draft::new(
        place_key(room, &place)?,
        kinds::ROOM_BY_PLACE,
        place,
        body,
    ))
}

/// The base of a place's families: `<base>/p/<place>/`, each family under it as `<f>/`.
fn place_families(room: Id, print: &[u8]) -> Vec<u8> {
    [by_place_base(room).as_slice(), b"/p/", print, b"/"].concat()
}

/// The two rows of one turn in its place's families (oldest and newest first), at the turn's place.
pub(super) fn place_turn_rows(
    room: Id,
    place: Place,
    at: Moment,
    turn: Id,
) -> Result<Vec<Draft>, Refusal> {
    let base = place_families(room, &place_print(&place)?);
    let body = postcard::to_allocvec(&turn)
        .map_err(|e| super::form_refused("the room's index by place", e))?;
    Ok([OLDEST, NEWEST]
        .into_iter()
        .map(|f| {
            Draft::new(
                RowKey::new(
                    kinds::ROOM_BY_PLACE,
                    [base.as_slice(), &[f], b"/", &time_suffix(f, at, turn)].concat(),
                ),
                kinds::ROOM_BY_PLACE,
                place,
                body.clone(),
            )
        })
        .collect())
}

/// The index by place of a room this act is shown no marker of, completed in the batch of a post by ADDING rows only:
/// each turn this act read in its place's families, the row naming each place (and the post's own), each at its own
/// row's place, and the marker at the post's place. A new room's first post writes the marker and its place's row.
/// Every place `outer` such that `place.is_inside(&outer)` (at most 8 places across the 3 axes).
fn covering_places(place: Place) -> Vec<Place> {
    use core_pack_api::rows::scope::Axis;
    let choices = |axis: Axis| match axis {
        Axis::Whole => vec![Axis::Whole],
        Axis::One(id) => vec![Axis::One(id), Axis::Whole],
    };
    let mut out = Vec::new();
    for facet in choices(place.facet) {
        for relationship in choices(place.relationship) {
            for project in choices(place.project) {
                out.push(Place {
                    world: place.world,
                    facet,
                    relationship,
                    project,
                });
            }
        }
    }
    out
}

fn add_once(standing: &mut BTreeSet<Vec<u8>>, batch: Batch, draft: Draft) -> Batch {
    if standing.insert(draft.key.key.clone()) {
        batch.put(draft)
    } else {
        batch
    }
}

pub(super) fn complete_by_place(
    call: &Call<'_>,
    read: &Read,
    room: Id,
    place: Place,
    mut batch: Batch,
) -> Result<Batch, Refusal> {
    let conv = conversation_of(room);
    let mut turns_with_place = Vec::new();
    let mut places = BTreeSet::from([place]);
    for turn in read
        .standing
        .turns
        .iter()
        .filter(|t| !read.standing.unseen.contains(&t.id))
    {
        let Some(at) = read.turn_place(call, conv, turn.id) else {
            continue;
        };
        places.insert(at);
        turns_with_place.push((at, turn));
    }
    // Check only the places this act is indexing (never scan another disjoint place, such as a
    // private thread's family under `by_place_base(room)`).
    let mut standing: BTreeSet<Vec<u8>> = BTreeSet::new();
    for at in &places {
        let key = place_key(room, at)?;
        if call.view.get(&key).is_some() {
            standing.insert(key.key);
        }
        let print = place_print(at)?;
        for (key, _) in call
            .view
            .scan(&kinds::ROOM_BY_PLACE, &place_families(room, &print))
        {
            standing.insert(key);
        }
    }
    batch = add_once(&mut standing, batch, place_row(room, place)?);
    for (at, turn) in turns_with_place {
        batch = add_once(&mut standing, batch, place_row(room, at)?);
        for draft in place_turn_rows(room, at, turn.row.at, turn.id)? {
            batch = add_once(&mut standing, batch, draft);
        }
    }
    Ok(batch
        .expect(
            place_marker_key(room),
            core_pack_api::rows::store::Expected::Absent,
        )
        .put(Draft::new(
            place_marker_key(room),
            kinds::ROOM_BY_PLACE,
            place,
            Vec::from(*b"indexed by place"),
        )))
}

/// The moment and the turn of a row in a family kept oldest first, from what follows the family's prefix in its key
/// ([`time_suffix`]).
fn of_time_suffix(suffix: &[u8]) -> Option<(Moment, Id)> {
    let (at, turn) = suffix.split_first_chunk::<8>()?;
    Some((Moment(u64::from_be_bytes(*at)), Id::from_stored(turn)?))
}

/// The root is already in the post's read. For replies the index supplies one
/// candidate per author, never proof that the turn still stands at this place.
pub(super) fn thread_participants_for_post(
    call: &Call<'_>,
    read: &Read,
    room: Id,
    place: Place,
    root: Id,
    author: Id,
) -> (BTreeSet<Id>, bool) {
    let conv = conversation_of(room);
    let here = |id| {
        call.view
            .get(&turn_row_key_in(conv, id))
            .is_some_and(|row| row.place == place)
    };
    if !crate::room_index_written()
        || call
            .view
            .get(&participants_marker_key(room))
            .is_none_or(|row| row.place != place)
    {
        return (
            super::standing_participants(read, room, root, author, here),
            false,
        );
    }
    let mut authors = BTreeSet::new();
    if let Some(&i) = read.shown.get(&root) {
        let anchor = &read.standing.turns[i];
        if anchor.row.author != author
            && anchor.row.room == room
            && (anchor.end == End::Complete
                || answer_end(call, room, root, anchor.row.end) == End::Complete)
            && here(root)
        {
            authors.insert(anchor.row.author);
        }
    }
    let reply = |id| {
        let row = call
            .view
            .get(&turn_row_key_in(conv, id))
            .filter(|r| r.place == place)?;
        let (turn, ..) = turn_of_in(&row, room, conv)?;
        (turn.room == room && turn.thread == Some(root)).then_some(turn)
    };
    let mut author_indexed = false;
    let mut missing = BTreeSet::new();
    let prefix = participant_prefix(room, root);
    for (key, row) in call.view.scan(&kinds::ROOM_INDEX, &prefix) {
        if row.place != place {
            continue;
        }
        let Some(candidate) = key.get(prefix.len()..).and_then(Id::from_stored) else {
            continue;
        };
        if candidate == author {
            author_indexed = true;
            continue;
        }
        // A confirmed root author needs no second message history to qualify.
        if let Some(id) = row.read::<Id>()
            && let Some(turn) = reply(id)
            && turn.author == candidate
            && (authors.contains(&candidate)
                || answer_end(call, room, id, turn.end) == End::Complete)
        {
            authors.insert(candidate);
        } else if !authors.contains(&candidate) {
            missing.insert(candidate);
        }
    }
    // One walk for all erased representatives, only on a miss.
    if !missing.is_empty()
        && let Some(ids) = thread_reply_ids(call, room, root)
    {
        for id in ids {
            if let Some(turn) = reply(id)
                && missing.contains(&turn.author)
                && answer_end(call, room, id, turn.end) == End::Complete
            {
                authors.insert(turn.author);
                missing.remove(&turn.author);
                if missing.is_empty() {
                    break;
                }
            }
        }
    }
    (authors, author_indexed)
}

/// Candidate replies for a post. The index supplies ids only; the writer must see each turn.
pub(super) fn thread_reply_ids(call: &Call<'_>, room: Id, root: Id) -> Option<Vec<Id>> {
    call.view.get(&links_marker_key(room))?;
    let rows = call
        .view
        .scan(&kinds::ROOM_INDEX, &link_prefix(room, THREAD, root));
    Some(
        rows.into_iter()
            .filter_map(|(_, row)| row.read::<Id>())
            .collect(),
    )
}

/// The place of the room's marker, and each reply's thread, moment and id.
type Replies = (Place, Vec<(Id, Moment, Id)>);

/// The replies that stand at the places that hold the act's place, by the family by thread: each one's thread, moment
/// and id. Beside them the place of the room's marker, the trunk's. `None`: this act is shown no marker of the family.
/// A row names a turn; whether this act is shown the turn is a point read's to say.
pub(super) fn thread_replies(call: &Call<'_>, room: Id) -> Option<Replies> {
    let trunk = call.view.get(&links_marker_key(room))?.place;
    let prefix = family(room, THREAD);
    let rows = call.view.scan(&kinds::ROOM_INDEX, &prefix);
    let replies = rows
        .iter()
        .filter(|(_, row)| call.cx.place.is_inside(&row.place))
        .filter_map(|(key, _)| {
            let (thread, suffix) = key.get(prefix.len()..)?.split_first_chunk::<33>()?;
            let (at, reply) = of_time_suffix(suffix)?;
            Some((Id::from_stored(thread)?, at, reply))
        });
    Some((trunk, replies.collect()))
}

/// The turns of the room at each place of their own, a private thread's: every place the index names but the trunk's
/// (where no marker says that one, but those that hold the act's place). Named alone, as [`thread_replies`] names its.
pub(super) fn turns_apart(call: &Call<'_>, room: Id, trunk: Option<Place>) -> Vec<(Moment, Id)> {
    let places = call.view.scan(&kinds::ROOM_BY_PLACE, &places_prefix(room));
    let apart = places
        .iter()
        .filter_map(|(_, row)| postcard::from_bytes::<Place>(&row.body).ok())
        .filter(|place| trunk.map_or(!call.cx.place.is_inside(place), |trunk| *place != trunk));
    let families = apart.filter_map(|place| Some(place_families(room, &place_print(&place).ok()?)));
    families
        .flat_map(|families| {
            let prefix = [families.as_slice(), &[OLDEST], b"/"].concat();
            let rows = call.view.scan(&kinds::ROOM_BY_PLACE, &prefix);
            let turns = rows
                .iter()
                .filter_map(|(key, _)| of_time_suffix(key.get(prefix.len()..)?));
            turns.collect::<Vec<_>>()
        })
        .collect()
}

/// The turn a message of the room's trunk or of a thread there stands in, as the family by message names it.
pub(in crate::body) fn turn_of_message(call: &Call<'_>, room: Id, message: Id) -> Option<Id> {
    let key = [family(room, MESSAGE).as_slice(), &message.to_stored()].concat();
    let row = call.view.get(&RowKey::new(kinds::ROOM_INDEX, key))?;
    postcard::from_bytes(&row.body).ok()
}

/// The families a read walks: the room's one (an index written before the index by place), or one for each place
/// that holds the act's place.
struct Families {
    kind: core_pack_api::base::register::Name,
    bases: Vec<Vec<u8>>,
}

impl Families {
    fn of_conv(call: &Call<'_>, conv: ConversationId) -> Families {
        let conv_key = conversation_row_key_in(conv).key;
        let bp_base = [conv_key.as_slice(), b"/by_place"].concat();
        if call
            .view
            .get(&RowKey::new(kinds::ROOM_BY_PLACE, bp_base.clone()))
            .is_none()
        {
            return Families {
                kind: kinds::ROOM_INDEX,
                bases: vec![[conv_key.as_slice(), b"/index/"].concat()],
            };
        }
        // Point-read only the places that hold `call.cx.place` (at most 8), so a trunk post or
        // read at `room.place` never touches a private thread's `/q/` row at its disjoint place.
        let q_prefix = [bp_base.as_slice(), b"/q/"].concat();
        let mut bases = Vec::new();
        for outer in covering_places(call.cx.place) {
            let Ok(outer_print) = place_print(&outer) else {
                continue;
            };
            let key = RowKey::new(
                kinds::ROOM_BY_PLACE,
                [q_prefix.as_slice(), &outer_print].concat(),
            );
            let Some(row) = call.view.get(&key) else {
                continue;
            };
            let Ok(at) = postcard::from_bytes::<Place>(&row.body) else {
                continue;
            };
            if call.cx.place.is_inside(&at) {
                let print = if at == outer {
                    outer_print
                } else {
                    let Ok(print) = place_print(&at) else {
                        continue;
                    };
                    print
                };
                bases.push([bp_base.as_slice(), b"/p/", &print, b"/"].concat());
            }
        }
        Families {
            kind: kinds::ROOM_BY_PLACE,
            bases,
        }
    }
}

/// One family's rows from a cursor, read in windows that double.
struct Run {
    prefix: Vec<u8>,
    cursor: Vec<u8>,
    end: Vec<u8>,
    window: usize,
    held: std::collections::VecDeque<(Vec<u8>, Id)>,
    ended: bool,
}

/// The rows of every family a read walks, merged in the families' order (each row's moment, then its turn).
struct Merged<'a, 'c> {
    call: &'a Call<'c>,
    kind: core_pack_api::base::register::Name,
    runs: Vec<Run>,
}

impl<'a, 'c> Merged<'a, 'c> {
    /// From the start of family `f`, or after the row of `after` (its suffix), the first window `window` rows wide.
    fn new(
        call: &'a Call<'c>,
        families: &Families,
        f: u8,
        after: Option<&[u8]>,
        window: usize,
    ) -> Merged<'a, 'c> {
        let runs = families
            .bases
            .iter()
            .map(|base| {
                let prefix = [base.as_slice(), &[f], b"/"].concat();
                let cursor = after.map_or_else(
                    || prefix.clone(),
                    |suffix| [prefix.as_slice(), suffix, &[0]].concat(),
                );
                Run {
                    end: [base.as_slice(), &[f], b"0"].concat(),
                    prefix,
                    cursor,
                    window: window.max(1),
                    held: Default::default(),
                    ended: false,
                }
            })
            .collect();
        Merged {
            call,
            kind: families.kind.clone(),
            runs,
        }
    }

    fn fill(&mut self, at: usize) {
        let run = &mut self.runs[at];
        while run.held.is_empty() && !run.ended {
            let rows =
                self.call
                    .view
                    .scan_range(&self.kind, &run.cursor, Some(&run.end), run.window);
            run.ended = rows.len() < run.window;
            if let Some((last_key, _)) = rows.last() {
                run.cursor.clear();
                run.cursor.reserve(last_key.len() + 1);
                run.cursor.extend_from_slice(last_key);
                run.cursor.push(0);
            }
            for (key, row) in rows {
                let (Some(suffix), Ok(id)) = (
                    key.get(run.prefix.len()..),
                    postcard::from_bytes::<Id>(&row.body),
                ) else {
                    continue;
                };
                run.held.push_back((suffix.to_vec(), id));
            }
            run.window = run.window.saturating_mul(2);
        }
    }

    /// The next row in order: its suffix (moment, then turn) and the turn it names.
    fn next(&mut self) -> Option<(Vec<u8>, Id)> {
        for at in 0..self.runs.len() {
            self.fill(at);
        }
        let at = (0..self.runs.len())
            .filter(|at| !self.runs[*at].held.is_empty())
            .min_by(|a, b| self.runs[*a].held[0].0.cmp(&self.runs[*b].held[0].0))?;
        self.runs[at].held.pop_front()
    }
}

fn naming(key: Vec<u8>, place: Place, turn: Id) -> Result<Draft, Refusal> {
    let body =
        postcard::to_allocvec(&turn).map_err(|e| super::form_refused("the room's index", e))?;
    Ok(Draft::new(
        RowKey::new(kinds::ROOM_INDEX, key),
        kinds::ROOM_INDEX,
        place,
        body,
    ))
}

/// The three rows of one turn: oldest first, newest first and under its session, at the turn's place.
pub(super) fn turn_rows(
    room: Id,
    place: Place,
    at: Moment,
    turn: Id,
    session: Id,
) -> Result<Vec<Draft>, Refusal> {
    let in_session = [
        family(room, SESSION).as_slice(),
        &session.to_stored(),
        &turn.to_stored(),
    ]
    .concat();
    [
        by_time(room, OLDEST, at, turn),
        by_time(room, NEWEST, at, turn),
        in_session,
    ]
    .into_iter()
    .map(|key| naming(key, place, turn))
    .collect()
}

/// The row of one message, naming its turn, at the message's place.
pub(super) fn message_row(room: Id, place: Place, message: Id, turn: Id) -> Result<Draft, Refusal> {
    naming(
        [family(room, MESSAGE).as_slice(), &message.to_stored()].concat(),
        place,
        turn,
    )
}

/// The index of a room this act is shown no marker of, completed in the batch of a post by ADDING rows only: the
/// rows of each turn and message this act read that it is not shown already, each at its own row's place, and the
/// marker at the post's place. A new room's first post writes the marker alone. No row is rewritten or deleted.
pub(super) fn complete(
    call: &Call<'_>,
    read: &Read,
    room: Id,
    place: Place,
    mut batch: Batch,
) -> Result<Batch, Refusal> {
    let conv = conversation_of(room);
    let standing: BTreeSet<Vec<u8>> = call
        .view
        .scan(&kinds::ROOM_INDEX, &base(room))
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    let add = |batch: Batch, draft: Draft| {
        if standing.contains(&draft.key.key) {
            batch
        } else {
            batch.put(draft)
        }
    };
    for turn in read
        .standing
        .turns
        .iter()
        .filter(|t| !read.standing.unseen.contains(&t.id))
    {
        let Some(at) = read.turn_place(call, conv, turn.id) else {
            continue;
        };
        for draft in turn_rows(room, at, turn.row.at, turn.id, turn.row.session)? {
            batch = add(batch, draft);
        }
    }
    for (id, (message, ..)) in &read.messages {
        let Some(at) = read.message_place(call, conv, message.turn, *id) else {
            continue;
        };
        batch = add(batch, message_row(room, at, *id, message.turn)?);
    }
    Ok(batch
        .expect(
            marker_key(room),
            core_pack_api::rows::store::Expected::Absent,
        )
        .put(Draft::new(
            marker_key(room),
            kinds::ROOM_INDEX,
            place,
            Vec::from(*b"indexed"),
        )))
}

/// What a read by the index is shown, by point reads, each read once.
struct Points<'a, 'c> {
    call: &'a Call<'c>,
    room: Id,
    conv: ConversationId,
    base_key: Vec<u8>,
    roots_only: bool,
    families: std::cell::OnceCell<Families>,
    turns: RefCell<BTreeMap<Id, Option<(Turn, WrittenOn)>>>,
    messages: RefCell<BTreeMap<Id, Option<Id>>>,
    sessions: RefCell<BTreeMap<Id, bool>>,
}

fn moves_head(turn: &Turn) -> bool {
    turn.thread.is_none() && turn.asks_again.is_none() && turn.regenerates.is_none()
}

impl<'a, 'c> Points<'a, 'c> {
    fn new(call: &'a Call<'c>, room: Id) -> Self {
        let conv = conversation_of(room);
        let base_key = [conversation_row_key_in(conv).key.as_slice(), b"/index"].concat();
        Self {
            call,
            room,
            conv,
            base_key,
            roots_only: false,
            families: std::cell::OnceCell::new(),
            turns: RefCell::default(),
            messages: RefCell::default(),
            sessions: RefCell::default(),
        }
    }

    fn family_key(&self, f: u8) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.base_key.len() + 3);
        out.extend_from_slice(&self.base_key);
        out.push(b'/');
        out.push(f);
        out.push(b'/');
        out
    }

    fn link_prefix_cached(&self, f: u8, of: Id) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.base_key.len() + 3 + 33);
        out.extend_from_slice(&self.base_key);
        out.push(b'/');
        out.push(f);
        out.push(b'/');
        out.extend_from_slice(&of.to_stored());
        out
    }

    fn turn_of_message_cached(&self, message: Id) -> Option<Id> {
        let mut key = self.family_key(MESSAGE);
        key.extend_from_slice(&message.to_stored());
        let row = self.call.view.get(&RowKey::new(kinds::ROOM_INDEX, key))?;
        postcard::from_bytes(&row.body).ok()
    }

    fn families(&self) -> &Families {
        self.families
            .get_or_init(|| Families::of_conv(self.call, self.conv))
    }

    /// A kept row (a turn, a message) by its key, served as the core's scan of the kept kinds serves it: only when its
    /// place holds the act's place (need G50), so a point read never gives what the room's whole read would not.
    fn kept(&self, key: &RowKey) -> Option<core_pack_api::rows::store::Row> {
        self.call
            .view
            .get(key)
            .filter(|row| self.call.cx.place.is_inside(&row.place))
    }

    fn ensure_turn(&self, id: Id) -> bool {
        if let Some(held) = self.turns.borrow().get(&id) {
            return held.is_some();
        }
        let turn = self.kept(&turn_row_key_in(self.conv, id)).and_then(|row| {
            turn_of_in(&row, self.room, self.conv).map(|(turn, ..)| {
                (
                    turn,
                    WrittenOn {
                        machine: row.stamp.machine,
                        when: row.stamp.when,
                    },
                )
            })
        });
        let shown = turn.is_some();
        self.turns.borrow_mut().insert(id, turn);
        shown
    }

    /// Confirms whether `id` is a shown turn of thread `anchor` without decoding `TurnBody`
    /// or populating the full `turns` cache for off-page turns.
    fn turn_in_thread(&self, id: Id, anchor: Id) -> bool {
        if let Some(held) = self.turns.borrow().get(&id) {
            return held.as_ref().is_some_and(|(t, _)| t.thread == Some(anchor));
        }
        self.kept(&turn_row_key_in(self.conv, id))
            .is_some_and(|row| {
                row.field_in_form::<Option<core_pack_api::rows::conversation::TurnId>>("thread")
                    .ok()
                    == Some(Some(core_pack_api::rows::conversation::TurnId(anchor)))
                    && turn_kept(&row).is_some_and(|k| k.room == self.room)
            })
    }

    /// Returns the moment of a shown turn of thread `anchor` without decoding `TurnBody`.
    fn turn_thread_at(&self, id: Id, anchor: Id) -> Option<Moment> {
        if let Some(held) = self.turns.borrow().get(&id) {
            return held
                .as_ref()
                .filter(|(t, _)| t.thread == Some(anchor))
                .map(|(t, _)| t.at);
        }
        let row = self.kept(&turn_row_key_in(self.conv, id))?;
        let matches = row
            .field_in_form::<Option<core_pack_api::rows::conversation::TurnId>>("thread")
            .ok()
            == Some(Some(core_pack_api::rows::conversation::TurnId(anchor)))
            && turn_kept(&row).is_some_and(|k| k.room == self.room);
        if !matches {
            return None;
        }
        row.field_in_form::<Moment>("at").ok()
    }

    fn turn(&self, id: Id) -> Option<Turn> {
        self.turn_written(id).map(|(turn, _)| turn)
    }

    /// A turn and where its row was written (its stamp), by one point read, each read once.
    fn turn_written(&self, id: Id) -> Option<(Turn, WrittenOn)> {
        if !self.ensure_turn(id) {
            return None;
        }
        self.turns.borrow().get(&id).and_then(|held| held.clone())
    }

    /// This machine's head as the whole room's read finds it (`turn_plan::head_on_this_machine`, row talk-head-on-b),
    /// from the turns of the newest-first family it needs alone: with no head row, the newest shown turn that moves a
    /// head (the family walked until one does); with one, the shown turns from the newest back to the head's moment
    /// (a turn that carries the head on follows it, so it is no older). An unreadable head row is read as none.
    fn head(&self) -> Option<Id> {
        let row = self.call.view.get(&crate::turn_plan::head_key(self.room));
        let named = row
            .as_ref()
            .and_then(|row| postcard::from_bytes::<Id>(&row.body).ok());
        if row.is_some() && named.is_none() {
            return None;
        }
        let set = row.as_ref().zip(named).map(|(row, head)| {
            (
                head,
                WrittenOn {
                    machine: row.stamp.machine,
                    when: row.stamp.when,
                },
            )
        });
        // With a head row whose turn this act is not shown, no shown turn is taken: the head is named as the row has it.
        let floor = match set {
            Some((head, _)) => self.turn(head).map(|turn| turn.at),
            None => Some(Moment(0)),
        };
        let (mut turns, mut written) = (Vec::new(), BTreeMap::new());
        if let Some(floor) = floor {
            let mut rows = Merged::new(self.call, self.families(), NEWEST, None, 2);
            while let Some((suffix, id)) = rows.next() {
                let at = suffix
                    .get(..8)
                    .and_then(|b| <[u8; 8]>::try_from(b).ok())
                    .map(|b| Moment(!u64::from_be_bytes(b)));
                if at.is_some_and(|at| at < floor) {
                    break;
                }
                let Some((turn, on)) = self.turn_written(id) else {
                    continue;
                };
                let first_mover = set.is_none() && moves_head(&turn);
                written.insert(id, on);
                turns.push(StandingTurn {
                    id,
                    end: turn.end,
                    row: turn,
                    live: true,
                    messages: Vec::new(),
                    tail: None,
                });
                if first_mover {
                    break;
                }
            }
        }
        crate::turn_plan::head_on_this_machine(&turns, set, &written)
    }

    /// This machine's head as [`Points::head`] finds it, for a post (row m3-post-read-stops-at-the-room-head): with a
    /// head row whose turn this act is shown, from the turns that FOLLOW the head (the family by parent), stepped on
    /// from each turn that carries it on, not from every turn newer than the head. `head_on_this_machine` takes the
    /// head on only to a turn that follows it, so the turns it is given here are all it would take of the walk by time
    /// (each no older than the head row's turn, as there). So a post reads the few turns under its head, however long
    /// the room and however old the head row's turn. Needs the families by parent complete (the links marker); with an
    /// unreadable head row it is [`Points::head`] (none), with no head row [`Points::head_unset`]. The room page and the
    /// head move find the head so too (row m3-room-page-stops-at-the-room-head).
    fn head_by_parent(&self) -> Option<Id> {
        let row = self.call.view.get(&crate::turn_plan::head_key(self.room));
        let named = row
            .as_ref()
            .and_then(|row| postcard::from_bytes::<Id>(&row.body).ok());
        let (Some(row), Some(named)) = (row.as_ref(), named) else {
            return if row.is_some() {
                self.head()
            } else {
                self.head_unset()
            };
        };
        let set = WrittenOn {
            machine: row.stamp.machine,
            when: row.stamp.when,
        };
        // With a head row whose turn this act is not shown, no shown turn is taken: the head is named as the row has it.
        let Some(floor) = self.turn(named).map(|turn| turn.at) else {
            return Some(named);
        };
        let (mut at, mut passed) = (named, BTreeSet::from([named]));
        loop {
            let next = self
                .call
                .view
                .scan(&kinds::ROOM_INDEX, &self.link_prefix_cached(PARENT, at))
                .into_iter()
                .filter_map(|(_, row)| postcard::from_bytes::<Id>(&row.body).ok())
                .filter_map(|id| self.turn_written(id).map(|(turn, on)| (id, turn, on)))
                .filter(|(_, turn, on)| {
                    turn.at >= floor
                        && turn.follows == Some(at)
                        && moves_head(turn)
                        && on.machine != set.machine
                        && on.when >= set.when
                })
                .max_by_key(|(id, turn, _)| (turn.at, *id))
                .map(|(id, _, _)| id);
            match next {
                Some(next) if passed.insert(next) => at = next,
                _ => break,
            }
        }
        Some(at)
    }

    /// This machine's head with no head row (a machine that holds the room's turns and never moved its head there), as
    /// [`Points::head`] finds it, the newest shown turn that moves a head, without walking a long thread at the room's
    /// end (row m3-room-page-stops-at-the-room-head): the newest [`HEAD_WALK`] turns, newest first, and the first of
    /// them that moves a head is the head, as there. Else the trunk from the room's first turn, by the family by parent
    /// (a thread turn is not gone into: no trunk turn follows a thread turn), and its newest turn that moves a head: at
    /// most [`HEAD_TRUNK`] trunk turns. A first turn that is not shown or follows a turn, a child the family names that
    /// this act is not shown, or a longer trunk: the walk is [`Points::head`]'s, as before.
    fn head_unset(&self) -> Option<Id> {
        let mut rows = Merged::new(self.call, self.families(), NEWEST, None, HEAD_WALK);
        for _ in 0..HEAD_WALK {
            let (_, id) = rows.next()?;
            if self.turn(id).is_some_and(|turn| moves_head(&turn)) {
                return Some(id);
            }
        }
        let first = Merged::new(self.call, self.families(), OLDEST, None, 1)
            .next()
            .map(|(_, id)| id);
        let Some((root, turn)) = first.and_then(|id| self.turn(id).map(|turn| (id, turn))) else {
            return self.head();
        };
        if turn.follows.is_some() || turn.thread.is_some() {
            return self.head();
        }
        let (mut best, mut open, mut passed) = (
            None::<(Moment, Id)>,
            vec![(root, turn)],
            BTreeSet::from([root]),
        );
        while let Some((id, turn)) = open.pop() {
            if moves_head(&turn) && best.is_none_or(|best| (turn.at, id) > best) {
                best = Some((turn.at, id));
            }
            for (_, row) in self
                .call
                .view
                .scan(&kinds::ROOM_INDEX, &self.link_prefix_cached(PARENT, id))
            {
                let Ok(child) = postcard::from_bytes::<Id>(&row.body) else {
                    continue;
                };
                let Some(turn) = self.turn(child) else {
                    return self.head();
                };
                if turn.follows != Some(id) || turn.thread.is_some() || !passed.insert(child) {
                    continue;
                }
                if passed.len() > HEAD_TRUNK {
                    return self.head();
                }
                open.push((child, turn));
            }
        }
        best.map(|(_, id)| id)
    }

    /// This machine's head for a read: by the turns that follow it ([`Points::head_by_parent`]) when the families by
    /// parent are complete (the links marker), else by the walk newest first ([`Points::head`]), as before.
    fn head_for_read(&self) -> Option<Id> {
        if self.call.view.get(&links_marker_key(self.room)).is_some() {
            self.head_by_parent()
        } else {
            self.head()
        }
    }

    /// The turns of a family from `from`, in its order, each confirmed by a point read: at most `want` of them.
    /// The range is read in windows of `want` rows and then twice the last, so a page costs about its own rows.
    /// The families are those of the places that hold the act's place ([`Families`]), merged by time.
    fn walk(&self, f: u8, after: Option<&[u8]>, want: usize) -> Vec<(Id, Turn)> {
        let mut out = Vec::new();
        let mut rows = Merged::new(self.call, self.families(), f, after, want);
        while out.len() < want {
            let Some((_, id)) = rows.next() else { break };
            if let Some(turn) = self.turn(id)
                && (!self.roots_only || turn.thread.is_none())
            {
                out.push((id, turn));
            }
        }
        out
    }

    /// Walks up to `want` confirmed shown turns of `THREAD` or `PARENT` of `of`,
    /// starting strictly after `after_suffix` (or from the start when `None`).
    fn walk_linked(
        &self,
        f: u8,
        of: Id,
        after_suffix: Option<&[u8]>,
        want: usize,
    ) -> Vec<(Id, Turn)> {
        let prefix = self.link_prefix_cached(f, of);
        let Some(end) = super::house_access::prefix_upper_bound(&prefix) else {
            return Vec::new();
        };
        let mut cursor = match after_suffix {
            Some(suffix) => [prefix.as_slice(), suffix, &[0]].concat(),
            None => prefix,
        };
        let mut window = want.max(1);
        let mut out: Vec<(Id, Turn)> = Vec::new();
        while out.len() < want {
            let rows = self
                .call
                .view
                .scan_range(&kinds::ROOM_INDEX, &cursor, Some(&end), window);
            let ended = rows.len() < window;
            if let Some((last_key, _)) = rows.last() {
                cursor.clear();
                cursor.reserve(last_key.len() + 1);
                cursor.extend_from_slice(last_key);
                cursor.push(0);
            }
            for (_, row) in rows {
                let Ok(id) = postcard::from_bytes::<Id>(&row.body) else {
                    continue;
                };
                if out.last().is_some_and(|(prev, _)| *prev == id) {
                    continue;
                }
                let Some(turn) = self.turn(id) else {
                    continue;
                };
                let matches = if f == THREAD {
                    turn.thread == Some(of)
                } else {
                    turn.follows == Some(of)
                };
                if matches {
                    out.push((id, turn));
                    if out.len() == want {
                        break;
                    }
                }
            }
            if ended {
                break;
            }
            window = window.saturating_mul(2);
        }
        out
    }

    /// Walks up to `want` confirmed shown turn ids of `THREAD` of `anchor` without decoding
    /// full `TurnBody` rows.
    fn walk_linked_thread_ids(
        &self,
        anchor: Id,
        after_suffix: Option<&[u8]>,
        want: usize,
    ) -> Vec<Id> {
        let prefix = self.link_prefix_cached(THREAD, anchor);
        let Some(end) = super::house_access::prefix_upper_bound(&prefix) else {
            return Vec::new();
        };
        let mut cursor = match after_suffix {
            Some(suffix) => [prefix.as_slice(), suffix, &[0]].concat(),
            None => prefix,
        };
        let mut window = want.max(1);
        let mut out: Vec<Id> = Vec::new();
        while out.len() < want {
            let rows = self
                .call
                .view
                .scan_range(&kinds::ROOM_INDEX, &cursor, Some(&end), window);
            let ended = rows.len() < window;
            if let Some((last_key, _)) = rows.last() {
                cursor.clear();
                cursor.reserve(last_key.len() + 1);
                cursor.extend_from_slice(last_key);
                cursor.push(0);
            }
            for (_, row) in rows {
                let Ok(id) = postcard::from_bytes::<Id>(&row.body) else {
                    continue;
                };
                if out.last().is_some_and(|prev| *prev == id) {
                    continue;
                }
                if self.turn_in_thread(id, anchor) {
                    out.push(id);
                    if out.len() == want {
                        break;
                    }
                }
            }
            if ended {
                break;
            }
            window = window.saturating_mul(2);
        }
        out
    }

    /// Candidate replies in time order. The key must name the same turn as the value;
    /// only a point read can tell whether that turn is shown in this thread.
    fn thread_candidates(&self, anchor: Id) -> impl DoubleEndedIterator<Item = (Moment, Id)> {
        let prefix = self.link_prefix_cached(THREAD, anchor);
        self.call
            .view
            .scan(&kinds::ROOM_INDEX, &prefix)
            .into_iter()
            .filter_map(move |(key, row)| {
                let id = postcard::from_bytes::<Id>(&row.body).ok()?;
                let (at, key_id) = of_time_suffix(key.get(prefix.len()..)?)?;
                (key_id == id).then_some((at, id))
            })
    }

    /// The index is only a list of candidates, never proof that a reply is still
    /// visible. Reuse the turn metadata already read while walking past replies.
    fn reply_metadata(&self, root: Id) -> impl Iterator<Item = (Id, Moment, Id)> {
        self.thread_candidates(root).filter_map(move |(at, id)| {
            let turn = self.turn(id)?;
            (turn.thread == Some(root) && turn.at == at).then_some((root, at, turn.author))
        })
    }

    /// Include direct answers only. Both a turn and its messages can have ANSWERED
    /// rows; the shown turn's own link and moment decide membership and order.
    fn thread_catchup(&self, anchor: Id) -> BTreeSet<(Moment, Id)> {
        let mut turns = BTreeSet::new();
        for (_, id) in self.thread_candidates(anchor) {
            if let Some(turn) = self.turn(id)
                && self.turn_in_thread(id, anchor)
            {
                turns.insert((turn.at, id));
            }
        }
        // Turn rows have no list of message ids. Read just the message prefixes of
        // the root and replies, never those of the answers we add below.
        let mut messages = BTreeSet::new();
        for id in std::iter::once(anchor).chain(turns.iter().map(|&(_, id)| id)) {
            for (mid, row) in turn_message_rows(self.call, self.conv, id) {
                if message_of(&row).is_some_and(|(message, ..)| message.turn == id) {
                    messages.insert(mid);
                }
            }
        }
        for message in messages {
            for (_, id) in answers_to(self.call, self.conv, message) {
                if id != anchor
                    && let Some(turn) = self.turn(id)
                    && turn.answers == Some(message)
                {
                    turns.insert((turn.at, id));
                }
            }
        }
        turns
    }

    /// A reply's quote strip as the whole room's read makes it (`kept::strip`): the quoted message's words when this
    /// act is shown its row, caching each quoted message's text across strips on the same page.
    fn strip_cached(
        &self,
        by_message: Id,
        quote: crate::forms::QuoteArgs,
        cache: &mut BTreeMap<Id, Option<String>>,
    ) -> crate::forms::QuoteStrip {
        let text = cache.entry(quote.message).or_insert_with(|| {
            let key = RowKey::new(
                kinds::ROOM_INDEX,
                [
                    self.family_key(MESSAGE).as_slice(),
                    &quote.message.to_stored(),
                ]
                .concat(),
            );
            self.call
                .view
                .get(&key)
                .and_then(|row| postcard::from_bytes::<Id>(&row.body).ok())
                .and_then(|turn| self.kept(&message_row_key_in(self.conv, turn, quote.message)))
                .and_then(|row| message_of(&row).map(|(_, text, _)| text))
        });
        match text.as_deref() {
            Some(text) => {
                let words = text
                    .chars()
                    .skip(quote.start as usize)
                    .take(quote.end.saturating_sub(quote.start) as usize)
                    .collect();
                crate::forms::QuoteStrip {
                    by_message,
                    quote: Some(quote),
                    state: crate::forms::StripState::Fresh,
                    text: Some(words),
                }
            }
            None => crate::forms::QuoteStrip {
                by_message,
                quote: None,
                state: crate::forms::StripState::Withheld,
                text: None,
            },
        }
    }

    /// A turn as the whole room's read holds it: its messages in order and its newest end.
    fn standing(&self, id: Id, turn: Turn, texts: &mut BTreeMap<Id, Held>) -> StandingTurn {
        let prefix = turn_row_key_in(self.conv, id).key;
        let mut held: Vec<(u32, Id, End)> = Vec::new();
        for (key, row) in self.call.view.scan(&TABLE_MESSAGE, &prefix) {
            let (Some(message), Some((body, text, host_ended, _))) =
                (crate::kept_forms::own_id(&key), message_ended_of(&row))
            else {
                continue;
            };
            if body.turn != id {
                continue;
            }
            held.push((body.order, message, body.end.unwrap_or(End::Incomplete)));
            self.messages.borrow_mut().insert(message, Some(id));
            texts.insert(message, (body, text, host_ended));
        }
        held.sort_by_key(|(order, id, _)| (*order, *id));
        let end = held.last().map_or(turn.end, |(_, _, end)| *end);
        StandingTurn {
            id,
            row: turn,
            live: true,
            messages: held.into_iter().map(|(_, id, _)| id).collect(),
            end,
            tail: None,
        }
    }
}

impl Sight for Points<'_, '_> {
    fn shown_turn(&self, id: Id) -> Option<Turn> {
        self.turn(id)
    }
    fn turn_shown(&self, id: &Id) -> bool {
        self.ensure_turn(*id)
    }
    fn answered(&self, reply: &Turn) -> Option<crate::forms::AnsweredLink> {
        let message = reply.answers?;
        let turn = self.message_turn(&message)?;
        if !self.ensure_turn(turn) {
            return None;
        }
        let turns = self.turns.borrow();
        let (ask, _) = turns.get(&turn)?.as_ref()?;
        if ask.room != reply.room || !is_ask(ask) || ask.mark.is_some() {
            return None;
        }
        Some(crate::forms::AnsweredLink {
            message,
            turn,
            author: ask.author,
        })
    }
    fn message_turn(&self, id: &Id) -> Option<Id> {
        if let Some(held) = self.messages.borrow().get(id) {
            return *held;
        }
        // The index locates a message; only its kept row under that turn proves membership.
        let key = RowKey::new(
            kinds::ROOM_INDEX,
            [self.family_key(MESSAGE).as_slice(), &id.to_stored()].concat(),
        );
        let shown = self.call.view.get(&key).and_then(|index| {
            let turn = postcard::from_bytes::<Id>(&index.body).ok()?;
            // A trunk answer or quote can point into an unopened thread. As in
            // the whole-room projection, do not open that message even for a link.
            if self.roots_only && self.turn(turn)?.thread.is_some() {
                return None;
            }
            let row = self.kept(&message_row_key_in(self.conv, turn, *id))?;
            let (message, ..) = message_of(&row)?;
            (message.turn == turn && self.turn_shown(&turn)).then_some(turn)
        });
        self.messages.borrow_mut().insert(*id, shown);
        shown
    }
    fn session_shown(&self, id: &Id) -> bool {
        if let Some(held) = self.sessions.borrow().get(id) {
            return *held;
        }
        let from = [self.family_key(SESSION).as_slice(), &id.to_stored()].concat();
        let mut end = from.clone();
        end.push(0xff);
        let (mut cursor, mut window, mut shown) = (from, 1usize, false);
        while !shown {
            let rows = self
                .call
                .view
                .scan_range(&kinds::ROOM_INDEX, &cursor, Some(&end), window);
            let ended = rows.len() < window;
            if let Some((last_key, _)) = rows.last() {
                cursor.clear();
                cursor.reserve(last_key.len() + 1);
                cursor.extend_from_slice(last_key);
                cursor.push(0);
            }
            for (_, row) in &rows {
                let Ok(turn) = postcard::from_bytes::<Id>(&row.body) else {
                    continue;
                };
                if self.ensure_turn(turn)
                    && self
                        .turns
                        .borrow()
                        .get(&turn)
                        .and_then(|held| held.as_ref())
                        .is_some_and(|(t, _)| t.session == *id)
                {
                    shown = true;
                    break;
                }
            }
            if ended {
                break;
            }
            window = window.saturating_mul(2);
        }
        self.sessions.borrow_mut().insert(*id, shown);
        shown
    }
}

/// Both sources are ordered by (time, id). Reverse the walk, not a page
/// already cut at the oldest end of the thread.
fn thread_order<T>(
    mut rows: impl DoubleEndedIterator<Item = T>,
    newest: bool,
) -> impl Iterator<Item = T> {
    std::iter::from_fn(move || {
        if newest {
            rows.next_back()
        } else {
            rows.next()
        }
    })
}

/// A read of a room by the index, when this act is shown the room's marker; `None`: the room is read whole, as before
/// (a room written before the index, or a read its rows cannot answer).
pub(super) fn read(
    call: &Call<'_>,
    ask: &ReadAsk,
    rows: usize,
) -> Option<Result<(Answer, bool), Refusal>> {
    let room = match ask {
        ReadAsk::Room(args) => args.room,
        ReadAsk::Turn(args) => args.room,
        ReadAsk::Span(args) => args.room,
        ReadAsk::Thread(args) => args.room,
        ReadAsk::Replies(args) => args.room,
        ReadAsk::TurnModels(args) => args.room,
    };
    let marker = call.view.get(&marker_key(room))?;
    if !call.cx.place.is_inside(&marker.place) {
        return None;
    }
    let roots_only = matches!(ask, ReadAsk::Room(args) if args.roots_only);
    if roots_only
        || matches!(ask, ReadAsk::Thread(_) | ReadAsk::Replies(_))
        || matches!(ask, ReadAsk::TurnModels(args) if args.thread.is_some())
    {
        call.view.get(&links_marker_key(room))?;
    }
    let mut points = Points::new(call, room);
    points.roots_only = roots_only;
    let mut texts = BTreeMap::new();
    let answer = match ask {
        ReadAsk::Turn(args) => {
            let turn = points
                .turn(args.turn)
                .map(|turn| points.standing(args.turn, turn, &mut texts));
            let shown = turn.map(|t| seen_by(&points, &texts, &t));
            super::read_turn(call, shown)
        }
        ReadAsk::Room(args) => {
            let f = match args.order.unwrap_or_default() {
                RoomOrder::OldestFirst => OLDEST,
                RoomOrder::NewestFirst => NEWEST,
            };
            let after = args.after.map(RoomFrom::turn);
            let from = match after {
                None => None,
                Some(id) => match points.turn(id) {
                    Some(turn) if !args.roots_only || turn.thread.is_none() => {
                        Some(time_suffix(f, turn.at, id))
                    }
                    _ => {
                        return Some(Err(page_refused(
                            crate::room_pages::PageRefused::CursorNotInList,
                        )));
                    }
                },
            };
            let rows = rows.max(1);
            let mut found = points.walk(
                f,
                from.as_ref().map(<[u8; 41]>::as_slice),
                rows.saturating_add(1),
            );
            let more = found.len() > rows;
            found.truncate(rows);
            let at_of = |id: Id| points.turn(id).map(|t| RoomAfter { at: t.at, turn: id });
            let next_after = found.last().filter(|_| more).and_then(|(id, _)| at_of(*id));
            let read_on = found.last().map(|(id, _)| *id).or(after).and_then(at_of);
            let page: Vec<StandingTurn> = found
                .into_iter()
                .map(|(id, turn)| points.standing(id, turn, &mut texts))
                .collect();
            let turns: Vec<_> = page.iter().map(|t| seen_by(&points, &texts, t)).collect();
            // The head by the turns that follow it (row m3-room-page-stops-at-the-room-head), so the page a hook start
            // reads costs its own turns however old the head row's turn is or however long a thread at the room's end.
            let head = points
                .head_for_read()
                .filter(|head| points.turn_shown(head));
            let summaries = if args.roots_only {
                let replies = turns.iter().flat_map(|t| points.reply_metadata(t.turn));
                super::thread_summaries(&turns, replies)
            } else {
                Vec::new()
            };
            (
                super::room_page(call, args, turns, next_after, head, read_on, summaries),
                false,
            )
        }
        ReadAsk::Span(args) => {
            // A span of the trunk by the index (row m3-talk-other-verbs-flat-in-old-vault): the main line read up from
            // `through` by its parents until `after`, each a turn this act is shown on the trunk. Any other span (a
            // thread's, one whose `after` is not met before a turn not shown or the root) is read whole, as before:
            // its answer or refusal is the whole read's.
            let trunk = |id: Id| points.turn(id).filter(|turn| turn.thread.is_none());
            if trunk(args.after).is_none() || trunk(args.through).is_none() {
                return None;
            }
            if args.include_forks {
                return Some(Err(crate::body::refuse(
                    crate::words::SHAPE_REFUSED,
                    crate::conversation_shape::ShapeRefused::SpanHasForks
                        .reason()
                        .into(),
                )));
            }
            let (mut line, mut cursor, mut met) = (Vec::new(), args.through, BTreeSet::new());
            while cursor != args.after {
                if !met.insert(cursor) {
                    return None;
                }
                let turn = trunk(cursor)?;
                let parent = turn.follows?;
                line.push((cursor, turn));
                cursor = parent;
            }
            line.reverse();
            if args
                .session
                .is_some_and(|session| line.iter().any(|(_, turn)| turn.session != session))
            {
                return Some(Err(crate::body::refuse(
                    crate::words::SHAPE_REFUSED,
                    crate::conversation_shape::ShapeRefused::SpanOtherSession
                        .reason()
                        .into(),
                )));
            }
            let turns: Vec<StandingTurn> = line
                .into_iter()
                .map(|(id, turn)| points.standing(id, turn, &mut texts))
                .collect();
            let mut turns: Vec<_> = turns.iter().map(|t| seen_by(&points, &texts, t)).collect();
            let turn_files = super::finish_turns(call, &mut turns);
            let empty = turns.is_empty();
            (
                done(&crate::forms::SpanRead { turns, turn_files }, Batch::new()),
                empty,
            )
        }
        // The thread's, a turn's replies' and a thread's turn models' reads by the families by thread and by parent
        // (row m3-talk-other-verbs-flat-in-old-vault): what the whole read lists, from the rows that name it.
        ReadAsk::Thread(args) => {
            let anchor_shown = points.ensure_turn(args.thread);
            // A first page with no turn, of a room whose roster this reader may not read here (no such room at this
            // place, or not its room), is refused by name, as the whole read refuses it (row m3-ten-companies-one-vault).
            if !anchor_shown
                && args.after.is_none()
                && super::roster_out_of_sight(call, room)
                && !super::house_access::has_visible_turn_in_room(call, room, &[])
            {
                return Some(Err(crate::body::refuse(
                    crate::words::NOT_IN_ROOM,
                    format!(
                        "room {room} is not a room this reader is in at this place:                          it reads no turn and no roster of it here"
                    ),
                )));
            }
            // TALK-N10: another place's index cannot vouch for answers here.
            if args.include_answers && call.view.get(&asks_marker_key(room))?.place != call.cx.place
            {
                return None;
            }
            let page_rows = rows.max(1);
            let mut page_ids: Vec<Id> = Vec::with_capacity(page_rows.min(256));
            let mut count = 0u64;
            let mut last_at: Option<Moment> = None;
            let mut after_found = args.after.is_none();
            let mut more = false;
            if anchor_shown {
                let mut take = |at, id| {
                    count += 1;
                    last_at = Some(last_at.map_or(at, |cur| cur.max(at)));
                    if !after_found {
                        if args.after == Some(id) {
                            after_found = true;
                        }
                    } else if page_ids.len() < page_rows {
                        page_ids.push(id);
                    } else {
                        more = true;
                    }
                };
                let newest = args.order == Some(RoomOrder::NewestFirst);
                if args.include_answers {
                    let replies = points.thread_catchup(args.thread);
                    for (at, id) in thread_order(replies.into_iter(), newest) {
                        take(at, id);
                    }
                } else {
                    let mut prev_id = None;
                    for (at, id) in thread_order(points.thread_candidates(args.thread), newest) {
                        if prev_id != Some(id) && points.turn_in_thread(id, args.thread) {
                            prev_id = Some(id);
                            take(at, id);
                        }
                    }
                }
                if newest
                    && let Some(root) = points.turn(args.thread).filter(|t| t.thread.is_none())
                {
                    take(root.at, args.thread);
                }
            }
            if !after_found {
                return Some(Err(page_refused(
                    crate::room_pages::PageRefused::CursorNotInList,
                )));
            }
            let next_after = more.then(|| page_ids.last().copied()).flatten();
            let fresh_for_ms = match call.body.int(call.cx, &crate::keys::THREAD_FRESH_FOR) {
                Ok(secs) => u64::try_from(secs).unwrap_or(0).saturating_mul(1_000),
                Err(refusal) => return Some(Err(refusal)),
            };
            let page: Vec<StandingTurn> = page_ids
                .into_iter()
                .filter_map(|id| {
                    let turn = points.turn(id)?;
                    Some(points.standing(id, turn, &mut texts))
                })
                .collect();
            let mut turns: Vec<_> = page.iter().map(|t| seen_by(&points, &texts, t)).collect();
            let turn_files = super::finish_turns(call, &mut turns);
            let live = last_at.is_some_and(|at| call.cx.at.0.saturating_sub(at.0) <= fresh_for_ms);
            let empty = turns.is_empty();
            (
                done(
                    &crate::forms::ThreadPage {
                        turns,
                        next_after,
                        count,
                        last_at,
                        live,
                        turn_files,
                    },
                    Batch::new(),
                ),
                empty,
            )
        }
        ReadAsk::Replies(args) => {
            let (found, more) = if points.ensure_turn(args.turn) {
                let after_suffix = match args.after {
                    None => None,
                    Some(after_id) => {
                        let Some(after_turn) = points
                            .turn(after_id)
                            .filter(|t| t.follows == Some(args.turn))
                        else {
                            return Some(Err(page_refused(
                                crate::room_pages::PageRefused::CursorNotInList,
                            )));
                        };
                        let suffix = time_suffix(OLDEST, after_turn.at, after_id);
                        let key = RowKey::new(
                            kinds::ROOM_INDEX,
                            [
                                points.link_prefix_cached(PARENT, args.turn).as_slice(),
                                suffix.as_slice(),
                            ]
                            .concat(),
                        );
                        if call.view.get(&key).is_none() {
                            return Some(Err(page_refused(
                                crate::room_pages::PageRefused::CursorNotInList,
                            )));
                        }
                        Some(suffix)
                    }
                };
                let rows = rows.max(1);
                let mut found = points.walk_linked(
                    PARENT,
                    args.turn,
                    after_suffix.as_ref().map(<[u8; 41]>::as_slice),
                    rows.saturating_add(1),
                );
                let more = found.len() > rows;
                found.truncate(rows);
                (found, more)
            } else {
                if args.after.is_some() {
                    return Some(Err(page_refused(
                        crate::room_pages::PageRefused::CursorNotInList,
                    )));
                }
                (Vec::new(), false)
            };
            let next_after = more.then(|| found.last().map(|(id, _)| *id)).flatten();
            let page: Vec<StandingTurn> = found
                .into_iter()
                .map(|(id, turn)| points.standing(id, turn, &mut texts))
                .collect();
            let mut replies: Vec<_> = page.iter().map(|t| seen_by(&points, &texts, t)).collect();
            let turn_files = super::finish_turns(call, &mut replies);
            let mut quote_cache = BTreeMap::new();
            let strips = replies
                .iter()
                .flat_map(|reply| reply.messages.iter())
                .filter_map(|message| {
                    texts
                        .get(&message.message)
                        .and_then(|(row, ..)| row.quote)
                        .map(|quote| points.strip_cached(message.message, quote, &mut quote_cache))
                })
                .collect();
            let empty = replies.is_empty();
            (
                done(
                    &crate::forms::RepliesPage {
                        replies,
                        strips,
                        next_after,
                        turn_files,
                    },
                    Batch::new(),
                ),
                empty,
            )
        }
        ReadAsk::TurnModels(args) if args.thread.is_none() => {
            return main_line_models(&points, args.after, rows);
        }
        ReadAsk::TurnModels(args) => {
            let thread = args.thread?;
            let (found, more) = if points.ensure_turn(thread) {
                let after_suffix = match args.after {
                    None => None,
                    Some(after_id) => {
                        let Some(after_at) = points.turn_thread_at(after_id, thread) else {
                            return Some(Err(page_refused(
                                crate::room_pages::PageRefused::CursorNotInList,
                            )));
                        };
                        let suffix = time_suffix(OLDEST, after_at, after_id);
                        let key = RowKey::new(
                            kinds::ROOM_INDEX,
                            [
                                points.link_prefix_cached(THREAD, thread).as_slice(),
                                suffix.as_slice(),
                            ]
                            .concat(),
                        );
                        if call.view.get(&key).is_none() {
                            return Some(Err(page_refused(
                                crate::room_pages::PageRefused::CursorNotInList,
                            )));
                        }
                        Some(suffix)
                    }
                };
                let rows = rows.max(1);
                let mut found = points.walk_linked_thread_ids(
                    thread,
                    after_suffix.as_ref().map(<[u8; 41]>::as_slice),
                    rows.saturating_add(1),
                );
                let more = found.len() > rows;
                found.truncate(rows);
                (found, more)
            } else {
                if args.after.is_some() {
                    return Some(Err(page_refused(
                        crate::room_pages::PageRefused::CursorNotInList,
                    )));
                }
                (Vec::new(), false)
            };
            let next_after = more.then(|| found.last().copied()).flatten();
            let turns: Vec<_> = found
                .into_iter()
                .map(|id| crate::forms::TurnModel {
                    turn: id,
                    model: call
                        .core
                        .turn_making_model(&turn_row_key_in(points.conv, id)),
                })
                .collect();
            let empty = turns.is_empty();
            (
                done(
                    &crate::forms::TurnModels { turns, next_after },
                    Batch::new(),
                ),
                empty,
            )
        }
    };
    Some(Ok(answer))
}

/// The turn models of a room's main line by the index (row p1-pack-talk-indexed-main-line-turn-models): this machine's
/// head and the turns it follows, each by one point read, so no turn of a thread or of a fork is read, and no message.
/// `None`: the head or a turn on its line is not shown to this act, stands in a thread or comes round again. What is
/// shown of such a line, or its refusal, is the whole read's to give.
fn main_line_models(
    points: &Points<'_, '_>,
    after: Option<Id>,
    rows: usize,
) -> Option<Result<(Answer, bool), Refusal>> {
    let (call, room) = (points.call, points.room);
    let head = points.head_for_read();
    // A reader shown no turn of a room whose roster is out of its sight is refused by name, as the whole read refuses it.
    if head.is_none()
        && super::roster_out_of_sight(call, room)
        && !super::house_access::has_visible_turn_in_room(call, room, &[])
    {
        return Some(Err(crate::body::refuse(
            crate::words::NOT_IN_ROOM,
            format!(
                "room {room} is not a room this reader is in at this place: it reads no turn and no roster of it here"
            ),
        )));
    }
    let (mut line, mut met, mut next) = (Vec::new(), BTreeSet::new(), head);
    while let Some(id) = next {
        let turn = points.turn(id).filter(|turn| turn.thread.is_none())?;
        if !met.insert(id) {
            return None;
        }
        line.push(id);
        next = turn.follows;
    }
    line.reverse();
    let cut = match crate::room_pages::cut_page_after(&line, |id| *id, after, rows) {
        Ok(cut) => cut,
        Err(refused) => return Some(Err(page_refused(refused))),
    };
    let turns: Vec<_> = line[cut.start..cut.end]
        .iter()
        .map(|&turn| crate::forms::TurnModel {
            turn,
            model: call
                .core
                .turn_making_model(&turn_row_key_in(points.conv, turn)),
        })
        .collect();
    let empty = turns.is_empty();
    let page = crate::forms::TurnModels {
        turns,
        next_after: cut.next_after,
    };
    Some(Ok((done(&page, Batch::new()), empty)))
}

/// Selective per-turn loading requirements for `read_named_with_needs`.
#[derive(Default)]
struct ReadNeeds {
    messages_for: BTreeSet<Id>,
    tail_for: Option<Id>,
    count_scalars: bool,
}

/// A post needs this machine's head, the newest shown turn (the open session), and
/// the turns it names, including the tip when a reply names no head. Messages and
/// tails are loaded selectively, and the chain is cut above the needed turns
/// (`Standing::chain_cut`). `None`: read the room whole.
pub(super) fn read_for_post(call: &Call<'_>, ask: &crate::turn_plan::PostAsk) -> Option<Read> {
    let placing = &ask.placing;
    if ask.asks_again.is_some() {
        return None;
    }
    if placing.thread.is_some()
        && call
            .view
            .get(&participants_marker_key(placing.room))
            .is_none_or(|row| row.place != call.cx.place)
    {
        return None;
    }
    let messages: Vec<Id> = placing
        .answers
        .into_iter()
        .chain(
            ask.parts
                .iter()
                .filter_map(|part| part.quote.map(|quote| quote.message)),
        )
        .collect();
    let quotes = ask.parts.iter().any(|part| part.quote.is_some());
    // A once-for answer reads the turn it answers and every answer posted once for it (the family by once-for): the
    // first answer (`turn_plan::first_answer`) is the least of those, as of the whole room.
    let once: Vec<Option<Id>> = placing
        .once_for
        .map(|once| once_answers(call, placing.room, once.turn))
        .unwrap_or_default();
    // A thread reply that names no head follows its thread's tip, so the plan needs that turn among those it is given.
    let head = match crate::turn_plan::thread_appended_to(placing) {
        Some(anchor) => thread_tip(call, placing.room, anchor)?.or(Some(anchor)),
        None => placing.head,
    };
    let named: Vec<Option<Id>> = [
        head,
        placing.continues,
        placing.thread,
        placing.regenerates,
        placing.once_for.map(|once| once.turn),
    ]
    .into_iter()
    .chain(once)
    .collect();
    let mut needs = ReadNeeds {
        messages_for: BTreeSet::new(),
        tail_for: placing.continues,
        count_scalars: quotes,
    };
    if let Some(continued) = placing.continues {
        needs.messages_for.insert(continued);
    }
    let read = read_named_with_needs(
        call,
        placing.room,
        &named,
        &messages,
        head.filter(|_| quotes),
        needs,
    )?;
    // A continuation may name just its turn, not the thread it belongs to.
    if placing.thread.is_none()
        && let Some(id) = placing.continues
        && let Some(&i) = read.shown.get(&id)
        && read.standing.turns[i].row.thread.is_some()
        && call
            .view
            .get(&participants_marker_key(placing.room))
            .is_none_or(|row| row.place != call.cx.place)
    {
        return None;
    }
    Some(read)
}

/// The turns the family by once-for names under `asked` (each confirmed by `read_named`'s point read).
fn once_answers(call: &Call<'_>, room: Id, asked: Id) -> Vec<Option<Id>> {
    call.view
        .scan(&kinds::ROOM_INDEX, &link_prefix(room, ONCE, asked))
        .into_iter()
        .map(|(_, row)| postcard::from_bytes::<Id>(&row.body).ok())
        .collect()
}

/// Indexed standing read for `talk.turn.ask_again`: loads messages only for the target ask turn.
pub(super) fn read_named_for_ask_again(
    call: &Call<'_>,
    room: Id,
    ask_turn: Id,
    thread_anchor: Option<Id>,
    thread_tip: Option<Id>,
) -> Option<Read> {
    let mut needs = ReadNeeds::default();
    needs.messages_for.insert(ask_turn);
    read_named_with_needs(
        call,
        room,
        &[Some(ask_turn), thread_anchor, thread_tip],
        &[],
        None,
        needs,
    )
}

/// The newest shown reply, for `ask_again` and posts that omit `placing.head`.
/// `None`: no complete families here; `Some(None)`: follow the root.
pub(super) fn thread_tip(call: &Call<'_>, room: Id, anchor: Id) -> Option<Option<Id>> {
    if !crate::room_index_written()
        || call.view.get(&links_marker_key(room)).is_none()
        || call
            .view
            .get(&participants_marker_key(room))
            .is_none_or(|row| row.place != call.cx.place)
    {
        return None;
    }
    let points = Points::new(call, room);
    let prefix = points.link_prefix_cached(THREAD, anchor);
    let rows = call.view.scan(&kinds::ROOM_INDEX, &prefix);
    for (key, row) in rows.iter().rev() {
        let Ok(id) = postcard::from_bytes::<Id>(&row.body) else {
            continue;
        };
        let Some(turn) = points.turn(id) else {
            continue;
        };
        if turn.thread != Some(anchor) {
            continue;
        }
        // Index keys are stored in `(at, id)` big-endian order; verify suffix integrity and
        // return in O(1) point reads instead of decoding every turn in the thread.
        if key.get(prefix.len()..).and_then(of_time_suffix) == Some((turn.at, id)) {
            return Some(Some(id));
        }
        let tip = rows
            .iter()
            .filter_map(|(_, r)| postcard::from_bytes::<Id>(&r.body).ok())
            .filter_map(|tid| points.turn(tid).map(|t| (tid, t)))
            .filter(|(_, t)| t.thread == Some(anchor))
            .max_by_key(|(tid, t)| (t.at, *tid))
            .map(|(tid, _)| tid);
        return Some(tip);
    }
    Some(None)
}

/// This machine's visible head for `room` by the index, without building a `RoomPage`.
/// `None`: no marker covers the act's place and the caller falls back to a whole read.
pub(super) fn head_for_room(call: &Call<'_>, room: Id) -> Option<Option<Id>> {
    let marker = call.view.get(&marker_key(room))?;
    if !call.cx.place.is_inside(&marker.place) {
        return None;
    }
    let points = Points::new(call, room);
    Some(
        points
            .head_for_read()
            .filter(|head| points.turn_shown(head)),
    )
}

/// Stream every visible turn of `room` after `after` in oldest-first order for `wake_batch`,
/// without reading head/reactions/files/imports or serializing `RoomPage`s.
/// Returns `None` when the room is not indexed at this place.
pub(super) fn walk_for_wake(
    call: &Call<'_>,
    room: Id,
    after: Option<RoomAfter>,
    page: usize,
    mut on_turn: impl FnMut(Id, Turn),
) -> Option<Result<Option<RoomAfter>, Refusal>> {
    let marker = call.view.get(&marker_key(room))?;
    if !call.cx.place.is_inside(&marker.place) {
        return None;
    }
    let conv = conversation_of(room);
    let families = Families::of_conv(call, conv);
    let read_turn = |id: Id| -> Option<Turn> {
        call.view
            .get(&turn_row_key_in(conv, id))
            .filter(|row| call.cx.place.is_inside(&row.place))
            .and_then(|row| turn_of_in(&row, room, conv).map(|(turn, ..)| turn))
    };
    let (from, mut last_read_on) = match after {
        None => (None, None),
        Some(after) => match read_turn(after.turn) {
            Some(turn) => (
                Some(time_suffix(OLDEST, turn.at, after.turn)),
                Some(RoomAfter {
                    at: turn.at,
                    turn: after.turn,
                }),
            ),
            None => {
                return Some(Err(page_refused(
                    crate::room_pages::PageRefused::CursorNotInList,
                )));
            }
        },
    };
    let mut rows = Merged::new(
        call,
        &families,
        OLDEST,
        from.as_ref().map(<[u8; 41]>::as_slice),
        page.max(1),
    );
    while let Some((_, id)) = rows.next() {
        if let Some(turn) = read_turn(id) {
            last_read_on = Some(RoomAfter {
                at: turn.at,
                turn: id,
            });
            on_turn(id, turn);
        }
    }
    Some(Ok(last_read_on))
}

/// The moment of the newest turn of `room` this act is shown, by the same families as a
/// room page (row talk-rooms-give-last-visible-turn-time). Each id is confirmed by a point
/// read of its turn ([`Points::kept`]); the first confirmed is the newest. `Some(None)`:
/// this act is shown no turn of the room. `None`: no marker covers the act's place, and
/// the room is read whole.
pub(super) fn newest_turn_at(call: &Call<'_>, room: Id) -> Option<Option<Moment>> {
    let marker = call.view.get(&marker_key(room))?;
    if !call.cx.place.is_inside(&marker.place) {
        return None;
    }
    let conv = conversation_of(room);
    let families = Families::of_conv(call, conv);
    let mut rows = Merged::new(call, &families, NEWEST, None, 1);
    while let Some((_, id)) = rows.next() {
        let Some(row) = call
            .view
            .get(&turn_row_key_in(conv, id))
            .filter(|r| call.cx.place.is_inside(&r.place))
        else {
            continue;
        };
        if turn_kept(&row).is_some_and(|k| k.room == room)
            && let Ok(at) = row.field_in_form::<Moment>("at")
        {
            return Some(Some(at));
        }
    }
    Some(None)
}

/// This machine's word on its line rows (`talk.line`, one machine's): `whole` when the last head move wrote the main
/// line to its head whole (every mark under a parent it was shown), `owed` when it left a mark unwritten under a parent
/// its mover was not shown. Of the kind of this machine's head, so it travels nowhere, as the line rows do not.
pub(super) fn line_state_key(room: Id) -> RowKey {
    RowKey::new(
        kinds::HEAD,
        [conversation_row_key(room).key.as_slice(), b"/head/line"].concat(),
    )
}
pub(super) const LINE_WHOLE: &[u8] = b"whole";
pub(super) const LINE_OWED: &[u8] = b"owed";

/// The version of the head's row as it was read, and the marks to write: each a turn and the next one on the line.
type HeadMarks = (Option<Id>, Vec<(Id, Id)>);

/// `talk.head.move` by the index (q117 of row m3-talk-other-verbs-flat-in-old-vault): from the head that stands up and
/// from `to` up, one step each in turn, to their first common turn, and the marks from there down to `to` that differ
/// from the line rows held. The line above that turn is the head's, whole: this machine's last whole move said so, its
/// head row names `from` and no turn of another machine carried the head on since (each post on the head marks its
/// own step). So the move costs its distance, not the room's age, and leaves the line rows the whole write leaves.
/// `None` (the move reads the room and writes the line whole, as before): no index, `from` none, no word of a whole
/// line, the head not `from` as written, a turn on the way not shown or in a thread, or a loop.
pub(super) fn head_move_marks(
    call: &Call<'_>,
    room: Id,
    from: Option<Id>,
    to: Id,
) -> Option<HeadMarks> {
    let from = from?;
    if !crate::room_index_written()
        || call.view.get(&marker_key(room)).is_none()
        || call.view.get(&place_marker_key(room)).is_none()
        || call.view.get(&links_marker_key(room)).is_none()
    {
        return None;
    }
    if call.view.get(&line_state_key(room))?.body.as_slice() != LINE_WHOLE {
        return None;
    }
    let head_row = call.view.get(&crate::turn_plan::head_key(room))?;
    if postcard::from_bytes::<Id>(&head_row.body).ok()? != from {
        return None;
    }
    let points = Points::new(call, room);
    // The head by the turns that follow it (row m3-room-page-stops-at-the-room-head): the families by parent are
    // complete here (the links marker above).
    if points.head_by_parent()? != from {
        return None;
    }
    // One step up the trunk: `Some(None)` at a root, `None` when the parent is not a shown trunk turn.
    let step = |id: Id| -> Option<Option<Id>> {
        let turn = points.turn(id).filter(|turn| turn.thread.is_none())?;
        match turn.follows {
            None => Some(None),
            Some(parent) => points
                .turn(parent)
                .filter(|turn| turn.thread.is_none())
                .map(|_| Some(parent)),
        }
    };
    step(to)?;
    step(from)?;
    let (mut to_path, mut from_path) = (vec![to], vec![from]);
    let (mut to_seen, mut from_seen) = (BTreeSet::from([to]), BTreeSet::from([from]));
    let (mut to_root, mut from_root) = (false, false);
    let common = loop {
        let (to_last, from_last) = (*to_path.last()?, *from_path.last()?);
        if from_seen.contains(&to_last) {
            break Some(to_last);
        }
        if to_seen.contains(&from_last) {
            break Some(from_last);
        }
        if to_root && from_root {
            break None;
        }
        if !to_root {
            match step(to_last)? {
                Some(parent) if to_seen.insert(parent) => to_path.push(parent),
                Some(_) => return None,
                None => to_root = true,
            }
        }
        if !from_root {
            match step(from_last)? {
                Some(parent) if from_seen.insert(parent) => from_path.push(parent),
                Some(_) => return None,
                None => from_root = true,
            }
        }
    };
    if let Some(common) = common {
        let at = to_path.iter().position(|id| *id == common)?;
        to_path.truncate(at + 1);
    }
    let held = |parent: Id| {
        call.view
            .get(&crate::turn_plan::line_key(room, parent))
            .and_then(|row| postcard::from_bytes::<Id>(&row.body).ok())
    };
    let marks = to_path
        .windows(2)
        .rev()
        .map(|pair| (pair[1], pair[0]))
        .filter(|(parent, child)| held(*parent) != Some(*child))
        .collect();
    Some((Some(head_row.version()), marks))
}

/// The room's standing by the index (rows m3-talk-turn-plan-flat-in-old-vault and m3-talk-other-verbs-flat-in-old-vault):
/// this machine's head, the newest turn shown, each turn of `named`, the turn of each message of `messages` (when
/// this act is shown it), and, from `chain_from` up, the chain of thread turns to the trunk turn they hang off (a
/// quote of a thread turn reads on the branch it lies on), each with its messages (each one quotable as the whole
/// read makes it), its tail and the close of its session. A turn whose parent is not read is cut there
/// (`Standing::chain_cut`). `None`: no index this act is shown, or this machine's head is a turn it is not shown.
pub(super) fn read_named(
    call: &Call<'_>,
    room: Id,
    named: &[Option<Id>],
    messages: &[Id],
    chain_from: Option<Id>,
) -> Option<Read> {
    read_named_with_needs(
        call,
        room,
        named,
        messages,
        chain_from,
        ReadNeeds::default(),
    )
}

fn read_named_with_needs(
    call: &Call<'_>,
    room: Id,
    named: &[Option<Id>],
    messages: &[Id],
    chain_from: Option<Id>,
    mut needs: ReadNeeds,
) -> Option<Read> {
    // A post completes the families by thread and by parent, and by ask (row m3-place-asks-read-by-its-ask-index), of
    // a room that has none from a whole read: so read whole.
    if !crate::room_index_written()
        || call.view.get(&marker_key(room)).is_none()
        || call.view.get(&place_marker_key(room)).is_none()
        || call.view.get(&links_marker_key(room)).is_none()
        || !asks_marker_current(call, room)
    {
        return None;
    }
    let points = Points::new(call, room);
    // The head by the turns that follow it (row m3-post-read-stops-at-the-room-head): the families by parent are
    // complete here (the links marker above), so the read stops at the head, however old its turn.
    let head = points.head_by_parent();
    if head.is_some_and(|head| points.turn(head).is_none()) {
        return None;
    }
    let newest = points
        .walk(NEWEST, None, 1)
        .into_iter()
        .next()
        .map(|(id, _)| id);
    let mut texts = BTreeMap::new();
    let mut standing = crate::turn_plan::Standing {
        head,
        head_version: call
            .view
            .get(&crate::turn_plan::head_key(room))
            .map(|row| row.version()),
        ..Default::default()
    };
    let mut wanted: BTreeSet<Id> = [head, newest].into_iter().flatten().collect();
    // A caller can swap a turn and a message. Try the other kind only on a miss;
    // as for a valid link, the index locates a turn but its kept rows decide sight.
    for &id in named.iter().flatten() {
        if points.turn(id).is_some() {
            wanted.insert(id);
        } else if let Some(turn) = points.turn_of_message_cached(id) {
            wanted.insert(turn);
            needs.messages_for.insert(turn);
        }
    }
    for &message in messages {
        if let Some(turn) = points.turn_of_message_cached(message) {
            wanted.insert(turn);
            needs.messages_for.insert(turn);
        } else if points.turn(message).is_some() {
            wanted.insert(message);
            needs.messages_for.insert(message);
        }
    }
    // The branch a quote reads from: its thread turns up to the trunk turn they hang off, at most as many as it holds.
    let mut cursor = chain_from;
    while let Some(id) = cursor {
        let Some(turn) = points.turn(id) else { break };
        wanted.insert(id);
        cursor = turn.follows.filter(|_| turn.thread.is_some());
    }
    let mut checked_sessions = BTreeSet::new();
    for id in &wanted {
        let Some(turn) = points.turn(*id) else {
            continue;
        };
        let load_messages = needs.messages_for.contains(id);
        let mut standing_turn = if load_messages {
            let private_thread = turn.thread.filter(|_| {
                points
                    .kept(&turn_row_key_in(points.conv, *id))
                    .is_some_and(|row| row.place != call.cx.place)
            });
            let standing_turn = points.standing(*id, turn, &mut texts);
            for message in &standing_turn.messages {
                let scalars = if needs.count_scalars {
                    texts
                        .get(message)
                        .map_or(0, |(_, text, _): &Held| text.chars().count())
                } else {
                    0
                };
                standing.quotable.insert(
                    *message,
                    crate::turn_plan::Quotable {
                        turn: *id,
                        scalars: u32::try_from(scalars).unwrap_or(u32::MAX),
                        private_thread,
                    },
                );
            }
            standing_turn
        } else {
            StandingTurn {
                id: *id,
                end: turn.end,
                row: turn,
                live: true,
                messages: Vec::new(),
                tail: None,
            }
        };
        if needs.tail_for == Some(*id) {
            standing_turn.tail = super::tail_of(call, room, *id);
        }
        if checked_sessions.insert(standing_turn.row.session)
            && call
                .view
                .get(&crate::turn_plan::closed_key(
                    room,
                    standing_turn.row.session,
                ))
                .is_some()
        {
            standing.closed_sessions.insert(standing_turn.row.session);
        }
        standing.turns.push(standing_turn);
    }
    let shown: BTreeMap<_, _> = standing
        .turns
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id, i))
        .collect();
    standing.chain_cut = standing
        .turns
        .iter()
        .filter(|turn| {
            turn.row
                .follows
                .is_some_and(|parent| !shown.contains_key(&parent))
        })
        .map(|turn| turn.id)
        .collect();
    Some(Read {
        standing,
        shown,
        shown_sessions: checked_sessions,
        messages: texts,
        ..Read::default()
    })
}

/// Open ask candidates (including carried answers to requests), oldest first; and each
/// turn or message that answers a message, under the message it answers (q164, row m3-place-asks-read-by-its-ask-index):
/// a room's open asks are read by them, not by decoding the room whole. Ids alone, each row at its own turn's (or
/// message's) place, so a row is shown where its turn is; a read confirms each id by a point read of its row. Complete
/// under the marker [`asks_marker_key`].
const ASK: u8 = b'k';
/// When an ask leaves ASK, remember which answer closed it. An erase does not call the pack,
/// and the answer may be outside a later reader's view (see `asks_to_recheck`).
const CLOSED_ASK: u8 = b'c';
const ANSWERED: u8 = b'n';
const JOB_END: u8 = b'j';

/// The marker of complete families by ask and by answered message: written once, by a new room's
/// first post or by the post that completes them ([`complete_asks`]).
pub(super) fn asks_marker_key(room: Id) -> RowKey {
    RowKey::new(
        kinds::ROOM_INDEX,
        [base(room).as_slice(), b"/asks"].concat(),
    )
}

const ASKS_AND_JOB_ENDS_MARKER: &[u8] = b"indexed by ask and job end";

/// Whether `room` already holds the current ask+job-end index marker.
pub(super) fn asks_marker_current(call: &Call<'_>, room: Id) -> bool {
    call.view
        .get(&asks_marker_key(room))
        .is_some_and(|row| row.body.as_slice() == ASKS_AND_JOB_ENDS_MARKER)
}

/// A turn that place_asks counts as an ask when it is shown: addressed to people, answering no
/// message, asking nothing again.
pub(super) fn is_ask(turn: &Turn) -> bool {
    !turn.addressed_to.is_empty() && turn.answers.is_none() && turn.asks_again.is_none()
}

/// The rows of one turn in the families by ask, answered message and job end, at the turn's place.
pub(super) fn ask_rows(room: Id, place: Place, turn: &Turn, id: Id) -> Result<Vec<Draft>, Refusal> {
    let mut rows = Vec::new();
    if is_ask(turn) {
        rows.push(naming(by_time(room, ASK, turn.at, id), place, id)?);
    }
    if let Some(answered) = turn.answers {
        let key = [
            family(room, ANSWERED).as_slice(),
            &answered.to_stored(),
            &id.to_stored(),
        ]
        .concat();
        rows.push(naming(key, place, id)?);
    }
    if turn.mark == Some(TurnMark::JobEnd) {
        rows.push(naming(by_time(room, JOB_END, turn.at, id), place, id)?);
    }
    Ok(rows)
}

/// The row of one message that answers a message, under the message it answers, naming its turn.
pub(super) fn answering_message_row(
    room: Id,
    place: Place,
    message: &Message,
    id: Id,
) -> Result<Option<Draft>, Refusal> {
    message
        .answers
        .map(|answered| {
            let key = [
                family(room, ANSWERED).as_slice(),
                &answered.to_stored(),
                &id.to_stored(),
            ]
            .concat();
            naming(key, place, message.turn)
        })
        .transpose()
}

/// A direct answer closes an ask even under the stricter routing rule in `carrier`.
/// Other answers (including carried ones) need that rule's current settings and owners.
fn direct_answer(ask: &Turn, author: Id, to: &[Id], mark: Option<TurnMark>, end: End) -> bool {
    mark.is_none()
        && end == End::Complete
        && to == [ask.author]
        && ask.addressed_to.contains(&author)
}

const REQUEST_ANSWER: &str = "answer to request ";

/// All the pieces of a post share one answer link. Follow the planned link, not the input
/// (a stream can drop it), to the shown turn that actually holds that message.
fn answered_ask<'a>(read: &'a Read, plan: &PostPlan) -> Option<(&'a StandingTurn, Id)> {
    let mid = plan
        .new_turn
        .as_ref()
        .and_then(|turn| turn.answers)
        .or_else(|| plan.messages.first()?.row.answers)?;
    let id = read.message_turn(&mid)?;
    let ask = &read.standing.turns[*read.shown.get(&id)?];
    // A reply to a request must still close the request after somebody replies to it.
    if !is_ask(&ask.row) {
        return None;
    }
    let request = ask
        .messages
        .iter()
        .filter_map(|id| read.messages.get(id))
        .any(|(message, text, _)| message.order == 0 && text.starts_with(REQUEST_ANSWER));
    (!request).then_some((ask, mid))
}

/// Retire the candidate in the same batch as its ANSWERED rows. When upgrading, don't
/// create the candidate in `complete_asks` only to delete it again in this batch.
pub(super) fn index_asks(
    call: &Call<'_>,
    read: &Read,
    room: Id,
    place: Place,
    plan: &PostPlan,
    mut batch: Batch,
) -> Result<Batch, Refusal> {
    let current = asks_marker_current(call, room);
    let mut skip = None;
    if let Some((ask, mid)) = answered_ask(read, plan) {
        let key = RowKey::new(kinds::ROOM_INDEX, by_time(room, ASK, ask.row.at, ask.id));
        let held = call.view.get(&key);
        let here = match &held {
            Some(row) => row.place == place && row.read::<Id>() == Some(ask.id),
            None => {
                !current
                    && call
                        .view
                        .get(&turn_row_key(room, ask.id))
                        .is_some_and(|row| row.place == place)
            }
        };
        if here {
            if let Some(row) = held {
                batch = batch
                    .expect(key.clone(), Expected::Version(row.version()))
                    .delete(key.clone());
            }
            // A complete, single-part reply has a stable end. For multiple pieces the
            // last visible end can change, so a detailed read must judge it again.
            let direct = plan.new_turn.as_ref().is_some_and(|t| {
                plan.messages.len() <= 1
                    && direct_answer(&ask.row, t.author, &t.addressed_to, t.mark, t.end)
            });
            let closed = by_time(room, CLOSED_ASK, ask.row.at, ask.id);
            batch = batch.put(Draft::of(
                RowKey::new(kinds::ROOM_INDEX, closed),
                kinds::ROOM_INDEX,
                place,
                &(mid, plan.turn, direct),
            ));
            skip = Some(key.key);
        }
    }
    if current {
        Ok(batch)
    } else {
        complete_asks(call, read, room, place, batch, skip)
    }
}

/// Completes or upgrades the families by ask, answered message and job end for an older room
/// on its next post.
fn complete_asks(
    call: &Call<'_>,
    read: &Read,
    room: Id,
    place: Place,
    mut batch: Batch,
    skip: Option<Vec<u8>>,
) -> Result<Batch, Refusal> {
    let conv = conversation_of(room);
    let mut standing: BTreeSet<Vec<u8>> = [ASK, ANSWERED, JOB_END]
        .into_iter()
        .flat_map(|f| call.view.scan(&kinds::ROOM_INDEX, &family_in(conv, f)))
        .map(|(key, _)| key)
        .collect();
    standing.extend(skip);
    for turn in read
        .standing
        .turns
        .iter()
        .filter(|t| !read.standing.unseen.contains(&t.id))
    {
        let Some(at) = read.turn_place(call, conv, turn.id) else {
            continue;
        };
        for draft in ask_rows(room, at, &turn.row, turn.id)? {
            batch = add_once(&mut standing, batch, draft);
        }
    }
    for (id, (message, ..)) in &read.messages {
        let Some(at) = read.message_place(call, conv, message.turn, *id) else {
            continue;
        };
        if let Some(draft) = answering_message_row(room, at, message, *id)? {
            batch = add_once(&mut standing, batch, draft);
        }
    }
    let marker = asks_marker_key(room);
    let existing = call.view.get(&marker);
    let expected = existing
        .as_ref()
        .map_or(core_pack_api::rows::store::Expected::Absent, |row| {
            core_pack_api::rows::store::Expected::Version(row.version())
        });
    let marker_place = existing.map_or(place, |row| row.place);
    Ok(batch.expect(marker.clone(), expected).put(Draft::new(
        marker,
        kinds::ROOM_INDEX,
        marker_place,
        ASKS_AND_JOB_ENDS_MARKER.to_vec(),
    )))
}

/// One shown turn that answers a message of an ask, with the facts needed for bound closure.
pub(crate) struct AnsweringTurn {
    pub author: Id,
    pub room: Id,
    pub place: Place,
    pub mark: Option<TurnMark>,
    pub addressed_to: Vec<Id>,
    pub effective_end: End,
    pub answers_message: Id,
}

/// One ask a room's family by ask names, as the act's view shows it.
pub(crate) struct IndexedAsk {
    pub id: Id,
    pub place: Place,
    pub turn: Turn,
    pub effective_end: End,
    pub messages: Vec<(u32, Id, String)>,
    pub answers_from: Vec<AnsweringTurn>,
    pub answered: bool,
}

/// One shown `TurnMark::JobEnd` turn in a room, for verified bound job closure: ids and marks, none of its words.
#[derive(Serialize, Deserialize)]
pub(crate) struct IndexedJobEnd {
    pub place: Place,
    pub turn: Turn,
    pub effective_end: End,
    /// The requests its first line names.
    pub requests: Vec<Id>,
}

/// The asks and (when detailed) job ends of one indexed room.
pub(crate) struct IndexedRoom {
    pub asks: Vec<IndexedAsk>,
    pub job_ends: Vec<IndexedJobEnd>,
}

pub(in crate::body) fn turn_message_rows(
    call: &Call<'_>,
    conv: ConversationId,
    turn_id: Id,
) -> Vec<(Id, Row)> {
    let prefix = turn_row_key_in(conv, turn_id);
    call.view
        .scan(&TABLE_MESSAGE, &prefix.key)
        .into_iter()
        .filter_map(|(key, row)| Some((crate::kept_forms::own_id(&key)?, row)))
        .collect()
}

fn decode_turn_messages(turn_id: Id, rows: Vec<(Id, Row)>) -> Vec<(u32, Id, String, Option<End>)> {
    let mut msgs: Vec<_> = rows
        .into_iter()
        .filter_map(|(mid, row)| {
            let (message, text, _) = message_of(&row)?;
            (message.turn == turn_id).then_some((message.order, mid, text, message.end))
        })
        .collect();
    msgs.sort_by_key(|(order, id, _, _)| (*order, *id));
    msgs
}

fn effective_end_of(turn_end: End, msgs: &[(u32, Id, String, Option<End>)]) -> End {
    msgs.last()
        .map_or(turn_end, |(_, _, _, end)| end.unwrap_or(End::Incomplete))
}

/// An answer can be erased without a post, or hidden from this reader. Keep just the
/// exceptions in the Gate's per-view sum: it invalidates the sum when any table we read
/// changes. A clock poll on the same view need not walk past answers at all. Views that
/// don't keep sums do the same point confirmations each time.
fn asks_to_recheck(
    call: &Call<'_>,
    room: Id,
    conv: ConversationId,
    detailed: bool,
) -> Option<Vec<Id>> {
    let prefix = family_in(conv, CLOSED_ASK);
    let what = postcard::to_allocvec(&(&prefix, call.cx.place, detailed)).ok()?;
    let view = call.view.view;
    if let Some(kept) = view.kept(&what) {
        return postcard::from_bytes(&kept).ok();
    }
    let mut check = Vec::new();
    for (key, row) in call.view.scan(&kinds::ROOM_INDEX, &prefix) {
        let Some((_, ask)) = key.get(prefix.len()..).and_then(of_time_suffix) else {
            continue;
        };
        let confirmed = row
            .read::<(Id, Id, bool)>()
            .is_some_and(|(mid, by, direct)| {
                (!detailed || direct)
                    && call
                        .view
                        .get(&turn_row_key_in(conv, by))
                        .filter(|r| r.place == call.cx.place)
                        .and_then(|r| turn_kept(&r))
                        .is_some_and(|kept| kept.room == room && kept.answers == Some(mid))
                    && call
                        .view
                        .get(&message_row_key_in(conv, ask, mid))
                        .is_some_and(|r| call.cx.place.is_inside(&r.place))
            });
        if !confirmed {
            check.push(ask);
        }
    }
    view.keep(&what, &postcard::to_allocvec(&check).ok()?);
    Some(check)
}

/// The asks (and, when `detailed`, job ends and answering turn facts) of `room` by its index.
/// `None` when the required marker is absent so the caller falls back to a whole-room scan.
pub(crate) fn asks_by_index(call: &Call<'_>, room: Id, detailed: bool) -> Option<IndexedRoom> {
    let marker = call.view.get(&asks_marker_key(room))?;
    if detailed && marker.body.as_slice() != ASKS_AND_JOB_ENDS_MARKER {
        return None;
    }
    let place = call.cx.place;
    let conv = conversation_of(room);
    let mut seen = BTreeSet::new();
    let mut asks = Vec::new();
    let candidates = call
        .view
        .scan(&kinds::ROOM_INDEX, &family_in(conv, ASK))
        .into_iter()
        .filter_map(|(_, row)| row.read::<Id>());
    for id in candidates.chain(asks_to_recheck(call, room, conv, detailed)?) {
        if !seen.insert(id) {
            continue;
        }
        let Some(turn_row) = call
            .view
            .get(&turn_row_key_in(conv, id))
            .filter(|r| r.place.is_inside(&place))
        else {
            continue;
        };
        let Some((turn, _, _)) = turn_of_in(&turn_row, room, conv) else {
            continue;
        };
        if turn.room != room || !is_ask(&turn) {
            continue;
        }
        // A legacy ASK may already be answered. Check all its visible message ids before
        // decoding any one of their texts, and reuse the same scan for an open turn.
        let rows = turn_message_rows(call, conv, id);
        let (answered, answers_from) =
            collect_answers(call, room, conv, (&rows, turn_row.place), detailed);
        let closed = if detailed {
            answers_from.iter().any(|a| {
                a.room == room
                    && a.place == place
                    && direct_answer(&turn, a.author, &a.addressed_to, a.mark, a.effective_end)
            })
        } else {
            answered
        };
        // The family also holds replies to requests. Their first line still closes the
        // request. Stored strings are contiguous UTF-8; only a possible match needs decoding.
        if closed
            && !rows.iter().any(|(_, row)| {
                row.body
                    .windows(REQUEST_ANSWER.len())
                    .any(|w| w == REQUEST_ANSWER.as_bytes())
            })
        {
            continue;
        }
        let full = decode_turn_messages(id, rows);
        let effective_end = effective_end_of(turn.end, &full);
        let messages = full.into_iter().map(|(o, mid, t, _)| (o, mid, t)).collect();
        asks.push(IndexedAsk {
            id,
            place: turn_row.place,
            turn,
            effective_end,
            messages,
            answers_from,
            answered,
        });
    }
    asks.sort_by_key(|a| (a.turn.at, a.id));
    let job_ends = if detailed {
        indexed_job_ends(call, room, conv)?
    } else {
        Vec::new()
    };
    Some(IndexedRoom { asks, job_ends })
}

fn collect_answers(
    call: &Call<'_>,
    room: Id,
    conv: ConversationId,
    (messages, place): (&[(Id, Row)], Place),
    detailed: bool,
) -> (bool, Vec<AnsweringTurn>) {
    if !detailed {
        let any = messages
            .iter()
            .any(|(mid, _)| answered_shown(call, room, conv, (*mid, place)));
        return (any, Vec::new());
    }
    let mut out = Vec::new();
    for (mid, _) in messages {
        out.extend(answering_turns_for(call, room, conv, (*mid, place)));
    }
    (!out.is_empty(), out)
}

/// The room's job ends, kept in the view's sum as [`asks_to_recheck`] keeps its own.
fn indexed_job_ends(call: &Call<'_>, room: Id, conv: ConversationId) -> Option<Vec<IndexedJobEnd>> {
    let prefix = family_in(conv, JOB_END);
    let what = postcard::to_allocvec(&(&prefix, call.cx.place)).ok()?;
    let view = call.view.view;
    if let Some(kept) = view.kept(&what) {
        return postcard::from_bytes(&kept).ok();
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (_, row) in call.view.scan(&kinds::ROOM_INDEX, &prefix) {
        let Ok(id) = postcard::from_bytes::<Id>(&row.body) else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        let Some(turn_row) = call
            .view
            .get(&turn_row_key_in(conv, id))
            .filter(|r| r.place.is_inside(&call.cx.place))
        else {
            continue;
        };
        let Some((turn, _, _)) = turn_of_in(&turn_row, room, conv) else {
            continue;
        };
        if turn.room != room || turn.mark != Some(TurnMark::JobEnd) {
            continue;
        }
        let msgs = decode_turn_messages(id, turn_message_rows(call, conv, id));
        let effective_end = effective_end_of(turn.end, &msgs);
        let first = msgs.iter().find(|(order, ..)| *order == 0);
        out.push(IndexedJobEnd {
            place: turn_row.place,
            turn,
            effective_end,
            requests: first
                .map(|(_, _, text, _)| requests_named(text))
                .unwrap_or_default(),
        });
    }
    view.keep(&what, &postcard::to_allocvec(&out).ok()?);
    Some(out)
}

/// Reads only `TurnKept` from a `TABLE_TURN` row without decoding `text` or re-encoding `TurnBody`.
pub(in crate::body) fn turn_kept(row: &Row) -> Option<crate::kept_forms::TurnKept> {
    let bytes = row.field_in_form::<Vec<u8>>("kept").ok()?;
    core_pack_api::rows::form::decode(&bytes).ok()
}

/// Confirmation needs the link and the last end, not the answering message's text.
pub(in crate::body) fn message_kept(row: &Row) -> Option<crate::kept_forms::MessageKept> {
    let bytes = row.field_in_form::<Vec<u8>>("kept").ok()?;
    core_pack_api::rows::form::decode(&bytes).ok()
}

pub(in crate::body) fn answer_end(call: &Call<'_>, room: Id, turn: Id, end: End) -> End {
    answer_end_in(call, conversation_of(room), turn, end)
}

fn answer_end_in(call: &Call<'_>, conv: ConversationId, turn: Id, end: End) -> End {
    turn_message_rows(call, conv, turn)
        .into_iter()
        .filter_map(|(id, row)| {
            let order = row.field_in_form::<u32>("order").ok()?;
            Some((order, id, message_kept(&row)?.end))
        })
        .max_by_key(|(order, id, _)| (*order, *id))
        .map_or(end, |(_, _, e)| e.unwrap_or(End::Incomplete))
}

/// What the family by answered message names under `message`: each turn or message that answers it, with the turn it
/// stands in (itself, for a turn). Ids alone, each confirmed by a point read.
fn answers_to(call: &Call<'_>, conv: ConversationId, message: Id) -> Vec<(Id, Id)> {
    let prefix = [family_in(conv, ANSWERED).as_slice(), &message.to_stored()].concat();
    let rows = call.view.scan(&kinds::ROOM_INDEX, &prefix);
    rows.into_iter()
        .filter_map(|(key, row)| {
            let by = Id::from_stored(key.get(prefix.len()..)?)?;
            Some((by, postcard::from_bytes(&row.body).ok()?))
        })
        .collect()
}

/// Whether the act's view gives the message `by` of `turn`, and it answers `message`, the message of an ask at `place`.
/// A row read by its key can stand in a thread at a place inside the ask's own: no scan of the room serves that one
/// there, and it closes the ask inside the thread alone (TALK-N10).
fn message_answers(
    call: &Call<'_>,
    conv: ConversationId,
    (by, turn): (Id, Id),
    (message, place): (Id, Place),
) -> bool {
    call.view
        .get(&message_row_key_in(conv, turn, by))
        .filter(|row| place.is_inside(&row.place))
        .and_then(|row| message_kept(&row))
        .is_some_and(|kept| kept.answers == Some(message))
}

fn answering_turns_for(
    call: &Call<'_>,
    room: Id,
    conv: ConversationId,
    (message, place): (Id, Place),
) -> Vec<AnsweringTurn> {
    let mut seen_turns = BTreeSet::new();
    let mut out = Vec::new();
    for (by, turn_id) in answers_to(call, conv, message) {
        if seen_turns.contains(&turn_id) {
            continue;
        }
        let Some(turn_row) = call
            .view
            .get(&turn_row_key_in(conv, turn_id))
            .filter(|r| r.place.is_inside(&call.cx.place) && place.is_inside(&r.place))
        else {
            continue;
        };
        let Some((turn, _, _)) = turn_of_in(&turn_row, room, conv) else {
            continue;
        };
        let matches = if by == turn_id {
            turn.answers == Some(message)
        } else {
            message_answers(call, conv, (by, turn_id), (message, place))
        };
        if !matches {
            continue;
        }
        seen_turns.insert(turn_id);
        let effective_end = answer_end_in(call, conv, turn_id, turn.end);
        out.push(AnsweringTurn {
            author: turn.author,
            room: turn.room,
            place: turn_row.place,
            mark: turn.mark,
            addressed_to: turn.addressed_to,
            effective_end,
            answers_message: message,
        });
    }
    out
}

/// Whether a turn or a message the act's view gives, at a place that holds the ask's `place`,
/// answers `message`, by the family by answered message, each id confirmed by a point read.
fn answered_shown(
    call: &Call<'_>,
    room: Id,
    conv: ConversationId,
    (message, place): (Id, Place),
) -> bool {
    answers_to(call, conv, message)
        .into_iter()
        .any(|(by, turn)| {
            if by != turn {
                return message_answers(call, conv, (by, turn), (message, place));
            }
            call.view
                .get(&turn_row_key_in(conv, turn))
                .filter(|r| r.place.is_inside(&call.cx.place) && place.is_inside(&r.place))
                .and_then(|r| turn_kept(&r))
                .is_some_and(|k| k.room == room && k.answers == Some(message))
        })
}

/// Whether any visible message of the room answers `message` (ignoring turn-level answers already
/// collected by the caller), by the `ANSWERED` index family.
pub(super) fn message_answered_by_message(
    call: &Call<'_>,
    conv: ConversationId,
    message: Id,
) -> bool {
    answers_to(call, conv, message)
        .into_iter()
        .any(|(by, turn)| {
            by != turn && message_answers(call, conv, (by, turn), (message, call.cx.place))
        })
}

/// Prefix of `ROOM_BY_PLACE`'s oldest-first family for `place` when `room`'s by-place index is
/// complete at `place`.
pub(in crate::body) fn place_oldest_prefix(
    call: &Call<'_>,
    room: Id,
    place: Place,
) -> Option<Vec<u8>> {
    call.view
        .get(&place_marker_key(room))
        .filter(|r| r.place == place)?;
    let print = place_print(&place).ok()?;
    let prefix = [place_families(room, &print).as_slice(), &[OLDEST], b"/"].concat();
    let view = call.view.view;
    let covered = match view.kept(&prefix) {
        Some(kept) => kept == [1],
        None => {
            let covered = covers_room_turns(call, room, &prefix);
            view.keep(&prefix, &[u8::from(covered)]);
            covered
        }
    };
    covered.then_some(prefix)
}

/// An older writer can add turns without updating either index after the markers were
/// written. Compare visible ids, not counts (an erased turn can leave an index row).
/// The view keeps this check across relay polls until the rows it read change.
fn covers_room_turns(call: &Call<'_>, room: Id, oldest: &[u8]) -> bool {
    use core_pack_api::rows::store::ROWS_A_LOOK;

    let indexed: BTreeSet<_> = call
        .view
        .scan(&kinds::ROOM_BY_PLACE, oldest)
        .into_iter()
        .filter_map(|(key, _)| of_time_suffix(key.get(oldest.len()..)?).map(|(_, id)| id))
        .collect();
    let mut cursor = conversation_row_key(room).key;
    let end = super::prefix_upper_bound(&cursor);
    loop {
        let rows = call
            .view
            .scan_range(&kinds::TURN, &cursor, end.as_deref(), ROWS_A_LOOK);
        for (key, _) in &rows {
            if !crate::kept_forms::own_id(key).is_some_and(|id| indexed.contains(&id)) {
                return false;
            }
        }
        if rows.len() < ROWS_A_LOOK {
            return true;
        }
        if let Some((last, _)) = rows.last() {
            cursor.clone_from(last);
            cursor.push(0);
        }
    }
}

/// Decodes `(Moment, Id)` from an oldest-first family key suffix.
pub(in crate::body) fn of_oldest_suffix(suffix: &[u8]) -> Option<(Moment, Id)> {
    of_time_suffix(suffix)
}

/// True when `room`'s current ask index stands at the act's place and every indexed place in `/q/`
/// is that place (so no private thread at another place can hold unindexed answers).
fn relay_asks_indexed(call: &Call<'_>, room: Id) -> bool {
    let place = call.cx.place;
    let Some(marker) = call.view.get(&asks_marker_key(room)) else {
        return false;
    };
    if marker.place != place || marker.body.as_slice() != ASKS_AND_JOB_ENDS_MARKER {
        return false;
    }
    call.view
        .scan(&kinds::ROOM_BY_PLACE, &places_prefix(room))
        .into_iter()
        .all(|(_, row)| postcard::from_bytes::<Place>(&row.body).is_ok_and(|p| p == place))
}

/// Candidate ask turns for `talk.relay.read`: every `ASK` row plus any `CLOSED_ASK` row whose
/// non-`asks_again` answer is not confirmed visible to this reader (memoized in `view.kept`).
/// `None` where the act does not stand at the place of the room's current ask index (TALK-N10): the
/// families of another place are no proof of what it is shown.
pub(in crate::body) fn relay_ask_candidates(
    call: &Call<'_>,
    room: Id,
    conv: ConversationId,
) -> Option<Vec<Id>> {
    if !relay_asks_indexed(call, room) {
        return None;
    }
    let prefix = family_in(conv, CLOSED_ASK);
    let what = postcard::to_allocvec(&(&prefix, call.cx.place, "relay")).ok()?;
    let view = call.view.view;
    let recheck: Vec<Id> = match view.kept(&what) {
        Some(kept) => postcard::from_bytes(&kept).ok()?,
        None => {
            let mut check = Vec::new();
            for (key, row) in call.view.scan(&kinds::ROOM_INDEX, &prefix) {
                let Some((_, ask)) = key.get(prefix.len()..).and_then(of_time_suffix) else {
                    continue;
                };
                let confirmed = row.read::<(Id, Id, bool)>().is_some_and(|(mid, by, _)| {
                    call.view
                        .get(&turn_row_key_in(conv, by))
                        .and_then(|r| turn_kept(&r))
                        .is_some_and(|k| {
                            k.room == room && k.asks_again.is_none() && k.answers == Some(mid)
                        })
                        && call.view.get(&message_row_key_in(conv, ask, mid)).is_some()
                });
                if !confirmed {
                    check.push(ask);
                }
            }
            view.keep(&what, &postcard::to_allocvec(&check).ok()?);
            check
        }
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for id in call
        .view
        .scan(&kinds::ROOM_INDEX, &family_in(conv, ASK))
        .into_iter()
        .filter_map(|(_, row)| row.read::<Id>())
        .chain(recheck)
    {
        if seen.insert(id) {
            out.push(id);
        }
    }
    Some(out)
}

/// Whether any visible non-`asks_again` turn (or message of a non-`asks_again`/unshown turn) in
/// `room` answers `message`, matching `relay::scan_room_mail`.
pub(in crate::body) fn relay_message_answered(
    call: &Call<'_>,
    room: Id,
    conv: ConversationId,
    message: Id,
) -> bool {
    let kept = |turn: Id| {
        let row = call.view.get(&turn_row_key_in(conv, turn))?;
        turn_kept(&row)
    };
    answers_to(call, conv, message)
        .into_iter()
        .any(|(by, turn)| {
            if by == turn {
                kept(turn).is_some_and(|k| {
                    k.room == room && k.asks_again.is_none() && k.answers == Some(message)
                })
            } else {
                // A message whose turn is not shown answers all the same.
                message_answers(call, conv, (by, turn), (message, call.cx.place))
                    && kept(turn).is_none_or(|k| k.asks_again.is_none())
            }
        })
}
