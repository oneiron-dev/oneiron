//! The notice (PORT of old `crates/oneiron/src/counterparty_contact/trusted_contact_notice.rs`): staged on a heard
//! route to help, checked again at the send, withdrawn when the agreement no longer stands; exactly one send for
//! each try, "sent" only when the channel's outcome proves it, an unknown outcome looked up and never sent again
//! by itself. The queue, its lease and its retries of the old file are the core's armed jobs.

use super::{Nested, done, nested, own_row, unreadable, writer};
use crate::fixed_words;
use crate::forms::{
    ChannelsRead, ChannelsReadAnswer, DeliveryState, ExpressionGetArgs, ExpressionSet, ExpressionValue, HelpRow, Notice, NoticeAnswer, NoticeState, ProposeArgs,
    Relation, RelationState, SendArgs, Sent, TurnPost, TurnPosted,
};
use crate::{PACK, keys, kinds, others, receipts, verbs, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, Declaration, HeardChanges, HeardHow, armed_about};

/// The word `channels.send` is asked to carry: a plain message.
pub const SEND_WORD: &str = "message";

/// One notice for each route to help and relation. The key is the relation's (the person's stored id, then the
/// contact's) and a part for the route to help: it hangs on the person's row and goes with that person's erase.
pub fn notice_key(help: &RowKey, relation: &RowKey) -> RowKey {
    RowKey::new(kinds::NOTICE, [relation.key.as_slice(), b"/", help.key.as_slice()].concat())
}

/// `trust.propose`: an agent with a person hands in the REF of one message (never its words) and no verdict.
/// CLOSED today: `egress.judge` is published as taking the text whole, and the Gate keeps the whole frame of an act
/// that is held or waits (the judging is one-way and may be held), so a word of a private message would rest where
/// no erase of that message reaches. Until a nested call can be bound to its source row (need TRUST-N4) the verb
/// refuses with a word of its own and hands nothing on.
pub fn propose(_core: &dyn CoreCalls, args: ProposeArgs) -> Result<Answer, Refusal> {
    Err(Refusal::new(words::PROPOSE_CLOSED, format!("{} is judged by its ref, and no call hands egress.judge a ref today", args.about.table)))
}

/// The entry that hears `egress.help`: for each route to help about a person, one notice for each live relation
/// of theirs, unless one already waits for that naming, in the rows or in this same stretch (old FIX 4423: a second
/// route to help collapses into it). It sends nothing and is never held: it arms `trust.notify` for the notice.
/// A route to help is read as the committed row the view gives; a row the pack is not told (a kind read by the
/// readers of its sources is not handed to a hearer: need C-2) stages nothing.
pub fn heard(d: &Declaration, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let heard = HeardChanges::read(input)?;
    let notice_kind = d.kinds.iter().find(|kind| kind.name == kinds::NOTICE).expect("a kind of the pack");
    let mut answer = Answer::default();
    let (mut staged, mut no_live) = (0u64, 0u64);
    // One read of each table for the whole stretch; what this stretch stages is counted with what stands.
    let (relations, mut pending) = (live_relations(view)?, Vec::new());
    for (key, notice) in notices(view)? {
        if notice.state.is_pending() {
            pending.push((notice.relation.clone(), notice.version));
        }
        // An archive or an erase of the route to help: an erase takes the notices that name it as a source; an
        // archive withdraws one that has not left (a row about a heard row goes with it: the guide, part 9.5).
        let gone = |change: &&core_pack_api::HeardChange| change.kind == others::EGRESS_HELP && change.key == notice.help && !matches!(change.how, HeardHow::Written | HeardHow::Changed);
        if notice.state == NoticeState::Staged && heard.changes.iter().any(|change| gone(&change)) {
            answer.batch = answer.batch.delete(key);
        }
    }
    for change in heard.changes.iter().filter(|change| change.kind == others::EGRESS_HELP && matches!(change.how, HeardHow::Written | HeardHow::Changed)) {
        let Some(help) = view.get(&change.key).and_then(|row| row.read_in_form::<HelpRow>().ok()) else { continue };
        let live: Vec<_> = relations.iter().filter(|(_, relation, _)| relation.person == help.person).collect();
        if live.is_empty() {
            no_live += 1;
            continue;
        }
        for (relation_key, relation, place) in live {
            let naming = (relation_key.clone(), relation.version);
            let key = notice_key(&change.key, relation_key);
            // A route to help told again (changed) after its notice settled makes no second notice: one per route.
            if pending.contains(&naming) || view.get(&key).is_some() {
                continue;
            }
            let notice = Notice { relation: relation_key.clone(), version: relation.version, help: change.key.clone(), state: NoticeState::Staged, delivery: None, changed_at: cx.at, turn: None };
            let draft = Draft::in_form(key.clone(), kinds::NOTICE, *place, &notice).map_err(|_| unreadable("the notice"))?;
            let batch = core.memory().put_table_row(view, notice_kind, &writer(cx, core), draft, &[change.key.clone(), relation_key.clone()])?;
            answer.batch = std::mem::take(&mut answer.batch).and(batch);
            answer = answer.arming(verbs::NOTIFY, key, cx.at);
            pending.push(naming);
            staged += 1;
        }
    }
    answer.output = postcard::to_allocvec(&staged).expect("plain data");
    Ok(if staged == 0 && no_live > 0 { answer.ending_in(receipts::NO_LIVE_RELATION) } else { answer })
}

