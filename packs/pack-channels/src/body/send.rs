//! A send: one word of the vocabulary about one turn goes out into one thread, once. Its delivery row and its
//! states, its cancel inside the undo window, its release, and the look-up of an outcome that is not known.
//!
//! The order of a send: the thread and the turn are read through this act's view; the thread's platform says
//! whether it carries the word; the delivery row is written in the state the platform's answer proves, in the
//! commit of this act. The platform pack's entry is the send at the platform: the Gate runs it once for this
//! act, however often this body runs.

use super::{ChannelsBody, decode, delivery_at, describe, done, encode, no_platform, platform_call, send_key, thread_at, unreadable, writer};
use crate::event_check::MAX_OUTSIDE_ID_BYTES;
use crate::forms::{Delivery, DeliveryRef, DeliveryState, EncodeRequest, Encoded, LookedUp, LookupRequest, SendArgs, Sent, Thread};
use crate::{keys, kinds, port, verbs, vocabulary, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{RecordBody, TABLE_RECORD};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, PortAnswer, armed_about};

/// The reason of a delivery that failed because the service holds nothing under the send's key.
const NOT_THERE: &str = "not_there";

/// What a platform's answer makes of a delivery.
enum Outcome {
    Is(DeliveryState, Option<String>, Option<String>),
    /// The platform pack's own act waits for a person: this act waits on it and writes nothing.
    Waits(Answer),
}

/// The reason of a waiting delivery whose thread no longer stands when its window closes.
const NO_ROUTE: &str = "no_route";

/// The most bytes of a word of the vocabulary, of a mark, and of the reason a platform gives. Ceilings that keep
/// a row small: no policy.
const MAX_WORD_BYTES: usize = 64;
const MAX_MARK_BYTES: usize = 4 * crate::reaction_chain::MAX_MARK_SCALARS;
const MAX_REASON_BYTES: usize = 128;

/// A service's id of a message proves a delivery only when it reads as an id: not empty, within the ceiling of an
/// outside id, no control character. What a platform pack answers came from outside.
fn proves(service_id: &str) -> bool {
    !service_id.is_empty() && service_id.len() <= MAX_OUTSIDE_ID_BYTES && !service_id.chars().any(char::is_control)
}

/// A platform's reason, cut to its ceiling at a character's edge, with no control character.
fn reason_of(reason: String) -> String {
    let mut end = reason.len().min(MAX_REASON_BYTES);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    reason[..end].chars().filter(|c| !c.is_control()).collect()
}

/// The words of the turn at `key`: a record of Memory's that this act's view gives and that sits inside the
/// act's place. A turn of another place is not sent from here: it answers as a turn that is not there.
fn words_of_turn(cx: &ActContext, view: &dyn View, key: &RowKey) -> Result<String, Refusal> {
    let none = || Refusal::new(words::NO_SUCH_TURN, "no turn stands here under that key for this reader");
    let row = view.get(key).filter(|row| key.table == TABLE_RECORD && row.place.is_inside(&cx.place)).ok_or_else(none)?;
    Ok(row.read::<RecordBody>().ok_or_else(none)?.text)
}

/// The service's id of the message the turn at `about` became in this thread: the id of the newest delivery of
/// that turn into the same thread that was delivered. A message of another thread is another service's.
fn service_id_of(cx: &ActContext, view: &dyn View, thread: &RowKey, about: &RowKey) -> Option<String> {
    let rows = view.scan(&kinds::TABLE_DELIVERY, &[]).into_iter().filter(|(_, row)| row.place.is_inside(&cx.place));
    let delivered = rows.filter_map(|(_, row)| row.read_in_form::<Delivery>().ok()).filter(|delivery| &delivery.turn == about && &delivery.thread == thread && delivery.state == DeliveryState::Delivered);
    delivered.max_by_key(|delivery| delivery.changed_at).and_then(|delivery| delivery.service_id)
}

