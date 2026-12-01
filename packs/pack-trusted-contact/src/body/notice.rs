//! The notice (PORT of old `crates/oneiron/src/counterparty_contact/trusted_contact_notice.rs`): staged on a heard
//! route to help, checked again at the send, withdrawn when the agreement no longer stands; exactly one send for
//! each try, "sent" only when the channel's outcome proves it, an unknown outcome looked up and never sent again
//! by itself. The queue, its lease and its retries of the old file are the core's armed jobs.

use super::{Nested, done, nested, own_row, unreadable, writer};
use crate::fixed_words;
use crate::forms::{
    ChannelsRead, ChannelsReadAnswer, DeliveryState, ExpressionGetArgs, ExpressionSet, ExpressionValue, HelpRow, JudgeArgs, Notice, NoticeAnswer, NoticeState,
    ProposeArgs, Proposed, Relation, RelationState, SendArgs, Sent, TurnPost, TurnPosted, Verdict,
};
use crate::{PACK, keys, kinds, others, purposes, receipts, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, Declaration, HeardChanges, HeardHow, armed_about};

/// The word `channels.send` is asked to carry: a plain message.
pub const SEND_WORD: &str = "message";

/// One notice for each route to help and relation.
pub fn notice_key(help: &RowKey, relation: &RowKey) -> RowKey {
    RowKey::by_id(kinds::NOTICE, Id::of(purposes::NOTICE, &[&help.key, &relation.key]))
}

/// `trust.propose`: the text goes to the policy and nowhere else; the answer is the policy's word and row.
pub fn propose(cx: &ActContext, core: &dyn CoreCalls, args: ProposeArgs) -> Result<Answer, Refusal> {
    let _ = cx;
    match nested::<_, Verdict>(core, &others::EGRESS_JUDGE, None, &JudgeArgs { text: args.text, about: args.about })? {
        Nested::Done(verdict) => Ok(done(&Proposed { word: verdict.word, help: verdict.help }, Batch::new())),
        Nested::Held(held) => Ok(Answer::waiting_on(held)),
        Nested::DoneBefore => Err(Refusal::new(words::ANSWER_UNREADABLE, "egress.judge ran before in this act and its answer is not at hand")),
    }
}

/// The entry that hears `egress.help`: for each route to help about a person, one notice for each live relation
/// of theirs, unless one already waits for that naming (old FIX 4423: a second route to help collapses into it).
/// It sends nothing and is never held: it arms `trust.notify` for the notice, the send the Gate asks about.
pub fn heard(d: &Declaration, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let heard = HeardChanges::read(input)?;
    let notice_kind = d.kinds.iter().find(|kind| kind.name == kinds::NOTICE).expect("a kind of the pack");
    let mut answer = Answer::default();
    let (mut staged, mut no_live) = (0u64, 0u64);
    for change in heard.changes.iter().filter(|change| change.kind == others::EGRESS_HELP) {
        if !matches!(change.how, HeardHow::Written | HeardHow::Changed) {
            // An archive or an erase of the route to help: an erase takes the notices that name it as a source; an
            // archive withdraws one that has not left (a row about a heard row goes with it: the guide, part 9.5).
            for (key, notice) in notices(view)? {
                if notice.help == change.key && notice.state == NoticeState::Staged {
                    answer.batch = answer.batch.delete(key);
                }
            }
            continue;
        }
        // NAMES[egress-policy]: the read verb `egress.help.read` (input the help row's key, output `HelpRow`) is
        // announced by its lead and not yet in its published names.
        let help = match nested::<_, HelpRow>(core, &others::EGRESS_HELP_READ, None, &change.key)? {
            Nested::Done(help) => help,
            _ => continue,
        };
        let live = live_relations_of(view, help.person)?;
        if live.is_empty() {
            no_live += 1;
            continue;
        }
        let pending = notices(view)?;
        for (relation_key, relation, place) in live {
            if pending.iter().any(|(_, n)| n.relation == relation_key && n.version == relation.version && n.state.is_pending()) {
                continue;
            }
            let key = notice_key(&change.key, &relation_key);
            // A route to help told again (changed) after its notice settled makes no second notice: one per route.
            if view.get(&key).is_some() {
                continue;
            }
            let notice = Notice { relation: relation_key.clone(), version: relation.version, help: change.key.clone(), state: NoticeState::Staged, delivery: None, changed_at: cx.at, turn: None };
            let draft = Draft::in_form(key.clone(), kinds::NOTICE, place, &notice).map_err(|_| unreadable("the notice"))?;
            let batch = core.memory().put_table_row(view, notice_kind, &writer(cx), draft, &[change.key.clone(), relation_key])?;
            answer.batch = std::mem::take(&mut answer.batch).and(batch);
            answer = answer.arming(verbs::NOTIFY, key, cx.at);
            staged += 1;
        }
    }
    answer.output = postcard::to_allocvec(&staged).expect("plain data");
    Ok(if staged == 0 && no_live > 0 { answer.ending_in(receipts::NO_LIVE_RELATION) } else { answer })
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
    let answer = Answer { batch: w.core.memory().put_table_row(w.view, kind, &writer(w.cx), draft, &sources)?, ..answer };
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

/// The live relations of `person` the view gives, with their place.
fn live_relations_of(view: &dyn View, person: Id) -> Result<Vec<(RowKey, Relation, core_pack_api::rows::scope::Place)>, Refusal> {
    let mut live = Vec::new();
    for (key, row) in view.scan(&kinds::RELATION, &[]) {
        let relation = row.read_in_form::<Relation>().map_err(|_| unreadable("a stored relation"))?;
        if relation.person == person && relation.state == RelationState::Live {
            live.push((RowKey::new(kinds::RELATION, key), relation, row.place));
        }
    }
    Ok(live)
}
