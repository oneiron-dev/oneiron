//! The interview digest (rung 5): an entity of Memory's whose document the person edits, and the person's yes
//! to one digest, which sends it. Only the person who opened an interview submits, reads, settles or closes it.
//! The state of its send is the same row a bundle's send has, under the entity's key.

use super::bundle::{DeliveryRow, delivery_of};
use super::send::{Kept, journal};
use super::{FeedbackBody, done, encode, id_of_text, id_text, write_context};
use crate::forms::{DeliveryState, InterviewMoved, InterviewOpen, InterviewRef, InterviewSeen, InterviewSettle, InterviewState, InterviewSubmit, SentWhat};
use crate::{kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityBody, EntityId, NewEntity, Source, TABLE_ENTITY, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, Recipient};
use std::collections::BTreeMap;

/// The longest text one digest holds: a ceiling of the code, named in its refusal.
pub(super) const DIGEST_MAX_BYTES: usize = 256 * 1024;

/// The digest that binds a digest's text.
pub(super) fn digest_of(text: &str) -> String {
    Id::of(purposes::INTERVIEW_DIGEST, &[text.as_bytes()]).to_hex()
}

fn interview_key(interview: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, interview)
}

fn none() -> Refusal {
    Refusal::new(words::NO_SUCH_INTERVIEW, "no interview with that id is shown here")
}

/// An interview as its entity holds it.
struct Interview {
    row: Row,
    origin: Vec<u8>,
    maker: Id,
    state: InterviewState,
    text: String,
}

/// The interview the act's view gives, when the caller is the person who opened it. One word for an interview
/// that is not there, one that is not shown and one that is another person's.
fn interview_of(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, interview: Id) -> Result<Interview, Refusal> {
    let row = core.memory().read_row(view, &interview_key(interview)).filter(|row| row.kind == kinds::INTERVIEW).ok_or_else(none)?;
    let entity: EntityBody = row.read().ok_or_else(none)?;
    let field = |name: &str| entity.fields.get(name).map(String::as_str).unwrap_or_default();
    if id_of_text(field("person")) != Some(cx.actor.id) {
        return Err(none());
    }
    let origin = core_pack_api::base::hex::decode_vec(field("origin")).ok_or_else(none)?;
    let state = if field("state") == "user_review" { InterviewState::UserReview } else { InterviewState::Drafting };
    let text = core.memory().read_document(view, EntityId(interview)).ok_or_else(none)?;
    Ok(Interview { maker: id_of_text(field("maker")).ok_or_else(none)?, row, origin, state, text })
}

fn put(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, origin: Vec<u8>, maker: Id, state: InterviewState, text: String) -> Result<Answer, Refusal> {
    let word = if state == InterviewState::UserReview { "user_review" } else { "drafting" };
    let fields = BTreeMap::from([("maker".to_string(), id_text(maker)), ("person".to_string(), id_text(cx.actor.id)), ("state".to_string(), word.to_string()), ("origin".to_string(), core_pack_api::base::hex::encode(&origin))]);
    let writer = write_context(cx, core, WriterClass::Human);
    let source = if writer.writer.class == WriterClass::Human { Source::UserStated } else { Source::Generated };
    let digest = digest_of(&text);
    // A digest is its person's own until her yes: it is written at the sealed band, where its writer and the
    // Owner stand, so no other reader of the place finds it by Memory's own reads either.
    let new = NewEntity { origin, place: cx.place, label: "interview digest".to_string(), fields, level: level::SEALED, document: Some(text), source, written_from: Vec::new() };
    let (EntityId(interview), batch) = core.memory().put_entity(view, body.kind(&kinds::INTERVIEW), &writer, new)?;
    done(&InterviewMoved { interview, state, digest }, batch)
}

/// `feedback.interview.open`: an empty digest for one maker, the caller's own.
pub(super) fn open(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: InterviewOpen) -> Result<Answer, Refusal> {
    let origin = Id::of(purposes::INTERVIEW, &[&args.maker.to_stored(), &cx.actor.id.to_stored(), &cx.act.to_stored()]).to_stored().to_vec();
    put(body, cx, view, core, origin, args.maker, InterviewState::Drafting, String::new())
}

