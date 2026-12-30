//! Room-scoped access guard for Talk's kept reads and writes (`house-room-at-the-root`).
//!
//! A role-free Talk Grant at `Reach::At(root)` covers child places through general Grant
//! inheritance. Talk therefore scopes writes and by-id reads to the actual standing room at the
//! act's judged place without requiring `memory.read`, without calling `scope.read_roster` on
//! ordinary posts (preserving turn sensitivity bands), and without weakening Gate audience or
//! contact checks.

use super::{Ask, Call, ReadAsk, done, refuse};
use crate::forms::{
    RelayTurnRead, RepliesPage, RoomPage, RoomPageWithSources, SpanRead, ThreadPage, TurnModels,
};
use crate::kept_forms::{conversation_prefix, conversation_row_key, turn_row_key};
use crate::words;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::conversation::{ConversationBody, TABLE_TURN, Within};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, View};

/// Whether a room-scoped write is admitted at the act's judged place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WriteVerdict {
    Allow,
    DenyNotInRoom,
}

/// Pre-check outcome for `talk.turn.ask_again`, which writes room-wide rows and may never land at
/// a private thread's disjoint place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AskAgainVerdict {
    Allow,
    DenyNotInRoom,
    VerifyIfWrites,
}

/// Whether an empty by-id read stays empty or is refused `talk.not_in_room`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadEmptyVerdict {
    KeepEmpty,
    DenyNotInRoom,
}

/// Whether a visible conversation row belongs to the requested room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConversationMatch {
    MatchesOrAbsent,
    Mismatch,
}

/// Pure write law:
/// - a proved person must be currently on `room`'s roster at the act's exact place;
/// - a pack's own nested work act (`HolderKind::Pack` + `called_by_a_body`) carries its own
///   explicit pack Grant (a nested call started by a person keeps `HolderKind::Person`, so no
///   person can bypass membership via a pack);
/// - any missing room, wrong place, nonmember, former member, or machine actor is denied.
pub(crate) const fn decide_write(
    actor_kind: HolderKind,
    called_by_a_body: bool,
    is_room_member_at_place: bool,
) -> WriteVerdict {
    match actor_kind {
        HolderKind::Person if is_room_member_at_place => WriteVerdict::Allow,
        HolderKind::Pack if called_by_a_body => WriteVerdict::Allow,
        _ => WriteVerdict::DenyNotInRoom,
    }
}

/// Pure pre-check law for `talk.turn.ask_again`:
/// - a proved person on `room`'s roster at the act's exact place is admitted;
/// - a proved person in a private thread of `room` at a disjoint place (not `room`'s place) is
///   refused `talk.not_in_room` up front before any room/roster read;
/// - any other caller defers to `VerifyMemberIfWrites` (preserving `talk.link_refused` on missing
///   room/turn while still requiring room membership before any write).
pub(crate) const fn decide_ask_again(
    actor_kind: HolderKind,
    is_room_member_at_place: bool,
    is_private_thread_member_at_place: bool,
) -> AskAgainVerdict {
    match actor_kind {
        HolderKind::Person if is_room_member_at_place => AskAgainVerdict::Allow,
        HolderKind::Person if is_private_thread_member_at_place => AskAgainVerdict::DenyNotInRoom,
        _ => AskAgainVerdict::VerifyIfWrites,
    }
}

/// Pure read-empty law for non-`ReadRoom` reads (by-id turn, thread, replies, span, turn models):
/// - a current member at the act's place keeps the empty result (e.g. unknown turn id);
/// - when the core does not report owners (e.g. a recall read), keep the empty result;
/// - an Owner is denied only when the core's roster read reports the room out of sight;
/// - any other nonmember is denied `talk.not_in_room` without requiring `memory.read`.
pub(crate) const fn decide_read_empty(
    is_person: bool,
    is_room_member_at_place: bool,
    owner_status: Option<bool>,
    owner_roster_out_of_sight: bool,
) -> ReadEmptyVerdict {
    if !is_person || is_room_member_at_place {
        return ReadEmptyVerdict::KeepEmpty;
    }
    match owner_status {
        None => ReadEmptyVerdict::KeepEmpty,
        Some(true) => {
            if owner_roster_out_of_sight {
                ReadEmptyVerdict::DenyNotInRoom
            } else {
                ReadEmptyVerdict::KeepEmpty
            }
        }
        Some(false) => ReadEmptyVerdict::DenyNotInRoom,
    }
}

