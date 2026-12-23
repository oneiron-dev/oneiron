//! The send of one step to one member: one entry, one send.
//!
//! Old code: `crates/oneiron/src/campaign/sender.rs` (the send of a step), `enrollment/target.rs` (the member's
//! address), `step_body.rs` (the words filed before the send and read again at it, FIX 11513), `send_hygiene.rs`
//! lines 310 to 572 (the sender that stays with the person, ported in `sticky_sender`), and the dropped queue
//! (`enrollment/runner.rs`, `outbound_leg.rs`, `held.rs`), whose invariant is kept here: one entry is one send.
//!
//! How one entry becomes at most one message:
//! - an entry is a row keyed by (campaign, person, the entry into the campaign, step): the same change or the
//!   same launch told twice finds the row and arms nothing again;
//! - THE PACK'S OWN JOB SENDS NOTHING: a job runs under the pack's own Grant, whoever launched, so at an entry's
//!   moment `crm.step.due` writes the entry as waiting for a person (`AwaitsSender`) and calls no verb that
//!   drafts or sends. A step leaves only inside a person's own `crm.step.send`, under that person's power as
//!   the Gate judges it at the send (the stricter of that person's Grant and the pack's);
//! - only an entry that is `Due` or `AwaitsSender` hands anything over; the hand-over writes a draft at the
//!   sending pack, then asks that pack's OWN send verb for exactly that revision, and the entry is written
//!   `Sending` with the sending pack's id of the message. Every step that can refuse stands BEFORE the send is
//!   asked;
//! - what leaves, leaves by the sending pack's verb, judged and asked by itself. Its call NAMES every row the
//!   request is made from (`ActInput::binds`): the draft's record, the membership's head, the step, the person's
//!   address claim and the claims `compliance.judge` was told from. A yes after one of them changed (an exit, a
//!   stop, an edit of the step, a withdrawn basis) runs nothing;
//! - a member who is suppressed, exited or paused, a campaign that is not launched, a copy that is not reviewed
//!   and a verdict of `compliance.judge` that asks each REFUSE the hand-over: nothing is drafted;
//! - "sent" is written only when the sending pack's own row says so (`mail.draft.read`); an outcome nobody could
//!   confirm is written as such and never sent again. An entry that was handed over is always armed to be looked
//!   at again, and again (with growing waits) while the sending pack's row has not ended: so the last step of a
//!   program is settled and a step with a wait of 0 is armed. The looks go on for as long as that takes; where the
//!   Owner set how many there are (`crm.step.look_again_most`), a send whose row has not ended after the last FAILS.

use super::rows::{self, entity_key};
use super::{Call, campaign, done, member, refuse};
use crate::copy_review_rule::{CopyReviewMode, copy_review_hold, copy_review_rule};
use crate::declaration::defaults::{LOOK_AGAIN_CAP_SECS, LOOK_AGAIN_FIRST_SECS};
use crate::declaration::leans;
use crate::forms::leans::{AccountSeen, BasisValue, DraftArgs, DraftOutput, DraftViewHead, JudgeArgs, OutgoingRef, OutgoingState, PlaceObservation, PlaceValue, ReceiverFacts, SendArgs, SenderFacts, Verdicts};
use crate::forms::{CampaignState, CampaignStored, EntryRow, EntryState, LastContact, StepSendArgs, StepSent, StepStored};
use crate::member_fold::MemberState;
use crate::opt_out_line::{email_body_with_opt_out, one_to_one_opt_out};
use crate::sticky_sender::{SenderBinding, bind_sticky_sender};
use crate::{keys, kinds, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, RecordId, record_key};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::{ActInput, Answer, InnerCall, Recipient, RecipientRole, armed_about};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// `compliance`'s claims on a person, by their published names: what the judge's facts are read from.
const COMPLIANCE_BASIS: Name = Name::new("compliance.basis");
const COMPLIANCE_PLACE: Name = Name::new("compliance.place");

