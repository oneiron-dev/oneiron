//! The Gate supplies the caller, the filler and its settings. At the named port a
//! test driver sends the exact request to a loopback peer and reads its SSE reply.

#[path = "model_wire/caller.rs"]
mod caller;

use caller::{ATTEMPT, Attempt, home};
use core_gate::core_body::part_a::setting::{Change, READ, SET, ValueInForce};
use core_grant::Reach;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::setting::{SetBy, Source, Value};
use core_pack_api::outside::named::{Frame, Outcome, Transport};
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
use core_pack_api::{
    ActContext, Answer, BoundEnvelope, CompiledBody, CoreCalls, FileDecl, HeldAct, HookOutcome,
    HookPoint, InnerCall, Pin, PortAnswer, PortCall, SettingOrigin,
};
use core_secret::KeyHandle;
use core_vault::log::log_place;
use pack_model_wire::forms::{
    CallKind, Message, ModelLimits, Part, Role, Route, SlotAnswer, SlotRequest,
};
use pack_model_wire::keys::RESPONSES_STORE_AT_PROVIDER as STORE;
use pack_model_wire::{Wire, WireBody, body};
use proofs_host::{
    Route as PeerRoute, Service, SettingPlace, Vault, decode, done, refused, setting_key_power,
};
use serde_json::{Value as Json, json};
use std::cell::OnceCell;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;

const WIRE: Wire = Wire::Responses;
const HEAD: &str =
    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";

fn peer() -> Service {
    Service::start(vec![PeerRoute::new("POST", "/v1/responses", |_| {
        let delta = json!({"type":"response.output_text.delta", "delta":"hello"});
        let end = json!({"type":"response.completed", "response":{"status":"completed"}});
        proofs_host::Answer::as_written(format!("{HEAD}data: {delta}\n\ndata: {end}\n\n"))
    })])
}

struct Loopback {
    wire: WireBody,
    address: SocketAddr,
}

impl Loopback {
    fn exchange(&self, frame: &Frame) -> Outcome {
        assert_eq!(frame.transport, Transport::Sse);
        let req = &frame.request;
        assert_eq!(req.host, self.address.to_string());
        assert!(req.query.is_empty() && req.login.is_none());
        let mut socket = TcpStream::connect(self.address).unwrap();
        write!(
            socket,
            "{} {} HTTP/1.1\r\nHost: {}\r\n",
            req.method, req.path, req.host
        )
        .unwrap();
        for (name, value) in &req.headers {
            write!(socket, "{name}: {value}\r\n").unwrap();
        }
        write!(socket, "Content-Length: {}\r\n\r\n", req.body.len()).unwrap();
        socket.write_all(&req.body).unwrap();
        let mut reply = String::new();
        socket.read_to_string(&mut reply).unwrap();
        let events = reply.strip_prefix(HEAD).expect("SSE response");
        let mut reader = self.wire.named_reader(frame).unwrap();
        reader
            .head(200, &[("content-type".into(), "text/event-stream".into())])
            .unwrap();
        reader.body(events.as_bytes()).unwrap();
        Outcome::Finished(reader.end().unwrap().1)
    }
}

struct Send<'a> {
    target: &'a Loopback,
    held: HeldAct,
    outcome: OnceCell<Outcome>,
}

impl CoreCalls for Send<'_> {
    fn call_port(
        &self,
        call: &PortCall,
        bytes: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        assert_eq!(
            call,
            &PortCall::new(WIRE.provider_port(), WIRE.name("provider.named_send"))
        );
        assert!(bound.is_none());
        let frame = Frame::read(bytes).unwrap();
        self.outcome.set(self.target.exchange(&frame)).unwrap();
        PortAnswer::Held(self.held)
    }

    fn named_outcome(&self) -> Option<Outcome> {
        self.outcome.get().cloned()
    }

    fn setting_origin(&self, _: &Name) -> Result<SettingOrigin, Refusal> {
        panic!("retention is authorized at write time")
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!()
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
    fn memory(&self) -> &dyn MemoryCalls {
        unreachable!()
    }
}

impl CompiledBody for Loopback {
    fn pin(&self) -> Pin {
        self.wire.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name != WIRE.serve() {
            return self.wire.call(name, cx, view, input, core);
        }
        let send = Send {
            target: self,
            held: HeldAct(cx.act),
            outcome: OnceCell::new(),
        };
        let first = self.wire.call(name, cx, view, input, &send)?;
        assert_eq!(first.waits_on, Some(send.held));
        self.wire.call(name, cx, view, input, &send)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.wire.hook(hook, cx, view, point)
    }
}

