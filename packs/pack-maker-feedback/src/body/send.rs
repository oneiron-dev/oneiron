//! The send of kept bytes to their maker and its outcome: `feedback.send`, `feedback.retry` and the entry
//! `feedback.send.settle`. One send for one act; the digest binds the bytes; the envelope binds the record, so an
//! erase or a change of it stops a send that has not left. "Sent" is written only from an answer of the maker's
//! host that proves it; an unknown outcome is never sent again by itself.

use super::bundle::{DeliveryRow, bundle_of, delivery_of, put_delivery};
use super::maker::{Binding, binding_of};
use super::{FeedbackBody, delivery_key, done};
use crate::bundle_codec::{BundleEncoding, bundle_digest};
use crate::declaration::CODE_HOST;
use crate::forms::{DeliveryMoved, DeliveryState, RetryArgs, SendArgs, SentWhat};
use crate::{keys, kinds, ports, words};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::secret::Destination;
use core_pack_api::rows::store::{Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, BoundEnvelope, CoreCalls, FarAnswer, LoginUse, OutcomeTold, OutsideOutcome, PortCall, Recipient, RecipientRole, RequestFrame};

/// What a send carries: the kept bytes of a bundle under their encoding, or the text of an interview digest.
pub(super) enum Kept {
    Bundle { encoding: BundleEncoding, bytes: Vec<u8> },
    Digest { text: String },
}

impl Kept {
    /// The digest that binds exactly these bytes.
    pub fn digest(&self) -> String {
        match self {
            Kept::Bundle { encoding, bytes } => bundle_digest(*encoding, bytes),
            Kept::Digest { text } => super::interview::digest_of(text),
        }
    }
}

/// The request that carries kept bytes to their maker's bound address. A bundle goes in the old wire's two
/// shapes: to the code host an issue whose body holds the encoding's token and the bytes as base64 in a fenced
/// block (binary MessagePack survives the issue API's text body exactly); to any other address the bytes
/// themselves. A digest is text: an issue's body at the code host, a plain-text note at a maker's inbox.
pub(super) fn request_of(binding: &Binding, maker: Id, kept: &Kept, digest: &str) -> RequestFrame {
    let issue = |title: String, body: String| ("application/json", serde_json::json!({ "title": title, "body": body }).to_string().into_bytes());
    let (content_type, body) = match (kept, binding.host == CODE_HOST) {
        (Kept::Bundle { encoding, bytes }, true) => issue(format!("Feedback {digest}"), format!("{}\n```base64\n{}\n```", encoding.as_str(), STANDARD.encode(bytes))),
        (Kept::Bundle { bytes, .. }, false) => ("application/msgpack", bytes.clone()),
        (Kept::Digest { text }, true) => issue(format!("Interview digest {digest}"), text.clone()),
        (Kept::Digest { text }, false) => ("text/plain; charset=utf-8", text.clone().into_bytes()),
    };
    let login = binding.login.map(|login| LoginUse { login, account: maker, destination: Destination { host: binding.host.clone(), subdomains: false } });
    // The old client sent the intent's reference as its idempotency key: the host writes that header itself, with
    // the act's id, and a request that names it is not sent.
    let headers = vec![("content-type".to_string(), content_type.to_string())];
    RequestFrame { host: binding.host.clone(), method: "POST".into(), path: binding.path.clone(), headers, body, login, ..RequestFrame::default() }
}

/// Whether the maker's host proved that it took the send: the code host answers 201 with the new issue's id; a
/// maker's inbox answers 202 with `{"received": true}` (the old inbox's one answer to a landed note).
pub(super) fn proves_taken(binding_host_is_code_host: bool, answer: &FarAnswer) -> bool {
    let Ok(body) = serde_json::from_slice::<serde_json::Value>(&answer.body) else { return false };
    if binding_host_is_code_host { answer.status == 201 && body.get("id").is_some_and(serde_json::Value::is_u64) } else { answer.status == 202 && body.get("received") == Some(&serde_json::Value::Bool(true)) }
}

