//! The offer card (the design's part 4.3): an agent asks to come into a thread, people answer, members vote, and a
//! room-wide card nobody engages with ages out. A card is written FROM the row its post names (the thread's trunk
//! turn) and keyed under its agent's id: the source's readers read it, and an erase of the source or of the agent
//! takes it. Its answers and votes are written from the card and keyed under the same agent: they go with it.

use super::turn::stamped_turn;
use super::{RoomBody, acts_for, encode, id_of_key, over_bound, unreadable, within_ceiling, write_context};
use crate::card::{VoteMove, age_due, one_line, state, tally, vote_move};
use crate::declaration::OFFER_IDLE_AFTER_S;
use crate::forms::{
    AnswerStored, CardEnd, CardMoved, CardRef, CardSeen, CardState, OFFER_LINE_CEILING, OfferAnswerArgs,
    OfferPostArgs, OfferReopenArgs, OfferStored, OfferVoteArgs, Offered, PURPOSE_CARD, VoteStored,
};
use crate::{PACK, keys, kinds, receipts, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, armed_about};

/// The id of the one current card of an agent for a thread of a room (`None`: the room itself).
pub fn card_id(card: &CardRef) -> Id {
    Id::of(PURPOSE_CARD, &[&card.room.to_stored(), &card.thread.unwrap_or(card.room).to_stored(), &card.agent.to_stored()])
}

/// The card's key: the agent's stored id, then `/offer/` and the card's id as hex.
pub fn card_key(card: &CardRef) -> RowKey {
    RowKey::new(kinds::OFFER, [card.agent.to_stored().as_slice(), b"/offer/", card_id(card).to_hex().as_bytes()].concat())
}

/// The start of the keys of one card's rows of `part` (`answer`, `vote`) at one epoch, under the agent's stored id.
fn rows_prefix(card: &CardRef, part: &str, epoch: u32) -> Vec<u8> {
    [card.agent.to_stored().as_slice(), format!("/{part}/{}/{epoch:08x}/", card_id(card).to_hex()).as_bytes()].concat()
}

pub(crate) fn answer_key(card: &CardRef, epoch: u32, by: &Id) -> RowKey {
    RowKey::new(kinds::OFFER_ANSWER, [rows_prefix(card, "answer", epoch), by.to_hex().into_bytes()].concat())
}

pub(crate) fn vote_key(card: &CardRef, epoch: u32, by: &Id) -> RowKey {
    RowKey::new(kinds::VOTE, [rows_prefix(card, "vote", epoch), by.to_hex().into_bytes()].concat())
}

fn no_such_card() -> Refusal {
    Refusal::new(words::NO_SUCH_CARD, "no card of that agent for that thread is shown at this place")
}

fn not_open(what: &str) -> Refusal {
    Refusal::new(words::CARD_NOT_OPEN, what)
}

/// A card as this act's view gives it (the Gate narrowed it by the readers of its source), cut to the call's place
/// unless the act is the pack's own; a row out of reach is not there.
fn read_card(cx: &ActContext, view: &dyn View, key: &RowKey) -> Option<(Row, OfferStored)> {
    let row = view.get(key).filter(|row| row.kind == kinds::OFFER && (cx.is_own_act_of(&PACK) || row.place.is_inside(&cx.place)))?;
    let stored = row.read_in_form::<OfferStored>().ok()?;
    Some((row, stored))
}

/// The answers and the votes of a card's current epoch, as the view gives them.
struct Engagement {
    answers: Vec<AnswerStored>,
    votes: Vec<VoteStored>,
}

fn engagement(view: &dyn View, card: &CardRef, epoch: u32) -> Result<Engagement, Refusal> {
    let answers = view.scan(&kinds::OFFER_ANSWER, &rows_prefix(card, "answer", epoch));
    let votes = view.scan(&kinds::VOTE, &rows_prefix(card, "vote", epoch));
    within_ceiling(answers.len().max(votes.len()), "the card holds more answers or votes than one read takes (4096)")?;
    Ok(Engagement {
        answers: answers.into_iter().filter_map(|(_, row)| row.read_in_form().ok()).collect(),
        votes: votes.into_iter().filter_map(|(_, row)| row.read_in_form().ok()).collect(),
    })
}