pub(crate) fn entry_id(campaign: Id, person: EntityId, enrollment: Id, step: Id) -> Id {
    Id::of(purposes::ENTRY, &[&campaign.to_stored(), &person.0.to_stored(), &enrollment.to_stored(), &step.to_stored()])
}

/// An entry's key: the person first, so the entries of one person are one prefix.
pub(crate) fn entry_key(person: EntityId, entry: Id) -> RowKey {
    RowKey::new(kinds::TABLE_ENTRY, [person.0.to_stored().as_slice(), b"/", entry.to_stored().as_slice()].concat())
}

/// The entry's id, read back from its key: what follows the person's id and the stroke.
fn entry_of_key(person: EntityId, key: &RowKey) -> Option<Id> {
    Id::from_stored(key.key.strip_prefix(person.0.to_stored().as_slice())?.strip_prefix(b"/")?)
}

/// The wait before the look after `looks` looks that found the send not ended: `LOOK_AGAIN_FIRST_SECS`,
/// doubling, at most `LOOK_AGAIN_CAP_SECS`; `None` after `most` looks, where a number is set (the send has failed
/// then).
pub(crate) fn look_again_after(looks: u32, most: Option<u64>) -> Option<u64> {
    most.is_none_or(|most| u64::from(looks) < most).then(|| {
        LOOK_AGAIN_FIRST_SECS
            .saturating_mul(1u64 << looks.min(16))
            .min(LOOK_AGAIN_CAP_SECS)
    })
}

/// What one look at the sending pack's row makes of an entry after `looks` earlier looks: where it ends, or the
/// wait before the next look.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Ends(EntryState),
    Again(u64),
}

/// The entry's end from the sending pack's row; a row that has not ended is looked at again. After the last of
/// `most` looks, where a number is set, the send FAILS (old `crates/oneiron-server/src/campaign_enrollment.rs` lines
/// 44 to 49, FIX 11514: "Re-arms after which a Gate-held send fails instead").
pub(crate) fn after_look(state: OutgoingState, looks: u32, most: Option<u64>) -> Look {
    match state {
        OutgoingState::Sent => Look::Ends(EntryState::Sent),
        OutgoingState::Failed | OutgoingState::Discarded => Look::Ends(EntryState::Failed),
        // Nobody could confirm it: it may have left. It is never sent again.
        OutgoingState::NotConfirmed => Look::Ends(EntryState::NotConfirmed),
        // The send waits for its person, or its outcome is not heard yet: nothing is known yet.
        OutgoingState::Drafted | OutgoingState::Sending => {
            look_again_after(looks, most).map_or(Look::Ends(EntryState::Failed), Look::Again)
        }
    }
}

fn read_entry(call: &Call, key: &RowKey) -> Option<(Place, EntryRow)> {
    let row = call.view.get(key)?;
    Some((row.place, row.read_in_form().ok()?))
}

/// Writes an entry FROM the person: the person's readers read it, and the person's erase takes it.
fn put_entry(call: &Call, key: RowKey, place: Place, row: &EntryRow) -> Result<Batch, Refusal> {
    let draft = Draft::in_form(key, kinds::ENTRY, place, row).map_err(|_| refuse(words::INPUT_UNREADABLE, "an entry does not write in its stored form"))?;
    call.core.memory().put_table_row(call.view, call.kind(&kinds::ENTRY), &call.writer(), draft, &[entity_key(row.person.0)])
}

/// Arms one entry for its due moment, where none stands for it yet: one entry is one send.
#[allow(clippy::too_many_arguments)]
fn arm(call: &Call, mut answer: Answer, place: Place, campaign: Id, person: EntityId, enrollment: Id, step: Id, due: u64) -> Result<(Answer, u32), Refusal> {
    let key = entry_key(person, entry_id(campaign, person, enrollment, step));
    // An entry that stands is not made again. One that is still due is armed again for its own moment (a firing
    // refused while the campaign was paused left it unarmed); one that was handed over is left alone.
    if let Some((_, standing)) = read_entry(call, &key) {
        let again = standing.state == EntryState::Due;
        return Ok((if again { answer.arming(verbs::STEP_DUE, key, Moment(standing.due.max(call.now_secs()).saturating_mul(1000))) } else { answer }, 0));
    }
    if call.view.get(&key).is_some() {
        return Ok((answer, 0));
    }
    let written = put_entry(call, key.clone(), place, &EntryRow { campaign, person, step, state: EntryState::Due, due, outgoing: None, looks: 0 })?;
    answer.batch = answer.batch.and(written);
    Ok((answer.arming(verbs::STEP_DUE, key, Moment(due.saturating_mul(1000))), 1))
}

