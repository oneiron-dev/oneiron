//! `room.who` (the design's part 3.2): who holds the next answer and which cards stand, through the caller's own
//! view. A row the caller is not shown is in none of the lists; nothing is stored for this read.

use super::claim::{line_of, line_rows};
use super::offer;
use super::roster;
use super::turn::{RoomTurns, StampedTurn, stamped_turn};
use super::{RoomBody, encode, id_of_key};
use crate::claim_line::Line;
use crate::forms::{AwaitedSeen, CardSeen, CardState, Who, WhoArgs};
use crate::speech_grounds::Participation;
use crate::turns_awaiting_answer::{ClaimHolder, RecentTurn, turns_awaiting_answer};
use crate::keys;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::store::{Row, View};
use core_pack_api::{ActContext, Answer, CoreCalls, ScopeRoster};
use std::collections::BTreeSet;

fn turn_in_scope(row: &Row, stands: Option<&StampedTurn>, args: &WhoArgs) -> bool {
    if row.kind != TABLE_TURN {
        return true;
    }
    stands.is_some_and(|turn| {
        turn.room == args.room && args.thread.is_none_or(|thread| turn.thread == Some(thread))
    })
}

fn taking_part(
    core: &dyn CoreCalls,
    roster: &ScopeRoster,
    turns: &RoomTurns,
    thread: Option<Id>,
    cards: &[CardSeen],
) -> Vec<Id> {
    let stands = roster::standing_agents(roster);
    let mut joined = Participation::new(&stands);
    let mut origins = BTreeSet::new();
    let mut classes = std::collections::BTreeMap::new();
    // Only ids are shown here. The order matters only for a caller that asks for first causes.
    for post in turns.posts.values() {
        let turn = &post.turn;
        if thread.is_some_and(|root| turn.thread.unwrap_or(turn.id) != root) {
            continue;
        }
        origins.insert(turn.id);
        let class = classes.entry(turn.author).or_insert_with(|| roster::class(roster, turn.author));
        joined.record(&turn.id, &turn.author, *class, &turn.addressed_to);
    }
    let holders = if origins.is_empty() {
        BTreeSet::new()
    } else {
        roster::task_holders(core, &origins).unwrap_or_default()
    };
    let accepted = cards.iter()
        .filter(|card| matches!(card.state, CardState::Joined | CardState::JoinedWithANo))
        .map(|card| card.agent);
    joined.finish(&holders, accepted).into_keys().collect()
}

pub(super) fn read(
    body: &RoomBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: WhoArgs,
) -> Result<Answer, Refusal> {
    let roster = roster::read(core, args.room);
    // Not set: every turn the reader named is read.
    let turns_max = match body.setting(cx, &keys::WHO_TURNS_MAX) {
        Value::Absent => usize::MAX,
        most => most
            .as_int()
            .and_then(|most| usize::try_from(most).ok())
            .unwrap_or(0),
    };
    let reader = cx.for_whom.id;
    let turns = RoomTurns::read(view, &cx.place, args.room, None);
    let none = BTreeSet::new();
    // The turns the reader named, newest first: each as the view gives it, with the claim that holds its line now.
    let mut recent = Vec::new();
    for key in args.turns.iter().take(turns_max) {
        let (Some(turn), Some(row)) = (
            id_of_key(key),
            view.get(key).filter(|row| row.place.is_inside(&cx.place)),
        ) else {
            continue;
        };
        let stands = stamped_turn(key, &row);
        if !turn_in_scope(&row, stands.as_ref(), &args) {
            continue;
        }
        let answered_by = turns.answerers.get(&turn).unwrap_or(&none);
        let rows = line_rows(view, &cx.place, &turn)?;
        let claim = match line_of(&rows, answered_by)? {
            // A holder this act's view does not show holds the turn and is named by no answer.
            Line::Held { holder, .. } if super::shown(view, holder) => {
                Some(ClaimHolder::Holder(holder))
            }
            Line::Held { .. } => Some(ClaimHolder::NamesNoOne),
            Line::Free { .. } => None,
        };
        let names_reader = stands.is_some_and(|stands| stands.addressed_to.contains(&reader));
        let answered = !answered_by.is_empty();
        recent.push(RecentTurn {
            turn,
            answered,
            claim,
            names_reader,
        });
    }
    let awaiting = turns_awaiting_answer(&recent, turns_max)
        .into_iter()
        .map(|awaited| AwaitedSeen {
            turn: awaited.turn,
            holder: awaited.holder,
        })
        .collect();

    let cards = offer::visible_cards(view, cx, args.room, args.thread)?;
    let (host, taking_part) = match roster.as_ref() {
        Some(seen) => (
            roster::host(core, &cx.place, seen),
            Some(taking_part(core, seen, &turns, args.thread, &cards)),
        ),
        None => (None, None),
    };
    let seen = Who {
        host,
        taking_part,
        awaiting,
        cards,
        cards_refused: None,
    };
    Ok(Answer {
        output: encode(&seen),
        ..Answer::default()
    })
}
