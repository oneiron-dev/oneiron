//! `room.who` (the design's part 3.2): who holds the next answer and which cards stand, through the caller's own
//! view. A row the caller is not shown is in none of the lists; nothing is stored for this read.

use super::claim::{line_of, line_rows};
use super::offer::{counts, engagement, state_of};
use super::turn::{StampedTurn, stamped_turn};
use super::{RoomBody, encode, id_of_key};
use crate::claim_line::Line;
use crate::forms::{AwaitedSeen, CardRef, CardSeen, OfferStored, Who, WhoArgs};
use crate::turns_awaiting_answer::{ClaimHolder, RecentTurn, turns_awaiting_answer};
use crate::{keys, kinds};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::store::{Row, View};
use core_pack_api::{ActContext, Answer};

fn turn_in_scope(row: &Row, stands: Option<&StampedTurn>, args: &WhoArgs) -> bool {
    if row.kind != TABLE_TURN {
        return true;
    }
    stands.is_some_and(|turn| {
        turn.room == args.room
            && args.thread.is_none_or(|thread| turn.thread == Some(thread))
    })
}

pub(crate) fn who(body: &RoomBody, cx: &ActContext, view: &dyn View, args: WhoArgs) -> Result<Answer, Refusal> {
    // Not set: every turn the reader named is read.
    let turns_max = match body.setting(cx, &keys::WHO_TURNS_MAX) {
        Value::Absent => usize::MAX,
        most => most
            .as_int()
            .and_then(|most| usize::try_from(most).ok())
            .unwrap_or(0),
    };
    let reader = cx.for_whom.id;
    // The turns the reader named, newest first: each as the view gives it, with the claim that holds its line now.
    let mut recent = Vec::new();
    for key in args.turns.iter().take(turns_max) {
        let (Some(turn), Some(row)) = (id_of_key(key), view.get(key).filter(|row| row.place.is_inside(&cx.place))) else { continue };
        let stands = stamped_turn(key, &row);
        if !turn_in_scope(&row, stands.as_ref(), &args) {
            continue;
        }
        let claim = match line_of(&line_rows(view, Some(&cx.place), &turn)?)? {
            // A holder this act's view does not show holds the turn and is named by no answer.
            Line::Held { holder, .. } if super::shown(view, holder) => Some(ClaimHolder::Holder(holder)),
            Line::Held { .. } => Some(ClaimHolder::NamesNoOne),
            Line::Free { .. } => None,
        };
        let names_reader = stands.is_some_and(|stands| stands.addressed_to.contains(&reader));
        // NEED[G50]: "an answer holds its slot" is read from `talk`'s turns that carry `once_for` of this turn.
        recent.push(RecentTurn { turn, answered: false, claim, names_reader });
    }
    let awaiting = turns_awaiting_answer(&recent, turns_max).into_iter().map(|awaited| AwaitedSeen { turn: awaited.turn, holder: awaited.holder }).collect();

    // The cards of the room the view gives, in key order. The table is keyed under each card's agent (an erase of
    // the agent takes its cards by that key), so the room's cards are found by reading it whole: no count cuts it.
    // NEED[ROOM-N1]: cards keyed by room would be read by the room's prefix.
    let mut cards = Vec::new();
    for (_, row) in view.scan(&kinds::OFFER, &[]) {
        let Some(stored) = Some(&row).filter(|row| row.kind == kinds::OFFER && row.place.is_inside(&cx.place)).and_then(|row| row.read_in_form::<OfferStored>().ok()) else { continue };
        if stored.room != args.room || args.thread.is_some_and(|thread| stored.thread != Some(thread)) {
            continue;
        }
        let card = CardRef { room: stored.room, thread: stored.thread, agent: stored.agent };
        let engagement = engagement(view, &card, stored.epoch)?;
        let (yes, no, votes_for, votes_against) = counts(&engagement);
        cards.push(CardSeen { card: super::card_id(&card), agent: stored.agent, thread: stored.thread, epoch: stored.epoch, state: state_of(&stored, &engagement), offers: stored.offers, yes, no, votes_for, votes_against });
    }
    // NEED[ROSTER]: the host (`host_walk::room_host`) and who takes part (`speech_grounds::participants`) are worked
    // out from the roster's read; until it is there the answer says `None` for both, never a guess.
    let seen = Who {
        host: None,
        taking_part: None,
        awaiting,
        cards,
        cards_refused: None,
    };
    Ok(Answer {
        output: encode(&seen),
        ..Answer::default()
    })
}