/// What every send shares: the kept bytes leave once, to the maker's bound address, under this act. `bound` is
/// the row that holds the bytes (the envelope binds it: its erase or any change stops a send that has not left);
/// `stored` the state row as it stands, none for a first send of a digest.
pub(super) fn journal(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, recipients: &[Recipient], bound: (&RowKey, &Row), kept: &Kept, stored: Option<&Row>, mut row: DeliveryRow, digest: &str) -> Result<Answer, Refusal> {
    // The yes was given to bytes: the digest the caller names, the digest kept and the digest of the bytes that
    // stand now are one, or nothing leaves.
    if digest != row.digest || kept.digest() != row.digest {
        return Err(Refusal::new(words::DIGEST_MISMATCH, "the digest named is not the digest of the kept bytes: read what is kept and send what was shown"));
    }
    let binding = binding_of(view, core, row.maker).ok_or_else(|| Refusal::new(words::MAKER_NOT_BOUND, "no address stands for this maker here: an Owner binds one with feedback.maker.bind"))?;
    // Intent 8613: off (and unreadable) keeps the encrypted connection required; on, a send that carries another
    // person's words still goes encrypted.
    let own_words = row.words_of.is_none_or(|person| person == cx.actor.id);
    if !binding.encrypted && !(body.switch(cx, &keys::SEND_PLAIN_HTTP) && own_words) {
        return Err(Refusal::new(words::NOT_ENCRYPTED, "the maker's address is not encrypted: the Setting feedback.send.plain_http lets a send of one's own words through; another person's words go encrypted"));
    }
    // The Gate judged the recipients the frame names: they are the maker's bound address and nothing else.
    let to = Recipient { role: RecipientRole::To, address: binding.address() };
    if recipients != [to.clone()] {
        return Err(Refusal::new(words::BAD_ADDRESS, "the send names one recipient, the maker's bound address, and the frame names another"));
    }
    let request = request_of(&binding, row.maker, kept, &row.digest);
    let envelope = BoundEnvelope { row: bound.0.clone(), revision: bound.1.version(), recipients: vec![to], account: row.maker, attachments: Vec::new() };
    let journalled = core.call_port(&PortCall::new(ports::DELIVERY, ports::POST), &request.encode(), Some(&envelope)).journalled()?;
    row.state = DeliveryState::Going;
    row.sends += 1;
    row.sent_under = Some((journalled.act, journalled.number));
    row.to_the_code_host = binding.host == CODE_HOST;
    row.failed_with = None;
    row.at = cx.at;
    let (place, expected) = stored.map_or((cx.place, Expected::Absent), |stored| (stored.place, Expected::Version(stored.version())));
    let batch = put_delivery(delivery_key(bound.0), &row, place, expected)?;
    done(&DeliveryMoved { bundle: row.record, state: row.state, sends: row.sends }, batch)
}

/// The kept bytes a state row is about, with the row that holds them.
fn kept_of(view: &dyn View, core: &dyn CoreCalls, row: &DeliveryRow) -> Result<(RowKey, Row, Kept), Refusal> {
    match row.what {
        SentWhat::Bundle => {
            let (bound, record, bytes) = bundle_of(view, core, row.record)?;
            // The report is read again at every send: one withdrawn since its preview does not leave.
            let issue = record.fields.get("issue").and_then(|text| super::id_of_text(text)).ok_or_else(|| Refusal::new(words::NO_SUCH_BUNDLE, "the bundle names no issue"))?;
            super::bundle::open_issue(core, issue)?;
            let encoding = BundleEncoding::from_token(record.fields.get("encoding").map(String::as_str).unwrap_or_default()).map_err(super::bundle::bundle_refused)?;
            Ok((super::bundle_record_key(row.record), bound, Kept::Bundle { encoding, bytes }))
        }
        SentWhat::Interview => super::interview::kept(view, core, row.record),
    }
}

fn send_from(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, recipients: &[Recipient], record: Id, digest: &str, from: &[DeliveryState]) -> Result<Answer, Refusal> {
    let (stored, row) = delivery_of(cx, view, record)?;
    if !from.contains(&row.state) {
        return Err(Refusal::new(words::WRONG_STATE, "this is not in a state this verb sends from: what was sent is not sent again, and a send that failed is sent again by feedback.retry"));
    }
    let (key, bound, kept) = kept_of(view, core, &row)?;
    journal(body, cx, view, core, recipients, (&key, &bound), &kept, Some(&stored), row, digest)
}

/// `feedback.send`: one kept bundle leaves to its maker.
pub(super) fn send(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, recipients: &[Recipient], args: SendArgs) -> Result<Answer, Refusal> {
    send_from(body, cx, view, core, recipients, args.bundle, &args.digest, &[DeliveryState::Previewed])
}

/// `feedback.retry`: a new act that sends again a send proved not delivered (a bundle's, or a settled digest's);
/// a send whose outcome stayed unknown only by an Owner's own call that says so.
pub(super) fn retry(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, recipients: &[Recipient], args: RetryArgs) -> Result<Answer, Refusal> {
    let by_the_owner = core.owners().is_ok_and(|owners| cx.actor_is_owner(&owners)) && !core.called_by_a_body();
    if args.outcome_unknown && !by_the_owner {
        return Err(Refusal::new(words::RETRY_NOT_PROVED, "a send whose outcome stayed unknown is sent again only by an Owner's own call"));
    }
    let from: &[DeliveryState] = if args.outcome_unknown { &[DeliveryState::NotDelivered, DeliveryState::Uncertain] } else { &[DeliveryState::NotDelivered] };
    send_from(body, cx, view, core, recipients, args.bundle, &args.digest, from)
}

