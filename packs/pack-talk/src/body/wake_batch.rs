//! Scan the room from one lead's cursor, retaining ids rather than whole pages of turns,
//! and choose what the batch is for: the Owner's words to this lead before any other turn.

use super::Call;
use super::kept::{self, owner_words};
use crate::forms::{
    End, RoomAfter, Turn, TurnMark, TurnSeen, WAKE_ADMIT_MAX, WAKE_PINGS_MAX, WakeFilter, WakeGate,
    WakeMarkTail, WakePing, WakeTurn,
};
use crate::kept_forms::{conversation_of, message_of, own_id, turn_of_in, turn_row_key_in};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::{ConversationId, TABLE_MESSAGE};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::View;
use std::collections::{BTreeMap, BTreeSet};

/// Upper bound of turn ids recorded in `WakeMark::took` (`finish_take` / `guarded_claim` truncate to 64).
const MAX_TOOK: usize = 64;

struct Eligible {
    turn: WakeTurn,
    at: Moment,
    owner_words: bool,
    job_end: bool,
}

#[derive(Default)]
struct Scan {
    seen: usize,
    /// True when populated by the indexed walk (every visible turn in `(before, end]` is in `scanned`).
    indexed: bool,
    /// Observed visible turns `(at, id)` in scan order.
    scanned: Vec<(Moment, Id)>,
    /// Earliest incomplete visible turn seen during the indexed scan.
    first_incomplete: Option<(Moment, Id)>,
    eligible: Vec<Eligible>,
    stops: Vec<(Moment, Id)>,
    pings: Vec<WakePing>,
}

pub(super) struct RoomBatch {
    pub read_on: Option<RoomAfter>,
    pub seen: usize,
    pub due: Option<String>,
    /// The Owner's words to the lead, then the other turns, each in the room's order.
    /// The first is the cause of the take, whatever a summary cuts from the end.
    pub took: Vec<Id>,
    /// Unlike the limited take summary, the complete batch is in room order.
    pub turns: Vec<WakeTurn>,
    turn_positions: Vec<(Moment, Id)>,
    pub stops: Vec<(Moment, Id)>,
    /// Whether other targets or visible undecided pings will still pin the cursor after this batch.
    pending: bool,
    /// Whether older pings were evicted past [`WAKE_PINGS_MAX`].
    pub evicted_pings: bool,
    /// Earliest unselected eligible turn, visible uncovered ping, or indexed incomplete turn.
    min_remaining: Option<(Moment, Id)>,
    /// True when `scanned` holds every visible turn in `(before, end]` (indexed walk).
    indexed: bool,
    scanned: Vec<(Moment, Id)>,
    covered_pings: Vec<(Moment, Id)>,
    /// The moments of the first and the newest due turn (the settle debounce reads them).
    pub first_at: Option<Moment>,
    pub newest_at: Option<Moment>,
    /// Under a gate: the turns it kept from waking the lead, oldest first, at most [`WAKE_PINGS_MAX`].
    pub pings: Vec<WakePing>,
}

/// Whether a turn passes a lane's gate: it addresses the lead, it is a job's end, it sits in a thread whose trunk is
/// the lead's own turn, the host admitted it, or (under [`WakeGate::MentionsAndOwner`]) it is the Owner's words to the
/// lead (`owner_words::sources`: addressed to nobody or to the lead).
#[allow(clippy::too_many_arguments)]
fn passes(
    call: &Call<'_>,
    conv: ConversationId,
    room: Id,
    lead: Id,
    filter: &WakeFilter,
    admitted: &BTreeSet<Id>,
    turn_id: Id,
    turn: &Turn,
    owners_words: bool,
    trunk_authors: &mut BTreeMap<Id, Option<Id>>,
) -> bool {
    if admitted.contains(&turn_id)
        || turn.addressed_to.contains(&lead)
        || turn.mark == Some(TurnMark::JobEnd)
        || (filter.gate == WakeGate::MentionsAndOwner && owners_words)
    {
        return true;
    }
    turn.thread.is_some_and(|trunk| {
        *trunk_authors.entry(trunk).or_insert_with(|| {
            call.view
                .get(&turn_row_key_in(conv, trunk))
                .and_then(|row| turn_of_in(&row, room, conv))
                .map(|(t, ..)| t.author)
        }) == Some(lead)
    })
}

