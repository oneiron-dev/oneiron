//! A platform that owns a wire, end to end: the entry that fills `encode` journals one request of its own
//! declared shape, the request leaves after the commit to a service on this machine's loopback, the platform
//! pack hears the outcome at its own entry, and the look-up of `channels` learns it through the pack's `lookup`.
//!
//! THE WIRE IS THE OLD SLACK ADAPTER'S, copied from the old code, not shaped to fit this pack:
//! - the route and the login: `POST /api/chat.postMessage` with the bot's token as a bearer in the
//!   `authorization` header (old `crates/oneiron/src/outbound/served_sink.rs`, `slack_send`, and
//!   `served_sink/host.rs`, `SLACK_API_BASE`); here the broker places the kept login, never this pack;
//! - the request: a JSON object with `channel` (the conversation's id) and `text` (old
//!   `crates/oneiron/src/channel_identity_provider/slack_adapter.rs`, `persona_outbound_body`; the persona's
//!   `username`, `icon_url` and `thread_ts` are the real platform pack's to add);
//! - the answers, as `slack_send` reads them: status 200 with `{"ok":true,"channel":..,"ts":..}`, the message is
//!   `slack:<channel>:<ts>`; status 200 with `{"ok":false,"error":"<word>"}`, the send failed with `slack_<word>`;
//!   a success that does not read, nobody can tell; any other status that does not read, `slack_http_<status>`;
//!   status 429 with a `retry-after` header is a rate limit (`slack_rate_limited` in the old code): today the
//!   Gate ends that send itself and hands a pack neither the status nor the header (request CHAN-R6).
//! It advertises ONE word, `send`: the one route it carries. (The old adapter keeps a rate-limited send queued for
//! the wait, FIX 8818: that is a real Slack platform pack's rule; this stand-in reports the refusal.)

use super::*;
use core_gate::types::CallId;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::secret::{Destination, RequestClass, RequestShape};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, BoundEnvelope, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, FarAnswer, HookOutcome, HookPoint, LoginUse, OutcomeTold, OutsideOutcome, Pin, PortCall, PortDecl, PortOperation, Reach, RequestFrame, Undo, VerbDecl, Version};
use pack_channels::forms::{AfterSend, DeliveryState, Described, EncodeRequest, Encoded, LookedUp, LookupRequest, Repeat, Sent, WordCarried, names as form};
use pack_channels::port;
use proofs_host::{Route, Service, decode, done, holds};
use serde::{Deserialize, Serialize};

const PACK: Name = Name::new("wire-platform");
const HOST: &str = "slack.wire-platform.example";
const PATH: &str = "/api/chat.postMessage";
/// A conversation's id in the shape of that service's channel ids; made up.
const CHANNEL: &str = "C0123456789";
/// The message the stand-in service names in its success answer.
const MESSAGE: &str = "slack:C0123456789:1700000000.000100";
const WIRE: Name = Name::new("wire-platform.wire");
const WIRE_SEND: Name = Name::new("wire-platform.wire.send");
const SENT: Name = Name::new("wire-platform.sent");
const DESCRIBE: Name = Name::new("wire-platform.describe");
const ENCODE: Name = Name::new("wire-platform.encode");
const LOOKUP: Name = Name::new("wire-platform.lookup");
const OUTCOME: Name = Name::new("wire-platform.outcome");
const ROWS: Name = Name::new("wire-platform.sent_rows");
const UNREADABLE: Name = Name::new("wire-platform.unreadable");
const CONNECT: Name = Name::new("wire-platform.connect");
/// A made-up login: never a real token.
const LOGIN: &[u8] = b"stand-in-token-0001-of-the-wire-platform";

/// The platform pack's own account row for one channel identity: the HANDLE of a kept login and the account it
/// is bound to. Never the login's value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Account {
    identity: Id,
    login: Id,
    account: Id,
}

fn account_key(identity: Id) -> RowKey {
    RowKey::new(SENT, [b"account/".as_slice(), &identity.to_stored()].concat())
}