/// `feedback.send.settle`: the core tells how a send ended; the entry settles the pack's own row and names the
/// receipt's word. A success that proves nothing, and an outcome nobody could confirm, settle as "uncertain".
pub(super) fn settle(cx: &ActContext, view: &dyn View, told: OutcomeTold) -> Result<Answer, Refusal> {
    let going = view.scan(&kinds::TABLE_DELIVERY, b"").into_iter().find_map(|(key, stored)| {
        let row = stored.read_in_form::<DeliveryRow>().ok().filter(|row| row.sent_under == Some((told.act, told.request)))?;
        Some((RowKey::new(kinds::TABLE_DELIVERY, key), stored, row))
    });
    let Some((key, stored, mut row)) = going else { return Ok(Answer::default()) };
    if row.state != DeliveryState::Going {
        return Ok(Answer::default());
    }
    let word = match told.outcome {
        OutsideOutcome::Sent { answer } => match FarAnswer::read(&answer) {
            Some(answer) if proves_taken(row.to_the_code_host, &answer) => (row.state = DeliveryState::Sent, words::SENT).1,
            // The maker's host answered and did not take it: a redirect (none is followed), a client's or a
            // server's error is no delivery.
            Some(answer) if answer.status >= 300 => (row.state = DeliveryState::NotDelivered, words::NOT_DELIVERED).1,
            _ => (row.state = DeliveryState::Uncertain, words::UNCERTAIN).1,
        },
        OutsideOutcome::Failed { word } => {
            row.failed_with = Some(word);
            (row.state = DeliveryState::NotDelivered, words::NOT_DELIVERED).1
        }
        OutsideOutcome::NotConfirmed => (row.state = DeliveryState::Uncertain, words::UNCERTAIN).1,
    };
    row.sent_under = None;
    row.at = cx.at;
    let batch = put_delivery(key, &row, stored.place, Expected::Version(stored.version()))?;
    Ok(Answer { batch, ..Answer::default() }.ending_in(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::purposes;

    fn id(text: &str) -> Id {
        Id::of(purposes::MAKER, &[text.as_bytes()])
    }

    /// The old wire's two shapes (old `crates/oneiron-server/src/feedback_delivery.rs`, the POST): the code host
    /// takes text, every other address the bytes; the token is named by its handle and bound to the host.
    #[test]
    fn the_request_carries_the_kept_bytes_in_the_old_wires_two_shapes() {
        let bytes = [0x86u8, 0xa8, 0x00, 0xff];
        let inbox = Binding { host: "maker.example".into(), path: "/v1/feedback".into(), login: Some(id("login")), encrypted: true };
        let kept = Kept::Bundle { encoding: BundleEncoding::V1, bytes: bytes.to_vec() };
        let sent = request_of(&inbox, id("maker"), &kept, "d1");
        assert_eq!((sent.method.as_str(), sent.host.as_str(), sent.path.as_str(), sent.body.as_slice()), ("POST", "maker.example", "/v1/feedback", &bytes[..]));
        assert_eq!(sent.headers, vec![("content-type".to_string(), "application/msgpack".to_string())], "the idempotency key is the host's to write");
        let login = sent.login.expect("the handle is named");
        assert_eq!((login.login, login.destination), (id("login"), Destination { host: "maker.example".into(), subdomains: false }));
        let code_host = Binding { host: CODE_HOST.into(), path: "/repos/acme/skills/issues".into(), login: None, encrypted: true };
        let filed = request_of(&code_host, id("maker"), &kept, "d1");
        let body: serde_json::Value = serde_json::from_slice(&filed.body).expect("json");
        assert_eq!(body["title"], "Feedback d1");
        assert_eq!(body["body"], format!("oneiron.feedback.bundle.v1\n```base64\n{}\n```", STANDARD.encode(bytes)));
        assert!(filed.login.is_none());
        // A digest is text: an issue's body at the code host, a plain-text note at an inbox.
        let digest = Kept::Digest { text: "The ledger helped on Monday.".into() };
        let note = request_of(&inbox, id("maker"), &digest, "d2");
        assert_eq!((note.headers[0].1.as_str(), note.body.as_slice()), ("text/plain; charset=utf-8", "The ledger helped on Monday.".as_bytes()));
        let body: serde_json::Value = serde_json::from_slice(&request_of(&code_host, id("maker"), &digest, "d2").body).expect("json");
        assert_eq!((body["title"].as_str(), body["body"].as_str()), (Some("Interview digest d2"), Some("The ledger helped on Monday.")));
    }

    /// "Sent" only on proof: the status alone, or a body that names nothing, proves nothing.
    #[test]
    fn only_an_answer_that_names_the_taking_proves_a_send() {
        let answer = |status: u16, body: &str| FarAnswer { status, body: body.as_bytes().to_vec(), ..FarAnswer::default() };
        assert!(proves_taken(true, &answer(201, r#"{"id": 7, "number": 3}"#)));
        assert!(proves_taken(false, &answer(202, r#"{"received": true}"#)));
        for (code_host, status, body) in [(true, 201, "{}"), (true, 200, r#"{"id": 7}"#), (true, 201, r#"{"id": "7"}"#), (false, 202, ""), (false, 202, r#"{"received": false}"#), (false, 200, r#"{"received": true}"#), (false, 201, r#"{"id": 7}"#)] {
            assert!(!proves_taken(code_host, &answer(status, body)), "{code_host} {status} {body}");
        }
    }
}