/// The delivery row, written again whole: the row and its lineage to its turn in one batch, so the turn's
/// readers read it and the turn's erase takes it.
/// `was` is what the row must still be when the batch is applied (absent for a new send, else the version this
/// act read): two acts that both read one state of a delivery do not both move it.
fn put_delivery(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: &RowKey, delivery: &Delivery, was: Expected) -> Result<Batch, Refusal> {
    let draft = Draft::in_form(key.clone(), kinds::DELIVERY, cx.place, delivery).map_err(|_| unreadable("the delivery row"))?;
    Ok(core.memory().put_table_row(view, body.kind(&kinds::DELIVERY), &writer(cx), draft, std::slice::from_ref(&delivery.turn))?.expect(key.clone(), was))
}

/// Hands the word to the thread's platform, once for this act, and reads what became of it.
fn carry(core: &dyn CoreCalls, thread: &Thread, request: &EncodeRequest) -> Result<Outcome, Refusal> {
    Ok(match core.call_port(&platform_call(port::ENCODE, &thread.platform), &encode(request), None) {
        PortAnswer::Answered(bytes) => match decode::<Encoded>(&bytes, "the platform's answer to a send")? {
            // "Delivered" only from the platform's answer with the service's id of the message.
            Encoded::Delivered { service_id } if proves(&service_id) => Outcome::Is(DeliveryState::Delivered, Some(service_id), None),
            Encoded::Delivered { .. } | Encoded::Unknown => Outcome::Is(DeliveryState::Unknown, None, None),
            Encoded::Leaving => Outcome::Is(DeliveryState::Sending, None, None),
            Encoded::Failed { reason } => Outcome::Is(DeliveryState::Failed, None, Some(reason_of(reason))),
        },
        PortAnswer::Held(held) => Outcome::Waits(Answer::waiting_on(held)),
        // The platform's act was applied before and its answer is not at hand: it is looked up, never sent again.
        PortAnswer::DoneNotAtHand(_) | PortAnswer::Journalled(_) => Outcome::Is(DeliveryState::Unknown, None, None),
        PortAnswer::Refused(refusal) => return Err(no_platform(&thread.platform, Some(refusal))),
    })
}

/// The answer of an act that leaves a delivery in a new state: the row, written again whole.
fn settled(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: &RowKey, delivery: Delivery, was: Expected, outcome: Outcome) -> Result<Answer, Refusal> {
    let (state, service_id, reason) = match outcome {
        Outcome::Waits(answer) => return Ok(answer),
        Outcome::Is(state, service_id, reason) => (state, service_id, reason),
    };
    let delivery = Delivery { state, service_id, reason, changed_at: cx.at, ..delivery };
    let batch = put_delivery(body, cx, view, core, key, &delivery, was)?;
    Ok(done(&Sent { delivery: key.clone(), state, service_id: delivery.service_id }, batch))
}

/// The same answer, with the look-up of the delivery armed after `channels.lookup.after_ms`.
fn looked_up_later(body: &ChannelsBody, cx: &ActContext, key: RowKey, answer: Answer) -> Answer {
    answer.arming(verbs::SETTLE, key, Moment(cx.at.0.saturating_add(body.number(cx, &keys::LOOKUP_AFTER_MS))))
}

/// The answer of an act that handed a word to the platform: the delivery in the state the answer proves, and one
/// look-up armed when the outcome is not known yet. A filler's act that waits is waited on.
fn carried(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: RowKey, delivery: Delivery, was: Expected, outcome: Outcome) -> Result<Answer, Refusal> {
    let unsettled = matches!(outcome, Outcome::Is(DeliveryState::Sending | DeliveryState::Unknown, ..));
    let answer = settled(body, cx, view, core, &key, delivery, was, outcome)?;
    Ok(if unsettled { looked_up_later(body, cx, key, answer) } else { answer })
}

/// The request of the word for the platform, from the delivery and what this act's view gives.
fn request_of(cx: &ActContext, view: &dyn View, key: &RowKey, thread: &Thread, delivery: &Delivery, mark: Option<String>, take_back: bool) -> Result<EncodeRequest, Refusal> {
    let text = if vocabulary::carries_text(&delivery.word) { words_of_turn(cx, view, &delivery.turn)? } else { String::new() };
    // A word about a message names the service's id of that message in this thread. A message the platform was
    // never given cannot be answered, marked, edited or taken back there: the word is refused, not sent bare.
    let about = match &delivery.about {
        None => None,
        Some(about) => Some(service_id_of(cx, view, &delivery.thread, about).ok_or_else(|| Refusal::new(words::NO_SUCH_DELIVERY, format!("the turn the word {:?} is about was not delivered into this thread", delivery.word)))?),
    };
    Ok(EncodeRequest {
        word: delivery.word.clone(),
        key: send_key(key)?,
        identity: thread.identity,
        from: thread.from.clone(),
        thread: thread.outside.clone(),
        text,
        about,
        mark,
        take_back,
    })
}