/// Pure read-empty law for sub-reads (`Thread`, `Replies`, `Span`, `TurnModels`):
/// - a current member at the act's place or a former member with visible turns in `room`
///   (SP-3 historical roster sight) keeps the empty page and preserves `talk.shape_refused`;
/// - when the core does not report owners (e.g. a recall read), keep the empty result;
/// - an Owner is denied only when the core's roster read reports the room out of sight;
/// - any other unauthorized nonmember with no visible turns in `room` is denied `talk.not_in_room`.
pub(crate) const fn decide_subread_empty(
    is_person: bool,
    is_room_member_at_place: bool,
    has_visible_turn_in_room: bool,
    owner_status: Option<bool>,
    owner_roster_out_of_sight: bool,
) -> ReadEmptyVerdict {
    decide_read_empty(
        is_person,
        is_room_member_at_place || has_visible_turn_in_room,
        owner_status,
        owner_roster_out_of_sight,
    )
}

/// Pure conversation ownership law: if a conversation row is shown to this act, its `within` must
/// name `Within::Room(room)`; an unrelated home (`None`), thread, or other-room conversation never
/// passes as `room`.
pub(crate) fn classify_conversation_within(
    room: Id,
    visible_within: Option<Option<Within>>,
) -> ConversationMatch {
    match visible_within {
        None => ConversationMatch::MatchesOrAbsent,
        Some(Some(Within::Room(id))) if id == room => ConversationMatch::MatchesOrAbsent,
        Some(_) => ConversationMatch::Mismatch,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadKind {
    Room,
    Turn,
    Thread,
    Replies,
    Span,
    TurnModels,
}

enum AccessPlan {
    Allowed,
    VerifyMemberIfWrites(Id),
    Read {
        room: Id,
        kind: ReadKind,
        named_turns: [Option<Id>; 2],
    },
}

fn not_in_room(room: Id) -> Refusal {
    refuse(
        words::NOT_IN_ROOM,
        format!(
            "room {room} is not a room this actor is in at this place: no standing room membership here"
        ),
    )
}

fn empty_room_page() -> Answer {
    done(
        &RoomPageWithSources {
            page: RoomPage {
                turns: Vec::new(),
                next_after: None,
                head: None,
                read_on: None,
                turn_headers: Vec::new(),
            },
            word_sources: Vec::new(),
            exchanges: Vec::new(),
        },
        Batch::new(),
    )
}

fn is_room_or_thread_member(call: &Call<'_>, room: Id, person: Id) -> bool {
    call.core.room_has_member(room, person) || call.core.private_thread_has_member(room, person)
}

fn require_room_member(call: &Call<'_>, room: Id) -> Result<(), Refusal> {
    let person = call.cx.actor.person_id();
    let is_member = person.is_some_and(|p| call.core.room_has_member(room, p));
    match decide_write(call.cx.actor.kind, call.core.called_by_a_body(), is_member) {
        WriteVerdict::Allow => Ok(()),
        WriteVerdict::DenyNotInRoom => Err(not_in_room(room)),
    }
}

fn require_room_or_thread_member(call: &Call<'_>, room: Id) -> Result<(), Refusal> {
    let person = call.cx.actor.person_id();
    let is_member = person.is_some_and(|p| is_room_or_thread_member(call, room, p));
    match decide_write(call.cx.actor.kind, call.core.called_by_a_body(), is_member) {
        WriteVerdict::Allow => Ok(()),
        WriteVerdict::DenyNotInRoom => Err(not_in_room(room)),
    }
}

pub(super) fn conversation_match(call: &Call<'_>, room: Id) -> ConversationMatch {
    let visible = call.view.get(&conversation_row_key(room)).map(|row| {
        row.read_in_form::<ConversationBody>()
            .ok()
            .and_then(|c| c.within)
    });
    classify_conversation_within(room, visible)
}

const VISIBLE_TURN_SCAN_INITIAL_PAGE: usize = 1;
const VISIBLE_TURN_SCAN_MAX_PAGE: usize = 64;

pub(in crate::body) fn prefix_upper_bound(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut end = prefix.to_vec();
    while let Some(last) = end.pop() {
        if last < u8::MAX {
            end.push(last + 1);
            return Some(end);
        }
    }
    None
}

fn next_key_after(key: &[u8]) -> Vec<u8> {
    let mut next = Vec::with_capacity(key.len() + 1);
    next.extend_from_slice(key);
    next.push(0);
    next
}

/// True when `view` holds at least one turn of `room` whose place covers `act_place`
/// (`act_place.is_inside(&row.place)`, matching `Points::kept` and G50): checks `named_turns`
/// in O(1), then advances through `TABLE_TURN` under `room`'s conversation prefix in bounded
/// pages.
fn view_has_visible_turn_in_room(
    view: &dyn View,
    act_place: Place,
    room: Id,
    named_turns: &[Option<Id>],
) -> bool {
    if named_turns.iter().flatten().any(|turn| {
        view.get(&turn_row_key(room, *turn))
            .is_some_and(|row| act_place.is_inside(&row.place))
    }) {
        return true;
    }
    let prefix = conversation_prefix(room);
    let to = prefix_upper_bound(&prefix);
    let mut cursor = prefix;
    let mut page_size = VISIBLE_TURN_SCAN_INITIAL_PAGE;
    loop {
        if to.as_deref().is_some_and(|end| cursor.as_slice() >= end) {
            return false;
        }
        let page = view.scan_range(&TABLE_TURN, &cursor, to.as_deref(), page_size);
        if page.iter().any(|(_, row)| act_place.is_inside(&row.place)) {
            return true;
        }
        let Some((last_key, _)) = page.last() else {
            return false;
        };
        if page.len() < page_size {
            return false;
        }
        let next = next_key_after(last_key);
        if next <= cursor {
            return false;
        }
        cursor = next;
        page_size = page_size.saturating_mul(2).min(VISIBLE_TURN_SCAN_MAX_PAGE);
    }
}

/// True when this act's narrowed view shows at least one turn of `room` at a place covering
/// `call.cx.place` (either one of `named_turns` in O(1), or any turn under `room`'s
/// conversation prefix via bounded range pagination).
pub(super) fn has_visible_turn_in_room(
    call: &Call<'_>,
    room: Id,
    named_turns: &[Option<Id>],
) -> bool {
    view_has_visible_turn_in_room(call.view, call.cx.place, room, named_turns)
}

fn read_out_of_sight(
    call: &Call<'_>,
    room: Id,
    kind: ReadKind,
    named_turns: &[Option<Id>],
) -> bool {
    let person = call.cx.actor.person_id();
    let is_member = person.is_some_and(|p| is_room_or_thread_member(call, room, p));
    if person.is_none() || is_member {
        return false;
    }
    let owner_status = call
        .core
        .owners()
        .ok()
        .map(|owners| person.is_some_and(|p| owners.contains(&p)));
    let owner_out = if owner_status == Some(true) {
        super::roster_out_of_sight(call, room)
    } else {
        false
    };
    let verdict = match kind {
        ReadKind::Room => ReadEmptyVerdict::KeepEmpty,
        ReadKind::Turn => decide_read_empty(person.is_some(), is_member, owner_status, owner_out),
        ReadKind::Thread | ReadKind::Replies | ReadKind::Span | ReadKind::TurnModels => {
            let has_visible =
                owner_status == Some(false) && has_visible_turn_in_room(call, room, named_turns);
            decide_subread_empty(
                person.is_some(),
                is_member,
                has_visible,
                owner_status,
                owner_out,
            )
        }
    };
    verdict == ReadEmptyVerdict::DenyNotInRoom
}

fn read_is_empty(kind: ReadKind, output: &[u8]) -> bool {
    if matches!(kind, ReadKind::Room) || output.first() != Some(&0) {
        return false;
    }
    match kind {
        ReadKind::Room => false,
        ReadKind::Turn => {
            postcard::from_bytes::<RelayTurnRead>(output).is_ok_and(|read| read.turn.is_none())
        }
        ReadKind::Thread => {
            postcard::from_bytes::<ThreadPage>(output).is_ok_and(|page| page.turns.is_empty())
        }
        ReadKind::Replies => {
            postcard::from_bytes::<RepliesPage>(output).is_ok_and(|page| page.replies.is_empty())
        }
        ReadKind::Span => {
            postcard::from_bytes::<SpanRead>(output).is_ok_and(|read| read.turns.is_empty())
        }
        ReadKind::TurnModels => {
            postcard::from_bytes::<TurnModels>(output).is_ok_and(|page| page.turns.is_empty())
        }
    }
}

fn read_kind(read_ask: &ReadAsk) -> ReadKind {
    match read_ask {
        ReadAsk::Room(_) => ReadKind::Room,
        ReadAsk::Turn(_) => ReadKind::Turn,
        ReadAsk::Thread(_) => ReadKind::Thread,
        ReadAsk::Replies(_) => ReadKind::Replies,
        ReadAsk::Span(_) => ReadKind::Span,
        ReadAsk::TurnModels(_) => ReadKind::TurnModels,
    }
}

fn read_named_turns(read_ask: &ReadAsk) -> [Option<Id>; 2] {
    match read_ask {
        ReadAsk::Room(_) => [None, None],
        ReadAsk::Turn(a) => [Some(a.turn), None],
        ReadAsk::Thread(a) => [Some(a.thread), a.after],
        ReadAsk::Replies(a) => [Some(a.turn), a.after],
        ReadAsk::Span(a) => [Some(a.after), Some(a.through)],
        ReadAsk::TurnModels(a) => [a.thread, a.after],
    }
}

/// Guards one `kept::keep` call so Talk writes and by-id reads remain scoped to the actual room.
pub(super) fn guard<F>(call: &Call<'_>, ask: Ask, run: F) -> Result<Answer, Refusal>
where
    F: FnOnce(&Call<'_>, Ask) -> Result<Answer, Refusal>,
{
    let plan = match &ask {
        Ask::Post { ask, stream, .. } => {
            // A trunk post (`placing.thread == None`), a stream hand-over, or an ask-again post
            // may land ONLY at the room's own place (`room_has_member`), never at a private
            // thread's disjoint place. Only a direct thread post (`placing.thread == Some(_)`)
            // may land at a private thread's place.
            let allows_private_thread = stream.is_none()
                && ask.from_stream.is_none()
                && ask.asks_again.is_none()
                && ask.placing.thread.is_some();
            if allows_private_thread {
                require_room_or_thread_member(call, ask.placing.room)?;
            } else if stream.is_none() || stream.as_ref().is_some_and(|s| s.writer_left.is_none()) {
                require_room_member(call, ask.placing.room)?;
            }
            AccessPlan::Allowed
        }
        // Whoever may post in the room or in a private thread at its place may mark a turn
        // covering that place (`reactions::react` writes only a `talk.reaction` claim).
        Ask::React { args, .. } => {
            require_room_or_thread_member(call, args.room)?;
            AccessPlan::Allowed
        }
        // Whoever may post there may take a file part out; whose turn it is, is judged with the turn.
        Ask::TakeOut(named) => {
            require_room_or_thread_member(call, named.room)?;
            AccessPlan::Allowed
        }
        Ask::Carry { .. } | Ask::Bound { .. } | Ask::Press { .. } => AccessPlan::Allowed,
        Ask::AskAgain(args) => {
            let person = call.cx.actor.person_id();
            let is_room_member = person.is_some_and(|p| call.core.room_has_member(args.room, p));
            let is_private_thread_member = !is_room_member
                && person.is_some_and(|p| call.core.private_thread_has_member(args.room, p));
            match decide_ask_again(call.cx.actor.kind, is_room_member, is_private_thread_member) {
                AskAgainVerdict::Allow => AccessPlan::Allowed,
                AskAgainVerdict::DenyNotInRoom => return Err(not_in_room(args.room)),
                AskAgainVerdict::VerifyIfWrites => AccessPlan::VerifyMemberIfWrites(args.room),
            }
        }
        Ask::HeadMove(args) => AccessPlan::VerifyMemberIfWrites(args.room),
        Ask::SessionClose(args) => AccessPlan::VerifyMemberIfWrites(args.room),
        Ask::Read(read_ask, _) => {
            let room = read_ask.room();
            let kind = read_kind(read_ask);
            let named_turns = read_named_turns(read_ask);
            if conversation_match(call, room) == ConversationMatch::Mismatch {
                return match kind {
                    ReadKind::Room => Ok(empty_room_page()),
                    _ => Err(not_in_room(room)),
                };
            }
            AccessPlan::Read {
                room,
                kind,
                named_turns,
            }
        }
    };

    match plan {
        AccessPlan::Allowed => run(call, ask),
        AccessPlan::VerifyMemberIfWrites(room) => {
            let answer = run(call, ask)?;
            if !answer.batch.is_empty() {
                require_room_member(call, room)?;
            }
            Ok(answer)
        }
        AccessPlan::Read {
            room,
            kind,
            named_turns,
        } => {
            let result = run(call, ask);
            match (kind, result) {
                (ReadKind::Room, result) => result,
                (ReadKind::Span, Err(refusal))
                    if refusal.word == words::SHAPE_REFUSED
                        && read_out_of_sight(call, room, kind, &named_turns) =>
                {
                    Err(not_in_room(room))
                }
                (kind, Ok(answer))
                    if read_is_empty(kind, &answer.output)
                        && read_out_of_sight(call, room, kind, &named_turns) =>
                {
                    Err(not_in_room(room))
                }
                (_, result) => result,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    fn id(seed: u64) -> Id {
        Id::of(
            Purpose::new("test.talk.house_access"),
            &[&seed.to_le_bytes()],
        )
    }

    proptest! {
        #[test]
        fn write_verdict_requires_exact_membership_for_every_person(
            kind_idx in 0u8..3,
            called_by_body in any::<bool>(),
            is_member in any::<bool>(),
        ) {
            let kind = match kind_idx {
                0 => HolderKind::Person,
                1 => HolderKind::Pack,
                _ => HolderKind::Machine,
            };
            let verdict = decide_write(kind, called_by_body, is_member);
            match kind {
                HolderKind::Person => prop_assert_eq!(verdict == WriteVerdict::Allow, is_member),
                HolderKind::Pack => prop_assert_eq!(verdict == WriteVerdict::Allow, called_by_body),
                HolderKind::Machine => prop_assert_eq!(verdict, WriteVerdict::DenyNotInRoom),
            }
        }

        #[test]
        fn ask_again_verdict_refuses_private_thread_place_and_admits_room_members(
            kind_idx in 0u8..3,
            is_room_member in any::<bool>(),
            is_private_thread_member in any::<bool>(),
        ) {
            let kind = match kind_idx {
                0 => HolderKind::Person,
                1 => HolderKind::Pack,
                _ => HolderKind::Machine,
            };
            let verdict = decide_ask_again(kind, is_room_member, is_private_thread_member);
            match kind {
                HolderKind::Person if is_room_member => {
                    prop_assert_eq!(verdict, AskAgainVerdict::Allow);
                }
                HolderKind::Person if is_private_thread_member => {
                    prop_assert_eq!(verdict, AskAgainVerdict::DenyNotInRoom);
                }
                _ => prop_assert_eq!(verdict, AskAgainVerdict::VerifyIfWrites),
            }
        }

        #[test]
        fn read_empty_verdict_denies_non_owner_nonmember_without_memory_read(
            is_person in any::<bool>(),
            is_member in any::<bool>(),
            owner_status in prop::option::of(any::<bool>()),
            owner_out in any::<bool>(),
        ) {
            let verdict = decide_read_empty(is_person, is_member, owner_status, owner_out);
            if is_person && !is_member && owner_status == Some(false) {
                prop_assert_eq!(verdict, ReadEmptyVerdict::DenyNotInRoom);
            }
            if is_person && is_member {
                prop_assert_eq!(verdict, ReadEmptyVerdict::KeepEmpty);
            }
            if owner_status.is_none() {
                prop_assert_eq!(verdict, ReadEmptyVerdict::KeepEmpty);
            }
        }

        #[test]
        fn subread_empty_verdict_keeps_empty_for_former_members_with_visible_turns(
            is_person in any::<bool>(),
            is_member in any::<bool>(),
            has_visible_turn in any::<bool>(),
            owner_status in prop::option::of(any::<bool>()),
            owner_out in any::<bool>(),
        ) {
            let verdict = decide_subread_empty(
                is_person,
                is_member,
                has_visible_turn,
                owner_status,
                owner_out,
            );
            if is_person && (is_member || has_visible_turn) {
                prop_assert_eq!(verdict, ReadEmptyVerdict::KeepEmpty);
            }
            if is_person && !is_member && !has_visible_turn && owner_status == Some(false) {
                prop_assert_eq!(verdict, ReadEmptyVerdict::DenyNotInRoom);
            }
            if owner_status.is_none() {
                prop_assert_eq!(verdict, ReadEmptyVerdict::KeepEmpty);
            }
        }

        #[test]
        fn conversation_within_accepts_only_absent_or_exact_room(
            room_seed in any::<u64>(),
            other_seed in any::<u64>(),
        ) {
            let room = id(room_seed);
            let other = id(other_seed);
            prop_assert_eq!(
                classify_conversation_within(room, None),
                ConversationMatch::MatchesOrAbsent
            );
            prop_assert_eq!(
                classify_conversation_within(room, Some(Some(Within::Room(room)))),
                ConversationMatch::MatchesOrAbsent
            );
            prop_assert_eq!(
                classify_conversation_within(room, Some(None)),
                ConversationMatch::Mismatch
            );
            prop_assert_eq!(
                classify_conversation_within(room, Some(Some(Within::Thread(room)))),
                ConversationMatch::Mismatch
            );
            if other != room {
                prop_assert_eq!(
                    classify_conversation_within(room, Some(Some(Within::Room(other)))),
                    ConversationMatch::Mismatch
                );
            }
        }

        #[test]
        fn next_key_after_is_exact_lexicographic_successor(
            a in prop::collection::vec(any::<u8>(), 0..32),
            b in prop::collection::vec(any::<u8>(), 0..32),
        ) {
            let succ = next_key_after(&a);
            prop_assert!(a.as_slice() < succ.as_slice());
            if a < b {
                prop_assert!(succ.as_slice() <= b.as_slice());
            }
        }

        #[test]
        fn has_visible_turn_matches_place_filtered_oracle(
            room_seed in any::<u64>(),
            other_delta in 1u64..1000,
            act_place_idx in 0u8..5,
            room_turns in prop::collection::vec((any::<u64>(), 0u8..5), 0..90),
            other_turns in prop::collection::vec((any::<u64>(), 0u8..5), 0..10),
            named_idx_a in 0usize..95,
            named_idx_b in 0usize..95,
        ) {
            let room = id(room_seed);
            let other_room = id(room_seed.wrapping_add(other_delta));
            let act_place = test_place(act_place_idx);
            let mut rows = std::collections::BTreeMap::new();
            for &(turn_seed, place_idx) in &room_turns {
                let turn_id = id(turn_seed);
                rows.insert(turn_row_key(room, turn_id), dummy_turn_row(test_place(place_idx)));
            }
            for &(turn_seed, place_idx) in &other_turns {
                let turn_id = id(turn_seed);
                rows.insert(turn_row_key(other_room, turn_id), dummy_turn_row(test_place(place_idx)));
            }
            let pick_named = |idx: usize| -> Option<Id> {
                if idx < room_turns.len() {
                    Some(id(room_turns[idx].0))
                } else if idx == room_turns.len() {
                    Some(id(u64::MAX))
                } else {
                    None
                }
            };
            let named = [pick_named(named_idx_a), pick_named(named_idx_b)];
            let prefix = conversation_prefix(room);
            let expected = rows.iter().any(|(k, r)| {
                k.table == TABLE_TURN
                    && k.key.starts_with(&prefix)
                    && act_place.is_inside(&r.place)
            });
            let view = MapView(rows);
            prop_assert_eq!(
                view_has_visible_turn_in_room(&view, act_place, room, &named),
                expected
            );
        }
    }

    fn test_place(idx: u8) -> Place {
        use core_pack_api::rows::scope::Axis;
        let w1 = Place::whole_world(id(10_001));
        match idx {
            0 => w1,
            1 => Place {
                relationship: Axis::One(id(10_002)),
                ..w1
            },
            2 => Place {
                relationship: Axis::One(id(10_003)),
                ..w1
            },
            3 => Place {
                relationship: Axis::One(id(10_002)),
                project: Axis::One(id(10_004)),
                ..w1
            },
            _ => Place::whole_world(id(10_005)),
        }
    }

    fn dummy_turn_row(place: Place) -> core_pack_api::rows::store::Row {
        use core_pack_api::rows::scope::Moment;
        use core_pack_api::rows::store::{Row, Stamp};
        Row::new(
            TABLE_TURN,
            place,
            Stamp {
                who: id(1),
                when: Moment(1),
                basis: id(2),
                machine: id(3),
            },
            Vec::new(),
        )
    }

    struct MapView(
        std::collections::BTreeMap<
            core_pack_api::rows::store::RowKey,
            core_pack_api::rows::store::Row,
        >,
    );

    impl View for MapView {
        fn get(
            &self,
            key: &core_pack_api::rows::store::RowKey,
        ) -> Option<core_pack_api::rows::store::Row> {
            self.0.get(key).cloned()
        }

        fn scan(
            &self,
            table: &core_pack_api::base::register::Name,
            prefix: &[u8],
        ) -> Vec<(Vec<u8>, core_pack_api::rows::store::Row)> {
            self.0
                .iter()
                .filter(|(k, _)| k.table == *table && k.key.starts_with(prefix))
                .map(|(k, r)| (k.key.clone(), r.clone()))
                .collect()
        }

        fn scan_range(
            &self,
            table: &core_pack_api::base::register::Name,
            from: &[u8],
            to: Option<&[u8]>,
            limit: usize,
        ) -> Vec<(Vec<u8>, core_pack_api::rows::store::Row)> {
            self.0
                .iter()
                .filter(|(k, _)| {
                    k.table == *table
                        && k.key.as_slice() >= from
                        && to.is_none_or(|end| k.key.as_slice() < end)
                })
                .take(limit)
                .map(|(k, r)| (k.key.clone(), r.clone()))
                .collect()
        }

        fn seq(&self) -> u64 {
            0
        }
    }

    #[test]
    fn has_visible_turn_advances_past_many_narrower_turns_across_pages() {
        let room = id(42);
        let root = test_place(0);
        let narrower = test_place(1);
        assert!(narrower.is_inside(&root) && !root.is_inside(&narrower));

        let mut turns: Vec<Id> = (0u64..141).map(|n| id(100 + n)).collect();
        turns.sort_by_key(|t| turn_row_key(room, *t).key);
        let last = *turns.last().expect("non-empty turns");

        let mut rows = std::collections::BTreeMap::new();
        for &t in &turns[..140] {
            rows.insert(turn_row_key(room, t), dummy_turn_row(narrower));
        }
        rows.insert(turn_row_key(room, last), dummy_turn_row(root));

        assert!(view_has_visible_turn_in_room(
            &MapView(rows.clone()),
            root,
            room,
            &[Some(turns[0]), None],
        ));
        rows.remove(&turn_row_key(room, last));
        assert!(!view_has_visible_turn_in_room(
            &MapView(rows),
            root,
            room,
            &[Some(turns[0]), None],
        ));
    }

    #[test]
    fn has_visible_turn_terminates_even_on_non_advancing_view() {
        struct StuckView {
            key: Vec<u8>,
            row: core_pack_api::rows::store::Row,
        }
        impl View for StuckView {
            fn get(
                &self,
                _key: &core_pack_api::rows::store::RowKey,
            ) -> Option<core_pack_api::rows::store::Row> {
                None
            }
            fn scan(
                &self,
                _table: &core_pack_api::base::register::Name,
                _prefix: &[u8],
            ) -> Vec<(Vec<u8>, core_pack_api::rows::store::Row)> {
                Vec::new()
            }
            fn scan_range(
                &self,
                _table: &core_pack_api::base::register::Name,
                _from: &[u8],
                _to: Option<&[u8]>,
                limit: usize,
            ) -> Vec<(Vec<u8>, core_pack_api::rows::store::Row)> {
                vec![(self.key.clone(), self.row.clone()); limit]
            }
            fn seq(&self) -> u64 {
                0
            }
        }

        let room = id(99);
        let root = test_place(0);
        let narrower = test_place(1);
        let view = StuckView {
            key: turn_row_key(room, id(100)).key,
            row: dummy_turn_row(narrower),
        };
        assert!(!view_has_visible_turn_in_room(&view, root, room, &[]));
    }
}
