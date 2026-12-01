//! A platform that owns a wire, end to end: the entry that fills `encode` journals one request of its own
//! declared shape, the request leaves after the commit to a service on this machine's loopback, the platform
//! pack hears the outcome at its own entry, and `channels.settle` learns it through the pack's `lookup`.
//!
//! The service answers as the chat service whose words the test platforms carry answers `sendMessage`: status 200
//! and a JSON object with `ok` and a `result` that holds the `message_id` (that service's own pages). The token
//! that service carries in its path is a login's to place; this platform sends with none, to a made-up bot.

use super::*;
use core_gate::types::CallId;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, FarAnswer, HookOutcome, HookPoint, OutcomeTold, OutsideOutcome, Pin, PortCall, PortDecl, PortOperation, Reach, RequestFrame, Undo, VerbDecl, Version};
use pack_channels::forms::{DeliveryState, EncodeRequest, Encoded, LookedUp, LookupRequest, Sent, names as form};
use pack_channels::port;
use proofs_host::{Route, Service, decode, done, holds};
use serde::{Deserialize, Serialize};

const PACK: Name = Name::new("wire-platform");
const HOST: &str = "api.wire-platform.example";
const PATH: &str = "/bot-stand-in/sendMessage";
const WIRE: Name = Name::new("wire-platform.wire");
const WIRE_SEND: Name = Name::new("wire-platform.wire.send");
const SENT: Name = Name::new("wire-platform.sent");
const DESCRIBE: Name = Name::new("wire-platform.describe");
const ENCODE: Name = Name::new("wire-platform.encode");
const LOOKUP: Name = Name::new("wire-platform.lookup");
const OUTCOME: Name = Name::new("wire-platform.outcome");
const ROWS: Name = Name::new("wire-platform.sent_rows");
const UNREADABLE: Name = Name::new("wire-platform.unreadable");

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
    d.verbs = vec![
        VerbDecl::read(DESCRIBE, form::NOTHING, form::DESCRIBED).filling(port::PLATFORM, port::DESCRIBE),
        encode,
        VerbDecl::read(LOOKUP, form::LOOKUP_REQUEST, form::LOOKED_UP).filling(port::PLATFORM, port::LOOKUP),
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(OUTCOME, form::NOTHING, form::NOTHING, classes::STANDING_GRANT_WORK, Undo::OneWay, &[ROWS]) },
    ];
    d.ports_filled = vec![port::PLATFORM];
    d.grant_asked.powers = [DESCRIBE, ENCODE, LOOKUP, OUTCOME].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d
}

struct WirePlatform(Declaration);

/// The row that leads from the act a request was sent under to the send's key.
fn by_act(act: Id) -> RowKey {
    RowKey::new(SENT, [b"act/".as_slice(), &act.to_stored()].concat())
}

/// The `message_id` of a `sendMessage` answer, as text.
fn message_id(body: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(body).ok()?;
    let digits: String = text.split("\"message_id\":").nth(1)?.chars().take_while(char::is_ascii_digit).collect();
    (!digits.is_empty() && text.contains("\"ok\":true")).then_some(digits)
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
            return answer(encoded(&super::platform::carried(PACK.as_str())), Batch::new());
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
                OutsideOutcome::Sent { answer } => match FarAnswer::read(&answer) {
                    Some(far) if far.status == 200 => message_id(&far.body).map_or(Kept::CannotTell, |service_id| Kept::Taken { service_id }),
                    Some(far) => Kept::Refused { reason: format!("status_{}", far.status) },
                    None => Kept::CannotTell,
                },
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
        let body = format!("{{\"chat_id\":\"{}\",\"text\":\"{}\"}}", send.thread, send.text).into_bytes();
        let frame = RequestFrame { host: HOST.into(), method: "POST".into(), path: PATH.into(), query: Vec::new(), headers: vec![("content-type".to_string(), "application/json".to_string())], body, login: None, look_up: None };
        core.call_port(&PortCall::new(WIRE, WIRE_SEND), &frame.encode(), None).journalled()?;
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
    let build = Build::default().with_pack(pack_channels::declaration(), pack_channels::body()).with_pack(pack_notes::declaration(), pack_notes::body()).with_pack(declaration(), WirePlatform(declaration())).reaching(HOST, service);
    let mut vault = Vault::open(build);
    for declaration in [pack_channels::declaration(), pack_notes::declaration(), declaration()] {
        vault.install(&declaration);
    }
    vault
}