/// `channels.send`.
pub(super) fn send(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: SendArgs) -> Result<Answer, Refusal> {
    if args.word.is_empty() || args.word.len() > MAX_WORD_BYTES || args.mark.as_ref().is_some_and(|mark| mark.len() > MAX_MARK_BYTES) {
        return Err(unreadable("the word or the mark of the send"));
    }
    let thread = thread_at(cx, view, &args.thread)?;
    words_of_turn(cx, view, &args.turn)?;
    // A word the platform does not carry is refused with the words it offers, before anything is written.
    let described = describe(core, &thread.platform)?;
    if let Err(offered) = vocabulary::carried(&described, &args.word) {
        return Err(Refusal::new(words::WORD_NOT_CARRIED, format!("the platform {} does not carry the word {:?}; it carries: {}", thread.platform, args.word, offered.join(", "))));
    }
    // One delivery for each send: its key is the act's id, which is also the key the platform sends under.
    let key = RowKey::by_id(kinds::TABLE_DELIVERY, cx.act);
    // A reply, an edit and a retraction name the turn they are about; a reaction is about its own turn.
    let about = if args.word == vocabulary::REACT { Some(args.turn.clone()) } else { args.about };
    let delivery = Delivery { turn: args.turn, thread: args.thread, identity: thread.identity, platform: thread.platform.clone(), word: args.word, state: DeliveryState::Waiting, service_id: None, reason: None, sender: cx.actor.id, made_at: cx.at, changed_at: cx.at, about };
    // CHOICE[chan-4]: inside the undo window the delivery waits and `channels.cancel` takes it back; its release
    // is armed for the window's end. With the window at 0 the word leaves in this act.
    let window_ms = body.number(cx, &keys::UNDO_WINDOW).saturating_mul(1000);
    // CHOICE[chan-react-window]: a reaction does not wait: its own undo is the mark taken back.
    if window_ms > 0 && delivery.word != vocabulary::REACT {
        let batch = put_delivery(body, cx, view, core, &key, &delivery, Expected::Absent)?;
        let due = Moment(cx.at.0.saturating_add(window_ms));
        return Ok(done(&Sent { delivery: key.clone(), state: DeliveryState::Waiting, service_id: None }, batch).arming(verbs::RELEASE, key, due));
    }
    let request = request_of(cx, view, &key, &thread, &delivery, args.mark, args.take_back)?;
    let outcome = carry(core, &thread, &request)?;
    carried(body, cx, view, core, key, delivery, Expected::Absent, outcome)
}

/// `channels.cancel`: a delivery that still waits is cancelled and its release is disarmed.
pub(super) fn cancel(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: DeliveryRef) -> Result<Answer, Refusal> {
    let (delivery, version) = delivery_at(cx, view, &args.delivery)?;
    if delivery.state != DeliveryState::Waiting {
        return Err(Refusal::new(words::NOT_WAITING, "the delivery no longer waits: it left, or it was cancelled before"));
    }
    let delivery = Delivery { state: DeliveryState::Cancelled, changed_at: cx.at, ..delivery };
    let batch = put_delivery(body, cx, view, core, &args.delivery, &delivery, Expected::Version(version))?;
    Ok(done(&Sent { delivery: args.delivery.clone(), state: DeliveryState::Cancelled, service_id: None }, batch).disarming(verbs::RELEASE, args.delivery))
}