/// What the old send proved at the moment the notice left and no call of the core answers today: that both
/// parties are still admitted (old FIX 9774: need TRUST-N3), that the person themselves said yes or gave "just
/// tell" at the imminent tier (the Gate asks an Owner in their place: needs G116, G146, G10), and that the reach
/// is bound to the contact and the send to the relation's row and revision (a nested call takes no bound envelope:
/// need TRUST-N4). True when every one of them is proved: today none can be, and the send does not leave.
fn proved_at_the_send(_relation: &Relation) -> bool {
    false
}

/// `trust.notify`: the pack's own act at the notice's place. It reads the agreement again (old FIX 9775: the same
/// naming, both agreed, not ended) and then makes exactly one send through `channels.send` of the fixed words in the
/// contact's language. The Gate asks the person before this act runs, unless their Grant "just tell" lets it go.
pub fn notify(d: &Declaration, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let key = own_act_about(cx, input)?;
    let w = Writes { d, cx, view, core };
    let Some((row, mut notice)) = own_row::<Notice>(cx, view, &key)? else { return Ok(done(&NoticeAnswer { notice: key, state: NoticeState::Withdrawn }, Batch::new())) };
    // Only a staged notice, or one proved not delivered, is sent; any other state is answered as it stands.
    if !matches!(notice.state, NoticeState::Staged | NoticeState::NotDelivered) {
        return Ok(done(&NoticeAnswer { notice: key, state: notice.state }, Batch::new()));
    }
    let relation = own_row::<Relation>(cx, view, &notice.relation)?.map(|(_, r)| r).filter(|r| r.state == RelationState::Live && r.version == notice.version);
    let Some(relation) = relation else {
        return settle_as(&w, &key, row.place, notice, NoticeState::Withdrawn, Answer::default());
    };
    // CLOSED: nothing about a person leaves on a check that was not made. The notice ends withdrawn, so that it
    // does not stand for its naming and a later route to help is staged anew, with the word that says why.
    if !proved_at_the_send(&relation) {
        return Ok(settle_as(&w, &key, row.place, notice, NoticeState::Withdrawn, Answer::default())?.ending_in(receipts::SEND_CLOSED));
    }
    let language = match nested::<_, ExpressionSet>(core, &others::PERSONA_EXPRESSION_GET, Some(cx.place), &ExpressionGetArgs { subject: relation.contact })? {
        Nested::Done(set) => set.live.into_iter().find_map(|live| match live.value {
            ExpressionValue::Language(tag) => Some(tag),
            _ => None,
        }),
        Nested::Held(held) => return Ok(Answer::waiting_on(held)),
        Nested::DoneBefore => None,
    };
    let words = fixed_words::line_for(language.as_deref());
    // NAMES[talk]: the fixed words become a turn of the agreed thread, the turn `channels.send` carries.
    let post = TurnPost { thread: relation.thread.clone(), head: None, answers: None, parts: vec![words.to_owned()] };
    let turn = match nested::<_, TurnPosted>(core, &others::TALK_TURN_POST, Some(cx.place), &post)? {
        Nested::Done(posted) => posted.turn,
        Nested::Held(held) => return Ok(Answer::waiting_on(held)),
        Nested::DoneBefore => return settle_as(&w, &key, row.place, notice, NoticeState::Uncertain, Answer::default()),
    };
    notice.turn = Some(turn.clone());
    let send = SendArgs { word: SEND_WORD.into(), thread: relation.thread, turn, about: None, mark: None, take_back: false };
    match nested::<_, Sent>(core, &others::CHANNELS_SEND, Some(cx.place), &send)? {
        Nested::Held(held) => Ok(Answer::waiting_on(held)),
        // The send was made in an earlier run of this act: never again; its delivery is read by the settling job.
        Nested::DoneBefore => {
            let due = after_retry_wait(cx);
            settle_as(&w, &key, row.place, notice, NoticeState::Going, Answer::default().arming(verbs::SETTLE, key.clone(), due))
        }
        Nested::Done(sent) => {
            notice.delivery = Some(sent.delivery);
            follow_delivery(&w, &key, row.place, notice, sent.state)
        }
    }
}

