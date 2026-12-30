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
    eligible: Vec<Eligible>,
    stops: Vec<Id>,
    pings: Vec<(WakePing, Option<Id>)>,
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
    pub stops: Vec<Id>,
    /// Whether other targets or undecided pings will still pin the cursor after this batch.
    pending: bool,
    covered_pings: Vec<Id>,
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
        let count = self.eligible.len();
        self.eligible.retain(|t| t.turn.thread == selected);
        let mut pending = self.eligible.len() < count;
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

        // A normal take reads through earlier pings in that conversation only. Later pings,
        // other targets and every ping on a stop-only or settling take remain undecided.
        let mut covered_pings = Vec::new();
        for (ping, thread) in &self.pings {
            if *thread == selected
                && turns
                    .last()
                    .is_some_and(|last| (ping.at, ping.turn) < (last.at, last.turn.turn))
            {
                covered_pings.push(ping.turn);
            } else {
                pending = true;
            }
        }
        let skip = self.pings.len().saturating_sub(WAKE_PINGS_MAX);
        RoomBatch {
            read_on,
            seen: self.seen,
            due,
            took,
            turns: self.eligible.into_iter().map(|t| t.turn).collect(),
            stops: self.stops,
            pending,
            covered_pings,
            first_at,
            newest_at,
            pings: self.pings.into_iter().skip(skip).map(|(p, _)| p).collect(),
        }
    }
}

impl RoomBatch {
    /// Plan the same mark for a guarded claim and a plain take. Reads and losing
    /// takes never commit it. A timer or stop can win while this batch settles.
    pub(super) fn plan_take(
        &mut self,
        before: Option<RoomAfter>,
        tail: &mut WakeMarkTail,
        settling: bool,
    ) {
        if settling {
            self.turns.clear();
            self.took.clear();
            self.covered_pings.clear();
        }
        let ids = &mut tail.taken_since_cursor;
        if !self.pending && !settling {
            ids.clear();
            return;
        }
        self.read_on = before;
        // At most one id per consumed turn in the pinned window. Never truncate
        // to the 64-id display summary: doing so would redeliver a long batch.
        ids.extend(&self.stops);
        ids.extend(self.turns.iter().map(|t| t.turn));
        ids.append(&mut self.covered_pings);
        ids.sort_unstable();
        ids.dedup();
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
            scan.pings.push((
                WakePing {
                    turn: id,
                    author: turn.author,
                    owner: owners.contains(&turn.author),
                    at: turn.at,
                },
                turn.thread,
            ));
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
        if taken(id) || turn.author == lead {
            return;
        }
        let direct = owners.contains(&turn.author);
        let maybe_owner = judge.might_be_owner(call, &turn);
        let (end, message, texts) =
            turn_end_and_texts(call, conv, id, turn.end, direct || maybe_owner);
        if end != End::Complete {
            return;
        }
        if direct && stop_word(texts.iter().map(String::as_str)) {
            scan.stops.push(id);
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
        return Ok(scan.select(next.or(read_on)));
    }

    let read_on =
        kept::for_each_wake_page(call, room, lead, read_on, page, &taken, |seen, turns| {
            scan.seen += seen;
            for turn in turns {
                if is_owner_stop(&owners, &turn) {
                    scan.stops.push(turn.turn);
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
            let mut tail = WakeMarkTail::default();
            let mut delivered = BTreeSet::new();
            for _ in 0..4 {
                let mut scan = Scan::default();
                for (i, &(target, owner_words)) in posts.iter().enumerate() {
                    let turn = id(i);
                    if tail.taken_since_cursor.binary_search(&turn).is_err() {
                        let thread = (target != 0).then(|| id(posts.len() + usize::from(target)));
                        scan.eligible.push(Eligible {
                            turn: WakeTurn { turn, thread, message: None },
                            at: Moment(i as u64 + 1), owner_words, job_end: false,
                        });
                    }
                }
                let mut batch = scan.select(end);
                batch.plan_take(None, &mut tail, false);
                prop_assert!(!batch.turns.is_empty());
                for turn in batch.turns {
                    prop_assert!(delivered.insert(turn.turn));
                }
                if batch.read_on == end {
                    prop_assert!(tail.taken_since_cursor.is_empty());
                    break;
                }
                prop_assert!(batch.read_on.is_none());
                prop_assert!(tail.taken_since_cursor.iter().copied().eq(delivered.iter().copied()));
            }
            prop_assert_eq!(delivered.len(), posts.len());
            prop_assert!(tail.taken_since_cursor.is_empty());
        }
    }
}