/// What the platform pack keeps of one send, by the send's key: what became of it. No word of the message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Kept {
    Leaving,
    Taken { service_id: String },
    Refused { reason: String },
    CannotTell,
}

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(SENT, SENT, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.ports_offered = vec![PortDecl::new(WIRE, form::NOTHING, form::NOTHING).with(PortOperation::new(WIRE_SEND, Reach::EffectOutside, form::NOTHING, form::NOTHING))];
    d.requests.shapes = vec![RequestShape { host: HOST.into(), method: "POST".into(), path: PATH.into(), class: RequestClass::Send }];
    let mut encode = VerbDecl::write(ENCODE, form::ENCODE_REQUEST, form::ENCODED, classes::OUTBOUND_SEND, Undo::OneWay, &[ROWS]).filling(port::PLATFORM, port::ENCODE).calling(WIRE, WIRE_SEND);
    encode.on_outcome = Some(OUTCOME);
    // The port's rule for a platform pack (PACK.md): the answer of the entry that fills `encode` holds the
    // service's id of the message (`slack:<channel>:<ts>`, with the conversation's id), so it is kept nowhere.
    encode.answer_not_kept = true;
    d.verbs = vec![
        VerbDecl::write(CONNECT, form::NOTHING, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::read(DESCRIBE, form::NOTHING, form::DESCRIBED).filling(port::PLATFORM, port::DESCRIBE),
        encode,
        VerbDecl::read(LOOKUP, form::LOOKUP_REQUEST, form::LOOKED_UP).filling(port::PLATFORM, port::LOOKUP),
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(OUTCOME, form::NOTHING, form::NOTHING, classes::STANDING_GRANT_WORK, Undo::OneWay, &[ROWS]) },
    ];
    d.ports_filled = vec![port::PLATFORM];
    d.grant_asked.powers = [DESCRIBE, ENCODE, LOOKUP, OUTCOME].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d.words.role_presets = vec![core_pack_api::RolePreset { role: core_pack_api::decls::grant::roles::ADMIN, powers: vec![CONNECT] }];
    d
}

struct WirePlatform(Declaration);

/// The row that leads from the act a request was sent under to the send's key.
fn by_act(act: Id) -> RowKey {
    RowKey::new(SENT, [b"act/".as_slice(), &act.to_stored()].concat())
}

/// What the platform pack keeps of the service's answer to `chat.postMessage`, read as the old `slack_send` reads
/// it. (A status that is no success never arrives here today: the Gate ends such a send itself, see the test of
/// the rate limit.)
fn kept_of(status: u16, body: &[u8]) -> Kept {
    let Ok(reply) = serde_json::from_slice::<serde_json::Value>(body) else {
        return if (200..300).contains(&status) { Kept::CannotTell } else { Kept::Refused { reason: format!("slack_http_{status}") } };
    };
    let text = |field: &str| reply.get(field).and_then(serde_json::Value::as_str);
    match (reply.get("ok").and_then(serde_json::Value::as_bool), text("channel"), text("ts")) {
        (Some(true), Some(channel), Some(ts)) => Kept::Taken { service_id: format!("slack:{channel}:{ts}") },
        // A success that names no message proves no delivery.
        (Some(true), ..) => Kept::CannotTell,
        _ => Kept::Refused { reason: format!("slack_{}", text("error").unwrap_or("unknown")) },
    }
}

/// The one word this platform carries: the one route it has.
fn carried() -> Described {
    let send = WordCarried { word: "send".to_string(), platform_call: "chat.postMessage".to_string(), interrupts: true, after: AfterSend::FireAndForget, repeat: Repeat::IdempotentEmulated, carries_text: true, about_a_message: false, creates_a_message: true, terms: None, metered: false };
    Described { platform: PACK, pushes: true, words: vec![send] }
}