/// `trust.settle`: the pack's own act, armed for a notice whose send has no proved outcome yet. It reads the
/// delivery through `channels.read` and settles; an outcome `channels` cannot tell rests `Uncertain`.
pub fn settle(d: &Declaration, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let key = own_act_about(cx, input)?;
    let w = Writes { d, cx, view, core };
    let Some((row, notice)) = own_row::<Notice>(cx, view, &key)? else { return Ok(done(&NoticeAnswer { notice: key, state: NoticeState::Withdrawn }, Batch::new())) };
    let (Some(turn), NoticeState::Going) = (notice.turn.clone(), notice.state) else {
        return Ok(done(&NoticeAnswer { notice: key, state: notice.state }, Batch::new()));
    };
    // The turn was posted for this notice alone: its delivery is the one `channels.send` answered, or, when that
    // answer was not at hand (the send was made in an earlier run of the act), the one delivery of the turn.
    let found = match nested::<_, ChannelsReadAnswer>(core, &others::CHANNELS_READ, None, &ChannelsRead::Deliveries { turn })? {
        Nested::Done(ChannelsReadAnswer::Deliveries(rows)) => rows.into_iter().find(|(k, _)| notice.delivery.as_ref().is_none_or(|known| known == k)),
        _ => None,
    };
    let mut notice = notice;
    let state = found.map_or(DeliveryState::Unknown, |(k, d)| {
        notice.delivery = Some(k);
        d.state
    });
    follow_delivery(&w, &key, row.place, notice, state)
}

/// The notice's state from the delivery's: "sent" only from `Delivered`; a failure is tried again after
/// `trust.retry.after`; a send still under way is read again then; an outcome no one can tell rests `Uncertain`; a
/// suppressed or cancelled send is withdrawn for good (old `trusted_contact_notice.rs`: suppressed fails the attempt).
pub fn notice_state_of(delivery: DeliveryState) -> NoticeState {
    match delivery {
        DeliveryState::Delivered => NoticeState::Sent,
        DeliveryState::Failed => NoticeState::NotDelivered,
        // A send a guard stopped, or one cancelled, is final and never tried again (old "notice_denied").
        DeliveryState::Suppressed | DeliveryState::Cancelled => NoticeState::Withdrawn,
        DeliveryState::Unknown => NoticeState::Uncertain,
        DeliveryState::Waiting | DeliveryState::Sending | DeliveryState::Held => NoticeState::Going,
    }
}