fn installed(peer: &Service) -> Vault {
    let mut vault = caller::vault_reaching(peer, &[]);
    let driver = Loopback {
        wire: body(WIRE),
        address: peer.address(),
    };
    let linked = vault
        .build
        .bodies
        .iter_mut()
        .find(|pack| pack.pin() == driver.pin())
        .unwrap();
    *linked = Arc::new(driver);
    vault.reopen();
    vault.never_ask_for_reversible_work();
    let server = Value::Map(
        [
            (
                "url".into(),
                Value::Text(format!("http://{}/v1", peer.address())),
            ),
            ("transport".into(), Value::Text("sse".into())),
        ]
        .into(),
    );
    let servers = Value::Map([("ink".into(), server)].into());
    done(vault.set_signed(None, WIRE.name("servers"), servers), &SET);
    vault
}

fn attempt(store: bool) -> Attempt {
    let options = json!({
        "store": store, "type": "response.cancel", "conversation": "other",
        "previous_response_id": "old", "background": true, "instructions": "Be brief."
    });
    let request = SlotRequest {
        kind: CallKind::Generate,
        model: "sketch".into(),
        route: Route {
            provider: "ink".into(),
            codec: "openai.responses".into(),
            host: Some("ink".into()),
            base_path: "/v1".into(),
            login: None,
        },
        messages: vec![Message {
            role: Role::User,
            parts: vec![Part::Text {
                text: "Hi".into(),
                signature: None,
            }],
        }],
        params: [
            ("store".into(), store.to_string()),
            ("type".into(), json!("response.create").to_string()),
            ("conversation".into(), json!("elsewhere").to_string()),
            ("previous_response_id".into(), json!("wrong").to_string()),
            ("background".into(), "true".into()),
            ("temperature".into(), "0.5".into()),
        ]
        .into(),
        provider_options: [("openai".into(), options.to_string())].into(),
        limits: ModelLimits::not_stated(),
        tools: vec![],
        schema: None,
        deadline: None,
        voice: None,
        raw_controls: vec![],
    };
    Attempt {
        filler: WIRE.pack(),
        request: postcard::to_allocvec(&request).unwrap(),
    }
}

fn observe(vault: &mut Vault, peer: &Service, caller: &KeyHandle, expected: bool) {
    let before = peer.seen().len();
    let answer = vault.call_as(caller, ATTEMPT, &attempt(!expected), home());
    let result: SlotAnswer = decode(&done(answer, &ATTEMPT).0);
    assert!(matches!(result, SlotAnswer::Served { .. }), "{result:?}");
    let seen = peer.seen();
    assert_eq!(seen.len(), before + 1);
    let body: Json = serde_json::from_slice(&seen[before].body).unwrap();
    assert_eq!(body.get("store").and_then(Json::as_bool), Some(expected));
    assert_eq!(body["stream"], true);
    assert_eq!(body["temperature"], 0.5);
    assert_eq!(body["instructions"], "Be brief.");
    for key in ["conversation", "type", "previous_response_id", "background"] {
        assert!(body.get(key).is_none(), "unexpected {key}: {body}");
    }
}

#[test]
fn owner_storage() {
    let peer = peer();
    let mut vault = installed(&peer);
    let initial: ValueInForce = vault.owner(READ, &STORE, log_place());
    assert_eq!(initial.mark, Some(SetBy::Risky));
    assert_eq!(initial.value, Value::Bool(false));

    let sender = vault.let_in("a writer", None);
    vault.give(
        Holder::person(sender.person.0),
        Some(roles::MEMBER),
        &[ATTEMPT],
        Reach::Vault,
    );
    let member = vault.let_in("an editor", None);
    let holder = Holder::person(member.person.0);
    vault.give(holder, Some(roles::MEMBER), &[SET], Reach::Vault);
    let denied = refused(vault.set_signed(Some(member.key), STORE, Value::Bool(true)));
    assert_eq!(denied.word, Name::new("setting.risky_needs_owner"));
    observe(&mut vault, &peer, &sender.key, false);

    vault.give(
        holder,
        None,
        &[setting_key_power(&STORE).unwrap()],
        Reach::Vault,
    );
    let (output, receipt) = done(
        vault.set_signed(Some(member.key), STORE, Value::Bool(true)),
        &SET,
    );
    assert!(decode::<Change>(&output).signed);
    assert!(!receipt.acts.is_empty());
    observe(&mut vault, &peer, &sender.key, true);

    done(vault.set_signed(None, STORE, Value::Bool(false)), &SET);
    vault.reopen();
    let saved: ValueInForce = vault.owner(READ, &STORE, log_place());
    assert_eq!(saved.source, Source::Row(SettingPlace::Vault));
    assert_eq!(saved.value, Value::Bool(false));
    observe(&mut vault, &peer, &sender.key, false);

    let text = include_str!("../PACK.md");
    let pack = vault
        .host()
        .linked()
        .iter()
        .find(|d| d.pin() == body(WIRE).pin())
        .unwrap();
    assert!(
        pack.files
            .contains(&FileDecl::of("PACK.md", text.as_bytes()))
    );
    for warning in [
        "models.responses_store",
        "retain",
        "terms",
        "resume by response id",
        "Reconnecting",
        "does not delete",
    ] {
        assert!(text.contains(warning), "missing {warning}");
    }
}