fn state_of(stored: &OfferStored, engagement: &Engagement) -> CardState {
    state(stored.ended, engagement.answers.iter().map(|answer| answer.yes))
}

/// Only the current epoch of the card for this room, thread and actor can admit a post.
pub(super) fn accepted(cx: &ActContext, view: &dyn View, card: &CardRef) -> bool {
    open_card(cx, view, card, None)
        .is_ok_and(|(_, _, _, state)| matches!(state, CardState::Joined | CardState::JoinedWithANo))
}

// Agent-first keys keep erasure local. A room read must inspect all visible offers.
pub(super) fn visible_cards(
    view: &dyn View,
    cx: &ActContext,
    room: Id,
    thread: Option<Id>,
) -> Result<Vec<CardSeen>, Refusal> {
    let mut cards = Vec::new();
    for (_, row) in view.scan(&kinds::OFFER, &[]) {
        if row.kind != kinds::OFFER || !row.place.is_inside(&cx.place) {
            continue;
        }
        let Ok(stored) = row.read_in_form::<OfferStored>() else { continue };
        if stored.room != room || thread.is_some_and(|root| stored.thread != Some(root)) {
            continue;
        }
        let card = card_of(&stored);
        let activity = engagement(view, &card, stored.epoch)?;
        let yes = activity.answers.iter().filter(|answer| answer.yes).count() as u32;
        let (votes_for, votes_against) = tally(activity.votes.iter().map(|vote| vote.ballot));
        cards.push(CardSeen {
            card: card_id(&card),
            agent: stored.agent,
            thread: stored.thread,
            epoch: stored.epoch,
            state: state_of(&stored, &activity),
            offers: stored.offers,
            yes,
            no: activity.answers.len() as u32 - yes,
            votes_for,
            votes_against,
        });
    }
    Ok(cards)
}

fn card_of(stored: &OfferStored) -> CardRef {
    CardRef { room: stored.room, thread: stored.thread, agent: stored.agent }
}

/// The card's row written again from its source, expecting the row this act read (`None`: no row).
fn put_card(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, stored: &OfferStored, read: Option<&Row>) -> Result<Batch, Refusal> {
    let key = card_key(&card_of(stored));
    let draft = Draft::in_form(key.clone(), kinds::OFFER, read.map_or(cx.place, |row| row.place), stored).map_err(|_| unreadable("the card does not encode"))?;
    let batch = core.memory().put_table_row(view, body.kind(&kinds::OFFER), &write_context(cx), draft, std::slice::from_ref(&stored.source))?;
    Ok(batch.expect(key, read.map_or(Expected::Absent, |row| Expected::Version(row.version()))))
}

/// When the card's age is due, were it open: its fixed deadline, else the idle time after its last engagement.
fn due_of(body: &RoomBody, cx: &ActContext, stored: &OfferStored, state: CardState) -> Option<u64> {
    let idle_after = body.seconds(cx, &keys::OFFER_IDLE_AFTER, OFFER_IDLE_AFTER_S);
    age_due(stored.thread.is_none(), state, stored.deadline.map(|deadline| deadline.0), stored.engaged_at.0, idle_after)
}

/// The answer that also arms the card's age where one is due, or disarms it where a deadline stood.
fn with_age(body: &RoomBody, cx: &ActContext, answer: Answer, stored: &OfferStored, now: CardState, had_deadline: bool) -> Answer {
    let key = card_key(&card_of(stored));
    match due_of(body, cx, stored, now) {
        Some(due) => answer.arming(verbs::OFFER_AGE, key, Moment(due)),
        None if had_deadline => answer.disarming(verbs::OFFER_AGE, key),
        None => answer,
    }
}

/// A fixed deadline is a future moment, on a room-wide card only: a thread's card ends with its thread.
fn check_deadline(cx: &ActContext, room_wide: bool, deadline: Option<Moment>) -> Result<(), Refusal> {
    match deadline {
        Some(deadline) if !room_wide || deadline <= cx.at => Err(over_bound("a deadline is a future moment, on a room-wide card only")),
        _ => Ok(()),
    }
}