/// What a notice's write needs: its kind, the act, its view and Memory's move.
struct Writes<'a> {
    d: &'a Declaration,
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
}

fn follow_delivery(w: &Writes, key: &RowKey, place: core_pack_api::rows::scope::Place, notice: Notice, delivery: DeliveryState) -> Result<Answer, Refusal> {
    let state = notice_state_of(delivery);
    let due = after_retry_wait(w.cx);
    let answer = match state {
        NoticeState::NotDelivered => Answer::default().arming(verbs::NOTIFY, key.clone(), due),
        NoticeState::Going => Answer::default().arming(verbs::SETTLE, key.clone(), due),
        _ => Answer::default(),
    };
    settle_as(w, key, place, notice, state, answer)
}

/// Writes the notice in `state` beside `answer`'s arming, answers its id and state, and names the receipt's word.
/// The row is written again with its sources, as a row of a table with a reader rule must be.
fn settle_as(w: &Writes, key: &RowKey, place: core_pack_api::rows::scope::Place, mut notice: Notice, state: NoticeState, answer: Answer) -> Result<Answer, Refusal> {
    notice.state = state;
    notice.changed_at = w.cx.at;
    let sources = [notice.help.clone(), notice.relation.clone()];
    let draft = Draft::in_form(key.clone(), kinds::NOTICE, place, &notice).map_err(|_| unreadable("the notice"))?;
    let kind = w.d.kinds.iter().find(|kind| kind.name == kinds::NOTICE).expect("a kind of the pack");
    let answer = Answer { batch: w.core.memory().put_table_row(w.view, kind, &writer(w.cx, w.core), draft, &sources)?, ..answer };
    let answer = Answer { output: postcard::to_allocvec(&NoticeAnswer { notice: key.clone(), state }).expect("plain data"), ..answer };
    Ok(match state {
        NoticeState::Sent => answer.ending_in(receipts::NOTIFIED),
        NoticeState::Withdrawn => answer.ending_in(receipts::WITHDRAWN),
        _ => answer,
    })
}

/// The notice an armed job fires for, refused for any act but the pack's own (sentence 8: a person or an agent
/// cannot make a notice leave).
fn own_act_about(cx: &ActContext, input: &[u8]) -> Result<RowKey, Refusal> {
    if !cx.is_own_act_of(&PACK) {
        return Err(Refusal::new(words::NOT_OWN_ACT, "a notice leaves only as the trust pack's own act on a route to help"));
    }
    armed_about(input)
}

/// `trust.retry.after` seconds from now.
fn after_retry_wait(cx: &ActContext) -> Moment {
    let seconds = cx.settings.get(&keys::RETRY_AFTER).and_then(|v| v.as_int()).unwrap_or(crate::declaration::RETRY_AFTER_SECONDS).max(0) as u64;
    Moment(cx.at.0.saturating_add(seconds.saturating_mul(1_000)))
}

/// Every notice the view gives, by key.
fn notices(view: &dyn View) -> Result<Vec<(RowKey, Notice)>, Refusal> {
    view.scan(&kinds::NOTICE, &[]).into_iter().map(|(key, row)| Ok((RowKey::new(kinds::NOTICE, key), row.read_in_form::<Notice>().map_err(|_| unreadable("a stored notice"))?))).collect()
}

/// The live relations the view gives, with their place.
fn live_relations(view: &dyn View) -> Result<Vec<(RowKey, Relation, core_pack_api::rows::scope::Place)>, Refusal> {
    let mut live = Vec::new();
    for (key, row) in view.scan(&kinds::RELATION, &[]) {
        let relation = row.read_in_form::<Relation>().map_err(|_| unreadable("a stored relation"))?;
        if relation.state == RelationState::Live {
            live.push((RowKey::new(kinds::RELATION, key), relation, row.place));
        }
    }
    Ok(live)
}