/// `feedback.interview.submit`: the whole text as the person edited it, for their own review. A digest that was
/// settled takes no new text.
pub(super) fn submit(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: InterviewSubmit) -> Result<Answer, Refusal> {
    let interview = interview_of(cx, view, core, args.interview)?;
    if delivery_of(cx, view, args.interview).is_ok() {
        return Err(Refusal::new(words::WRONG_STATE, "this digest was settled: it takes no new text"));
    }
    let plain = !args.text.trim().is_empty() && !args.text.chars().any(|c| c.is_control() && c != '\n' && c != '\t');
    if !plain || args.text.len() > DIGEST_MAX_BYTES {
        return Err(Refusal::new(words::DIGEST_REFUSED, format!("a digest is text that is not blank, with no control character but a line break or a tab, of at most {DIGEST_MAX_BYTES} bytes")));
    }
    put(body, cx, view, core, interview.origin, interview.maker, InterviewState::UserReview, args.text)
}

/// `feedback.interview.read`: the text as it stands, and where its send stands once it was settled.
pub(super) fn read(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: InterviewRef) -> Result<Answer, Refusal> {
    let interview = interview_of(cx, view, core, args.interview)?;
    let delivery = delivery_of(cx, view, args.interview).ok().map(|(_, row)| row.state);
    let state = if delivery.is_some() { InterviewState::Settled } else { interview.state };
    let seen = InterviewSeen { interview: args.interview, maker: interview.maker, state, digest: digest_of(&interview.text), text: interview.text, delivery };
    Ok(Answer { output: encode(&seen), ..Answer::default() })
}

/// `feedback.interview.close`: an interview that was not settled is deleted: nothing of the open or of a submit
/// stays.
pub(super) fn close(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: InterviewRef) -> Result<Answer, Refusal> {
    let interview = interview_of(cx, view, core, args.interview)?;
    if delivery_of(cx, view, args.interview).is_ok() {
        return Err(Refusal::new(words::WRONG_STATE, "this digest was settled: what left is not taken back"));
    }
    let batch = core.memory().delete_own_kind(view, &write_context(cx, core, WriterClass::Human), &interview_key(args.interview))?;
    done(&InterviewMoved { interview: args.interview, state: interview.state, digest: digest_of(&interview.text) }, batch)
}

/// The text of a settled digest and the entity that holds it: what a retry sends again.
pub(super) fn kept(view: &dyn View, core: &dyn CoreCalls, interview: Id) -> Result<(RowKey, Row, Kept), Refusal> {
    let row = core.memory().read_row(view, &interview_key(interview)).filter(|row| row.kind == kinds::INTERVIEW).ok_or_else(none)?;
    let text = core.memory().read_document(view, EntityId(interview)).ok_or_else(none)?;
    Ok((interview_key(interview), row, Kept::Digest { text }))
}

/// `feedback.interview.settle`: the person's yes to the digest whose text has the digest named; it leaves once.
pub(super) fn settle(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, recipients: &[Recipient], args: InterviewSettle) -> Result<Answer, Refusal> {
    let interview = interview_of(cx, view, core, args.interview)?;
    if interview.state != InterviewState::UserReview || delivery_of(cx, view, args.interview).is_ok() {
        return Err(Refusal::new(words::WRONG_STATE, "a digest is settled once, after its text was submitted for review"));
    }
    let digest = digest_of(&interview.text);
    let row = DeliveryRow { record: args.interview, what: SentWhat::Interview, maker: interview.maker, digest, state: DeliveryState::Previewed, sends: 0, sent_under: None, to_the_code_host: false, failed_with: None, kept_by: cx.actor.id, words_of: Some(cx.actor.id), at: cx.at };
    journal(body, cx, view, core, recipients, (&interview_key(args.interview), &interview.row), &Kept::Digest { text: interview.text }, None, row, &args.digest)
}