impl CompiledBody for WirePlatform {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, format!("the input of {name} does not read as its form"));
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let answer = |output: Vec<u8>, batch: Batch| Ok(Answer { output, batch, ..Answer::default() });
        let encoded = |value: &dyn erased::Encode| value.bytes();
        if name == &DESCRIBE {
            return answer(encoded(&carried()), Batch::new());
        }
        if name == &CONNECT {
            let account: Account = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            return answer(Vec::new(), Batch::new().put(Draft::of(account_key(account.identity), SENT, cx.place, &account)));
        }
        if name == &LOOKUP {
            let LookupRequest { key, .. } = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let looked_up = match view.get(&RowKey::by_id(SENT, key)).and_then(|row| row.read::<Kept>()) {
                Some(Kept::Leaving) => LookedUp::StillLeaving,
                Some(Kept::Taken { service_id }) => LookedUp::Taken { service_id },
                Some(Kept::Refused { reason }) => LookedUp::Refused { reason },
                Some(Kept::CannotTell) | None => LookedUp::CannotTell,
            };
            return answer(encoded(&looked_up), Batch::new());
        }
        if name == &OUTCOME {
            let told: OutcomeTold = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let Some(key) = view.get(&by_act(told.act)).and_then(|row| row.read::<Id>()) else { return answer(Vec::new(), Batch::new()) };
            let kept = match told.outcome {
                OutsideOutcome::Sent { answer } => FarAnswer::read(&answer).map_or(Kept::CannotTell, |far| kept_of(far.status, &far.body)),
                OutsideOutcome::Failed { word } => Kept::Refused { reason: word.to_string() },
                OutsideOutcome::NotConfirmed => Kept::CannotTell,
            };
            return answer(Vec::new(), Batch::new().put(Draft::of(RowKey::by_id(SENT, key), SENT, cx.place, &kept)));
        }
        // The send at the platform: one request of the declared shape, journalled; it leaves after the commit.
        let send: EncodeRequest = postcard::from_bytes(&args).map_err(|_| unreadable())?;
        // One send under one key: a second call under a key this pack already holds journals nothing and answers
        // from what it kept.
        if let Some(kept) = view.get(&RowKey::by_id(SENT, send.key)).and_then(|row| row.read::<Kept>()) {
            let known = match kept {
                Kept::Taken { service_id } => Encoded::Delivered { service_id },
                Kept::Refused { reason } => Encoded::Failed { reason },
                Kept::Leaving => Encoded::Leaving,
                Kept::CannotTell => Encoded::Unknown,
            };
            return answer(encoded(&known), Batch::new());
        }
        let body = serde_json::to_vec(&serde_json::json!({ "channel": send.thread, "text": send.text })).expect("plain data");
        // The login is never in this pack's hands: its account row for the identity that speaks holds the handle
        // of a kept login, the frame names it, and the broker places the value.
        let account = view.get(&account_key(send.identity)).and_then(|row| row.read::<Account>());
        let login = account.as_ref().map(|account| LoginUse { login: account.login, account: account.account, destination: Destination { host: HOST.into(), subdomains: false } });
        let frame = RequestFrame { host: HOST.into(), method: "POST".into(), path: PATH.into(), query: Vec::new(), headers: vec![("content-type".to_string(), "application/json".to_string())], body, login, look_up: None };
        // The port's contract: the request outside is bound to the row the word was made from, at the version the
        // send read. The Gate compares it again before the request leaves: a turn erased or edited between the
        // call and the tick stops the request, and the erase takes what the intent kept of it.
        let bound = BoundEnvelope { row: send.source.clone(), revision: send.source_revision, recipients: Vec::new(), account: account.map_or(send.identity, |account| account.account), attachments: Vec::new() };
        core.call_port(&PortCall::new(WIRE, WIRE_SEND), &frame.encode(), Some(&bound)).journalled()?;
        let batch = Batch::new().put(Draft::of(RowKey::by_id(SENT, send.key), SENT, cx.place, &Kept::Leaving)).put(Draft::of(by_act(cx.act), SENT, cx.place, &send.key));
        answer(encoded(&Encoded::Leaving), batch)
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Plain data to bytes, for values of several forms in one closure.
mod erased {
    pub trait Encode {
        fn bytes(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Encode for T {
        fn bytes(&self) -> Vec<u8> {
            postcard::to_allocvec(self).expect("plain data")
        }
    }
}

/// A rooted vault with the channels pack, the notes pack and the platform that owns a wire to `service`.
fn vault_reaching(service: &Service) -> Vault {
    let (selector, selecting) = super::identity::selector(&[PACK.as_str()], identity());
    let build = Build::default().with_pack(pack_channels::declaration(), pack_channels::body()).with_pack(proofs_test_client::declaration(), proofs_test_client::body()).with_pack(selector.clone(), selecting).with_pack(declaration(), WirePlatform(declaration())).reaching(HOST, service);
    let mut vault = Vault::open(build);
    for declaration in [selector, pack_channels::declaration(), proofs_test_client::declaration(), declaration()] {
        vault.install(&declaration);
    }
    vault
}

/// The service: it takes every message and answers as `chat.postMessage` does on success.
fn a_service_that_takes_messages() -> Service {
    Service::start(vec![Route::new("POST", PATH, |_| proofs_host::Answer::new(200, r#"{"ok":true,"channel":"C0123456789","ts":"1700000000.000100","message":{"type":"message","text":"taken"}}"#))])
}

/// One send through the wire to `service`, to its end: the delivery row after the outcome was heard and looked up.
fn a_send_settled_at(service: &Service) -> pack_channels::forms::Delivery {
    let mut vault = vault_reaching(service);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, PACK.as_str(), CHANNEL, home()));
    let sent: Sent = decode(&done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()), &verbs::SEND).0);
    assert_eq!(sent.state, DeliveryState::Sending);
    vault.ticks(4);
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    vault.ticks(3);
    assert_eq!(service.seen().len(), 1, "one request, and the look-up sent none");
    let rows = deliveries(&mut vault);
    assert_eq!(rows.len(), 1, "{rows:?}");
    rows[0].clone()
}

/// The service's refusal, as that service answers one: status 200, `ok` false and its word. The delivery is failed
/// with the platform's reason, and it is not `delivered` on the status alone.
#[test]
fn a_refusal_of_the_service_in_a_success_status_fails_the_delivery_with_the_services_word() {
    let service = Service::start(vec![Route::new("POST", PATH, |_| proofs_host::Answer::new(200, r#"{"ok":false,"error":"channel_not_found"}"#))]);
    let row = a_send_settled_at(&service);
    assert_eq!((row.state, row.reason.as_deref(), &row.service_id), (DeliveryState::Failed, Some("slack_channel_not_found"), &None));
}

/// The service's rate limit, as that service answers one: status 429 with a `retry-after` header. The send is not
/// sent again and its delivery is failed. AS THE CORE STANDS the Gate ends such a send itself with
/// `gate.send_failed` and tells the platform pack neither the status nor the header, so no pack can read the wait
/// (the old `slack_send` kept a rate-limited send queued for it, FIX 8818): request CHAN-R6. This test proves
/// "failed and not sent again"; it does not prove the wait.
#[test]
fn a_rate_limit_of_the_service_fails_the_delivery_and_nothing_is_sent_again() {
    let limited = "HTTP/1.1 429 Too Many Requests\r\ncontent-type: application/json\r\nretry-after: 30\r\ncontent-length: 34\r\nconnection: close\r\n\r\n{\"ok\":false,\"error\":\"ratelimited\"}";
    let service = Service::start(vec![Route::new("POST", PATH, move |_| proofs_host::Answer::as_written(limited))]);
    let row = a_send_settled_at(&service);
    assert_eq!((row.state, row.reason.as_deref(), &row.service_id), (DeliveryState::Failed, Some("gate.send_failed"), &None));
}

/// An answer of the service that is cut off: the status and the headers of a success, then the connection ends
/// before the body they promise came. The service TOOK the request; nobody can tell what it made of it.
const CUT_OFF: &str = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 96\r\nconnection: close\r\n\r\n{\"ok\":tr";

/// One send through the wire to `service`, whose first answer is lost, up to the point where it rests: one
/// request was made and none again, the delivery rests `sending`, and THE OWNER IS ASKED (the Gate never settles
/// an unknown outcome alone, and this wire has no route that finds a message by the send's key). The vault, open.
fn a_send_whose_answer_was_lost(service: &Service) -> Vault {
    let mut vault = vault_reaching(service);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, PACK.as_str(), CHANNEL, home()));
    let sent: Sent = decode(&done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()), &verbs::SEND).0);
    assert_eq!(sent.state, DeliveryState::Sending);
    vault.ticks(4);
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    vault.ticks(3);
    assert_eq!(service.seen().len(), 1, "the request was made once, and neither the Gate nor the look-up made it again");
    let asks: Vec<Name> = vault.open_asks().into_iter().map(|ask| ask.class).collect();
    assert_eq!(asks, vec![classes::OUTBOUND_SEND], "the Owner is asked about the send whose outcome nobody can tell");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, &rows[0].service_id), (1, DeliveryState::Sending, &None), "until he answers, the delivery rests sending");
    vault.reopen();
    vault
}

/// The ticks after the Owner's answer, and the look-up that is due after them.
fn after_the_answer(vault: &mut Vault) {
    vault.ticks(8);
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    vault.ticks(3);
}

/// Sentence 3 on a platform that owns a wire, the Owner's "send again": a send whose answer was lost rests until
/// he answers; on his yes exactly ONE more request leaves, and the delivery is settled `delivered` with the
/// service's id of the message that second request made.
#[test]
fn a_send_whose_answer_was_lost_on_the_wire_waits_for_the_owner_and_on_his_yes_one_more_request_leaves() {
    let answered = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let taken = r#"{"ok":true,"channel":"C0123456789","ts":"1700000000.000100"}"#;
    let count = answered.clone();
    let service = Service::start(vec![Route::new("POST", PATH, move |_| if count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 { proofs_host::Answer::as_written(CUT_OFF) } else { proofs_host::Answer::new(200, taken) })]);
    let mut vault = a_send_whose_answer_was_lost(&service);
    vault.answer_the_one_open_ask();
    after_the_answer(&mut vault);
    assert_eq!(service.seen().len(), 2, "one more request after the Owner's yes, and no third");
    assert!(vault.open_asks().is_empty(), "nothing more is asked");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, rows[0].service_id.as_deref()), (1, DeliveryState::Delivered, Some(MESSAGE)));
}

