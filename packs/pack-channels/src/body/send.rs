//! A send: one word of the vocabulary about one turn goes out into one thread, once. Its delivery row and its
//! states, and the look-up of an outcome that is not known. A send leaves in its own act or is held by the Gate:
//! nothing waits in a row of this pack to be released.
//!
//! The order of a send: the thread and the turn are read through this act's view; the thread's platform says
//! whether it carries the word; the delivery row is written in the state the platform's answer proves, in the
//! commit of this act. The platform pack's entry is the send at the platform: the Gate runs it once for this
//! act, however often this body runs.

use super::{ChannelsBody, decode, deliveries_under, delivery_at, delivery_key, describe, done, encode, no_platform, platform_call, send_key, speaker, thread_at, unreadable, writer};
use crate::event_check::MAX_OUTSIDE_ID_BYTES;
use crate::forms::{Delivery, DeliveryState, EncodeRequest, Encoded, LookedUp, LookupRequest, Route, Selected, SendArgs, Sent, Thread, WordCarried};
use crate::{keys, kinds, port, verbs, vocabulary, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{RecordBody, TABLE_RECORD};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, BoundEnvelope, CoreCalls, PortAnswer, Recipient, RecipientRole, armed_about};
use std::collections::BTreeSet;

/// The Gate's word for a fill whose bound row is gone or changed.
const ENVELOPE_CHANGED: &str = "gate.envelope_changed";

/// The reason of a delivery that failed because the service holds nothing under the send's key.
const NOT_THERE: &str = "not_there";

/// What a platform's answer makes of a delivery.
enum Outcome {
    Is(DeliveryState, Option<String>, Option<String>),
    /// The platform pack's own act waits for a person: this act waits on it and writes nothing.
    Waits(Answer),
}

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