fn turn_end_and_texts(
    call: &Call<'_>,
    conv: ConversationId,
    id: Id,
    turn_end: End,
    keep_texts: bool,
) -> (End, Option<Id>, Vec<String>) {
    let prefix = turn_row_key_in(conv, id).key;
    if !keep_texts {
        let mut last: Option<(u32, Id, End)> = None;
        for (key, row) in call.view.scan(&TABLE_MESSAGE, &prefix) {
            let (Some(mid), Some((body, _, _))) = (own_id(&key), message_of(&row)) else {
                continue;
            };
            if body.turn != id {
                continue;
            }
            let end = body.end.unwrap_or(End::Incomplete);
            if last.is_none_or(|(o, m, _)| (body.order, mid) >= (o, m)) {
                last = Some((body.order, mid, end));
            }
        }
        return (
            last.map_or(turn_end, |(_, _, end)| end),
            last.map(|(_, mid, _)| mid),
            Vec::new(),
        );
    }
    let mut held: Vec<(u32, Id, String, End)> = Vec::new();
    for (key, row) in call.view.scan(&TABLE_MESSAGE, &prefix) {
        let (Some(mid), Some((body, text, _))) = (own_id(&key), message_of(&row)) else {
            continue;
        };
        if body.turn != id {
            continue;
        }
        held.push((body.order, mid, text, body.end.unwrap_or(End::Incomplete)));
    }
    held.sort_by_key(|(order, mid, _, _)| (*order, *mid));
    let end = held.last().map_or(turn_end, |(_, _, _, end)| *end);
    let newest = held.last().map(|(_, mid, _, _)| *mid);
    let texts = held.into_iter().map(|(_, _, text, _)| text).collect();
    (end, newest, texts)
}

/// Read just the beginning of the joined message text, even when a word spans parts.
fn stop_word<'a>(texts: impl Iterator<Item = &'a str>) -> bool {
    let mut text = texts.flat_map(str::chars).skip_while(|c| c.is_whitespace());
    "/stop".chars().all(|c| text.next() == Some(c))
        && text.next().is_none_or(|c| c.is_ascii_whitespace())
}

fn is_owner_stop(owners: &BTreeSet<Id>, turn: &TurnSeen) -> bool {
    turn.end == End::Complete
        && owners.contains(&turn.row.author)
        && stop_word(turn.messages.iter().filter_map(|m| m.text.as_deref()))
}

impl Scan {
    fn select(mut self, read_on: Option<RoomAfter>) -> RoomBatch {
        let first_owner = self.eligible.iter().find(|t| t.owner_words);
        let selected = first_owner
            .or_else(|| self.eligible.first())
            .and_then(|t| t.turn.thread);
        let mut min_remaining: Option<(Moment, Id)> = None;
        let mut record_remaining = |pos: (Moment, Id)| {
            min_remaining = Some(match min_remaining {
                Some(cur) => cur.min(pos),
                None => pos,
            });
        };
        let mut pending = false;
        self.eligible.retain(|t| {
            if t.turn.thread == selected {
                true
            } else {
                pending = true;
                record_remaining((t.at, t.turn.turn));
                false
            }
        });
        let turns = &self.eligible;
        let first_at = turns.first().map(|t| t.at);
        let newest_at = turns.last().map(|t| t.at);
        let due = turns.last().map(|last| {
            if turns.iter().any(|t| t.owner_words) && turns.iter().any(|t| !t.owner_words) {
                "the Owner's words in the room"
            } else if last.job_end {
                "a job's end in the room"
            } else {
                "an answer in the room"
            }
            .to_owned()
        });
        let took = [true, false]
            .into_iter()
            .flat_map(|owner| {
                turns
                    .iter()
                    .filter(move |t| t.owner_words == owner)
                    .map(|t| t.turn.turn)
            })
            .take(MAX_TOOK)
            .collect();

        // A normal take reads through all earlier pings regardless of thread.
        // Visible later pings (and every visible ping on a stop-only or settling take)
        // remain undecided; pings evicted past WAKE_PINGS_MAX never keep the cursor pinned.
        let skip = self.pings.len().saturating_sub(WAKE_PINGS_MAX);
        let evicted_pings = skip > 0;
        let last_pos = turns.last().map(|last| (last.at, last.turn.turn));
        let mut covered_pings = Vec::new();
        for (i, ping) in self.pings.iter().enumerate() {
            let pos = (ping.at, ping.turn);
            if last_pos.is_some_and(|last| pos < last) {
                covered_pings.push(pos);
            } else if i >= skip {
                pending = true;
                record_remaining(pos);
            }
        }
        if pending && let Some(inc) = self.first_incomplete {
            record_remaining(inc);
        }
        let turn_positions = if pending {
            self.eligible.iter().map(|t| (t.at, t.turn.turn)).collect()
        } else {
            Vec::new()
        };
        RoomBatch {
            read_on,
            seen: self.seen,
            due,
            took,
            turns: self.eligible.into_iter().map(|t| t.turn).collect(),
            turn_positions,
            stops: self.stops,
            pending,
            evicted_pings,
            min_remaining,
            indexed: self.indexed,
            scanned: self.scanned,
            covered_pings,
            first_at,
            newest_at,
            pings: self.pings.into_iter().skip(skip).collect(),
        }
    }
}