/// Sentence 3 on a platform that owns a wire, the Owner's "leave it": the platform pack is told that the send is
/// NOT CONFIRMED, its look-up answers that it cannot tell, and the delivery rests `unknown`: not `delivered`, not
/// `failed`, and no request is made again.
#[test]
fn a_send_whose_answer_was_lost_on_the_wire_is_unknown_once_the_owner_says_leave_it_and_nothing_is_sent_again() {
    use core_checkin::{ProofKind, Reply};
    use core_gate::core_body::part_b::checkin::{self as checkin_verbs, AnswerArgs};
    let service = Service::start(vec![Route::new("POST", PATH, |_| proofs_host::Answer::as_written(CUT_OFF))]);
    let mut vault = a_send_whose_answer_was_lost(&service);
    let asks = vault.open_asks();
    let [ask] = asks.as_slice() else { panic!("one open ask: {asks:?}") };
    let leave_it = AnswerArgs { ask: ask.ask, reply: Reply::Deny, proof: ProofKind::ConfirmByHand, effect: ask.effect };
    done(vault.owner_answer(checkin_verbs::ANSWER, &leave_it, core_vault::log::log_place()), &checkin_verbs::ANSWER);
    after_the_answer(&mut vault);
    assert_eq!(service.seen().len(), 1, "no request after the Owner's no");
    assert!(vault.open_asks().is_empty(), "nothing more is asked");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, &rows[0].service_id, &rows[0].reason), (1, DeliveryState::Unknown, &None, &None));
}