/// The turn at `key`: its words, and the version of its row as this act reads it. A record of Memory's that this
/// act's view gives and that sits AT `place`, THE THREAD'S OWN PLACE. A turn of another place (a sibling room
/// under the place the call was judged at, too) is not sent into this thread: it answers as a turn that is not
/// there.
///
/// FAILS CLOSED UNTIL THE GATE JUDGES A SEND'S AUDIENCE (request CHAN-R4). The Gate judges this act's reads for
/// its caller, not for the thread's contacts, who are whom the words reach. Memory gives a row to fewer readers
/// than the thread's place has in three ways, and the caller may read such a turn while nothing here proves the
/// contacts may. Each is refused with `channels.narrower_turn` before anything is asked of the platform:
/// - a turn kept at a NARROWER PLACE inside the thread's own;
/// - a turn at a HIGHER LEVEL than a row with no stamp has (`level::UNSTAMPED`): a restricted row is given to
///   fewer than the place, a sealed one to its writer and the Owner alone;
/// - a turn WRITTEN FROM A SOURCE that is not itself a record at the thread's own place at such a level (words
///   made from a person's own note are read by that note's readers), or from one this act is not shown.
/// A turn at the thread's own place, at a plain level, from no source but such records, is sent. (Only the direct
/// sources are read; whether each contact may read such a turn is the same request.)
// NAMES[talk]: any record of Memory's is taken as a turn until the pack `talk` publishes its turn's kind; then the
// row's kind is checked against it.
fn turn_at(place: &Place, view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Result<(String, Id), Refusal> {
    let none = || Refusal::new(words::NO_SUCH_TURN, "no turn stands in the thread's place under that key for this reader");
    let narrower = |how: &str| Refusal::new(words::NARROWER_TURN, format!("the turn {how}, so it may have fewer readers than the thread has contacts; a send is judged for its caller until the Gate judges the audience a send reaches (request CHAN-R4), and until then only a turn kept at the thread's own place, at no higher level than a row with no stamp has, and written from no row but such records is sent: nothing was sent"));
    let plain_here = |row: &Row| (&row.place == place).then(|| row.read::<RecordBody>()).flatten().filter(|record| record.level <= level::UNSTAMPED);
    let row = view.get(key).filter(|row| key.table == TABLE_RECORD && row.place.is_inside(place)).ok_or_else(none)?;
    if &row.place != place {
        return Err(narrower("is kept at a narrower place than the thread's own"));
    }
    row.read::<RecordBody>().ok_or_else(none)?;
    let turn = plain_here(&row).ok_or_else(|| narrower("is kept at a higher level than a row with no stamp has"))?;
    let from_plain = |source: &RowKey| source.table == TABLE_RECORD && view.get(source).is_some_and(|row| plain_here(&row).is_some());
    if core.memory().sources_of(view, key).is_some_and(|sources| sources.not_shown > 0 || !sources.shown.iter().all(from_plain)) {
        return Err(narrower("was written from a row that is not a record at the thread's own place at a plain level"));
    }
    Ok((turn.text, row.version()))
}

/// The Gate judged this act for the recipients its frame names. A send into a thread reaches the thread's contacts
/// and nobody else, so a frame is taken only when it names exactly them, each once, with the role `To`: a frame
/// that leaves a contact out, adds an address or names none would have the act judged for another audience than
/// the one the words reach. The refusal counts and names no address.
fn audience_is_the_threads(thread: &Thread, recipients: &[Recipient]) -> Result<(), Refusal> {
    let named: BTreeSet<&str> = recipients.iter().filter(|recipient| recipient.role == RecipientRole::To).map(|recipient| recipient.address.as_str()).collect();
    let contacts: BTreeSet<&str> = thread.contacts.iter().map(String::as_str).collect();
    if named == contacts && named.len() == recipients.len() {
        return Ok(());
    }
    let (added, left_out) = (recipients.len() - named.intersection(&contacts).count(), contacts.difference(&named).count());
    Err(Refusal::new(words::RECIPIENTS_DIFFER, format!("the frame's recipients are not the thread's contacts: {added} named that the thread does not hold (or twice, or under another role than To), {left_out} of the thread's left out; name exactly the thread's contacts, as channels.read gives them")))
}

/// The service's id of the message the turn at `about` became in this thread: the id of the delivery of that turn
/// into the same thread that CREATED a message and was delivered (the latest made, should the turn have been sent
/// twice). The id a service gave for a reaction, an edit or a retraction is never a message's; a message of
/// another thread is another service's. Read by the key's prefix: only the deliveries of this turn into this
/// thread are visited.
/// A DELIVERY KEEPS ITS ROUTE: the id is taken only from a delivery whose platform and route are the thread's
/// binding as this act reads it NOW (`platform`, `route`). A message that was delivered before the thread was
/// bound again, or by another account, is at another conversation: its id means nothing where the word would go
/// now, and the word is refused with `channels.target_elsewhere`.
fn target_of(place: &Place, view: &dyn View, thread: &RowKey, about: &RowKey, platform: &Name, route: &Route, word: &str) -> Result<String, Refusal> {
    let rows = view.scan(&kinds::TABLE_DELIVERY, &deliveries_under(about, Some(thread))).into_iter().filter(|(_, row)| row.place.is_inside(place));
    let created: Vec<_> = rows.filter_map(|(key, row)| Some((key, row.read_in_form::<Delivery>().ok()?))).filter(|(_, delivery)| &delivery.turn == about && &delivery.thread == thread && delivery.created_a_message && delivery.state == DeliveryState::Delivered).collect();
    if created.is_empty() {
        return Err(Refusal::new(words::NO_SUCH_DELIVERY, format!("the turn the word {word:?} is about was not delivered into this thread")));
    }
    let here = created.into_iter().filter(|(_, delivery)| &delivery.platform == platform && &delivery.route == route);
    here.max_by_key(|(key, delivery)| (delivery.made_at, key.clone())).and_then(|(_, delivery)| delivery.service_id).ok_or_else(|| Refusal::new(words::TARGET_ELSEWHERE, format!("the message the word {word:?} is about was delivered under another binding of this thread, or by another account, than the one in force now: nothing is sent")))
}

/// What one word asks of a send, checked before anything is written or sent: a word about a message names the
/// turn it is about, and a word about none names none (no bare edit, reply or retraction; no target on a plain
/// send); a mark comes with `react` alone, and reads as a mark (the ported rule of the old
/// `claim/reaction_record.rs`, `validate_glyph`).
fn fits_the_word(carried: &WordCarried, args: &SendArgs) -> Result<(), Refusal> {
    let refuse = |why: String| Err(Refusal::new(words::NO_TARGET, why));
    let is_react = args.word == vocabulary::REACT;
    match (carried.about_a_message, is_react, &args.about) {
        (true, false, None) => return refuse(format!("the word {:?} is about an earlier message: name the turn it is about", args.word)),
        (false, _, Some(_)) | (_, true, Some(_)) => return refuse(format!("the word {:?} names no other turn than its own", args.word)),
        _ => {}
    }
    match (is_react, &args.mark) {
        (true, Some(mark)) if crate::reaction_chain::check_mark(mark).is_ok() => Ok(()),
        (true, _) => refuse("a reaction carries a mark of 1 to 64 printable characters".to_string()),
        (false, Some(_)) => refuse(format!("the word {:?} carries no mark", args.word)),
        (false, None) if args.take_back => refuse(format!("only a reaction is taken back with the word it was put with; {:?} is not", args.word)),
        (false, None) => Ok(()),
    }
}

/// The delivery row, written again whole: the row and its lineage to its turn and to its thread in one batch, so
/// their readers read it and the erase of either takes it (the row holds its route: the conversation's id, and a
/// service's id of a message that may hold it).
/// `was` is what the row must still be when the batch is applied (absent for a new send, else the version this
/// act read): two acts that both read one state of a delivery do not both move it.
/// `place`: the thread's own place for a new send, the row's own place for a row written again.
fn put_delivery(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, place: Place, key: &RowKey, delivery: &Delivery, was: Expected) -> Result<Batch, Refusal> {
    let draft = Draft::in_form(key.clone(), kinds::DELIVERY, place, delivery).map_err(|_| unreadable("the delivery row"))?;
    Ok(core.memory().put_table_row(view, body.kind(&kinds::DELIVERY), &writer(cx, core), draft, &[delivery.turn.clone(), delivery.thread.clone()])?.expect(key.clone(), was))
}

/// Hands the word to the thread's platform, once for this act, and reads what became of it.
///
/// The fill is BOUND TO THE THREAD'S BINDING ROW at the version this act read (`bound`): what the Owner says yes
/// to is these words to this destination. A bind again, an unbind or an erase of the thread while an ask stands
/// ends a held fill (`gate.envelope_changed`), and a yes given for the binding as it stood before does not cover
/// a fill bound to the binding as it stands after. The turn needs no envelope for its erase or its redaction:
/// this act read the turn's row before this call, and the Gate ends a held fill whose act read an erased row.
///
/// ONCE THE FILLER'S ACT IS DONE, THIS ACT DOES NOT END REFUSED BY ITS ANSWER: an answer that does not read as the
/// port's form proves nothing about what left, so it is a delivery in the unknown state, settled by the look-up.
fn carry(core: &dyn CoreCalls, thread: &Thread, request: &EncodeRequest, bound: &BoundEnvelope) -> Result<Outcome, Refusal> {
    Ok(match core.call_port(&platform_call(port::ENCODE, &thread.platform), &encode(request), Some(bound)) {
        PortAnswer::Answered(bytes) => match postcard::from_bytes::<Encoded>(&bytes) {
            // "Delivered" only from the platform's answer with the service's id of the message.
            Ok(Encoded::Delivered { service_id }) if proves(&service_id) => Outcome::Is(DeliveryState::Delivered, Some(service_id), None),
            Ok(Encoded::Delivered { .. } | Encoded::Unknown) | Err(_) => Outcome::Is(DeliveryState::Unknown, None, None),
            Ok(Encoded::Leaving) => Outcome::Is(DeliveryState::Sending, None, None),
            Ok(Encoded::Failed { reason }) => Outcome::Is(DeliveryState::Failed, None, Some(reason_of(reason))),
        },
        PortAnswer::Held(held) => Outcome::Waits(Answer::waiting_on(held)),
        // The platform's act was applied before and its answer is not at hand: it is looked up, never sent again.
        PortAnswer::DoneNotAtHand(_) | PortAnswer::Journalled(_) => Outcome::Is(DeliveryState::Unknown, None, None),
        // The binding or the turn went or changed while the fill was held: the refusal is the Gate's own word.
        PortAnswer::Refused(refusal) if refusal.word.as_str() == ENVELOPE_CHANGED => return Err(refusal),
        PortAnswer::Refused(refusal) => return Err(no_platform(&thread.platform, Some(refusal))),
    })
}

/// The answer of an act that leaves a delivery in a new state: the row, written again whole.
fn settled(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, place: Place, key: &RowKey, delivery: Delivery, was: Expected, outcome: Outcome) -> Result<Answer, Refusal> {
    let (state, service_id, reason) = match outcome {
        Outcome::Waits(answer) => return Ok(answer),
        Outcome::Is(state, service_id, reason) => (state, service_id, reason),
    };
    let delivery = Delivery { state, service_id, reason, changed_at: cx.at, ..delivery };
    let batch = put_delivery(body, cx, view, core, place, key, &delivery, was)?;
    let answer = done(&Sent { delivery: key.clone(), state }, batch);
    // The receipt of the act that proves a delivery says so in its word.
    Ok(if state == DeliveryState::Delivered { answer.ending_in(words::DELIVERED_TO_CHANNEL) } else { answer })
}

/// The same answer, with the look-up of the delivery armed after the Setting `pace`: `channels.lookup.after_ms` for
/// a send in flight, `channels.lookup.held_after_ms` for one that waits for a person's answer.
fn looked_up_later(body: &ChannelsBody, cx: &ActContext, key: RowKey, answer: Answer, pace: &Name) -> Answer {
    answer.arming(verbs::LOOK_UP, key, Moment(cx.at.0.saturating_add(body.number(cx, pace))))
}

/// The answer of an act that handed a word to the platform: the delivery in the state the answer proves, and one
/// look-up armed when the outcome is not known yet. A filler's act that waits is waited on.
fn carried(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, place: Place, key: RowKey, delivery: Delivery, was: Expected, outcome: Outcome) -> Result<Answer, Refusal> {
    let unsettled = matches!(outcome, Outcome::Is(DeliveryState::Sending | DeliveryState::Unknown, ..));
    let answer = settled(body, cx, view, core, place, &key, delivery, was, outcome)?;
    Ok(if unsettled { looked_up_later(body, cx, key, answer, &keys::LOOKUP_AFTER_MS) } else { answer })
}

/// The request of the word for the platform, from the delivery and what this act's view gives inside `place`,
/// the thread's own. It names the turn's row and the version read here: what the word was made from.
fn request_of(place: &Place, view: &dyn View, core: &dyn CoreCalls, key: &RowKey, speaks: Selected, carries_text: bool, delivery: &Delivery, mark: Option<String>, take_back: bool) -> Result<EncodeRequest, Refusal> {
    let (words, source_revision) = turn_at(place, view, core, &delivery.turn)?;
    // A word that carries no text is handed none: the platform's own entry for the word says which.
    let text = if carries_text { words } else { String::new() };
    // A word about a message names the service's id of that message in this thread, under the route in force. A
    // message the platform was never given cannot be answered, marked, edited or taken back there: the word is
    // refused, not sent bare.
    let about = match &delivery.about {
        None => None,
        Some(about) => Some(target_of(place, view, &delivery.thread, about, &delivery.platform, &delivery.route, &delivery.word)?),
    };
    Ok(EncodeRequest {
        word: delivery.word.clone(),
        key: send_key(key)?,
        identity: speaks.identity,
        from: speaks.address,
        thread: delivery.route.outside.clone(),
        text,
        about,
        mark,
        take_back,
        source: delivery.turn.clone(),
        source_revision,
    })
}

/// `channels.send`.
pub(super) fn send(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: SendArgs, recipients: &[Recipient]) -> Result<Answer, Refusal> {
    if args.word.is_empty() || args.word.len() > MAX_WORD_BYTES || args.mark.as_ref().is_some_and(|mark| mark.len() > MAX_MARK_BYTES) {
        return Err(unreadable("the word or the mark of the send"));
    }
    // An act stays where it was judged. The thread's own place is resolved first, and the turn (and below,
    // the message a word is about) is cut to it.
    let (thread, place, binding) = thread_at(cx, view, &args.thread)?;
    audience_is_the_threads(&thread, recipients)?;
    turn_at(&place, view, core, &args.turn)?;
    // A word the platform does not carry is refused with the words it offers, before anything is written.
    let described = describe(core, &thread.platform)?;
    let entry = match vocabulary::carried(&described, &args.word) {
        Ok(entry) => entry,
        Err(offered) => return Err(Refusal::new(words::WORD_NOT_CARRIED, format!("the platform {} does not carry the word {:?}; it carries: {}", thread.platform, args.word, offered.join(", ")))),
    };
    // A word the platform says costs money is not handed to it: this verb declares no money that leaves and
    // holds none, and the platform's entry is not called until the core carries the hold of its quote.
    if entry.metered {
        return Err(Refusal::new(words::METERED_WORD, format!("the platform {} says the word {:?} costs money for each send; a send that makes money leave waits for the core's hold of a platform's quote, and nothing was sent", thread.platform, args.word)));
    }
    // The payload and the target of the word are settled here, before anything is written or sent.
    fits_the_word(entry, &args)?;
    let (carries_text, created_a_message) = (entry.carries_text, entry.creates_a_message);
    // Who speaks: asked of `identity.select` at the thread's own place, at every send.
    let speaks = speaker(core, place, &args.thread, &thread)?;
    // One delivery for each send, keyed under its turn and its thread; the last id of its key is the act's id,
    // which is also the key the platform sends under.
    let key = delivery_key(&args.turn, &args.thread, cx.act);
    // A reply, an edit and a retraction name the turn they are about; a reaction is about its own turn.
    let about = if args.word == vocabulary::REACT { Some(args.turn.clone()) } else { args.about };
    // The route: the binding as this act read it and the account that speaks. The fill is bound to that row.
    let route = Route { binding, outside: thread.outside.clone(), from: speaks.address.clone() };
    let bound = BoundEnvelope::of_row(super::read::binding_key(&args.thread), binding, cx.actor.id);
    let delivery = Delivery { turn: args.turn, thread: args.thread, identity: speaks.identity, platform: thread.platform.clone(), word: args.word, state: DeliveryState::Sending, service_id: None, reason: None, route, made_at: cx.at, changed_at: cx.at, about, created_a_message };
    let request = request_of(&place, view, core, &key, speaks, carries_text, &delivery, args.mark, args.take_back)?;
    let outcome = carry(core, &thread, &request, &bound)?;
    carried(body, cx, view, core, place, key, delivery, Expected::Absent, outcome)
}

/// The delivery an armed job fires for. A call by hand carries the caller's own key: the row is cut to the
/// call's place like every other.
fn armed_delivery(cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<(RowKey, Delivery, Expected, Place), Refusal> {
    let key = armed_about(input)?;
    let (delivery, version, place) = delivery_at(cx, view, &key)?;
    Ok((key, delivery, Expected::Version(version), place))
}

fn unchanged(key: RowKey, delivery: &Delivery) -> Answer {
    done(&Sent { delivery: key, state: delivery.state }, Batch::new())
}

/// `channels.look_up`: asks the platform what became of one send whose outcome is not known, by the send's key,
/// and settles its delivery. Nothing is sent. A platform that says the request is still leaving is asked again
/// after `channels.lookup.after_ms`; one that says its act WAITS FOR A PERSON'S ANSWER leaves the delivery `held`,
/// told apart from one in flight, and is asked again at the slower pace `channels.lookup.held_after_ms`; one that
/// cannot tell leaves the delivery `unknown`, at rest: a person decides what to do with it, and a new send is a
/// new act.
pub(super) fn look_up(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
    let (key, delivery, was, place) = armed_delivery(cx, view, input)?;
    if !matches!(delivery.state, DeliveryState::Sending | DeliveryState::Unknown | DeliveryState::Held) {
        return Ok(unchanged(key, &delivery));
    }
    let request = LookupRequest { identity: delivery.identity, key: send_key(&key)? };
    let looked_up: LookedUp = decode(&core.call_port(&platform_call(port::LOOKUP, &delivery.platform), &encode(&request), None).answered()?, "the platform's answer to a look-up")?;
    let held = delivery.state == DeliveryState::Held;
    let again = |pace: &Name| Ok(looked_up_later(body, cx, key.clone(), unchanged(key.clone(), &delivery), pace));
    let (outcome, pace) = match looked_up {
        LookedUp::Taken { service_id } if proves(&service_id) => (Outcome::Is(DeliveryState::Delivered, Some(service_id), None), None),
        LookedUp::Refused { reason } => (Outcome::Is(DeliveryState::Failed, None, Some(reason_of(reason))), None),
        LookedUp::NotThere => (Outcome::Is(DeliveryState::Failed, None, Some(NOT_THERE.to_string())), None),
        LookedUp::StillLeaving if held => (Outcome::Is(DeliveryState::Sending, None, None), Some(&keys::LOOKUP_AFTER_MS)),
        LookedUp::StillLeaving => return again(&keys::LOOKUP_AFTER_MS),
        LookedUp::WaitsForAPerson if held => return again(&keys::LOOKUP_HELD_AFTER_MS),
        LookedUp::WaitsForAPerson => (Outcome::Is(DeliveryState::Held, None, None), Some(&keys::LOOKUP_HELD_AFTER_MS)),
        LookedUp::Taken { .. } | LookedUp::CannotTell if delivery.state == DeliveryState::Unknown => return Ok(unchanged(key, &delivery)),
        LookedUp::Taken { .. } | LookedUp::CannotTell => (Outcome::Is(DeliveryState::Unknown, None, None), None),
    };
    let answer = settled(body, cx, view, core, place, &key, delivery.clone(), was, outcome)?;
    Ok(match pace {
        Some(pace) => looked_up_later(body, cx, key, answer, pace),
        None => answer,
    })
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