/// Arms the first step of the campaign's program for one member, due after that step's own wait.
pub(crate) fn arm_first(call: &Call, answer: Answer, place: Place, campaign: Id, person: EntityId, enrollment: Id) -> Result<(Answer, u32), Refusal> {
    let first = campaign::program(call, campaign).and_then(|program| program.steps.first().copied()).and_then(|id| Some((id, campaign::step(call, id)?.1)));
    match first {
        Some((id, step)) => arm(call, answer, place, campaign, person, enrollment, id, call.now_secs().saturating_add(step.after_secs)),
        None => Ok((answer, 0)),
    }
}

/// One nested call of a verb of another pack: its answer, or the answer of this act while that act waits for an
/// ask (this act then runs again with the same calls). `binds`: every row whose content goes into the request.
fn nested<Q: Serialize, T: DeserializeOwned>(call: &Call, verb: &Name, args: &Q, binds: Vec<RowKey>) -> Result<Result<T, Answer>, Refusal> {
    let frame = ActInput { args: postcard::to_allocvec(args).expect("plain data"), binds, ..ActInput::default() };
    match call.core.call_verb(verb, &frame.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map(Ok).map_err(|_| refuse(words::ANSWER_UNREADABLE, format!("the answer of {verb} does not read as the form its pack publishes"))),
        InnerCall::Held(held) => Ok(Err(Answer::waiting_on(held))),
        InnerCall::DoneNotAtHand(_) => Err(refuse(words::ANSWER_UNREADABLE, format!("{verb} is done and its answer is not at hand"))),
        InnerCall::Refused(refusal) => Err(refuse(words::SENDER_REFUSED, format!("{verb} was refused with {}: {}", refusal.word, refusal.why))),
    }
}

/// The answer of a nested call, or this act's own answer while it waits.
macro_rules! answered {
    ($asked:expr) => {
        match $asked? {
            Ok(answer) => answer,
            Err(waits) => return Ok(waits),
        }
    };
}

/// `crm.step.due`: the firing of one armed entry. It sends nothing and calls no verb that drafts or sends: it
/// runs under the pack's own Grant, and a send runs for a person whose power the Gate judges. A due entry of a
/// launched campaign is written as waiting for a person's `crm.step.send`; an entry a person's send handed over
/// is settled from the sending pack's own row.
pub(crate) fn due(call: &Call, input: &[u8]) -> Result<Answer, Refusal> {
    let key = armed_about(input)?;
    let (place, entry) = read_entry(call, &key).ok_or_else(|| refuse(words::NO_SUCH_ROW, "the entry this firing is about is gone"))?;
    match entry.state {
        EntryState::Due => {
            // What a person's send checks of the pack's own rows, checked here too: a firing for a campaign that
            // is not launched, a member who is not due or a copy that is not reviewed is refused and leaves the
            // entry due (a resume or an accepted wake arms it again).
            standing(call, &key, &entry)?;
            let after = EntryRow { state: EntryState::AwaitsSender, ..entry };
            let batch = put_entry(call, key.clone(), place, &after)?;
            Ok(sent(&key, &after, batch)?.ending_in(words::AWAITS_SENDER))
        }
        EntryState::Sending => settle(call, key, place, entry),
        _ => sent(&key, &entry, Batch::new()),
    }
}