/// A look-up that is due before the platform pack has heard the outcome settles nothing wrongly: the platform
/// says the request is still leaving, the look-up asks again, and the delivery is delivered once it was heard.
#[test]
fn a_look_up_that_comes_before_the_outcome_was_heard_asks_again_and_the_delivery_is_settled_once_it_was() {
    let service = a_service_that_takes_messages();
    let mut vault = vault_reaching(&service);
    done(vault.set(None, pack_channels::keys::LOOKUP_AFTER_MS, core_pack_api::decls::setting::Value::Int(1)), &name("setting.set"));
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, PACK.as_str(), CHANNEL, home()));
    let sent: Sent = decode(&done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()), &verbs::SEND).0);
    assert_eq!(sent.state, DeliveryState::Sending);
    let receipts = vault.ticks(8);
    // The look-up ran more than once: its first run came before the outcome was heard and asked again.
    let look_ups = receipts.iter().filter(|receipt| receipt.verb == verbs::LOOK_UP && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack && receipt.end == core_gate::types::ReceiptEnd::Applied).count();
    assert!(look_ups >= 2, "the first look-up came before the outcome and asked again: {look_ups} look-ups");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, rows[0].service_id.as_deref()), (1, DeliveryState::Delivered, Some(MESSAGE)), "{rows:?}");
    assert_eq!(service.seen().len(), 1, "the look-ups sent nothing");
}