impl RoomBatch {
    /// Plan the cursor and tail for a guarded claim, plain take, or empty-poll advance
    /// without mutating `prior_tail`. Reads and losing takes never commit it. A timer,
    /// tool event, or stop can win while this batch settles.
    pub(super) fn plan_take(
        &mut self,
        call: &Call<'_>,
        room: Id,
        before: Option<RoomAfter>,
        prior_tail: &WakeMarkTail,
        settling: bool,
    ) -> WakeMarkTail {
        let conv = conversation_of(room);
        self.plan_take_with(before, prior_tail, settling, |id| {
            call.view
                .get(&turn_row_key_in(conv, id))
                .and_then(|row| turn_of_in(&row, room, conv))
                .map(|(turn, ..)| turn.at)
        })
    }

    fn plan_take_with(
        &mut self,
        before: Option<RoomAfter>,
        prior_tail: &WakeMarkTail,
        settling: bool,
        resolve_prior: impl Fn(Id) -> Option<Moment>,
    ) -> WakeMarkTail {
        debug_assert!(
            prior_tail
                .taken_since_cursor
                .windows(2)
                .all(|w| w[0] <= w[1])
        );
        if settling {
            self.turns.clear();
            self.turn_positions.clear();
            self.took.clear();
            self.covered_pings.clear();
        }
        if !self.pending && !settling {
            return WakeMarkTail::default();
        }
        let safe_read_on = if settling {
            before
        } else {
            let min_rem = self
                .min_remaining
                .expect("pending batch always has a remaining turn or visible ping");
            let before_pos = before.map(|b| (b.at, b.turn));
            self.scanned
                .iter()
                .copied()
                .filter(|pos| *pos < min_rem && before_pos.is_none_or(|b| *pos > b))
                .max()
                .map(|(at, turn)| RoomAfter { at, turn })
                .or(before)
        };
        self.read_on = safe_read_on;

        let safe_pos = safe_read_on.map(|s| (s.at, s.turn));
        let mut ids = Vec::new();
        if safe_read_on == before {
            ids.extend_from_slice(&prior_tail.taken_since_cursor);
        } else if let Some(safe) = safe_pos
            && !prior_tail.taken_since_cursor.is_empty()
        {
            if self.indexed {
                for &(at, id) in &self.scanned {
                    if (at, id) > safe && prior_tail.taken_since_cursor.binary_search(&id).is_ok() {
                        ids.push(id);
                    }
                }
            } else {
                for &id in &prior_tail.taken_since_cursor {
                    if resolve_prior(id).is_some_and(|at| (at, id) > safe) {
                        ids.push(id);
                    }
                }
            }
        }
        let keep = |pos: (Moment, Id)| safe_pos.is_none_or(|safe| pos > safe);
        // At most one id per consumed turn in the pinned window. Never truncate
        // to the 64-id display summary: doing so would redeliver a long batch.
        ids.extend(
            self.stops
                .iter()
                .copied()
                .filter(|&p| keep(p))
                .map(|(_, id)| id),
        );
        ids.extend(
            self.turn_positions
                .iter()
                .copied()
                .filter(|&p| keep(p))
                .map(|(_, id)| id),
        );
        ids.extend(
            self.covered_pings
                .iter()
                .copied()
                .filter(|&p| keep(p))
                .map(|(_, id)| id),
        );
        ids.sort_unstable();
        ids.dedup();
        WakeMarkTail {
            taken_since_cursor: ids,
        }
    }
}

