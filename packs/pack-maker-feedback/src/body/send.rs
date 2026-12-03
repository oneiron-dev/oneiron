//! The send of kept bytes to their maker and its outcome: `feedback.send`, `feedback.retry` and the entry
//! `feedback.send.settle`. One send for one act; the digest binds the bytes; the envelope binds the record, so an
//! erase or a change of it stops a send that has not left. "Sent" is written only from an answer of the maker's
//! host that proves it; an unknown outcome is never sent again by itself.

use super::bundle::{DeliveryRow, bundle_of, delivery_of, put_delivery};
use super::maker::{Binding, binding_of};
use super::{FeedbackBody, bundle_record_key, delivery_key, done};
use crate::bundle_codec::{BundleEncoding, bundle_digest};
use crate::declaration::CODE_HOST;
use crate::forms::{DeliveryMoved, DeliveryState, RetryArgs, SendArgs};
use crate::{keys, kinds, ports, words};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::secret::Destination;
use core_pack_api::rows::store::{Expected, View};
use core_pack_api::{ActContext, Answer, BoundEnvelope, CoreCalls, FarAnswer, LoginUse, OutcomeTold, OutsideOutcome, PortCall, Recipient, RecipientRole, RequestFrame};

/// The request that carries a bundle's bytes to its maker's bound address, in the old wire's two shapes: to the
/// code host an issue whose body holds the encoding's token and the bytes as base64 in a fenced block (binary
/// MessagePack survives the issue API's text body exactly); to any other address the bytes themselves.
pub(super) fn bundle_request(binding: &Binding, maker: Id, encoding: BundleEncoding, digest: &str, bytes: &[u8], act: Id) -> RequestFrame {
    let (content_type, body) = if binding.host == CODE_HOST {
        let issue = serde_json::json!({ "title": format!("Feedback {digest}"), "body": format!("{}\n```base64\n{}\n```", encoding.as_str(), STANDARD.encode(bytes)) });
        ("application/json", issue.to_string().into_bytes())
    } else {
        ("application/msgpack", bytes.to_vec())
    };
    let login = binding.login.map(|login| LoginUse { login, account: maker, destination: Destination { host: binding.host.clone(), subdomains: false } });
    // The old client sent the intent's reference as its idempotency key: here the act's id, the same on a run again.
    let headers = vec![("content-type".to_string(), content_type.to_string()), ("idempotency-key".to_string(), act.to_hex())];
    RequestFrame { host: binding.host.clone(), method: "POST".into(), path: binding.path.clone(), headers, body, login, ..RequestFrame::default() }
}

/// Whether the maker's host proved that it took the send: the code host answers 201 with the new issue's id; a
/// maker's inbox answers 202 with `{"received": true}` (the old inbox's one answer to a landed note).
pub(super) fn proves_taken(binding_host_is_code_host: bool, answer: &FarAnswer) -> bool {
    let Ok(body) = serde_json::from_slice::<serde_json::Value>(&answer.body) else { return false };
    if binding_host_is_code_host { answer.status == 201 && body.get("id").is_some_and(serde_json::Value::is_u64) } else { answer.status == 202 && body.get("received") == Some(&serde_json::Value::Bool(true)) }
}

/// What a send and a retry share: the kept bytes leave once, to the maker's bound address, under this act.
fn journal(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, recipients: &[Recipient], bundle: Id, digest: &str, from: &[DeliveryState]) -> Result<Answer, Refusal> {
    let (stored, mut row) = delivery_of(cx, view, bundle)?;
    if !from.contains(&row.state) {
        return Err(Refusal::new(words::WRONG_STATE, "this bundle is not in a state this verb sends from: a sent or dropped bundle is not sent, and a send that failed is sent again by feedback.retry"));
    }
    let (record_row, record, bytes) = bundle_of(view, core, bundle)?;
    let encoding = BundleEncoding::from_token(record.fields.get("encoding").map(String::as_str).unwrap_or_default()).map_err(super::bundle::bundle_refused)?;
    // The yes was given to bytes: the digest the caller names, the digest kept at the preview and the digest of
    // the bytes that stand now are one, or nothing leaves.
    if digest != row.digest || bundle_digest(encoding, &bytes) != row.digest {
        return Err(Refusal::new(words::DIGEST_MISMATCH, "the digest named is not the digest of the kept bytes: preview the bundle and send what was shown"));
    }
    let binding = binding_of(view, core, row.maker).ok_or_else(|| Refusal::new(words::MAKER_NOT_BOUND, "no address stands for this bundle's maker here: an Owner binds one with feedback.maker.bind"))?;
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
    let request = bundle_request(&binding, row.maker, encoding, &row.digest, &bytes, cx.act);
    let envelope = BoundEnvelope { row: bundle_record_key(bundle), revision: record_row.version(), recipients: vec![to], account: binding.login.unwrap_or(row.maker), attachments: Vec::new() };
    let journalled = core.call_port(&PortCall::new(ports::DELIVERY, ports::POST), &request.encode(), Some(&envelope)).journalled()?;
    row.state = DeliveryState::Going;
    row.sends += 1;
    row.sent_under = Some((journalled.act, journalled.number));
    row.failed_with = None;
    row.at = cx.at;
    let batch = put_delivery(delivery_key(&bundle_record_key(bundle)), &row, stored.place, Expected::Version(stored.version()))?;
    done(&DeliveryMoved { bundle, state: row.state, sends: row.sends }, batch)
}