/// The real path of a platform that owns its wire: one send makes one request at the service, after the commit;
/// the delivery is `sending` until the platform pack has heard the outcome, and the look-up then settles it
/// `delivered` with the service's id; a close, a reopen and more ticks send nothing again.
#[test]
fn a_platform_that_owns_its_wire_sends_one_request_after_the_commit_and_the_look_up_settles_the_delivery_with_the_services_id() {
    let service = a_service_that_takes_messages();
    let mut vault = vault_reaching(&service);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, PACK.as_str(), CHANNEL, home()));
    let call = |vault: &mut Vault| -> Sent {
        let answer = vault.host().call_with_this_machines_key(CallId::of(&[b"one send"]), verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()).encode(), home()).expect("this machine keeps the Owner's key");
        decode(&done(answer, &verbs::SEND).0)
    };
    let sent = call(&mut vault);
    assert_eq!(sent.state, DeliveryState::Sending, "journalled is not delivered");
    assert!(service.seen().is_empty(), "nothing leaves inside the call");
    // The ticks send the request once and tell the platform pack its outcome.
    vault.ticks(4);
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "one request reached the service: {seen:?}");
    assert!(holds(&seen[0].body, WORDS.as_bytes()) && holds(&seen[0].body, CHANNEL.as_bytes()), "it carried the turn's words into the conversation");
    assert_eq!(call(&mut vault), sent, "the same call again gives the same answer");
    // The look-up is due: it settles the delivery from what the platform pack heard.
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    vault.ticks(3);
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, rows[0].service_id.as_deref()), (1, DeliveryState::Delivered, Some(MESSAGE)), "{rows:?}");
    // The words went out through the Gate's own rows: once the outcome is told, only Memory holds them.
    let holding = vault.tables_holding(WORDS.as_bytes());
    assert!(!holding.is_empty() && holding.iter().all(|table| table.starts_with("memory.")), "only the turn's own rows hold its words after the send: {holding:?}");
    // After the close and a reopen nothing is sent again.
    vault.reopen();
    assert_eq!(call(&mut vault), sent);
    vault.ticks(4);
    assert_eq!(service.seen().len(), 1, "one send for one act, before the close and after the reopen");
}

/// Sentence 8, the half of a secret leaving: the platform's login is placed by the broker from the platform
/// pack's own row, and it is in no row of the vault, in no request this pack makes and in no answer it gives.
#[test]
fn the_platforms_login_is_placed_by_the_broker_and_is_in_no_stored_row_and_in_nothing_this_pack_holds() {
    use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
    use core_secret::broker::{Binding, Destination as Bound, Placement};
    let service = a_service_that_takes_messages();
    let mut vault = vault_reaching(&service);
    // The Owner keeps the login with the core's own verb, bound to the platform pack's send entry at its host,
    // and tells the platform pack which kept login speaks for the identity.
    let account = Id::of(core_pack_api::base::fingerprint::Purpose::new("channels.test"), &[b"the platform account"]);
    let binding = Binding { account, destination: Bound { host: HOST.into(), subdomains: false }, purpose: ENCODE };
    let kept: PutDone = vault.owner(name("secret.put"), &PutArgs { bindings: vec![binding], placement: Placement::BearerHeader, paid: false, value: LOGIN.to_vec() }, core_vault::log::log_place());
    let connected = vault.owner_answer(CONNECT, &Account { identity: identity(), login: kept.secret.0, account }, home());
    vault.done_or_confirmed(connected, &CONNECT);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, PACK.as_str(), CHANNEL, home()));
    let sent: Sent = decode(&done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()), &verbs::SEND).0);
    assert_eq!(sent.state, DeliveryState::Sending);
    vault.ticks(4);
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    vault.ticks(3);
    // The far side saw the login, placed by the broker: the request left with it.
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].header("authorization").map(str::as_bytes), Some([b"Bearer ".as_slice(), LOGIN].concat().as_slice()), "the broker placed the kept login");
    // And no stored row holds a byte of it: not this pack's, not the platform pack's, not the Gate's.
    assert_eq!(vault.tables_holding(LOGIN), Vec::<String>::new(), "no row holds the login");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, rows[0].service_id.as_deref()), (1, DeliveryState::Delivered, Some(MESSAGE)), "{rows:?}");
}

