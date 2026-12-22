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
use core_pack_api::rows::store::{Batch, View};

/// Whether a room-scoped write is admitted at the act's judged place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WriteVerdict {
    Allow,
    DenyNotInRoom,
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
        },
        Batch::new(),
    )
}

fn require_room_member(call: &Call<'_>, room: Id) -> Result<(), Refusal> {
    let person = call.cx.actor.person_id();
    let is_member = person.is_some_and(|p| call.core.room_has_member(room, p));
    match decide_write(call.cx.actor.kind, call.core.called_by_a_body(), is_member) {
        WriteVerdict::Allow => Ok(()),
        WriteVerdict::DenyNotInRoom => Err(not_in_room(room)),
    }
}

fn conversation_match(call: &Call<'_>, room: Id) -> ConversationMatch {
    let visible = call.view.get(&conversation_row_key(room)).map(|row| {
        row.read_in_form::<ConversationBody>()
            .ok()
            .and_then(|c| c.within)
    });
    classify_conversation_within(room, visible)
}

fn prefix_upper_bound(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut end = prefix.to_vec();
    while let Some(last) = end.pop() {
        if last < u8::MAX {
            end.push(last + 1);
            return Some(end);
        }
    }
    None
}

/// True when this act's narrowed view shows at least one turn of `room` (either one of
/// `named_turns` in O(1), or any turn under `room`'s conversation prefix via a bounded
/// 1-row range scan).
pub(super) fn has_visible_turn_in_room(
    call: &Call<'_>,
    room: Id,
    named_turns: &[Option<Id>],
) -> bool {
    if named_turns
        .iter()
        .flatten()
        .any(|turn| call.view.get(&turn_row_key(room, *turn)).is_some())
    {
        return true;
    }
    let from = conversation_prefix(room);
    let to = prefix_upper_bound(&from);
    !call
        .view
        .scan_range(&TABLE_TURN, &from, to.as_deref(), 1)
        .is_empty()
}

fn read_out_of_sight(
    call: &Call<'_>,
    room: Id,
    kind: ReadKind,
    named_turns: &[Option<Id>],
) -> bool {
    let person = call.cx.actor.person_id();
    let is_member = person.is_some_and(|p| call.core.room_has_member(room, p));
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
            if stream.is_none() && ask.placing.thread.is_none() {
                require_room_member(call, ask.placing.room)?;
                AccessPlan::Allowed
            } else if stream.as_ref().is_some_and(|s| s.writer_left.is_none()) {
                require_room_member(call, ask.placing.room)?;
                AccessPlan::Allowed
            } else if stream.is_none() {
                // Thread post: preserve `talk.link_refused` when anchor is unseen (TALK-N10),
                // and still refuse any write if the actor is not a member of `room` here.
                AccessPlan::VerifyMemberIfWrites(ask.placing.room)
            } else {
                AccessPlan::Allowed
            }
        }
        Ask::Carry { .. } | Ask::Bound { .. } | Ask::Press { .. } => AccessPlan::Allowed,
        Ask::AskAgain(args) => AccessPlan::VerifyMemberIfWrites(args.room),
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
    }
}
