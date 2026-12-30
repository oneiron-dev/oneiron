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

fn fold_chunk(
    chunk: &mut Vec<PlaceTurn<Id, Id>>,
    chunk_weight: &mut usize,
    stands: &BTreeSet<Id>,
    joined: &mut BTreeSet<Id>,
) -> Result<(), Refusal> {
    if chunk.is_empty() {
        return Ok(());
    }
    let empty = BTreeSet::new();
    let part = participants(chunk, stands, &empty, &empty).map_err(|_| {
        over_bound(&format!(
            "more than {PARTICIPANT_FOLD_CEILING} turns and names in one read"
        ))
    })?;
    joined.extend(part.into_keys());
    chunk.clear();
    *chunk_weight = 0;
    Ok(())
}

fn push_turn_piece(
    piece: PlaceTurn<Id, Id>,
    chunk: &mut Vec<PlaceTurn<Id, Id>>,
    chunk_weight: &mut usize,
    stands: &BTreeSet<Id>,
    joined: &mut BTreeSet<Id>,
) -> Result<(), Refusal> {
    let weight = 1 + piece.named_agents.len();
    if chunk_weight.saturating_add(weight) > PARTICIPANT_FOLD_CEILING {
        fold_chunk(chunk, chunk_weight, stands, joined)?;
    }
    chunk.push(piece);
    *chunk_weight += weight;
    Ok(())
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
    let max_names = PARTICIPANT_FOLD_CEILING - 1;
    let mut origins = BTreeSet::new();
    let mut joined = BTreeSet::new();
    let mut chunk = Vec::new();
    let mut chunk_weight = 0usize;
    for post in posts {
        let turn = &post.turn;
        origins.insert(turn.id);
        let speaker_class = roster::class(roster, turn.author);
        if turn.addressed_to.is_empty() {
            let piece = PlaceTurn {
                turn: turn.id,
                speaker: turn.author,
                speaker_class,
                named_agents: Vec::new(),
            };
            push_turn_piece(piece, &mut chunk, &mut chunk_weight, &stands, &mut joined)?;
            continue;
        }
        for names in turn.addressed_to.chunks(max_names) {
            let piece = PlaceTurn {
                turn: turn.id,
                speaker: turn.author,
                speaker_class,
                named_agents: names.to_vec(),
            };
            push_turn_piece(piece, &mut chunk, &mut chunk_weight, &stands, &mut joined)?;
        }
    }
    fold_chunk(&mut chunk, &mut chunk_weight, &stands, &mut joined)?;
    let holders = if origins.is_empty() {
        BTreeSet::new()
    } else {
        roster::task_holders(core, &origins).unwrap_or_default()
    };
    let tail = participants::<Id, Id>(&[], &stands, &holders, &accepted).map_err(|_| {
        over_bound(&format!(
            "more than {PARTICIPANT_FOLD_CEILING} turns and names in one read"
        ))
    })?;
    joined.extend(tail.into_keys());
    Ok(joined.into_iter().collect())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{leans_on, verbs};
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::conversation::{SessionId, TurnBody};
    use core_pack_api::rows::form::encode as encode_form;
    use core_pack_api::rows::scope::{Axis, Moment, Place, Window, level};
    use core_pack_api::rows::store::{Row, RowKey};
    use core_pack_api::{READ_ROSTER, ScopeRoster, ScopeRosterMember};
    use forms_talk::{End, TurnKept};
    use forms_tasks::ByOriginSeen;
    use pack_talk::kept_forms::{conversation_of, turn_row_key};
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, id, stamp};
    use proofs_host::{Steered, Steps, decode};
    use std::collections::BTreeMap;

    fn turn_row(room: Id, place: Place, author: Id, at: Moment, addressed_to: Vec<Id>) -> Row {
        let kept = TurnKept {
            room,
            answers: None,
            addressed_to,
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end: End::Complete,
            mark: None,
            thread_participants: Vec::new(),
        };
        let body = TurnBody {
            conversation: conversation_of(room),
            session: SessionId(id("session")),
            author,
            at,
            follows: None,
            thread: None,
            text: String::new(),
            level: level::PUBLIC,
            kept: encode_form(&kept).expect("turn kept"),
        };
        Row::new(
            TABLE_TURN,
            place,
            stamp("turn"),
            encode_form(&body).expect("turn body"),
        )
    }

    fn roster_member(who: Id, agent: bool) -> ScopeRosterMember {
        ScopeRosterMember {
            who,
            agent,
            label: None,
            in_now: true,
            role: None,
            stretches: vec![Window::ALWAYS],
        }
    }

    fn steer_who(steps: &Steps, roster: ScopeRoster, project: Id, room: Id, lead: Id) {
        let next = steps.clone();
        steps.next(READ_ROSTER, move |_| {
            let seats = next.clone();
            next.next(Name::new("project.read"), move |_| {
                let tasks = seats.clone();
                seats.next(Name::new("project.read_seats"), move |_| {
                    tasks.next(leans_on::TASKS_BY_ORIGIN, move |_| {
                        let empty = ByOriginSeen {
                            tasks: Vec::new(),
                            unreadable: 0,
                        };
                        Ok(Answer {
                            output: encode(&empty),
                            ..Answer::default()
                        })
                    });
                    let roles = (Some(lead), Vec::<Id>::new(), vec![lead], Vec::<Id>::new());
                    Ok(Answer {
                        output: encode(&Some(roles)),
                        ..Answer::default()
                    })
                });
                let project_seen = (
                    project,
                    None::<String>,
                    None::<(String, Option<String>)>,
                    Some(lead),
                    room,
                    0u8,
                );
                Ok(Answer {
                    output: encode(&Some(project_seen)),
                    ..Answer::default()
                })
            });
            Ok(Answer {
                output: encode(&Some(roster)),
                ..Answer::default()
            })
        });
    }

    #[test]
    fn room_who_succeeds_past_participant_fold_ceiling_preserving_taking_part_host_awaiting_and_cards()
     {
        let room = id("long-lived room");
        let project = id("home project");
        let place = Place {
            project: Axis::One(project),
            ..Place::whole_world(id("home world"))
        };
        let person_speaker = id("early person");
        let filler_agent = id("filler agent");
        let late_agent = id("late named agent");
        let host_agent = id("project lead host");
        let offer_agent = id("offer agent");

        let purpose = Purpose::new("room.who.ceiling_turn");
        let total = PARTICIPANT_FOLD_CEILING + 10;
        let first_id = Id::of(purpose, &[&0usize.to_le_bytes()]);
        let last_id = Id::of(purpose, &[&(total - 1).to_le_bytes()]);
        let first_key = turn_row_key(room, first_id);
        let last_key = turn_row_key(room, last_id);

        let mut map = BTreeMap::<RowKey, Row>::new();
        map.insert(
            first_key.clone(),
            turn_row(room, place, person_speaker, Moment(1), Vec::new()),
        );
        let filler = turn_row(room, place, filler_agent, Moment(2), Vec::new());
        for i in 1..(total - 1) {
            let turn_id = Id::of(purpose, &[&i.to_le_bytes()]);
            map.insert(turn_row_key(room, turn_id), filler.clone());
        }
        map.insert(
            last_key.clone(),
            turn_row(room, place, filler_agent, Moment(3), vec![late_agent]),
        );

        let card = CardRef {
            room,
            thread: None,
            agent: offer_agent,
        };
        let offer = OfferStored {
            room,
            thread: None,
            agent: offer_agent,
            offers: "offers the tide tables".into(),
            artifact: None,
            epoch: 0,
            source: first_key,
            posted_at: Moment(1),
            engaged_at: Moment(1),
            deadline: None,
            ended: None,
        };
        map.insert(
            crate::body::card_key(&card),
            Row::new(
                kinds::OFFER,
                place,
                stamp("offer"),
                encode_form(&offer).expect("offer"),
            ),
        );

        let roster = ScopeRoster {
            of: room,
            private_thread: false,
            members: vec![
                roster_member(person_speaker, false),
                roster_member(filler_agent, true),
                roster_member(late_agent, true),
                roster_member(host_agent, true),
                roster_member(offer_agent, true),
            ],
            aliases: Vec::new(),
        };

        let mut cx = call_of_a_person(place, 10, Default::default());
        cx.actor = Holder::person(late_agent);
        cx.for_whom = cx.actor;
        let steps = Steps::default();
        steer_who(&steps, roster, project, room, host_agent);
        let room_body = Steered::new(RoomBody::new(), steps);
        let alone = BodyAlone::new(&room_body, cx, Rows(map), []);
        let args = WhoArgs {
            room,
            thread: None,
            turns: vec![last_key],
        };
        let answer = alone
            .call(&verbs::WHO, encode(&args))
            .expect("room.who past PARTICIPANT_FOLD_CEILING must not fail with OVER_BOUND");
        let seen: Who = decode(&answer.output);
        let mut expected_taking_part = vec![person_speaker, late_agent];
        expected_taking_part.sort();
        assert_eq!(seen.taking_part, Some(expected_taking_part));
        assert_eq!(seen.host, Some(host_agent));
        assert_eq!(
            seen.awaiting,
            vec![AwaitedSeen {
                turn: last_id,
                holder: None,
            }]
        );
        assert_eq!(seen.cards.len(), 1);
        assert_eq!(seen.cards[0].agent, offer_agent);
        assert_eq!(seen.cards[0].state, CardState::Open);
        assert_eq!(seen.cards[0].offers, "offers the tide tables");
    }

    #[test]
    fn room_who_splits_single_turn_names_past_participant_fold_ceiling() {
        let room = id("wide-mention room");
        let project = id("wide project");
        let place = Place {
            project: Axis::One(project),
            ..Place::whole_world(id("home world"))
        };
        let person_speaker = id("person speaker");
        let first_named = id("first named agent");
        let last_named = id("last named agent");
        let host_agent = id("wide host");
        let filler_name = id("unstanding name");

        let mut addressed = vec![filler_name; PARTICIPANT_FOLD_CEILING + 5];
        addressed[0] = first_named;
        *addressed.last_mut().expect("non-empty") = last_named;

        let turn_id = id("mega turn");
        let mut map = BTreeMap::new();
        map.insert(
            turn_row_key(room, turn_id),
            turn_row(room, place, person_speaker, Moment(1), addressed),
        );

        let roster = ScopeRoster {
            of: room,
            private_thread: false,
            members: vec![
                roster_member(person_speaker, false),
                roster_member(first_named, true),
                roster_member(last_named, true),
                roster_member(host_agent, true),
            ],
            aliases: Vec::new(),
        };

        let cx = call_of_a_person(place, 10, Default::default());
        let steps = Steps::default();
        steer_who(&steps, roster, project, room, host_agent);
        let room_body = Steered::new(RoomBody::new(), steps);
        let alone = BodyAlone::new(&room_body, cx, Rows(map), []);
        let args = WhoArgs {
            room,
            thread: None,
            turns: Vec::new(),
        };
        let answer = alone
            .call(&verbs::WHO, encode(&args))
            .expect("single turn past PARTICIPANT_FOLD_CEILING must split across chunks");
        let seen: Who = decode(&answer.output);
        let mut expected = vec![person_speaker, first_named, last_named];
        expected.sort();
        assert_eq!(seen.taking_part, Some(expected));
        assert_eq!(seen.host, Some(host_agent));
    }
}