/// `crm.step.send`: a person sends one step to one member; the frame names the member's address.
pub(crate) fn by_hand(call: &Call, named: StepSendArgs, recipients: &[Recipient]) -> Result<Answer, Refusal> {
    let member = member::of(call, named.person, named.campaign)?.ok_or_else(|| refuse(words::NO_SUCH_ROW, "that person is no member of that campaign here"))?;
    let key = entry_key(named.person, entry_id(named.campaign, named.person, member.enrollment, named.step));
    let (place, entry) = read_entry(call, &key).unwrap_or((call.cx.place, EntryRow { campaign: named.campaign, person: named.person, step: named.step, state: EntryState::Due, due: call.now_secs(), outgoing: None, looks: 0 }));
    hand_over(call, key, place, entry, recipients)
}

fn sent(entry: &RowKey, row: &EntryRow, batch: Batch) -> Result<Answer, Refusal> {
    let id = entry_of_key(row.person, entry).ok_or_else(|| refuse(words::NO_SUCH_ROW, "the entry's key does not read as the person's id and the entry's"))?;
    done(&StepSent { entry: id, state: row.state, outgoing: row.outgoing }, batch)
}

/// The hand-over of one entry to the sending pack, inside a PERSON's own act alone (`crm.step.send`): the Gate
/// judges that person's power over the sending pack's verbs at the send.
fn hand_over(call: &Call, key: RowKey, place: Place, entry: EntryRow, named: &[Recipient]) -> Result<Answer, Refusal> {
    // A spent entry sends nothing; one in the sending pack's hands is settled from that pack's own row.
    match entry.state {
        EntryState::Due | EntryState::AwaitsSender => {}
        EntryState::Sending => return settle(call, key, place, entry),
        _ => return sent(&key, &entry, Batch::new()),
    }
    let (campaign, member, step, step_words) = standing(call, &key, &entry)?;
    hand_to_sender(call, key, place, entry, named, campaign, member, step, step_words)
}

/// What must stand in the pack's own rows before an entry's step goes anywhere, read again at each try: the
/// campaign launched, the member enrolled in the same entry into the campaign with no stop, the step still one of
/// the program's with its words, and its copy reviewed where `crm.copy_review` is on.
fn standing(call: &Call, key: &RowKey, entry: &EntryRow) -> Result<(CampaignStored, member::Member, StepStored, String), Refusal> {
    let (_, _, campaign) = campaign::load(call, entry.campaign)?;
    if campaign.state != CampaignState::Launched {
        return Err(refuse(words::NOT_LAUNCHED, "a step is sent only for a launched campaign"));
    }
    // The member, read again: only an enrolled member of the same entry into the campaign is due anything.
    let member = member::of(call, entry.person, entry.campaign)?.filter(|member| member.state() == MemberState::Enrolled).ok_or_else(|| refuse(words::MEMBER_NOT_DUE, "the member is suppressed, exited, paused or gone: nothing is sent"))?;
    if member::stopped(call, entry.person) {
        return Err(refuse(words::MEMBER_NOT_DUE, "a stop stands for this person in another campaign: nothing is sent"));
    }
    if &entry_key(entry.person, entry_id(entry.campaign, entry.person, member.enrollment, entry.step)) != key {
        return Err(refuse(words::MEMBER_NOT_DUE, "the entry belongs to an earlier entry into the campaign: nothing is sent"));
    }
    // The step and its words, read again (FIX 11513): the step must still be one of the program's.
    campaign::program(call, entry.campaign).filter(|program| program.steps.contains(&entry.step)).ok_or_else(|| refuse(words::STEP_INVALID, "the step is no longer a step of the campaign's program"))?;
    let (_, step, step_words) = campaign::step(call, entry.step).ok_or_else(|| refuse(words::NO_SUCH_ROW, "the step or its words are not shown here"))?;
    // Review, then send: with `crm.copy_review` on, a copy no person marked as reviewed holds the send.
    let rule = copy_review_rule(call.switch(&keys::COPY_REVIEW, true), CopyReviewMode::Human, None::<Id>, None);
    if let Some(hold) = copy_review_hold(&rule, None, false).filter(|_| !campaign::review_stands(&step, &campaign)) {
        return Err(refuse(words::COPY_NOT_REVIEWED, format!("{}: the step's copy is not reviewed and crm.copy_review is on", hold.receipt_reason())));
    }
    Ok((campaign, member, step, step_words))
}