/// The delivery an armed job fires for. A call by hand carries the caller's own key: the row is cut to the
/// call's place like every other.
fn armed_delivery(cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<(RowKey, Delivery, Expected), Refusal> {
    let key = armed_about(input)?;
    let (delivery, version) = delivery_at(cx, view, &key)?;
    Ok((key, delivery, Expected::Version(version)))
}

fn unchanged(key: RowKey, delivery: &Delivery) -> Answer {
    done(&Sent { delivery: key, state: delivery.state, service_id: delivery.service_id.clone() }, Batch::new())
}

/// `channels.release`: the undo window of one waiting delivery has closed; its word leaves now. A delivery that
/// no longer waits (cancelled, or released before) is left as it is.
pub(super) fn release(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
    let (key, delivery, was) = armed_delivery(cx, view, input)?;
    if delivery.state != DeliveryState::Waiting {
        return Ok(unchanged(key, &delivery));
    }
    // A thread that no longer stands (erased, or archived) will not come back: the delivery fails with no route
    // and nothing is sent. Any other refusal ends this firing, and the Gate fires it again after its back-off.
    let Ok(thread) = thread_at(cx, view, &delivery.thread) else {
        return settled(body, cx, view, core, &key, delivery, was, Outcome::Is(DeliveryState::Failed, None, Some(NO_ROUTE.to_string())));
    };
    let request = request_of(cx, view, &key, &thread, &delivery, None, false)?;
    let outcome = carry(core, &thread, &request)?;
    carried(body, cx, view, core, key, delivery, was, outcome)
}

/// `channels.settle`: asks the platform what became of one send whose outcome is not known, by the send's key,
/// and settles its delivery. Nothing is sent. A platform that says the request is still leaving is asked again
/// after `channels.lookup.after_ms`; one that cannot tell leaves the delivery `unknown`, at rest: a person
/// decides what to do with it, and a new send is a new act.
pub(super) fn settle(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
    let (key, delivery, was) = armed_delivery(cx, view, input)?;
    if !matches!(delivery.state, DeliveryState::Sending | DeliveryState::Unknown) {
        return Ok(unchanged(key, &delivery));
    }
    let request = LookupRequest { identity: delivery.identity, key: send_key(&key)? };
    let looked_up: LookedUp = decode(&core.call_port(&platform_call(port::LOOKUP, &delivery.platform), &encode(&request), None).answered()?, "the platform's answer to a look-up")?;
    let outcome = match looked_up {
        LookedUp::Taken { service_id } if proves(&service_id) => Outcome::Is(DeliveryState::Delivered, Some(service_id), None),
        LookedUp::Refused { reason } => Outcome::Is(DeliveryState::Failed, None, Some(reason_of(reason))),
        LookedUp::NotThere => Outcome::Is(DeliveryState::Failed, None, Some(NOT_THERE.to_string())),
        LookedUp::StillLeaving => return Ok(looked_up_later(body, cx, key.clone(), unchanged(key, &delivery))),
        LookedUp::Taken { .. } | LookedUp::CannotTell if delivery.state == DeliveryState::Unknown => return Ok(unchanged(key, &delivery)),
        LookedUp::Taken { .. } | LookedUp::CannotTell => Outcome::Is(DeliveryState::Unknown, None, None),
    };
    settled(body, cx, view, core, &key, delivery, was, outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// What a platform pack answers came from outside: a reason is kept within its ceiling, whole characters
        /// only and none of them a control character, whatever was handed in; a service's id proves a delivery
        /// only when it reads as an id.
        #[test]
        fn a_platforms_reason_is_cut_to_its_ceiling_and_its_id_proves_only_when_it_reads_as_one(reason in "\\PC{0,300}", control in any::<bool>(), id in "[ -~]{0,8}", long in 0usize..3) {
            let handed = if control { format!("{reason}\u{7}\n") } else { reason.clone() };
            let kept = reason_of(handed.clone());
            prop_assert!(kept.len() <= MAX_REASON_BYTES && !kept.chars().any(char::is_control));
            prop_assert!(handed.starts_with(&kept) || control, "a reason is cut, never rewritten");
            let id = id.repeat(long * 200);
            prop_assert_eq!(proves(&id), !id.is_empty() && id.len() <= MAX_OUTSIDE_ID_BYTES);
            let with_control = format!("{}{}", id, char::from(0));
            prop_assert!(!proves(&with_control));
        }
    }
}