/// `feedback.send`: one kept bundle leaves to its maker.
pub(super) fn send(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, recipients: &[Recipient], args: SendArgs) -> Result<Answer, Refusal> {
    journal(body, cx, view, core, recipients, args.bundle, &args.digest, &[DeliveryState::Previewed])
}

/// `feedback.retry`: a new act that sends again a send proved not delivered; a send whose outcome stayed unknown
/// only by an Owner's own call that says so.
pub(super) fn retry(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, recipients: &[Recipient], args: RetryArgs) -> Result<Answer, Refusal> {
    let by_the_owner = core.owners().is_ok_and(|owners| cx.actor_is_owner(&owners)) && !core.called_by_a_body();
    let from: &[DeliveryState] = if args.outcome_unknown && by_the_owner { &[DeliveryState::NotDelivered, DeliveryState::Uncertain] } else { &[DeliveryState::NotDelivered] };
    if args.outcome_unknown && !by_the_owner {
        return Err(Refusal::new(words::RETRY_NOT_PROVED, "a send whose outcome stayed unknown is sent again only by an Owner's own call"));
    }
    journal(body, cx, view, core, recipients, args.bundle, &args.digest, from)
}

/// `feedback.send.settle`: the core tells how a send ended; the entry settles the pack's own row and names the
/// receipt's word. A success that proves nothing, and an outcome nobody could confirm, settle as "uncertain".
pub(super) fn settle(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, told: OutcomeTold) -> Result<Answer, Refusal> {
    let going = view.scan(&kinds::TABLE_DELIVERY, b"").into_iter().find_map(|(_, stored)| {
        let row = stored.read_in_form::<DeliveryRow>().ok().filter(|row| row.sent_under == Some((told.act, told.request)))?;
        Some((stored, row))
    });
    let Some((stored, mut row)) = going else { return Ok(Answer::default()) };
    if row.state != DeliveryState::Going {
        return Ok(Answer::default());
    }
    let to_the_code_host = binding_of(view, core, row.maker).is_some_and(|binding| binding.host == CODE_HOST);
    let word = match told.outcome {
        OutsideOutcome::Sent { answer } => match FarAnswer::read(&answer) {
            Some(answer) if proves_taken(to_the_code_host, &answer) => (row.state = DeliveryState::Sent, words::SENT).1,
            // The maker's host answered and refused: a client's or a server's error is no delivery.
            Some(answer) if answer.status >= 400 => (row.state = DeliveryState::NotDelivered, words::NOT_DELIVERED).1,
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
    let batch = put_delivery(delivery_key(&bundle_record_key(row.record)), &row, stored.place, Expected::Version(stored.version()))?;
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
        let sent = bundle_request(&inbox, id("maker"), BundleEncoding::V1, "d1", &bytes, id("act"));
        assert_eq!((sent.method.as_str(), sent.host.as_str(), sent.path.as_str(), sent.body.as_slice()), ("POST", "maker.example", "/v1/feedback", &bytes[..]));
        assert_eq!(sent.headers[0], ("content-type".to_string(), "application/msgpack".to_string()));
        let login = sent.login.expect("the handle is named");
        assert_eq!((login.login, login.destination), (id("login"), Destination { host: "maker.example".into(), subdomains: false }));
        let code_host = Binding { host: CODE_HOST.into(), path: "/repos/acme/skills/issues".into(), login: None, encrypted: true };
        let filed = bundle_request(&code_host, id("maker"), BundleEncoding::V1, "d1", &bytes, id("act"));
        let body: serde_json::Value = serde_json::from_slice(&filed.body).expect("json");
        assert_eq!(body["title"], "Feedback d1");
        assert_eq!(body["body"], format!("oneiron.feedback.bundle.v1\n```base64\n{}\n```", STANDARD.encode(bytes)));
        assert!(filed.login.is_none());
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