fn moved(card: &CardRef, epoch: u32, state: CardState, batch: Batch, word: Option<Name>) -> Answer {
    Answer { output: encode(&CardMoved { card: card_id(card), epoch, state }), batch, ends_in: word, ..Answer::default() }
}

/// The row a card is written from is the trunk turn of the thread the card names (the old rule: "an offer names
/// its thread by the thread's root turn", old `crates/oneiron/src/workspace_roster/rooms/offers.rs`), shown at the
/// act's place: the card's readers are then that thread's. A thread is named by its trunk turn's id, which the
/// turn's key ends in; a turn of `talk` says its room, which must be the card's, and a thread's trunk turn
/// stands in the trunk. A row that is no turn of `talk` says no room: the card's is then the caller's word.
// NEED[ROSTER]: a room-wide card is written from the room's own row once the roster's read gives it.
fn source_is_the_threads(cx: &ActContext, view: &dyn View, args: &OfferPostArgs) -> Result<(), Refusal> {
    let refuse = |what: &str| Refusal::new(words::NOT_IN_THREAD, what);
    let row = view.get(&args.source).filter(|row| row.place.is_inside(&cx.place)).ok_or_else(|| refuse("no row is shown at the card's source at this place"))?;
    if args.thread.is_some_and(|thread| id_of_key(&args.source) != Some(thread)) {
        return Err(refuse("a thread's card is written from the trunk turn of the thread it names"));
    }
    if row.kind == TABLE_TURN {
        let turn = stamped_turn(&args.source, &row)
            .ok_or_else(|| refuse("the card's source does not read as a turn"))?;
        if turn.room != args.room || (args.thread.is_some() && turn.thread.is_some()) {
            return Err(refuse("the card's source is no trunk turn of the room the card names"));
        }
    }
    Ok(())
}

/// `room.offer.post`: the card, or the next epoch of a card that stands (a newer card of the same agent for the
/// same thread takes the place of the old one; its old answers and votes do not count).
pub(crate) fn post(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: OfferPostArgs) -> Result<Answer, Refusal> {
    let agent = acts_for(cx, args.agent)?;
    if args.offers.len() > OFFER_LINE_CEILING {
        return Err(over_bound("what a card offers is read up to the ceiling of 65536 bytes"));
    }
    let offers = one_line(&args.offers).ok_or_else(|| unreadable("what a card offers is one line of text"))?.to_string();
    check_deadline(cx, args.thread.is_none(), args.deadline)?;
    // NEED[the plan's subject controls]: a share is a maximum on the payer's line, and the Gate settles the payer
    // before the card exists; no verb can name a payer today, so a card carries no share: none is stored or shown.
    if args.share > 0 {
        return Err(over_bound("a card carries no share until the Gate can settle its payer (the plan's subject controls): post it with a share of 0"));
    }
    source_is_the_threads(cx, view, &args)?;
    let card = CardRef { room: args.room, thread: args.thread, agent };
    let read = read_card(cx, view, &card_key(&card));
    let epoch = read.as_ref().map_or(1, |(_, old)| old.epoch.saturating_add(1));
    let stored = OfferStored {
        room: args.room,
        thread: args.thread,
        agent,
        offers,
        artifact: args.artifact,
        epoch,
        source: args.source,
        posted_at: cx.at,
        engaged_at: cx.at,
        deadline: args.deadline,
        ended: None,
    };
    let batch = put_card(body, cx, view, core, &stored, read.as_ref().map(|(row, _)| row))?;
    let answer = Answer { output: encode(&Offered { card: card_id(&card), epoch }), batch, ..Answer::default() };
    Ok(with_age(body, cx, answer, &stored, CardState::Open, read.is_some()))
}

