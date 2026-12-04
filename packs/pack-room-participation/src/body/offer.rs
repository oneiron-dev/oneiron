//! The offer card (the design's part 4.3): an agent asks to come into a thread, people answer, members vote, and a
//! room-wide card nobody engages with ages out. A card is written FROM the row its post names (the thread's trunk
//! turn) and keyed under its agent's id: the source's readers read it, and an erase of the source or of the agent
//! takes it. Its answers and votes are written from the card and keyed under the same agent: they go with it.

use super::{RoomBody, encode, over_bound, unreadable, write_context};
use crate::card::{age_due, state, tally};
use crate::declaration::OFFER_IDLE_AFTER_S;
use crate::forms::{AnswerStored, CardEnd, CardMoved, CardRef, CardState, OFFER_LINE_BYTES, OfferAnswerArgs, OfferPostArgs, OfferStored, OfferVoteArgs, Offered, PURPOSE_CARD, ROWS_READ_CEILING, SHARE_MAX, VoteStored};
use crate::{PACK, keys, kinds, receipts, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, armed_about};

/// The id of the one current card of an agent for a thread of a room (`None`: the room itself).
pub fn card_id(card: &CardRef) -> Id {
    Id::of(PURPOSE_CARD, &[&card.room.to_stored(), &card.thread.unwrap_or(card.room).to_stored(), &card.agent.to_stored()])
}

