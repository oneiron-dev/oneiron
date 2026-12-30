//! `room.who` (the design's part 3.2): who holds the next answer and which cards stand, through the caller's own
//! view. A row the caller is not shown is in none of the lists; nothing is stored for this read.

use super::claim::{line_of, line_rows};
use super::offer::{counts, engagement, state_of};
use super::roster;
use super::turn::{RoomTurns, StampedTurn, stamped_turn};
use super::{RoomBody, encode, id_of_key, over_bound};
use crate::claim_line::Line;
use crate::forms::{AwaitedSeen, CardRef, CardSeen, CardState, OfferStored, Who, WhoArgs};
use crate::speech_grounds::{PARTICIPANT_FOLD_CEILING, PlaceTurn, participants};
use crate::turns_awaiting_answer::{ClaimHolder, RecentTurn, turns_awaiting_answer};
use crate::{keys, kinds};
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
) -> Result<Vec<Id>, Refusal> {
    let stands: BTreeSet<_> = roster
        .members
        .iter()
        .filter(|m| m.in_now && m.agent)
        .map(|m| m.who)
        .collect();
    let accepted = cards
        .iter()
        .filter(|c| matches!(c.state, CardState::Joined | CardState::JoinedWithANo))
        .map(|c| c.agent)
        .collect();
    let mut posts: Vec<_> = turns
        .posts
        .values()
        .filter(|post| thread.is_none_or(|root| post.turn.thread.unwrap_or(post.turn.id) == root))
        .collect();
    posts.sort_by_key(|post| (post.at, post.turn.id));
    let mut origins = BTreeSet::new();
    let place_turns: Vec<_> = posts
        .into_iter()
        .map(|post| {
            let turn = &post.turn;
            origins.insert(turn.id);
            PlaceTurn {
                turn: turn.id,
                speaker: turn.author,
                speaker_class: roster::class(roster, turn.author),
                named_agents: turn.addressed_to.clone(),
            }
        })
        .collect();
    let holders = if origins.is_empty() {
        BTreeSet::new()
    } else {
        roster::task_holders(core, &origins).unwrap_or_default()
    };
    let joined = participants(&place_turns, &stands, &holders, &accepted).map_err(|_| {
        over_bound(&format!(
            "more than {PARTICIPANT_FOLD_CEILING} turns and names in one read"
        ))
    })?;
    Ok(joined.into_keys().collect())
}

pub(super) fn read(
    body: &RoomBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: WhoArgs,
) -> Result<Answer, Refusal> {
    let roster = roster::read(core, args.room);
    project(
        body,
        cx,
        view,
        args,
        roster.as_ref().map(|seen| (core, seen)),
    )
}

/// A view alone, without the Gate's roster call, as on the card bench.
#[cfg(test)]
pub(crate) fn who(
    body: &RoomBody,
    cx: &ActContext,
    view: &dyn View,
    args: WhoArgs,
) -> Result<Answer, Refusal> {
    project(body, cx, view, args, None)
}

fn project(
    body: &RoomBody,
    cx: &ActContext,
    view: &dyn View,
    args: WhoArgs,
    roster: Option<(&dyn CoreCalls, &ScopeRoster)>,
) -> Result<Answer, Refusal> {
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
        let rows = line_rows(view, Some(&cx.place), &turn)?;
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

    // The cards of the room the view gives, in key order. The table is keyed under each card's agent (an erase of
    // the agent takes its cards by that key), so the room's cards are found by reading it whole: no count cuts it.
    // NEED[ROOM-N1]: cards keyed by room would be read by the room's prefix.
    let mut cards = Vec::new();
    for (_, row) in view.scan(&kinds::OFFER, &[]) {
        let Some(stored) = Some(&row)
            .filter(|row| row.kind == kinds::OFFER && row.place.is_inside(&cx.place))
            .and_then(|row| row.read_in_form::<OfferStored>().ok())
        else {
            continue;
        };
        if stored.room != args.room
            || args
                .thread
                .is_some_and(|thread| stored.thread != Some(thread))
        {
            continue;
        }
        let card = CardRef {
            room: stored.room,
            thread: stored.thread,
            agent: stored.agent,
        };
        let engagement = engagement(view, &card, stored.epoch)?;
        let (yes, no, votes_for, votes_against) = counts(&engagement);
        cards.push(CardSeen {
            card: super::card_id(&card),
            agent: stored.agent,
            thread: stored.thread,
            epoch: stored.epoch,
            state: state_of(&stored, &engagement),
            offers: stored.offers,
            yes,
            no,
            votes_for,
            votes_against,
        });
    }
    let (host, taking_part) = match roster {
        Some((core, seen)) => (
            roster::host(core, &cx.place, seen),
            Some(taking_part(core, seen, &turns, args.thread, &cards)?),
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
