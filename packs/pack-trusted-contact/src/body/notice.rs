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
use core_pack_api::rows::scope::{Moment, Place};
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

/// One notice a stretch of heard changes asks for: the route to help, the relation, its version and its place.
pub(crate) struct Asked {
    pub help: RowKey,
    pub relation: RowKey,
    pub version: u32,
    pub place: Place,
}

/// The notices one stretch of heard changes asks for, and how many routes to help found no live relation: for each
/// written route to help that the view gives, one for each live relation of its person, unless a notice already
/// waits for that naming, in the rows or earlier in this same stretch (old FIX 4423: a second route to help
/// collapses into it), or this route already has its notice. A row the pack is not told (a kind read by the readers
/// of its sources is not handed to a hearer: need C-2) asks for nothing. The reads are keyed: a person's relations
/// and a relation's notices by the prefix of their keys (old `trusted_contact.rs` line 507, the person's prefix).
pub(crate) fn asked_for(view: &dyn View, heard: &HeardChanges) -> Result<(Vec<Asked>, u64), Refusal> {
    let (mut asked, mut no_live): (Vec<Asked>, u64) = (Vec::new(), 0);
    for change in heard.changes.iter().filter(|change| change.kind == others::EGRESS_HELP && matches!(change.how, HeardHow::Written | HeardHow::Changed)) {
        // NAMES[egress-policy]: the row is read as the heard row the view gives, in the stored form its names
        // publish. Its read verb `egress.help.read` is announced and not published: a Grant that asked for it would
        // refuse the install. When it is published this read becomes that nested call. Today neither gives the row.
        let Some(help) = view.get(&change.key).and_then(|row| row.read_in_form::<HelpRow>().ok()) else { continue };
        let mut live = 0;
        for (key, row) in view.scan(&kinds::RELATION, &help.person.to_stored()) {
            let relation = row.read_in_form::<Relation>().map_err(|_| unreadable("a stored relation"))?;
            if relation.person != help.person || relation.state != RelationState::Live {
                continue;
            }
            live += 1;
            let relation_key = RowKey::new(kinds::RELATION, key);
            let waits_in_rows = notices(view, &[relation_key.key.as_slice(), b"/"].concat())?.iter().any(|(_, n)| n.version == relation.version && n.state.is_pending());
            let waits_here = asked.iter().any(|a| a.relation == relation_key && a.version == relation.version);
            // A route to help told again (changed) after its notice settled makes no second notice: one per route.
            if !(waits_in_rows || waits_here || view.get(&notice_key(&change.key, &relation_key)).is_some()) {
                asked.push(Asked { help: change.key.clone(), relation: relation_key, version: relation.version, place: row.place });
            }
        }
        no_live += u64::from(live == 0);
    }
    Ok((asked, no_live))
}

/// The entry that hears `egress.help`. It sends nothing and is never held. WHILE THE SEND IS CLOSED it stages
/// nothing and arms nothing, and its receipt ends in `trust.send_closed`: a staged notice would fire `trust.notify`,
/// whose ask the Gate puts to an Owner in the person's place (need G116), and that ask alone would tell an Owner
/// of a route to help about a person. Open, it stages one notice for each one [`asked_for`] and arms its send.
pub fn heard(d: &Declaration, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let heard = HeardChanges::read(input)?;
    let mut answer = Answer::default();
    // An archive or an erase of a route to help: an erase takes the notices that name it as a source; an archive
    // withdraws one that has not left (a row about a heard row goes with it: the guide, part 9.5).
    let gone: Vec<&RowKey> = heard.changes.iter().filter(|change| change.kind == others::EGRESS_HELP && !matches!(change.how, HeardHow::Written | HeardHow::Changed)).map(|change| &change.key).collect();
    if !gone.is_empty() {
        for (key, notice) in notices(view, &[])? {
            if notice.state == NoticeState::Staged && gone.contains(&&notice.help) {
                answer.batch = answer.batch.delete(key);
            }
        }
    }
    let (asked, no_live) = asked_for(view, &heard)?;
    let staged = if send_is_open() { asked.len() as u64 } else { 0 };
    answer.output = postcard::to_allocvec(&staged).expect("plain data");
    if !asked.is_empty() && !send_is_open() {
        return Ok(answer.ending_in(receipts::SEND_CLOSED));
    }
    let notice_kind = d.kinds.iter().find(|kind| kind.name == kinds::NOTICE).expect("a kind of the pack");
    for Asked { help, relation, version, place } in asked {
        let key = notice_key(&help, &relation);
        let notice = Notice { relation: relation.clone(), version, help: help.clone(), state: NoticeState::Staged, delivery: None, changed_at: cx.at, turn: None };
        let draft = Draft::in_form(key.clone(), kinds::NOTICE, place, &notice).map_err(|_| unreadable("the notice"))?;
        let batch = core.memory().put_table_row(view, notice_kind, &writer(cx, core), draft, &[help, relation])?;
        answer.batch = std::mem::take(&mut answer.batch).and(batch);
        answer = answer.arming(verbs::NOTIFY, key, cx.at);
    }
    Ok(if staged == 0 && no_live > 0 { answer.ending_in(receipts::NO_LIVE_RELATION) } else { answer })
}

/// What the old send proved at the moment the notice left and no call of the core answers today: that both
/// parties are still admitted (old FIX 9774: need TRUST-N3), that the person themselves said yes or gave "just
/// tell" at the imminent tier (the Gate asks an Owner in their place: needs G116, G146, G10), and that the reach
/// is bound to the contact and the send to the relation's row and revision (a nested call takes no bound envelope:
/// need TRUST-N4). True when every one of them can be proved: today none can, and nothing is staged or sent.
fn send_is_open() -> bool {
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
    if !send_is_open() {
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
    // Only the delivery of ITS OWN send settles a notice: the one `channels.send` answered. Where that answer was
    // not at hand (the send was made in an earlier run of the act) no delivery is known to be this notice's, and
    // another delivery of the turn proves neither outcome: the notice rests uncertain and is not sent again.
    let found = match nested::<_, ChannelsReadAnswer>(core, &others::CHANNELS_READ, None, &ChannelsRead::Deliveries { turn })? {
        Nested::Done(ChannelsReadAnswer::Deliveries(rows)) => rows.into_iter().find(|(k, _)| notice.delivery.as_ref() == Some(k)),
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

fn follow_delivery(w: &Writes, key: &RowKey, place: Place, notice: Notice, delivery: DeliveryState) -> Result<Answer, Refusal> {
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
fn settle_as(w: &Writes, key: &RowKey, place: Place, mut notice: Notice, state: NoticeState, answer: Answer) -> Result<Answer, Refusal> {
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

/// The notices the view gives under `prefix` of their key (a relation's key and `/`: that relation's), by key.
fn notices(view: &dyn View, prefix: &[u8]) -> Result<Vec<(RowKey, Notice)>, Refusal> {
    view.scan(&kinds::NOTICE, prefix).into_iter().map(|(key, row)| Ok((RowKey::new(kinds::NOTICE, key), row.read_in_form::<Notice>().map_err(|_| unreadable("a stored notice"))?))).collect()
}