/// The card's key: the agent's stored id, then `/offer/` and the card's id as hex.
pub(crate) fn card_key(card: &CardRef) -> RowKey {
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
pub(crate) struct Engagement {
    pub answers: Vec<AnswerStored>,
    pub votes: Vec<VoteStored>,
}

pub(crate) fn engagement(view: &dyn View, card: &CardRef, epoch: u32) -> Result<Engagement, Refusal> {
    let answers = view.scan(&kinds::OFFER_ANSWER, &rows_prefix(card, "answer", epoch));
    let votes = view.scan(&kinds::VOTE, &rows_prefix(card, "vote", epoch));
    if answers.len() > ROWS_READ_CEILING || votes.len() > ROWS_READ_CEILING {
        return Err(over_bound("the card holds more answers or votes than one read takes (4096)"));
    }
    Ok(Engagement {
        answers: answers.into_iter().filter_map(|(_, row)| row.read_in_form().ok()).collect(),
        votes: votes.into_iter().filter_map(|(_, row)| row.read_in_form().ok()).collect(),
    })
}

pub(crate) fn state_of(stored: &OfferStored, engagement: &Engagement) -> CardState {
    state(stored.ended, engagement.answers.iter().map(|answer| answer.yes))
}

/// The counts `room.who` shows: yes, no, votes for, votes against.
pub(crate) fn counts(engagement: &Engagement) -> (u32, u32, u32, u32) {
    let yes = engagement.answers.iter().filter(|answer| answer.yes).count() as u32;
    let (votes_for, votes_against) = tally(engagement.votes.iter().map(|vote| vote.ballot));
    (yes, engagement.answers.len() as u32 - yes, votes_for, votes_against)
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

/// The answer that also arms the card's age where one is due, or disarms it where a deadline stood.
fn with_age(body: &RoomBody, cx: &ActContext, answer: Answer, stored: &OfferStored, now: CardState, had_deadline: bool) -> Answer {
    let key = card_key(&card_of(stored));
    let idle_after = body.seconds(cx, &keys::OFFER_IDLE_AFTER, OFFER_IDLE_AFTER_S);
    match age_due(stored.thread.is_none(), now, stored.deadline.map(|deadline| deadline.0), cx.at.0, idle_after) {
        Some(due) => answer.arming(verbs::OFFER_AGE, key, Moment(due)),
        None if had_deadline => answer.disarming(verbs::OFFER_AGE, key),
        None => answer,
    }
}

fn moved(card: &CardRef, epoch: u32, state: CardState, batch: Batch, word: Option<Name>) -> Answer {
    Answer { output: encode(&CardMoved { card: card_id(card), epoch, state }), batch, ends_in: word, ..Answer::default() }
}

/// `room.offer.post`: the card, or the next epoch of a card that stands (a newer card of the same agent for the
/// same thread takes the place of the old one; its old answers and votes do not count).
pub(crate) fn post(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: OfferPostArgs) -> Result<Answer, Refusal> {
    if args.offers.len() > OFFER_LINE_BYTES {
        return Err(over_bound("the one line a card offers is at most 280 bytes"));
    }
    if args.share > SHARE_MAX {
        return Err(over_bound("a share is thousandths of the payer's line: at most 1000"));
    }
    let card = CardRef { room: args.room, thread: args.thread, agent: args.agent };
    let read = read_card(cx, view, &card_key(&card));
    let epoch = read.as_ref().map_or(1, |(_, old)| old.epoch.saturating_add(1));
    let stored = OfferStored {
        room: args.room,
        thread: args.thread,
        agent: args.agent,
        offers: args.offers,
        artifact: args.artifact,
        share: args.share,
        epoch,
        source: args.source,
        posted_at: cx.at,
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
    let after = |yes: bool| if yes { CardState::Joined } else { CardState::NotNow };
    let word = |yes: bool| Some(if yes { receipts::JOINED } else { receipts::NOT_NOW });
    if let Some(mine) = engagement.answers.iter().find(|answer| answer.by == by) {
        // The same person's same answer again: answered as before, nothing written.
        return if mine.yes == args.yes { Ok(moved(&args.card, stored.epoch, state, Batch::new(), word(args.yes))) } else { Err(not_open("this person answered the card's epoch already")) };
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
    let answer = moved(&args.card, stored.epoch, after(args.yes), batch, word(args.yes));
    Ok(with_age(body, cx, answer, &stored, after(args.yes), true))
}

/// `room.offer.vote`: a member's advisory vote on an open room-wide card; a new vote of the same member takes the
/// place of the old one, and the card's age is armed again.
pub(crate) fn vote(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: OfferVoteArgs) -> Result<Answer, Refusal> {
    let (_, stored, _, state) = open_card(cx, view, &args.card, Some(args.epoch))?;
    if state != CardState::Open || stored.thread.is_some() {
        return Err(not_open("a vote is taken on an open room-wide card"));
    }
    let by = cx.actor.id;
    let key = vote_key(&args.card, stored.epoch, &by);
    let row = VoteStored { card: card_id(&args.card), epoch: stored.epoch, by, ballot: args.ballot, at: cx.at };
    let draft = Draft::in_form(key, kinds::VOTE, cx.place, &row).map_err(|_| unreadable("the vote does not encode"))?;
    let batch = core.memory().put_table_row_in_batch(view, body.kind(&kinds::VOTE), &write_context(cx), draft, &[card_key(&args.card)], &Batch::new())?;
    Ok(with_age(body, cx, moved(&args.card, stored.epoch, state, batch, None), &stored, state, true))
}

/// `room.offer.reopen`: an aged-out card opens at its next epoch; old votes and answers do not count, and its age
/// runs again from now (a fixed deadline that has passed is not kept).
pub(crate) fn reopen(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, card: CardRef) -> Result<Answer, Refusal> {
    let (row, stored, _, state) = open_card(cx, view, &card, None)?;
    if state != CardState::AgedOut {
        return Err(not_open("only a card that aged out is reopened"));
    }
    let reopened = OfferStored { epoch: stored.epoch.saturating_add(1), ended: None, deadline: stored.deadline.filter(|deadline| *deadline > cx.at), ..stored };
    let batch = put_card(body, cx, view, core, &reopened, Some(&row))?;
    Ok(with_age(body, cx, moved(&card, reopened.epoch, CardState::Open, batch, None), &reopened, CardState::Open, false))
}

/// `room.offer.withdraw`: the poster takes an open card back.
pub(crate) fn withdraw(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, card: CardRef) -> Result<Answer, Refusal> {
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

/// `room.offer.age`: the firing of one card's age. An open room-wide card reads "aged out" from now on; a card
/// that was answered, withdrawn or is gone since is left as it is.
pub(crate) fn age(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
    let key = armed_about(input)?;
    let Some((row, stored)) = read_card(cx, view, &key) else { return Err(no_such_card()) };
    let card = card_of(&stored);
    let state = state_of(&stored, &engagement(view, &card, stored.epoch)?);
    if state != CardState::Open || stored.thread.is_some() {
        return Ok(moved(&card, stored.epoch, state, Batch::new(), None));
    }
    let aged = OfferStored { ended: Some(CardEnd::AgedOut), ..stored };
    let batch = put_card(body, cx, view, core, &aged, Some(&row))?;
    Ok(moved(&card, aged.epoch, CardState::AgedOut, batch, Some(receipts::AGED_OUT)))
}