/// The service: it takes every message and answers as `sendMessage` does.
fn a_service_that_takes_messages() -> Service {
    Service::start(vec![Route::new("POST", PATH, |_| proofs_host::Answer::new(200, r#"{"ok":true,"result":{"message_id":4711,"date":1700000000,"chat":{"id":42,"type":"private"},"text":"taken"}}"#))])
}

/// A look-up that is due before the platform pack has heard the outcome settles nothing wrongly: the platform
/// says the request is still leaving, the look-up asks again, and the delivery is delivered once it was heard.
#[test]
fn a_look_up_that_comes_before_the_outcome_was_heard_asks_again_and_the_delivery_is_settled_once_it_was() {
    let service = a_service_that_takes_messages();
    let mut vault = vault_reaching(&service);
    done(vault.set(None, pack_channels::keys::LOOKUP_AFTER_MS, core_pack_api::decls::setting::Value::Int(1)), &name("setting.set"));
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, PACK.as_str(), "chat-42", home()));
    let sent: Sent = decode(&done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()), &verbs::SEND).0);
    assert_eq!(sent.state, DeliveryState::Sending);
    let receipts = vault.ticks(8);
    // The look-up ran more than once: its first run came before the outcome was heard and asked again.
    let look_ups = receipts.iter().filter(|receipt| receipt.verb == verbs::SETTLE && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack && receipt.end == core_gate::types::ReceiptEnd::Applied).count();
    assert!(look_ups >= 2, "the first look-up came before the outcome and asked again: {look_ups} look-ups");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, rows[0].service_id.as_deref()), (1, DeliveryState::Delivered, Some("4711")), "{rows:?}");
    assert_eq!(service.seen().len(), 1, "the look-ups sent nothing");
}

/// The real path of a platform that owns its wire: one send makes one request at the service, after the commit;
/// the delivery is `sending` until the platform pack has heard the outcome, and the look-up then settles it
/// `delivered` with the service's id; a close, a reopen and more ticks send nothing again.
#[test]
fn a_platform_that_owns_its_wire_sends_one_request_after_the_commit_and_the_look_up_settles_the_delivery_with_the_services_id() {
    let service = a_service_that_takes_messages();
    let mut vault = vault_reaching(&service);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, PACK.as_str(), "chat-42", home()));
    let call = |vault: &mut Vault| -> Sent {
        let answer = vault.host().call_with_this_machines_key(CallId::of(&[b"one send"]), verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()).encode(), home()).expect("this machine keeps the Owner's key");
        decode(&done(answer, &verbs::SEND).0)
    };
    let sent = call(&mut vault);
    assert_eq!((sent.state, &sent.service_id), (DeliveryState::Sending, &None), "journalled is not delivered");
    assert!(service.seen().is_empty(), "nothing leaves inside the call");
    // The ticks send the request once and tell the platform pack its outcome.
    vault.ticks(4);
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "one request reached the service: {seen:?}");
    assert!(holds(&seen[0].body, WORDS.as_bytes()) && holds(&seen[0].body, b"chat-42"), "it carried the turn's words into the conversation");
    assert_eq!(call(&mut vault), sent, "the same call again gives the same answer");
    // The look-up is due: it settles the delivery from what the platform pack heard.
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    vault.ticks(3);
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, rows[0].service_id.as_deref()), (1, DeliveryState::Delivered, Some("4711")), "{rows:?}");
    // The words went out through the Gate's own rows: once the outcome is told, only Memory holds them.
    let holding = vault.tables_holding(WORDS.as_bytes());
    assert!(!holding.is_empty() && holding.iter().all(|table| table.starts_with("memory.")), "only the turn's own rows hold its words after the send: {holding:?}");
    // After the close and a reopen nothing is sent again.
    vault.reopen();
    assert_eq!(call(&mut vault), sent);
    vault.ticks(4);
    assert_eq!(service.seen().len(), 1, "one send for one act, before the close and after the reopen");
}