/// The card a verb names, with its engagement and what it reads as; `epoch`, where the caller names one, must be
/// the card's own.
fn open_card(cx: &ActContext, view: &dyn View, card: &CardRef, epoch: Option<u32>) -> Result<(Row, OfferStored, Engagement, CardState), Refusal> {
    let (row, stored) = read_card(cx, view, &card_key(card)).ok_or_else(no_such_card)?;
    if epoch.is_some_and(|epoch| epoch != stored.epoch) {
        return Err(not_open("the card stands at another epoch: answers and votes of an old epoch do not count"));
    }
    let engagement = engagement(view, card, stored.epoch)?;
    let state = state_of(&stored, &engagement);
    Ok((row, stored, engagement, state))
}

/// `room.offer.answer`: one person's yes or no on the card's epoch. It writes the answer and nothing else: the add
/// that follows a yes is Scope's own verb, called by the answerer as themselves (ROOM-I4).
pub(crate) fn answer(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: OfferAnswerArgs) -> Result<Answer, Refusal> {
    let (_, stored, engagement, state) = open_card(cx, view, &args.card, Some(args.epoch))?;
    let by = cx.actor.id;
    let (after, word) = if args.yes {
        (CardState::Joined, receipts::JOINED)
    } else {
        (CardState::NotNow, receipts::NOT_NOW)
    };
    if let Some(mine) = engagement.answers.iter().find(|answer| answer.by == by) {
        // The same person's same answer again: answered as before, nothing written.
        return if mine.yes == args.yes { Ok(moved(&args.card, stored.epoch, state, Batch::new(), Some(word))) } else { Err(not_open("this person answered the card's epoch already")) };
    }
    if state != CardState::Open {
        return Err(not_open("the card is not open: it was answered, aged out or withdrawn"));
    }
    let key = answer_key(&args.card, stored.epoch, &by);
    let row = AnswerStored { card: card_id(&args.card), epoch: stored.epoch, by, yes: args.yes, with_history: args.with_history, at: cx.at };
    let draft = Draft::in_form(key.clone(), kinds::OFFER_ANSWER, cx.place, &row).map_err(|_| unreadable("the answer does not encode"))?;
    let batch = core.memory().put_table_row_in_batch(view, body.kind(&kinds::OFFER_ANSWER), &write_context(cx), draft, &[card_key(&args.card)], &Batch::new())?.expect(key, Expected::Absent);
    // NEED[ROSTER]: after a yes the answerer's own call of Scope's add brings the agent in, from now or with
    // history; this pack writes no roster row and no Grant.
    let answer = moved(&args.card, stored.epoch, after, batch, Some(word));
    Ok(with_age(body, cx, answer, &stored, after, true))
}

/// `room.offer.vote`: a member's advisory ballot on a room-wide card. A new or changed ballot engages the card:
/// its age runs again from now. The same ballot again changes nothing. A card that has ended takes no ballot and
/// is answered as it stands; one whose age was due takes none and reads "aged out" from this act on.
pub(crate) fn vote(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: OfferVoteArgs) -> Result<Answer, Refusal> {
    let (row, stored, engagement, state) = open_card(cx, view, &args.card, Some(args.epoch))?;
    if stored.thread.is_some() {
        return Err(not_open("a vote is cast on a room-wide card only"));
    }
    if state != CardState::Open {
        return Ok(moved(&args.card, stored.epoch, state, Batch::new(), None));
    }
    let by = cx.actor.id;
    let held = engagement.votes.iter().find(|vote| vote.by == by).map(|vote| (vote.ballot, vote.revision));
    match vote_move(due_of(body, cx, &stored, state), cx.at.0, held, args.ballot) {
        VoteMove::AgesOut => {
            let aged = OfferStored { ended: Some(CardEnd::AgedOut), ..stored };
            Ok(moved(&args.card, aged.epoch, CardState::AgedOut, put_card(body, cx, view, core, &aged, Some(&row))?, Some(receipts::AGED_OUT)))
        }
        VoteMove::Unchanged => Ok(moved(&args.card, stored.epoch, state, Batch::new(), None)),
        VoteMove::Cast { revision } => {
            let ballot = VoteStored { card: card_id(&args.card), epoch: stored.epoch, by, ballot: args.ballot, revision, at: cx.at };
            let draft = Draft::in_form(vote_key(&args.card, stored.epoch, &by), kinds::VOTE, cx.place, &ballot).map_err(|_| unreadable("the vote does not encode"))?;
            let engaged = OfferStored { engaged_at: stored.engaged_at.max(cx.at), ..stored };
            let card = put_card(body, cx, view, core, &engaged, Some(&row))?;
            // The vote is written from the card this same batch puts: the batch handed in, then the vote's rows.
            let vote = core.memory().put_table_row_in_batch(view, body.kind(&kinds::VOTE), &write_context(cx), draft, &[card_key(&args.card)], &card)?;
            let batch = card.and(vote);
            Ok(with_age(body, cx, moved(&args.card, engaged.epoch, state, batch, None), &engaged, state, true))
        }
    }
}