#[allow(clippy::too_many_arguments)]
fn hand_to_sender(call: &Call, key: RowKey, place: Place, entry: EntryRow, named: &[Recipient], campaign: CampaignStored, member: member::Member, step: StepStored, step_words: String) -> Result<Answer, Refusal> {
    // The address: the core's address claim of the contact. A person's own send names exactly that address.
    let believed = rows::believed_about(call, entry.person);
    let (address_key, address) = rows::address_of(&believed).ok_or_else(|| refuse(words::NO_SUCH_ROW, "no address that reaches that person is shown here"))?;
    let recipient = Recipient { role: RecipientRole::To, address: address.clone() };
    if named.len() != 1 || named[0].role != RecipientRole::To || !named[0].address.trim().eq_ignore_ascii_case(address.trim()) {
        return Err(refuse(words::RECIPIENT_MISMATCH, "the frame names exactly the member's own address, as To"));
    }
    // The sender that stays with the person (CRM-I6): the account bound to the member's channel sends; a dead one
    // stops the member's sends, since another address would write to the person as a stranger.
    let accounts: Vec<AccountSeen> = answered!(nested(call, &leans::MAIL_ACCOUNT_LIST, &(), Vec::new()));
    let live = |account: Id| accounts.iter().find(|seen| seen.account == account && seen.connected);
    let bound = member.effective.value.channels.iter().find(|row| row.channel == step.channel).map(|row| row.sender_ref);
    let binding = bind_sticky_sender(&member.effective.value, &step.channel, step.sender, bound.is_some_and(|account| live(account).is_some()), false, step.basis_evidence).map_err(|why| refuse(words::STEP_INVALID, why))?;
    let sender = match binding {
        SenderBinding::Reused { sender_ref } => live(sender_ref),
        _ => None,
    }
    .ok_or_else(|| refuse(words::MEMBER_NOT_DUE, "the member has no live sender bound on the step's channel: nothing is sent"))?;
    // `compliance.judge`, asked before every send, told from compliance's own claims on this person.
    let of_compliance = |kind: Name| believed.iter().filter(move |(_, claim)| claim.predicate == kind);
    let basis = of_compliance(COMPLIANCE_BASIS).filter_map(|(key, claim)| Some((key, serde_json::from_str::<BasisValue>(&claim.value).ok()?))).find(|(_, value)| value.channel == step.channel);
    let places: Vec<PlaceObservation> = of_compliance(COMPLIANCE_PLACE).filter_map(|(_, claim)| serde_json::from_str::<PlaceValue>(&claim.value).ok().map(|value| PlaceObservation { place: value.place, observed_at: claim.believed.from.map_or(0, |at| at.0 / 1000), per_mille: value.per_mille })).collect();
    let receiver = ReceiverFacts { places, legal_form: basis.as_ref().and_then(|(_, value)| value.legal_form.clone()), list_source: basis.as_ref().and_then(|(_, value)| value.list_source.clone()), publication: basis.as_ref().and_then(|(_, value)| value.publication), basis: basis.as_ref().map(|(_, value)| value.facts).unwrap_or_default() };
    let facts = SenderFacts { sender_identity_present: true, physical_address_present: campaign.postal_address.is_some(), optout_mechanism_present: true, commercial_marking_present: campaign.marking.is_some() };
    let judged: Verdicts = answered!(nested(call, &leans::COMPLIANCE_JUDGE, &JudgeArgs { channel: step.channel.clone(), sender: facts, receivers: vec![receiver.clone()] }, Vec::new()));
    let verdict = judged.verdicts.first().ok_or_else(|| refuse(words::ANSWER_UNREADABLE, "compliance.judge gave no verdict for the receiver"))?;
    if !verdict.asks.is_empty() {
        let reasons: Vec<String> = verdict.asks.iter().map(|ask| format!("{:?}", ask.reason)).collect();
        // The reasons alone: the place the receiver was judged at is the person's, and a refusal's words are kept.
        return Err(refuse(words::COMPLIANCE_ASKS, format!("compliance.judge asks: {}", reasons.join(", "))));
    }
    // The words: the marking where given, the step's, the way out in one line that names the sender, in the
    // language of the receiver's place as `compliance` observed it, and the postal address where given.
    let way_out = one_to_one_opt_out(receiver.places.iter().map(|seen| (seen.place.as_str(), seen.observed_at)));
    let mut text = email_body_with_opt_out(&step_words, &sender.address, &way_out);
    if let Some(line) = &campaign.marking {
        text = format!("{line}\n\n{text}");
    }
    if let Some(line) = &campaign.postal_address {
        text = format!("{text}\n{line}");
    }
    // The rows the request is made from: named in every call that may be held.
    let mut made_from = vec![member.head().key.clone(), entity_key(entry.step), address_key];
    made_from.extend(believed.iter().filter(|(_, claim)| claim.predicate == COMPLIANCE_BASIS || claim.predicate == COMPLIANCE_PLACE).map(|(key, _)| key.clone()));
    let draft = DraftArgs { outgoing: None, account: sender.account, recipients: vec![recipient.clone()], subject: step.subject.clone().unwrap_or_default(), text, answers: None };
    let drafted: DraftOutput = answered!(nested(call, &leans::MAIL_DRAFT_PUT, &draft, made_from.clone()));
    let head: DraftViewHead = answered!(nested(call, &leans::MAIL_DRAFT_READ, &OutgoingRef { outgoing: drafted.outgoing }, Vec::new()));
    // This pack's own row, made BEFORE the send is asked: nothing that can refuse stands after the send.
    let after = EntryRow { state: EntryState::Sending, outgoing: Some(drafted.outgoing), ..entry };
    let batch = put_entry(call, key.clone(), place, &after)?;
    // The sending pack's own send of exactly that revision: judged, and asked, by itself.
    made_from.push(record_key(RecordId(head.draft)));
    let approved = SendArgs { outgoing: head.outgoing, version: head.version, draft_version: head.draft_version };
    let frame = ActInput { args: postcard::to_allocvec(&approved).expect("plain data"), recipients: vec![recipient], binds: made_from, ..ActInput::default() };
    if let InnerCall::Refused(refusal) = call.core.call_verb(&leans::MAIL_MESSAGE_SEND, &frame.encode()) {
        return Err(refuse(words::SENDER_REFUSED, format!("{} was refused with {}: {}", leans::MAIL_MESSAGE_SEND, refusal.word, refusal.why)));
    }
    // The entry is ALWAYS looked at again (the last step of a program too): the sending pack's row then says what
    // became of the send, and only a proved send arms the step after it.
    Ok(sent(&key, &after, batch)?.arming(verbs::STEP_DUE, key, Moment(call.now_secs().saturating_add(LOOK_AGAIN_FIRST_SECS).saturating_mul(1000))))
}