/// The lead's ruling 2 on the second reading (HIGH 3): a turn erased AFTER the call of the send and BEFORE the tick
/// that would carry its request out stops the request. The platform pack bound its request outside to the turn's
/// row at the version the send read (`EncodeRequest::source`, `source_revision`): nothing reaches the service,
/// and no stored row holds the turn's words, the send's intent included.
#[test]
fn a_turn_erased_between_the_call_and_the_tick_stops_the_request_and_nothing_reaches_the_service() {
    let service = a_service_that_takes_messages();
    let mut vault = vault_reaching(&service);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, PACK.as_str(), CHANNEL, home()));
    let sent: Sent = decode(&done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()), &verbs::SEND).0);
    assert_eq!(sent.state, DeliveryState::Sending, "the request is journalled");
    assert!(service.seen().is_empty(), "nothing leaves inside the call");
    assert!(vault.tables_holding(WORDS.as_bytes()).iter().any(|table| table.starts_with("gate.")), "the journalled request holds the turn's words until it leaves");
    vault.reopen();
    // The erase is confirmed before any tick; the ticks that follow take it on and would carry the request out.
    vault.erase_confirmed(&turn, home());
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(receipts.iter().any(|receipt| receipt.verb.as_str() == "memory.erase" && receipt.end == core_gate::types::ReceiptEnd::Applied), "the erase was applied: {refusals:?}");
    assert!(receipts.iter().any(|receipt| receipt.verb == ENCODE && receipt.end == core_gate::types::ReceiptEnd::OutcomeRecorded && receipt.word.as_ref().is_some_and(|word| word.as_str() == "gate.envelope_changed")), "the Gate ended the send's intent: its envelope changed");
    let seen = service.seen();
    assert!(seen.is_empty(), "the request was bound to the turn: after the erase nothing reaches the service: {seen:?}");
    assert_eq!(vault.tables_holding(WORDS.as_bytes()), Vec::<String>::new(), "no stored row holds the turn's words");
    assert!(deliveries(&mut vault).is_empty(), "the delivery row went with its turn");
}

/// The erase of a thread on a platform that owns a wire. The service's id of a message holds the conversation's
/// id (`slack:<channel>:<ts>`); after the send is settled that id stands in the thread's binding row, in the
/// delivery row and in the platform pack's own rows, and after the erase of the thread in no row but the platform
/// pack's own. (This platform's `encode` answers "leaving" and the id comes by the look-up, so this test is green
/// with and without the declaration `answer_not_kept`; the rows platform's test of the thread's erase is the one
/// that is red without it.)
#[test]
fn an_erase_of_a_thread_on_a_platform_that_owns_its_wire_leaves_the_conversations_id_in_the_platform_packs_rows_alone() {
    let service = a_service_that_takes_messages();
    let mut vault = vault_reaching(&service);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, PACK.as_str(), CHANNEL, home()));
    done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()), &verbs::SEND);
    vault.ticks(4);
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    vault.ticks(3);
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].service_id.as_deref()), (1, Some(MESSAGE)), "the delivery holds the service's id of the message");
    let outside_the_platform_pack = |vault: &mut Vault| vault.tables_holding(CHANNEL.as_bytes()).into_iter().filter(|table| !table.starts_with("wire-platform.")).collect::<Vec<_>>();
    let before = outside_the_platform_pack(&mut vault);
    assert_eq!(before, ["channels.binding (channels.binding)", "channels.delivery (channels.delivery)"].map(str::to_string).to_vec(), "the conversation's id sits in the binding row and the delivery row, and in no kept answer");
    vault.reopen();
    vault.erase_confirmed(&thread, home());
    vault.ticks_and_refusals(8);
    assert_eq!(outside_the_platform_pack(&mut vault), Vec::<String>::new(), "before the erase: {before:?}");
}