/// `room.offer.reopen`: an aged-out room-wide card opens at its next epoch, from now: old votes and answers do not
/// count, and it runs for the idle time or to the deadline named here (the old one is never carried over). A card
/// that is open already is answered as it stands; an answered or withdrawn card does not reopen.
pub(crate) fn reopen(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: OfferReopenArgs) -> Result<Answer, Refusal> {
    let (row, stored, _, state) = open_card(cx, view, &args.card, None)?;
    if stored.thread.is_some() {
        return Err(not_open("only a room-wide card reopens"));
    }
    match state {
        CardState::AgedOut => {}
        CardState::Open => return Ok(moved(&args.card, stored.epoch, state, Batch::new(), None)),
        _ => return Err(not_open("an answered or withdrawn card does not reopen")),
    }
    check_deadline(cx, true, args.deadline)?;
    let reopened = OfferStored { epoch: stored.epoch.saturating_add(1), ended: None, engaged_at: cx.at, deadline: args.deadline, ..stored };
    let batch = put_card(body, cx, view, core, &reopened, Some(&row))?;
    Ok(with_age(body, cx, moved(&args.card, reopened.epoch, CardState::Open, batch, None), &reopened, CardState::Open, false))
}

/// `room.offer.withdraw`: the poster takes an open card back: the card's own agent, as the proved actor.
pub(crate) fn withdraw(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, card: CardRef) -> Result<Answer, Refusal> {
    acts_for(cx, card.agent)?;
    let (row, stored, _, state) = open_card(cx, view, &card, None)?;
    if state == CardState::Withdrawn {
        return Ok(moved(&card, stored.epoch, state, Batch::new(), None));
    }
    if state != CardState::Open {
        return Err(not_open("only an open card is withdrawn"));
    }
    let withdrawn = OfferStored { ended: Some(CardEnd::Withdrawn), ..stored };
    let batch = put_card(body, cx, view, core, &withdrawn, Some(&row))?;
    Ok(with_age(body, cx, moved(&card, withdrawn.epoch, CardState::Withdrawn, batch, None), &withdrawn, CardState::Withdrawn, true))
}

/// `room.offer.age`: the firing of one card's age, or a call by hand of a holder of its power. An open room-wide
/// card whose deadline is due reads "aged out" from now on. One whose deadline has moved on since is left open and
/// armed for the moment it is due at; a card that was answered, withdrawn or is gone is left as it is.
pub(crate) fn age(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
    let key = armed_about(input)?;
    let Some((row, stored)) = read_card(cx, view, &key) else { return Err(no_such_card()) };
    let card = card_of(&stored);
    let state = state_of(&stored, &engagement(view, &card, stored.epoch)?);
    let as_it_stands = moved(&card, stored.epoch, state, Batch::new(), None);
    match due_of(body, cx, &stored, state) {
        None => Ok(as_it_stands),
        Some(due) if due > cx.at.0 => Ok(as_it_stands.arming(verbs::OFFER_AGE, key, Moment(due))),
        Some(_) => {
            let aged = OfferStored { ended: Some(CardEnd::AgedOut), ..stored };
            let batch = put_card(body, cx, view, core, &aged, Some(&row))?;
            Ok(moved(&card, aged.epoch, CardState::AgedOut, batch, Some(receipts::AGED_OUT)))
        }
    }
}