/// The hearing of the sending pack's outgoing rows (route A of CRM-N3): each entry in that pack's hands whose row
/// is heard ENDED (sent, failed, discarded, not confirmed) is settled at once from the row as it stands. A row not
/// ended yet changes nothing here: the next change, or the entry's next look (the fallback), settles it.
pub(crate) fn settle_heard(call: &Call, heard: &[(Id, OutgoingState)]) -> Result<Answer, Refusal> {
    let mut answer = Answer::default();
    if heard.is_empty() {
        return Ok(answer);
    }
    for (key, row) in call.view.scan(&kinds::TABLE_ENTRY, &[]) {
        let Ok(entry) = row.read_in_form::<EntryRow>() else { continue };
        let ended = entry
            .outgoing
            .filter(|_| entry.state == EntryState::Sending)
            .and_then(|outgoing| heard.iter().find(|(id, _)| *id == outgoing))
            .map(|(_, state)| *state)
            .filter(|state| matches!(after_look(*state, 0, None), Look::Ends(_)));
        if let Some(state) = ended {
            let settled = settle_from(call, RowKey::new(kinds::TABLE_ENTRY, key), row.place, entry, state)?;
            answer.batch = std::mem::take(&mut answer.batch).and(settled.batch);
            answer.arms.extend(settled.arms);
            if state == OutgoingState::Sent {
                answer = answer.ending_in(words::SENT);
            }
        }
    }
    Ok(answer)
}