pub(super) fn since(
    call: &Call<'_>,
    room: Id,
    lead: Id,
    read_on: Option<RoomAfter>,
    page: usize,
    taken: impl Fn(Id) -> bool,
    filter: Option<&WakeFilter>,
) -> Result<RoomBatch, Refusal> {
    let conv = conversation_of(room);
    let admitted: BTreeSet<Id> = filter
        .map(|f| f.admit.iter().take(WAKE_ADMIT_MAX).copied().collect())
        .unwrap_or_default();
    let mut trunk_authors: BTreeMap<Id, Option<Id>> = BTreeMap::new();
    let owners: BTreeSet<_> = call.core.owners().unwrap_or_default().into_iter().collect();
    let mut judge = owner_words::OwnerWordsJudge::new(call, lead);
    let mut scan = Scan::default();
    let mut consider = |scan: &mut Scan, id, turn: &Turn, message, owner_words| {
        if let Some(filter) = filter
            && !passes(
                call,
                conv,
                room,
                lead,
                filter,
                &admitted,
                id,
                turn,
                owner_words,
                &mut trunk_authors,
            )
        {
            scan.pings.push(WakePing {
                turn: id,
                author: turn.author,
                owner: owners.contains(&turn.author),
                at: turn.at,
            });
        } else {
            scan.eligible.push(Eligible {
                turn: WakeTurn {
                    turn: id,
                    thread: turn.thread,
                    message,
                },
                at: turn.at,
                owner_words,
                job_end: turn.mark == Some(TurnMark::JobEnd),
            });
        }
    };

    // The index streams headers. Read the newest message id with its effective end;
    // retain text only for possible Owner words (including stops addressed elsewhere).
    if let Some(next) = kept::walk_room_for_wake(call, room, read_on, page, |id, turn| {
        scan.seen += 1;
        let pos = (turn.at, id);
        scan.scanned.push(pos);
        if taken(id) || turn.author == lead {
            return;
        }
        let direct = owners.contains(&turn.author);
        let maybe_owner = judge.might_be_owner(call, &turn);
        let (end, message, texts) =
            turn_end_and_texts(call, conv, id, turn.end, direct || maybe_owner);
        if end != End::Complete {
            scan.first_incomplete = Some(match scan.first_incomplete {
                Some(cur) => cur.min(pos),
                None => pos,
            });
            return;
        }
        if direct && stop_word(texts.iter().map(String::as_str)) {
            scan.stops.push(pos);
            return;
        }
        let owner_words = maybe_owner
            && judge
                .classify_texts(
                    call,
                    id,
                    &turn,
                    texts.first().map(String::as_str),
                    texts.iter().map(String::as_str),
                )
                .is_some();
        consider(&mut scan, id, &turn, message, owner_words);
    })? {
        scan.indexed = true;
        return Ok(scan.select(next.or(read_on)));
    }

    let read_on =
        kept::for_each_wake_page(call, room, lead, read_on, page, &taken, |seen, turns| {
            scan.seen += seen;
            for turn in turns {
                let pos = (turn.row.at, turn.turn);
                scan.scanned.push(pos);
                if is_owner_stop(&owners, &turn) {
                    scan.stops.push(pos);
                    continue;
                }
                let start = turn.messages.first().and_then(|m| m.text.as_deref());
                let texts = turn.messages.iter().filter_map(|m| m.text.as_deref());
                let owner_words = judge
                    .classify_texts(call, turn.turn, &turn.row, start, texts)
                    .is_some();
                let message = turn.messages.last().map(|m| m.message);
                consider(&mut scan, turn.turn, &turn.row, message, owner_words);
            }
        })?;
    Ok(scan.select(read_on))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    // More than a summary's worth of turns can lie beyond one pending turn.
    // Rescanning from the pinned cursor must neither repeat nor lose any of them.
    proptest! {
        #[test]
        fn a_pinned_window_delivers_every_turn_once(
            targets in prop::collection::vec((0u8..4, any::<bool>()), 1..160),
            long_batch in 65..100usize,
        ) {
            let id = |n: usize| Id::of(Purpose::new("talk.wake_test"), &[&n.to_le_bytes()]);
            let mut posts = targets;
            posts.push((1, false));
            posts.extend(std::iter::repeat_n((0, true), long_batch));
            let end = Some(RoomAfter { at: Moment(posts.len() as u64), turn: id(posts.len()-1) });
            let mut cursor: Option<RoomAfter> = None;
            let mut tail = WakeMarkTail::default();
            let mut delivered = BTreeSet::new();
            for _ in 0..4 {
                let mut scan = Scan {
                    indexed: true,
                    ..Scan::default()
                };
                for (i, &(target, owner_words)) in posts.iter().enumerate() {
                    let turn = id(i);
                    let at = Moment(i as u64 + 1);
                    if cursor.is_some_and(|c| (at, turn) <= (c.at, c.turn)) {
                        continue;
                    }
                    scan.seen += 1;
                    scan.scanned.push((at, turn));
                    if tail.taken_since_cursor.binary_search(&turn).is_err() {
                        let thread = (target != 0).then(|| id(posts.len() + usize::from(target)));
                        scan.eligible.push(Eligible {
                            turn: WakeTurn { turn, thread, message: None },
                            at,
                            owner_words,
                            job_end: false,
                        });
                    }
                }
                let mut batch = scan.select(end);
                let prev_cursor = cursor;
                tail = batch.plan_take_with(cursor, &tail, false, |_| None);
                cursor = batch.read_on;
                prop_assert!(!batch.turns.is_empty());
                for turn in batch.turns {
                    prop_assert!(delivered.insert(turn.turn));
                }
                if let (Some(prev), Some(next)) = (prev_cursor, cursor) {
                    prop_assert!((next.at, next.turn) >= (prev.at, prev.turn));
                }
                let expected_tail: BTreeSet<Id> = posts
                    .iter()
                    .enumerate()
                    .filter_map(|(i, _)| {
                        let turn = id(i);
                        let at = Moment(i as u64 + 1);
                        (delivered.contains(&turn)
                            && cursor.is_none_or(|c| (at, turn) > (c.at, c.turn)))
                        .then_some(turn)
                    })
                    .collect();
                prop_assert!(
                    tail.taken_since_cursor
                        .iter()
                        .copied()
                        .eq(expected_tail.iter().copied())
                );
                if cursor == end {
                    prop_assert!(tail.taken_since_cursor.is_empty());
                    break;
                }
            }
            prop_assert_eq!(cursor, end);
            prop_assert_eq!(delivered.len(), posts.len());
            prop_assert!(tail.taken_since_cursor.is_empty());
        }

        // Safe watermark advancement with pings, stops, incomplete turns, and WAKE_PINGS_MAX eviction
        // never moves backwards, never skips a visible uncovered ping / unselected eligible turn /
        // indexed incomplete turn, and prunes every taken id at or behind the new cursor.
        #[test]
        fn safe_watermark_bounds_tail_and_preserves_visible_remaining(
            // 0 = ping, 1 = stop, 2 = eligible trunk, 3 = eligible side thread, 4 = incomplete
            kinds in prop::collection::vec(0u8..5, 1..48),
            indexed in any::<bool>(),
        ) {
            let id = |n: usize| Id::of(Purpose::new("talk.wake_watermark"), &[&n.to_le_bytes()]);
            let author = id(10_000);
            let side = id(10_001);
            let positions: BTreeMap<Id, Moment> = kinds
                .iter()
                .enumerate()
                .map(|(i, _)| (id(i), Moment(i as u64 + 1)))
                .collect();
            let end = Some(RoomAfter {
                at: Moment(kinds.len() as u64),
                turn: id(kinds.len() - 1),
            });

            let mut cursor: Option<RoomAfter> = None;
            let mut tail = WakeMarkTail::default();
            let mut delivered = BTreeSet::new();
            let mut consumed_stops = BTreeSet::new();

            for _ in 0..4 {
                let mut scan = Scan {
                    indexed,
                    ..Scan::default()
                };
                let mut all_pings = Vec::new();
                let mut first_incomplete = None;
                for (i, &kind) in kinds.iter().enumerate() {
                    let turn = id(i);
                    let at = Moment(i as u64 + 1);
                    if cursor.is_some_and(|c| (at, turn) <= (c.at, c.turn)) {
                        continue;
                    }
                    let already = tail.taken_since_cursor.binary_search(&turn).is_ok();
                    if indexed {
                        scan.seen += 1;
                        scan.scanned.push((at, turn));
                    }
                    if already {
                        continue;
                    }
                    match kind {
                        4 => {
                            if indexed {
                                first_incomplete.get_or_insert((at, turn));
                                scan.first_incomplete = first_incomplete;
                            }
                        }
                        1 => {
                            if !indexed {
                                scan.seen += 1;
                                scan.scanned.push((at, turn));
                            }
                            scan.stops.push((at, turn));
                        }
                        0 => {
                            if !indexed {
                                scan.seen += 1;
                                scan.scanned.push((at, turn));
                            }
                            all_pings.push((at, turn));
                            scan.pings.push(WakePing {
                                turn,
                                author,
                                owner: false,
                                at,
                            });
                        }
                        2 | 3 => {
                            if !indexed {
                                scan.seen += 1;
                                scan.scanned.push((at, turn));
                            }
                            let thread = (kind == 3).then_some(side);
                            scan.eligible.push(Eligible {
                                turn: WakeTurn {
                                    turn,
                                    thread,
                                    message: None,
                                },
                                at,
                                owner_words: false,
                                job_end: false,
                            });
                        }
                        _ => unreachable!(),
                    }
                }
                let mut batch = scan.select(end);
                let skip = all_pings.len().saturating_sub(WAKE_PINGS_MAX);
                prop_assert_eq!(batch.evicted_pings, skip > 0);
                let visible_pings: Vec<(Moment, Id)> =
                    batch.pings.iter().map(|p| (p.at, p.turn)).collect();
                let prev_cursor = cursor;
                let planned_tail = batch.plan_take_with(cursor, &tail, false, |tid| {
                    positions.get(&tid).copied()
                });
                let next_cursor = batch.read_on;
                if let (Some(prev), Some(next)) = (prev_cursor, next_cursor) {
                    prop_assert!((next.at, next.turn) >= (prev.at, prev.turn));
                }
                // Every taken turn is delivered at most once.
                for t in &batch.turns {
                    prop_assert!(delivered.insert(t.turn));
                }
                for &(_, sid) in &batch.stops {
                    consumed_stops.insert(sid);
                }
                // Every id remaining in planned_tail is strictly after next_cursor.
                for &tid in &planned_tail.taken_since_cursor {
                    let at = positions[&tid];
                    prop_assert!(next_cursor.is_none_or(|c| (at, tid) > (c.at, c.turn)));
                }
                // Every visible uncovered ping stays strictly after next_cursor.
                let last_taken = batch
                    .turns
                    .last()
                    .map(|t| (positions[&t.turn], t.turn));
                for &(at, pid) in &visible_pings {
                    if !last_taken.is_some_and(|last| (at, pid) < last) {
                        prop_assert!(next_cursor.is_none_or(|c| (at, pid) > (c.at, c.turn)));
                    }
                }
                // When pending on indexed scan, cursor never passes an incomplete turn.
                if batch.pending && indexed && let Some((at, iid)) = first_incomplete {
                    prop_assert!(next_cursor.is_none_or(|c| (at, iid) > (c.at, c.turn)));
                }
                // When evicted pings exist and no incomplete turn precedes them, cursor advances past them.
                if skip > 0 && batch.turns.is_empty() {
                    let newest_evicted = all_pings[skip - 1];
                    let blocked = indexed
                        && first_incomplete.is_some_and(|inc| inc <= newest_evicted);
                    if !blocked {
                        let c = next_cursor.expect("evicted pings advance cursor");
                        prop_assert!((c.at, c.turn) >= newest_evicted);
                    }
                }
                cursor = next_cursor;
                tail = planned_tail;
                if batch.turns.is_empty() && batch.stops.is_empty() && !batch.evicted_pings {
                    break;
                }
            }
            // All consumed stops and delivered turns are either behind cursor or tracked in tail.
            for &tid in delivered.iter().chain(consumed_stops.iter()) {
                let at = positions[&tid];
                let behind = cursor.is_some_and(|c| (at, tid) <= (c.at, c.turn));
                let in_tail = tail.taken_since_cursor.binary_search(&tid).is_ok();
                prop_assert!(behind ^ in_tail);
            }
        }
    }
}