/// What became of an entry the sending pack took: read from that pack's own row, never from a caller's word.
fn settle(call: &Call, key: RowKey, place: Place, entry: EntryRow) -> Result<Answer, Refusal> {
    let outgoing = entry.outgoing.ok_or_else(|| refuse(words::NO_SUCH_ROW, "the entry names no message of the sending pack"))?;
    let head: DraftViewHead = answered!(nested(call, &leans::MAIL_DRAFT_READ, &OutgoingRef { outgoing }, Vec::new()));
    settle_from(call, key, place, entry, head.state)
}

/// The entry settled from the sending pack's row's state, or looked at again later while that row has not ended.
fn settle_from(call: &Call, key: RowKey, place: Place, entry: EntryRow, outgoing: OutgoingState) -> Result<Answer, Refusal> {
    let state = match after_look(outgoing, entry.looks, call.cap(&keys::STEP_LOOK_AGAIN_MOST)) {
        Look::Ends(state) => state,
        Look::Again(wait) => {
            let waiting = EntryRow { looks: entry.looks.saturating_add(1), ..entry };
            let batch = put_entry(call, key.clone(), place, &waiting)?;
            return Ok(sent(&key, &waiting, batch)?.arming(verbs::STEP_DUE, key, Moment(call.now_secs().saturating_add(wait).saturating_mul(1000))));
        }
    };
    let looks_spent = state == EntryState::Failed && matches!(outgoing, OutgoingState::Drafted | OutgoingState::Sending);
    let after = EntryRow { state, ..entry };
    let mut batch = put_entry(call, key.clone(), place, &after)?;
    let mut answer = Answer::default();
    if state == EntryState::Sent {
        // The last contact, and the next step of the program for a member who is still enrolled, due after that
        // step's own wait (a wait of 0: due now).
        let (_, shown) = rows::person(call, after.person)?;
        let contact = LastContact { at: call.now_secs(), medium: crate::step_rules::EMAIL_CHANNEL.to_owned(), evidence_class: None };
        let before = rows::claims::<LastContact>(call, &kinds::LAST_CONTACT, after.person);
        let origin = rows::origin(&[b"contact", &after.person.0.to_stored(), &call.cx.act.to_stored()]);
        let (_, stated, landed) = rows::state(call, &kinds::LAST_CONTACT, after.person, place, shown.level, &contact, Vec::new(), origin)?;
        batch = batch.and(if landed { rows::withdraw(call, &before)?.and(stated) } else { stated });
        let next = campaign::program(call, after.campaign).and_then(|program| program.steps.iter().skip_while(|id| **id != after.step).nth(1).copied());
        let member = member::of(call, after.person, after.campaign)?.filter(|member| member.state() == MemberState::Enrolled);
        if let (Some(next), Some(member)) = (next, member) {
            let wait = campaign::step(call, next).map_or(0, |(_, step, _)| step.after_secs);
            answer = arm(call, answer, place, after.campaign, after.person, member.enrollment, next, call.now_secs().saturating_add(wait))?.0;
        }
        answer = answer.ending_in(words::SENT);
    } else if looks_spent {
        answer = answer.ending_in(words::NOT_ENDED_AFTER_LAST_LOOK);
    }
    let told = sent(&key, &after, Batch::new())?;
    Ok(Answer { output: told.output, batch: batch.and(std::mem::take(&mut answer.batch)), ..answer })
}
